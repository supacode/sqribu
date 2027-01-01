//! Pictures in files of other programs: what they open as, and which sprites
//! they can hold.

mod apng;
mod bmp;
mod flic;
mod gif;
mod ico;
mod jpeg;
mod jpeg_writer;
mod palette;
mod pcx;
mod psd;
mod qoi;
mod reader;
mod tga;
mod web;
mod webp;
mod webp_writer;
mod writing;

use std::{fmt, sync::Arc};

use crate::{
    Color, ColorMode, ColorProfile, Frame, Image, Loaded, MAX_FRAMES, MAX_INDEXED, MAX_SIZE, Pixel, PngError, Sprite, TRANSPARENT,
    cels::Cels, color_mode::index_pixel, encode_png, png_io,
};

pub use web::css_page;
pub use writing::{AnimationOptions, WriteOptions};

/// Most pixels of all frames together.
const MAX_PIXELS: u64 = 1 << 27;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ImageFormat {
    Png,
    /// PNG with several frames. Only for writing, as they open like any other PNG.
    Apng,
    Gif,
    Jpeg,
    WebP,
    Bmp,
    Tga,
    Qoi,
    /// Each of its pictures is a frame.
    Ico,
    Pcx,
    /// Both FLI and FLC.
    Flic,
    /// Photoshop files, with their layers. Also PSB.
    Psd,
    /// Can only be written, like CSS.
    Svg,
    Css,
}

#[derive(Debug, PartialEq, Eq)]
pub enum ImageError {
    /// No format that is known here.
    Unknown,
    /// The file is something else than its name says.
    Unreadable(ImageFormat),
    Damaged,
    TooLarge { width: u32, height: u32 },
    TooLong,
    /// A rare kind of the format.
    Unsupported(&'static str),
    /// What the decoder says about it.
    Other(String),
    /// Something in the sprite would get lost.
    CannotHold(ImageFormat),
    CannotWrite(ImageFormat),
}

impl fmt::Display for ImageError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unknown => f.write_str(t!("formats.unknown")),
            Self::Unreadable(format) => write!(f, "{}", t!("formats.unreadable", name = format.name())),
            Self::Damaged => f.write_str(t!("formats.damaged")),
            Self::TooLarge { width, height } => {
                write!(f, "{}", t!("formats.too_large", width = width, height = height, max_size = MAX_SIZE))
            }
            Self::TooLong => f.write_str(t!("formats.animation_too_large")),
            Self::Unsupported(what) => write!(f, "{}", t!("formats.unsupported", what = what)),
            Self::Other(error) => f.write_str(error),
            Self::CannotHold(format) => f.write_str(&t!("formats.loses_parts", format = format.name())),
            Self::CannotWrite(format) if format.can_read() => {
                f.write_str(&t!("formats.only_opened", format = format.name()))
            }
            Self::CannotWrite(format) => f.write_str(&t!("formats.never_saved", format = format.name())),
        }
    }
}

impl std::error::Error for ImageError {}

impl From<PngError> for ImageError {
    fn from(error: PngError) -> Self {
        match error {
            PngError::TooLarge { width, height } => Self::TooLarge { width, height },
            other => Self::Other(other.to_string()),
        }
    }
}

type Result<T> = std::result::Result<T, ImageError>;

impl ImageFormat {
    pub const ALL: [Self; 14] = [
        Self::Png,
        Self::Apng,
        Self::Gif,
        Self::Jpeg,
        Self::WebP,
        Self::Bmp,
        Self::Tga,
        Self::Qoi,
        Self::Ico,
        Self::Pcx,
        Self::Flic,
        Self::Psd,
        Self::Svg,
        Self::Css,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::Png => "PNG",
            Self::Apng => "APNG",
            Self::Gif => "GIF",
            Self::Jpeg => "JPEG",
            Self::WebP => "WebP",
            Self::Bmp => "BMP",
            Self::Tga => "TGA",
            Self::Qoi => "QOI",
            Self::Ico => "ICO",
            Self::Pcx => "PCX",
            Self::Flic => "FLC",
            Self::Psd => "PSD",
            Self::Svg => "SVG",
            Self::Css => "CSS",
        }
    }

    pub fn extensions(self) -> &'static [&'static str] {
        match self {
            Self::Png => &["png"],
            // Most programs only know the first.
            Self::Apng => &["png", "apng"],
            Self::Gif => &["gif"],
            Self::Jpeg => &["jpg", "jpeg"],
            Self::WebP => &["webp"],
            Self::Bmp => &["bmp"],
            Self::Tga => &["tga"],
            Self::Qoi => &["qoi"],
            Self::Ico => &["ico"],
            Self::Pcx => &["pcx", "pcc"],
            Self::Flic => &["flc", "fli"],
            Self::Psd => &["psd", "psb"],
            Self::Svg => &["svg"],
            Self::Css => &["css"],
        }
    }

    pub fn from_extension(extension: &str) -> Option<Self> {
        let is_one = |known: &&str| extension.eq_ignore_ascii_case(known);
        Self::ALL.into_iter().find(|format| format.extensions().iter().any(is_one))
    }

    /// Goes by how the file starts. TGA files have nothing to tell them by.
    fn recognize(bytes: &[u8]) -> Option<Self> {
        Some(match bytes {
            [0x89, b'P', b'N', b'G', ..] => Self::Png,
            [b'G', b'I', b'F', b'8', ..] => Self::Gif,
            [0xFF, 0xD8, 0xFF, ..] => Self::Jpeg,
            [b'R', b'I', b'F', b'F', _, _, _, _, b'W', b'E', b'B', b'P', ..] => Self::WebP,
            [b'B', b'M', ..] => Self::Bmp,
            [b'q', b'o', b'i', b'f', ..] => Self::Qoi,
            [b'8', b'B', b'P', b'S', ..] => Self::Psd,
            [0, 0, 1, 0, ..] => Self::Ico,
            [10, 0..=5, 0..=1, 1 | 2 | 4 | 8, ..] => Self::Pcx,
            [_, _, _, _, 0x11 | 0x12, 0xAF, ..] => Self::Flic,
            _ => return None,
        })
    }

    /// Whether its files can be opened.
    pub fn can_read(self) -> bool {
        !matches!(self, Self::Svg | Self::Css)
    }

    /// Whether sprites can be saved in it. See also [`Self::can_export`].
    pub fn can_write(self) -> bool {
        matches!(self, Self::Png | Self::Bmp | Self::Tga | Self::Qoi)
    }

    /// Whether nothing of the artwork would get lost by saving in it.
    pub fn can_hold(self, sprite: &Sprite) -> bool {
        self.can_write() && self.keeps_profile(sprite) && self.holds_artwork(sprite)
    }

    /// The same without looking at the color profile.
    fn holds_artwork(self, sprite: &Sprite) -> bool {
        if !sprite.is_flat() {
            return false;
        }
        let ColorMode::Indexed { transparent } = sprite.color_mode else {
            return true;
        };
        let fits = sprite.palette.len() <= MAX_INDEXED;
        match self {
            Self::Qoi => false,
            // Colors of its palette are always opaque.
            Self::Bmp => {
                let others = sprite.palette.iter().enumerate().filter(|(index, _)| *index != usize::from(transparent));
                let mut pixels = sprite.layers[0].cel(0).pixels().iter();
                fits && others.into_iter().all(|(_, color)| color[3] == 255) && pixels.all(|pixel| pixel[3] != 0)
            }
            _ => fits,
        }
    }

    pub fn encode(self, sprite: &Sprite) -> Result<Vec<u8>> {
        if !self.can_write() {
            return Err(ImageError::CannotWrite(self));
        }
        if !self.can_hold(sprite) {
            return Err(ImageError::CannotHold(self));
        }
        let profile = &sprite.color_profile;
        if let ColorMode::Indexed { transparent } = sprite.color_mode {
            let picture = Numbers::of(sprite, transparent);
            return match self {
                Self::Png => Ok(png_io::with_profile(png_io::encode_numbers(&picture)?, profile)),
                Self::Bmp => Ok(bmp::encode_numbers(&picture)),
                Self::Tga => Ok(tga::encode_numbers(&picture)),
                _ => Err(ImageError::CannotHold(self)),
            };
        }
        let image = sprite.flatten(0);
        match self {
            Self::Png if sprite.is_gray() => Ok(png_io::with_profile(png_io::encode_grays(&image)?, profile)),
            Self::Png => Ok(png_io::with_profile(encode_png(&image)?, profile)),
            Self::Bmp => Ok(bmp::encode(&image)),
            Self::Tga => Ok(tga::encode(&image)),
            Self::Qoi => Ok(qoi::encode(&image)),
            _ => Err(ImageError::CannotWrite(self)),
        }
    }

    /// Reads up to `most` frames.
    fn decode(self, bytes: &[u8], most: usize) -> Result<Loaded> {
        let mut unsupported = Vec::new();
        let mut says_srgb = false;
        let mut sprite = match self {
            Self::Png | Self::Apng => {
                let png_io::Read { picture, animated, profile } = png_io::read(bytes)?;
                says_srgb = profile == Some(ColorProfile::Srgb);
                let mut sprite = if animated && most > 1 {
                    let (sprite, damaged) = apng::decode(bytes)?;
                    if damaged {
                        unsupported.push(t!("formats.damaged_pictures"));
                    }
                    sprite
                } else {
                    picture.into_sprite()
                };
                sprite.color_profile = profile.unwrap_or_default();
                sprite
            }
            Self::Gif => gif::decode(bytes, most)?,
            Self::WebP => webp::decode(bytes, most)?,
            Self::Jpeg => jpeg::decode(bytes)?,
            Self::Bmp => bmp::decode(bytes)?.into_sprite(),
            Self::Tga => tga::decode(bytes)?.into_sprite(),
            Self::Qoi => {
                let mut sprite = qoi::decode(bytes)?.into_sprite();
                says_srgb = qoi::is_srgb(bytes);
                sprite.color_profile = if says_srgb { ColorProfile::Srgb } else { ColorProfile::None };
                sprite
            }
            Self::Ico => {
                let (sprite, damaged) = ico::decode(bytes, most)?;
                if damaged {
                    unsupported.push(t!("formats.damaged_pictures"));
                }
                sprite
            }
            Self::Pcx => pcx::decode(bytes)?.into_sprite(),
            Self::Flic => flic::decode(bytes, most)?,
            Self::Psd => {
                let (sprite, missing) = psd::decode(bytes)?;
                unsupported = missing;
                sprite
            }
            Self::Svg | Self::Css => return Err(ImageError::Unknown),
        };
        let has_profile = says_srgb || !sprite.color_profile.is_plain();
        sprite.use_gray_profile();
        Ok(Loaded { sprite, unsupported, has_profile })
    }
}

/// The format of a file, by what is in it or else by its extension.
fn format_of(bytes: &[u8], extension: &str) -> Result<ImageFormat> {
    let named = ImageFormat::from_extension(extension).filter(|format| format.can_read());
    match (ImageFormat::recognize(bytes), named) {
        (Some(format), _) | (None, Some(format @ ImageFormat::Tga)) => Ok(format),
        (None, Some(format)) => Err(ImageError::Unreadable(format)),
        (None, None) => Err(ImageError::Unknown),
    }
}

/// Reads an image of any format. The extension only matters where the contents
/// do not tell.
pub fn decode_image(bytes: &[u8], extension: &str) -> Result<(ImageFormat, Loaded)> {
    let format = format_of(bytes, extension)?;
    Ok((format, format.decode(bytes, MAX_FRAMES)?))
}

/// The same, but only the first frame.
pub fn decode_still(bytes: &[u8], extension: &str) -> Result<Sprite> {
    Ok(format_of(bytes, extension)?.decode(bytes, 1)?.sprite)
}

/// The size of an image, unless that is more than a sprite can have.
fn checked(width: u32, height: u32) -> Result<(u32, u32)> {
    if width == 0 || height == 0 {
        return Err(ImageError::Damaged);
    }
    if width > MAX_SIZE || height > MAX_SIZE {
        return Err(ImageError::TooLarge { width, height });
    }
    Ok((width, height))
}

/// Some programs leave the opacity at 0 everywhere, when they mean that there is
/// none. A picture without any color is just empty.
fn fix_opacity(colors: &mut [Color]) {
    if colors.iter().all(|color| color[3] == 0) && colors.iter().any(|color| *color != TRANSPARENT) {
        colors.iter_mut().for_each(|color| color[3] = 255);
    }
}

/// The first palette entry that is transparent.
fn transparent_entry(palette: &[Color]) -> Option<u8> {
    palette.iter().take(MAX_INDEXED).position(|color| color[3] == 0).map(|index| index as u8)
}

/// A picture as it is in a file.
pub(crate) enum Picture {
    Colors(Image),
    /// The same, but all of them are grays.
    Grays(Image),
    /// With numbers of palette entries, and nothing where it is transparent.
    Indexed { image: Image, palette: Vec<Color>, clear: Option<u8> },
}

impl Picture {
    pub(crate) fn colors((width, height): (u32, u32), pixels: Vec<Color>) -> Self {
        Self::Colors(Image::from_pixels(width, height, pixels))
    }

    /// The first palette entry that is transparent becomes the one for that.
    pub(crate) fn indexed((width, height): (u32, u32), numbers: &[u8], palette: Vec<Color>) -> Self {
        let clear = transparent_entry(&palette);
        let pixel = |number: &u8| if clear == Some(*number) { TRANSPARENT } else { index_pixel(*number) };
        let image = Image::from_pixels(width, height, numbers.iter().map(pixel).collect());
        Self::Indexed { image, palette, clear }
    }

    fn image(&self) -> &Image {
        match self {
            Self::Colors(image) | Self::Grays(image) | Self::Indexed { image, .. } => image,
        }
    }

    fn into_image(self) -> Image {
        match self {
            Self::Colors(image) | Self::Grays(image) | Self::Indexed { image, .. } => image,
        }
    }

    /// Without the palette.
    fn into_colors(self) -> Image {
        match self {
            Self::Colors(image) | Self::Grays(image) => image,
            Self::Indexed { image, palette, .. } => image.map(|pixel| match palette.get(usize::from(pixel[0])) {
                _ if pixel[3] == 0 => TRANSPARENT,
                Some(color) => *color,
                None => [0, 0, 0, 255],
            }),
        }
    }

    pub(crate) fn into_sprite(self) -> Sprite {
        match self {
            Self::Colors(image) => Sprite::from_image(image),
            Self::Grays(image) => Sprite::from_grays(image),
            Self::Indexed { image, palette, clear } => {
                indexed_sprite(vec![(Arc::new(image), Frame::default())], palette, clear)
            }
        }
    }
}

/// Changes every pixel. Frames that share an image go on doing so.
fn map_frames(frames: &mut [(Arc<Image>, Frame)], pixel: impl Fn(Pixel) -> Pixel) {
    let mut last: Option<(Arc<Image>, Arc<Image>)> = None;
    for (image, _) in frames {
        let new = match &last {
            Some((old, new)) if Arc::ptr_eq(old, image) => Arc::clone(new),
            _ => Arc::new(image.map(&pixel)),
        };
        last = Some((std::mem::replace(image, Arc::clone(&new)), new));
    }
}

/// A sprite with one layer, and at least one frame.
fn animated_sprite(frames: Vec<(Arc<Image>, Frame)>) -> Sprite {
    let mut sprite = Sprite::new(frames[0].0.width(), frames[0].0.height());
    let (images, frames) = frames.into_iter().unzip();
    sprite.layers[0].cels = Cels::of(images);
    sprite.frames = frames;
    sprite
}

/// The same, with images that have numbers of palette entries. `clear` stands for
/// transparent if no pixel uses it. If there is no entry left for that, the
/// sprite does not get indexed.
fn indexed_sprite(mut frames: Vec<(Arc<Image>, Frame)>, mut palette: Vec<Color>, clear: Option<u8>) -> Sprite {
    let mut used = [false; MAX_INDEXED];
    let mut last: Option<&Arc<Image>> = None;
    for (image, _) in &frames {
        if !last.is_some_and(|last| Arc::ptr_eq(last, image)) {
            for pixel in image.pixels().iter().filter(|pixel| pixel[3] != 0) {
                used[usize::from(pixel[0])] = true;
            }
        }
        last = Some(image);
    }
    palette.truncate(MAX_INDEXED);
    // Numbers without a color are black.
    let count = used.iter().rposition(|used| *used).map_or(0, |last| last + 1);
    if palette.len() < count {
        palette.resize(count, [0, 0, 0, 255]);
    }
    let transparent = match clear.map(usize::from).filter(|index| !used[*index]) {
        Some(index) => {
            if palette.len() <= index {
                palette.resize(index + 1, [0, 0, 0, 255]);
            }
            palette[index][3] = 0;
            Some(index)
        }
        None if palette.len() < MAX_INDEXED => {
            palette.push(TRANSPARENT);
            Some(palette.len() - 1)
        }
        None => used.iter().rposition(|used| !used),
    };
    if transparent.is_none() {
        let color = |pixel: Pixel| if pixel[3] == 0 { TRANSPARENT } else { palette[usize::from(pixel[0])] };
        map_frames(&mut frames, color);
    }
    let mut sprite = animated_sprite(frames);
    sprite.palette = palette.into();
    if let Some(index) = transparent {
        sprite.color_mode = ColorMode::Indexed { transparent: index as u8 };
    }
    sprite
}

/// A flat indexed sprite as files have it: a number for each pixel. The entry
/// for transparent pixels has no opacity.
pub(crate) struct Numbers {
    pub(crate) width: u32,
    pub(crate) height: u32,
    pub(crate) numbers: Vec<u8>,
    pub(crate) palette: Vec<Color>,
}

impl Numbers {
    fn of(sprite: &Sprite, transparent: u8) -> Self {
        let pixels = sprite.layers[0].cel(0).pixels();
        let number = |pixel: &Pixel| if pixel[3] == 0 { transparent } else { pixel[0] };
        let numbers: Vec<u8> = pixels.iter().map(number).collect();
        let mut palette = sprite.palette.to_vec();
        let highest = numbers.iter().copied().max().unwrap_or(0);
        if palette.len() <= usize::from(highest) {
            palette.resize(usize::from(highest) + 1, [0, 0, 0, 255]);
        }
        let index = usize::from(transparent);
        // On a background it is a color.
        let solid = pixels.contains(&index_pixel(transparent));
        if let Some(color) = palette.get_mut(index) {
            color[3] = if solid { 255 } else { 0 };
        }
        // One that was only added when opening a file is not needed there, and it
        // comes back by itself.
        let added = palette.len() > 1
            && index == palette.len() - 1
            && palette[index] == TRANSPARENT
            && palette[..index].iter().all(|color| color[3] != 0)
            && !numbers.contains(&transparent);
        if added {
            palette.pop();
        }
        Self { width: sprite.width, height: sprite.height, numbers, palette }
    }

    /// How many bits a number needs: 1, 4 or 8.
    pub(crate) fn bits(&self) -> u8 {
        match self.palette.len() {
            0..=2 => 1,
            3..=16 => 4,
            _ => 8,
        }
    }

    /// Rows with as many numbers in a byte as fit. Each starts with a new byte.
    pub(crate) fn rows(&self) -> impl DoubleEndedIterator<Item = Vec<u8>> {
        let bits = self.bits();
        let pack = move |part: &[u8]| {
            let shifts = (0..8 / bits).rev().map(|place| place * bits);
            part.iter().zip(shifts).fold(0, |byte, (number, shift)| byte | number << shift)
        };
        let rows = self.numbers.chunks(self.width as usize);
        rows.map(move |row| row.chunks(usize::from(8 / bits)).map(pack).collect())
    }
}

#[cfg(test)]
mod tests;
