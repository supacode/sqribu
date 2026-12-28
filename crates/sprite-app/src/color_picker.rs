//! Inline colour picker: saturation/value square, hue and alpha strips, hex.

use eframe::egui::{
    self, Color32, Mesh, Pos2, Rect, Response, Sense, Shape, Stroke, StrokeKind, Ui, Vec2,
    WidgetInfo, accesskit::Role, lerp, pos2, remap_clamp, vec2,
};
use sprite_core::Color;

use crate::{
    theme,
    widgets::{checker, color32},
};

const STRIP_HEIGHT: f32 = 12.0;

/// Hue, saturation and value, each `0.0..=1.0`.
type Hsv = [f32; 3];

/// Remembers hue and saturation, which greys and black cannot store in RGB.
#[derive(Default)]
pub struct ColorPicker {
    hsv: Hsv,
    shown: Color,
    hex: Option<String>,
}

impl ColorPicker {
    pub fn ui(&mut self, ui: &mut Ui, color: &mut Color) {
        if *color != self.shown {
            self.hsv = keep_lost_parts(to_hsv(*color), self.hsv);
            self.shown = *color;
        }
        let mut changed = self.square(ui);
        changed |= self.hue_strip(ui);
        if changed {
            let [r, g, b] = to_rgb(self.hsv);
            *color = [r, g, b, color[3]];
        }
        alpha_strip(ui, color);
        self.shown = *color;
        self.hex_row(ui, color);
    }

    fn square(&mut self, ui: &mut Ui) -> bool {
        let size = vec2(ui.available_width(), 132.0);
        let (rect, response) = ui.allocate_exact_size(size, Sense::click_and_drag());
        name(&response, "Saturation and brightness");
        let changed = if let Some(pos) = response.interact_pointer_pos() {
            self.hsv[1] = remap_clamp(pos.x, rect.x_range(), 0.0..=1.0);
            self.hsv[2] = remap_clamp(pos.y, rect.y_range(), 1.0..=0.0);
            true
        } else {
            false
        };

        let [hue, saturation, value] = self.hsv;
        let full = opaque(to_rgb([hue, 1.0, 1.0]));
        let painter = ui.painter();
        let white = Color32::WHITE;
        painter.add(gradient(rect, [white, full, full, white]));
        let clear = Color32::TRANSPARENT;
        let black = Color32::BLACK;
        painter.add(gradient(rect, [clear, clear, black, black]));
        round_corners(ui, rect);
        let knob = pos2(
            lerp(rect.x_range(), saturation),
            lerp(rect.y_range(), 1.0 - value),
        );
        paint_knob(ui, knob, opaque(to_rgb(self.hsv)));
        changed
    }

    fn hue_strip(&mut self, ui: &mut Ui) -> bool {
        let (rect, response) = strip(ui, "Hue");
        let changed = if let Some(pos) = response.interact_pointer_pos() {
            self.hsv[0] = remap_clamp(pos.x, track(rect), 0.0..=1.0);
            true
        } else {
            false
        };

        for i in 0..6 {
            let at = |i: i32| i as f32 / 6.0;
            let part = Rect::from_x_y_ranges(
                lerp(rect.x_range(), at(i))..=lerp(rect.x_range(), at(i + 1)),
                rect.y_range(),
            );
            let left = opaque(to_rgb([at(i), 1.0, 1.0]));
            let right = opaque(to_rgb([at(i + 1), 1.0, 1.0]));
            ui.painter().add(gradient(part, [left, right, right, left]));
        }
        round_corners(ui, rect);
        let knob = pos2(lerp(track(rect), self.hsv[0]), rect.center().y);
        paint_knob(ui, knob, opaque(to_rgb([self.hsv[0], 1.0, 1.0])));
        changed
    }

    fn hex_row(&mut self, ui: &mut Ui, color: &mut Color) {
        ui.horizontal(|ui| {
            let [r, g, b, a] = *color;
            let text = self
                .hex
                .get_or_insert_with(|| format!("{r:02X}{g:02X}{b:02X}"));
            ui.colored_label(theme::colors().muted, "#");
            let edit = egui::TextEdit::singleline(text)
                .desired_width(84.0)
                .char_limit(7)
                .align(egui::Align2::LEFT_CENTER);
            let response = ui.add(edit);
            name(&response, "Hex color");
            if response.lost_focus()
                && let Some([r, g, b]) = parse_hex(text)
            {
                *color = [r, g, b, a];
            }
            // While not being typed in, always show the current colour.
            if !response.has_focus() {
                self.hex = None;
            }

            let mut percent = (f32::from(a) / 2.55).round();
            let drag = egui::DragValue::new(&mut percent)
                .range(0.0..=100.0)
                .suffix("%");
            let size = vec2(ui.available_width(), ui.spacing().interact_size.y);
            if ui.add_sized(size, drag).on_hover_text("Opacity").changed() {
                color[3] = (percent * 2.55).round() as u8;
            }
        });
    }
}

fn alpha_strip(ui: &mut Ui, color: &mut Color) {
    let (rect, response) = strip(ui, "Opacity");
    if let Some(pos) = response.interact_pointer_pos() {
        color[3] = remap_clamp(pos.x, track(rect), 0.0..=255.0).round() as u8;
    }
    let [r, g, b, a] = *color;
    let solid = opaque([r, g, b]);
    checker(ui.painter(), rect, STRIP_HEIGHT / 2.0);
    let clear = Color32::TRANSPARENT;
    ui.painter()
        .add(gradient(rect, [clear, solid, solid, clear]));
    round_corners(ui, rect);
    let knob = pos2(lerp(track(rect), f32::from(a) / 255.0), rect.center().y);
    paint_knob(ui, knob, color32(*color));
}

fn strip(ui: &mut Ui, label: &str) -> (Rect, Response) {
    let size = vec2(ui.available_width(), STRIP_HEIGHT);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click_and_drag());
    name(&response, label);
    (rect, response)
}

/// The range the knob's centre travels, keeping it inside the strip.
fn track(rect: Rect) -> egui::Rangef {
    rect.x_range().shrink(STRIP_HEIGHT / 2.0)
}

fn name(response: &Response, label: &str) {
    response.widget_info(|| WidgetInfo::labeled(Role::ColorWell, true, label));
}

fn opaque([r, g, b]: [u8; 3]) -> Color32 {
    Color32::from_rgb(r, g, b)
}

/// Corner colours run clockwise from the top left.
fn gradient(rect: Rect, colors: [Color32; 4]) -> Shape {
    let mut mesh = Mesh::default();
    let corners: [Pos2; 4] = [
        rect.left_top(),
        rect.right_top(),
        rect.right_bottom(),
        rect.left_bottom(),
    ];
    for (corner, color) in corners.into_iter().zip(colors) {
        mesh.colored_vertex(corner, color);
    }
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(0, 2, 3);
    Shape::mesh(mesh)
}

/// Hides a gradient's square corners behind a rounded, panel-coloured border.
fn round_corners(ui: &Ui, rect: Rect) {
    let border = Stroke::new(3.0, theme::colors().panel);
    ui.painter()
        .rect_stroke(rect, theme::RADIUS, border, StrokeKind::Outside);
}

fn paint_knob(ui: &Ui, center: Pos2, fill: Color32) {
    let rect = Rect::from_center_size(center, Vec2::splat(STRIP_HEIGHT));
    // The knob may overhang the square, but not the panel.
    let painter = ui.painter();
    painter.circle(
        rect.center(),
        6.0,
        fill,
        Stroke::new(1.0, Color32::from_black_alpha(120)),
    );
    painter.circle_stroke(rect.center(), 5.0, Stroke::new(2.0, Color32::WHITE));
}

fn parse_hex(text: &str) -> Option<[u8; 3]> {
    let digits = text.trim().trim_start_matches('#');
    if digits.len() != 6 || !digits.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let [_, r, g, b] = u32::from_str_radix(digits, 16).ok()?.to_be_bytes();
    Some([r, g, b])
}

/// Greys have no hue and black has no saturation: reuse the previous ones.
fn keep_lost_parts(new: Hsv, old: Hsv) -> Hsv {
    let [hue, saturation, value] = new;
    if value == 0.0 {
        [old[0], old[1], value]
    } else if saturation == 0.0 {
        [old[0], saturation, value]
    } else {
        [hue, saturation, value]
    }
}

fn to_hsv([r, g, b, _]: Color) -> Hsv {
    let [r, g, b] = [r, g, b].map(|c| f32::from(c) / 255.0);
    let max = r.max(g).max(b);
    let chroma = max - r.min(g).min(b);
    let hue = if chroma == 0.0 {
        0.0
    } else if max == r {
        ((g - b) / chroma).rem_euclid(6.0)
    } else if max == g {
        (b - r) / chroma + 2.0
    } else {
        (r - g) / chroma + 4.0
    };
    let saturation = if max == 0.0 { 0.0 } else { chroma / max };
    [hue / 6.0, saturation, max]
}

fn to_rgb([hue, saturation, value]: Hsv) -> [u8; 3] {
    [5.0, 3.0, 1.0].map(|offset| {
        let k = (offset + hue * 6.0) % 6.0;
        let c = value - value * saturation * k.min(4.0 - k).clamp(0.0, 1.0);
        (c * 255.0).round() as u8
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rgb_survives_hsv() {
        for r in (0..=255).step_by(15) {
            for g in (0..=255).step_by(15) {
                for b in (0..=255).step_by(15) {
                    assert_eq!(to_rgb(to_hsv([r, g, b, 255])), [r, g, b]);
                }
            }
        }
    }

    #[test]
    fn hue_survives_grey_and_black() {
        let old = [0.6, 0.8, 0.5];
        assert_eq!(
            keep_lost_parts(to_hsv([0, 0, 0, 255]), old),
            [0.6, 0.8, 0.0]
        );
        assert_eq!(keep_lost_parts(to_hsv([255; 4]), old), [0.6, 0.0, 1.0]);
    }

    #[test]
    fn hex_accepts_an_optional_hash_only() {
        assert_eq!(parse_hex("#E8574a"), Some([232, 87, 74]));
        assert_eq!(parse_hex("00ff10"), Some([0, 255, 16]));
        for bad in ["", "fff", "+12345", "zzzzzz", "éééa"] {
            assert_eq!(parse_hex(bad), None);
        }
    }
}
