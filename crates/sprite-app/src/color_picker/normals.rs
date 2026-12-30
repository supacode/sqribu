//! The colours of normal maps, which tell where a surface faces: red to the right,
//! green to the top and blue to the front.

use eframe::egui::{Mesh, Pos2, Rect, Sense, Shape, Ui, Vec2, vec2};
use sprite_core::Color;

use super::{
    ColorPicker, HEIGHT, name, opaque, paint_knob,
    view::on_circle,
    wheel::{direction, in_ring, paint_fields, smooth_edge},
};

impl ColorPicker {
    /// The middle faces the front and the edge to the sides.
    pub(super) fn normals(&mut self, ui: &mut Ui, color: Color) -> bool {
        let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), HEIGHT), Sense::hover());
        let size = row.width().clamp(1.0, HEIGHT);
        let rect = Rect::from_center_size(row.center(), Vec2::splat(size));
        let response = ui.interact(rect, ui.scope_id().with("normals"), Sense::click_and_drag());
        name(&response, t!("color_picker.normals.direction_of_the_surface"));

        let stepped = self.view.stepped;
        let picked = response.interact_pointer_pos().map(|pos| {
            let (turn, share) = direction(pos, rect, stepped);
            normal(turn, share)
        });
        if let Some(rgb) = picked {
            self.set_rgb(rgb);
        }
        if stepped {
            paint_fields(ui, rect, 0.0, normal);
        } else {
            paint(ui, rect);
        }
        let rgb = picked.unwrap_or([color[0], color[1], color[2]]);
        paint_knob(ui, place(rgb, rect, stepped), opaque(rgb));
        picked.is_some()
    }
}

/// The colour for a direction, by degrees counterclockwise from the right and the
/// share of the way from the front to the side. It always stands for a length of one.
fn normal(turn: f64, share: f64) -> [u8; 3] {
    let (sin, cos) = turn.to_radians().sin_cos();
    let front = (1.0 - share * share).max(0.0).sqrt();
    // Nothing is 128, even if it is off by the last digit.
    [share * cos, share * sin, front].map(|part| ((part + 1.0) * 127.5 + 1e-6).round() as u8)
}

/// Where a colour is, or the closest one if it stands for no direction.
fn place([r, g, _]: [u8; 3], rect: Rect, stepped: bool) -> Pos2 {
    // Half of 255 is not a whole number, so the middle is a bit off.
    let part = |value: u8| if value == 128 { 0.0 } else { f64::from(value) / 127.5 - 1.0 };
    let (x, y) = (part(r), part(g));
    let share = x.hypot(y).min(1.0);
    let share = if stepped { in_ring(share) } else { share };
    on_circle(rect.center(), rect.width() / 2.0 * share as f32, y.atan2(x).to_degrees() as f32)
}

fn paint(ui: &Ui, rect: Rect) {
    const PARTS: u32 = 72;
    const RINGS: u32 = 16;
    let mut mesh = Mesh::default();
    mesh.colored_vertex(rect.center(), opaque(normal(0.0, 0.0)));
    for ring in 1..=RINGS {
        // Closer together at the edge, where blue changes the fastest.
        let share = (f64::from(ring) / f64::from(RINGS) * 90.0).to_radians().sin();
        for part in 0..PARTS {
            let turn = f64::from(part) * 360.0 / f64::from(PARTS);
            let pos = on_circle(rect.center(), rect.width() / 2.0 * share as f32, turn as f32);
            mesh.colored_vertex(pos, opaque(normal(turn, share)));
        }
    }
    let at = |ring: u32, part: u32| 1 + (ring - 1) * PARTS + part % PARTS;
    for part in 0..PARTS {
        mesh.add_triangle(0, at(1, part), at(1, part + 1));
        for ring in 1..RINGS {
            mesh.add_triangle(at(ring, part), at(ring, part + 1), at(ring + 1, part));
            mesh.add_triangle(at(ring, part + 1), at(ring + 1, part), at(ring + 1, part + 1));
        }
    }
    ui.painter().add(Shape::mesh(mesh));
    smooth_edge(ui, rect);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn directions_have_the_usual_colors() {
        assert_eq!(normal(0.0, 0.0), [128, 128, 255]);
        assert_eq!(normal(0.0, 1.0), [255, 128, 128]);
        assert_eq!(normal(90.0, 1.0), [128, 255, 128]);
        assert_eq!(normal(180.0, 1.0), [0, 128, 128]);
        assert_eq!(normal(270.0, 0.6), [128, 51, 230]);
    }

    #[test]
    fn directions_are_found_where_they_are_painted() {
        let rect = Rect::from_min_size(Pos2::ZERO, Vec2::splat(132.0));
        for stepped in [false, true] {
            for turn in (0..360).step_by(30) {
                for step in 0..=5 {
                    let rgb = normal(turn.into(), f64::from(step) / 5.0);
                    let (turn, share) = direction(place(rgb, rect, stepped), rect, stepped);
                    let found = normal(turn, share);
                    let apart = (0..3).map(|i| rgb[i].abs_diff(found[i])).max().unwrap();
                    // Blue changes fast near the edge.
                    assert!(apart <= if stepped { 0 } else { 14 }, "{rgb:?} {found:?}");
                }
            }
        }
    }
}
