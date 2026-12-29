//! Going from any colours to those of a palette. What the palette lacks can be
//! made up of others next to each other.

use std::collections::HashMap;

use crate::{
    Bounds, Color, DitherMatrix, Document, Image, Pixel, TRANSPARENT, color_mode::{WEIGHTS, index_pixel},
};

/// How to make up for colours that the palette lacks.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Dithering {
    /// Each pixel takes the closest colour.
    #[default]
    None,
    /// Mixes the two colours that come closest together, in a pattern.
    Ordered(DitherMatrix),
    /// Mixes the closest colour with the one that is off to the other side, which
    /// leaves more areas plain.
    Opposite(DitherMatrix),
    /// Pixels make up for how far off those before them are, as much as the
    /// percentage says.
    Diffusion(u8),
}

/// What makes one colour look like another.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Matching {
    /// Red, green and blue, each as much as the eye reacts to it.
    #[default]
    Weighted,
    /// Red, green and blue alike.
    Rgb,
    /// The same with the amounts of light they stand for.
    Linear,
    /// CIELAB, which is made to be the way people see differences.
    Lab,
}

/// How to convert a sprite to indexed colour.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Conversion {
    pub dithering: Dithering,
    pub matching: Matching,
    /// Whether the palette gets the colours it lacks, if there is room for all.
    pub add_colors: bool,
}

impl Default for Conversion {
    fn default() -> Self {
        Self { dithering: Dithering::None, matching: Matching::Weighted, add_colors: true }
    }
}

/// Less opaque than this counts as nothing once it is made up of others.
const FAINT: u8 = 8;

/// A colour as a position. The closer two of them are, the more they look alike.
type Point = [f64; 4];

impl Matching {
    fn point(self, color: Color) -> Point {
        let plain = color.map(f64::from);
        match self {
            Self::Weighted | Self::Rgb => plain,
            Self::Linear => {
                let [r, g, b] = linear(color);
                [r, g, b, plain[3] / 255.0]
            }
            Self::Lab => {
                let [l, a, b] = lab(color);
                [l, a, b, plain[3] / 2.55]
            }
        }
    }

    fn weights(self) -> Point {
        match self {
            Self::Weighted => WEIGHTS.map(f64::from),
            Self::Rgb | Self::Linear | Self::Lab => [1.0; 4],
        }
    }

    fn distance(self, a: Point, b: Point) -> f64 {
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

/// CIELAB for sRGB, whose white is D65.
fn lab(color: Color) -> [f64; 3] {
    let [r, g, b] = linear(color);
    let x = (0.4124 * r + 0.3576 * g + 0.1805 * b) / 0.9505;
    let y = 0.2126 * r + 0.7152 * g + 0.0722 * b;
    let z = (0.0193 * r + 0.1192 * g + 0.9505 * b) / 1.089;
    let [x, y, z] = [x, y, z].map(|value: f64| {
        if value > 216.0 / 24389.0 { value.cbrt() } else { (value * 24389.0 / 27.0 + 16.0) / 116.0 }
    });
    [116.0 * y - 16.0, 500.0 * (x - y), 200.0 * (y - z)]
}

/// How far apart two colours are, mostly by how light they are.
fn light_apart(a: Color, b: Color) -> u64 {
    let weights = if a[3] == 0 || b[3] == 0 { [0, 0, 0, 20000] } else { [2126, 7152, 722, 20000] };
    (0..4).map(|i| weights[i] * u64::from(a[i].abs_diff(b[i]))).sum()
}

/// Two entries that look like a colour together.
#[derive(Clone, Copy)]
struct Mix {
    /// Positions among [`Converter::entries`].
    pair: [usize; 2],
    /// How many cells of the pattern have the second one.
    second: u32,
}

/// Finds entries of a palette for colours.
pub(crate) struct Converter {
    how: Conversion,
    /// Those that can be used, with their index.
    entries: Vec<(u8, Color, Point)>,
    closest: HashMap<Color, usize>,
    mixes: HashMap<Color, Mix>,
}

impl Converter {
    pub(crate) fn new(palette: &[Color], transparent: u8, how: &Conversion) -> Self {
        let entries = (0..=u8::MAX).zip(palette);
        let entries = entries.filter(|(index, color)| *index != transparent && color[3] != 0);
        Self {
            how: how.clone(),
            entries: entries.map(|(index, color)| (index, *color, how.matching.point(*color))).collect(),
            closest: HashMap::new(),
            mixes: HashMap::new(),
        }
    }

    fn closest(&mut self, color: Color) -> usize {
        let (entries, by) = (&self.entries, self.how.matching);
        *self.closest.entry(color).or_insert_with(|| {
            let at = by.point(color);
            let far = |i: &usize| by.distance(entries[*i].2, at);
            (0..entries.len()).min_by(|a, b| far(a).total_cmp(&far(b))).unwrap_or(0)
        })
    }

    /// The closest entry, together with the one that brings the mix of both
    /// closest to the colour.
    fn mix(&mut self, color: Color, cells: u32) -> Mix {
        if let Some(mix) = self.mixes.get(&color) {
            return *mix;
        }
        let first = self.closest(color);
        let by = self.how.matching;
        let (weights, at, start) = (by.weights(), by.point(color), self.entries[first].2);
        let mut best = Mix { pair: [first; 2], second: 0 };
        let mut least = by.distance(at, start).sqrt();
        for (index, (_, _, end)) in self.entries.iter().enumerate() {
            let length = by.distance(start, *end);
            if length == 0.0 {
                continue;
            }
            // How far it is to the place on the line between both that is
            // closest to the colour.
            let along: f64 = (0..4).map(|i| weights[i] * (at[i] - start[i]) * (end[i] - start[i])).sum();
            let second = (along / length * f64::from(cells)).round().clamp(0.0, cells.into());
            let share = second / f64::from(cells);
            let mixed = std::array::from_fn(|i| start[i] + (end[i] - start[i]) * share);
            // Colours that are far apart make a rougher pattern.
            let cost = by.distance(at, mixed).sqrt() + length.sqrt() / 10.0;
            if second > 0.0 && cost < least {
                least = cost;
                best = Mix { pair: [first, index], second: second as u32 };
            }
        }
        self.mixes.insert(color, best);
        best
    }

    /// The closest entry, together with the one that is closest to what is as far
    /// off in the other direction.
    fn opposites(&mut self, color: Color, cells: u32) -> Mix {
        if let Some(mix) = self.mixes.get(&color) {
            return *mix;
        }
        let first = self.closest(color);
        let near = self.entries[first].1;
        let opposite = std::array::from_fn(|i| (2 * i16::from(color[i]) - i16::from(near[i])).clamp(0, 255) as u8);
        let second = self.closest(opposite);
        let whole = light_apart(near, self.entries[second].1);
        // The last cell always keeps the first colour.
        let share = (u64::from(cells - 1) * light_apart(near, color)).checked_div(whole).unwrap_or(0);
        let mix = Mix { pair: [first, second], second: share.min(cells.into()) as u32 };
        self.mixes.insert(color, mix);
        mix
    }

    /// Converts all of an image, also what is past its edges.
    pub(crate) fn convert(&mut self, image: &Image) -> Image {
        if self.entries.is_empty() {
            return image.map(|_| TRANSPARENT);
        }
        let Some((bounds, whole)) = image.whole().filter(|_| self.how.dithering != Dithering::None) else {
            return self.convert_plainly(image);
        };
        let pixels = match self.how.dithering.clone() {
            Dithering::Diffusion(amount) => self.diffuse(&whole, f64::from(amount.min(100)) / 100.0),
            Dithering::Ordered(matrix) => self.order(&whole, bounds, &matrix, Self::mix),
            Dithering::Opposite(matrix) => self.order(&whole, bounds, &matrix, Self::opposites),
            Dithering::None => return self.convert_plainly(image),
        };
        let whole = Image::from_pixels(whole.width(), whole.height(), pixels);
        Image::placed((image.width(), image.height()), (bounds.x, bounds.y), &whole)
    }

    /// The same without any dithering.
    pub(crate) fn convert_plainly(&mut self, image: &Image) -> Image {
        if self.entries.is_empty() {
            return image.map(|_| TRANSPARENT);
        }
        // Most neighbours are the same.
        let last = std::cell::Cell::new((TRANSPARENT, TRANSPARENT));
        let this = std::cell::RefCell::new(self);
        image.map(|color| {
            if color[3] == 0 {
                return TRANSPARENT;
            }
            if last.get().0 != color {
                let mut this = this.borrow_mut();
                let entry = this.closest(color);
                last.set((color, this.pixel(entry)));
            }
            last.get().1
        })
    }

    fn pixel(&self, entry: usize) -> Pixel {
        index_pixel(self.entries[entry].0)
    }

    fn order(
        &mut self,
        image: &Image,
        bounds: Bounds,
        matrix: &DitherMatrix,
        mix: fn(&mut Self, Color, u32) -> Mix,
    ) -> Vec<Pixel> {
        let mut pixels = Vec::with_capacity(image.pixels().len());
        for (y, row) in (bounds.y..).zip(image.pixels().chunks(image.width() as usize)) {
            for (x, color) in (bounds.x..).zip(row) {
                pixels.push(if color[3] == 0 {
                    TRANSPARENT
                } else {
                    let mix = mix(self, *color, matrix.cells());
                    self.pixel(mix.pair[usize::from(matrix.rank(x, y) < mix.second)])
                });
            }
        }
        pixels
    }

    /// Error diffusion after Floyd and Steinberg, with every other row going
    /// back.
    fn diffuse(&mut self, image: &Image, amount: f64) -> Vec<Pixel> {
        let width = image.width() as usize;
        let mut pixels = vec![TRANSPARENT; image.pixels().len()];
        // What is still missing in this row and the next, with room at both ends.
        let mut missing = [vec![[0.0; 4]; width + 2], vec![[0.0; 4]; width + 2]];
        for (y, row) in image.pixels().chunks(width).enumerate() {
            let back = y % 2 == 1;
            for step in 0..width {
                let x = if back { width - 1 - step } else { step };
                // What is empty stays that way, and nothing gets past it.
                if row[x][3] == 0 {
                    continue;
                }
                let wanted: [f64; 4] = std::array::from_fn(|i| {
                    (f64::from(row[x][i]) + missing[0][x + 1][i]).clamp(0.0, 255.0)
                });
                let color = wanted.map(|value| value.round() as u8);
                let given = if color[3] < FAINT {
                    [wanted[0], wanted[1], wanted[2], 0.0]
                } else {
                    let entry = self.closest(color);
                    pixels[y * width + x] = self.pixel(entry);
                    self.entries[entry].1.map(f64::from)
                };
                let (ahead, behind) = if back { (x, x + 2) } else { (x + 2, x) };
                for i in 0..4 {
                    let part = (wanted[i] - given[i]) * amount / 16.0;
                    missing[0][ahead][i] += 7.0 * part;
                    missing[1][behind][i] += 3.0 * part;
                    missing[1][x + 1][i] += 5.0 * part;
                    missing[1][ahead][i] += part;
                }
            }
            missing.swap(0, 1);
            missing[1].fill([0.0; 4]);
        }
        pixels
    }
}

impl Document {
    /// Makes pixels refer to palette entries.
    pub fn convert_to_indexed_with(&mut self, how: &Conversion) {
        self.end_preview();
        if !self.sprite().is_indexed() {
            self.named("Convert to Indexed").edit(None, |state| state.sprite.make_indexed(how));
        }
    }

    /// Shows what [`Self::convert_to_indexed_with`] would do to the active frame,
    /// until [`Self::end_preview`]. That has to come before any other change.
    pub fn preview_indexed(&mut self, how: &Conversion) {
        if self.without_preview().is_indexed() {
            return;
        }
        self.show_instead(|doc| doc.without_preview().as_if_indexed(how, doc.active_frame()));
    }

    /// Whether the palette can have all colours of the artwork, so that converting
    /// changes nothing visible.
    pub fn fits_palette(&self) -> bool {
        self.without_preview().fits_palette()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{CelRange, ColorMode, DITHER_SIZES, Sprite};

    const BLACK: Color = [0, 0, 0, 255];
    const WHITE: Color = [255; 4];

    fn gray(value: u8) -> Color {
        [value, value, value, 255]
    }

    fn ordered(size: u32) -> Dithering {
        Dithering::Ordered(DitherMatrix::bayer(size))
    }

    fn opposite(size: u32) -> Dithering {
        Dithering::Opposite(DitherMatrix::bayer(size))
    }

    fn with(dithering: Dithering) -> Conversion {
        Conversion { dithering, add_colors: false, ..Conversion::default() }
    }

    /// A sprite of one color for each column, with a palette.
    fn columns(colors: &[Color], height: u32, palette: &[Color]) -> Document {
        let pixels = (0..height).flat_map(|_| colors.iter().copied()).collect();
        let mut doc = Document::from_sprite(Sprite::from_image(Image::from_pixels(colors.len() as u32, height, pixels)));
        doc.set_palette(palette, false);
        doc
    }

    fn share_of_white(doc: &Document) -> f64 {
        let image = doc.sprite().flatten(0);
        let white = image.pixels().iter().filter(|color| **color == WHITE).count();
        assert!(image.pixels().iter().all(|color| [WHITE, BLACK].contains(color)));
        white as f64 / image.pixels().len() as f64
    }

    #[test]
    fn mixes_are_as_light_as_the_color() {
        let sizes = DITHER_SIZES.map(ordered);
        for value in [0, 50, 128, 200, 255] {
            for dithering in sizes.clone().into_iter().chain([Dithering::Diffusion(100)]) {
                let mut doc = columns(&[gray(value); 32], 32, &[BLACK, WHITE]);
                doc.convert_to_indexed_with(&with(dithering.clone()));
                let (share, wanted) = (share_of_white(&doc), f64::from(value) / 255.0);
                let off = if dithering == ordered(2) { 0.13 } else { 0.04 };
                assert!((share - wanted).abs() < off, "{value} {dithering:?} {share}");
            }
            let mut doc = columns(&[gray(value); 32], 32, &[BLACK, WHITE]);
            doc.convert_to_indexed_with(&with(Dithering::None));
            assert_eq!(share_of_white(&doc), if value >= 128 { 1.0 } else { 0.0 });
        }
    }

    #[test]
    fn half_gray_is_a_checkerboard() {
        let mut doc = columns(&[gray(127); 4], 4, &[BLACK, WHITE]);
        doc.convert_to_indexed_with(&with(ordered(2)));
        let image = doc.sprite().flatten(0);
        for (x, y) in (0..4).flat_map(|y| (0..4).map(move |x| (x, y))) {
            assert_eq!(image.get(x, y) == image.get(0, 0), (x + y) % 2 == 0, "{x} {y}");
        }
    }

    #[test]
    fn opposites_only_mix_colors_on_both_sides() {
        let share = |value, dithering| {
            let mut doc = columns(&[gray(value); 16], 16, &[BLACK, WHITE]);
            doc.convert_to_indexed_with(&with(dithering));
            share_of_white(&doc)
        };
        // Twice as far from black is still closer to that.
        assert_eq!((share(50, opposite(8)), share(200, opposite(8))), (0.0, 1.0));
        assert!(share(50, ordered(8)) > 0.0 && share(200, ordered(8)) < 1.0);
        for value in [90, 127, 160] {
            let share = share(value, opposite(8));
            assert!((share - f64::from(value) / 255.0).abs() < 0.04, "{value} {share}");
        }
    }

    #[test]
    fn any_pattern_will_do() {
        // Upright lines, three pixels apart.
        let lines = DitherMatrix::from_values(3, 1, &[0, 5, 9]).unwrap();
        for dithering in [Dithering::Ordered(lines.clone()), Dithering::Opposite(lines)] {
            let mut doc = columns(&[gray(100); 9], 2, &[BLACK, WHITE]);
            doc.convert_to_indexed_with(&with(dithering.clone()));
            let image = doc.sprite().flatten(0);
            let light: Vec<i32> = (0..9).filter(|x| image.get(*x, 1) == Some(WHITE)).collect();
            let wanted: &[i32] = if matches!(dithering, Dithering::Ordered(_)) { &[0, 3, 6] } else { &[] };
            assert_eq!(light, wanted);
        }
    }

    #[test]
    fn less_diffusion_keeps_more_of_the_closest_colors() {
        let shares = [0, 50, 100].map(|amount| {
            let mut doc = columns(&[gray(90); 32], 32, &[BLACK, WHITE]);
            doc.convert_to_indexed_with(&with(Dithering::Diffusion(amount)));
            share_of_white(&doc)
        });
        assert_eq!(shares[0], 0.0);
        assert!(shares[0] < shares[1] && shares[1] < shares[2], "{shares:?}");
    }

    #[test]
    fn matching_settles_what_is_closest() {
        let closest = |matching, color: Color, palette: &[Color]| {
            let mut doc = columns(&[color], 1, palette);
            doc.convert_to_indexed_with(&Conversion { matching, ..with(Dithering::None) });
            doc.sprite().color_at(0, 0, 0).unwrap()
        };
        // Green counts more than red.
        let (color, redder, greener) = ([100, 100, 100, 255], [122, 100, 100, 255], [100, 120, 100, 255]);
        assert_eq!(closest(Matching::Rgb, color, &[redder, greener]), greener);
        assert_eq!(closest(Matching::Weighted, color, &[redder, greener]), redder);
        // Half the light is a lighter gray than half the number.
        assert_eq!(closest(Matching::Rgb, gray(150), &[BLACK, WHITE]), WHITE);
        assert_eq!(closest(Matching::Linear, gray(150), &[BLACK, WHITE]), BLACK);
        assert_eq!(closest(Matching::Lab, gray(150), &[BLACK, WHITE]), WHITE);
        for matching in [Matching::Weighted, Matching::Rgb, Matching::Linear, Matching::Lab] {
            for color in [color, BLACK, WHITE, [1, 2, 3, 40]] {
                assert_eq!(closest(matching, color, &[BLACK, WHITE, [1, 2, 3, 40], color]), color);
            }
        }
    }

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
    fn colors_of_the_palette_and_nothing_stay() {
        let red = [200, 40, 30, 255];
        for dithering in [Dithering::None, ordered(4), opposite(4), Dithering::Diffusion(100)] {
            let colors = [red, TRANSPARENT, BLACK, WHITE, TRANSPARENT, red];
            let mut doc = columns(&colors, 3, &[WHITE, red, BLACK]);
            let before = doc.sprite().flatten(0);
            doc.convert_to_indexed_with(&with(dithering.clone()));
            assert_eq!(doc.sprite().flatten(0), before);
            assert_eq!(doc.sprite().palette(), [TRANSPARENT, WHITE, red, BLACK]);
        }
    }

    #[test]
    fn faint_colors_get_holes() {
        let mut doc = columns(&[[0, 0, 0, 128]; 16], 16, &[BLACK, WHITE]);
        doc.convert_to_indexed_with(&with(Dithering::Diffusion(100)));
        let image = doc.sprite().flatten(0);
        let opaque = image.pixels().iter().filter(|color| **color == BLACK).count();
        assert!((110..150).contains(&opaque), "{opaque}");
    }

    #[test]
    fn missing_colors_are_added_only_if_asked() {
        let (light, dark) = (gray(200), gray(60));
        let mut doc = columns(&[light, dark], 1, &[BLACK, WHITE]);
        assert!(doc.fits_palette());
        let kept = doc.sprite().clone();
        doc.convert_to_indexed_with(&Conversion { add_colors: true, ..with(ordered(4)) });
        assert_eq!(doc.sprite().palette(), [TRANSPARENT, BLACK, WHITE, light, dark]);
        assert_eq!(doc.sprite().flatten(0).pixels(), [light, dark]);
        // One step.
        doc.undo();
        assert_eq!(doc.sprite(), &kept);
        doc.convert_to_indexed_with(&with(Dithering::None));
        assert_eq!(doc.sprite().palette(), [TRANSPARENT, BLACK, WHITE]);
        assert_eq!(doc.sprite().flatten(0).pixels(), [WHITE, BLACK]);
    }

    #[test]
    fn the_preview_shows_what_comes_out() {
        for dithering in [Dithering::None, ordered(8), opposite(4), Dithering::Diffusion(80)] {
            let colors: Vec<Color> = (0..24).map(|i| [i * 10, 255 - i * 9, 90, 255 - i]).collect();
            let mut doc = columns(&colors, 12, &[BLACK, WHITE, [250, 0, 90, 255], [0, 250, 90, 255]]);
            doc.set_layer_opacity(0, 180);
            doc.commit();
            doc.duplicate_layer();
            doc.convert_to_tilemap(1, None, 5, 5).unwrap();
            doc.add_frame(true);
            doc.stamp(3, 3, 3, [9, 99, 199, 255]);
            doc.commit();
            let before = doc.sprite().clone();
            doc.preview_indexed(&with(Dithering::None));
            doc.preview_indexed(&with(dithering.clone()));
            let shown = doc.sprite().flatten(1);
            assert_ne!(shown, before.flatten(1));
            assert_eq!(doc.without_preview(), &before);
            doc.end_preview();
            assert_eq!(doc.sprite(), &before);
            doc.preview_indexed(&with(dithering.clone()));
            doc.convert_to_indexed_with(&with(dithering.clone()));
            assert_eq!(doc.sprite().flatten(1), shown);
            doc.undo();
            assert_eq!(doc.sprite(), &before);
        }
    }

    #[test]
    fn links_backgrounds_and_artwork_outside_are_kept() {
        for dithering in [Dithering::None, ordered(4), opposite(4), Dithering::Diffusion(100)] {
            let mut doc = columns(&[gray(100); 16], 16, &[BLACK, WHITE]);
            doc.make_background(0);
            doc.duplicate_layer();
            doc.duplicate_cels(&CelRange::between((0, 0), (1, 0)), true);
            let mut wide = Document::from_sprite(doc.sprite().clone());
            doc.set_canvas(Bounds { x: 4, y: 3, width: 7, height: 6 }).unwrap();
            assert!(doc.sprite().has_outside());
            doc.convert_to_indexed_with(&with(dithering.clone()));
            let sprite = doc.sprite();
            assert!(sprite.has_background() && sprite.has_outside() && sprite.layers()[0].are_linked(0, 1));
            assert_eq!(sprite.color_mode(), ColorMode::Indexed { transparent: 0 });
            // The background has nothing outside, but the layer above goes on.
            if dithering == Dithering::None {
                doc.set_canvas(Bounds { x: -4, y: -3, width: 16, height: 16 }).unwrap();
                wide.convert_to_indexed_with(&with(dithering.clone()));
                assert_eq!(doc.sprite().flatten(0), wide.sprite().flatten(0));
            }
        }
    }
}
