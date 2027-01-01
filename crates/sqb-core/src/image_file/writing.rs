//! Writing pictures for other programs, in more formats than sprites can be saved
//! in, as something may get lost.

use std::{borrow::Cow, ops::Range};

use super::{ImageError, ImageFormat, Numbers, Result, apng, flic, ico, jpeg_writer, pcx, web, webp_writer};
use crate::{BlendMode, Color, ColorMode, ColorProfile, Image, MAX_INDEXED, PixelShape, Sprite, StillScale, blend::blend, png_io, progress::counted, scaling::nearest, still::too_large};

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
    /// How large a pixel is on a web page, for SVG and CSS.
    pub pixel_size: u32,
    /// Whether CSS has variables for sizes, and for the colors of a palette.
    pub variables: bool,
}

impl Default for WriteOptions {
    fn default() -> Self {
        Self { background: [255; 4], quality: 90, lossless: true, pixel_size: 1, variables: false }
    }
}

impl ImageFormat {
    /// Whether single pictures can be exported in it.
    pub fn can_export(self) -> bool {
        self.can_write() || matches!(self, Self::Jpeg | Self::WebP | Self::Ico | Self::Pcx | Self::Svg | Self::Css)
    }

    /// Whether its files have no transparent pixels, so that they need a
    /// background.
    pub fn needs_background(self) -> bool {
        matches!(self, Self::Jpeg | Self::Pcx | Self::Flic)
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
            Self::Pcx | Self::Css => fits,
            Self::Ico => fits && ico::is_solid(&sprite.palette, transparent),
            _ => self.can_write() && self.holds_artwork(sprite),
        }
    }

    /// Whether the file can say what the colors stand for.
    pub(super) fn keeps_profile(self, sprite: &Sprite) -> bool {
        match &sprite.color_profile {
            ColorProfile::None | ColorProfile::Srgb => true,
            ColorProfile::Gamma(gamma) => match self {
                Self::Png | Self::Apng => (7..).contains(gamma),
                _ => matches!(self, Self::Jpeg | Self::WebP),
            },
            ColorProfile::Icc(profile) => match self {
                Self::Png | Self::Apng => sprite.color_profile.is_for_grays() == sprite.is_gray(),
                Self::Jpeg => !sprite.color_profile.is_for_grays() && jpeg_writer::fits_profile(profile.bytes().len()),
                Self::WebP => !sprite.color_profile.is_for_grays(),
                _ => false,
            },
        }
    }

    /// A sprite as the file can have it, so that it looks the same. Colors are in
    /// sRGB if there is no way to say something else. The background becomes the
    /// same kind of color.
    fn with_profile_for<'a>(self, sprite: &'a Sprite, background: &mut Color) -> Cow<'a, Sprite> {
        if self.keeps_profile(sprite) {
            return Cow::Borrowed(sprite);
        }
        if matches!(self, Self::Png | Self::Apng) && sprite.is_gray() && !sprite.color_profile.is_for_grays() {
            let mut colors = sprite.clone();
            colors.make_rgb();
            return Cow::Owned(colors);
        }
        *background = sprite.color_in_srgb(*background);
        sprite.in_srgb()
    }

    /// Fails if a picture is too large for the format.
    pub(crate) fn check_size(self, width: u32, height: u32) -> Result<()> {
        match self {
            Self::Ico => ico::check(width, height),
            Self::Css => web::check_css(width, height),
            _ => Ok(()),
        }
    }

    /// The first frame as a picture, also in formats that can't hold everything.
    /// The palette is only kept if there is nothing but one layer.
    pub fn export(self, sprite: &Sprite, options: &WriteOptions) -> Result<Vec<u8>> {
        if !self.can_export() {
            return Err(ImageError::CannotWrite(self));
        }
        let mut options = *options;
        let sprite = &*self.with_profile_for(sprite, &mut options.background);
        let options = &options;
        if self.can_hold(sprite) {
            return self.encode(sprite);
        }
        if let ColorMode::Indexed { transparent } = sprite.color_mode
            && self.keeps_palette(sprite)
        {
            let mut picture = Numbers::of(sprite, transparent);
            if self == Self::Css {
                return web::css(&web::Shadows::Numbers(&picture), options);
            }
            if self == Self::Pcx {
                picture.palette.iter_mut().for_each(|color| *color = in_front(*color, options.background));
                return Ok(pcx::encode_numbers(&picture));
            }
            return ico::encode(&[ico::Drawn::numbers(&picture, transparent)?]);
        }
        let image = sprite.flatten(0);
        let profile = sprite.color_profile.as_icc();
        match self {
            Self::Ico => ico::encode(&[ico::Drawn::colors(&image)?]),
            Self::Jpeg => {
                let solid = image.on_background(options.background);
                Ok(jpeg_writer::encode(solid.pixels(), solid.width(), solid.height(), options.quality, profile.as_ref().map_or(&[], |profile| profile.bytes())))
            }
            Self::Pcx => Ok(pcx::encode(&image.on_background(options.background))),
            Self::WebP => webp_writer::encode(&image, options, profile.as_ref()),
            Self::Svg => web::svg(&image, options),
            Self::Css => web::css(&web::Shadows::Colors(&image), options),
            _ => {
                let plain = if sprite.is_gray() { Sprite::from_grays(image) } else { Sprite::from_image(image) };
                self.encode(&Sprite { color_profile: sprite.color_profile.clone(), ..plain })
            }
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
    /// Those of all frames, in milliseconds.
    pub(super) fn durations(&self) -> Vec<u16> {
        self.order.iter().map(|frame| self.sprite.frames[*frame].duration_ms).collect()
    }

    /// If the sprite is indexed, with the transparent entry. There is none if
    /// frames have different ones.
    pub(super) fn palette(&self) -> Option<Vec<Color>> {
        let ColorMode::Indexed { transparent } = self.sprite.color_mode else {
            return None;
        };
        if self.sprite.has_several_palettes() {
            return None;
        }
        let mut palette = self.sprite.palette.to_vec();
        if let Some(color) = palette.get_mut(usize::from(transparent)) {
            color[3] = 0;
        }
        (palette.len() <= MAX_INDEXED).then_some(palette)
    }

    /// Every frame as it looks, with its duration in milliseconds. Going through
    /// them is some part of the work.
    pub(super) fn frames(&self, part: Range<f32>) -> impl Iterator<Item = (Image, u16)> {
        counted(self.order.iter(), part).map(|frame| {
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
        matches!(self, Self::Apng | Self::WebP | Self::Ico | Self::Flic)
    }

    /// Writes the given frames in that order.
    pub fn export_animation(self, sprite: &Sprite, order: &[usize], options: &AnimationOptions) -> Result<Vec<u8>> {
        if !self.can_export_animation() {
            return Err(ImageError::CannotWrite(self));
        }
        if order.is_empty() {
            return Err(ImageError::Other(t!("formats.no_frames").into()));
        }
        let AnimationOptions { loops, scale, shape, mut write } = *options;
        let sprite = &*self.with_profile_for(sprite, &mut write.background);
        let size = StillScale::Times(scale).shaped_size((sprite.width, sprite.height), shape).ok_or_else(too_large)?;
        let animated = Animated { sprite, order, size, loops, options: write };
        self.check_size(size.0, size.1)?;
        match self {
            // Just all pictures.
            Self::Ico => {
                let pictures: Result<Vec<_>> = animated.frames(0.0..1.0).map(|(image, _)| ico::Drawn::colors(&image)).collect();
                ico::encode(&pictures?)
            }
            Self::Apng => Ok(png_io::with_profile(apng::encode(&animated, sprite.is_gray())?, &sprite.color_profile)),
            Self::Flic => flic::encode(&animated),
            _ => webp_writer::encode_animation(&animated, sprite.color_profile.as_icc().as_ref()),
        }
    }
}

/// What a color looks like with a background, that has no opacity of its own.
pub(super) fn in_front(color: Color, background: Color) -> Color {
    let [r, g, b, _] = background;
    blend([r, g, b, 255], color, 255, BlendMode::Normal)
}

impl Image {
    /// An image of colors with nothing transparent. The opacity of the background
    /// does not matter.
    pub fn on_background(&self, background: Color) -> Self {
        self.map(|color| in_front(color, background))
    }
}
