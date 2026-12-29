//! Writes a sprite in the format that the name of a file asks for.

use std::path::Path;

use sprite_core::{
    GifOptions, ImageFormat, PixelShape, Sprite, StillScale, Stills, encode_aseprite, encode_gif,
};

use crate::app::images;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Target {
    /// Everything in the sprite.
    Sprite,
    /// All frames, but only what they look like.
    Gif,
    /// An image for each frame.
    Image(ImageFormat),
}

impl Target {
    /// By the extension. This is the one place that new formats have to be added
    /// to, unless they are images that can be written.
    pub(super) fn of(path: &Path) -> Result<Self, String> {
        let extension = path.extension().and_then(|extension| extension.to_str()).unwrap_or_default().to_lowercase();
        match images::format(path) {
            _ if ["aseprite", "ase"].contains(&extension.as_str()) => Ok(Self::Sprite),
            Some(ImageFormat::Gif) => Ok(Self::Gif),
            Some(format) if format.can_write() => Ok(Self::Image(format)),
            _ if extension.is_empty() => Err("The name needs an extension, such as .png, for the format.".into()),
            _ => Err(format!(".{extension} files can't be written.")),
        }
    }

    /// Whether each frame gets a file of its own.
    pub(super) fn is_still(self) -> bool {
        matches!(self, Self::Image(_))
    }

    /// The contents of the file. Images are of the first frame.
    pub(super) fn encode(self, sprite: &Sprite) -> Result<Vec<u8>, String> {
        match self {
            Self::Sprite => Ok(encode_aseprite(sprite)),
            Self::Gif => {
                let frames: Vec<usize> = (0..sprite.frames().len()).collect();
                encode_gif(sprite, &frames, &GifOptions::default()).map_err(|e| e.to_string())
            }
            Self::Image(format) => {
                let file = Stills::new(sprite, None, PixelShape::Square).file(0, StillScale::default(), format);
                file.map(|file| file.bytes).map_err(|e| e.to_string())
            }
        }
    }
}
