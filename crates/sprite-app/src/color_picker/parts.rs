//! Changing one part of a colour in steps, for the mouse wheel.

use sprite_core::Color;

use super::ColorPicker;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    Hue,
    Saturation,
    Value,
    /// Of HSL, where it means something else.
    LightSaturation,
    Lightness,
    Opacity,
}

impl ColorPicker {
    /// Changes a part by a share of all it can be. Hues go around, the others end.
    pub fn change_part(&mut self, color: &mut Color, part: Part, by: f64) {
        self.follow(*color);
        let moved = |value: f64| (value + by).clamp(0.0, 1.0);
        let (mut hsv, mut hsl) = (self.shade.hsv(), self.shade.hsl());
        match part {
            Part::Hue => {
                hsv[0] = (hsv[0] + by * 360.0).rem_euclid(360.0);
                self.set_hsv(hsv);
            }
            Part::Saturation => {
                hsv[1] = moved(hsv[1]);
                self.set_hsv(hsv);
            }
            Part::Value => {
                hsv[2] = moved(hsv[2]);
                self.set_hsv(hsv);
            }
            Part::LightSaturation => {
                hsl[1] = moved(hsl[1]);
                self.set_hsl(hsl);
            }
            Part::Lightness => {
                hsl[2] = moved(hsl[2]);
                self.set_hsl(hsl);
            }
            Part::Opacity => {
                // In whole percent, as it is shown.
                let percent = (f64::from(color[3]) / 2.55).round() / 100.0;
                color[3] = (moved(percent) * 255.0).round() as u8;
                self.shown = *color;
                return;
            }
        }
        color[..3].copy_from_slice(&self.shade.rgb());
        self.shown = *color;
    }

    /// How much of a part a colour has, as it is shown.
    pub fn part_text(&self, color: Color, part: Part) -> String {
        let mut shade = self.shade;
        if color != self.shown {
            shade.set_rgb([color[0], color[1], color[2]]);
        }
        let share = match part {
            Part::Hue => return format!("{:.0}°", shade.hsv()[0]),
            Part::Saturation => shade.hsv()[1],
            Part::Value => shade.hsv()[2],
            Part::LightSaturation => shade.hsl()[1],
            Part::Lightness => shade.hsl()[2],
            Part::Opacity => f64::from(color[3]) / 255.0,
        };
        format!("{:.0}%", share * 100.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parts_change_on_their_own() {
        let mut picker = ColorPicker::default();
        let mut color = [255, 0, 0, 255];
        picker.change_part(&mut color, Part::Hue, 1.0 / 3.0);
        assert_eq!(color, [0, 255, 0, 255]);
        picker.change_part(&mut color, Part::Hue, -0.5);
        assert_eq!(color, [255, 0, 255, 255]);
        picker.change_part(&mut color, Part::Saturation, -0.5);
        assert_eq!(color, [255, 128, 255, 255]);
        picker.change_part(&mut color, Part::Opacity, -0.05);
        assert_eq!(color, [255, 128, 255, 242]);
        assert_eq!(picker.part_text(color, Part::Hue), "300°");
        assert_eq!(picker.part_text(color, Part::Opacity), "95%");
    }

    #[test]
    fn ends_can_be_left_again() {
        let mut picker = ColorPicker::default();
        let start = [200, 80, 40, 255];
        for part in [Part::Saturation, Part::Value, Part::LightSaturation, Part::Lightness] {
            let mut color = start;
            let before = picker.part_text(color, part);
            for by in [-2.0, 0.05, 2.0, -2.0] {
                picker.change_part(&mut color, part, by);
            }
            assert_eq!(picker.part_text(color, part), "0%");
            picker.change_part(&mut color, part, 0.6);
            assert_eq!(picker.part_text(color, part), "60%");
            assert_eq!(picker.part_text(start, part), before);
            // The hue is still there.
            let hue: i32 = picker.part_text(color, Part::Hue).trim_end_matches('°').parse().unwrap();
            assert_eq!(hue, 15, "{part:?}");
        }
    }
}
