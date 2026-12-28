use crate::Bounds;

/// Straight (unmultiplied) RGBA, 8 bits per channel.
pub type Color = [u8; 4];

/// What an [`Image`] holds. Depending on the image this is a colour, a palette
/// entry (see [`crate::Sprite::pixel_for`]) or a [`crate::Tile`]. Whatever it
/// is, the last byte is 0 for empty pixels.
pub type Pixel = [u8; 4];

pub const TRANSPARENT: Color = [0; 4];

/// Largest supported sprite width or height, in pixels.
pub const MAX_SIZE: u32 = 4096;

/// A rectangle of pixels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Region {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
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

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Image {
    width: u32,
    height: u32,
    pixels: Vec<Pixel>,
    /// How many pixels are not fully transparent.
    painted: usize,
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

    /// Rows from top to bottom.
    pub fn pixels(&self) -> &[Pixel] {
        &self.pixels
    }

    pub fn is_blank(&self) -> bool {
        self.painted == 0
    }

    /// The smallest region holding every painted pixel.
    pub fn painted_region(&self) -> Option<Region> {
        if self.is_blank() {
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

    pub(crate) fn index(&self, x: i32, y: i32) -> Option<usize> {
        let x = u32::try_from(x).ok().filter(|x| *x < self.width)?;
        let y = u32::try_from(y).ok().filter(|y| *y < self.height)?;
        Some(y as usize * self.width as usize + x as usize)
    }

    pub(crate) fn map(&self, f: impl Fn(Pixel) -> Pixel) -> Self {
        let pixels = self.pixels.iter().map(|pixel| f(*pixel)).collect();
        Self::from_pixels(self.width, self.height, pixels)
    }

    /// Sets a pixel and returns the previous one.
    pub(crate) fn replace(&mut self, index: usize, pixel: Pixel) -> Pixel {
        let before = std::mem::replace(&mut self.pixels[index], pixel);
        self.painted += usize::from(pixel[3] != 0);
        self.painted -= usize::from(before[3] != 0);
        before
    }
}
