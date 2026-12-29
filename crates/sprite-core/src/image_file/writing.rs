//! Writing pictures for other programs, in more formats than sprites can be saved
//! in, as something may get lost.

use super::{ImageError, ImageFormat, Result, jpeg_writer};
use crate::{BlendMode, Color, ColorMode, Image, Sprite, blend::blend};

/// What some formats leave a choice about. Each one only looks at what it knows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WriteOptions {
    /// What goes behind the artwork where nothing can be transparent. Its opacity
    /// does not matter.
    pub background: Color,
    /// How much a JPEG looks like the original, from 1 to 100.
    pub quality: u8,
}

impl Default for WriteOptions {
    fn default() -> Self {
        Self { background: [255; 4], quality: 90 }
    }
}

impl ImageFormat {
    /// Whether single pictures can be exported in it.
    pub fn can_export(self) -> bool {
        self.can_write() || matches!(self, Self::Jpeg)
    }

    /// Whether its files have no transparent pixels, so that they need a
    /// background.
    pub fn needs_background(self) -> bool {
        matches!(self, Self::Jpeg)
    }

    /// Whether the palette of an indexed sprite with a single layer and frame
    /// goes into the file.
    pub(crate) fn keeps_palette(self, sprite: &Sprite) -> bool {
        matches!(sprite.color_mode, ColorMode::Indexed { .. }) && self.can_hold(sprite)
    }

    /// The first frame as a picture, also in formats that can't hold everything.
    /// The palette is only kept if there is nothing but one layer.
    pub fn export(self, sprite: &Sprite, options: &WriteOptions) -> Result<Vec<u8>> {
        if !self.can_export() {
            return Err(ImageError::CannotWrite(self));
        }
        if self.can_hold(sprite) {
            return self.encode(sprite);
        }
        let image = sprite.flatten(0);
        match self {
            Self::Jpeg => {
                let solid = on_background(&image, options.background);
                Ok(jpeg_writer::encode(solid.pixels(), solid.width(), solid.height(), options.quality))
            }
            _ => self.encode(&Sprite::from_image(image)),
        }
    }
}

/// With nothing transparent.
pub(crate) fn on_background(image: &Image, background: Color) -> Image {
    let [r, g, b, _] = background;
    image.map(|color| blend([r, g, b, 255], color, 255, BlendMode::Normal))
}
