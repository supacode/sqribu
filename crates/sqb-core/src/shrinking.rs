//! Smaller versions of a picture, for showing it zoomed out. Each has half the
//! size of the one before, with the colors of the pixels it stands for mixed, so
//! that nothing vanishes however thin it is.

use std::ops::Range;

use crate::{Color, Image, Region, TRANSPARENT};

/// The sizes of a picture and its smaller versions.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Shrinking(Vec<(u32, u32)>);

impl Shrinking {
    /// With as many smaller versions as asked for, unless it gets down to a single
    /// pixel before.
    pub fn new(size: (u32, u32), count: usize) -> Self {
        let next = |(width, height): &(u32, u32)| {
            (*width > 1 || *height > 1).then(|| (width.div_ceil(2), height.div_ceil(2)))
        };
        Self(std::iter::successors(Some(size), next).take(count + 1).collect())
    }

    /// Without the picture itself.
    pub fn count(&self) -> usize {
        self.0.len() - 1
    }

    /// What changes in each version, from the picture itself down, when part of
    /// that does. It includes what is needed to work out the next one.
    fn parts(&self, region: Region) -> Vec<Region> {
        let mut parts = vec![region];
        for sizes in self.0.windows(2) {
            let part = parts[parts.len() - 1];
            parts.push(on_both(part, |range, across| {
                let (from, to) = along(sizes, across);
                range.start * to / from..(range.end * to).div_ceil(from)
            }));
        }
        for index in (1..parts.len()).rev() {
            let sizes = &self.0[index - 1..=index];
            let needed = on_both(parts[index], |range, across| {
                let (from, to) = along(sizes, across);
                range.start * from / to..(range.end * from).div_ceil(to)
            });
            parts[index - 1] = parts[index - 1].union(needed);
        }
        parts
    }

    /// The part of the picture that is needed to bring all versions up to date
    /// after a change to `region`.
    pub fn reach(&self, region: Region) -> Region {
        self.parts(region)[0]
    }

    /// The parts of the smaller versions that change along with `region`, from the
    /// largest one down. `image` is what [`Self::reach`] says of the picture.
    pub fn shrink(&self, region: Region, image: &Image) -> Vec<(Region, Image)> {
        let parts = self.parts(region);
        let mut smaller: Vec<(Region, Image)> = Vec::new();
        for (index, sizes) in self.0.windows(2).enumerate() {
            let from = smaller.last().map_or((parts[0], image), |(part, image)| (*part, image));
            let to = parts[index + 1];
            smaller.push((to, shrunk(from, to, sizes)));
        }
        smaller
    }
}

/// One side of the size before and after.
fn along(sizes: &[(u32, u32)], across: bool) -> (u32, u32) {
    let side = |size: (u32, u32)| if across { size.0 } else { size.1 };
    (side(sizes[0]), side(sizes[1]))
}

fn on_both(region: Region, change: impl Fn(Range<u32>, bool) -> Range<u32>) -> Region {
    let across = change(region.x..region.x + region.width, true);
    let down = change(region.y..region.y + region.height, false);
    Region { x: across.start, y: down.start, width: across.end - across.start, height: down.end - down.start }
}

/// The pixels that one of the next version stands for, as positions in the part
/// there is, and how much each of them counts. Odd sizes do not go in halves, so
/// that is up to three.
fn shares(range: Range<u32>, start: u32, (from, to): (u32, u32)) -> Vec<[(usize, u64); 3]> {
    let share = |at: u32| {
        let (begin, end) = (at * from, (at + 1) * from);
        let first = begin / to;
        [0, 1, 2].map(|step| {
            let pixel = first + step;
            let common = ((pixel + 1) * to).min(end).saturating_sub((pixel * to).max(begin));
            // Those that do not count need not be there.
            if common == 0 { ((first - start) as usize, 0) } else { ((pixel - start) as usize, common.into()) }
        })
    };
    range.map(share).collect()
}

fn shrunk((part, image): (Region, &Image), to: Region, sizes: &[(u32, u32)]) -> Image {
    if part.width == 2 * to.width && part.height == 2 * to.height && sizes[0] == (2 * sizes[1].0, 2 * sizes[1].1) {
        return halved(image);
    }
    let across = shares(to.x..to.x + to.width, part.x, along(sizes, true));
    let down = shares(to.y..to.y + to.height, part.y, along(sizes, false));
    let (pixels, width) = (image.pixels(), part.width as usize);
    let mut result = Vec::with_capacity(across.len() * down.len());
    for rows in &down {
        for columns in &across {
            let first = pixels[rows[0].0 * width + columns[0].0];
            // Mostly there is nothing to mix.
            let same = rows.iter().all(|(y, _)| columns.iter().all(|(x, _)| pixels[y * width + x] == first));
            let all = rows.iter().flat_map(|(y, tall)| {
                columns.iter().map(move |(x, wide)| (pixels[y * width + x], tall * wide))
            });
            result.push(if same { first } else { mixed(all) });
        }
    }
    Image::from_pixels(to.width, to.height, result)
}

/// The same for what goes in halves, which is quicker.
fn halved(image: &Image) -> Image {
    let width = image.width() as usize;
    let mut result = Vec::with_capacity(image.pixels().len() / 4);
    for rows in image.pixels().chunks_exact(2 * width) {
        let (upper, lower) = rows.split_at(width);
        for (a, b) in upper.as_chunks::<2>().0.iter().zip(lower.as_chunks::<2>().0) {
            let four = [a[0], a[1], b[0], b[1]];
            let same = a[0] == a[1] && b[0] == b[1] && a[0] == b[0];
            result.push(if same { a[0] } else { mixed(four.map(|color| (color, 1))) });
        }
    }
    Image::from_pixels(image.width() / 2, image.height() / 2, result)
}

/// The color that several pixels have from far away. Those that can be seen
/// through count less. Each comes with its share.
fn mixed(colors: impl IntoIterator<Item = (Color, u64)>) -> Color {
    let (mut sums, mut alpha, mut all) = ([0; 3], 0, 0);
    for ([r, g, b, a], share) in colors {
        let weight = share * u64::from(a);
        for (sum, part) in sums.iter_mut().zip([r, g, b]) {
            *sum += weight * u64::from(part);
        }
        alpha += weight;
        all += share;
    }
    let opacity = (alpha + all / 2) / all;
    if opacity == 0 {
        return TRANSPARENT;
    }
    let [r, g, b] = sums.map(|sum| ((sum + alpha / 2) / alpha) as u8);
    [r, g, b, opacity as u8]
}

#[cfg(test)]
mod tests {
    use super::*;

    const RED: Color = [255, 0, 0, 255];
    const BLUE: Color = [0, 0, 255, 255];

    fn whole(size: (u32, u32)) -> Region {
        Region { x: 0, y: 0, width: size.0, height: size.1 }
    }

    fn image((width, height): (u32, u32), color: impl Fn(u32, u32) -> Color) -> Image {
        let pixels = (0..height).flat_map(|y| (0..width).map(move |x| (x, y)));
        Image::from_pixels(width, height, pixels.map(|(x, y)| color(x, y)).collect())
    }

    #[test]
    fn thin_lines_get_fainter_but_stay() {
        let size = (16, 8);
        let shrinking = Shrinking::new(size, 3);
        let picture = image(size, |x, _| if x == 5 { RED } else { TRANSPARENT });
        let smaller = shrinking.shrink(whole(size), &picture);
        let sizes: Vec<_> = smaller.iter().map(|(_, image)| (image.width(), image.height())).collect();
        assert_eq!(sizes, [(8, 4), (4, 2), (2, 1)]);
        // Nothing dark comes in from what is transparent.
        for (index, (x, alpha)) in [(2, 128), (1, 64), (0, 32)].into_iter().enumerate() {
            assert_eq!(smaller[index].1.get(x, 0), Some([255, 0, 0, alpha]));
            assert_eq!(smaller[index].1.get(x + 1, 0), Some(TRANSPARENT));
        }
        let picture = image(size, |x, _| if x % 2 == 0 { RED } else { BLUE });
        let smaller = shrinking.shrink(whole(size), &picture);
        assert!(smaller.iter().all(|(_, image)| image.pixels().iter().all(|pixel| *pixel == [128, 0, 128, 255])));
    }

    #[test]
    fn odd_sizes_count_every_pixel_the_same() {
        let shrinking = Shrinking::new((3, 1), 8);
        assert_eq!(shrinking.count(), 2);
        // Each of the two gets one and a half.
        let picture = image((3, 1), |x, _| if x == 1 { RED } else { BLUE });
        let smaller = shrinking.shrink(whole((3, 1)), &picture);
        assert_eq!(smaller[0].1.pixels(), [[85, 0, 170, 255]; 2]);
        assert_eq!(smaller[1].1.pixels(), [[85, 0, 170, 255]]);
        assert_eq!(Shrinking::new((1, 1), 8).count(), 0);
    }

    #[test]
    fn a_part_becomes_what_all_of_it_would() {
        for size in [(64, 32), (37, 23), (5, 61), (1, 9)] {
            let shrinking = Shrinking::new(size, 5);
            let picture = image(size, |x, y| {
                let mix = (x * 31) ^ (y * 57);
                [mix as u8, (mix * 7) as u8, (x * y) as u8, if mix % 3 == 0 { 0 } else { (mix * 11) as u8 }]
            });
            let all = shrinking.shrink(whole(size), &picture);
            let (width, height) = (size.0.min(4), size.1.min(3));
            for (x, y) in [(0, 0), (size.0 / 2, size.1 / 3), (size.0, size.1)] {
                let region = Region { x: x.min(size.0 - width), y: y.min(size.1 - height), width, height };
                let reach = shrinking.reach(region);
                let part = image((reach.width, reach.height), |x, y| {
                    picture.get((x + reach.x) as i32, (y + reach.y) as i32).unwrap()
                });
                for ((at, part), (_, all)) in shrinking.shrink(region, &part).into_iter().zip(&all) {
                    for (index, pixel) in part.pixels().iter().enumerate() {
                        let index = index as u32;
                        let (x, y) = (at.x + index % at.width, at.y + index / at.width);
                        assert_eq!(Some(*pixel), all.get(x as i32, y as i32), "{size:?} {region:?}");
                    }
                }
            }
        }
    }
}
