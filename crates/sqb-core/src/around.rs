//! Effects where a new colour depends on the pixels around the old one:
//! outlines, matrices and despeckling.

use crate::{Bounds, Channels, Color, Effect, Image, Matrix, Pixel, TRANSPARENT, Tiled, image::reachable};

/// Largest width and height of the area to look at for despeckling.
pub const MAX_DESPECKLE: u8 = 25;

/// Where an outline goes: the eight positions around a pixel row by row, with
/// the pixel itself in the middle, which means nothing.
pub type Directions = [bool; 9];

/// Pixels with as much around them as is needed, so that nothing has to be
/// checked while going through them.
struct Padded {
    colors: Vec<Color>,
    stride: usize,
    /// Where the first of the pixels is.
    first: usize,
    width: usize,
    height: usize,
}

/// How far to look to the left, up, right and down.
type Reach = [i32; 4];

impl Effect {
    /// `None` if only the colour of a pixel itself matters.
    pub(crate) fn reach(&self) -> Option<Reach> {
        match self {
            Self::Outline { .. } => Some([1; 4]),
            Self::Matrix(matrix) => Some([matrix.size() as i32 / 2; 4]),
            Self::Despeckle { width, height } => {
                let size = [*width, *height].map(|size| i32::from(size.clamp(1, MAX_DESPECKLE)));
                let before = size.map(|size| size / 2);
                Some([before[0], before[1], size[0] - 1 - before[0], size[1] - 1 - before[1]])
            }
            _ => None,
        }
    }

    /// Changes a part of an image. It takes over the pixels from `color` on
    /// turned back by `pixel`, if `within` says that they are to be changed.
    /// Without a part, all artwork changes, also what is outside.
    pub(crate) fn applied_around(
        &self,
        image: &Image,
        part: Option<(Bounds, &dyn Fn(i32, i32) -> bool)>,
        (channels, tiled): (Channels, Tiled),
        color: impl Fn(Pixel) -> Color,
        pixel: impl Fn(Color) -> Pixel,
    ) -> Image {
        let Some(reach) = self.reach() else {
            return image.clone();
        };
        let size = (image.width(), image.height());
        let canvas = Bounds { x: 0, y: 0, width: size.0 as i32, height: size.1 as i32 };
        let area = if tiled == Tiled::default() { area_of(image, reach) } else { canvas };
        let region = part.map_or(area, |(bounds, _)| bounds.intersection(canvas));
        if region.is_empty() {
            return image.clone();
        }

        // Where to find something that is so far from the edge of the area.
        let places = |start: i32, count: i32, (low, size): (i32, i32), tiled: bool| -> Vec<i32> {
            let place = |at: i32| match tiled {
                true => (at - low).rem_euclid(size) + low,
                false => at.clamp(low, low + size - 1),
            };
            (start..start + count).map(place).collect()
        };
        let [left, up, right, down] = reach;
        let across = places(region.x - left, region.width + left + right, (area.x, area.width), tiled.x);
        let along = places(region.y - up, region.height + up + down, (area.y, area.height), tiled.y);
        let old = |x: i32, y: i32| image.get_anywhere(x, y).unwrap_or(TRANSPARENT);
        let colors = along.iter().flat_map(|y| across.iter().map(|x| color(old(*x, *y))));
        let padded = Padded {
            colors: colors.collect(),
            stride: across.len(),
            first: up as usize * across.len() + left as usize,
            width: region.width as usize,
            height: region.height as usize,
        };
        let new = padded.changed(self, reach, channels);

        let position = |index: usize| {
            let (x, y) = (index % padded.width, index / padded.width);
            (region.x + x as i32, region.y + y as i32)
        };
        // Pixels that look the same may still be different ones.
        let turned = |index: usize, color: Color| {
            let (x, y) = position(index);
            if color == padded.color(index) { old(x, y) } else { pixel(color) }
        };
        if part.is_none() && area != canvas {
            let pixels = new.iter().enumerate().map(|(index, color)| turned(index, *color));
            let changed = Image::from_pixels(area.width as u32, area.height as u32, pixels.collect());
            return Image::placed(size, (area.x, area.y), &changed);
        }
        let mut changed = image.clone();
        for (index, color) in new.iter().enumerate() {
            let (x, y) = position(index);
            if part.is_none_or(|(_, within)| within(x, y))
                && let Some(place) = changed.index(x, y)
            {
                changed.replace(place, turned(index, *color));
            }
        }
        changed
    }
}

/// The canvas, and where there is artwork past an edge, that as well with room
/// to grow. Whatever is even further away looks like the closest pixel, so that
/// pictures do not fade at their edges.
fn area_of(image: &Image, [left, up, right, down]: Reach) -> Bounds {
    let size = (image.width() as i32, image.height() as i32);
    let canvas = Bounds { x: 0, y: 0, width: size.0, height: size.1 };
    let Some(painted) = image.painted_bounds().filter(|_| image.has_outside()) else {
        return canvas;
    };
    // An effect that looks to the right grows to the left.
    let grown = |low: i32, count: i32, size: i32, before: i32, after: i32| {
        let start = if low < 0 { low - after } else { 0 };
        let end = if low + count > size { low + count + before } else { size };
        (start, end - start)
    };
    let (x, width) = grown(painted.x, painted.width, size.0, left, right);
    let (y, height) = grown(painted.y, painted.height, size.1, up, down);
    reachable(Bounds { x, y, width, height }, (image.width(), image.height()))
}

impl Padded {
    fn color(&self, index: usize) -> Color {
        self.colors[self.first + index / self.width * self.stride + index % self.width]
    }

    /// What all pixels become.
    fn changed(&self, effect: &Effect, reach: Reach, channels: Channels) -> Vec<Color> {
        let mut new = vec![TRANSPARENT; self.width * self.height];
        match effect {
            Effect::Outline { color, background, inside, directions } => {
                let offsets = self.outline_offsets(directions, *inside);
                let filled = |color: Color| color[3] != 0 && color != *background;
                self.rows(&mut new, |from, row| {
                    for (new, from) in row.iter_mut().zip(from..) {
                        let old = self.colors[from];
                        let borders = |offset: &isize| {
                            filled(self.colors[from.wrapping_add_signed(*offset)]) != *inside
                        };
                        let on = filled(old) == *inside && offsets.iter().any(borders);
                        *new = if on { *color } else { old };
                    }
                });
            }
            Effect::Matrix(matrix) => self.weigh(&mut new, matrix, channels[3]),
            Effect::Despeckle { .. } => self.despeckle(&mut new, reach, channels[3]),
            _ => {}
        }
        for (index, new) in new.iter_mut().enumerate() {
            let old = self.color(index);
            *new = std::array::from_fn(|i| if channels[i] { new[i] } else { old[i] });
            // Nothing is nothing, whatever colour it had.
            if new[3] == 0 {
                *new = TRANSPARENT;
            }
        }
        new
    }

    /// Fills the rows, several at once. `fill` gets where the first pixel of a
    /// row is among the colours.
    fn rows(&self, new: &mut [Color], fill: impl Fn(usize, &mut [Color]) + Sync) {
        let threads = std::thread::available_parallelism().map_or(1, usize::from);
        let threads = threads.min(self.width * self.height / 4096 + 1);
        let count = self.height.div_ceil(threads);
        let fill = &fill;
        std::thread::scope(|scope| {
            for (part, rows) in new.chunks_mut(count * self.width).enumerate() {
                let mut work = move || {
                    for (y, row) in rows.chunks_mut(self.width).enumerate() {
                        fill(self.first + (part * count + y) * self.stride, row);
                    }
                };
                // Starting a thread for a small picture takes longer than it does.
                if threads == 1 { work() } else { drop(scope.spawn(work)) }
            }
        });
    }

    /// Where a pixel has to look to know if it is part of an outline.
    fn outline_offsets(&self, directions: &Directions, inside: bool) -> Vec<isize> {
        let on = directions.iter().enumerate().filter(|(index, on)| **on && *index != 4);
        let offsets = on.map(|(index, _)| {
            let offset = (index as isize / 3 - 1) * self.stride as isize + index as isize % 3 - 1;
            // Above the artwork, it is below. But the upper edge of the artwork
            // is where there is nothing above.
            if inside { offset } else { -offset }
        });
        offsets.collect()
    }

    fn weigh(&self, new: &mut [Color], matrix: &Matrix, alpha: bool) {
        let (size, half) = (matrix.size() as isize, matrix.size() as isize / 2);
        let values = matrix.values().iter().enumerate().filter(|(_, value)| **value != 0);
        let weights: Vec<(isize, f32)> = values
            .map(|(index, value)| {
                let (x, y) = (index as isize % size - half, index as isize / size - half);
                (y * self.stride as isize + x, *value as f32)
            })
            .collect();
        let signed = weights.iter().any(|(_, weight)| *weight < 0.0);
        let sum = matrix.sum() as f32;
        let (divisor, bias) = (matrix.divides_by() as f32, matrix.bias as f32);
        // Colours count as much as they can be seen.
        let colors: Vec<[f32; 4]> = self.colors.iter().map(|[r, g, b, a]| {
            let [r, g, b, a] = [*r, *g, *b, *a].map(f32::from);
            [r * a / 255.0, g * a / 255.0, b * a / 255.0, a / 255.0]
        }).collect();
        self.rows(new, |from, row| {
            for (new, from) in row.iter_mut().zip(from..) {
                let old = self.colors[from];
                if old[3] == 0 && !alpha {
                    continue;
                }
                let (mut total, mut seen) = ([0.0; 4], [0.0; 4]);
                for (offset, weight) in &weights {
                    let color = &colors[from.wrapping_add_signed(*offset)];
                    for i in 0..4 {
                        total[i] += color[i] * weight;
                    }
                    if signed {
                        for i in 0..4 {
                            seen[i] += color[i] * weight.abs();
                        }
                    }
                }
                let seen = if signed { seen } else { total };
                let value = |value: f32| (value / divisor + bias).round().clamp(0.0, 255.0) as u8;
                *new = std::array::from_fn(|i| {
                    if i == 3 {
                        value(total[3] * 255.0)
                    } else if seen[3] == 0.0 {
                        old[i]
                    } else {
                        // What is missing counts as the average of the rest. As
                        // black, it would put dark edges around everything.
                        value(total[i] + (sum - total[3]) * seen[i] / seen[3])
                    }
                });
            }
        });
    }

    /// Gives pixels the value in the middle of those around them.
    fn despeckle(&self, new: &mut [Color], [left, up, right, down]: Reach, alpha: bool) {
        let [left, up, right, down] = [left, up, right, down].map(|reach| reach as usize);
        self.rows(new, |first, row| {
            let mut counts = Counts::default();
            let column = |from: usize| (from - up * self.stride..=from + down * self.stride).step_by(self.stride);
            for from in first - left..first + right {
                column(from).for_each(|at| counts.count(self.colors[at], true));
            }
            for (new, from) in row.iter_mut().zip(first..) {
                column(from + right).for_each(|at| counts.count(self.colors[at], true));
                if alpha || self.colors[from][3] != 0 {
                    *new = counts.middle();
                }
                column(from - left).for_each(|at| counts.count(self.colors[at], false));
            }
        });
    }
}

/// How often each value of each channel is there. What is transparent has no
/// colour to count.
struct Counts {
    values: [[u16; 256]; 4],
    /// The same for 16 values each, to find the middle sooner.
    groups: [[u16; 16]; 4],
    visible: u16,
    all: u16,
}

impl Default for Counts {
    fn default() -> Self {
        Self { values: [[0; 256]; 4], groups: [[0; 16]; 4], visible: 0, all: 0 }
    }
}

impl Counts {
    fn count(&mut self, color: Color, more: bool) {
        let step = |count: &mut u16| *count = if more { *count + 1 } else { *count - 1 };
        step(&mut self.all);
        let first = if color[3] == 0 { 3 } else { 0 };
        if first == 0 {
            step(&mut self.visible);
        }
        for (channel, value) in color.into_iter().enumerate().skip(first) {
            step(&mut self.values[channel][usize::from(value)]);
            step(&mut self.groups[channel][usize::from(value / 16)]);
        }
    }

    fn middle(&self) -> Color {
        std::array::from_fn(|channel| {
            let mut left = if channel == 3 { self.all } else { self.visible } / 2;
            let mut index = 0;
            let groups = &self.groups[channel];
            while index < 15 && groups[index] <= left {
                left -= groups[index];
                index += 1;
            }
            index *= 16;
            let values = &self.values[channel];
            while index < 255 && values[index] <= left {
                left -= values[index];
                index += 1;
            }
            index as u8
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Adjustment, ColorMode, Document, Selection, Tile};

    const O: Color = TRANSPARENT;
    const RED: Color = [200, 40, 30, 255];
    const LINE: Color = [1, 2, 3, 255];
    const ROUND: Directions = [false, true, false, true, false, true, false, true, false];

    fn outline(inside: bool, directions: Directions) -> Effect {
        Effect::Outline { color: LINE, background: O, inside, directions }
    }

    fn by(effect: Effect) -> Adjustment {
        Adjustment {
            effect,
            channels: [true; 4],
            cels: None,
            palette: false,
            tiled: Tiled::default(),
        }
    }

    fn document(rows: &[&str]) -> Document {
        let mut doc = Document::new(rows[0].len() as u32, rows.len() as u32);
        for (y, row) in rows.iter().enumerate() {
            for (x, letter) in row.chars().enumerate().filter(|(_, letter)| *letter == '#') {
                assert_eq!(letter, '#');
                doc.stamp(x as i32, y as i32, 1, RED);
            }
        }
        doc.commit();
        doc
    }

    /// `#` for the artwork, `o` for its outline.
    fn drawn(doc: &Document) -> Vec<String> {
        let sprite = doc.sprite();
        let row = |y: u32| (0..sprite.width()).map(move |x| {
            match sprite.color_at(0, x as i32, y as i32).unwrap() {
                O => '.',
                LINE => 'o',
                RED => '#',
                other => panic!("{other:?}"),
            }
        });
        (0..sprite.height()).map(|y| row(y).collect()).collect()
    }

    #[test]
    fn outlines_in_all_directions() {
        let artwork = [".....", ".##..", ".##..", "....."];
        let outlined = |effect: Effect| {
            let mut doc = document(&artwork);
            doc.adjust(&by(effect));
            drawn(&doc)
        };
        assert_eq!(outlined(outline(false, ROUND)), [".oo..", "o##o.", "o##o.", ".oo.."]);
        assert_eq!(outlined(outline(false, [true; 9])), ["oooo.", "o##o.", "o##o.", "oooo."]);
        assert_eq!(outlined(outline(true, ROUND)), [".....", ".oo..", ".oo..", "....."]);
        // Up is up on both sides of the edge.
        let up = std::array::from_fn(|index| index == 1);
        assert_eq!(outlined(outline(false, up)), [".oo..", ".##..", ".##..", "....."]);
        assert_eq!(outlined(outline(true, up)), [".....", ".oo..", ".##..", "....."]);
        // The middle is no direction.
        let none = std::array::from_fn(|index| index == 4);
        assert_eq!(outlined(outline(false, none)), artwork);
    }

    #[test]
    fn outlines_at_the_edges() {
        let mut doc = document(&["#..", "...", "..."]);
        // The picture seems to go on past its edges.
        doc.adjust(&by(outline(true, ROUND)));
        assert_eq!(drawn(&doc), ["o..", "...", "..."]);
        doc.undo();
        let mut wrapped = by(outline(false, ROUND));
        doc.adjust(&wrapped);
        assert_eq!(drawn(&doc), ["#o.", "o..", "..."]);
        doc.undo();
        wrapped.tiled = Tiled { x: true, y: false };
        doc.adjust(&wrapped);
        assert_eq!(drawn(&doc), ["#oo", "o..", "..."]);
        let mut full = document(&["##", "##"]);
        full.adjust(&by(outline(true, [true; 9])));
        assert_eq!(drawn(&full), ["##", "##"]);
    }

    #[test]
    fn outlines_of_artwork_past_the_edges() {
        let mut doc = document(&["#...", "...."]);
        doc.set_canvas(Bounds { x: 1, y: 0, width: 3, height: 2 }).unwrap();
        doc.adjust(&by(outline(false, ROUND)));
        assert_eq!(drawn(&doc), ["o..", "..."]);
        doc.set_canvas(Bounds { x: -3, y: 0, width: 5, height: 2 }).unwrap();
        assert_eq!(drawn(&doc), [".o#o.", "..o.."]);
        // As tiles of a pattern, only the canvas counts, and the rest stays.
        let mut doc = document(&["#...", "...."]);
        doc.set_canvas(Bounds { x: 1, y: 0, width: 3, height: 2 }).unwrap();
        let mut wrapped = by(outline(false, ROUND));
        wrapped.tiled = Tiled { x: true, y: true };
        doc.stamp(2, 0, 1, RED);
        doc.commit();
        doc.adjust(&wrapped);
        doc.set_canvas(Bounds { x: -1, y: 0, width: 4, height: 2 }).unwrap();
        assert_eq!(drawn(&doc), ["#oo#", "...o"]);
    }

    #[test]
    fn outlines_of_what_is_selected_and_on_a_background() {
        let mut doc = document(&["....", ".##.", "...."]);
        doc.select(Selection::rect(Bounds { x: -2, y: 0, width: 4, height: 9 }));
        doc.adjust(&by(outline(false, ROUND)));
        assert_eq!(drawn(&doc), [".o..", "o##.", ".o.."]);
        doc.select(None);

        let mut doc = document(&["###", "###", "###"]);
        doc.stamp(1, 1, 1, [9, 9, 9, 255]);
        doc.commit();
        let directions = ROUND;
        doc.adjust(&by(Effect::Outline { color: LINE, background: RED, inside: false, directions }));
        assert_eq!(doc.sprite().color_at(0, 1, 0), Some(LINE));
        assert_eq!(doc.sprite().color_at(0, 0, 0), Some(RED));
        assert_eq!(doc.sprite().color_at(0, 1, 1), Some([9, 9, 9, 255]));
    }

    fn row(doc: &Document) -> Vec<Color> {
        doc.active_cel().pixels().to_vec()
    }

    fn painted(colors: &[Color]) -> Document {
        let mut doc = Document::new(colors.len() as u32, 1);
        for (x, color) in colors.iter().enumerate().filter(|(_, color)| color[3] != 0) {
            doc.stamp(x as i32, 0, 1, *color);
        }
        doc.commit();
        doc
    }

    fn weighted(values: [i32; 3]) -> Matrix {
        let [a, b, c] = values;
        Matrix::new(3, vec![0, 0, 0, a, b, c, 0, 0, 0])
    }

    #[test]
    fn matrices() {
        let (dark, light) = ([10, 20, 30, 255], [110, 120, 130, 255]);
        let mut doc = painted(&[dark, dark, light, light]);
        let mut blur = by(Effect::Matrix(weighted([1, 2, 1])));
        doc.adjust(&blur);
        // Edges do not get darker or transparent.
        assert_eq!(row(&doc), [dark, [35, 45, 55, 255], [85, 95, 105, 255], light]);
        doc.undo();
        blur.tiled.x = true;
        blur.channels = [true, false, false, true];
        doc.adjust(&blur);
        assert_eq!(row(&doc), [[35, 20, 30, 255], [35, 20, 30, 255], [85, 120, 130, 255], [85, 120, 130, 255]]);
        doc.undo();
        // The first value is for the pixel on the left.
        doc.adjust(&by(Effect::Matrix(weighted([1, 0, 0]))));
        assert_eq!(row(&doc), [dark, dark, dark, light]);
        doc.undo();
        let mut edges = weighted([-1, 1, 0]);
        edges.bias = 5;
        edges.divisor = Some(2);
        let mut edges = by(Effect::Matrix(edges));
        edges.channels[3] = false;
        doc.adjust(&edges);
        assert_eq!(row(&doc), [[5, 5, 5, 255], [5, 5, 5, 255], [55, 55, 55, 255], [5, 5, 5, 255]]);
    }

    #[test]
    fn what_is_transparent_has_no_color_to_mix_in() {
        let mut doc = painted(&[O, O, RED, RED, O]);
        let mut blur = by(Effect::Matrix(weighted([1, 2, 1])));
        doc.adjust(&blur);
        let faint = |alpha| [200, 40, 30, alpha];
        assert_eq!(row(&doc), [O, faint(64), faint(191), faint(191), faint(64)]);
        doc.undo();
        blur.channels[3] = false;
        let before = row(&doc);
        doc.adjust(&blur);
        assert_eq!(row(&doc), before);
        // Nor is it a difference to be made sharper.
        for made in Matrix::ready_made().into_iter().filter(|made| made.name.starts_with("Sharpen")) {
            blur.effect = Effect::Matrix(made.matrix);
            doc.adjust(&blur);
            assert_eq!(row(&doc), before);
        }
    }

    /// What it should be, found in the most simple way.
    fn middle(doc: &Document, (x, y): (i32, i32), (width, height): (i32, i32)) -> Color {
        let sprite = doc.sprite();
        let size = (sprite.width() as i32, sprite.height() as i32);
        let mut around = Vec::new();
        for dy in 0..height {
            for dx in 0..width {
                let at = (x + dx - width / 2, y + dy - height / 2);
                around.push(sprite.color_at(0, at.0.clamp(0, size.0 - 1), at.1.clamp(0, size.1 - 1)).unwrap());
            }
        }
        let seen: Vec<Color> = around.iter().filter(|color| color[3] != 0).copied().collect();
        let of = |colors: &[Color], channel: usize| {
            let mut values: Vec<u8> = colors.iter().map(|color| color[channel]).collect();
            values.sort_unstable();
            values.get(values.len() / 2).copied().unwrap_or(0)
        };
        let alpha = of(&around, 3);
        if alpha == 0 { O } else { [of(&seen, 0), of(&seen, 1), of(&seen, 2), alpha] }
    }

    #[test]
    fn despeckling() {
        let mut doc = Document::new(80, 70);
        let mut state = 7_u32;
        let mut random = |below: u32| {
            state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (state >> 16) % below
        };
        for y in 0..70 {
            for x in 0..80 {
                if random(3) != 0 {
                    let color = [random(256) as u8, random(40) as u8, 255 - random(9) as u8, 1 + random(255) as u8];
                    doc.stamp(x, y, 1, color);
                }
            }
        }
        doc.commit();
        for (width, height) in [(3, 3), (1, 1), (4, 1), (2, 5), (25, 9)] {
            let expected = |x: i32, y: i32| middle(&doc, (x, y), (width.into(), height.into()));
            let expected: Vec<Color> = (0..70).flat_map(|y| (0..80).map(move |x| (x, y)))
                .map(|(x, y)| expected(x, y))
                .collect();
            doc.adjust(&by(Effect::Despeckle { width, height }));
            assert!(row(&doc) == expected, "{width} × {height}");
            if (width, height) != (1, 1) {
                doc.undo();
            }
        }
    }

    #[test]
    fn tiles_are_changed_on_their_own() {
        let mut doc = Document::new(8, 4);
        doc.add_tilemap(None, 4, 4);
        doc.set_tile_mode(false);
        doc.stamp(3, 1, 1, RED);
        doc.commit();
        doc.set_tile_mode(true);
        doc.stamp(1, 0, 1, Tile { index: 1, ..Tile::EMPTY }.to_pixel());
        doc.commit();
        let mut wrapped = by(outline(false, ROUND));
        doc.adjust(&wrapped);
        assert_eq!(drawn(&doc), ["...o...o", "..o#..o#", "...o...o", "........"]);
        doc.undo();
        wrapped.tiled.x = true;
        doc.select(Selection::rect(Bounds { x: 0, y: 0, width: 5, height: 9 }));
        doc.adjust(&wrapped);
        assert_eq!(drawn(&doc), ["...o...o", "o.o#o.o#", "...o...o", "........"]);
    }

    #[test]
    fn indexed_sprites_take_the_closest_colors() {
        let mut doc = document(&["...", ".#.", "..."]);
        doc.convert_to_indexed();
        doc.set_palette(&[O, RED, [0, 0, 0, 255], RED], false);
        doc.adjust(&by(outline(false, ROUND)));
        assert!(matches!(doc.sprite().color_mode(), ColorMode::Indexed { .. }));
        assert_eq!(doc.sprite().color_at(0, 0, 1), Some([0, 0, 0, 255]));
        assert_eq!(doc.sprite().color_at(0, 1, 1), Some(RED));
        assert_eq!(doc.sprite().color_at(0, 0, 0), Some(O));
    }
}
