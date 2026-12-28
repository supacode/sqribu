//! The selection tools, and the clipboard.

use std::{sync::Arc, time::Duration};

use eframe::egui::{
    self, Color32, ColorImage, CursorIcon, Key, Modifiers, Painter, Pos2, Stroke, Ui, ViewportCommand,
    pos2, vec2,
};
use egui_phosphor::regular as icon;
use sprite_core::{Bounds, Clip, Color, Combine, Image, MAX_RESHAPE, MAX_SIZE, Reshape, Selection, Shape};

use super::{App, Command, Drag, Tool, dialog_buttons, enter_pressed, theme};
use crate::widgets::{choices, color32, toggle_button, tolerance_field};

/// Length of the dashes around the selection, in points.
const DASH: f32 = 4.0;
/// Outlines with more lines than this are too busy to be of use.
const MAX_LINES: usize = 20_000;
/// How close to the first corner of a polygon a click closes it, in points.
const CLOSING: f32 = 5.0;

/// A selection being made.
pub(super) struct SelectDrag {
    /// Stays the same even if a key changes the tool on the way.
    tool: Tool,
    /// The cells it went through with the lasso, otherwise only the first and
    /// the last one.
    path: Vec<(i32, i32)>,
    /// Shift makes squares and circles, but not while it is still held for
    /// adding to the selection.
    shift_was_up: bool,
    /// Until the pointer moves it is a click, which selects nothing.
    moved: bool,
    before: Option<Arc<Selection>>,
    how: Combine,
}

/// Corners that have been clicked, for selecting what is between them.
pub(super) struct Polygon {
    corners: Vec<(i32, i32)>,
    /// Where the pointer was for the last corner, which may be next to it.
    clicked: (i32, i32),
    how: Combine,
    /// Pixels and tiles do not mix.
    cell_size: (i32, i32),
    /// The corners that `outline` is for, with the one at the pointer.
    shown: Vec<(i32, i32)>,
    outline: Vec<[(i32, i32); 2]>,
}

impl Polygon {
    /// The cell to use for the last corner. `even` keeps the angle of its line
    /// even.
    fn corner(&self, before: Option<&(i32, i32)>, cell: (i32, i32), even: bool) -> (i32, i32) {
        match before {
            Some(before) if even => Shape::Line.constrain(*before, cell),
            _ => cell,
        }
    }
}

/// How to move the edge of a selection.
pub(super) struct EdgeSettings {
    by: u32,
    round: bool,
}

impl Default for EdgeSettings {
    fn default() -> Self {
        Self { by: 1, round: true }
    }
}

/// What is selected being moved.
pub(super) struct MoveDrag {
    from: (i32, i32),
    /// Where the selection was.
    corner: (i32, i32),
    /// The layer and frame it is about.
    cel: (usize, usize),
    moved: bool,
}

/// The lines around a selection, kept until there is another one.
#[derive(Default)]
pub(super) struct Outline {
    selection: Option<Arc<Selection>>,
    lines: Vec<[(i32, i32); 2]>,
}

impl App {
    /// How a selection made now goes together with the one there is.
    fn combine(&self, modifiers: Modifiers) -> Combine {
        match (modifiers.shift, modifiers.alt) {
            (false, false) => self.combine,
            (true, false) => Combine::Add,
            (false, true) => Combine::Subtract,
            (true, true) => Combine::Intersect,
        }
    }

    /// Whether dragging from a position would move what is selected.
    fn would_move(&self, pos: Pos2, modifiers: Modifiers) -> bool {
        let doc = &self.project.doc;
        let (x, y) = self.project.canvas.pixel_at(pos, self.canvas_rect);
        self.combine(modifiers) == Combine::Replace
            && self.project.polygon.is_none()
            && doc.can_draw()
            && doc.selection().is_some_and(|selection| selection.contains(x, y))
    }

    pub(super) fn select_cursor(&self, pos: Pos2, modifiers: Modifiers) -> CursorIcon {
        if let Some(cursor) = self.handle_cursor(pos) {
            return cursor;
        }
        let moving = match &self.drag {
            Some(drag) => matches!(drag, Drag::Move(_)),
            None => self.would_move(pos, modifiers),
        };
        if moving { CursorIcon::Move } else { CursorIcon::Crosshair }
    }

    /// Begins what a selection tool does at a screen position.
    pub(super) fn start_selecting(&mut self, pos: Pos2, modifiers: Modifiers) -> Option<Drag> {
        if let Some(drag) = self.grab_handle(pos) {
            return Some(drag);
        }
        let from = self.cell_at(pos);
        let doc = &self.project.doc;
        if self.would_move(pos, modifiers)
            && let Some(corner) = doc.selected_corner()
        {
            return Some(Drag::Move(MoveDrag {
                from,
                corner,
                cel: (doc.active_layer(), doc.active_frame()),
                moved: false,
            }));
        }
        let how = self.combine(modifiers);
        if self.tool == Tool::Wand {
            self.select_similar(from, how);
            return None;
        }
        if self.tool == Tool::PolygonLasso {
            return self.click_corner(pos, from, how, modifiers.shift);
        }
        let mut drag = SelectDrag {
            tool: self.tool,
            path: vec![from],
            shift_was_up: !modifiers.shift,
            moved: false,
            before: doc.selection().cloned(),
            how,
        };
        if how != Combine::Replace {
            self.update_selection(&mut drag);
        }
        Some(Drag::Select(drag))
    }

    fn select_similar(&mut self, cell: (i32, i32), how: Combine) {
        let doc = &mut self.project.doc;
        let new = doc.similar(cell, self.tolerance, self.connected);
        doc.select(Selection::combine(doc.selection().map(Arc::as_ref), new, how));
        doc.commit();
    }

    fn update_selection(&mut self, drag: &mut SelectDrag) {
        drag.moved = true;
        let doc = &mut self.project.doc;
        let (from, to) = (drag.path[0], drag.path[drag.path.len() - 1]);
        let new = match drag.tool {
            Tool::Lasso => doc.polygon(&drag.path),
            Tool::EllipseMarquee => doc.ellipse(from, to),
            _ => doc.rectangle(from, to),
        };
        doc.select(Selection::combine(drag.before.as_deref(), new, drag.how));
    }

    pub(super) fn drag_selection(&mut self, drag: &mut SelectDrag, cell: (i32, i32), shift: bool) {
        drag.shift_was_up |= !shift;
        let even = shift && drag.shift_was_up && drag.tool != Tool::Lasso;
        let to = if even { Shape::Rectangle.constrain(drag.path[0], cell) } else { cell };
        if drag.path.last() == Some(&to) {
            return;
        }
        if drag.tool != Tool::Lasso {
            drag.path.truncate(1);
        }
        drag.path.push(to);
        self.update_selection(drag);
    }

    /// Adds a corner to the polygon, or finishes it with a click on the first
    /// one or a second click on the last one.
    fn click_corner(&mut self, pos: Pos2, cell: (i32, i32), how: Combine, shift: bool) -> Option<Drag> {
        let Some(polygon) = &mut self.project.polygon else {
            self.project.polygon = Some(Polygon {
                corners: vec![cell],
                clicked: cell,
                how,
                cell_size: self.project.doc.cell_size(),
                shown: Vec::new(),
                outline: Vec::new(),
            });
            return Some(Drag::Corner);
        };
        // Left from dragging a corner back to the one before it.
        polygon.corners.dedup();
        let to = polygon.corner(polygon.corners.last(), cell, shift);
        let again = std::mem::replace(&mut polygon.clicked, cell) == cell;
        if again || self.closes_polygon(pos) {
            self.finish_polygon();
            return None;
        }
        if let Some(polygon) = &mut self.project.polygon {
            polygon.corners.push(to);
        }
        Some(Drag::Corner)
    }

    /// Whether a click would go back to the first corner.
    fn closes_polygon(&self, pos: Pos2) -> bool {
        let Some(polygon) = &self.project.polygon else {
            return false;
        };
        let first = polygon.corners[0];
        polygon.corners.len() > 1
            && (self.cell_at(pos) == first || self.cell_center(first).distance(pos) <= CLOSING)
    }

    fn cell_center(&self, (x, y): (i32, i32)) -> Pos2 {
        let (width, height) = self.project.doc.cell_size();
        let bounds = Bounds {
            x: x * width,
            y: y * height,
            width,
            height,
        };
        self.project.canvas.screen_rect(bounds, self.canvas_rect).center()
    }

    /// Moves the last corner while the button is held.
    pub(super) fn drag_corner(&mut self, cell: (i32, i32), shift: bool) {
        let Some(polygon) = &mut self.project.polygon else {
            return;
        };
        // From the first one, that makes a line to the second.
        if polygon.corners.len() == 1 {
            if polygon.corners[0] == cell {
                return;
            }
            polygon.corners.push(cell);
        }
        polygon.clicked = cell;
        let last = polygon.corners.len() - 1;
        polygon.corners[last] = polygon.corner(polygon.corners.get(last - 1), cell, shift);
    }

    /// Selects what is inside of the corners. A single one is like a click with
    /// the other tools.
    fn finish_polygon(&mut self) {
        let Some(polygon) = self.project.polygon.take() else {
            return;
        };
        let doc = &mut self.project.doc;
        let click = polygon.corners.len() == 1 && polygon.how == Combine::Replace;
        let new = if click { None } else { doc.polygon(&polygon.corners) };
        doc.select(Selection::combine(doc.selection().map(Arc::as_ref), new, polygon.how));
        doc.commit();
    }

    /// Takes back the last corner of the polygon.
    pub(super) fn remove_corner(&mut self) {
        if let Some(polygon) = &mut self.project.polygon {
            polygon.corners.pop();
            match polygon.corners.last() {
                Some(last) => polygon.clicked = *last,
                None => self.project.polygon = None,
            }
        }
    }

    /// Keys that mean something else until the polygon is finished.
    pub(super) fn polygon_keys(&mut self, ctx: &egui::Context) {
        // Something else may have been switched to in the middle of it.
        let fits = |polygon: &Polygon| {
            self.tool == Tool::PolygonLasso && polygon.cell_size == self.project.doc.cell_size()
        };
        if !self.project.polygon.as_ref().is_some_and(fits) {
            self.project.polygon = None;
            return;
        }
        let busy = self.drag.is_some() || egui::Popup::is_any_open(ctx);
        if busy || ctx.memory(|m| m.focused().is_some()) {
            return;
        }
        let pressed = |key| ctx.input_mut(|i| i.consume_key(Modifiers::NONE, key));
        if pressed(Key::Escape) {
            self.project.polygon = None;
        } else if pressed(Key::Enter) {
            self.finish_polygon();
        } else if pressed(Key::Delete) || pressed(Key::Backspace) {
            self.remove_corner();
        }
    }

    /// The outline of what the polygon would select, with a corner at the
    /// pointer.
    pub(super) fn paint_polygon(&mut self, ui: &Ui, painter: &Painter, hovered: bool) {
        let (pointer, shift) = ui.input(|i| (i.pointer.hover_pos(), i.modifiers.shift));
        let pointer = pointer.filter(|_| hovered && self.drag.is_none());
        let next = pointer.map(|pos| (self.cell_at(pos), self.closes_polygon(pos)));
        let Some(polygon) = &mut self.project.polygon else {
            return;
        };
        let mut corners = polygon.corners.clone();
        let mut closes = false;
        if let Some((cell, on_first)) = next {
            closes = on_first;
            if !closes {
                corners.push(polygon.corner(corners.last(), cell, shift));
            }
        }
        if polygon.shown != corners {
            let inside = self.project.doc.polygon(&corners);
            polygon.outline = inside.map_or_else(Vec::new, |inside| inside.outline());
            polygon.shown = corners;
        }
        self.project.canvas.paint_brush(painter, self.canvas_rect, &polygon.outline);
        let first = polygon.corners[0];
        let color = if closes { theme::ACCENT } else { Color32::WHITE };
        painter.circle(self.cell_center(first), 3.5, color, Stroke::new(1.0, Color32::BLACK));
    }

    pub(super) fn reshape_dialog(&mut self, ui: &mut Ui, reshape: Reshape) -> bool {
        let enter = enter_pressed(ui.ctx());
        let (title, amount, action) = match reshape {
            Reshape::Expand => ("Expand selection", "Expand by", "Expand"),
            Reshape::Contract => ("Contract selection", "Contract by", "Contract"),
            Reshape::Border => ("Border of selection", "Width", "Select"),
        };
        ui.heading(title);
        ui.add_space(8.0);
        let label = ui.colored_label(theme::colors().muted, amount).id;
        let tiles = self.project.doc.places_tiles();
        let unit = match (tiles, self.edge.by) {
            (false, _) => " px",
            (true, 1) => " tile",
            (true, _) => " tiles",
        };
        let field = egui::DragValue::new(&mut self.edge.by).range(1..=MAX_RESHAPE).speed(0.1);
        ui.add_sized(vec2(ui.available_width(), 32.0), field.suffix(unit)).labelled_by(label);
        ui.add_space(8.0);
        ui.colored_label(theme::colors().muted, "Corners");
        let selected = usize::from(!self.edge.round);
        if let Some(choice) = choices(ui, &["Round", "Square"], Some(selected), 6.0) {
            self.edge.round = choice == 0;
        }
        ui.add_space(12.0);
        let (go, cancel) = dialog_buttons(ui, action, enter);
        if go {
            self.project.doc.reshape_selection(reshape, self.edge.by, self.edge.round);
        }
        go || cancel
    }

    pub(super) fn drag_selected(&mut self, drag: &mut MoveDrag, cell: (i32, i32)) {
        let doc = &mut self.project.doc;
        // A key may have gone to another frame meanwhile.
        if drag.cel != (doc.active_layer(), doc.active_frame()) {
            return;
        }
        drag.moved |= cell != drag.from;
        if drag.moved {
            let (x, y) = drag.corner;
            doc.move_selected((x + cell.0 - drag.from.0, y + cell.1 - drag.from.1));
        }
    }

    /// Does what a click is for, if the button was let go without moving.
    pub(super) fn finish_selecting(&mut self) {
        if let (Some(Drag::Corner), Some(polygon)) = (&self.drag, &self.project.polygon)
            && polygon.corners.len() > 3
            && polygon.corners.first() == polygon.corners.last()
        {
            self.finish_polygon();
        }
        match &self.drag {
            Some(Drag::Move(drag)) if !drag.moved && self.tool == Tool::Wand => {
                self.select_similar(drag.from, Combine::Replace);
            }
            Some(Drag::Move(MoveDrag { moved: false, .. }))
            | Some(Drag::Select(SelectDrag { moved: false, .. })) => {
                self.project.doc.select(None);
            }
            _ => {}
        }
    }

    pub(super) fn selection_options(&mut self, ui: &mut Ui) {
        ui.spacing_mut().item_spacing.x = 2.0;
        for (how, icon, label, hint) in [
            (Combine::Replace, icon::SELECTION, "New selection", ""),
            (Combine::Add, icon::UNITE, "Add to selection", "hold Shift"),
            (Combine::Subtract, icon::SUBTRACT, "Subtract from selection", "hold Alt"),
            (
                Combine::Intersect,
                icon::INTERSECT,
                "Intersect with selection",
                "hold Shift and Alt",
            ),
        ] {
            if toggle_button(ui, icon, label, hint, self.combine == how, true).clicked() {
                self.combine = how;
            }
        }
        ui.add_space(12.0);
        ui.spacing_mut().item_spacing.x = 8.0;
        if self.tool != Tool::Wand
            && self.project.polygon.is_none()
            && let Some(placement) = self.project.doc.placement()
        {
            return self.placement_options(ui, &placement);
        }
        if self.tool != Tool::Wand {
            let hint = match self.tool {
                Tool::Lasso => "Drag around what to select, or inside the selection to move it",
                Tool::PolygonLasso if self.project.polygon.is_some() => {
                    "Double-click or Enter finishes, Delete takes a corner back, Esc cancels"
                }
                Tool::PolygonLasso => "Click the corners of what to select",
                _ => "Drag to select, or inside the selection to move it",
            };
            super::tool_hint(ui, hint);
            return;
        }
        // Tiles are either the same or not.
        if !self.project.doc.places_tiles() {
            tolerance_field(ui, &mut self.tolerance);
        }
        crate::widgets::check_box(ui, &mut self.connected, "Connected")
            .on_hover_text("Only what touches, instead of everything that looks the same");
    }

    /// Dashes that move along the edges of what is selected.
    pub(super) fn paint_selection(&mut self, ui: &Ui, painter: &Painter) {
        let selection = self.project.doc.selection();
        let outline = &mut self.project.outline;
        let same = match (&outline.selection, selection) {
            (Some(a), Some(b)) => Arc::ptr_eq(a, b),
            (None, None) => true,
            _ => false,
        };
        if !same {
            outline.selection = selection.cloned();
            outline.lines = selection.map_or_else(Vec::new, |selection| selection.outline());
        }
        let Some(selection) = selection else {
            return;
        };

        let corner = |(x, y): (i32, i32)| {
            let bounds = Bounds {
                x,
                y,
                ..Bounds::default()
            };
            self.project.canvas.screen_rect(bounds, self.canvas_rect).min
        };
        let area = self.canvas_rect.expand(1.0);
        let lines = |lines: &[[(i32, i32); 2]]| -> Vec<[Pos2; 2]> {
            let lines = lines.iter().map(|line| line.map(corner));
            let visible = lines.filter(|[a, b]| egui::Rect::from_two_pos(*a, *b).intersects(area));
            visible.map(|line| line.map(|pos| area.clamp(pos))).collect()
        };
        let mut visible = lines(&outline.lines);
        if visible.len() > MAX_LINES {
            visible = Selection::rect(selection.bounds())
                .map_or_else(Vec::new, |rect| lines(&rect.outline()));
        }

        let focused = ui.input(|i| i.focused);
        let phase = if focused {
            ui.ctx().request_repaint_after(Duration::from_millis(100));
            (ui.input(|i| i.time) * 10.0) % f64::from(2.0 * DASH)
        } else {
            0.0
        };
        for [a, b] in visible {
            painter.line_segment([a, b], Stroke::new(1.0, Color32::BLACK));
            // Counted from the corner of the window, so lines continue each
            // other around corners.
            let flat = a.y == b.y;
            let (start, end, other) = if flat { (a.x, b.x, a.y) } else { (a.y, b.y, a.x) };
            let shift = other - phase as f32;
            let mut dash = ((start + shift) / (2.0 * DASH)).floor() * 2.0 * DASH - shift;
            while dash < end {
                let (from, to) = (dash.max(start), (dash + DASH).min(end));
                if from < to {
                    let ends = [from, to].map(|at| if flat { pos2(at, other) } else { pos2(other, at) });
                    painter.line_segment(ends, Stroke::new(1.0, Color32::WHITE));
                }
                dash += 2.0 * DASH;
            }
        }
    }

    // The clipboard.

    pub(super) fn copy(&mut self) {
        if let Some(clip) = self.project.doc.copy() {
            let image = clip.image();
            let size = [image.width() as usize, image.height() as usize];
            let pixels = image.pixels().as_flattened();
            self.ctx.copy_image(ColorImage::from_rgba_unmultiplied(size, pixels));
            self.clip = Some(clip);
        }
    }

    pub(super) fn cut(&mut self) {
        self.copy();
        self.project.doc.clear();
    }

    /// Asks the system for what is on the clipboard. [`Self::paste`] comes
    /// once it has answered.
    pub(super) fn request_paste(&self) {
        self.ctx.send_viewport_cmd(ViewportCommand::RequestPaste);
    }

    /// Pastes the image on the clipboard, or what was copied here last if that
    /// has something else.
    pub(super) fn paste(&mut self, image: Option<&ColorImage>) {
        self.end_drag();
        self.project.polygon = None;
        self.rename = None;
        if !self.can_run(Command::Paste) {
            return;
        }
        if let Some(image) = image {
            let known = self.clip.as_ref().is_some_and(|clip| is_same(clip.image(), image));
            if !known {
                let [width, height] = image.resolution();
                if width == 0 || height == 0 {
                    return;
                }
                if width.max(height) > MAX_SIZE as usize {
                    return self.message(format!(
                        "The copied image is {width} × {height} px. The limit is \
                         {MAX_SIZE} × {MAX_SIZE} px."
                    ));
                }
                let pixels = image.pixels().iter().map(|pixel| pixel.to_srgba_unmultiplied());
                let image = Image::from_pixels(width as u32, height as u32, pixels.collect());
                self.clip = Some(Clip::from_image(image));
            }
        }
        let Some(clip) = &self.clip else {
            return;
        };
        self.project.playback = None;
        let pixel_at = |pos| self.project.canvas.pixel_at(pos, self.canvas_rect);
        let view = Bounds::around(pixel_at(self.canvas_rect.min), pixel_at(self.canvas_rect.max));
        self.project.doc.paste(clip, view);
        // Ready for moving it into place.
        if !self.tool.selects() {
            self.tool = Tool::Marquee;
        }
        self.ctx.request_repaint();
    }
}

/// Whether an image from the clipboard is the one we put there. Systems may
/// round its colors.
fn is_same(ours: &Image, theirs: &ColorImage) -> bool {
    let size = [ours.width() as usize, ours.height() as usize];
    let close = |ours: &Color, theirs: &Color32| {
        let (ours, theirs) = (color32(*ours).to_array(), theirs.to_array());
        ours.iter().zip(theirs).all(|(a, b)| a.abs_diff(b) <= 3)
    };
    theirs.resolution() == size && ours.pixels().iter().zip(theirs.pixels()).all(|(a, b)| close(a, b))
}
