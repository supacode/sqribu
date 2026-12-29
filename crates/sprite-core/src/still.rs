//! Single frames as image files, in any format that can be written.

use std::{fmt, sync::Arc};

use crate::{Image, ImageError, ImageFormat, Sprite};

/// Largest width or height.
const MAX_SIDE: u64 = 16_384;
const MAX_PIXELS: u64 = 1 << 26;

/// How large an image gets, compared to the sprite.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StillScale {
    Times(u32),
    /// Only one of so many pixels in each direction.
    Part(u32),
}

impl Default for StillScale {
    fn default() -> Self {
        Self::Times(1)
    }
}

impl fmt::Display for StillScale {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Times(1) => f.write_str("Same size"),
            Self::Times(times) => write!(f, "{times} ×"),
            Self::Part(part) => write!(f, "1/{part}"),
        }
    }
}

impl StillScale {
    /// The size that something gets, or `None` if that is too large.
    pub fn size(self, (width, height): (u32, u32)) -> Option<(u32, u32)> {
        let side = |side: u32| match self {
            Self::Times(times) => u64::from(side) * u64::from(times.max(1)),
            Self::Part(part) => u64::from((side / part.max(1)).max(1)),
        };
        let (width, height) = (side(width), side(height));
        let fits = width.max(height) <= MAX_SIDE && width * height <= MAX_PIXELS;
        fits.then_some((width as u32, height as u32))
    }

    /// Without any new colors.
    fn apply(self, image: Image) -> Result<Image, ImageError> {
        let size = self.size((image.width(), image.height())).ok_or_else(too_large)?;
        if size == (image.width(), image.height()) {
            return Ok(image);
        }
        // From the middle of what each pixel stands for.
        let from = |count: u32, side: u32| {
            (0..u64::from(count)).map(move |i| ((2 * i + 1) * u64::from(side) / (2 * u64::from(count))) as usize)
        };
        let columns: Vec<usize> = from(size.0, image.width()).collect();
        let mut pixels = Vec::with_capacity(size.0 as usize * size.1 as usize);
        for row in from(size.1, image.height()) {
            let row = &image.pixels()[row * image.width() as usize..];
            pixels.extend(columns.iter().map(|column| row[*column]));
        }
        Ok(Image::from_pixels(size.0, size.1, pixels))
    }
}

fn too_large() -> ImageError {
    ImageError::Other("The image gets too large.".into())
}

/// The frames of a sprite, ready to become images.
pub struct Stills {
    /// Only what is exported.
    sprite: Sprite,
    /// The same without tilemaps, if its palette can be kept.
    plain: Option<Sprite>,
}

/// The contents of an image file.
pub struct StillFile {
    pub bytes: Vec<u8>,
    /// Whether the sprite has a palette, but the file could not get it. It looks
    /// the same without.
    pub lost_palette: bool,
}

impl Stills {
    /// `layer` is a single layer or group, instead of everything visible.
    pub fn new(sprite: &Sprite, layer: Option<usize>) -> Self {
        let sprite = layer.map_or_else(|| sprite.clone(), |layer| sprite.layer_shown_alone(layer));
        let plain = sprite.is_indexed().then(|| sprite.without_tilemaps());
        Self { sprite, plain }
    }

    /// What a frame looks like.
    pub fn picture(&self, frame: usize, scale: StillScale) -> Result<Image, ImageError> {
        scale.size((self.sprite.width, self.sprite.height)).ok_or_else(too_large)?;
        scale.apply(self.sprite.flatten(frame))
    }

    /// Keeps the palette if the format can, and if all colors are in there.
    pub fn file(&self, frame: usize, scale: StillScale, format: ImageFormat) -> Result<StillFile, ImageError> {
        let picture = self.picture(frame, scale)?;
        let indexed = self.indexed(frame, scale, &picture)?.filter(|sprite| format.can_hold(sprite));
        let lost_palette = self.plain.is_some() && indexed.is_none();
        let sprite = indexed.unwrap_or_else(|| Sprite::from_image(picture));
        Ok(StillFile { bytes: format.encode(&sprite)?, lost_palette })
    }

    /// Whether [`Self::file`] has to leave out the palette.
    pub fn loses_palette(&self, frame: usize, scale: StillScale, format: ImageFormat) -> bool {
        self.plain.is_some()
            && self.picture(frame, scale).is_ok_and(|picture| {
                let indexed = self.indexed(frame, scale, &picture);
                !indexed.is_ok_and(|sprite| sprite.is_some_and(|sprite| format.can_hold(&sprite)))
            })
    }

    /// A frame with palette entries, unless layers mix to other colors.
    fn indexed(&self, frame: usize, scale: StillScale, picture: &Image) -> Result<Option<Sprite>, ImageError> {
        let Some(plain) = &self.plain else {
            return Ok(None);
        };
        let numbers = scale.apply(plain.merged(frame, &plain.shown_layers()).without_outside())?;
        let mut pixels = std::iter::zip(numbers.pixels(), picture.pixels());
        if !pixels.all(|(number, color)| plain.resolve(*number) == *color) {
            return Ok(None);
        }
        let mut sprite = Sprite::from_image(numbers);
        sprite.color_mode = plain.color_mode;
        sprite.palette = Arc::clone(&plain.palette);
        Ok(Some(sprite))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Color, ColorMode, Document, decode_image};

    const RED: Color = [255, 0, 0, 255];
    const BLUE: Color = [0, 0, 255, 255];

    const WRITTEN: [ImageFormat; 4] = [ImageFormat::Png, ImageFormat::Bmp, ImageFormat::Tga, ImageFormat::Qoi];

    fn opened(file: &StillFile, format: ImageFormat) -> Sprite {
        decode_image(&file.bytes, format.extensions()[0]).unwrap().1.sprite
    }

    /// Red, blue, and nothing in the last pixel.
    fn small() -> Sprite {
        Sprite::from_image(Image::from_pixels(3, 1, vec![RED, BLUE, [0; 4]]))
    }

    #[test]
    fn sizes() {
        let size = |scale: StillScale| scale.size((10, 3));
        assert_eq!(size(StillScale::Times(3)), Some((30, 9)));
        assert_eq!(size(StillScale::Part(4)), Some((2, 1)));
        assert_eq!(size(StillScale::Times(0)), Some((10, 3)));
        assert_eq!(size(StillScale::Part(0)), Some((10, 3)));
        assert_eq!(size(StillScale::Times(u32::MAX)), None);
        assert_eq!(StillScale::Times(20).size((4096, 4096)), None);
        // A long strip is fine, but not one that nothing can show.
        assert!(StillScale::Times(16).size((1024, 1)).is_some());
        assert!(StillScale::Times(17).size((1024, 1)).is_none());
        let huge = Stills::new(&Sprite::new(4096, 4096), None);
        assert_eq!(huge.file(0, StillScale::Times(20), ImageFormat::Png).err(), Some(too_large()));
    }

    #[test]
    fn all_formats_and_sizes_look_the_same() {
        let mut indexed = Document::from_sprite(small());
        indexed.convert_to_indexed();
        for sprite in [&small(), indexed.sprite()] {
            let stills = Stills::new(sprite, None);
            for format in WRITTEN {
                for scale in [StillScale::Times(1), StillScale::Times(3), StillScale::Part(3)] {
                    let file = stills.file(0, scale, format).unwrap();
                    let picture = stills.picture(0, scale).unwrap();
                    assert_eq!(opened(&file, format).flatten(0), picture, "{format:?} {scale}");
                    assert_eq!(file.lost_palette, stills.loses_palette(0, scale, format));
                }
            }
        }
        let stills = Stills::new(&small(), None);
        let picture = stills.picture(0, StillScale::Times(2)).unwrap();
        assert_eq!(picture.pixels()[..6], [RED, RED, BLUE, BLUE, [0; 4], [0; 4]]);
        assert_eq!(picture.pixels()[..6], picture.pixels()[6..]);
        assert_eq!(stills.picture(0, StillScale::Part(3)).unwrap().pixels(), [BLUE]);
        assert!(stills.file(0, StillScale::Times(1), ImageFormat::Gif).is_err());
    }

    #[test]
    fn palettes_are_kept_where_that_works() {
        let mut doc = Document::from_sprite(small());
        doc.convert_to_indexed();
        let mut sprite = doc.sprite().clone();
        let lost = |sprite: &Sprite| {
            let stills = Stills::new(sprite, None);
            WRITTEN.map(|format| stills.file(0, StillScale::Times(2), format).unwrap().lost_palette)
        };
        // BMP has none with transparency, and QOI none at all.
        assert_eq!(lost(&sprite), [false, true, false, true]);
        let file = Stills::new(&sprite, None).file(0, StillScale::Times(2), ImageFormat::Png).unwrap();
        let back = opened(&file, ImageFormat::Png);
        assert!(matches!(back.color_mode(), ColorMode::Indexed { .. }));
        assert_eq!(back.palette()[..sprite.palette().len()], *sprite.palette());

        // Mixed colors are not in the palette.
        sprite.layers[0].opacity = 100;
        assert_eq!(lost(&sprite), [true; 4]);
        assert_eq!(lost(&small()), [false; 4]);
    }

    #[test]
    fn a_layer_on_its_own() {
        let mut doc = Document::from_sprite(small());
        doc.add_layer();
        let sprite = doc.sprite();
        let size = StillScale::default();
        assert!(Stills::new(sprite, Some(1)).picture(0, size).unwrap().is_blank());
        assert_eq!(Stills::new(sprite, Some(0)).picture(0, size), Stills::new(sprite, None).picture(0, size));
    }
}
