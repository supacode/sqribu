//! The wheel of hues, which get paler to the middle, and the colours that go
//! together on it.

use eframe::egui::{
    Mesh, Pos2, Rect, Response, Sense, Shape, Stroke, Ui, UiBuilder, Vec2, lerp, pos2,
    vec2,
};
use sprite_core::Color;

use super::{
    ColorPicker, HEIGHT, name, opaque, paint_knob,
    shade::from_hsv,
    strip_picks, track,
    view::{View, on_circle},
};
use crate::{
    theme,
    widgets::swatch,
};

const GAP: f32 = 8.0;
const HUES: usize = 12;
/// White, and the steps from there.
const RINGS: usize = 6;
/// Puts green on top.
const TURN: f64 = -30.0;

impl ColorPicker {
    /// Returns whether it changed the colour, and the swatches of a harmony.
    pub(super) fn wheel(&mut self, ui: &mut Ui, color: Color) -> (bool, Vec<(Response, Color)>) {
        let view = self.view;
        let count = view.harmony().places().len();
        let count = if count > 1 { count as f32 } else { 0.0 };
        let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), HEIGHT), Sense::hover());
        // As large as there is room for next to the wheel.
        let side = (row.width() - HEIGHT - GAP).clamp(18.0, 28.0);
        let beside = if count > 0.0 { side + GAP } else { 0.0 };
        let size = (row.width() - beside).clamp(1.0, HEIGHT);
        let left = row.center().x - (size + beside) / 2.0;
        let middle = pos2(left + size / 2.0, row.center().y);
        let rect = Rect::from_center_size(middle, Vec2::splat(size));

        let id = ui.scope_id().with("wheel");
        let response = ui.interact(rect, id, Sense::click_and_drag());
        name(&response, t!("color_picker.wheel.hue_and_saturation"));
        let picked = response.interact_pointer_pos();
        if let Some(pos) = picked {
            let [hue, _, value] = self.shade.hsv();
            let (new, saturation) = at(pos, rect, &view);
            // White has no hue: keep the last one.
            let hue = if saturation == 0.0 { hue } else { new };
            self.set_hsv([hue, saturation, value]);
        }
        let hsv = self.shade.hsv();
        if view.stepped {
            paint_fields(ui, rect, TURN, |turn, saturation| {
                from_hsv([view.wheel().hue(turn), saturation, hsv[2]])
            });
        } else {
            paint_wheel(ui, rect, &view, hsv[2]);
        }

        let rgb = if picked.is_some() { self.shade.rgb() } else { [color[0], color[1], color[2]] };
        let harmony = self.harmony(rgb);
        // Something invisible would be of little use.
        let alpha = if color[3] == 0 { 255 } else { color[3] };
        let current = harmony.iter().position(|hsv| from_hsv(*hsv) == rgb);
        for (i, hsv) in harmony.iter().enumerate() {
            if Some(i) != current {
                let dot = Stroke::new(1.5, theme::colors().panel);
                let pos = place(*hsv, rect, &view);
                ui.painter().circle(pos, 4.5, opaque(from_hsv(*hsv)), dot);
                ui.painter().circle_stroke(pos, 3.5, Stroke::new(1.5, theme::colors().on_accent));
            }
        }
        paint_knob(ui, place(hsv, rect, &view), opaque(rgb));

        let mut swatches = Vec::new();
        if count > 0.0 {
            let gap = 4.0;
            let size = vec2(side, count * side + (count - 1.0) * gap);
            let column = pos2(rect.right() + GAP + side / 2.0, rect.center().y);
            let column = UiBuilder::new().max_rect(Rect::from_center_size(column, size));
            // The room for it is taken already.
            let mut ui = ui.new_child(column);
            ui.spacing_mut().item_spacing.y = gap;
            for (i, hsv) in harmony.iter().enumerate() {
                let [r, g, b] = from_hsv(*hsv);
                let color = [r, g, b, alpha];
                swatches.push((swatch(&mut ui, color, side, Some(i) == current, Sense::click()), color));
            }
        }
        (picked.is_some(), swatches)
    }

    /// The colours that go together. While one of them is in use, they stay as
    /// they are, so that all of them can be picked in turn.
    fn harmony(&mut self, rgb: [u8; 3]) -> Vec<[f64; 3]> {
        let (harmony, wheel) = (self.view.harmony(), self.view.wheel());
        let colors = harmony.colors(self.first, wheel);
        if colors.iter().any(|hsv| from_hsv(*hsv) == rgb) {
            return colors;
        }
        self.first = self.shade.hsv();
        harmony.colors(self.first, wheel)
    }

    /// From black to the brightest.
    pub(super) fn brightness_strip(&mut self, ui: &mut Ui) -> bool {
        let [hue, saturation, value] = self.shade.hsv();
        let width = ui.available_width();
        let (response, share) = strip_picks(ui, t!("color_picker.wheel.brightness"), width, |share| {
            from_hsv([hue, saturation, share])
        });
        if let Some(value) = share {
            self.set_hsv([hue, saturation, value]);
        }
        let x = lerp(track(response.rect), share.unwrap_or(value) as f32);
        paint_knob(ui, pos2(x, response.rect.center().y), opaque(self.shade.rgb()));
        share.is_some()
    }
}

/// The hue and saturation at a point. Those around the wheel are like its edge.
fn at(pos: Pos2, rect: Rect, view: &View) -> (f64, f64) {
    let (turn, share) = direction(pos, rect, view.stepped);
    (view.wheel().hue(turn - TURN), share)
}

/// Degrees counterclockwise from the right, and the share of the way to the edge.
pub(super) fn direction(pos: Pos2, rect: Rect, stepped: bool) -> (f64, f64) {
    let from = pos - rect.center();
    let mut share = f64::from(from.length() / (rect.width() / 2.0)).min(1.0);
    let mut turn = f64::from(-from.y).atan2(f64::from(from.x)).to_degrees();
    if stepped {
        let ring = (share * RINGS as f64).floor().min((RINGS - 1) as f64);
        share = ring / (RINGS - 1) as f64;
        turn = (turn / 30.0).round() * 30.0;
    }
    (turn, share)
}

/// Where a colour is on the wheel.
fn place([hue, saturation, _]: [f64; 3], rect: Rect, view: &View) -> Pos2 {
    let share = if view.stepped { in_ring(saturation) } else { saturation };
    let turn = view.wheel().place(hue) + TURN;
    on_circle(rect.center(), rect.width() / 2.0 * share as f32, turn as f32)
}

/// The middle of the ring that stands for a share.
pub(super) fn in_ring(share: f64) -> f64 {
    let ring = share * (RINGS - 1) as f64;
    (ring + 0.5 * ring.min(1.0)) / RINGS as f64
}

fn paint_wheel(ui: &Ui, rect: Rect, view: &View, value: f64) {
    // Colours change evenly from the middle to the edge, and nearly so along it.
    const PARTS: u32 = 180;
    let (center, radius) = (rect.center(), rect.width() / 2.0);
    let mut mesh = Mesh::default();
    mesh.colored_vertex(center, opaque(from_hsv([0.0, 0.0, value])));
    for i in 0..PARTS {
        let turn = f64::from(i) * 360.0 / f64::from(PARTS);
        let color = from_hsv([view.wheel().hue(turn), 1.0, value]);
        mesh.colored_vertex(on_circle(center, radius, (turn + TURN) as f32), opaque(color));
        mesh.add_triangle(0, i + 1, (i + 1) % PARTS + 1);
    }
    ui.painter().add(Shape::mesh(mesh));
    smooth_edge(ui, rect);
}

/// A field for each colour that can be picked in steps. Those are asked for by
/// degrees from `start` and by the share of the way to the edge.
pub(super) fn paint_fields(ui: &Ui, rect: Rect, start: f64, shown: impl Fn(f64, f64) -> [u8; 3]) {
    // For each field, so that it looks round.
    const PARTS: usize = 6;
    let (center, radius) = (rect.center(), rect.width() / 2.0);
    let mut mesh = Mesh::default();
    let line = Stroke::new(1.0, theme::colors().panel);
    let edge = |ring: usize| radius * (ring + 1) as f32 / RINGS as f32;
    // Each ring covers the middle of the one around it.
    for ring in (0..RINGS).rev() {
        for field in 0..HUES {
            let turn = field as f64 * 30.0;
            let share = ring as f64 / (RINGS - 1) as f64;
            let color = opaque(shown(turn, share));
            let first = mesh.vertices.len() as u32;
            mesh.colored_vertex(center, color);
            for part in 0..=PARTS {
                let turn = turn + start - 15.0 + 30.0 * part as f64 / PARTS as f64;
                mesh.colored_vertex(on_circle(center, edge(ring), turn as f32), color);
            }
            for part in 1..=PARTS as u32 {
                mesh.add_triangle(first, first + part, first + part + 1);
            }
        }
    }
    let painter = ui.painter();
    painter.add(Shape::mesh(mesh));
    for ring in 0..RINGS - 1 {
        painter.circle_stroke(center, edge(ring), line);
    }
    for field in 0..HUES {
        let turn = (field as f64 * 30.0 + 15.0 + start) as f32;
        let ends = [edge(0), radius].map(|radius| on_circle(center, radius, turn));
        painter.line_segment(ends, line);
    }
    smooth_edge(ui, rect);
}

/// Hides the jagged edge of a mesh behind a panel-coloured border.
pub(super) fn smooth_edge(ui: &Ui, rect: Rect) {
    let border = Stroke::new(3.0, theme::colors().panel);
    ui.painter().circle_stroke(rect.center(), rect.width() / 2.0, border);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn steps_are_found_where_they_are_painted() {
        let rect = Rect::from_min_size(Pos2::ZERO, Vec2::splat(120.0));
        for stepped in [false, true] {
            let view = View { stepped, ..View::default() };
            for hue in (0..360).step_by(30) {
                for step in 1..=5 {
                    let (hue, saturation) = (f64::from(hue), f64::from(step) / 5.0);
                    let (h, s) = at(place([hue, saturation, 1.0], rect, &view), rect, &view);
                    let apart = (h - hue + 180.0).rem_euclid(360.0) - 180.0;
                    assert!(apart.abs() < 0.01, "{h} {hue}");
                    assert!((s - saturation).abs() < 0.001, "{s} {saturation}");
                }
            }
            assert_eq!(at(rect.center(), rect, &view).1, 0.0);
            // Green is on top.
            let (top, _) = at(rect.center_top(), rect, &view);
            assert!((top - 120.0).abs() < 0.01);
        }
    }
}
