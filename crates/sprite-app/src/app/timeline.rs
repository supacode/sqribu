//! The frame strip.

use eframe::egui::{
    self, Align, Align2, Color32, ColorImage, Context, FontId, Layout, PointerButton, Rect, Sense, Stroke,
    StrokeKind, TextureHandle, TextureOptions, Ui, Vec2, WidgetInfo, accesskit::Role, pos2, vec2,
};
use egui_phosphor::regular as icon;
use sprite_core::Sprite;

use super::{
    App, Command, Reorder, cels::Grid, frame_selection::{Strip, paint_selected_number}, theme,
};
use crate::{canvas::pixel_size, picture::to_texture, widgets::{checker, icon_button}};

const TILE: f32 = 48.0;
const TILE_GAP: f32 = 6.0;
/// How many layers there is always room for below the frames.
const MIN_ROWS: f32 = 2.0;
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
    let spread = |count: u32, side: u32| -> Vec<u32> {
        let middle = |i| (2 * i + 1) * side / (2 * count);
        (0..count).map(middle).collect()
    };
    let columns = spread(width, sprite.width());
    let rows = spread(height, sprite.height());
    let image = sprite.sample(frame, &columns, &rows);
    to_texture(&image)
}

impl App {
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
        if copy && self.has_several_frames() {
            let copies = self.project.doc.duplicate_frames(&self.selected_frames());
            self.keep_frames(copies);
        } else {
            self.project.doc.add_frame(copy);
        }
        self.show_timeline(true);
        self.project.scroll_to_frame = true;
    }

    pub(super) fn delete_frames(&mut self) {
        self.project.playback = None;
        self.project.doc.remove_frames(&self.selected_frames());
        self.project.scroll_to_frame = true;
    }

    pub(super) fn timeline(&mut self, ui: &mut Ui) {
        let count = self.project.doc.sprite().frames().len();
        let several = count > 1;
        // Side by side if there is room for both groups of buttons.
        let wide = ui.available_width() > 428.0;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            let hint = self.hint(ui.ctx(), Command::PreviousFrame);
            if icon_button(ui, icon::CARET_LEFT, t!("timeline.previous_frame"), &hint, several).clicked() {
                self.step_frame(false);
            }
            let (icon, label) = if self.project.playback.is_some() {
                (icon::PAUSE, t!("timeline.pause"))
            } else {
                (icon::PLAY, t!("timeline.play"))
            };
            let hint = self.hint(ui.ctx(), Command::Play);
            let play = icon_button(ui, icon, label, &hint, several);
            if play.clicked() {
                self.toggle_playback(ui.ctx(), false);
            }
            self.context_menu(&play, Self::playback_menu);
            let settings = icon_button(ui, icon::CARET_DOWN, t!("timeline.playback_settings"), "", true);
            self.button_menu(&settings, Self::playback_menu);
            let hint = self.hint(ui.ctx(), Command::NextFrame);
            if icon_button(ui, icon::CARET_RIGHT, t!("timeline.next_frame"), &hint, several).clicked() {
                self.step_frame(true);
            }
            // The buttons on the right need this much; the tiles have numbers too.
            if ui.available_width() > 376.0 {
                ui.add_space(6.0);
                ui.colored_label(theme::colors().muted, self.frame_of_all());
            }
            self.timeline_settings_button(ui);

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
        let cel = self.cel_size();
        let pitch = (TILE + TILE_GAP).max(cel.x);
        let size = vec2(
            names + count as f32 * pitch,
            header + rows.len() as f32 * cel.y,
        );
        let origin = ui.cursor().min;
        ui.allocate_exact_size(size, Sense::hover());
        let shown = Rect::from_min_size(origin + viewport.min.to_vec2(), viewport.size());
        let slide = (header + MIN_ROWS * cel.y - viewport.height()).clamp(0.0, header);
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
        ui_strip.spacing_mut().item_spacing = vec2(pitch - TILE, 0.0);
        self.tag_bars(&mut ui_strip, pitch, TILE_GAP);
        ui_strip.horizontal(|ui| {
            let left = ui.cursor().left();
            // In the middle of what is below, if that is wider.
            ui.add_space((pitch - TILE - TILE_GAP) / 2.0);
            for frame in 0..self.project.doc.sprite().frames().len() {
                self.frame_tile(ui, frame, shown, names);
            }
            let strip = Strip { left, pitch, gap: TILE_GAP, shown: strip };
            self.loop_bar(ui, &strip);
            self.drag_frames(ui, &strip);
        });

        let grid = Grid {
            corner: origin + vec2(names - TILE_GAP / 2.0, header),
            cells: Rect::from_min_max(split - vec2(TILE_GAP / 2.0, 0.0), shown.max),
            names: Rect::from_min_max(pos2(shown.left(), split.y), pos2(split.x, shown.bottom())),
            pitch,
            row: cel.y,
            rows,
        };
        self.cel_grid(ui, &grid);
        self.follow_layer(ui, &grid, header - slide);
    }

    /// Added right to left.
    fn frame_buttons(&mut self, ui: &mut Ui) {
        ui.spacing_mut().item_spacing.x = 2.0;
        let whole = self.has_several_frames();
        let which = if whole { t!("timeline.copies_those_selected") } else { t!("timeline.copies_this_one") };
        let hint = format!("{which}, {}", self.hint(ui.ctx(), Command::NewFrame));
        let label = if whole { t!("timeline.duplicate_frames") } else { t!("timeline.new_frame") };
        let copy = icon_button(ui, icon::COPY, label, &hint, self.can_run(Command::NewFrame));
        if copy.clicked() {
            self.add_frame(true);
        }
        let hint = self.hint(ui.ctx(), Command::NewEmptyFrame);
        if icon_button(ui, icon::PLUS, t!("timeline.new_empty_frame"), &hint, true).clicked() {
            self.add_frame(false);
        }
        let hint = self.hint(ui.ctx(), Command::DeleteFrame);
        let label = if self.selected_frames().len() > 1 { t!("timeline.delete_frames") } else { t!("timeline.delete_frame") };
        if icon_button(ui, icon::TRASH, label, &hint, self.can_run(Command::DeleteFrame)).clicked() {
            self.delete_frames();
        }
        if icon_button(ui, icon::TAG, t!("timeline.new_tag"), t!("timeline.names_a_run_of_frames"), true).clicked() {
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
        ui.ctx().accesskit_node_builder(response.id, |node| node.set_label(t!("timeline.frame_duration")));
        let frames = self.selected_frames();
        let hint = if frames.len() > 1 { t!("timeline.how_long_the_selected_frames_show") } else { t!("timeline.how_long_this_frame_shows") };
        if response.on_hover_text(hint).changed() {
            self.project.doc.set_frame_durations(&frames, duration);
        }
    }

    fn frame_tile(&mut self, ui: &mut Ui, frame: usize, shown: Rect, covered: f32) {
        let (rect, response) =
            ui.allocate_exact_size(vec2(TILE, TILE + 16.0), Sense::click_and_drag());
        let active = frame == self.project.doc.active_frame();
        let selected = self.is_frame_selected(frame);
        let label = t!("timeline.frame_frame_number", frame_number = self.frame_number(frame));
        response.widget_info(|| WidgetInfo::selected(Role::ListItem, true, selected, &label));
        let number = rect.with_min_y(rect.top() + TILE);
        self.click_frame(ui, &response, frame, number);
        let extends = ui.input(|i| i.modifiers.command);
        if response.drag_started_by(PointerButton::Primary) && self.reorder.is_none() && !extends {
            self.project.playback = None;
            self.reorder = Some(Reorder::Frame);
        }
        self.context_menu(&response, Self::frame_menu);
        if active && std::mem::take(&mut self.project.scroll_to_frame) {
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
            let size = vec2(sprite.width() as f32, sprite.height() as f32) * pixel_size(sprite);
            let size = size * ((TILE - 4.0) / size.max_elem());
            let target = Rect::from_center_size(picture.center(), size);
            let unit = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
            painter.image(texture.id(), target, unit, Color32::WHITE);
        }
        if selected && self.has_several_frames() {
            paint_selected_number(ui, number);
        }
        let (color, width) = if active {
            (theme::colors().accent, 2.0)
        } else if selected {
            (theme::colors().accent, 1.0)
        } else if response.hovered() {
            (theme::colors().muted, 1.0)
        } else {
            (theme::colors().raised, 1.0)
        };
        painter.rect_stroke(picture, 4.0, Stroke::new(width, color), StrokeKind::Inside);
        painter.text(
            pos2(rect.center().x, rect.bottom()),
            Align2::CENTER_BOTTOM,
            self.frame_number(frame),
            FontId::proportional(11.0),
            if selected { theme::colors().text } else { theme::colors().muted },
        );
    }
}
