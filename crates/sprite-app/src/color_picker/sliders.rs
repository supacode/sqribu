//! A slider with a number for each part of a colour.

use eframe::egui::{self, Align2, Response, Sense, Ui, lerp, pos2, vec2};
use sprite_core::Color;

use super::{
    ColorPicker, alpha_strip, opaque, paint_knob,
    shade::{from_hsl, from_hsv},
    strip_picks, track,
    view::Channels,
};
use crate::{theme, widgets::choices};

const LETTER_WIDTH: f32 = 9.0;
const NUMBER_WIDTH: f32 = 40.0;
const GAP: f32 = 6.0;

impl ColorPicker {
    pub(super) fn sliders(&mut self, ui: &mut Ui, color: &mut Color) {
        let all = [Channels::Rgb, Channels::Hsv, Channels::Hsl, Channels::Gray];
        ui.scope(|ui| {
            // There may be little room for them.
            ui.spacing_mut().button_padding.x = 2.0;
            let selected = all.iter().position(|channels| *channels == self.view.channels);
            if let Some(choice) = choices(ui, &["RGB", "HSV", "HSL", t!("color_picker.sliders.gray")], selected, 4.0) {
                self.view.channels = all[choice];
            }
        });
        ui.scope(|ui| {
            // All ways to choose colors are about as high.
            ui.spacing_mut().item_spacing.y = 7.0;
            self.channels(ui, color);
            let mut alpha = f64::from(color[3]);
            let changed = row(ui, "A", 255.0, &mut alpha, |ui, _, width| {
                let before = color[3];
                let response = alpha_strip(ui, color, width);
                (response, (color[3] != before).then(|| f64::from(color[3]) / 255.0))
            });
            if changed {
                color[3] = alpha.round() as u8;
            }
        });
    }

    fn channels(&mut self, ui: &mut Ui, color: &mut Color) {
        let [r, g, b, _] = *color;
        match self.view.channels {
            Channels::Rgb => {
                let mut rgb = [r, g, b];
                for (i, (letter, name)) in
                    [("R", t!("color_picker.sliders.red")), ("G", t!("color_picker.sliders.green")), ("B", t!("color_picker.sliders.blue"))].into_iter().enumerate()
                {
                    let mut value = f64::from(rgb[i]);
                    let shown = |share: f64| {
                        let mut rgb = [r, g, b];
                        rgb[i] = (share * 255.0).round() as u8;
                        rgb
                    };
                    if channel(ui, letter, name, 255.0, &mut value, shown) {
                        rgb[i] = value.round() as u8;
                        self.set_rgb(rgb);
                    }
                }
                color[..3].copy_from_slice(&rgb);
            }
            Channels::Hsv => {
                if let Some(hsv) = hue_rows(ui, self.shade.hsv(), ("V", t!("color_picker.sliders.value")), from_hsv) {
                    self.set_hsv(hsv);
                    color[..3].copy_from_slice(&self.shade.rgb());
                }
            }
            Channels::Hsl => {
                if let Some(hsl) = hue_rows(ui, self.shade.hsl(), ("L", t!("color_picker.sliders.lightness")), from_hsl) {
                    self.set_hsl(hsl);
                    color[..3].copy_from_slice(&self.shade.rgb());
                }
            }
            Channels::Gray => {
                // As light as the color.
                let mut value = self.shade.hsl()[2] * 255.0;
                let gray = |share: f64| [(share * 255.0).round() as u8; 3];
                if channel(ui, "G", t!("color_picker.sliders.gray"), 255.0, &mut value, gray) {
                    let gray = gray(value / 255.0);
                    self.set_rgb(gray);
                    color[..3].copy_from_slice(&gray);
                }
            }
        }
    }
}

/// Sliders for hue, saturation and what is `last`. Returns what was changed.
fn hue_rows(
    ui: &mut Ui,
    parts: [f64; 3],
    last: (&str, &str),
    rgb: fn([f64; 3]) -> [u8; 3],
) -> Option<[f64; 3]> {
    let mut new = parts;
    let mut changed = false;
    let rows = [("H", t!("color_picker.sliders.hue"), 360.0, 360.0), ("S", t!("color_picker.sliders.saturation"), 100.0, 1.0), (last.0, last.1, 100.0, 1.0)];
    for (i, (letter, name, most, whole)) in rows.into_iter().enumerate() {
        let mut value = parts[i] / whole * most;
        let shown = |share: f64| {
            let mut parts = parts;
            parts[i] = share * whole;
            rgb(parts)
        };
        if channel(ui, letter, name, most, &mut value, shown) {
            new[i] = value / most * whole;
            changed = true;
        }
    }
    changed.then_some(new)
}

/// A slider that shows the color it would give at each point.
fn channel(
    ui: &mut Ui,
    letter: &str,
    name: &str,
    most: f64,
    value: &mut f64,
    shown: impl Fn(f64) -> [u8; 3],
) -> bool {
    row(ui, letter, most, value, |ui, value, width| {
        let (response, share) = strip_picks(ui, name, width, &shown);
        let rect = response.rect;
        let share_now = share.unwrap_or(value / most);
        let x = lerp(track(rect), share_now as f32);
        paint_knob(ui, pos2(x, rect.center().y), opaque(shown(share_now)));
        (response, share)
    })
}

/// What a slider is for, the slider, and its number. `strip` returns what was
/// picked there, as a share of the whole.
fn row(
    ui: &mut Ui,
    letter: &str,
    most: f64,
    value: &mut f64,
    strip: impl FnOnce(&mut Ui, f64, f32) -> (Response, Option<f64>),
) -> bool {
    let mut changed = false;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = GAP;
        // Equally wide, so that the sliders line up.
        let (rect, _) = ui.allocate_exact_size(vec2(LETTER_WIDTH, 28.0), Sense::hover());
        let font = egui::TextStyle::Body.resolve(ui.style());
        let muted = theme::colors().muted;
        ui.painter().text(rect.left_center(), Align2::LEFT_CENTER, letter, font, muted);

        let width = (ui.available_width() - NUMBER_WIDTH - GAP).max(1.0);
        let (response, share) = strip(ui, *value, width);
        if let Some(share) = share {
            *value = share * most;
            changed = true;
        }
        // Only typing or dragging the number rounds it.
        let mut whole = value.round() as i32;
        ui.spacing_mut().button_padding.x = 4.0;
        let number = egui::DragValue::new(&mut whole).range(0..=most as i32).speed(0.5);
        let number = ui.add_sized([NUMBER_WIDTH, 28.0], number);
        if number.labelled_by(response.id).changed() {
            *value = whole.into();
            changed = true;
        }
    });
    changed
}
