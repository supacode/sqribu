//! Which color of a palette is the closest to another.

use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
};

use crate::{Color, color_mode::WEIGHTS};

/// What makes one colour look like another.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Matching {
    /// Red, green and blue, each as much as the eye reacts to it.
    #[default]
    Weighted,
    /// Red, green and blue alike.
    Rgb,
    /// The same with the amounts of light they stand for.
    Linear,
    /// CIEXYZ: amounts of light again, but of the kinds that the eye takes in.
    Xyz,
    /// CIELAB, which is made to be the way people see differences.
    Lab,
}

thread_local! {
    static CHOSEN: Cell<(Matching, bool)> = const { Cell::new((Matching::Weighted, false)) };
    static KNOWN: RefCell<Known> = RefCell::default();
}

/// Settles how colours are matched to palettes from now on: when drawing,
/// pasting, using other palettes and so on. [`crate::Conversion`] has its own
/// settings. With `rough`, red, green and blue only count with 5 bits and opacity
/// with 3, so that colours that are almost the same always get the same entry.
/// This is for all sprites, but only on this thread.
pub fn match_colors_by(matching: Matching, rough: bool) {
    CHOSEN.set((matching, rough));
}

/// What was found out so far about a palette.
#[derive(Default)]
struct Known {
    chosen: (Matching, bool),
    palette: Vec<Color>,
    points: Vec<Point>,
    /// The closest entries of colours, by which entries could be used.
    closest: HashMap<(Color, Usable), Option<usize>>,
}

/// Which entries of a palette can be the closest one.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) struct Usable {
    /// The one that can not.
    pub(crate) except: Option<usize>,
    /// Whether those without any opacity can.
    pub(crate) clear: bool,
}

/// Most colours to remember the closest entries of.
const MOST: usize = 1 << 16;

/// The first of the entries that are closest to a colour.
pub(crate) fn closest(palette: &[Color], color: Color, usable: Usable) -> Option<usize> {
    let can_be = |i: &usize| Some(*i) != usable.except && (usable.clear || palette[*i][3] != 0);
    let entries = (0..palette.len()).filter(can_be);
    let chosen = CHOSEN.get();
    if chosen == (Matching::Weighted, false) {
        return entries.min_by_key(|i| distance(palette[*i], color));
    }
    KNOWN.with_borrow_mut(|known| {
        if known.chosen != chosen || known.palette != palette {
            let points = palette.iter().map(|color| chosen.0.point(*color)).collect();
            *known = Known { chosen, palette: palette.to_vec(), points, closest: HashMap::new() };
        }
        if let Some(found) = known.closest.get(&(color, usable)) {
            return *found;
        }
        let found = entries.clone().find(|i| palette[*i] == color).or_else(|| {
            let at = chosen.0.point(if chosen.1 { rough(color) } else { color });
            let far = |i: &usize| chosen.0.distance(known.points[*i], at);
            entries.clone().min_by(|a, b| far(a).total_cmp(&far(b)))
        });
        if known.closest.len() >= MOST {
            known.closest.clear();
        }
        known.closest.insert((color, usable), found);
        found
    })
}

/// The colour with 5 bits for red, green and blue, and 3 for opacity.
pub(crate) fn rough([r, g, b, a]: Color) -> Color {
    let [r, g, b] = [r, g, b].map(|value| value & 0xF8 | value >> 5);
    [r, g, b, a & 0xE0 | a >> 3 & 0x1C | a >> 6]
}

fn distance(a: Color, b: Color) -> u32 {
    (0..4).map(|i| WEIGHTS[i] * u32::from(a[i].abs_diff(b[i])).pow(2)).sum()
}

/// A colour as a position. The closer two of them are, the more they look alike.
pub(crate) type Point = [f64; 4];

impl Matching {
    pub const ALL: [Self; 5] = [Self::Weighted, Self::Rgb, Self::Linear, Self::Xyz, Self::Lab];

    pub(crate) fn point(self, color: Color) -> Point {
        let plain = color.map(f64::from);
        match self {
            Self::Weighted | Self::Rgb => plain,
            Self::Linear => {
                let [r, g, b] = linear(color);
                [r, g, b, plain[3] / 255.0]
            }
            Self::Xyz => {
                let [x, y, z] = xyz(color).map(|value| value * 100.0);
                [x, y, z, plain[3] / 2.55]
            }
            Self::Lab => {
                let [l, a, b] = lab(color);
                [l, a, b, plain[3] / 2.55]
            }
        }
    }

    pub(crate) fn weights(self) -> Point {
        match self {
            Self::Weighted => WEIGHTS.map(f64::from),
            Self::Rgb | Self::Linear | Self::Xyz | Self::Lab => [1.0; 4],
        }
    }

    pub(crate) fn distance(self, a: Point, b: Point) -> f64 {
        let weights = self.weights();
        (0..4).map(|i| weights[i] * (a[i] - b[i]).powi(2)).sum()
    }
}

/// The light in red, green and blue, from 0 to 1.
fn linear(color: Color) -> [f64; 3] {
    [color[0], color[1], color[2]].map(|value| {
        let value = f64::from(value) / 255.0;
        if value <= 0.04045 { value / 12.92 } else { ((value + 0.055) / 1.055).powf(2.4) }
    })
}

/// CIEXYZ for sRGB, where white has a Y of 1.
fn xyz(color: Color) -> [f64; 3] {
    let [r, g, b] = linear(color);
    [
        0.4124 * r + 0.3576 * g + 0.1805 * b,
        0.2126 * r + 0.7152 * g + 0.0722 * b,
        0.0193 * r + 0.1192 * g + 0.9505 * b,
    ]
}

/// CIELAB for sRGB, whose white is D65.
fn lab(color: Color) -> [f64; 3] {
    let [x, y, z] = xyz(color);
    let [x, y, z] = [x / 0.9505, y, z / 1.089].map(|value: f64| {
        if value > 216.0 / 24389.0 { value.cbrt() } else { (value * 24389.0 / 27.0 + 16.0) / 116.0 }
    });
    [116.0 * y - 16.0, 500.0 * (x - y), 200.0 * (y - z)]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Conversion, Document, Image, Sprite};

    const BLACK: Color = [0, 0, 0, 255];
    const WHITE: Color = [255; 4];

    #[test]
    fn lab_has_the_known_values() {
        let near = |color, wanted: [f64; 3]| {
            let lab = lab(color);
            assert!((0..3).all(|i| (lab[i] - wanted[i]).abs() < 0.1), "{color:?} {lab:?}");
        };
        near(BLACK, [0.0; 3]);
        near(WHITE, [100.0, 0.0, 0.0]);
        near([255, 0, 0, 255], [53.24, 80.09, 67.2]);
        near([0, 0, 255, 255], [32.3, 79.19, -107.86]);
    }

    #[test]
    fn xyz_has_the_known_values() {
        let near = |color, wanted: [f64; 3]| {
            let xyz = xyz(color);
            assert!((0..3).all(|i| (xyz[i] - wanted[i]).abs() < 0.001), "{color:?} {xyz:?}");
        };
        near(BLACK, [0.0; 3]);
        near(WHITE, [0.9505, 1.0, 1.089]);
        near([255, 0, 0, 255], [0.4124, 0.2126, 0.0193]);
    }

    /// Restores the usual way at the end, also if a test fails.
    struct Usual;

    impl Drop for Usual {
        fn drop(&mut self) {
            match_colors_by(Matching::Weighted, false);
        }
    }

    #[test]
    fn everything_goes_by_the_chosen_way() {
        let _usual = Usual;
        let palette = [BLACK, WHITE, [122, 100, 100, 255], [100, 120, 100, 255]];
        let mut doc = Document::from_sprite(Sprite::new(4, 1));
        doc.set_palette(&palette, false);
        doc.convert_to_indexed_with(&Conversion { add_colors: false, ..Conversion::default() });
        let (tint, gray) = ([100, 100, 100, 255], [150, 150, 150, 255]);
        let drawn = |doc: &Document, color| doc.sprite().resolve(doc.sprite().pixel_for(color, None));
        assert_eq!(drawn(&doc, tint), palette[2]);
        match_colors_by(Matching::Rgb, false);
        assert_eq!(drawn(&doc, tint), palette[3]);
        assert_eq!(doc.sprite().closest_entry(tint, None), Some(4));

        // All of them agree with converting.
        for matching in Matching::ALL {
            for rough in [false, true] {
                match_colors_by(matching, rough);
                let mut other = Document::from_sprite(Sprite::from_image(Image::from_pixels(1, 1, vec![gray])));
                other.set_palette(&palette, false);
                other.convert_to_indexed_with(&Conversion { matching, rough, add_colors: false, ..Conversion::default() });
                assert_eq!(other.sprite().color_at(0, 0, 0), Some(drawn(&doc, gray)), "{matching:?}");
                assert!(palette.iter().all(|color| drawn(&doc, *color) == *color));
            }
        }
        // Another palette is not mixed up with the last one.
        doc.set_palette(&[WHITE, BLACK], false);
        assert_eq!((drawn(&doc, WHITE), drawn(&doc, BLACK)), (WHITE, BLACK));
    }

    #[test]
    fn rough_colors_are_alike() {
        let _usual = Usual;
        assert_eq!((rough(BLACK), rough(WHITE)), (BLACK, WHITE));
        assert_eq!(rough([15, 16, 0, 40]), [8, 16, 0, 36]);
        let palette = [[9, 0, 0, 255], [14, 0, 0, 255]];
        let usable = Usable { except: None, clear: true };
        let closest = |red: u8| closest(&palette, [red, 0, 0, 255], usable);
        match_colors_by(Matching::Rgb, false);
        assert_eq!([10, 13].map(closest), [Some(0), Some(1)]);
        match_colors_by(Matching::Rgb, true);
        assert_eq!([10, 13].map(closest), [Some(0), Some(0)]);
        // What the palette has stays.
        assert_eq!(closest(14), Some(1));
    }
}
