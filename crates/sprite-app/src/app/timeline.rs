//! The frame strip and playback.

use std::time::Duration;

use eframe::egui::{
    self, Align, Align2, Color32, ColorImage, Context, FontId, Layout, PointerButton, Rect, Sense, Stroke,
    StrokeKind, TextureHandle, TextureOptions, Ui, Vec2, WidgetInfo, accesskit::Role, pos2, vec2,
};
use egui_phosphor::regular as icon;
use sprite_core::Sprite;

use super::{App, Command, Reorder, cels::{self, Grid}, theme};
use crate::widgets::{checker, icon_button};

const TILE: f32 = 48.0;
const TILE_GAP: f32 = 6.0;
/// How many layers there is always room for below the frames.
const MIN_ROWS: f32 = 2.0;
/// Longest side of a thumbnail texture, in pixels.
const THUMBNAIL: u32 = 64;

#[derive(Clone, Copy)]
pub(super) struct Playback {
    /// When the current frame came up.
    since: f64,
    /// The tag being looped, instead of the whole sprite.
    tag: Option<usize>,
    /// Which way it is going, within a tag.
    forward: bool,
}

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
    let spread = |count: u32, side: u32| -> Vec<u32> {
        let middle = |i| (2 * i + 1) * side / (2 * count);
        (0..count).map(middle).collect()
    };
    let columns = spread(width, sprite.width());
    let rows = spread(height, sprite.height());
    let image = sprite.sample(frame, &columns, &rows);
    let size = [width as usize, height as usize];
    ColorImage::from_rgba_unmultiplied(size, image.pixels().as_flattened())
}

impl App {
    pub(super) fn toggle_playback(&mut self, ctx: &Context) {
        let sprite = self.project.doc.sprite();
        if self.project.playback.is_some() || sprite.frames().len() < 2 {
            self.project.playback = None;
            return;
        }
        // Loops the shortest tag the frame is in.
        let frame = self.project.doc.active_frame();
        let tags = sprite.tags().iter().enumerate();
        let tag = tags
            .filter(|(_, tag)| tag.contains(frame) && tag.from < tag.to)
            .min_by_key(|(_, tag)| tag.to - tag.from);
        self.project.playback = Some(Playback {
            since: ctx.input(|i| i.time),
            tag: tag.map(|(index, _)| index),
            forward: tag.is_none_or(|(_, tag)| tag.direction.starts_forward()),
        });
    }

    /// Steps to the frame that should be showing by now.
    pub(super) fn advance_playback(&mut self, ctx: &Context) {
        let Some(Playback {
            mut since,
            tag,
            mut forward,
        }) = self.project.playback
        else {
            return;
        };
        let count = self.project.doc.sprite().frames().len();
        if count < 2 {
            self.project.playback = None;
            return;
        }
        let now = ctx.input(|i| i.time);
        // After a long stall, carry on instead of racing to catch up.
        if now - since > 2.0 {
            since = now;
        }
        let mut frame = self.project.doc.active_frame();
        let mut duration = self.seconds(frame);
        while now - since >= duration {
            since += duration;
            // The tag may have been removed meanwhile.
            frame = match tag.and_then(|index| self.project.doc.sprite().tags().get(index)) {
                Some(tag) => tag.next_frame(frame, &mut forward),
                None => (frame + 1) % count,
            };
            duration = self.seconds(frame);
        }
        if frame != self.project.doc.active_frame() {
            self.project.doc.select_frame(frame);
            self.project.scroll_to_frame = true;
        }
        self.project.playback = Some(Playback {
            since,
            tag,
            forward,
        });
        let wait = (since + duration - now).max(0.0);
        ctx.request_repaint_after(Duration::from_secs_f64(wait));
    }

    fn seconds(&self, frame: usize) -> f64 {
        f64::from(self.project.doc.sprite().frames()[frame].duration_ms) / 1000.0
    }

    /// Selects the next or previous frame, wrapping around.
    pub(super) fn step_frame(&mut self, forward: bool) {
        self.project.playback = None;
        let count = self.project.doc.sprite().frames().len();
        let step = if forward { 1 } else { count - 1 };
        self.project.doc
            .select_frame((self.project.doc.active_frame() + step) % count);
        self.project.scroll_to_frame = true;
    }

    /// Selects a frame, or the last one if there are not that many.
    pub(super) fn go_to_frame(&mut self, frame: usize) {
        self.project.playback = None;
        self.project.doc.select_frame(frame);
        self.project.scroll_to_frame = true;
    }

    pub(super) fn add_frame(&mut self, copy: bool) {
        self.project.playback = None;
        self.project.doc.add_frame(copy);
        self.show_timeline(true);
        self.project.scroll_to_frame = true;
    }

    pub(super) fn timeline(&mut self, ui: &mut Ui) {
        let frame = self.project.doc.active_frame();
        let count = self.project.doc.sprite().frames().len();
        let several = count > 1;
        // Side by side if there is room for both groups of buttons.
        let wide = ui.available_width() > 364.0;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            let hint = self.hint(ui.ctx(), Command::PreviousFrame);
            if icon_button(ui, icon::CARET_LEFT, "Previous frame", &hint, several).clicked() {
                self.step_frame(false);
            }
            let (icon, label) = if self.project.playback.is_some() {
                (icon::PAUSE, "Pause")
            } else {
                (icon::PLAY, "Play")
            };
            let hint = self.hint(ui.ctx(), Command::Play);
            if icon_button(ui, icon, label, &hint, several).clicked() {
                self.toggle_playback(ui.ctx());
            }
            let hint = self.hint(ui.ctx(), Command::NextFrame);
            if icon_button(ui, icon::CARET_RIGHT, "Next frame", &hint, several).clicked() {
                self.step_frame(true);
            }
            // The buttons on the right need this much; the tiles have numbers too.
            if ui.available_width() > 344.0 {
                ui.add_space(6.0);
                ui.colored_label(theme::colors().muted, format!("{} / {count}", frame + 1));
            }

            if wide {
                let layout = Layout::right_to_left(Align::Center);
                ui.with_layout(layout, |ui| self.frame_buttons(ui));
            }
        });
        if !wide {
            let size = vec2(ui.available_width(), 30.0);
            let layout = Layout::right_to_left(Align::Center);
            ui.allocate_ui_with_layout(size, layout, |ui| self.frame_buttons(ui));
        }

        egui::ScrollArea::both()
            .id_salt("frames")
            .auto_shrink(false)
            .show_viewport(ui, |ui, viewport| self.frames(ui, viewport));
    }

    /// The frames with the cels below them. The frames only scroll sideways and
    /// the names of the layers only up and down, so that both stay in view. In a
    /// low timeline the frames make way for a few layers.
    fn frames(&mut self, ui: &mut Ui, viewport: Rect) {
        // Behind everything, so this is for the space around the frames.
        let id = ui.scope_id().with("around frames");
        let rest = ui.interact(ui.clip_rect(), id, Sense::CLICK);
        self.context_menu(&rest, Self::new_frame_items);

        let names = (viewport.width() * 0.25).clamp(80.0, 150.0);
        let header = self.tags_height() + TILE + 16.0 + 6.0;
        let rows = self.layer_rows();
        let count = self.project.doc.sprite().frames().len();
        let pitch = TILE + TILE_GAP;
        let size = vec2(
            names + count as f32 * pitch,
            header + rows.len() as f32 * cels::ROW,
        );
        let origin = ui.cursor().min;
        ui.allocate_exact_size(size, Sense::hover());
        let shown = Rect::from_min_size(origin + viewport.min.to_vec2(), viewport.size());
        let slide = (header + MIN_ROWS * cels::ROW - viewport.height()).clamp(0.0, header);
        let top = shown.top() - viewport.min.y.clamp(0.0, slide);
        let split = pos2(shown.left() + names, top + header);

        let strip = Rect::from_min_max(pos2(split.x, top), pos2(shown.right(), split.y));
        let content = Rect::from_min_size(
            pos2(origin.x + names, top),
            vec2(count as f32 * pitch, header),
        );
        let builder = egui::UiBuilder::new().max_rect(content).id_salt("frame strip");
        let mut ui_strip = ui.new_child(builder.layout(Layout::top_down(Align::Min)));
        ui_strip.set_clip_rect(strip.intersect(ui.clip_rect()));
        ui_strip.spacing_mut().item_spacing = vec2(TILE_GAP, 0.0);
        self.tag_bars(&mut ui_strip, pitch, TILE_GAP);
        ui_strip.horizontal(|ui| {
            let left = ui.cursor().left();
            for frame in 0..self.project.doc.sprite().frames().len() {
                self.frame_tile(ui, frame, shown, names);
            }
            self.drag_frame(ui, left);
        });

        let grid = Grid {
            corner: origin + vec2(names - TILE_GAP / 2.0, header),
            cells: Rect::from_min_max(split - vec2(TILE_GAP / 2.0, 0.0), shown.max),
            names: Rect::from_min_max(pos2(shown.left(), split.y), pos2(split.x, shown.bottom())),
            pitch,
            rows,
        };
        self.cel_grid(ui, &grid);
        self.follow_layer(ui, &grid, header - slide);
    }

    /// Added right to left.
    fn frame_buttons(&mut self, ui: &mut Ui) {
        let several = self.project.doc.sprite().frames().len() > 1;
        ui.spacing_mut().item_spacing.x = 2.0;
        let hint = format!("copies this one, {}", self.hint(ui.ctx(), Command::NewFrame));
        let copy = icon_button(ui, icon::COPY, "New frame", &hint, true);
        if copy.clicked() {
            self.add_frame(true);
        }
        let hint = self.hint(ui.ctx(), Command::NewEmptyFrame);
        if icon_button(ui, icon::PLUS, "New empty frame", &hint, true).clicked() {
            self.add_frame(false);
        }
        let hint = self.hint(ui.ctx(), Command::DeleteFrame);
        if icon_button(ui, icon::TRASH, "Delete frame", &hint, several).clicked() {
            self.project.doc.remove_frame();
        }
        if icon_button(ui, icon::TAG, "New tag", "names a run of frames", true).clicked() {
            self.new_tag();
        }
        self.onion_buttons(ui);
        ui.add_space(6.0);
        // The buttons above may have changed the selection.
        let frame = self.project.doc.active_frame();
        let mut duration = self.project.doc.sprite().frames()[frame].duration_ms;
        let value = egui::DragValue::new(&mut duration)
            .range(1..=u16::MAX)
            .suffix(" ms");
        let response = ui.add_sized(vec2(68.0, 28.0), value);
        if response
            .on_hover_text("How long this frame shows")
            .changed()
        {
            self.project.doc.set_frame_duration(frame, duration);
        }
    }

    fn frame_tile(&mut self, ui: &mut Ui, frame: usize, shown: Rect, covered: f32) {
        let (rect, response) =
            ui.allocate_exact_size(vec2(TILE, TILE + 16.0), Sense::click_and_drag());
        let selected = frame == self.project.doc.active_frame();
        let label = format!("Frame {}", frame + 1);
        response.widget_info(|| WidgetInfo::selected(Role::ListItem, true, selected, &label));
        if response.is_pointer_button_down_on() && !selected && self.reorder.is_none() {
            self.project.playback = None;
            self.project.doc.select_frame(frame);
        }
        if response.drag_started_by(PointerButton::Primary) {
            self.project.playback = None;
            self.reorder = Some(Reorder::Frame);
        }
        if response.secondary_clicked() {
            self.project.playback = None;
            self.project.doc.select_frame(frame);
        }
        self.context_menu(&response, Self::frame_menu);
        if selected && std::mem::take(&mut self.project.scroll_to_frame) {
            // The names of the layers cover this much on the left. Up and down
            // it stays where it is, also if the frames made way for layers.
            let x = egui::Rangef::new(rect.left() - covered, rect.right());
            let y = egui::Rangef::point(shown.center().y);
            ui.scroll_to_rect(Rect::from_x_y_ranges(x, y), None);
        }
        if !ui.is_rect_visible(rect) {
            return;
        }

        let picture = Rect::from_min_size(rect.min, Vec2::splat(TILE));
        let painter = ui.painter();
        checker(painter, picture.shrink(1.0), 6.0);
        // Frames added this very moment get their thumbnail a moment later.
        if let Some(texture) = self.project.thumbnails.0.get(frame) {
            let sprite = self.project.doc.sprite();
            let size = vec2(sprite.width() as f32, sprite.height() as f32);
            let size = size * ((TILE - 4.0) / size.max_elem());
            let target = Rect::from_center_size(picture.center(), size);
            let unit = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
            painter.image(texture.id(), target, unit, Color32::WHITE);
        }
        let (color, width) = if selected {
            (theme::ACCENT, 2.0)
        } else if response.hovered() {
            (theme::colors().muted, 1.0)
        } else {
            (theme::colors().raised, 1.0)
        };
        painter.rect_stroke(picture, 4.0, Stroke::new(width, color), StrokeKind::Inside);
        painter.text(
            pos2(rect.center().x, rect.bottom()),
            Align2::CENTER_BOTTOM,
            frame + 1,
            FontId::proportional(11.0),
            if selected { theme::colors().text } else { theme::colors().muted },
        );
    }

    /// While a tile is being dragged, keeps its frame under the pointer.
    fn drag_frame(&mut self, ui: &Ui, left: f32) {
        if self.reorder != Some(Reorder::Frame) {
            return;
        }
        if let Some(pos) = ui.input(|i| i.pointer.interact_pos()) {
            let to = ((pos.x - left) / (TILE + TILE_GAP)).max(0.0) as usize;
            self.project.doc.move_frame(to);
        }
    }
}
