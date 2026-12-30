//! Making images larger or smaller.

use crate::{Image, Pixel, TRANSPARENT};

/// How to come up with the pixels of a picture that changes its size.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Scaling {
    /// Repeats pixels or leaves some out.
    #[default]
    Nearest,
    /// Mixes the colours of neighbours.
    Bilinear,
    /// Smooths diagonal edges without adding colours.
    RotSprite,
}

impl Scaling {
    pub const ALL: [Self; 3] = [Self::Nearest, Self::Bilinear, Self::RotSprite];

    pub fn name(self) -> &'static str {
        match self {
            Self::Nearest => t!("core.scaling.nearest_neighbor"),
            Self::Bilinear => t!("core.scaling.bilinear"),
            Self::RotSprite => t!("core.scaling.rotsprite"),
        }
    }
}

/// Most pixels an image is enlarged to on the way, for [`rotsprite`].
pub(crate) const MAX_STEP: usize = 1 << 26;

/// Which of `old` pixels in a row is at the middle of the one at `position`
/// once there are `new` of them.
pub(crate) fn source(position: i32, old: u32, new: u32) -> i32 {
    let (old, new) = (i64::from(old), i64::from(new));
    ((2 * i64::from(position) + 1) * old).div_euclid(2 * new) as i32
}

pub(crate) fn nearest(image: &Image, width: u32, height: u32) -> Image {
    let xs: Vec<usize> = (0..width as i32)
        .map(|x| source(x, image.width(), width) as usize)
        .collect();
    let mut pixels = Vec::with_capacity(width as usize * height as usize);
    for y in 0..height as i32 {
        let start = source(y, image.height(), height) as usize * image.width() as usize;
        let row = &image.pixels()[start..start + image.width() as usize];
        pixels.extend(xs.iter().map(|x| row[*x]));
    }
    Image::from_pixels(width, height, pixels)
}

/// Enlarges the image in steps that keep edges sharp, and then takes the pixels
/// that are needed from that.
pub(crate) fn rotsprite(image: &Image, width: u32, height: u32) -> Image {
    nearest(&enlarged(image, MAX_STEP), width, height)
}

/// Up to eight times as large, with at most `most` pixels.
pub(crate) fn enlarged(image: &Image, most: usize) -> Image {
    let mut large = image.map(|pixel| if pixel[3] == 0 { TRANSPARENT } else { pixel });
    for _ in 0..3 {
        if large.pixels().len() * 4 > most {
            break;
        }
        large = doubled(&large);
    }
    large
}

/// The Scale2x algorithm.
fn doubled(image: &Image) -> Image {
    let (width, height) = (image.width() as usize, image.height() as usize);
    let old = image.pixels();
    let mut pixels = vec![TRANSPARENT; old.len() * 4];
    for y in 0..height {
        for x in 0..width {
            let at = |x: usize, y: usize| old[y * width + x];
            let center = at(x, y);
            let up = at(x, y.saturating_sub(1));
            let down = at(x, (y + 1).min(height - 1));
            let left = at(x.saturating_sub(1), y);
            let right = at((x + 1).min(width - 1), y);
            let edges = up != down && left != right;
            let corner = |a: Pixel, b: Pixel| if edges && a == b { a } else { center };
            let start = 2 * y * 2 * width + 2 * x;
            pixels[start] = corner(up, left);
            pixels[start + 1] = corner(up, right);
            pixels[start + 2 * width] = corner(down, left);
            pixels[start + 2 * width + 1] = corner(down, right);
        }
    }
    Image::from_pixels(2 * image.width(), 2 * image.height(), pixels)
}

/// For an image of colours.
pub(crate) fn bilinear(image: &Image, width: u32, height: u32) -> Image {
    // For each new row or column, the two old ones around its middle and how
    // much there is of the second.
    let neighbors = |old: u32, new: u32| -> Vec<(usize, usize, f32)> {
        let last = f64::from(old - 1);
        let position = |i: u32| (f64::from(i) + 0.5) * f64::from(old) / f64::from(new) - 0.5;
        (0..new)
            .map(|i| {
                let position = position(i).clamp(0.0, last);
                let first = position.floor();
                let second = (first + 1.0).min(last);
                (first as usize, second as usize, (position - first) as f32)
            })
            .collect()
    };
    let columns = neighbors(image.width(), width);
    let row = |y: usize| {
        let start = y * image.width() as usize;
        &image.pixels()[start..start + image.width() as usize]
    };
    let mut pixels = Vec::with_capacity(width as usize * height as usize);
    for (top, bottom, down) in neighbors(image.height(), height) {
        let (top, bottom) = (row(top), row(bottom));
        pixels.extend(columns.iter().map(|(left, right, across)| {
            let mut sum = [0.0; 4];
            for (color, share) in [
                (top[*left], (1.0 - down) * (1.0 - across)),
                (top[*right], (1.0 - down) * across),
                (bottom[*left], down * (1.0 - across)),
                (bottom[*right], down * across),
            ] {
                // Transparent pixels have no colour to add.
                let weight = share * f32::from(color[3]);
                for channel in 0..3 {
                    sum[channel] += weight * f32::from(color[channel]);
                }
                sum[3] += weight;
            }
            let [r, g, b, alpha] = sum;
            if alpha < 0.5 {
                return TRANSPARENT;
            }
            let color = |sum: f32| (sum / alpha).round() as u8;
            [color(r), color(g), color(b), alpha.round() as u8]
        }));
    }
    Image::from_pixels(width, height, pixels)
}

#[cfg(test)]
mod tests {
    use super::*;

    const RED: Pixel = [255, 0, 0, 255];
    const BLUE: Pixel = [0, 0, 255, 255];

    #[test]
    fn enlarging_and_shrinking_again_changes_nothing() {
        let pixels = (0..15).map(|i| [i * 9, 200 - i, i, 255]).collect();
        let image = Image::from_pixels(5, 3, pixels);
        for factor in 1..6 {
            let large = nearest(&image, 5 * factor, 3 * factor);
            assert_eq!(nearest(&large, 5, 3), image, "{factor}");
        }
        assert_eq!(bilinear(&image, 5, 3), image);
        assert_eq!(rotsprite(&image, 5, 3), image);
    }

    #[test]
    fn bilinear_mixes_colors_but_not_with_nothing() {
        let image = Image::from_pixels(2, 1, vec![RED, BLUE]);
        assert_eq!(bilinear(&image, 1, 1).pixels(), [[128, 0, 128, 255]]);
        let image = Image::from_pixels(2, 1, vec![RED, TRANSPARENT]);
        assert_eq!(bilinear(&image, 1, 1).pixels(), [[255, 0, 0, 128]]);
    }

    #[test]
    fn rotsprite_smooths_diagonals_without_new_colors() {
        let pixels = (0..64).map(|i| if i % 8 > i / 8 { RED } else { BLUE });
        let image = Image::from_pixels(8, 8, pixels.collect());
        let large = rotsprite(&image, 32, 32);
        assert!(large.pixels().iter().all(|p| [RED, BLUE].contains(p)));
        // The steps of the diagonal get smaller.
        let steps = |image: &Image| {
            let rows: Vec<_> = image.pixels().chunks(32).collect();
            rows.windows(2).filter(|rows| rows[0] != rows[1]).count()
        };
        assert!(steps(&large) > 2 * steps(&nearest(&image, 32, 32)));
    }
}
