//! Filling with a blend of two colours.

use std::collections::HashMap;

use crate::{Color, Document, FillOptions, Pixel, Selection, symmetry::Mirror};

/// Sizes that there is a pattern for.
pub const DITHER_SIZES: [u32; 3] = [2, 4, 8];

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum GradientKind {
    /// From one point to the other.
    #[default]
    Linear,
    /// From the middle of the ellipse between two points to its edge.
    Radial,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Gradient {
    pub kind: GradientKind,
    /// The width of the pattern that mixes the two colours, instead of using
    /// those in between.
    pub dither: Option<u32>,
    pub pixels: [Pixel; 2],
}

/// What a gradient covers, which stays the same while its end is being moved.
pub struct GradientArea {
    /// Where the gradient starts.
    from: (i32, i32),
    /// Parts of the sprite, with the images of the gradient that start there.
    parts: Vec<(Selection, Vec<Image>)>,
}

/// One of the images of what is drawn.
#[derive(Clone, Copy)]
struct Image {
    mirror: Mirror,
    /// How far it is from there to where it is on the sprite, as drawing beyond
    /// an edge can come out at the opposite one.
    shift: (i32, i32),
}

impl Image {
    /// Where something would have been drawn to end up at a position.
    fn origin(self, (x, y): (i32, i32)) -> (i32, i32) {
        self.mirror.inverse().position((x - self.shift.0, y - self.shift.1))
    }
}

impl GradientKind {
    /// How far along a position is, from 0 at the start to 1 at the end.
    fn progress(self, from: (i32, i32), to: (i32, i32), at: (i32, i32)) -> f64 {
        let vector = |a: (i32, i32), b: (i32, i32)| (f64::from(b.0 - a.0), f64::from(b.1 - a.1));
        let (whole, part) = (vector(from, to), vector(from, at));
        match self {
            Self::Linear => {
                let length = whole.0 * whole.0 + whole.1 * whole.1;
                (part.0 * whole.0 + part.1 * whole.1) / length
            }
            Self::Radial => {
                // Half a pixel at least, for those that are flat.
                let across = |whole: f64, part: f64| {
                    (part - whole / 2.0) / (whole.abs() / 2.0).max(0.5)
                };
                across(whole.0, part.0).hypot(across(whole.1, part.1))
            }
        }
    }
}

/// The value of Bryce Bayer's pattern at a position, from 0 up to the number of
/// its cells.
pub(crate) fn bayer(size: u32, x: u32, y: u32) -> u32 {
    let (x, y) = (x % size, y % size);
    if size == 1 {
        return 0;
    }
    let half = size / 2;
    let quarter = [[0, 2], [3, 1]][(y / half) as usize][(x / half) as usize];
    4 * bayer(half, x, y) + quarter
}

/// Whether a dithered gradient has the second colour at a position.
pub(crate) fn is_second(size: u32, progress: f64, (x, y): (i32, i32)) -> bool {
    let wrap = |at: i32| at.rem_euclid(size as i32) as u32;
    let threshold = f64::from(bayer(size, wrap(x), wrap(y)) + 1);
    progress * f64::from(size * size + 1) >= threshold
}

pub(crate) fn mix([a, b]: [Color; 2], progress: f64) -> Color {
    let channel = |i| {
        let (a, b) = (f64::from(a[i]), f64::from(b[i]));
        (a + (b - a) * progress).round() as u8
    };
    [channel(0), channel(1), channel(2), channel(3)]
}

/// Something transparent has no colour that could shine through, so it takes
/// that of the other end.
pub(crate) fn meet(mut colors: [Color; 2]) -> [Color; 2] {
    for (one, other) in [(0, 1), (1, 0)] {
        if colors[one][3] == 0 {
            let [r, g, b, _] = colors[other];
            colors[one] = [r, g, b, 0];
        }
    }
    colors
}

impl Document {
    /// What a gradient starting at a position would cover, if anything.
    pub fn gradient_area(&self, from: (i32, i32), options: &FillOptions) -> Option<GradientArea> {
        if self.places_tiles() || !self.can_draw() {
            return None;
        }
        let mut parts: Vec<(Selection, Vec<Image>)> = Vec::new();
        for mirror in self.mirrors().into_iter().rev() {
            let at = mirror.position(from);
            let start = self.wrap(at);
            let shift = (start.0 - at.0, start.1 - at.1);
            let image = Image { mirror, shift };
            let known = parts.iter_mut().find(|(cells, _)| cells.contains(start.0, start.1));
            if let Some((_, images)) = known {
                images.push(image);
            } else if let Some(cells) = self.cells_to_fill(start, options) {
                parts.push((cells, vec![image]));
            }
        }
        (!parts.is_empty()).then_some(GradientArea { from, parts })
    }

    /// Draws a gradient that ends at `to`. A single point has none.
    pub fn draw_gradient(&mut self, area: &GradientArea, to: (i32, i32), gradient: &Gradient) {
        let from = area.from;
        if from == to {
            return;
        }
        let colors = meet(gradient.pixels.map(|pixel| self.sprite().resolve(pixel)));
        let mut known: HashMap<Color, Pixel> = HashMap::new();
        for (cells, images) in &area.parts {
            for at in cells.pixels() {
                // Of several images, the one that starts closest.
                let nearest = images.iter().map(|image| {
                    let origin = image.origin(at);
                    let (x, y) = (i64::from(origin.0 - from.0), i64::from(origin.1 - from.1));
                    (x * x + y * y, gradient.kind.progress(from, to, origin), origin)
                });
                let nearest = nearest.min_by(|a, b| a.0.cmp(&b.0).then(a.1.total_cmp(&b.1)));
                let Some((_, progress, origin)) = nearest else {
                    continue;
                };
                let pixel = if let Some(size) = gradient.dither {
                    gradient.pixels[usize::from(is_second(size, progress, origin))]
                } else if progress <= 0.0 {
                    gradient.pixels[0]
                } else if progress >= 1.0 {
                    gradient.pixels[1]
                } else {
                    let color = mix(colors, progress);
                    *known.entry(color).or_insert_with(|| self.sprite().pixel_for(color, None))
                };
                self.write(at.0, at.1, pixel);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Symmetry, TRANSPARENT, Tiled};

    const BLACK: Color = [0, 0, 0, 255];
    const WHITE: Color = [200, 100, 0, 255];

    fn draw(doc: &mut Document, from: (i32, i32), to: (i32, i32), kind: GradientKind, dither: Option<u32>) {
        let area = doc.gradient_area(from, &FillOptions::default()).unwrap();
        let gradient = Gradient { kind, dither, pixels: [BLACK, WHITE] };
        doc.draw_gradient(&area, to, &gradient);
        doc.commit();
    }

    fn reds(doc: &Document) -> Vec<Vec<u8>> {
        let sprite = doc.sprite();
        let red = |x, y| sprite.color_at(0, x, y).unwrap()[0];
        let row = |y| (0..sprite.width() as i32).map(|x| red(x, y)).collect();
        (0..sprite.height() as i32).map(row).collect()
    }

    #[test]
    fn linear_and_radial() {
        let mut doc = Document::new(7, 2);
        draw(&mut doc, (1, 0), (5, 0), GradientKind::Linear, None);
        assert_eq!(reds(&doc), [[0, 0, 50, 100, 150, 200, 200]; 2]);
        assert_eq!(doc.sprite().color_at(0, 3, 0), Some([100, 50, 0, 255]));
        doc.undo();
        assert!(doc.active_cel().is_blank());

        let mut doc = Document::new(5, 5);
        draw(&mut doc, (0, 0), (4, 4), GradientKind::Radial, None);
        let rows = reds(&doc);
        assert_eq!(rows[2], [200, 100, 0, 100, 200]);
        assert_eq!(rows[0], [200; 5]);
        assert_eq!(rows[1], [200, 141, 100, 141, 200]);
        // A flat one is fine too, and a single point does nothing.
        doc.undo();
        draw(&mut doc, (0, 2), (4, 2), GradientKind::Radial, None);
        assert_eq!(reds(&doc)[2], [200, 100, 0, 100, 200]);
        doc.undo();
        draw(&mut doc, (2, 2), (2, 2), GradientKind::Linear, None);
        assert!(doc.active_cel().is_blank());
    }

    #[test]
    fn dithering_only_uses_both_colours() {
        let rows: Vec<Vec<u32>> =
            (0..4).map(|y| (0..4).map(|x| bayer(4, x, y)).collect()).collect();
        assert_eq!(rows, [[0, 8, 2, 10], [12, 4, 14, 6], [3, 11, 1, 9], [15, 7, 13, 5]]);
        for size in DITHER_SIZES {
            let mut values: Vec<u32> =
                (0..size * size).map(|i| bayer(size, i % size, i / size)).collect();
            values.sort_unstable();
            assert!(values.into_iter().eq(0..size * size));

            let mut doc = Document::new(65, 16);
            draw(&mut doc, (0, 0), (64, 0), GradientKind::Linear, Some(size));
            let rows = reds(&doc);
            assert!(rows.iter().flatten().all(|red| [0, 200].contains(red)));
            let count = |from: usize| -> usize {
                let part = rows.iter().flat_map(|row| &row[from..from + 16]);
                part.filter(|red| **red == 200).count()
            };
            let counts = [0, 16, 32, 48].map(count);
            assert!(counts.is_sorted(), "{counts:?}");
            assert!(counts[0] < 64 && counts[3] > 192, "{counts:?}");
        }
    }

    #[test]
    fn transparent_ends_keep_the_colour() {
        let mut doc = Document::new(5, 1);
        let area = doc.gradient_area((0, 0), &FillOptions::default()).unwrap();
        let gradient = Gradient {
            kind: GradientKind::Linear,
            dither: None,
            pixels: [WHITE, TRANSPARENT],
        };
        doc.draw_gradient(&area, (4, 0), &gradient);
        assert_eq!(doc.active_cel().get(2, 0), Some([200, 100, 0, 128]));
        assert_eq!(doc.active_cel().get(4, 0), Some(TRANSPARENT));
    }

    #[test]
    fn gradients_stay_in_their_area_and_are_symmetric() {
        let mut doc = Document::new(8, 8);
        doc.line((4, 0), (4, 7), 1, WHITE);
        draw(&mut doc, (0, 0), (3, 0), GradientKind::Linear, None);
        assert_eq!(doc.active_cel().get(6, 3), Some(TRANSPARENT));

        for bits in 1..16 {
            let symmetry = Symmetry {
                left_right: bits & 1 != 0,
                top_bottom: bits & 2 != 0,
                rising: bits & 4 != 0,
                falling: bits & 8 != 0,
                center: None,
            };
            for kind in [GradientKind::Linear, GradientKind::Radial] {
                for dither in [None, Some(4)] {
                    let mut doc = Document::new(16, 16);
                    doc.set_symmetry(symmetry);
                    draw(&mut doc, (1, 3), (6, 5), kind, dither);
                    for mirror in symmetry.mirrors((16, 16)) {
                        for at in (0..256).map(|i| (i % 16, i / 16)) {
                            let image = mirror.position(at);
                            assert_eq!(mirror.inverse().position(image), at);
                            // Where the images meet, the pattern may differ.
                            if dither.is_none() {
                                let cel = doc.active_cel();
                                let pixel = |at: (i32, i32)| cel.get(at.0, at.1);
                                assert_eq!(pixel(at), pixel(image), "{symmetry:?} {kind:?} {at:?}");
                            }
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn indexed_gradients_use_the_palette() {
        let mut doc = Document::new(9, 1);
        doc.line((0, 0), (0, 0), 1, BLACK);
        doc.convert_to_indexed();
        let pixels = [0, 6].map(|i| doc.sprite().pixel_for(crate::palette::DEFAULT[i], Some(i)));
        let area = doc.gradient_area((4, 0), &FillOptions::default()).unwrap();
        let gradient = Gradient { kind: GradientKind::Linear, dither: None, pixels };
        doc.draw_gradient(&area, (8, 0), &gradient);
        let palette = doc.sprite().palette();
        let color = |x| doc.sprite().color_at(0, x, 0).unwrap();
        assert!((1..9).all(|x| palette.contains(&color(x))));
        assert_eq!((color(4), color(8)), (doc.sprite().resolve(pixels[0]), doc.sprite().resolve(pixels[1])));
        assert_ne!(color(6), color(4));
        assert_ne!(color(6), color(8));
    }

    #[test]
    fn gradients_from_a_repetition_of_the_sprite() {
        let mut direct = Document::new(8, 8);
        draw(&mut direct, (1, 1), (5, 3), GradientKind::Linear, None);
        let mut doc = Document::new(8, 8);
        doc.set_tiled(Tiled { x: true, y: true });
        draw(&mut doc, (1 + 16, 1 - 8), (5 + 16, 3 - 8), GradientKind::Linear, None);
        assert_eq!(reds(&doc), reds(&direct));
    }
}
