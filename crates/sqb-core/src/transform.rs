use crate::{Bounds, Image, Pixel, Tile};

/// Ways to turn something over that do not need new pixels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Transform {
    FlipX,
    FlipY,
    HalfTurn,
    Clockwise,
    Counterclockwise,
}

impl Transform {
    /// Whether width and height trade places.
    pub fn swaps_sides(self) -> bool {
        matches!(self, Self::Clockwise | Self::Counterclockwise)
    }

    /// Where the pixel that ends up at a position comes from, in something that
    /// was `width`×`height` large.
    pub(crate) fn source(self, (x, y): (i32, i32), (width, height): (i32, i32)) -> (i32, i32) {
        match self {
            Self::FlipX => (width - 1 - x, y),
            Self::FlipY => (x, height - 1 - y),
            Self::HalfTurn => (width - 1 - x, height - 1 - y),
            Self::Clockwise => (y, height - 1 - x),
            Self::Counterclockwise => (width - 1 - y, x),
        }
    }

    /// Where `bounds` end up when something `width`×`height` large is turned that
    /// they are in.
    pub(crate) fn place(self, bounds: Bounds, (width, height): (i32, i32)) -> Bounds {
        let Bounds { x, y, .. } = bounds;
        let from_right = width - x - bounds.width;
        let from_bottom = height - y - bounds.height;
        let (x, y) = match self {
            Self::FlipX => (from_right, y),
            Self::FlipY => (x, from_bottom),
            Self::HalfTurn => (from_right, from_bottom),
            Self::Clockwise => (from_bottom, x),
            Self::Counterclockwise => (y, from_right),
        };
        let (width, height) = if self.swaps_sides() {
            (bounds.height, bounds.width)
        } else {
            (bounds.width, bounds.height)
        };
        Bounds {
            x,
            y,
            width,
            height,
        }
    }

    /// What `bounds` turn into, around their middle. Turning back gives the
    /// same ones again, even if the middle is between pixels.
    pub(crate) fn bounds(self, bounds: Bounds) -> Bounds {
        if !self.swaps_sides() {
            return bounds;
        }
        let half = (bounds.width - bounds.height) / 2;
        Bounds {
            x: bounds.x + half,
            y: bounds.y - half,
            width: bounds.height,
            height: bounds.width,
        }
    }

    /// The same for one cell of a tilemap.
    fn tile(self, pixel: Pixel) -> Pixel {
        let mut tile = Tile::from_pixel(pixel);
        if self.swaps_sides() {
            std::mem::swap(&mut tile.flip_x, &mut tile.flip_y);
            tile.swap_axes ^= true;
        }
        tile.flip_x ^= matches!(self, Self::FlipX | Self::HalfTurn | Self::Clockwise);
        tile.flip_y ^= matches!(self, Self::FlipY | Self::HalfTurn | Self::Counterclockwise);
        tile.to_pixel()
    }

    pub(crate) fn image(self, image: &Image, tiles: bool) -> Image {
        let old = (image.width() as i32, image.height() as i32);
        let (width, height) = if self.swaps_sides() { (old.1, old.0) } else { old };
        let positions = (0..height).flat_map(|y| (0..width).map(move |x| (x, y)));
        let pixels = positions.map(|at| {
            let (x, y) = self.source(at, old);
            let pixel = image.pixels()[(y * old.0 + x) as usize];
            if tiles { self.tile(pixel) } else { pixel }
        });
        let turned = Image::from_pixels(width as u32, height as u32, pixels.collect());
        turned.with_outside(image, |bounds, outside| (self.place(bounds, old), self.image(outside, tiles)))
    }
}
