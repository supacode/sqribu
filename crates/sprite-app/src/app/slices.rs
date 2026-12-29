//! The slice tool: drawing, moving and describing slices.

use std::{collections::HashSet, path::Path};

use eframe::egui::{
    self, Align, Align2, CursorIcon, FontId, Layout, Modifiers, Painter, Pos2, Rect, Stroke, StrokeKind, Ui,
    Vec2, pos2, vec2,
};
use sprite_core::{Bounds, Region, Slice, SliceGrab, SliceKey, Sprite};

use super::{App, Command, PNG, Section, Tool, export::{Export, file_safe}, theme, tool_hint};
use crate::widgets::{check_box, color32, divider, numbers, trash_button};

/// How far from a handle the pointer may be, in points.
const REACH: f32 = 7.0;
const LIMIT: i32 = 1 << 16;

/// What dragging does to a slice.
#[derive(Clone, Copy)]
pub(super) enum Grab {
    /// Nothing is made before the pointer moves.
    Create,
    Move,
    /// Which edges move: -1 for left or top, 1 for right or bottom, else 0.
    Resize(i32, i32),
}

/// A slice being dragged.
pub(super) struct SliceDrag {
    pub(super) grab: Grab,
    /// The pixel where dragging started.
    pub(super) start: (i32, i32),
    /// The slice and how it was at the start. `None` until created.
    slice: Option<(usize, SliceKey)>,
    /// Those that go along with it.
    others: Vec<(usize, SliceKey)>,
    /// The one to select if it was only a click.
    clicked: Option<usize>,
    /// If the artwork goes along too.
    art: Option<Box<SliceGrab>>,
}

impl SliceDrag {
    /// Whether it has moved a slice, or changed its size.
    pub(super) fn is_changing(&self) -> bool {
        self.slice.is_some() && self.clicked.is_none()
    }
}

/// The part of a slice that can be exported.
pub(super) fn on_canvas(bounds: Bounds, sprite: &Sprite) -> Option<Region> {
    let within = |start: i32, length: i32, limit: u32| {
        let end = start.saturating_add(length).clamp(0, limit as i32);
        let start = start.clamp(0, limit as i32);
        (end > start).then_some((start as u32, (end - start) as u32))
    };
    let (x, width) = within(bounds.x, bounds.width, sprite.width())?;
    let (y, height) = within(bounds.y, bounds.height, sprite.height())?;
    Some(Region {
        x,
        y,
        width,
        height,
    })
}

impl App {
    /// The active one, if several are selected.
    pub(super) fn selected_slice(&self) -> Option<usize> {
        self.project.slice.filter(|i| *i < self.project.doc.sprite().slices().len())
    }

    /// What pressing the button at a position would take hold of.
    fn slice_under(&self, pos: Pos2) -> Option<(usize, SliceKey, Grab)> {
        let frame = self.project.doc.active_frame();
        let slices = self.project.doc.sprite().slices();
        let key = |i: usize| slices[i].visible_key(frame).copied();
        let screen = |key: &SliceKey| self.project.canvas.screen_rect(key.bounds, self.canvas_rect);

        // The selected ones show handles, so they go first.
        for index in self.selected_slice().into_iter().chain(self.selected_slices()) {
            if let Some(key) = key(index)
                && let Some((x, y, _)) = handles(screen(&key))
                    .into_iter()
                    .find(|(_, _, handle)| (*handle - pos).abs().max_elem() <= REACH)
            {
                return Some((index, key, Grab::Resize(x, y)));
            }
        }
        let (x, y) = self.project.canvas.pixel_at(pos, self.canvas_rect);
        (0..slices.len())
            .filter_map(|i| Some((i, key(i)?, Grab::Move)))
            .filter(|(_, key, _)| key.bounds.contains(x, y))
            // Slices inside others have to stay reachable, and so does the
            // selected one if another is as large.
            .min_by_key(|(index, key, _)| {
                let area = i64::from(key.bounds.width) * i64::from(key.bounds.height);
                (area, self.selected_slice() != Some(*index))
            })
    }

    /// What the selected slice is like on the active frame.
    pub(super) fn slice_key(&self) -> Option<SliceKey> {
        let slice = &self.project.doc.sprite().slices()[self.selected_slice()?];
        slice.key(self.project.doc.active_frame()).copied()
    }

    /// The part of the sprite that the selected slice covers.
    pub(super) fn slice_region(&self) -> Option<Region> {
        on_canvas(self.slice_key()?.bounds, self.project.doc.sprite())
    }

    pub(super) fn select_slice_at(&mut self, pos: Pos2) {
        let found = self.slice_under(pos).map(|(index, _, _)| index);
        self.activate_slice(found);
    }

    /// Leaves the others selected if it is one of them.
    fn activate_slice(&mut self, index: Option<usize>) {
        if index.is_some_and(|index| self.selected_slices().contains(&index)) {
            self.project.slice = index;
        } else {
            self.project.doc.commit();
            self.select_slices(index);
        }
    }

    /// Lets the name of the selected slice be typed.
    pub(super) fn rename_slice(&mut self) {
        self.layout.set_open(Section::Slices, true);
        self.project.focus_slice_name = true;
    }

    pub(super) fn duplicate_slice(&mut self) {
        let copies = self.project.doc.duplicate_slices(&self.selected_slices());
        self.select_slices(copies);
    }

    pub(super) fn toggle_nine_slice(&mut self) {
        if let Some(before) = self.slice_key() {
            let mut key = before;
            key.center = match key.center {
                Some(_) => None,
                None => Some(middle(key.bounds)),
            };
            self.change_slices(&before, &key);
            self.project.doc.commit();
        }
    }

    pub(super) fn toggle_pivot(&mut self) {
        if let Some(before) = self.slice_key() {
            let mut key = before;
            key.pivot = match key.pivot {
                Some(_) => None,
                None => Some((key.bounds.width / 2, key.bounds.height / 2)),
            };
            self.change_slices(&before, &key);
            self.project.doc.commit();
        }
    }

    pub(super) fn change_slice_from_here(&mut self) {
        self.project.doc.add_slice_keys(&self.selected_slices());
    }

    pub(super) fn export_slice(&mut self) {
        if let (Some(index), Some(_)) = (self.selected_slice(), self.slice_region()) {
            let name = file_safe(&self.project.doc.sprite().slices()[index].name);
            if let Some(path) = self.ask_where(&format!("-{name}"), "PNG image", PNG) {
                self.write_slice(&path);
            }
        }
    }

    /// Writes the selected slice as a PNG.
    pub fn write_slice(&mut self, path: &Path) {
        if let Some(slice) = self.selected_slice() {
            let frame = self.project.doc.active_frame();
            self.export_to(Export::Slice { slice, frame }, path, &HashSet::new(), false);
        }
    }

    pub(super) fn delete_slice(&mut self) {
        self.project.doc.remove_slices(&self.selected_slices());
        self.select_slices([]);
        self.project.slice_name = None;
    }

    pub(super) fn slice_cursor(&self, pos: Pos2) -> CursorIcon {
        match self.slice_under(pos).map(|(_, _, grab)| grab) {
            Some(Grab::Move) => CursorIcon::Move,
            Some(Grab::Resize(0, _)) => CursorIcon::ResizeVertical,
            Some(Grab::Resize(_, 0)) => CursorIcon::ResizeHorizontal,
            Some(Grab::Resize(x, y)) if x == y => CursorIcon::ResizeNwSe,
            Some(Grab::Resize(..)) => CursorIcon::ResizeNeSw,
            _ => CursorIcon::Crosshair,
        }
    }

    pub(super) fn grab_slice(&mut self, pos: Pos2, modifiers: Modifiers) -> SliceDrag {
        let start = self.project.canvas.pixel_at(pos, self.canvas_rect);
        let mut found = self.slice_under(pos);
        let mut clicked = None;
        let mut grab = found.map_or(Grab::Create, |(_, _, grab)| grab);
        match found {
            Some((index, ..)) if modifiers.shift => {
                grab = Grab::Move;
                self.click_slice(index, modifiers, false);
                // Those that are left do not move with one that was let go of.
                found = found.filter(|_| self.selected_slices().contains(&index));
            }
            Some((index, _, Grab::Move)) => {
                self.activate_slice(Some(index));
                clicked = Some(index);
            }
            _ => self.activate_slice(found.map(|(index, ..)| index)),
        }
        let slice = found.map(|(index, key, _)| (index, key));
        let others = self.selected_slice_keys().into_iter();
        let others = others.filter(|(index, key)| !key.bounds.is_empty() && Some(*index) != slice.map(|(index, _)| index));
        let others = others.collect();
        let art = if self.move_slice_art && slice.is_some() && matches!(grab, Grab::Move) {
            self.project.doc.grab_slices(&self.selected_slices(), &self.selected_layers()).map(Box::new)
        } else {
            None
        };
        SliceDrag { grab, start, slice, others, clicked, art }
    }

    pub(super) fn slice_options(&mut self, ui: &mut Ui) {
        check_box(ui, &mut self.move_slice_art, "Move artwork")
            .on_hover_text("Dragging a slice takes along what the selected layers have there");
        ui.add_space(8.0);
        tool_hint(ui, "Drag to make a slice, or to move and resize one. Shift selects several");
    }

    /// When the button is let go of.
    pub(super) fn drop_slice(&mut self, drag: &SliceDrag) {
        if let Some(index) = drag.clicked {
            self.select_slices([index]);
        }
    }

    pub(super) fn drag_slice(&mut self, drag: &mut SliceDrag, pixel: (i32, i32)) {
        drag.clicked = drag.clicked.filter(|_| pixel == drag.start);
        let grid = self.snap_grid();
        let sprite = self.project.doc.sprite();
        let inside = |(x, y): (i32, i32)| {
            (
                x.clamp(0, sprite.width() as i32 - 1),
                y.clamp(0, sprite.height() as i32 - 1),
            )
        };
        let (from, to) = grid.map_or((drag.start, pixel), |grid| grid.snap_box(drag.start, pixel));
        let new = Bounds::around(inside(from), inside(to));
        let Some((index, before)) = drag.slice else {
            if pixel != drag.start && matches!(drag.grab, Grab::Create) {
                let index = self.project.doc.add_slice(new);
                self.select_slices([index]);
                let key = self.project.doc.sprite().slices()[index].keys()[0];
                drag.slice = Some((index, key));
            }
            return;
        };
        let delta = (pixel.0 - drag.start.0, pixel.1 - drag.start.1);
        // Brings the edge that is dragged onto the grid.
        let delta = grid.map_or(delta, |grid| {
            let Bounds { x, y, width, height } = before.bounds;
            let edge = match drag.grab {
                Grab::Resize(across, down) => {
                    (if across > 0 { x + width } else { x }, if down > 0 { y + height } else { y })
                }
                _ => (x, y),
            };
            let to = grid.closest((edge.0 + delta.0, edge.1 + delta.1));
            (to.0 - edge.0, to.1 - edge.1)
        });
        if let Some(art) = &mut drag.art {
            return self.project.doc.move_slices(art, delta);
        }
        let changed = |(index, before): (usize, SliceKey)| {
            let bounds = match drag.grab {
                Grab::Create => new,
                Grab::Move => Bounds {
                    x: before.bounds.x + delta.0,
                    y: before.bounds.y + delta.1,
                    ..before.bounds
                },
                Grab::Resize(x, y) => resized(before.bounds, (x, y), delta),
            };
            (index, SliceKey { bounds, ..before })
        };
        let all = std::iter::once((index, before)).chain(drag.others.iter().copied());
        let keys: Vec<_> = all.map(changed).collect();
        self.project.doc.set_slice_keys(&keys);
    }

    pub(super) fn paint_slices(&self, painter: &Painter) {
        let frame = self.project.doc.active_frame();
        // Only that tool can do something with the selected ones.
        let marked = if self.tool == Tool::Slice { self.selected_slices() } else { Vec::new() };
        for (index, slice) in self.project.doc.sprite().slices().iter().enumerate() {
            let selected = marked.contains(&index);
            if let Some(key) = slice.visible_key(frame) {
                self.paint_slice(painter, slice, key, selected);
            }
        }
    }

    fn paint_slice(&self, painter: &Painter, slice: &Slice, key: &SliceKey, selected: bool) {
        let color = color32(slice.color);
        let rect = self.project.canvas.screen_rect(key.bounds, self.canvas_rect);
        let line = Stroke::new(if selected { 2.0 } else { 1.0 }, color);
        painter.rect_stroke(rect, 0.0, line, StrokeKind::Outside);

        let absolute = |(x, y): (i32, i32), width, height| {
            let bounds = Bounds {
                x: key.bounds.x + x,
                y: key.bounds.y + y,
                width,
                height,
            };
            self.project.canvas.screen_rect(bounds, self.canvas_rect)
        };
        if let Some(center) = key.center {
            let center = absolute((center.x, center.y), center.width, center.height);
            let thin = Stroke::new(1.0, color.gamma_multiply(0.7));
            for x in [center.left(), center.right()] {
                painter.vline(x, rect.y_range(), thin);
            }
            for y in [center.top(), center.bottom()] {
                painter.hline(rect.x_range(), y, thin);
            }
        }
        if let Some(pivot) = key.pivot {
            let center = absolute(pivot, 1, 1).center();
            for (width, color) in [(4.0, egui::Color32::BLACK), (2.0, color)] {
                let line = Stroke::new(width, color);
                painter.hline(center.x - 7.0..=center.x + 7.0, center.y, line);
                painter.vline(center.x, center.y - 7.0..=center.y + 7.0, line);
            }
        }

        let font = FontId::proportional(11.0);
        let galley = painter.layout_no_wrap(slice.name.clone(), font, theme::INK);
        let label = Align2::LEFT_BOTTOM
            .anchor_size(rect.left_top() - vec2(line.width, 1.0), galley.size() + vec2(8.0, 2.0));
        painter.rect_filled(label, 2.0, color);
        painter.galley(label.min + vec2(4.0, 1.0), galley, theme::INK);

        if selected {
            for (_, _, handle) in handles(rect) {
                let square = Rect::from_center_size(handle, Vec2::splat(7.0));
                painter.rect_filled(square, 1.0, egui::Color32::WHITE);
                painter.rect_stroke(square, 1.0, Stroke::new(1.0, color), StrokeKind::Inside);
            }
        }
    }

    pub(super) fn slices_buttons(&mut self, ui: &mut Ui) {
        let selected = self.selected_slices().len();
        let count = self.project.doc.sprite().slices().len();
        ui.add_space(6.0);
        let text = match (selected, count) {
            (_, 1) => "1 slice".into(),
            (0 | 1, _) => format!("{count} slices"),
            _ => format!("{selected} of {count} slices"),
        };
        ui.colored_label(theme::colors().muted, text);
        if trash_button(ui, if selected > 1 { "Delete selected slices" } else { "Delete slice" }, selected > 0) {
            self.delete_slice();
        }
    }

    pub(super) fn slices_section(&mut self, ui: &mut Ui) {
        let selected = self.selected_slices();
        if self.project.doc.sprite().slices().is_empty() {
            let hint = "Drag on the canvas with the slice tool to mark a part of the sprite.";
            ui.colored_label(theme::colors().muted, hint);
            return;
        }
        egui::ScrollArea::vertical()
            .id_salt("slices")
            .max_height(150.0)
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 2.0;
                ui.visuals_mut().selection.bg_fill = theme::colors().raised;
                ui.with_layout(Layout::top_down_justified(Align::Min), |ui| {
                    for index in 0..self.project.doc.sprite().slices().len() {
                        let slice = &self.project.doc.sprite().slices()[index];
                        let text = slice.text.clone();
                        let button = egui::Button::selectable(selected.contains(&index), &slice.name)
                            .truncate()
                            .min_size(vec2(0.0, 28.0));
                        let response = ui.add(button);
                        if response.clicked() {
                            self.click_slice(index, ui.input(|i| i.modifiers), true);
                        } else if response.secondary_clicked() {
                            self.activate_slice(Some(index));
                        }
                        self.context_menu(&response, Self::slice_menu);
                        if !text.is_empty() {
                            response.on_hover_text(text);
                        }
                    }
                });
            });
        if let Some(index) = self.selected_slice() {
            divider(ui);
            self.slice_fields(ui, index);
        }
    }

    fn slice_name_field(&mut self, ui: &mut Ui, index: usize) {
        let slice = &self.project.doc.sprite().slices()[index];
        let typing = self.project.slice_name.take().filter(|(i, _)| *i == index);
        let mut name = typing.map_or_else(|| slice.name.clone(), |(_, name)| name);
        let edit = egui::TextEdit::singleline(&mut name)
            .char_limit(200)
            .hint_text("Slice name")
            .desired_width(f32::INFINITY);
        // Named after the slice, so that selecting another one ends editing.
        let response = ui.add(edit.id_salt(("slice name", index)));
        if std::mem::take(&mut self.project.focus_slice_name) {
            response.request_focus();
        }
        if response.has_focus() {
            self.project.slice_name = Some((index, name));
        } else if response.lost_focus() && !name.trim().is_empty() {
            self.project.doc.rename_slice(index, name.trim());
        }
    }

    fn slice_fields(&mut self, ui: &mut Ui, index: usize) {
        let which = self.selected_slices();
        if which.len() == 1 {
            self.slice_name_field(ui, index);
        } else {
            let text = format!("{} slices, changed together", which.len());
            ui.colored_label(theme::colors().muted, text);
        }
        let Some(before) = self.slice_key() else {
            ui.colored_label(theme::colors().muted, "Not on this frame yet.");
            return;
        };
        let mut key = before;
        let bounds = &mut key.bounds;
        numbers(
            ui,
            &mut [
                ("X", &mut bounds.x, -LIMIT..=LIMIT),
                ("Y", &mut bounds.y, -LIMIT..=LIMIT),
                ("W", &mut bounds.width, 0..=LIMIT),
                ("H", &mut bounds.height, 0..=LIMIT),
            ],
        );
        let (width, height) = (key.bounds.width, key.bounds.height);

        let mut nine = key.center.is_some();
        check_box(ui, &mut nine, "9-slice")
            .on_hover_text("Marks the middle part that stretches");
        key.center = nine.then(|| key.center.unwrap_or(middle(key.bounds)));
        if let Some(center) = &mut key.center {
            numbers(
                ui,
                &mut [
                    ("X", &mut center.x, 0..=width.max(0)),
                    ("Y", &mut center.y, 0..=height.max(0)),
                    ("W", &mut center.width, 0..=width.max(0)),
                    ("H", &mut center.height, 0..=height.max(0)),
                ],
            );
        }

        let mut pivot = key.pivot.is_some();
        check_box(ui, &mut pivot, "Pivot")
            .on_hover_text("Marks the point it turns around or stands on");
        key.pivot = pivot.then(|| key.pivot.unwrap_or((width / 2, height / 2)));
        if let Some((x, y)) = &mut key.pivot {
            numbers(ui, &mut [("X", x, -LIMIT..=LIMIT), ("Y", y, -LIMIT..=LIMIT)]);
        }
        self.change_slices(&before, &key);

        if self.project.doc.sprite().frames().len() > 1 {
            ui.add_space(4.0);
            if which.len() == 1 {
                let text = format!("Set on frame {}, lasts until changed.", self.frame_number(key.frame));
                ui.colored_label(theme::colors().muted, text);
            }
            let button = egui::Button::new("Change from this frame on");
            if ui
                .add_enabled(self.can_run(Command::ChangeSliceFromHere), button)
                .on_hover_text("Lets the slice move or resize during the animation")
                .clicked()
            {
                self.change_slice_from_here();
            }
        }
    }
}

/// The part of a slice that stretches, unless chosen otherwise.
pub(super) fn middle(bounds: Bounds) -> Bounds {
    let (width, height) = (bounds.width, bounds.height);
    Bounds {
        x: width / 3,
        y: height / 3,
        width: width - 2 * (width / 3),
        height: height - 2 * (height / 3),
    }
}

/// The corners and edge middles of a rectangle, with the edges they move.
fn handles(rect: Rect) -> [(i32, i32, Pos2); 8] {
    let at = |x: i32, y: i32| {
        let along = |side: i32, range: egui::Rangef| match side {
            -1 => range.min,
            0 => range.center(),
            _ => range.max,
        };
        (x, y, pos2(along(x, rect.x_range()), along(y, rect.y_range())))
    };
    [
        at(-1, -1),
        at(1, -1),
        at(-1, 1),
        at(1, 1),
        at(0, -1),
        at(0, 1),
        at(-1, 0),
        at(1, 0),
    ]
}

/// Moves some edges, leaving at least one pixel.
fn resized(bounds: Bounds, (x, y): (i32, i32), delta: (i32, i32)) -> Bounds {
    let axis = |start: i32, length: i32, side: i32, delta: i32| match side {
        -1 => {
            let delta = delta.min(length - 1);
            (start + delta, length - delta)
        }
        0 => (start, length),
        _ => (start, (length + delta).max(1)),
    };
    let (left, width) = axis(bounds.x, bounds.width, x, delta.0);
    let (top, height) = axis(bounds.y, bounds.height, y, delta.1);
    Bounds {
        x: left,
        y: top,
        width,
        height,
    }
}
