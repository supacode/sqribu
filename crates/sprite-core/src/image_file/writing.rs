//! Writing pictures for other programs, in more formats than sprites can be saved
//! in, as something may get lost.

use super::{ImageError, ImageFormat, Numbers, Result, ico, jpeg_writer, pcx, webp_writer};
use crate::{BlendMode, Color, ColorMode, Image, MAX_INDEXED, PixelShape, Sprite, StillScale, blend::blend, scaling::nearest, still::too_large};

/// What some formats leave a choice about. Each one only looks at what it knows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WriteOptions {
    /// What goes behind the artwork where nothing can be transparent. Its opacity
    /// does not matter.
    pub background: Color,
    /// How much a JPEG looks like the original, or a WebP that is not lossless.
    /// From 1 to 100.
    pub quality: u8,
    /// Whether a WebP has the exact colors.
    pub lossless: bool,
}

impl Default for WriteOptions {
    fn default() -> Self {
        Self { background: [255; 4], quality: 90, lossless: true }
    }
}

impl ImageFormat {
    /// Whether single pictures can be exported in it.
    pub fn can_export(self) -> bool {
        self.can_write() || matches!(self, Self::Jpeg | Self::WebP | Self::Ico | Self::Pcx)
    }

    /// Whether its files have no transparent pixels, so that they need a
    /// background.
    pub fn needs_background(self) -> bool {
        matches!(self, Self::Jpeg | Self::Pcx)
    }

    /// Whether the palette of an indexed sprite with a single layer and frame
    /// goes into the file.
    pub(crate) fn keeps_palette(self, sprite: &Sprite) -> bool {
        let ColorMode::Indexed { transparent } = sprite.color_mode else {
            return false;
        };
        let fits = sprite.is_flat() && sprite.palette.len() <= MAX_INDEXED;
        match self {
            // The background becomes part of the palette.
            Self::Pcx => fits,
            Self::Ico => fits && ico::is_solid(&sprite.palette, transparent),
            _ => self.can_hold(sprite),
        }
    }

    /// Fails if a picture is too large for the format.
    pub(crate) fn check_size(self, width: u32, height: u32) -> Result<()> {
        if self == Self::Ico { ico::check(width, height) } else { Ok(()) }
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
        if let ColorMode::Indexed { transparent } = sprite.color_mode
            && self.keeps_palette(sprite)
        {
            let mut picture = Numbers::of(sprite, transparent);
            if self == Self::Pcx {
                picture.palette.iter_mut().for_each(|color| *color = in_front(*color, options.background));
                return Ok(pcx::encode_numbers(&picture));
            }
            return ico::encode(&[ico::Drawn::numbers(&picture, transparent)?]);
        }
        let image = sprite.flatten(0);
        match self {
            Self::Ico => ico::encode(&[ico::Drawn::colors(&image)?]),
            Self::Jpeg => {
                let solid = on_background(&image, options.background);
                Ok(jpeg_writer::encode(solid.pixels(), solid.width(), solid.height(), options.quality))
            }
            Self::Pcx => Ok(pcx::encode(&on_background(&image, options.background))),
            Self::WebP => webp_writer::encode(&image, options),
            _ => self.encode(&Sprite::from_image(image)),
        }
    }
}

/// How to export several frames as one file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AnimationOptions {
    /// Whether it starts over at the end, for ever.
    pub loops: bool,
    /// How many pixels wide and high each pixel becomes.
    pub scale: u32,
    /// What the enlarged pixels look like.
    pub shape: PixelShape,
    pub write: WriteOptions,
}

impl Default for AnimationOptions {
    fn default() -> Self {
        Self { loops: true, scale: 1, shape: PixelShape::Square, write: WriteOptions::default() }
    }
}

/// An animation on its way into a file.
pub(super) struct Animated<'a> {
    sprite: &'a Sprite,
    order: &'a [usize],
    /// That of every frame, once it is enlarged.
    pub(super) size: (u32, u32),
    pub(super) loops: bool,
    pub(super) options: WriteOptions,
}

impl Animated<'_> {
    /// Every frame as it looks, with its duration in milliseconds.
    pub(super) fn frames(&self) -> impl Iterator<Item = (Image, u16)> {
        self.order.iter().map(|frame| {
            let mut image = self.sprite.flatten(*frame);
            if (image.width(), image.height()) != self.size {
                image = nearest(&image, self.size.0, self.size.1);
            }
            (image, self.sprite.frames[*frame].duration_ms)
        })
    }
}

impl ImageFormat {
    /// Whether [`Self::export_animation`] can write it. For GIF, see
    /// [`crate::encode_gif`].
    pub fn can_export_animation(self) -> bool {
        matches!(self, Self::WebP | Self::Ico)
    }

    /// Writes the given frames in that order.
    pub fn export_animation(self, sprite: &Sprite, order: &[usize], options: &AnimationOptions) -> Result<Vec<u8>> {
        if !self.can_export_animation() {
            return Err(ImageError::CannotWrite(self));
        }
        if order.is_empty() {
            return Err(ImageError::Other("There are no frames to write.".into()));
        }
        let AnimationOptions { loops, scale, shape, write } = *options;
        let size = StillScale::Times(scale).shaped_size((sprite.width, sprite.height), shape).ok_or_else(too_large)?;
        let animated = Animated { sprite, order, size, loops, options: write };
        self.check_size(size.0, size.1)?;
        match self {
            // Just all pictures.
            Self::Ico => {
                let pictures: Result<Vec<_>> = animated.frames().map(|(image, _)| ico::Drawn::colors(&image)).collect();
                ico::encode(&pictures?)
            }
            _ => webp_writer::encode_animation(&animated),
        }
    }
}

/// What a color looks like with a background, that has no opacity of its own.
fn in_front(color: Color, background: Color) -> Color {
    let [r, g, b, _] = background;
    blend([r, g, b, 255], color, 255, BlendMode::Normal)
}

/// With nothing transparent.
pub(crate) fn on_background(image: &Image, background: Color) -> Image {
    image.map(|color| in_front(color, background))
}
