//! Blend modes, following the W3C compositing formulas where those exist.

use crate::Color;

/// How a layer mixes with what is below it. In the order files number them.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum BlendMode {
    #[default]
    Normal,
    Multiply,
    Screen,
    Overlay,
    Darken,
    Lighten,
    ColorDodge,
    ColorBurn,
    HardLight,
    SoftLight,
    Difference,
    Exclusion,
    Hue,
    Saturation,
    Color,
    Luminosity,
    Addition,
    Subtract,
    Divide,
}

impl BlendMode {
    pub const ALL: [Self; 19] = [
        Self::Normal,
        Self::Multiply,
        Self::Screen,
        Self::Overlay,
        Self::Darken,
        Self::Lighten,
        Self::ColorDodge,
        Self::ColorBurn,
        Self::HardLight,
        Self::SoftLight,
        Self::Difference,
        Self::Exclusion,
        Self::Hue,
        Self::Saturation,
        Self::Color,
        Self::Luminosity,
        Self::Addition,
        Self::Subtract,
        Self::Divide,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::Normal => t!("blend_modes.normal"),
            Self::Multiply => t!("blend_modes.multiply"),
            Self::Screen => t!("blend_modes.screen"),
            Self::Overlay => t!("blend_modes.overlay"),
            Self::Darken => t!("blend_modes.darken"),
            Self::Lighten => t!("blend_modes.lighten"),
            Self::ColorDodge => t!("blend_modes.color_dodge"),
            Self::ColorBurn => t!("blend_modes.color_burn"),
            Self::HardLight => t!("blend_modes.hard_light"),
            Self::SoftLight => t!("blend_modes.soft_light"),
            Self::Difference => t!("blend_modes.difference"),
            Self::Exclusion => t!("blend_modes.exclusion"),
            Self::Hue => t!("blend_modes.hue"),
            Self::Saturation => t!("blend_modes.saturation"),
            Self::Color => t!("blend_modes.color"),
            Self::Luminosity => t!("blend_modes.luminosity"),
            Self::Addition => t!("blend_modes.addition"),
            Self::Subtract => t!("blend_modes.subtract"),
            Self::Divide => t!("blend_modes.divide"),
        }
    }

    /// The name in files, which is the same in every language.
    pub fn id(self) -> &'static str {
        match self {
            Self::Normal => "normal",
            Self::Multiply => "multiply",
            Self::Screen => "screen",
            Self::Overlay => "overlay",
            Self::Darken => "darken",
            Self::Lighten => "lighten",
            Self::ColorDodge => "color_dodge",
            Self::ColorBurn => "color_burn",
            Self::HardLight => "hard_light",
            Self::SoftLight => "soft_light",
            Self::Difference => "difference",
            Self::Exclusion => "exclusion",
            Self::Hue => "hue",
            Self::Saturation => "saturation",
            Self::Color => "color",
            Self::Luminosity => "luminosity",
            Self::Addition => "addition",
            Self::Subtract => "subtract",
            Self::Divide => "divide",
        }
    }

    /// What `source` turns into over an opaque `under`.
    pub fn mix(self, under: [u8; 3], source: [u8; 3]) -> [u8; 3] {
        let channels =
            |f: fn(u8, u8) -> u8| std::array::from_fn(|i| f(under[i], source[i]));
        match self {
            Self::Normal => source,
            Self::Multiply => channels(scale_u8),
            Self::Screen => channels(screen),
            Self::Overlay => channels(|b, s| hard_light(s, b)),
            Self::Darken => channels(u8::min),
            Self::Lighten => channels(u8::max),
            Self::ColorDodge => channels(|b, s| match (b, s) {
                (0, _) => 0,
                (_, 255) => 255,
                _ => ratio(b, 255 - s),
            }),
            Self::ColorBurn => channels(|b, s| match (b, s) {
                (255, _) => 255,
                (_, 0) => 0,
                _ => 255 - ratio(255 - b, s),
            }),
            Self::HardLight => channels(hard_light),
            Self::SoftLight => channels(soft_light),
            Self::Difference => channels(u8::abs_diff),
            Self::Exclusion => channels(|b, s| {
                let (b, s) = (i32::from(b), i32::from(s));
                (b + s - 2 * b * s / 255) as u8
            }),
            Self::Hue => shift(under, source, |b, s| {
                with_luminosity(with_saturation(s, saturation(b)), luminosity(b))
            }),
            Self::Saturation => shift(under, source, |b, s| {
                with_luminosity(with_saturation(b, saturation(s)), luminosity(b))
            }),
            Self::Color => shift(under, source, |b, s| with_luminosity(s, luminosity(b))),
            Self::Luminosity => shift(under, source, |b, s| with_luminosity(b, luminosity(s))),
            Self::Addition => channels(u8::saturating_add),
            Self::Subtract => channels(u8::saturating_sub),
            Self::Divide => channels(|b, s| match (b, s) {
                (0, _) => 0,
                (_, 0) => 255,
                _ => ratio(b, s),
            }),
        }
    }
}

/// Draws `source`, faded by `opacity`, over `under`.
pub(crate) fn blend(under: Color, source: Color, opacity: u8, mode: BlendMode) -> Color {
    if mode == BlendMode::Normal || under[3] == 0 || source[3] == 0 {
        return blend_normal(under, source, opacity);
    }
    let [r, g, b, alpha] = source;
    let mixed = mode.mix([under[0], under[1], under[2]], [r, g, b]);
    // The mode only acts as far as there is something underneath.
    let toward = |from: u8, to: u8| {
        let (from, to) = (i32::from(from), i32::from(to));
        (from + (to - from) * i32::from(under[3]) / 255) as u8
    };
    let source = [
        toward(r, mixed[0]),
        toward(g, mixed[1]),
        toward(b, mixed[2]),
        alpha,
    ];
    blend_normal(under, source, opacity)
}

fn blend_normal(under: Color, source: Color, opacity: u8) -> Color {
    let alpha = scale_u8(source[3], opacity);
    if alpha == 0 {
        return under;
    }
    if alpha == 255 || under[3] == 0 {
        return [source[0], source[1], source[2], alpha];
    }
    let out = i32::from(alpha) + i32::from(under[3]) - i32::from(scale_u8(alpha, under[3]));
    let mix = |below: u8, above: u8| {
        let (below, above) = (i32::from(below), i32::from(above));
        (below + (above - below) * i32::from(alpha) / out) as u8
    };
    [
        mix(under[0], source[0]),
        mix(under[1], source[1]),
        mix(under[2], source[2]),
        out as u8,
    ]
}

/// `a` × `b`, with 255 standing for one.
pub(crate) fn scale_u8(a: u8, b: u8) -> u8 {
    ((u32::from(a) * u32::from(b) + 127) / 255) as u8
}

/// `a` / `b`, with 255 standing for one, and for everything above.
fn ratio(a: u8, b: u8) -> u8 {
    let (a, b) = (u32::from(a), u32::from(b));
    ((a * 255 + b / 2) / b).min(255) as u8
}

fn screen(b: u8, s: u8) -> u8 {
    255 - scale_u8(255 - b, 255 - s)
}

fn hard_light(b: u8, s: u8) -> u8 {
    if s < 128 {
        scale_u8(b, s * 2)
    } else {
        screen(b, (u32::from(s) * 2 - 255) as u8)
    }
}

fn soft_light(b: u8, s: u8) -> u8 {
    let (b, s) = (f32::from(b) / 255.0, f32::from(s) / 255.0);
    let curve = if b <= 0.25 {
        ((16.0 * b - 12.0) * b + 4.0) * b
    } else {
        b.sqrt()
    };
    let out = if s <= 0.5 {
        b - (1.0 - 2.0 * s) * b * (1.0 - b)
    } else {
        b + (2.0 * s - 1.0) * (curve - b)
    };
    (out * 255.0).round() as u8
}

type Rgb = [f32; 3];

fn shift(under: [u8; 3], source: [u8; 3], f: impl Fn(Rgb, Rgb) -> Rgb) -> [u8; 3] {
    let unit = |color: [u8; 3]| color.map(|c| f32::from(c) / 255.0);
    f(unit(under), unit(source)).map(|c| (c * 255.0).round() as u8)
}

fn luminosity([r, g, b]: Rgb) -> f32 {
    0.3 * r + 0.59 * g + 0.11 * b
}

fn bounds([r, g, b]: Rgb) -> (f32, f32) {
    (r.min(g).min(b), r.max(g).max(b))
}

fn saturation(color: Rgb) -> f32 {
    let (min, max) = bounds(color);
    max - min
}

fn with_saturation(color: Rgb, saturation: f32) -> Rgb {
    let (min, max) = bounds(color);
    if max > min {
        color.map(|c| (c - min) * saturation / (max - min))
    } else {
        [0.0; 3]
    }
}

fn with_luminosity(color: Rgb, target: f32) -> Rgb {
    let offset = target - luminosity(color);
    let mut color = color.map(|c| c + offset);
    let light = luminosity(color);
    let (min, max) = bounds(color);
    if min < 0.0 {
        color = color.map(|c| light + (c - light) * light / (light - min));
    }
    if max > 1.0 {
        color = color.map(|c| light + (c - light) * (1.0 - light) / (max - light));
    }
    color
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::TRANSPARENT;

    #[test]
    fn normal() {
        let blend = |under, source, opacity| blend(under, source, opacity, BlendMode::Normal);
        let red = [255, 0, 0, 255];
        let blue = [0, 0, 255, 255];
        assert_eq!(blend(red, blue, 255), blue);
        assert_eq!(blend(red, blue, 0), red);
        assert_eq!(blend(TRANSPARENT, blue, 128), [0, 0, 255, 128]);
        assert_eq!(blend(red, blue, 128), [127, 0, 128, 255]);
        assert_eq!(blend(red, TRANSPARENT, 255), red);
    }

    #[test]
    fn known_results() {
        use BlendMode::*;
        let (under, source) = ([200, 100, 0, 255], [100, 200, 50, 255]);
        for (mode, expected) in [
            (Multiply, [78, 78, 0]),
            (Screen, [222, 222, 50]),
            (Darken, [100, 100, 0]),
            (Lighten, [200, 200, 50]),
            (Difference, [100, 100, 50]),
            (Addition, [255, 255, 50]),
            (Subtract, [100, 0, 0]),
            (Divide, [255, 128, 0]),
            (ColorDodge, [255, 255, 0]),
            (ColorBurn, [115, 57, 0]),
        ] {
            let [r, g, b] = expected;
            assert_eq!(blend(under, source, 255, mode), [r, g, b, 255], "{mode:?}");
        }
    }

    #[test]
    fn every_mode_leaves_empty_areas_alone() {
        let color = [10, 120, 250, 200];
        for (id, mode) in BlendMode::ALL.into_iter().enumerate() {
            assert_eq!(mode as usize, id);
            assert_eq!(blend(TRANSPARENT, color, 255, mode), color);
            assert_eq!(blend(color, TRANSPARENT, 255, mode), color);
            assert_eq!(blend(color, color, 0, mode), color);
        }
    }

    #[test]
    fn luminosity_modes_keep_the_right_part() {
        let (under, source) = ([200, 40, 90, 255], [30, 160, 220, 255]);
        let light = |[r, g, b, _]: Color| luminosity([r, g, b].map(f32::from));
        for (mode, like) in [
            (BlendMode::Hue, under),
            (BlendMode::Saturation, under),
            (BlendMode::Color, under),
            (BlendMode::Luminosity, source),
        ] {
            let out = blend(under, source, 255, mode);
            assert!((light(out) - light(like)).abs() < 1.5, "{mode:?} {out:?}");
        }
    }
}
