//! Writes a sprite in the format that the name of a file asks for.

use std::path::Path;

use sprite_core::{
    AnimationOptions, GifOptions, ImageFormat, PixelShape, Sprite, StillScale, Stills, encode_aseprite, encode_gif,
};

use crate::app::images;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Target {
    /// Everything in the sprite.
    Sprite,
    /// All frames, but only what they look like.
    Gif,
    /// The same in other formats that can hold several pictures.
    Animation(ImageFormat),
    /// An image for each frame.
    Image(ImageFormat),
}

impl Target {
    /// By the extension. This is the one place that new formats have to be added
    /// to, unless they are images that can be written.
    pub(crate) fn of(path: &Path) -> Result<Self, String> {
        let extension = path.extension().and_then(|extension| extension.to_str()).unwrap_or_default().to_lowercase();
        match images::format(path) {
            _ if ["aseprite", "ase"].contains(&extension.as_str()) => Ok(Self::Sprite),
            Some(ImageFormat::Gif) => Ok(Self::Gif),
            Some(format) if format.can_export_animation() => Ok(Self::Animation(format)),
            Some(format) if format.can_export() => Ok(Self::Image(format)),
            _ if extension.is_empty() => Err(t!("cli.writing.the_name_needs_an_extension_such_as").into()),
            _ => Err(t!("cli.writing.extension_files_cant_be_written", extension = extension)),
        }
    }

    /// Whether each frame gets a file of its own.
    pub(crate) fn is_still(self) -> bool {
        matches!(self, Self::Image(_))
    }

    /// The contents of the file. Images are of the first frame.
    pub(crate) fn encode(self, sprite: &Sprite) -> Result<Vec<u8>, String> {
        match self {
            Self::Sprite => Ok(encode_aseprite(sprite)),
            Self::Gif => {
                let frames: Vec<usize> = (0..sprite.frames().len()).collect();
                encode_gif(sprite, &frames, &GifOptions::default()).map_err(|e| e.to_string())
            }
            Self::Animation(format) if sprite.frames().len() > 1 || !format.can_export() => {
                let frames: Vec<usize> = (0..sprite.frames().len()).collect();
                format.export_animation(sprite, &frames, &AnimationOptions::default()).map_err(|e| e.to_string())
            }
            Self::Image(format) | Self::Animation(format) => {
                let file = Stills::new(sprite, None, PixelShape::Square).file(0, StillScale::default(), format);
                file.map(|file| file.bytes).map_err(|e| e.to_string())
            }
        }
    }
}
