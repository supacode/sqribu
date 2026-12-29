//! What is made by clicking one point after the other: polygons to draw or
//! select, and curves.

use std::sync::Arc;

use eframe::egui::{self, Color32, Key, Modifiers, Painter, Pos2, Stroke, Ui};
use sprite_core::{Bounds, Combine, Selection, Shape};

use super::{App, Drag, Tool, theme};

/// How close to the first corner of a polygon a click closes it, in points.
const CLOSING: f32 = 5.0;
/// Two ends, and two points that it bends towards.
const CURVE_POINTS: usize = 4;

pub(super) const CORNERS_HINT: &str =
    "Double-click or Enter finishes, Delete takes a corner back, Esc cancels";

/// The points that have been clicked. Nothing changes until there are enough.
pub(super) struct Corners {
    /// What they are for.
    tool: Tool,
    corners: Vec<(i32, i32)>,
    /// Where the pointer was for the last corner, which may be next to it.
    clicked: (i32, i32),
    /// For selecting.
    how: Combine,
    /// Whether to draw with the color of the right button.
    pub(super) secondary: bool,
    /// Pixels and tiles do not mix.
    cell_size: (i32, i32),
    /// The corners with the one at the pointer, the size and angle of the brush
    /// and whether it is filled, that the rest is for.
    shown: (Vec<(i32, i32)>, (i32, i32), bool),
    outline: Vec<[(i32, i32); 2]>,
    parts: Vec<Bounds>,
}

impl Corners {
    /// The cell to use for the corner after some others. `even` keeps the angle
    /// of its line even.
    fn corner(&self, before: &[(i32, i32)], cell: (i32, i32), even: bool) -> (i32, i32) {
        // The other points of a curve are not on a line.
        let on_line = self.tool != Tool::Curve || before.len() == 1;
        match before.last() {
            Some(before) if even && on_line => Shape::Line.constrain(*before, cell),
            _ => cell,
        }
    }
}

impl App {
    /// Adds a corner, or finishes with a click on the first one or a second
    /// click on the last one.
    pub(super) fn click_corner(
        &mut self,
        pos: Pos2,
        cell: (i32, i32),
        how: Combine,
        shift: bool,
        secondary: bool,
    ) -> Option<Drag> {
        if self.project.corners.is_none() {
            if !self.tool.selects() && !self.project.doc.can_draw() {
                return None;
            }
            self.project.corners = Some(Corners {
                tool: self.tool,
                corners: vec![cell],
                clicked: cell,
                how,
                secondary,
                cell_size: self.project.doc.cell_size(),
                shown: (Vec::new(), (0, 0), false),
                outline: Vec::new(),
                parts: Vec::new(),
            });
            return Some(Drag::Corner);
        }
        let closes = self.closes_corners(pos);
        let made = self.project.corners.as_mut()?;
        // Left from dragging a corner back to the one before it.
        made.corners.dedup();
        let to = made.corner(&made.corners, cell, shift);
        let again = std::mem::replace(&mut made.clicked, cell) == cell;
        if again || closes {
            self.finish_corners();
            return None;
        }
        made.corners.push(to);
        Some(Drag::Corner)
    }

    /// Whether a click would go back to the first corner.
    fn closes_corners(&self, pos: Pos2) -> bool {
        let Some(made) = self.project.corners.as_ref().filter(|made| made.tool != Tool::Curve) else {
            return false;
        };
        let first = made.corners[0];
        made.corners.len() > 1
            && (self.cell_at(pos) == first || self.cell_center(first).distance(pos) <= CLOSING)
    }

    pub(super) fn cell_center(&self, (x, y): (i32, i32)) -> Pos2 {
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
        let Some(made) = &mut self.project.corners else {
            return;
        };
        // From the first one, that makes a line to the second.
        if made.corners.len() == 1 {
            if made.corners[0] == cell {
                return;
            }
            made.corners.push(cell);
        }
        made.clicked = cell;
        let last = made.corners.len() - 1;
        made.corners[last] = made.corner(&made.corners[..last], cell, shift);
    }

    /// Finishes if the corner that was let go of is the last one needed.
    pub(super) fn release_corner(&mut self) {
        let Some(made) = &self.project.corners else {
            return;
        };
        let count = made.corners.len();
        let complete = match made.tool {
            Tool::Curve => count == CURVE_POINTS,
            _ => count > 3 && made.corners.first() == made.corners.last(),
        };
        if complete {
            self.finish_corners();
        }
    }

    fn finish_corners(&mut self) {
        let Some(made) = self.project.corners.take() else {
            return;
        };
        let pixel = self.pixel(made.secondary);
        self.dip_ink(made.secondary);
        let doc = &mut self.project.doc;
        match made.tool {
            Tool::Curve => doc.draw_curve(&made.corners, self.brush_size, pixel),
            Tool::Polygon => {
                doc.draw_polygon(&made.corners, self.brush_size, self.fill_polygons, pixel);
            }
            _ => {
                // A single one is like a click with the other tools.
                let click = made.corners.len() == 1 && made.how == Combine::Replace;
                let new = if click { None } else { doc.polygon(&made.corners) };
                doc.select(Selection::combine(doc.selection().map(Arc::as_ref), new, made.how));
            }
        }
        doc.commit();
    }

    /// Takes back the last corner.
    pub(super) fn remove_corner(&mut self) {
        if let Some(made) = &mut self.project.corners {
            made.corners.pop();
            match made.corners.last() {
                Some(last) => made.clicked = *last,
                None => self.project.corners = None,
            }
        }
    }

    /// Keys that mean something else until it is finished.
    pub(super) fn corner_keys(&mut self, ctx: &egui::Context) {
        // Something else may have been switched to in the middle of it.
        let fits = |made: &Corners| {
            self.tool == made.tool && made.cell_size == self.project.doc.cell_size()
        };
        if !self.project.corners.as_ref().is_some_and(fits) {
            self.project.corners = None;
            return;
        }
        let busy = self.drag.is_some() || egui::Popup::is_any_open(ctx);
        if busy || ctx.memory(|m| m.focused().is_some()) {
            return;
        }
        let pressed = |key| ctx.input_mut(|i| i.consume_key(Modifiers::NONE, key));
        if pressed(Key::Escape) {
            self.project.corners = None;
        } else if pressed(Key::Enter) {
            self.finish_corners();
        } else if pressed(Key::Delete) || pressed(Key::Backspace) {
            self.remove_corner();
        }
    }

    pub(super) fn curve_hint(&self) -> &'static str {
        match self.project.corners.as_ref().map(|made| made.corners.len()) {
            None => "Drag a line, then click twice to bend it",
            Some(1) => "Click where it ends. Shift for even steps",
            Some(2) => "Click to bend the start, or press Enter for a straight line",
            Some(_) => "Click to bend the end, or press Enter to finish",
        }
    }

    /// What it would be with a corner at the pointer: the outline of a
    /// selection, or the pixels.
    pub(super) fn paint_corners(&mut self, ui: &Ui, painter: &Painter, hovered: bool) {
        let (pointer, shift) = ui.input(|i| (i.pointer.hover_pos(), i.modifiers.shift));
        let next = pointer.filter(|_| hovered && self.drag.is_none());
        let next = next.map(|pos| (self.cell_at(pos), self.closes_corners(pos)));
        let Some(mut made) = self.project.corners.take() else {
            return;
        };
        let mut corners = made.corners.clone();
        let mut closes = false;
        if let Some((cell, on_first)) = next {
            closes = on_first;
            if !closes {
                corners.push(made.corner(&corners, cell, shift));
            }
        }
        let doc = &self.project.doc;
        let selects = made.tool.selects();
        let shown = (corners, self.brush_look(), self.fill_polygons);
        if made.shown != shown {
            let (corners, _, filled) = &shown;
            let size = &self.brush_size;
            match made.tool {
                Tool::Curve => made.parts = doc.curve_preview(corners, *size),
                Tool::Polygon => made.parts = doc.polygon_preview(corners, *size, *filled),
                _ => {
                    let inside = doc.polygon(corners);
                    made.outline = inside.map_or_else(Vec::new, |inside| inside.outline());
                }
            }
            made.shown = shown;
        }
        if selects {
            self.project.canvas.paint_brush(painter, self.canvas_rect, &made.outline, self.display.cursor.color());
        } else {
            let around = pointer.unwrap_or(self.canvas_rect.center());
            let around = self.project.canvas.pixel_at(around, self.canvas_rect);
            let color = self.preview_color(made.secondary);
            self.paint_cells(painter, &made.parts, around, color);
        }
        let line = Stroke::new(1.0, Color32::BLACK);
        // Curves have no corners to go back to, but points that are not on them.
        let handles = if made.tool == Tool::Curve { &made.corners[..] } else { &made.corners[..1] };
        for corner in handles {
            let color = if closes { theme::colors().accent } else { Color32::WHITE };
            painter.circle(self.cell_center(*corner), 3.5, color, line);
        }
        self.project.corners = Some(made);
    }
}
