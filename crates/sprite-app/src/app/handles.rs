//! The handles around what is selected, to scale, turn and skew it.

use std::f64::consts::PI;

use eframe::egui::{
    self, Align2, Color32, CursorIcon, Modifiers, Painter, Pos2, Rect, Response, Stroke, StrokeKind, Ui, Vec2, vec2,
};
use egui_phosphor::regular as icon;
use sprite_core::{CelRange, MAX_SIZE, Placement, Scaling};

use super::{App, Dialog, Drag, theme};
use crate::widgets::toggle_button;

const SIZE: f32 = 8.0;
/// How far outside the box they are, so that they cover no pixels.
const OFFSET: f32 = 7.0;
/// How far from the middle of a handle it can still be grabbed.
const REACH: f32 = 9.0;
/// The same for turning, around the corners.
const TURN_REACH: f32 = 26.0;
/// And for skewing, around the handles between them.
const SKEW_REACH: f32 = 20.0;
/// Shorter sides only have handles at their ends.
const SHORT: f32 = 36.0;
const PIVOT: f32 = 5.0;

/// By their direction: -1, 0 or 1 across and down.
const HANDLES: [(i8, i8); 8] = [(-1, -1), (1, -1), (1, 1), (-1, 1), (0, -1), (1, 0), (0, 1), (-1, 0)];

/// What a position around the selection is for.
#[derive(Clone, Copy, PartialEq)]
enum Part {
    Scale((i8, i8)),
    Turn,
    /// Dragging a side along itself.
    Skew((i8, i8)),
    Pivot,
}

/// The handle being dragged.
pub(super) struct HandleDrag {
    part: Part,
    /// Where it was grabbed, in pixels of the sprite.
    from: (f64, f64),
    start: Placement,
    /// The layers and frames it is about.
    cels: CelRange,
}

/// How to scale, turn and skew, for all sprites.
#[derive(Default)]
pub(super) struct Turning {
    pub(super) how: Scaling,
    /// Whether to show the pivot even before anything is turned.
    show_pivot: bool,
}

/// Whether the sides of a box are not those of the selection.
fn is_turned(placement: &Placement) -> bool {
    placement.angle != 0.0 || placement.skew != 0.0
}

/// The cursor for dragging something along a line on screen.
fn resize_cursor(along: Vec2) -> CursorIcon {
    match ((f64::from(along.angle()) / (PI / 4.0)).round() as i64).rem_euclid(4) {
        0 => CursorIcon::ResizeHorizontal,
        1 => CursorIcon::ResizeNwSe,
        2 => CursorIcon::ResizeVertical,
        _ => CursorIcon::ResizeNeSw,
    }
}

impl App {
    /// The box to show handles around, if the current tool has any.
    fn handled_box(&self) -> Option<Placement> {
        let selecting = matches!(self.drag, Some(Drag::Select(_))) || self.project.corners.is_some();
        let selecting = selecting || self.selection_settings.only_edges;
        self.project.doc.placement().filter(|_| self.tool.selects() && !selecting)
    }

    fn on_screen(&self, at: (f64, f64)) -> Pos2 {
        self.project.canvas.screen_position(at, self.canvas_rect)
    }

    /// The handles with their places on screen.
    fn box_handles(&self, placement: &Placement) -> Vec<((i8, i8), Pos2)> {
        let corner = |x, y| self.on_screen(placement.point((x, y)));
        let (across, down) = (corner(0.5, -0.5) - corner(-0.5, -0.5), corner(-0.5, 0.5) - corner(-0.5, -0.5));
        let (long, high) = (across.length() >= SHORT, down.length() >= SHORT);
        let shown = |handle: &&(i8, i8)| match handle {
            (0, _) => long,
            (_, 0) => high,
            _ => true,
        };
        let outwards = |(x, y): (i8, i8)| across.normalized() * f32::from(x) + down.normalized() * f32::from(y);
        let place = |handle: &(i8, i8)| {
            let on_box = corner(f64::from(handle.0) / 2.0, f64::from(handle.1) / 2.0);
            (*handle, on_box + outwards(*handle) * OFFSET)
        };
        HANDLES.iter().filter(shown).map(place).collect()
    }

    /// Where the pivot is in the sprite, and whether it can be seen.
    fn pivot(&self, placement: &Placement) -> ((f64, f64), bool) {
        let shown = self.turning.show_pivot || is_turned(placement);
        // While it is hidden there is no telling where it was left.
        let at = if shown { self.project.pivot } else { (0.0, 0.0) };
        (placement.point(at), shown)
    }

    fn part_at(&self, pos: Pos2) -> Option<Part> {
        let placement = self.handled_box()?;
        let (pivot, shown) = self.pivot(&placement);
        if shown && self.on_screen(pivot).distance(pos) <= PIVOT + 3.0 {
            return Some(Part::Pivot);
        }
        let handles = self.box_handles(&placement);
        let closest = handles.iter().min_by(|a, b| a.1.distance(pos).total_cmp(&b.1.distance(pos)));
        let (handle, at) = closest?;
        let distance = at.distance(pos);
        if distance <= REACH {
            return Some(Part::Scale(*handle));
        }
        let within = placement.within(self.project.canvas.position_at(pos, self.canvas_rect));
        let outside = within.0.abs() > 0.5 || within.1.abs() > 0.5;
        if !outside {
            return None;
        }
        let near = |(handle, at): &((i8, i8), Pos2)| {
            handle.0 != 0 && handle.1 != 0 && at.distance(pos) <= TURN_REACH
        };
        if (handle.0 == 0 || handle.1 == 0) && distance <= SKEW_REACH {
            return Some(Part::Skew(*handle));
        }
        handles.iter().any(near).then_some(Part::Turn)
    }

    /// The cursor over the handles, or while dragging one of them.
    pub(super) fn handle_cursor(&self, pos: Pos2) -> Option<CursorIcon> {
        let part = match &self.drag {
            Some(Drag::Handle(drag)) => drag.part,
            Some(_) => return None,
            None => self.part_at(pos)?,
        };
        Some(match part {
            // Drawn by hand, as there is none for this.
            Part::Turn => CursorIcon::None,
            Part::Pivot => CursorIcon::Move,
            Part::Scale((x, y)) => {
                let placement = self.project.doc.placement()?;
                let across = f64::from(x) * placement.width.signum();
                let down = f64::from(y) * placement.height.signum();
                let (sin, cos) = (placement.angle + down.atan2(across)).sin_cos();
                // Pixels may not be square on screen.
                let pixel = self.project.canvas.scale();
                resize_cursor(vec2(cos as f32 * pixel.x, sin as f32 * pixel.y))
            }
            Part::Skew(handle) => {
                let placement = self.project.doc.placement()?;
                let end = if handle.0 == 0 { (0.5, 0.0) } else { (0.0, 0.5) };
                resize_cursor(self.on_screen(placement.point(end)) - self.on_screen(placement.center))
            }
        })
    }

    pub(super) fn grab_handle(&self, pos: Pos2) -> Option<Drag> {
        Some(Drag::Handle(HandleDrag {
            part: self.part_at(pos)?,
            from: self.project.canvas.position_at(pos, self.canvas_rect),
            start: self.project.doc.placement()?,
            cels: self.selected_cels(),
        }))
    }

    pub(super) fn drag_handle(&mut self, drag: &HandleDrag, pos: Pos2, modifiers: Modifiers) {
        let doc = &self.project.doc;
        // A key may have gone to another frame meanwhile.
        if drag.cels != self.selected_cels() {
            return;
        }
        let (start, from) = (&drag.start, drag.from);
        let at = self.project.canvas.position_at(pos, self.canvas_rect);
        let to = match drag.part {
            Part::Pivot => {
                self.project.pivot = start.within(at);
                return;
            }
            // A click is not meant to change anything.
            _ if at == from && doc.placement() == Some(*start) => return,
            Part::Scale(handle) => {
                let fixed = if modifiers.alt {
                    let (pivot, _) = self.pivot(start);
                    start.within(pivot)
                } else {
                    (-f64::from(handle.0) / 2.0, -f64::from(handle.1) / 2.0)
                };
                start.pulled(handle, (at.0 - from.0, at.1 - from.1), fixed, modifiers.shift)
            }
            Part::Skew(handle) => {
                let (pivot, _) = self.pivot(start);
                start.skewed(handle, (at.0 - from.0, at.1 - from.1), start.within(pivot))
            }
            Part::Turn => {
                let (pivot, _) = self.pivot(start);
                let angle = |at: (f64, f64)| (at.1 - pivot.1).atan2(at.0 - pivot.0);
                let mut by = angle(at) - angle(from);
                if modifiers.shift {
                    by = Placement::even_angle(start.angle + by) - start.angle;
                }
                start.turned(pivot, by)
            }
        };
        self.project.doc.set_placement(to, self.turning.how);
    }

    pub(super) fn paint_handles(&mut self, ui: &Ui, painter: &Painter, hovered: bool) {
        let selection = self.project.doc.selection();
        let same = match (&self.project.pivot_for, selection) {
            (Some(a), Some(b)) => std::sync::Arc::ptr_eq(a, b),
            (a, b) => a.is_none() && b.is_none(),
        };
        if !same {
            // It goes along with what is selected, but not to something else.
            if !self.project.doc.is_floating() {
                self.project.pivot = (0.0, 0.0);
            }
            self.project.pivot_for = selection.cloned();
        }
        // They are around the selection there is, not the one being tried.
        let trying = matches!(self.dialog, Some(Dialog::ColorRange(_)));
        let Some(placement) = self.handled_box().filter(|_| !trying) else {
            return;
        };
        if is_turned(&placement) {
            let corners = [(-0.5, -0.5), (0.5, -0.5), (0.5, 0.5), (-0.5, 0.5)];
            let corners = corners.map(|corner| self.on_screen(placement.point(corner)));
            let line = Stroke::new(1.0, theme::ACCENT_HOVER);
            painter.add(egui::Shape::closed_line(corners.to_vec(), line));
        }
        for (_, at) in self.box_handles(&placement) {
            let rect = Rect::from_center_size(at, Vec2::splat(SIZE));
            painter.rect(rect, 2.0, Color32::WHITE, Stroke::new(1.5, theme::ACCENT), StrokeKind::Inside);
        }
        let (pivot, shown) = self.pivot(&placement);
        if shown {
            let at = self.on_screen(pivot);
            for (width, color) in [(3.0, Color32::BLACK), (1.0, Color32::WHITE)] {
                let line = Stroke::new(width, color);
                painter.circle_stroke(at, PIVOT, line);
                painter.line_segment([at - vec2(PIVOT + 3.0, 0.0), at + vec2(PIVOT + 3.0, 0.0)], line);
                painter.line_segment([at - vec2(0.0, PIVOT + 3.0), at + vec2(0.0, PIVOT + 3.0)], line);
            }
        }
        let turning = |pos: &Pos2| self.handle_cursor(*pos) == Some(CursorIcon::None);
        let pointer = ui.input(|i| i.pointer.hover_pos());
        if let Some(pos) = pointer.filter(|_| hovered).filter(turning) {
            for offset in [vec2(-1.0, 0.0), vec2(1.0, 0.0), vec2(0.0, -1.0), vec2(0.0, 1.0)] {
                let font = theme::icons(18.0);
                painter.text(pos + offset, Align2::CENTER_CENTER, icon::ARROW_CLOCKWISE, font, Color32::BLACK);
            }
            let font = theme::icons(18.0);
            painter.text(pos, Align2::CENTER_CENTER, icon::ARROW_CLOCKWISE, font, Color32::WHITE);
        }
    }

    /// The size and angle of what is selected, to be typed in.
    pub(super) fn placement_options(&mut self, ui: &mut Ui, placement: &Placement) {
        let size = (placement.width.abs().round(), placement.height.abs().round());
        let mut new = size;
        let mut angle = (placement.angle.to_degrees() * 10.0).round() / 10.0;
        let old_angle = angle;
        let field = |ui: &mut Ui, label: &str, name: &str, width: f32, value: egui::DragValue<'_>| -> Response {
            ui.spacing_mut().item_spacing.x = 5.0;
            if !label.is_empty() {
                ui.colored_label(theme::colors().muted, label);
            }
            let response = ui.add_sized(vec2(width, 28.0), value).on_hover_text(name);
            response.widget_info(|| egui::WidgetInfo::labeled(egui::accesskit::Role::SpinButton, true, name));
            ui.add_space(5.0);
            response
        };
        let pixels = |value| egui::DragValue::new(value).range(1.0..=f64::from(MAX_SIZE)).max_decimals(0);
        let degrees = egui::DragValue::new(&mut angle).range(-180.0..=180.0).max_decimals(1).suffix("°");
        let responses = [
            field(ui, "W", "Selection width", 42.0, pixels(&mut new.0)),
            field(ui, "H", "Selection height", 42.0, pixels(&mut new.1)),
            field(ui, "", "Selection angle", 56.0, degrees.speed(1.0)),
        ];
        let mut to = *placement;
        if new != size {
            let flipped = (placement.width.signum(), placement.height.signum());
            // The corner at the top left stays, or whatever it was turned into.
            to = to.resized((new.0 * flipped.0, new.1 * flipped.1), (-0.5, -0.5));
        }
        if angle != old_angle {
            let (pivot, _) = self.pivot(placement);
            to = to.turned(pivot, angle.to_radians() - placement.angle);
        }
        let hint = "Show the point to turn around, to move it";
        let turned = is_turned(placement);
        let shown = turned || self.turning.show_pivot;
        let pivot = toggle_button(ui, icon::CROSSHAIR_SIMPLE, "Pivot", hint, shown, !turned);
        if pivot.clicked() {
            self.turning.show_pivot ^= true;
        }
        let smooth = self.turning.how == Scaling::RotSprite;
        let hint = "smoother edges when scaling and turning, without new colors";
        let changed = toggle_button(ui, icon::BEZIER_CURVE, "RotSprite", hint, smooth, true).clicked();
        if changed {
            self.turning.how = if smooth { Scaling::Nearest } else { Scaling::RotSprite };
        }
        if to != *placement || (changed && self.project.doc.is_floating()) {
            self.project.doc.set_placement(to, self.turning.how);
        }
        if responses.iter().any(|field| field.drag_stopped() || field.lost_focus()) {
            self.project.doc.commit();
        }
    }
}
