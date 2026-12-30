//! Palettes as images, with a pixel for each color.

use super::{ImageError, ImageFormat, Numbers, Result, bmp, encode_png, png_io, qoi, tga};
use crate::{Color, Image, MAX_INDEXED, TRANSPARENT};

/// How many colors there are in a row.
const COLUMNS: usize = 16;

impl ImageFormat {
    /// Whether [`Self::encode_palette`] keeps what is transparent.
    fn has_opacity(self) -> bool {
        self != Self::Bmp
    }

    /// An image of all colors in rows. Where the format has palettes, it has
    /// them in there, too, so that equal ones do not become one.
    pub fn encode_palette(self, colors: &[Color]) -> Result<Vec<u8>> {
        if !self.can_write() {
            return Err(ImageError::CannotWrite(self));
        }
        let kept = |color: &&Color| self.has_opacity() || color[3] != 0;
        let mut palette: Vec<Color> = colors.iter().filter(kept).copied().collect();
        if !self.has_opacity() {
            palette.iter_mut().for_each(|color| color[3] = 255);
        }
        if palette.is_empty() {
            return Err(ImageError::Other(t!("core.image_file.palette.there_are_no_colors_to_save").to_owned()));
        }
        let count = palette.len();
        let (width, height) = (count.min(COLUMNS), count.div_ceil(COLUMNS));
        let (columns, rows) = (width as u32, height as u32);
        if count > MAX_INDEXED || self == Self::Qoi {
            palette.resize(width * height, if self.has_opacity() { TRANSPARENT } else { palette[0] });
            let image = Image::from_pixels(columns, rows, palette);
            return Ok(match self {
                Self::Bmp => bmp::encode(&image),
                Self::Tga => tga::encode(&image),
                Self::Qoi => qoi::encode(&image),
                _ => encode_png(&image)?,
            });
        }
        // What is left of the last row is transparent if possible.
        let rest = palette.iter().position(|color| color[3] == 0).unwrap_or(0) as u8;
        let mut numbers: Vec<u8> = (0..count).map(|index| index as u8).collect();
        numbers.resize(width * height, rest);
        let picture = Numbers { width: columns, height: rows, numbers, palette };
        Ok(match self {
            Self::Bmp => bmp::encode_numbers(&picture),
            Self::Tga => tga::encode_numbers(&picture),
            _ => png_io::encode_numbers(&picture)?,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{decode_still, palette_from_image};

    fn shades(count: u32) -> Vec<Color> {
        (0..count).map(|i| [i as u8, (i / 256) as u8, 200, 255]).collect()
    }

    fn sizes(format: ImageFormat, colors: &[Color]) -> (u32, u32) {
        let sprite = decode_still(&format.encode_palette(colors).unwrap(), format.extensions()[0]).unwrap();
        (sprite.width(), sprite.height())
    }

    #[test]
    fn all_colors_are_in_the_image() {
        for format in ImageFormat::ALL.into_iter().filter(|format| format.can_write()) {
            for count in [1, 2, 5, 16, 17, 40, 255, 256, 300] {
                let colors = shades(count);
                let file = format.encode_palette(&colors).unwrap();
                let image = decode_still(&file, format.extensions()[0]).unwrap().flatten(0);
                assert_eq!((image.width(), image.height()), (count.min(16), count.div_ceil(16)), "{format:?}");
                let shown: Vec<Color> = image.pixels().iter().copied().filter(|color| color[3] != 0).collect();
                assert_eq!(shown[..count as usize], colors, "{format:?} {count}");
                if count <= 256 {
                    assert_eq!(palette_from_image(&image).unwrap(), colors, "{format:?} {count}");
                }
            }
        }
    }

    #[test]
    fn palettes_in_images_keep_equal_and_clear_colors() {
        let colors = [[9, 9, 9, 255], TRANSPARENT, [9, 9, 9, 255], [70, 80, 90, 100]];
        for format in [ImageFormat::Png, ImageFormat::Tga] {
            let sprite = decode_still(&format.encode_palette(&colors).unwrap(), format.extensions()[0]).unwrap();
            assert_eq!(sprite.palette(), colors);
        }
        // No opacity there.
        assert_eq!(sizes(ImageFormat::Bmp, &colors), (3, 1));
        assert!(ImageFormat::Bmp.encode_palette(&[TRANSPARENT]).is_err());
        assert_eq!(ImageFormat::Jpeg.encode_palette(&colors), Err(ImageError::CannotWrite(ImageFormat::Jpeg)));
    }
}
