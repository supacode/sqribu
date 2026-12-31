//! Inline colour picker: a square with a hue strip, a spectrum, wheels, or sliders.
//! Below are opacity and hex.

mod normals;
mod parts;
mod shade;
mod sliders;
mod spectrum;
mod view;
mod wheel;

use eframe::egui::{
    self, Color32, Mesh, Pos2, Rect, Response, Sense, Shape, Stroke, StrokeKind, Ui, Vec2,
    WidgetInfo, accesskit::Role, lerp, pos2, remap_clamp, vec2,
};
use sqb_core::Color;

pub use parts::Part;
use shade::{Shade, from_hsv};
pub use view::Selector;
pub use view::View as PickerView;
use view::{Mode, View};

use crate::{
    shown::{self, sprite_color},
    theme, widgets::checker,
};

/// Of the square, the spectrum and the wheels.
const HEIGHT: f32 = 132.0;
const STRIP_HEIGHT: f32 = 12.0;

#[derive(Default)]
pub struct ColorPicker {
    /// How to choose colours.
    pub view: View,
    shade: Shade,
    /// What the harmony started from, as hue, saturation and value.
    first: [f64; 3],
    shown: Color,
    hex: Option<String>,
}

impl ColorPicker {
    /// All ways to choose a colour. Returns the swatches of those that go together
    /// with it, for whoever knows what to do with them.
    pub fn ui(&mut self, ui: &mut Ui, color: &mut Color) -> Vec<(Response, Color)> {
        self.follow(*color);
        let mut swatches = Vec::new();
        let changed = match self.view.mode {
            Mode::Square => self.square(ui) | self.hue_strip(ui),
            Mode::Spectrum => self.spectrum(ui) | self.saturation_strip(ui),
            Mode::Normals => self.normals(ui, *color),
            Mode::Wheel => {
                let (changed, harmony) = self.wheel(ui, *color);
                swatches = harmony;
                changed | self.brightness_strip(ui)
            }
            Mode::Sliders => {
                self.sliders(ui, color);
                false
            }
        };
        self.finish(ui, color, changed, true);
        swatches
    }

    /// Only the square, for where there are other things to set.
    pub fn square_ui(&mut self, ui: &mut Ui, color: &mut Color) {
        self.follow(*color);
        let changed = self.square(ui) | self.hue_strip(ui);
        self.finish(ui, color, changed, false);
    }

    /// The same for colours that cannot be seen through.
    pub fn opaque_ui(&mut self, ui: &mut Ui, color: &mut Color) {
        self.follow(*color);
        if shown::as_interface(|| self.square(ui) | self.hue_strip(ui)) {
            color[..3].copy_from_slice(&self.shade.rgb());
        }
        self.shown = *color;
        ui.horizontal(|ui| self.hex_field(ui, color, 84.0));
        color[3] = 255;
    }

    /// Notices when the colour was changed elsewhere.
    fn follow(&mut self, color: Color) {
        if color != self.shown {
            let [r, g, b, _] = color;
            // It may still be one of a harmony, so that stays for now.
            self.shade.set_rgb([r, g, b]);
            self.shown = color;
        }
    }

    /// The opacity and the row at the bottom.
    fn finish(&mut self, ui: &mut Ui, color: &mut Color, changed: bool, all: bool) {
        if changed {
            color[..3].copy_from_slice(&self.shade.rgb());
        }
        if !all || self.view.mode != Mode::Sliders {
            alpha_strip(ui, color, ui.available_width());
        }
        self.shown = *color;
        self.hex_row(ui, color, all);
    }

    fn set_rgb(&mut self, rgb: [u8; 3]) {
        self.shade.set_rgb(rgb);
        self.first = self.shade.hsv();
    }

    fn set_hsv(&mut self, hsv: [f64; 3]) {
        self.shade.set_hsv(hsv);
        self.first = hsv;
    }

    fn set_hsl(&mut self, hsl: [f64; 3]) {
        self.shade.set_hsl(hsl);
        self.first = self.shade.hsv();
    }

    fn square(&mut self, ui: &mut Ui) -> bool {
        let (rect, picked) = area_picks(ui, t!("color_picker.saturation_and_brightness"));
        if let Some((saturation, value)) = picked {
            self.set_hsv([self.shade.hsv()[0], saturation, value]);
        }

        let [hue, saturation, value] = self.shade.hsv();
        let painter = ui.painter();
        if shown::converts() {
            painter.add(exact_square(rect, hue));
        } else {
            let full = opaque(from_hsv([hue, 1.0, 1.0]));
            let white = Color32::WHITE;
            painter.add(gradient(rect, [white, full, full, white]));
            let clear = Color32::TRANSPARENT;
            let black = Color32::BLACK;
            painter.add(gradient(rect, [clear, clear, black, black]));
        }
        round_corners(ui, rect);
        let knob = pos2(
            lerp(rect.x_range(), saturation as f32),
            lerp(rect.y_range(), 1.0 - value as f32),
        );
        paint_knob(ui, knob, opaque(self.shade.rgb()));
        picked.is_some()
    }

    fn hue_strip(&mut self, ui: &mut Ui) -> bool {
        let [mut hue, saturation, value] = self.shade.hsv();
        let (s, v) = if self.view.matched { (saturation, value) } else { (1.0, 1.0) };
        let shown = |share: f64| from_hsv([share * 360.0, s, v]);
        let width = ui.available_width();
        let (response, share) = strip_picks(ui, t!("color_picker.hue"), width, shown);
        if let Some(share) = share {
            hue = share * 360.0;
            self.set_hsv([hue, saturation, value]);
        }
        let rect = response.rect;
        let knob = pos2(lerp(track(rect), (hue / 360.0) as f32), rect.center().y);
        paint_knob(ui, knob, opaque(shown(hue / 360.0)));
        share.is_some()
    }

    fn hex_row(&mut self, ui: &mut Ui, color: &mut Color, all: bool) {
        ui.horizontal(|ui| {
            const BUTTON: f32 = 30.0;
            let mut rest = 0.0;
            if all {
                ui.spacing_mut().item_spacing.x = 4.0;
                ui.spacing_mut().button_padding.x = 4.0;
                rest = BUTTON + 4.0;
            }
            // In a narrow section, the opacity still needs some room.
            let hex_width = (ui.available_width() - rest - 59.0).clamp(40.0, 84.0);
            self.hex_field(ui, color, hex_width);

            let mut percent = (f32::from(color[3]) / 2.55).round();
            let drag = egui::DragValue::new(&mut percent)
                .range(0.0..=100.0)
                .suffix("%");
            let size = vec2(ui.available_width() - rest, ui.spacing().interact_size.y);
            if ui.add_sized(size, drag).on_hover_text(t!("color_picker.opacity")).changed() {
                color[3] = (percent * 2.55).round() as u8;
            }
            if all {
                self.view.button(ui);
            }
        });
    }

    fn hex_field(&mut self, ui: &mut Ui, color: &mut Color, width: f32) {
        let [r, g, b, a] = *color;
        let text = self.hex.get_or_insert_with(|| format!("{r:02X}{g:02X}{b:02X}"));
        ui.colored_label(theme::colors().muted, "#");
        let edit = egui::TextEdit::singleline(text)
            .desired_width(width)
            .char_limit(7)
            .align(egui::Align2::LEFT_CENTER);
        let response = ui.add(edit);
        name(&response, t!("color_picker.hex_color"));
        if response.lost_focus()
            && let Some([r, g, b]) = parse_hex(text)
        {
            *color = [r, g, b, a];
        }
        // While not being typed in, always show the current colour.
        if !response.has_focus() {
            self.hex = None;
        }
    }
}

fn alpha_strip(ui: &mut Ui, color: &mut Color, width: f32) -> Response {
    let response = strip(ui, t!("color_picker.opacity"), width);
    let rect = response.rect;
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
    paint_knob(ui, knob, sprite_color(*color));
    response
}

/// A field to pick from, still empty. Returns what was picked, as shares from the
/// left and from the bottom.
fn area_picks(ui: &mut Ui, label: &str) -> (Rect, Option<(f64, f64)>) {
    let size = vec2(ui.available_width(), HEIGHT);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click_and_drag());
    name(&response, label);
    let picked = response.interact_pointer_pos().map(|pos| {
        let x = remap_clamp(pos.x, rect.x_range(), 0.0..=1.0);
        let y = remap_clamp(pos.y, rect.y_range(), 1.0..=0.0);
        (x.into(), y.into())
    });
    (rect, picked)
}

/// A strip of what each point of it stands for, still without a knob. Returns
/// what was picked, as a share of its length.
fn strip_picks(
    ui: &mut Ui,
    label: &str,
    width: f32,
    shown: impl Fn(f64) -> [u8; 3],
) -> (Response, Option<f64>) {
    // Hues change evenly within a sixth, and all else does too. Other color
    // profiles bend that.
    let parts: u8 = if shown::converts() { 48 } else { 6 };
    let response = strip(ui, label, width);
    let rect = response.rect;
    let pos = response.interact_pointer_pos();
    let share = pos.map(|pos| remap_clamp(pos.x, track(rect), 0.0..=1.0).into());
    for i in 0..parts {
        let at = |i: u8| f64::from(i) / f64::from(parts);
        let x = |i: u8| lerp(rect.x_range(), at(i) as f32);
        let part = Rect::from_x_y_ranges(x(i)..=x(i + 1), rect.y_range());
        let [left, right] = [i, i + 1].map(|i| opaque(shown(at(i))));
        ui.painter().add(gradient(part, [left, right, right, left]));
    }
    round_corners(ui, rect);
    (response, share)
}

fn strip(ui: &mut Ui, label: &str, width: f32) -> Response {
    let size = vec2(width, STRIP_HEIGHT);
    let (_, response) = ui.allocate_exact_size(size, Sense::click_and_drag());
    name(&response, label);
    response
}

/// The range the knob's centre travels, keeping it inside the strip.
fn track(rect: Rect) -> egui::Rangef {
    rect.x_range().shrink(STRIP_HEIGHT / 2.0)
}

fn name(response: &Response, label: &str) {
    response.widget_info(|| WidgetInfo::labeled(Role::ColorWell, true, label));
}

fn opaque([r, g, b]: [u8; 3]) -> Color32 {
    sprite_color([r, g, b, 255])
}

/// Saturation and brightness in many small steps, for when the colors in between do
/// not change evenly.
fn exact_square(rect: Rect, hue: f64) -> Shape {
    const STEPS: u32 = 24;
    let mut mesh = Mesh::default();
    let share = |step: u32| f64::from(step) / f64::from(STEPS);
    for y in 0..=STEPS {
        for x in 0..=STEPS {
            let pos = pos2(lerp(rect.x_range(), share(x) as f32), lerp(rect.y_range(), share(y) as f32));
            mesh.colored_vertex(pos, opaque(from_hsv([hue, share(x), 1.0 - share(y)])));
            if x < STEPS && y < STEPS {
                let first = y * (STEPS + 1) + x;
                mesh.add_triangle(first, first + 1, first + STEPS + 1);
                mesh.add_triangle(first + 1, first + STEPS + 1, first + STEPS + 2);
            }
        }
    }
    Shape::mesh(mesh)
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hex_accepts_an_optional_hash_only() {
        assert_eq!(parse_hex("#E8574a"), Some([232, 87, 74]));
        assert_eq!(parse_hex("00ff10"), Some([0, 255, 16]));
        for bad in ["", "fff", "+12345", "zzzzzz", "éééa"] {
            assert_eq!(parse_hex(bad), None);
        }
    }
}
