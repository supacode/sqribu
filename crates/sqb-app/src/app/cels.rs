//! The grid below the frames that shows what each layer has on them.

use eframe::egui::{
    self, Align2, CornerRadius, CursorIcon, FontId, Key, PointerButton, Pos2, Rect, Sense, Stroke, StrokeKind, Ui,
    UiBuilder, Vec2, WidgetInfo, accesskit::Role, pos2, vec2,
};
use egui_phosphor::regular as icon;
use sqb_core::CelRange;

use super::{App, Reorder, layers::paint_clipped, theme, timeline_clipboard::Part, user_data::paint_label};
use crate::widgets::{color32, small_icon};

const ROW: f32 = 24.0;
/// What is around the picture of a cel, together on both sides.
const AROUND: f32 = 6.0;
/// How much further in each group moves its contents, up to a few.
const INDENT: f32 = 8.0;
const MAX_INDENT: u16 = 5;
/// How close to its outline a single cel can be grabbed.
const EDGE: f32 = 5.0;
/// How far the timeline scrolls at a time when dragging out of it.
const SCROLL_STEP: f32 = 12.0;

/// Several cels that were selected together.
#[derive(Clone, Copy)]
pub(super) struct CelSelection {
    range: CelRange,
    /// Where it started, and the active cel at its other end. As layer and
    /// frame.
    from: (usize, usize),
    to: (usize, usize),
}

/// Where the cels are on screen.
pub(super) struct Grid {
    /// Of the first cel, scrolled along.
    pub(super) corner: Pos2,
    /// The part of the screen that shows cels.
    pub(super) cells: Rect,
    /// And to its left, their layers.
    pub(super) names: Rect,
    /// The distance from one frame to the next.
    pub(super) pitch: f32,
    /// The height of a row.
    pub(super) row: f32,
    /// The layers from top to bottom.
    pub(super) rows: Vec<usize>,
}

impl Grid {
    fn cell(&self, row: usize, frame: usize) -> Rect {
        let min = self.corner + vec2(frame as f32 * self.pitch, row as f32 * self.row);
        Rect::from_min_size(min, vec2(self.pitch, self.row))
    }

    /// The rows that can be seen.
    fn visible_rows(&self) -> std::ops::Range<usize> {
        let row = |y: f32| ((y - self.corner.y) / self.row).max(0.0);
        let last = row(self.cells.bottom()).ceil() as usize;
        row(self.cells.top()) as usize..last.min(self.rows.len())
    }

    fn visible_frames(&self, count: usize) -> std::ops::Range<usize> {
        let frame = |x: f32| ((x - self.corner.x) / self.pitch).max(0.0);
        let last = frame(self.cells.right()).ceil() as usize;
        frame(self.cells.left()) as usize..last.min(count)
    }

    /// The closest cel to a position, as layer and frame.
    fn closest(&self, pos: Pos2, count: usize) -> Option<(usize, usize)> {
        let (layer, frame) = self.closest_place(pos)?;
        Some((layer, frame.min(count - 1)))
    }

    /// The same, as if the frames went on forever.
    fn closest_place(&self, pos: Pos2) -> Option<(usize, usize)> {
        let at = (pos - self.corner).max(Vec2::ZERO);
        let row = ((at.y / self.row) as usize).min(self.rows.len().checked_sub(1)?);
        Some((self.rows[row], (at.x / self.pitch) as usize))
    }

    /// What the cels of a range cover, without folded away layers.
    fn area(&self, range: &CelRange) -> Option<Rect> {
        let mut rows = (0..self.rows.len()).filter(|row| range.layers().contains(&self.rows[*row]));
        let top = rows.next()?;
        let bottom = rows.next_back().unwrap_or(top);
        let (from, to) = (self.cell(top, *range.frames().start()), self.cell(bottom, *range.frames().end()));
        Some(from.union(to))
    }
}

impl App {
    /// The least width and the height of a cel in the timeline.
    pub(super) fn cel_size(&self) -> Vec2 {
        let picture = self.cel_picture_size().map_or(0.0, |size| size + AROUND);
        vec2(picture, picture.max(ROW))
    }

    fn active_cel(&self) -> (usize, usize) {
        (self.project.doc.active_layer(), self.project.doc.active_frame())
    }

    /// The cels that commands are for: those selected together, those of several
    /// selected layers or frames, or the active one. Going to another one by other means
    /// ends the selection.
    pub fn selected_cels(&self) -> CelRange {
        let active = self.active_cel();
        let selection = self.project.cels.filter(|selection| {
            selection.to == active && selection.range.fits(self.project.doc.sprite())
        });
        let range = selection.map(|selection| selection.range).or_else(|| self.cels_of_layers()).or_else(|| self.cels_of_frames());
        range.unwrap_or(CelRange::between(active, active))
    }

    /// Selects everything from `from` to `to`, which becomes the active cel.
    fn select_cels(&mut self, from: (usize, usize), to: (usize, usize)) {
        self.project.playback = None;
        self.project.doc.select_frame(to.1);
        self.go_to_layer(to.0);
        let range = CelRange::between(from, to);
        self.project.cels = Some(CelSelection { range, from, to });
        self.project.layers = None;
        self.project.frames = None;
    }

    pub(super) fn duplicate_cels(&mut self, linked: bool) {
        self.project.playback = None;
        let copies = self.project.doc.duplicate_cels(&self.selected_cels(), linked);
        self.show_timeline(true);
        self.keep_selected(copies);
    }

    /// Selects a range that has the active cel at a corner.
    pub(super) fn keep_selected(&mut self, range: CelRange) {
        self.project.scroll_to_frame = true;
        let to = self.active_cel();
        // The active one is at a corner, so this is the opposite one.
        let other = |range: std::ops::RangeInclusive<usize>, at: usize| {
            if at == *range.end() { *range.start() } else { *range.end() }
        };
        let from = (other(range.layers(), to.0), other(range.frames(), to.1));
        self.project.cels = Some(CelSelection { range, from, to });
        self.project.layers = None;
        self.project.frames = None;
    }

    pub(super) fn cel_grid(&mut self, ui: &mut Ui, grid: &Grid) {
        self.begin_cel_pictures();
        let count = self.project.doc.sprite().frames().len();
        let mut names = ui.new_child(UiBuilder::new().max_rect(grid.names).id_salt("cel names"));
        names.set_clip_rect(grid.names.intersect(ui.clip_rect()));
        let mut cells = ui.new_child(UiBuilder::new().max_rect(grid.cells).id_salt("cels"));
        cells.set_clip_rect(grid.cells.intersect(ui.clip_rect()));

        for row in grid.visible_rows() {
            let layer = grid.rows[row];
            self.cel_name(&mut names, grid, row, layer);
            self.paint_links(&cells, grid, row, layer);
            for frame in grid.visible_frames(count) {
                self.cel(&mut cells, grid.cell(row, frame), layer, frame);
            }
        }
        self.move_cels(&cells, grid);
        if let Some(Reorder::Cels | Reorder::MoveCels { .. }) = self.reorder {
            scroll_along(ui, grid.cells);
        }
        if let Some(Reorder::Cels) = self.reorder
            && let Some(pos) = ui.input(|i| i.pointer.interact_pos())
            && let Some(to) = grid.closest(pos, count)
            && to != self.active_cel()
            && let Some(selection) = self.project.cels
        {
            self.select_cels(selection.from, to);
        }
    }

    /// While the selected cels are being dragged, shows where they would go. Lets
    /// go of them there, too.
    fn move_cels(&mut self, ui: &Ui, grid: &Grid) {
        let Some(Reorder::MoveCels { grabbed, moved }) = self.reorder else {
            return;
        };
        let (pos, down, copy, escape) = ui.input(|i| {
            let modifiers = i.modifiers;
            (
                i.pointer.interact_pos(),
                i.pointer.primary_down(),
                modifiers.alt || modifiers.command || modifiers.ctrl,
                i.key_pressed(Key::Escape),
            )
        });
        let Some(place) = pos.and_then(|pos| grid.closest_place(pos)).filter(|_| !escape) else {
            self.reorder = None;
            return;
        };
        let moved = moved || place != grabbed;
        self.reorder = Some(Reorder::MoveCels { grabbed, moved });
        if !moved {
            if !down {
                // That was a click.
                self.select_cels(grabbed, grabbed);
            }
            return;
        }
        self.project.playback = None;

        let range = self.selected_cels();
        let sprite = self.project.doc.sprite();
        let first = |range: std::ops::RangeInclusive<usize>, from: usize, to: usize, most: usize| {
            (range.start() + to).saturating_sub(from).min(most)
        };
        let rest = range.layers().end() - range.layers().start();
        let to = range.moved_to(
            first(range.layers(), grabbed.0, place.0, sprite.layers().len() - 1 - rest),
            first(range.frames(), grabbed.1, place.1, sprite.frames().len()),
        );
        let possible = self.project.doc.can_move_cels(&range, &to, copy);
        if !down {
            if possible {
                let result = self.project.doc.move_cels(&range, &to, copy);
                let failed = result.is_err();
                self.reshaped(result);
                if !failed {
                    self.keep_selected(to);
                }
            }
            return;
        }
        ui.set_cursor_icon(match (possible || to == range, copy) {
            (false, _) => CursorIcon::NoDrop,
            (true, true) => CursorIcon::Copy,
            (true, false) => CursorIcon::Grabbing,
        });
        if let Some(area) = grid.area(&to) {
            let area = area.shrink(1.0);
            let color = if possible { theme::colors().accent_hover } else { theme::colors().muted };
            ui.painter().rect_filled(area, 4.0, color.gamma_multiply(0.25));
            ui.painter().rect_stroke(area, 4.0, Stroke::new(2.0, color), StrokeKind::Inside);
        }
    }

    /// Whether dragging from here moves what is selected. As in Aseprite that is
    /// its outline, but also anywhere within if there are several.
    fn grabs(&self, rect: Rect, cel: (usize, usize), pos: Pos2) -> bool {
        let range = self.selected_cels();
        let layers = self.project.doc.sprite().layers();
        range.contains(cel.0, cel.1)
            && range.layers().any(|layer| !layers[layer].is_group())
            && (!range.is_single() || !rect.shrink(EDGE).contains(pos))
    }

    /// The layer that a row is about.
    fn cel_name(&mut self, ui: &mut Ui, grid: &Grid, row: usize, index: usize) {
        let layer = &self.project.doc.sprite().layers()[index];
        let (name, level, continuous) = (layer.name.clone(), layer.level, layer.continuous);
        let is_group = layer.is_group();
        let own_color = layer.user_data.color;
        let selected = self.selected_layers().contains(&index);
        let showing = self.project.doc.sprite().is_visible(index);
        let top = grid.cell(row, 0).top();
        let rect = Rect::from_min_size(pos2(grid.names.left(), top), vec2(grid.names.width() - 6.0, grid.row));

        let id = ui.scope_id().with(("name", index));
        let response = ui.interact(rect, id, Sense::click());
        let label = t!("cels.of_layer", name = name);
        response.widget_info(|| WidgetInfo::selected(Role::ListItem, true, selected, &label));
        self.click_layer(ui, &response, index);
        if selected || response.hovered() {
            let colors = theme::colors();
            let fill = if selected { colors.raised } else { colors.line };
            ui.painter().rect_filled(rect.shrink2(vec2(0.0, 1.0)), 4.0, fill);
        }

        paint_label(ui, rect, own_color, self.project.doc.sprite().label_color(index));

        let mut text = rect;
        text.min.x += 8.0 + f32::from(level.min(MAX_INDENT)) * INDENT;
        text.max.x -= 26.0;
        if self.project.doc.sprite().base_of(index).is_some() {
            paint_clipped(ui, &mut text, 12.0);
        }
        let mut anywhere = response.clone();
        if !is_group && (continuous || response.contains_pointer()) {
            let place = Rect::from_center_size(pos2(rect.right() - 13.0, rect.center().y), Vec2::splat(22.0));
            let label = if continuous {
                t!("cels.stop_linking_new_frames", name = name)
            } else {
                t!("cels.link_new_frames", name = name)
            };
            let link = small_icon(ui, place, id.with("link"), icon::LINK_SIMPLE, &label, continuous);
            if link.clicked() {
                self.project.doc.toggle_layer_continuous(index);
            }
            anywhere = anywhere.union(link);
        }
        let color = if showing { theme::colors().text } else { theme::colors().muted };
        let font = FontId::proportional(12.0);
        ui.painter()
            .with_clip_rect(text.intersect(ui.clip_rect()))
            .text(text.left_center(), Align2::LEFT_CENTER, name, font, color);
        if anywhere.secondary_clicked() && !selected {
            self.go_to_layer(index);
        }
        self.context_menu(&anywhere, Self::layer_menu);
    }

    /// Bars between neighbors with the same cel. Those further apart are only
    /// shown for the active one, or there would be too many lines.
    fn paint_links(&self, ui: &Ui, grid: &Grid, row: usize, index: usize) {
        let layer = &self.project.doc.sprite().layers()[index];
        let count = self.project.doc.sprite().frames().len();
        let (active_layer, active_frame) = self.active_cel();
        let active = index == active_layer && !layer.is_group();
        let painter = ui.painter();
        if active && layer.is_linked(active_frame) {
            let mut links = layer.links(active_frame);
            let first = links.next().unwrap_or(active_frame);
            let last = links.last().unwrap_or(first);
            let (from, to) = (grid.cell(row, first).center(), grid.cell(row, last).center());
            painter.line_segment([from, to], Stroke::new(1.0, theme::colors().accent));
        }
        for frame in grid.visible_frames(count.saturating_sub(1)) {
            if layer.are_linked(frame, frame + 1) {
                let (from, to) = (grid.cell(row, frame).center(), grid.cell(row, frame + 1).center());
                let bar = Rect::from_two_pos(from, to).expand2(vec2(0.0, 2.5));
                let same = active && layer.are_linked(frame, active_frame);
                let color = if same { theme::colors().accent } else { theme::colors().muted };
                painter.rect_filled(bar, 0.0, color);
            }
        }
    }

    fn cel(&mut self, ui: &mut Ui, rect: Rect, index: usize, frame: usize) {
        let id = ui.scope_id().with(("cel", index, frame));
        let response = ui.interact(rect, id, Sense::click_and_drag());
        let range = self.selected_cels();
        let selected = range.contains(index, frame);
        let layer = &self.project.doc.sprite().layers()[index];
        let label = t!("cels.name_and_frame", name = layer.name, frame_number = self.frame_number(frame));
        response.widget_info(|| WidgetInfo::selected(Role::Cell, true, selected, &label));

        let place = rect.shrink2(vec2(1.0, 1.0));
        let colors = theme::colors();
        let painter = ui.painter();
        let is_active = (index, frame) == self.active_cel();
        if selected && !range.is_single() {
            painter.rect_filled(place, 4.0, theme::colors().accent.gamma_multiply(0.3));
        }
        if is_active || response.hovered() {
            let color = if is_active { theme::colors().accent } else { colors.muted };
            let line = Stroke::new(1.0, color);
            painter.rect_stroke(place, CornerRadius::same(4), line, StrokeKind::Inside);
        }
        let is_group = layer.is_group();
        let blank = is_group || layer.cel(frame).is_blank();
        let opacity = f32::from(layer.cel_opacity(frame)) / 255.0;
        // While that is still to come, there is the usual dot.
        let picture = self.cel_picture_size().filter(|_| !blank).and_then(|size| {
            let space = Rect::from_center_size(rect.center(), Vec2::splat(size));
            self.paint_cel(ui, space, (index, frame), opacity)
        });
        let layer = &self.project.doc.sprite().layers()[index];
        let painter = ui.painter();
        if !is_group {
            let center = rect.center();
            let (active_layer, active_frame) = self.active_cel();
            let linked = layer.is_linked(frame);
            let same = linked && index == active_layer && layer.are_linked(frame, active_frame);
            let label = layer.cel_user_data(frame).color.map(color32);
            let own = label.or(layer.user_data.color.map(color32));
            // The bars show links as well, so its own color can stay.
            let color = if same && label.is_none() { theme::colors().accent_hover } else { own.unwrap_or(colors.text) };
            if let Some(picture) = picture {
                if own.is_some() || same {
                    painter.rect_stroke(picture, 0.0, Stroke::new(1.5, color), StrokeKind::Outside);
                }
            } else if blank {
                painter.circle(center, 2.0, colors.panel, Stroke::new(1.0, label.unwrap_or(colors.muted)));
            } else {
                // Fainter ones are fainter here too, but never gone.
                let strength = 0.35 + 0.65 * opacity;
                painter.circle_filled(center, 5.0, colors.panel);
                painter.circle_filled(center, 5.0, color.gamma_multiply(strength));
                if own.is_some() {
                    // It could be any color, even that of the panel.
                    painter.circle_stroke(center, 5.0, Stroke::new(1.0, colors.muted));
                }
            }
            let z_index = layer.z_index(frame);
            if z_index != 0 {
                // In the corner, where the bars of links do not reach.
                let place = rect.right_top() + vec2(-5.0, 0.0);
                let sign = if z_index > 0 { '+' } else { '−' };
                let text = format!("{sign}{}", z_index.unsigned_abs());
                painter.text(place, Align2::RIGHT_TOP, text, FontId::proportional(9.0), colors.text);
            }
        }

        let (pressed, shift) = ui.input(|i| (i.pointer.primary_pressed(), i.modifiers.shift));
        let grabs = !shift
            && self.reorder.is_none()
            && response.hover_pos().is_some_and(|pos| self.grabs(rect, (index, frame), pos));
        if grabs {
            ui.set_cursor_icon(CursorIcon::Grab);
        }
        if grabs && response.is_pointer_button_down_on() && pressed {
            self.reorder = Some(Reorder::MoveCels {
                grabbed: (index, frame),
                moved: false,
            });
        } else if response.is_pointer_button_down_on() && pressed && self.reorder.is_none() {
            let to = (index, frame);
            let before = self.project.cels.filter(|cels| cels.to == self.active_cel());
            let from = match before {
                Some(cels) if shift => cels.from,
                None if shift => self.active_cel(),
                _ => to,
            };
            self.select_cels(from, to);
            self.reorder = Some(Reorder::Cels);
        }
        if response.drag_started_by(PointerButton::Primary) && self.reorder.is_none() {
            self.reorder = Some(Reorder::Cels);
        }
        if response.secondary_clicked() && !selected {
            self.select_cels((index, frame), (index, frame));
        }
        self.take_timeline_keys(ui, &response, Part::Cels);
        self.context_menu(&response, |app, menu| {
            app.part_items(menu, &[Part::Cels]);
            app.cel_menu(menu);
        });
        let layer = &self.project.doc.sprite().layers()[index];
        let (opacity, z_index) = (layer.cel_opacity(frame), layer.z_index(frame));
        let mut notes = Vec::new();
        if opacity != 255 {
            notes.push(t!("cels.opacity", opacity = (f32::from(opacity) / 2.55).round()));
        }
        if z_index != 0 {
            notes.push(match (z_index > 0, z_index.unsigned_abs()) {
                (true, 1) => t!("cels.moved_in_front.one").into(),
                (true, count) => t!("cels.moved_in_front.many", count = count),
                (false, 1) => t!("cels.moved_behind.one").into(),
                (false, count) => t!("cels.moved_behind.many", count = count),
            });
        }
        let text = &layer.cel_user_data(frame).text;
        if !text.is_empty() {
            notes.push(text.clone());
        }
        let enlarged = self.timeline_settings.enlarged && !blank;
        if !is_group && (enlarged || !notes.is_empty()) && self.reorder.is_none() {
            response.on_hover_ui(|ui| {
                if enlarged {
                    self.enlarged_cel(ui, (index, frame));
                }
                if !notes.is_empty() {
                    ui.label(notes.join("\n"));
                }
            });
        }
    }

    /// Makes room for the active layer to be seen, if it is another one than
    /// before. The frames above cover at least `header`.
    pub(super) fn follow_layer(&mut self, ui: &Ui, grid: &Grid, header: f32) {
        let active = self.project.doc.active_layer();
        if self.project.shown_layer.replace(active) == Some(active) {
            return;
        }
        if let Some(row) = grid.rows.iter().position(|row| *row == active) {
            let cell = grid.cell(row, 0);
            let rows = cell.y_range();
            let rect = Rect::from_x_y_ranges(
                grid.cells.x_range(),
                egui::Rangef::new(rows.min - header, rows.max),
            );
            ui.scroll_to_rect(rect, None);
        }
    }
}

/// Scrolls on while something is dragged out of the cels.
pub(super) fn scroll_along(ui: &Ui, cells: Rect) {
    let Some(pos) = ui.input(|i| i.pointer.interact_pos()) else {
        return;
    };
    let step = |pos: f32, from: f32, to: f32| match pos {
        pos if pos < from => SCROLL_STEP,
        pos if pos > to => -SCROLL_STEP,
        _ => 0.0,
    };
    let delta = vec2(
        step(pos.x, cells.left(), cells.right()),
        step(pos.y, cells.top(), cells.bottom()),
    );
    if delta != Vec2::ZERO {
        ui.scroll_with_delta_animation(delta, egui::style::ScrollAnimation::none());
        ui.request_repaint();
    }
}
