//! The frame strip and playback.

use std::time::Duration;

use eframe::egui::{
    self, Align, Align2, Color32, ColorImage, Context, FontId, Layout, Rect, Sense, Stroke,
    StrokeKind, TextureHandle, TextureOptions, Ui, Vec2, WidgetInfo, accesskit::Role, pos2, vec2,
};
use egui_phosphor::regular as icon;
use sprite_core::Sprite;

use super::{App, Reorder, theme};
use crate::widgets::{checker, icon_button};

const TILE: f32 = 48.0;
const TILE_GAP: f32 = 6.0;
/// Longest side of a thumbnail texture, in pixels.
const THUMBNAIL: u32 = 64;

/// One small texture per frame.
#[derive(Default)]
pub(super) struct Thumbnails(Vec<TextureHandle>);

impl Thumbnails {
    pub(super) fn update_all(&mut self, ctx: &Context, sprite: &Sprite) {
        self.0.truncate(sprite.frames().len());
        for frame in 0..sprite.frames().len() {
            self.update(ctx, sprite, frame);
        }
    }

    pub(super) fn update(&mut self, ctx: &Context, sprite: &Sprite, frame: usize) {
        let image = thumbnail(sprite, frame);
        match self.0.get_mut(frame) {
            Some(texture) => texture.set(image, TextureOptions::NEAREST),
            None => self
                .0
                .push(ctx.load_texture("frame", image, TextureOptions::NEAREST)),
        }
    }
}

/// Samples the frame instead of flattening it, so big sprites stay fast.
fn thumbnail(sprite: &Sprite, frame: usize) -> ColorImage {
    let longest = sprite.width().max(sprite.height());
    let shrink = |side: u32| {
        if longest <= THUMBNAIL {
            side
        } else {
            (side * THUMBNAIL / longest).max(1)
        }
    };
    let (width, height) = (shrink(sprite.width()), shrink(sprite.height()));
    let mut bytes = Vec::with_capacity((width * height * 4) as usize);
    for y in 0..height {
        for x in 0..width {
            let source_x = (2 * x + 1) * sprite.width() / (2 * width);
            let source_y = (2 * y + 1) * sprite.height() / (2 * height);
            let color = sprite.color_at(frame, source_x as i32, source_y as i32);
            bytes.extend(color.unwrap_or_default());
        }
    }
    ColorImage::from_rgba_unmultiplied([width as usize, height as usize], &bytes)
}

impl App {
    pub(super) fn toggle_playback(&mut self, ctx: &Context) {
        self.playing_since = match self.playing_since {
            None if self.doc.sprite().frames().len() > 1 => Some(ctx.input(|i| i.time)),
            _ => None,
        };
    }

    /// Steps to the frame that should be showing by now.
    pub(super) fn advance_playback(&mut self, ctx: &Context) {
        let Some(mut since) = self.playing_since else {
            return;
        };
        let count = self.doc.sprite().frames().len();
        if count < 2 {
            self.playing_since = None;
            return;
        }
        let now = ctx.input(|i| i.time);
        // After a long stall, carry on instead of racing to catch up.
        if now - since > 2.0 {
            since = now;
        }
        let mut frame = self.doc.active_frame();
        let mut duration = self.seconds(frame);
        while now - since >= duration {
            since += duration;
            frame = (frame + 1) % count;
            duration = self.seconds(frame);
        }
        if frame != self.doc.active_frame() {
            self.doc.select_frame(frame);
            self.scroll_to_frame = true;
        }
        self.playing_since = Some(since);
        let wait = (since + duration - now).max(0.0);
        ctx.request_repaint_after(Duration::from_secs_f64(wait));
    }

    fn seconds(&self, frame: usize) -> f64 {
        f64::from(self.doc.sprite().frames()[frame].duration_ms) / 1000.0
    }

    /// Selects the next or previous frame, wrapping around.
    pub(super) fn step_frame(&mut self, forward: bool) {
        self.playing_since = None;
        let count = self.doc.sprite().frames().len();
        let step = if forward { 1 } else { count - 1 };
        self.doc
            .select_frame((self.doc.active_frame() + step) % count);
        self.scroll_to_frame = true;
    }

    pub(super) fn add_frame(&mut self, copy: bool) {
        self.playing_since = None;
        self.doc.add_frame(copy);
        self.show_timeline(true);
        self.scroll_to_frame = true;
    }

    pub(super) fn timeline(&mut self, ui: &mut Ui) {
        let frame = self.doc.active_frame();
        let count = self.doc.sprite().frames().len();
        let several = count > 1;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            if icon_button(ui, icon::CARET_LEFT, "Previous frame", "←", several).clicked() {
                self.step_frame(false);
            }
            let (icon, label) = if self.playing_since.is_some() {
                (icon::PAUSE, "Pause")
            } else {
                (icon::PLAY, "Play")
            };
            if icon_button(ui, icon, label, "Enter", several).clicked() {
                self.toggle_playback(ui.ctx());
            }
            if icon_button(ui, icon::CARET_RIGHT, "Next frame", "→", several).clicked() {
                self.step_frame(true);
            }
            ui.add_space(6.0);
            ui.colored_label(theme::MUTED, format!("{} / {count}", frame + 1));

            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let copy = icon_button(ui, icon::COPY, "New frame", "copies this one, Alt+N", true);
                if copy.clicked() {
                    self.add_frame(true);
                }
                if icon_button(ui, icon::PLUS, "New empty frame", "Alt+B", true).clicked() {
                    self.add_frame(false);
                }
                if icon_button(ui, icon::TRASH, "Delete frame", "Alt+C", several).clicked() {
                    self.doc.remove_frame();
                }
                ui.add_space(6.0);
                // The buttons above may have changed the selection.
                let frame = self.doc.active_frame();
                let mut duration = self.doc.sprite().frames()[frame].duration_ms;
                let value = egui::DragValue::new(&mut duration)
                    .range(1..=u16::MAX)
                    .suffix(" ms");
                let response = ui.add_sized(vec2(68.0, 28.0), value);
                if response
                    .on_hover_text("How long this frame shows")
                    .changed()
                {
                    self.doc.set_frame_duration(frame, duration);
                }
            });
        });

        egui::ScrollArea::horizontal()
            .id_salt("frames")
            .auto_shrink([false, true])
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = TILE_GAP;
                    let left = ui.cursor().left();
                    for frame in 0..self.doc.sprite().frames().len() {
                        self.frame_tile(ui, frame);
                    }
                    self.drag_frame(ui, left);
                });
            });
    }

    fn frame_tile(&mut self, ui: &mut Ui, frame: usize) {
        let (rect, response) =
            ui.allocate_exact_size(vec2(TILE, TILE + 16.0), Sense::click_and_drag());
        let selected = frame == self.doc.active_frame();
        let label = format!("Frame {}", frame + 1);
        response.widget_info(|| WidgetInfo::selected(Role::ListItem, true, selected, &label));
        if response.is_pointer_button_down_on() && !selected && self.reorder.is_none() {
            self.playing_since = None;
            self.doc.select_frame(frame);
        }
        if response.drag_started() {
            self.playing_since = None;
            self.reorder = Some(Reorder::Frame);
        }
        if selected && std::mem::take(&mut self.scroll_to_frame) {
            response.scroll_to_me(None);
        }
        if !ui.is_rect_visible(rect) {
            return;
        }

        let picture = Rect::from_min_size(rect.min, Vec2::splat(TILE));
        let painter = ui.painter();
        checker(painter, picture.shrink(1.0), 6.0);
        // Frames added this very moment get their thumbnail a moment later.
        if let Some(texture) = self.thumbnails.0.get(frame) {
            let sprite = self.doc.sprite();
            let size = vec2(sprite.width() as f32, sprite.height() as f32);
            let size = size * ((TILE - 4.0) / size.max_elem());
            let target = Rect::from_center_size(picture.center(), size);
            let unit = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
            painter.image(texture.id(), target, unit, Color32::WHITE);
        }
        let (color, width) = if selected {
            (theme::ACCENT, 2.0)
        } else if response.hovered() {
            (theme::MUTED, 1.0)
        } else {
            (theme::RAISED, 1.0)
        };
        painter.rect_stroke(picture, 4.0, Stroke::new(width, color), StrokeKind::Inside);
        painter.text(
            pos2(rect.center().x, rect.bottom()),
            Align2::CENTER_BOTTOM,
            frame + 1,
            FontId::proportional(11.0),
            if selected { theme::TEXT } else { theme::MUTED },
        );
    }

    /// While a tile is being dragged, keeps its frame under the pointer.
    fn drag_frame(&mut self, ui: &Ui, left: f32) {
        if self.reorder != Some(Reorder::Frame) {
            return;
        }
        if let Some(pos) = ui.input(|i| i.pointer.interact_pos()) {
            let to = ((pos.x - left) / (TILE + TILE_GAP)).max(0.0) as usize;
            self.doc.move_frame(to);
        }
    }
}
