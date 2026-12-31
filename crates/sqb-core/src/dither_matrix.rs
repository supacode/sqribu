//! Patterns for mixing colors: which of their cells get the second color first.

use std::sync::Arc;

use crate::{Color, ColorMode, Sprite, ToGray, gradient::bayer};

/// The widest and tallest pattern that an image can have.
pub const MAX_DITHER: u32 = 128;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DitherMatrix {
    width: u32,
    height: u32,
    /// For each cell, how many others come before it.
    ranks: Arc<[u32]>,
}

impl DitherMatrix {
    /// The pattern by Bryce Bayer that is this wide: one of [`crate::DITHER_SIZES`].
    pub fn bayer(size: u32) -> Self {
        let ranks = (0..size * size).map(|cell| bayer(size, cell % size, cell / size)).collect();
        Self { width: size, height: size, ranks }
    }

    /// A pattern with a value for each cell, where the lowest come first. There is
    /// none if the numbers do not fit, or if all cells are the same.
    pub fn from_values(width: u32, height: u32, values: &[u32]) -> Option<Self> {
        let sizes = 1..=MAX_DITHER;
        if !sizes.contains(&width) || !sizes.contains(&height) || values.len() != (width * height) as usize {
            return None;
        }
        let mut sorted = values.to_vec();
        sorted.sort_unstable();
        if sorted.first() == sorted.last() {
            return None;
        }
        // Equal ones change together, when half of them should have.
        let rank = |value: &u32| {
            let below = sorted.partition_point(|other| other < value);
            let same = sorted.partition_point(|other| other <= value) - below;
            (below + (same - 1) / 2) as u32
        };
        Some(Self { width, height, ranks: values.iter().map(rank).collect() })
    }

    /// The pattern in an image: dark pixels come first, or those with low numbers
    /// if it is indexed.
    pub fn from_sprite(sprite: &Sprite) -> Option<Self> {
        let values: Vec<u32> = match sprite.color_mode {
            ColorMode::Indexed { transparent } if sprite.is_flat() => {
                let pixels = sprite.layers[0].cel(0).pixels().iter();
                pixels.map(|pixel| if pixel[3] == 0 { transparent } else { pixel[0] }.into()).collect()
            }
            _ => {
                let light = |color: &Color| ToGray::Luminance.gray(*color)[0].into();
                sprite.flatten(0).pixels().iter().map(light).collect()
            }
        };
        Self::from_values(sprite.width, sprite.height, &values)
    }

    pub fn width(&self) -> u32 {
        self.width
    }

    pub fn height(&self) -> u32 {
        self.height
    }

    /// The order of the cells, which gives the same pattern with
    /// [`Self::from_values`].
    pub fn ranks(&self) -> &[u32] {
        &self.ranks
    }

    pub(crate) fn cells(&self) -> u32 {
        self.width * self.height
    }

    /// The rank at a position of the canvas, where the pattern repeats.
    pub(crate) fn rank(&self, x: i32, y: i32) -> u32 {
        let (x, y) = (x.rem_euclid(self.width as i32), y.rem_euclid(self.height as i32));
        self.ranks[y as usize * self.width as usize + x as usize]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Document, Image};

    #[test]
    fn values_only_count_by_their_order() {
        let bayer = DitherMatrix::bayer(4);
        let values: Vec<u32> = bayer.ranks().iter().map(|rank| 7 + rank * rank).collect();
        assert_eq!(DitherMatrix::from_values(4, 4, &values), Some(bayer.clone()));
        assert_eq!(DitherMatrix::from_values(4, 4, bayer.ranks()), Some(bayer));
        let halves = DitherMatrix::from_values(4, 1, &[9, 9, 1, 1]).unwrap();
        assert_eq!(halves.ranks(), [2, 2, 0, 0]);
        assert_eq!(DitherMatrix::from_values(4, 1, halves.ranks()), Some(halves));
        for (width, height, values) in [(2, 2, &[1, 2, 3][..]), (2, 1, &[5, 5]), (0, 0, &[])] {
            assert_eq!(DitherMatrix::from_values(width, height, values), None);
        }
        assert_eq!(DitherMatrix::from_values(MAX_DITHER + 1, 1, &[0; MAX_DITHER as usize + 1]), None);
    }

    #[test]
    fn images_have_patterns() {
        let gray = |value: u8| [value, value, value, 255];
        let pixels = vec![gray(0), gray(170), gray(255), gray(85)];
        let mut doc = Document::from_sprite(Sprite::from_image(Image::from_pixels(2, 2, pixels)));
        assert_eq!(DitherMatrix::from_sprite(doc.sprite()), Some(DitherMatrix::bayer(2)));
        // By number now, not by how light they are.
        doc.set_palette(&[gray(255), gray(170), gray(85), gray(0)], false);
        doc.convert_to_indexed();
        assert_eq!(DitherMatrix::from_sprite(doc.sprite()).unwrap().ranks(), [3, 1, 0, 2]);
    }
}
