//! The grid below the frames that shows what each layer has on them.

use eframe::egui::{
    self, Align2, CornerRadius, FontId, PointerButton, Pos2, Rect, Sense, Stroke, StrokeKind, Ui,
    UiBuilder, Vec2, WidgetInfo, accesskit::Role, pos2, vec2,
};
use egui_phosphor::regular as icon;
use sprite_core::CelRange;

use super::{App, Reorder, theme};
use crate::widgets::small_icon;

pub(super) const ROW: f32 = 24.0;
/// How much further in each group moves its contents, up to a few.
const INDENT: f32 = 8.0;
const MAX_INDENT: u16 = 5;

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
    /// The layers from top to bottom.
    pub(super) rows: Vec<usize>,
}

impl Grid {
    fn cell(&self, row: usize, frame: usize) -> Rect {
        let min = self.corner + vec2(frame as f32 * self.pitch, row as f32 * ROW);
        Rect::from_min_size(min, vec2(self.pitch, ROW))
    }

    /// The rows that can be seen.
    fn visible_rows(&self) -> std::ops::Range<usize> {
        let row = |y: f32| ((y - self.corner.y) / ROW).max(0.0);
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
        let at = (pos - self.corner).max(Vec2::ZERO);
        let row = ((at.y / ROW) as usize).min(self.rows.len().checked_sub(1)?);
        Some((self.rows[row], ((at.x / self.pitch) as usize).min(count - 1)))
    }
}

impl App {
    fn active_cel(&self) -> (usize, usize) {
        (self.project.doc.active_layer(), self.project.doc.active_frame())
    }

    /// The cels that commands are for: those selected together, or the active
    /// one. Going to another one by other means ends the selection.
    pub fn selected_cels(&self) -> CelRange {
        let active = self.active_cel();
        let selection = self.project.cels.filter(|selection| {
            selection.to == active && selection.range.fits(self.project.doc.sprite())
        });
        selection.map_or(CelRange::between(active, active), |selection| selection.range)
    }

    /// Selects everything from `from` to `to`, which becomes the active cel.
    fn select_cels(&mut self, from: (usize, usize), to: (usize, usize)) {
        self.project.playback = None;
        self.project.doc.select_layer(to.0);
        self.project.doc.select_frame(to.1);
        let range = CelRange::between(from, to);
        self.project.cels = Some(CelSelection { range, from, to });
    }

    pub(super) fn duplicate_cels(&mut self, linked: bool) {
        self.project.playback = None;
        let copies = self.project.doc.duplicate_cels(&self.selected_cels(), linked);
        self.show_timeline(true);
        self.project.scroll_to_frame = true;
        let to = self.active_cel();
        // The active one is at a corner, so this is the opposite one.
        let other = |range: std::ops::RangeInclusive<usize>, at: usize| {
            if at == *range.end() { *range.start() } else { *range.end() }
        };
        let from = (other(copies.layers(), to.0), other(copies.frames(), to.1));
        self.project.cels = Some(CelSelection { range: copies, from, to });
    }

    pub(super) fn cel_grid(&mut self, ui: &mut Ui, grid: &Grid) {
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
        if let Some(Reorder::Cels) = self.reorder
            && let Some(pos) = ui.input(|i| i.pointer.interact_pos())
            && let Some(to) = grid.closest(pos, count)
            && to != self.active_cel()
            && let Some(selection) = self.project.cels
        {
            self.select_cels(selection.from, to);
        }
    }

    /// The layer that a row is about.
    fn cel_name(&mut self, ui: &mut Ui, grid: &Grid, row: usize, index: usize) {
        let layer = &self.project.doc.sprite().layers()[index];
        let (name, level, continuous) = (layer.name.clone(), layer.level, layer.continuous);
        let is_group = layer.is_group();
        let selected = index == self.project.doc.active_layer();
        let showing = self.project.doc.sprite().is_visible(index);
        let top = grid.cell(row, 0).top();
        let rect = Rect::from_min_size(pos2(grid.names.left(), top), vec2(grid.names.width() - 6.0, ROW));

        let id = ui.scope_id().with(("name", index));
        let response = ui.interact(rect, id, Sense::click());
        let label = format!("Cels of {name}");
        response.widget_info(|| WidgetInfo::selected(Role::ListItem, true, selected, &label));
        if response.is_pointer_button_down_on() && !selected {
            self.project.doc.select_layer(index);
        }
        if selected || response.hovered() {
            let colors = theme::colors();
            let fill = if selected { colors.raised } else { colors.line };
            ui.painter().rect_filled(rect.shrink2(vec2(0.0, 1.0)), 4.0, fill);
        }

        let mut text = rect;
        text.min.x += 8.0 + f32::from(level.min(MAX_INDENT)) * INDENT;
        text.max.x -= 26.0;
        let mut anywhere = response.clone();
        if !is_group && (continuous || response.contains_pointer()) {
            let place = Rect::from_center_size(pos2(rect.right() - 13.0, rect.center().y), Vec2::splat(22.0));
            let label = if continuous {
                format!("Stop linking new frames on {name}")
            } else {
                format!("Link new frames on {name}")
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
        if anywhere.secondary_clicked() {
            self.project.doc.select_layer(index);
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
            painter.line_segment([from, to], Stroke::new(1.0, theme::ACCENT));
        }
        for frame in grid.visible_frames(count.saturating_sub(1)) {
            if layer.are_linked(frame, frame + 1) {
                let (from, to) = (grid.cell(row, frame).center(), grid.cell(row, frame + 1).center());
                let bar = Rect::from_two_pos(from, to).expand2(vec2(0.0, 2.5));
                let same = active && layer.are_linked(frame, active_frame);
                let color = if same { theme::ACCENT } else { theme::colors().muted };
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
        let label = format!("{}, frame {}", layer.name, frame + 1);
        response.widget_info(|| WidgetInfo::selected(Role::Cell, true, selected, &label));

        let place = rect.shrink2(vec2(1.0, 1.0));
        let colors = theme::colors();
        let painter = ui.painter();
        let is_active = (index, frame) == self.active_cel();
        if selected && !range.is_single() {
            painter.rect_filled(place, 4.0, theme::ACCENT.gamma_multiply(0.3));
        }
        if is_active || response.hovered() {
            let color = if is_active { theme::ACCENT } else { colors.muted };
            let line = Stroke::new(1.0, color);
            painter.rect_stroke(place, CornerRadius::same(4), line, StrokeKind::Inside);
        }
        if !layer.is_group() {
            let center = rect.center();
            let (active_layer, active_frame) = self.active_cel();
            let linked = layer.is_linked(frame);
            let same = linked && index == active_layer && layer.are_linked(frame, active_frame);
            let color = if same { theme::ACCENT_HOVER } else { colors.text };
            if layer.cel(frame).is_blank() {
                painter.circle(center, 2.0, colors.panel, Stroke::new(1.0, colors.muted));
            } else {
                // Fainter ones are fainter here too, but never gone.
                let strength = 0.35 + 0.65 * f32::from(layer.cel_opacity(frame)) / 255.0;
                painter.circle_filled(center, 5.0, colors.panel);
                painter.circle_filled(center, 5.0, color.gamma_multiply(strength));
            }
        }

        let (pressed, shift) = ui.input(|i| (i.pointer.primary_pressed(), i.modifiers.shift));
        if response.is_pointer_button_down_on() && pressed && self.reorder.is_none() {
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
        self.context_menu(&response, Self::cel_menu);
        let layer = &self.project.doc.sprite().layers()[index];
        let opacity = layer.cel_opacity(frame);
        if !layer.is_group() && opacity != 255 {
            let percent = (f32::from(opacity) / 2.55).round();
            response.on_hover_text(format!("Opacity {percent}%"));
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
