//! Colours by hue, saturation and lightness or value, and hues that go together.

/// How to describe a colour for changing it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum HueModel {
    /// Lighter ends in white.
    #[default]
    Hsl,
    /// Brighter ends in the pure colour.
    Hsv,
}

/// Hue in degrees, saturation and lightness or value.
pub fn to_hue(color: [u8; 3], model: HueModel) -> [f64; 3] {
    let [r, g, b] = color.map(|value| f64::from(value) / 255.0);
    let (highest, lowest) = (r.max(g).max(b), r.min(g).min(b));
    let range = highest - lowest;
    let hue = if range == 0.0 {
        0.0
    } else if highest == r {
        60.0 * ((g - b) / range).rem_euclid(6.0)
    } else if highest == g {
        60.0 * ((b - r) / range + 2.0)
    } else {
        60.0 * ((r - g) / range + 4.0)
    };
    let share = |of: f64| if range == 0.0 { 0.0 } else { range / of };
    match model {
        HueModel::Hsv => [hue, share(highest), highest],
        HueModel::Hsl => {
            let lightness = (highest + lowest) / 2.0;
            [hue, share(1.0 - (2.0 * lightness - 1.0).abs()), lightness]
        }
    }
}

pub fn from_hue([hue, saturation, light]: [f64; 3], model: HueModel) -> [u8; 3] {
    let (range, lowest) = match model {
        HueModel::Hsv => (light * saturation, light * (1.0 - saturation)),
        HueModel::Hsl => {
            let range = (1.0 - (2.0 * light - 1.0).abs()) * saturation;
            (range, light - range / 2.0)
        }
    };
    let part = |offset: f64| {
        let position = (hue / 60.0 + offset).rem_euclid(6.0);
        let share = ((position - 3.0).abs() - 1.0).clamp(0.0, 1.0);
        ((lowest + range * share) * 255.0).round().clamp(0.0, 255.0) as u8
    };
    [part(0.0), part(4.0), part(2.0)]
}

/// The same colour with lightness instead of value, without rounding.
pub fn hsv_to_hsl([hue, saturation, value]: [f64; 3]) -> [f64; 3] {
    let lightness = value * (1.0 - saturation / 2.0);
    let most = lightness.min(1.0 - lightness);
    let saturation = if most <= 0.0 { 0.0 } else { (value - lightness) / most };
    [hue, saturation.clamp(0.0, 1.0), lightness]
}

/// The same colour with value instead of lightness, without rounding.
pub fn hsl_to_hsv([hue, saturation, lightness]: [f64; 3]) -> [f64; 3] {
    let value = lightness + saturation * lightness.min(1.0 - lightness);
    let saturation = if value <= 0.0 { 0.0 } else { 2.0 * (1.0 - lightness / value) };
    [hue, saturation.clamp(0.0, 1.0), value]
}

/// Which hues are across from each other on a color wheel.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum HueWheel {
    /// That of light: red is across from cyan.
    #[default]
    Rgb,
    /// That of paint: red is across from green.
    Ryb,
}

/// Where red, yellow, green and blue are on the wheels of light and of paint.
const HUES: [f64; 5] = [0.0, 60.0, 120.0, 240.0, 360.0];
const PAINTS: [f64; 5] = [0.0, 120.0, 180.0, 240.0, 360.0];

impl HueWheel {
    /// Where a hue is on the wheel, in degrees.
    pub fn place(self, hue: f64) -> f64 {
        match self {
            Self::Rgb => hue.rem_euclid(360.0),
            Self::Ryb => stretch(hue, HUES, PAINTS),
        }
    }

    /// The hue at a place of the wheel.
    pub fn hue(self, place: f64) -> f64 {
        match self {
            Self::Rgb => place.rem_euclid(360.0),
            Self::Ryb => stretch(place, PAINTS, HUES),
        }
    }
}

/// Moves `from` to `to`, and what is in between accordingly.
fn stretch(value: f64, from: [f64; 5], to: [f64; 5]) -> f64 {
    let value = value.rem_euclid(360.0);
    let i = (1..4).find(|i| value < from[*i]).unwrap_or(4);
    let share = (value - from[i - 1]) / (from[i] - from[i - 1]);
    to[i - 1] + share * (to[i] - to[i - 1])
}

/// Colours that go together, by how they are placed on a color wheel.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Harmony {
    #[default]
    None,
    Complementary,
    Monochromatic,
    Analogous,
    Split,
    Triadic,
    Tetradic,
    Square,
}

impl Harmony {
    pub const ALL: [Self; 8] = [
        Self::None,
        Self::Complementary,
        Self::Monochromatic,
        Self::Analogous,
        Self::Split,
        Self::Triadic,
        Self::Tetradic,
        Self::Square,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::None => t!("color_picker.harmonies.none"),
            Self::Complementary => t!("color_picker.harmonies.complementary"),
            Self::Monochromatic => t!("color_picker.harmonies.monochromatic"),
            Self::Analogous => t!("color_picker.harmonies.analogous"),
            Self::Split => t!("color_picker.harmonies.split_complementary"),
            Self::Triadic => t!("color_picker.harmonies.triadic"),
            Self::Tetradic => t!("color_picker.harmonies.tetradic"),
            Self::Square => t!("color_picker.harmonies.square"),
        }
    }

    /// How far each colour is turned from the first one, in degrees, and its
    /// share of the saturation.
    pub fn places(self) -> &'static [(f64, f64)] {
        match self {
            Self::None => &[(0.0, 1.0)],
            Self::Complementary => &[(0.0, 1.0), (180.0, 1.0)],
            Self::Monochromatic => &[(0.0, 1.0), (0.0, 0.5)],
            Self::Analogous => &[(0.0, 1.0), (30.0, 1.0), (330.0, 1.0)],
            Self::Split => &[(0.0, 1.0), (150.0, 1.0), (210.0, 1.0)],
            Self::Triadic => &[(0.0, 1.0), (120.0, 1.0), (240.0, 1.0)],
            Self::Tetradic => &[(0.0, 1.0), (120.0, 1.0), (180.0, 1.0), (300.0, 1.0)],
            Self::Square => &[(0.0, 1.0), (90.0, 1.0), (180.0, 1.0), (270.0, 1.0)],
        }
    }

    /// The colours that go with one, which comes first. All as hue, saturation
    /// and value.
    pub fn colors(self, [hue, saturation, value]: [f64; 3], wheel: HueWheel) -> Vec<[f64; 3]> {
        let first = wheel.place(hue);
        let color = |(turn, share): &(f64, f64)| {
            [wheel.hue(first + turn), saturation * share, value]
        };
        self.places().iter().map(color).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn some_colors() -> impl Iterator<Item = [u8; 3]> {
        let steps = || (0..=255).step_by(15);
        steps().flat_map(move |r| steps().flat_map(move |g| steps().map(move |b| [r, g, b])))
    }

    #[test]
    fn colors_survive_both_models() {
        for color in some_colors() {
            let hsv = to_hue(color, HueModel::Hsv);
            let hsl = to_hue(color, HueModel::Hsl);
            assert_eq!(from_hue(hsv, HueModel::Hsv), color);
            assert_eq!(from_hue(hsl, HueModel::Hsl), color);
            // And going from one to the other.
            assert_eq!(from_hue(hsv_to_hsl(hsv), HueModel::Hsl), color);
            assert_eq!(from_hue(hsl_to_hsv(hsl), HueModel::Hsv), color);
        }
    }

    #[test]
    fn paint_has_other_opposites_than_light() {
        let across = |hue, wheel: HueWheel| wheel.hue(wheel.place(hue) + 180.0);
        assert_eq!(across(0.0, HueWheel::Rgb), 180.0);
        assert_eq!(across(0.0, HueWheel::Ryb), 120.0);
        // Yellow and blue are 180° apart for light, orange and blue for paint.
        assert_eq!(across(60.0, HueWheel::Rgb), 240.0);
        assert_eq!(across(30.0, HueWheel::Ryb), 240.0);
    }

    #[test]
    fn every_hue_has_a_place_on_the_wheels() {
        for wheel in [HueWheel::Rgb, HueWheel::Ryb] {
            let mut last = -1.0;
            for hue in 0..360 {
                let place = wheel.place(hue.into());
                assert!(place > last && place < 360.0, "{place}");
                assert!((wheel.hue(place) - f64::from(hue)).abs() < 1e-9);
                last = place;
            }
        }
    }

    #[test]
    fn harmonies_start_with_the_color_itself() {
        let red = [0.0, 1.0, 1.0];
        let colors = |harmony: Harmony, wheel| -> Vec<_> {
            let colors = harmony.colors(red, wheel).into_iter();
            colors.map(|color| from_hue(color, HueModel::Hsv)).collect()
        };
        for harmony in Harmony::ALL {
            assert_eq!(colors(harmony, HueWheel::Rgb)[0], [255, 0, 0]);
            assert_eq!(colors(harmony, HueWheel::Ryb)[0], [255, 0, 0]);
        }
        let triad = [[255, 0, 0], [0, 255, 0], [0, 0, 255]];
        assert_eq!(colors(Harmony::Triadic, HueWheel::Rgb), triad);
        let paints = [[255, 0, 0], [255, 255, 0], [0, 0, 255]];
        assert_eq!(colors(Harmony::Triadic, HueWheel::Ryb), paints);
        let pale = [[255, 0, 0], [255, 128, 128]];
        assert_eq!(colors(Harmony::Monochromatic, HueWheel::Rgb), pale);
    }
}
