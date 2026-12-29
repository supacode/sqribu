use std::sync::Arc;

use crate::{Bounds, memory::Parts};

/// Straight (unmultiplied) RGBA, 8 bits per channel.
pub type Color = [u8; 4];

/// What an [`Image`] holds. Depending on the image this is a colour, a palette
/// entry (see [`crate::Sprite::pixel_for`]) or a [`crate::Tile`]. Whatever it
/// is, the last byte is 0 for empty pixels.
pub type Pixel = [u8; 4];

pub const TRANSPARENT: Color = [0; 4];

/// Largest supported sprite width or height, in pixels.
pub const MAX_SIZE: u32 = 4096;

/// How far from its corner an image keeps artwork, which is as far as files can
/// say.
const REACH: i32 = 1 << 15;

/// How far past its edges, if all the way out would take too much memory.
const NEAR: i32 = MAX_SIZE as i32;

/// Most pixels of artwork to deal with at once if it reaches past the edges.
/// Beyond that, only what is inside counts.
const MAX_REACHING: i64 = 1 << 26;

/// A rectangle of pixels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Region {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
}

impl From<Region> for Bounds {
    fn from(region: Region) -> Self {
        Self {
            x: region.x as i32,
            y: region.y as i32,
            width: region.width as i32,
            height: region.height as i32,
        }
    }
}

impl Region {
    pub fn union(self, other: Self) -> Self {
        let x = self.x.min(other.x);
        let y = self.y.min(other.y);
        Self {
            x,
            y,
            width: (self.x + self.width).max(other.x + other.width) - x,
            height: (self.y + self.height).max(other.y + other.height) - y,
        }
    }
}

/// Artwork past the edges of an image.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
struct Outside {
    /// The smallest ones around all of it, seen from the corner of the image.
    /// They may cover the image.
    bounds: Bounds,
    /// As large as the bounds, with nothing where the image itself is.
    pixels: Image,
}

/// A picture of a fixed size. Moving it, or cutting the canvas down, can leave
/// artwork past its edges. That is kept too, but nothing can be drawn there.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Image {
    width: u32,
    height: u32,
    pixels: Vec<Pixel>,
    /// How many pixels are not fully transparent.
    painted: usize,
    /// `None` if there is nothing painted.
    outside: Option<Arc<Outside>>,
}

impl Image {
    /// A transparent image. Each side is clamped to `1..=MAX_SIZE`.
    pub fn new(width: u32, height: u32) -> Self {
        let width = width.clamp(1, MAX_SIZE);
        let height = height.clamp(1, MAX_SIZE);
        Self {
            width,
            height,
            pixels: vec![TRANSPARENT; width as usize * height as usize],
            painted: 0,
            outside: None,
        }
    }

    /// `pixels` holds rows from top to bottom and must fill the image.
    pub fn from_pixels(width: u32, height: u32, pixels: Vec<Pixel>) -> Self {
        assert_eq!(pixels.len(), width as usize * height as usize);
        let painted = pixels.iter().filter(|p| p[3] != 0).count();
        Self {
            width,
            height,
            pixels,
            painted,
            outside: None,
        }
    }

    /// With a pixel for each position within `bounds`.
    pub(crate) fn from_fn(bounds: Bounds, pixel: impl Fn(i32, i32) -> Pixel) -> Self {
        let rows = bounds.y..bounds.y + bounds.height;
        let pixels = rows.flat_map(|y| (bounds.x..bounds.x + bounds.width).map(move |x| (x, y)));
        let pixels = pixels.map(|(x, y)| pixel(x, y)).collect();
        Self::from_pixels(bounds.width as u32, bounds.height as u32, pixels)
    }

    pub fn width(&self) -> u32 {
        self.width
    }

    pub fn height(&self) -> u32 {
        self.height
    }

    /// Rows from top to bottom, without what is past the edges.
    pub fn pixels(&self) -> &[Pixel] {
        &self.pixels
    }

    /// Whether there is nothing at all, not even past the edges.
    pub fn is_blank(&self) -> bool {
        self.painted == 0 && self.outside.is_none()
    }

    /// The place it takes with its corner at a position.
    pub(crate) fn bounds_at(&self, (x, y): (i32, i32)) -> Bounds {
        let (width, height) = (self.width as i32, self.height as i32);
        Bounds { x, y, width, height }
    }

    /// Whether anything is painted inside of the edges.
    pub(crate) fn has_inside(&self) -> bool {
        self.painted != 0
    }

    /// Whether there is artwork past the edges.
    pub fn has_outside(&self) -> bool {
        self.outside.is_some()
    }

    /// The smallest region holding every painted pixel inside of the edges.
    pub fn painted_region(&self) -> Option<Region> {
        if self.painted == 0 {
            return None;
        }
        let mut region: Option<Region> = None;
        for (y, row) in self.pixels.chunks(self.width as usize).enumerate() {
            let Some(first) = row.iter().position(|p| p[3] != 0) else {
                continue;
            };
            let last = row.iter().rposition(|p| p[3] != 0).unwrap_or(first);
            let row = Region {
                x: first as u32,
                y: y as u32,
                width: (last - first + 1) as u32,
                height: 1,
            };
            region = Some(region.map_or(row, |r| r.union(row)));
        }
        region
    }

    pub fn get(&self, x: i32, y: i32) -> Option<Pixel> {
        self.index(x, y).map(|i| self.pixels[i])
    }

    /// The same, also past the edges.
    pub(crate) fn get_anywhere(&self, x: i32, y: i32) -> Option<Pixel> {
        self.get(x, y).or_else(|| {
            let outside = self.outside.as_ref()?;
            outside.pixels.get(x - outside.bounds.x, y - outside.bounds.y)
        })
    }

    pub(crate) fn index(&self, x: i32, y: i32) -> Option<usize> {
        let x = u32::try_from(x).ok().filter(|x| *x < self.width)?;
        let y = u32::try_from(y).ok().filter(|y| *y < self.height)?;
        Some(y as usize * self.width as usize + x as usize)
    }

    /// The same, but past the edges only what is painted. There is no end to the
    /// rest of that.
    pub(crate) fn map_filled(&self, f: impl Fn(Pixel) -> Pixel) -> Self {
        let inside = Self {
            outside: None,
            ..self.clone()
        };
        let change = |pixel: Pixel| if pixel[3] == 0 { pixel } else { f(pixel) };
        inside.map(&f).with_outside(self, |bounds, outside| (bounds, outside.map(change)))
    }

    /// Changes every pixel, also those past the edges.
    pub(crate) fn map(&self, f: impl Fn(Pixel) -> Pixel) -> Self {
        let change = |image: &Self| {
            let pixels = image.pixels.iter().map(|pixel| f(*pixel)).collect();
            Self::from_pixels(image.width, image.height, pixels)
        };
        let outside = self.outside.as_ref();
        let outside = outside.and_then(|old| Outside::new(old.bounds, change(&old.pixels)));
        Self {
            outside,
            ..change(self)
        }
    }

    /// The same with many pixels at once, whose order means nothing.
    pub(crate) fn map_pixels(&self, change: impl Fn(&mut [Pixel])) -> Self {
        let change = |image: &Self| {
            let mut pixels = image.pixels.clone();
            change(&mut pixels);
            Self::from_pixels(image.width, image.height, pixels)
        };
        let outside = self.outside.as_ref().and_then(|old| Outside::new(old.bounds, change(&old.pixels)));
        Self { outside, ..change(self) }
    }

    /// Sets a pixel and returns the previous one.
    pub(crate) fn replace(&mut self, index: usize, pixel: Pixel) -> Pixel {
        let before = std::mem::replace(&mut self.pixels[index], pixel);
        self.painted += usize::from(pixel[3] != 0);
        self.painted -= usize::from(before[3] != 0);
        before
    }

    /// Sets several pixels, given with their positions. Those past the edges are
    /// left out unless it `keeps` them.
    pub(crate) fn change(&mut self, changes: &[(i32, i32, Pixel)], keeps: bool) {
        let mut past = Vec::new();
        for change in changes {
            match self.index(change.0, change.1) {
                Some(index) => _ = self.replace(index, change.2),
                None => past.push(*change),
            }
        }
        let old = self.outside.as_ref().map(|outside| outside.bounds);
        let painted = past.iter().filter(|(.., pixel)| pixel[3] != 0);
        let pixel = |x, y| Bounds { x, y, width: 1, height: 1 };
        let around = painted.fold(old, |all, (x, y, _)| Some(all.map_or(pixel(*x, *y), |all| all.union(pixel(*x, *y)))));
        let Some(around) = around.filter(|_| keeps && !past.is_empty()) else {
            return;
        };
        let area = reachable(around, (self.width, self.height));
        // If all of it is too much, at least nothing goes that was there.
        if area.is_empty() || old.is_some_and(|old| old.intersection(area) != old) {
            return;
        }
        let mut pixels = Self::new(1, 1);
        (pixels.width, pixels.height) = (area.width as u32, area.height as u32);
        pixels.pixels = vec![TRANSPARENT; area.width as usize * area.height as usize];
        if let Some(outside) = &self.outside {
            let (left, top) = (outside.bounds.x - area.x, outside.bounds.y - area.y);
            let rows = outside.pixels.pixels.chunks(outside.pixels.width as usize);
            for (row, from) in (top as usize..).zip(rows) {
                let start = row * area.width as usize + left as usize;
                pixels.pixels[start..start + from.len()].copy_from_slice(from);
            }
        }
        for (x, y, pixel) in past {
            if let Some(index) = pixels.index(x - area.x, y - area.y) {
                pixels.pixels[index] = pixel;
            }
        }
        let pixels = Self::from_pixels(pixels.width, pixels.height, pixels.pixels);
        self.outside = Outside::new(area, pixels);
    }

    // Artwork past the edges.

    fn canvas(&self) -> Bounds {
        Bounds {
            x: 0,
            y: 0,
            width: self.width as i32,
            height: self.height as i32,
        }
    }

    /// All pixels: those inside, and then the ones around what is outside.
    pub(crate) fn sheets(&self) -> impl Iterator<Item = &[Pixel]> {
        let outside = self.outside.iter().map(|outside| outside.pixels.pixels());
        std::iter::once(self.pixels()).chain(outside)
    }

    /// How much memory the pixels take, without those outside.
    pub(crate) fn bytes(&self) -> usize {
        size_of_val(&self.pixels[..])
    }

    pub(crate) fn share_outside(&self, parts: &mut Parts) {
        self.outside.iter().for_each(|outside| parts.share(outside, outside.pixels.bytes()));
    }

    /// How many pixels are kept because of what is outside.
    pub(crate) fn outside_size(&self) -> u64 {
        self.outside.as_ref().map_or(0, |outside| outside.pixels.pixels.len() as u64)
    }

    /// How many pixels are painted, inside and outside.
    pub(crate) fn painted_anywhere(&self) -> usize {
        self.painted + self.outside.as_ref().map_or(0, |outside| outside.pixels.painted)
    }

    pub(crate) fn without_outside(self) -> Self {
        Self {
            outside: None,
            ..self
        }
    }

    /// The part within `bounds`, with nothing where the image does not reach.
    /// Leaves out what is outside.
    fn part(&self, bounds: Bounds) -> Self {
        let shared = bounds.intersection(self.canvas());
        let mut pixels = vec![TRANSPARENT; bounds.width as usize * bounds.height as usize];
        if !shared.is_empty() {
            let width = shared.width as usize;
            for y in shared.y..shared.y + shared.height {
                let from = y as usize * self.width as usize + shared.x as usize;
                let to = (y - bounds.y) as usize * bounds.width as usize + (shared.x - bounds.x) as usize;
                pixels[to..to + width].copy_from_slice(&self.pixels[from..from + width]);
            }
        }
        Self::from_pixels(bounds.width as u32, bounds.height as u32, pixels)
    }

    /// The smallest bounds around everything that is painted, inside and outside.
    pub(crate) fn painted_bounds(&self) -> Option<Bounds> {
        let inside = self.painted_region().map(Bounds::from);
        let outside = self.outside.as_ref().map(|outside| outside.bounds);
        match (inside, outside) {
            (Some(a), Some(b)) => Some(a.union(b)),
            (a, b) => a.or(b),
        }
    }

    /// Everything that is painted, inside and outside, and where that is.
    pub(crate) fn whole(&self) -> Option<(Bounds, Self)> {
        let bounds = self.painted_bounds()?;
        let mut whole = match &self.outside {
            None => return Some((bounds, self.part(bounds))),
            Some(outside) => outside.pixels.part(Bounds {
                x: bounds.x - outside.bounds.x,
                y: bounds.y - outside.bounds.y,
                ..bounds
            }),
        };
        // There is nothing in the way where the image itself is.
        let inside = bounds.intersection(self.canvas());
        if !inside.is_empty() {
            let width = inside.width as usize;
            for y in inside.y..inside.y + inside.height {
                let from = y as usize * self.width as usize + inside.x as usize;
                let to = (y - bounds.y) as usize * bounds.width as usize + (inside.x - bounds.x) as usize;
                whole.pixels[to..to + width].copy_from_slice(&self.pixels[from..from + width]);
            }
            whole.painted += self.painted;
        }
        Some((bounds, whole))
    }

    /// An image of some size with `content` on it, the corner of that at a
    /// position. What does not fit is kept outside unless it is very far away.
    pub(crate) fn placed((width, height): (u32, u32), (x, y): (i32, i32), content: &Self) -> Self {
        let canvas = Bounds {
            x: 0,
            y: 0,
            width: width as i32,
            height: height as i32,
        };
        let inside = content.part(Bounds {
            x: -x,
            y: -y,
            ..canvas
        });
        if inside.painted == content.painted {
            return inside;
        }
        let place = Bounds {
            x,
            y,
            width: content.width as i32,
            height: content.height as i32,
        };
        let area = reachable(place, (width, height));
        if area.is_empty() {
            return inside;
        }
        let mut rest = content.part(Bounds {
            x: area.x - x,
            y: area.y - y,
            ..area
        });
        let covered = area.intersection(canvas);
        if !covered.is_empty() {
            for row in covered.y..covered.y + covered.height {
                let start = (row - area.y) as usize * area.width as usize + (covered.x - area.x) as usize;
                rest.pixels[start..start + covered.width as usize].fill(TRANSPARENT);
            }
            rest = Self::from_pixels(rest.width, rest.height, rest.pixels);
        }
        Self {
            outside: Outside::new(area, rest),
            ..inside
        }
    }

    /// The same artwork on another canvas, which is `bounds` on this one.
    pub(crate) fn on_canvas(&self, bounds: Bounds) -> Self {
        let size = (bounds.width as u32, bounds.height as u32);
        match self.whole() {
            Some((place, whole)) => Self::placed(size, (place.x - bounds.x, place.y - bounds.y), &whole),
            None => Self::new(size.0, size.1),
        }
    }

    /// Takes over what is outside of an image, changed by `f`, which also says
    /// where it ends up. That has to be outside of this one.
    pub(crate) fn with_outside(self, of: &Self, f: impl Fn(Bounds, &Self) -> (Bounds, Self)) -> Self {
        let outside = of.outside.as_ref().and_then(|old| {
            let (bounds, pixels) = f(old.bounds, &old.pixels);
            Outside::new(bounds, pixels)
        });
        Self { outside, ..self }
    }
}

impl Outside {
    /// `None` if nothing is painted.
    fn new(bounds: Bounds, pixels: Image) -> Option<Arc<Self>> {
        let painted = Bounds::from(pixels.painted_region()?);
        let tight = Bounds {
            x: bounds.x + painted.x,
            y: bounds.y + painted.y,
            ..painted
        };
        let pixels = if tight == bounds { pixels } else { pixels.part(painted) };
        Some(Arc::new(Self {
            bounds: tight,
            pixels,
        }))
    }
}

/// How much of the bounds of some artwork is kept on a canvas.
pub(crate) fn reachable(bounds: Bounds, (width, height): (u32, u32)) -> Bounds {
    let canvas = Bounds {
        x: 0,
        y: 0,
        width: width as i32,
        height: height as i32,
    };
    let too_much = |area: Bounds| i64::from(area.width) * i64::from(area.height) > MAX_REACHING;
    let far = bounds.intersection(Bounds { x: -REACH, y: -REACH, width: 2 * REACH, height: 2 * REACH });
    // Some things need everything in between as well.
    if !far.is_empty() && !too_much(far.union(canvas)) {
        return far;
    }
    let near = bounds.intersection(Bounds {
        x: -NEAR,
        y: -NEAR,
        width: canvas.width + 2 * NEAR,
        height: canvas.height + 2 * NEAR,
    });
    if !near.is_empty() && too_much(near) {
        return near.intersection(canvas);
    }
    near
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(x: i32, y: i32, width: i32, height: i32) -> Bounds {
        Bounds {
            x,
            y,
            width,
            height,
        }
    }

    /// A pixel for each position, with holes in between.
    fn sample(bounds: Bounds) -> Image {
        Image::from_fn(bounds, |x, y| {
            if (x + 2 * y) % 5 == 0 { TRANSPARENT } else { [x as u8, y as u8, 0, 255] }
        })
    }

    #[test]
    fn nothing_is_lost_past_the_edges() {
        let content = sample(at(0, 0, 9, 7));
        for x in -12..8 {
            for y in -9..8 {
                let image = Image::placed((5, 4), (x, y), &content);
                assert_eq!((image.width(), image.height(), image.pixels().len()), (5, 4, 20));
                assert_eq!(image.painted_anywhere(), content.painted);
                for (left, top) in [(-14, -10), (0, 0), (3, 2), (9, 9)] {
                    let expected = content.get(left - x, top - y).unwrap_or(TRANSPARENT);
                    assert_eq!(image.get_anywhere(left, top).unwrap_or(TRANSPARENT), expected);
                }
                // However it got there, it is the same.
                let back = image.on_canvas(at(-x, -y, 9, 7));
                assert_eq!(back.on_canvas(at(3, 1, 5, 4)).on_canvas(at(-3, -1, 9, 7)), back);
                let (bounds, whole) = image.whole().unwrap();
                assert_eq!(Image::placed((5, 4), (bounds.x, bounds.y), &whole), image);
                let there = image.on_canvas(at(x, y, 5, 4));
                assert_eq!(there, content.on_canvas(at(0, 0, 5, 4)));
            }
        }
    }

    #[test]
    fn what_becomes_empty_is_no_longer_there() {
        let content = Image::from_pixels(3, 1, vec![[1, 0, 0, 255], [2, 0, 0, 255], [3, 0, 0, 255]]);
        let image = Image::placed((1, 1), (-2, 0), &content);
        assert!(image.has_outside());
        let less = image.map(|pixel| if pixel[0] == 1 { TRANSPARENT } else { pixel });
        assert_eq!(less.painted_bounds(), Some(at(-1, 0, 2, 1)));
        assert_eq!(less.get_anywhere(-1, 0), Some([2, 0, 0, 255]));
        assert!(image.map(|_| TRANSPARENT).is_blank());
        let far = Image::placed((1, 1), (REACH + 1, 0), &content);
        assert!(far.is_blank());
    }

    #[test]
    fn artwork_is_kept_very_far_away_unless_that_takes_too_much() {
        let place = at(-REACH, 5, 3, 1);
        assert_eq!(reachable(place, (64, 64)), place);
        assert_eq!(reachable(at(REACH - 2, 0, 3, 1), (64, 64)), at(REACH - 2, 0, 2, 1));
        // All that is in between would be more than a hundred million pixels.
        assert!(reachable(place, (4096, 4096)).is_empty());
        assert_eq!(reachable(at(-NEAR, 5, 3, 1), (4096, 4096)), at(-NEAR, 5, 3, 1));
        assert!(reachable(at(-REACH, -REACH, 3, 1), (64, 64)).is_empty());
        // What is near stays even if what is far can't.
        assert_eq!(reachable(at(-REACH, -9000, REACH, 9000), (64, 64)), at(-NEAR, -NEAR, NEAR, NEAR));

        let content = Image::from_pixels(3, 1, vec![[1, 0, 0, 255], [2, 0, 0, 255], [3, 0, 0, 255]]);
        let image = Image::placed((8, 8), (-20_000, 2), &content);
        assert_eq!(image.whole(), Some((at(-20_000, 2, 3, 1), content.clone())));
        // It can come back.
        assert_eq!(image.on_canvas(at(-20_000, 2, 3, 1)), content);
    }
}
