//! Pictures in files of other programs: what they open as, and which sprites
//! they can hold.

mod gif;
mod reader;

use std::{fmt, sync::Arc};

use crate::{
    Color, ColorMode, Frame, Image, Loaded, MAX_FRAMES, MAX_INDEXED, MAX_SIZE, Pixel, PngError, Sprite, TRANSPARENT,
    cels::Cels, color_mode::index_pixel, encode_png, png_io,
};

/// Most pixels of all frames together.
const MAX_PIXELS: u64 = 1 << 27;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ImageFormat {
    Png,
    Gif,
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
    /// What the decoder says about it.
    Other(String),
    /// Something in the sprite would get lost.
    CannotHold(ImageFormat),
    CannotWrite(ImageFormat),
}

impl fmt::Display for ImageError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unknown => f.write_str("This is not a sprite or an image that can be opened."),
            Self::Unreadable(format) => write!(f, "This is not a readable {} file.", format.name()),
            Self::Damaged => f.write_str("The file is damaged or cut off."),
            Self::TooLarge { width, height } => {
                write!(f, "The image is {width}×{height}; the limit is {MAX_SIZE}×{MAX_SIZE}.")
            }
            Self::TooLong => f.write_str("The animation is too large to be opened."),
            Self::Other(error) => f.write_str(error),
            Self::CannotHold(format) => write!(
                f,
                "{} can't hold everything in this sprite. Save as .aseprite, or use Export.",
                format.name()
            ),
            Self::CannotWrite(format) => write!(
                f,
                "{} files can be opened, but not saved. Save as .aseprite, or use Export.",
                format.name()
            ),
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
    pub const ALL: [Self; 2] = [Self::Png, Self::Gif];

    pub fn name(self) -> &'static str {
        match self {
            Self::Png => "PNG",
            Self::Gif => "GIF",
        }
    }

    pub fn extensions(self) -> &'static [&'static str] {
        match self {
            Self::Png => &["png"],
            Self::Gif => &["gif"],
        }
    }

    pub fn from_extension(extension: &str) -> Option<Self> {
        let is_one = |known: &&str| extension.eq_ignore_ascii_case(known);
        Self::ALL.into_iter().find(|format| format.extensions().iter().any(is_one))
    }

    /// Goes by how the file starts.
    fn recognize(bytes: &[u8]) -> Option<Self> {
        Some(match bytes {
            [0x89, b'P', b'N', b'G', ..] => Self::Png,
            [b'G', b'I', b'F', b'8', ..] => Self::Gif,
            _ => return None,
        })
    }

    /// Whether sprites can be saved in it.
    pub fn can_write(self) -> bool {
        self == Self::Png
    }

    /// Whether nothing of the artwork would get lost by saving in it.
    pub fn can_hold(self, sprite: &Sprite) -> bool {
        if !self.can_write() || !sprite.is_flat() {
            return false;
        }
        !sprite.is_indexed() || sprite.palette.len() <= MAX_INDEXED
    }

    pub fn encode(self, sprite: &Sprite) -> Result<Vec<u8>> {
        if !self.can_write() {
            return Err(ImageError::CannotWrite(self));
        }
        if !self.can_hold(sprite) {
            return Err(ImageError::CannotHold(self));
        }
        if let ColorMode::Indexed { transparent } = sprite.color_mode {
            return Ok(png_io::encode_numbers(&Numbers::of(sprite, transparent))?);
        }
        Ok(encode_png(&sprite.flatten(0))?)
    }

    /// Reads up to `most` frames.
    fn decode(self, bytes: &[u8], most: usize) -> Result<Loaded> {
        let mut unsupported = Vec::new();
        let sprite = match self {
            Self::Png => {
                let (picture, animated) = png_io::read(bytes)?;
                if animated {
                    unsupported.push("animation in PNG files");
                }
                picture.into_sprite()
            }
            Self::Gif => gif::decode(bytes, most)?,
        };
        Ok(Loaded { sprite, unsupported })
    }
}

/// The format of a file, by what is in it or else by its extension.
fn format_of(bytes: &[u8], extension: &str) -> Result<ImageFormat> {
    match (ImageFormat::recognize(bytes), ImageFormat::from_extension(extension)) {
        (Some(format), _) => Ok(format),
        (None, Some(format)) => Err(ImageError::Unreadable(format)),
        (None, None) => Err(ImageError::Unknown),
    }
}

/// Reads an image of any format, whatever its extension says.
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

/// A picture as it is in a file.
pub(crate) enum Picture {
    Colors(Image),
    /// With numbers of palette entries, and nothing where it is transparent.
    Indexed { image: Image, palette: Vec<Color>, clear: Option<u8> },
}

impl Picture {
    /// The first palette entry that is transparent becomes the one for that.
    pub(crate) fn indexed((width, height): (u32, u32), numbers: &[u8], palette: Vec<Color>) -> Self {
        let clear = palette.iter().take(MAX_INDEXED).position(|color| color[3] == 0);
        let clear = clear.map(|index| index as u8);
        let pixel = |number: &u8| if clear == Some(*number) { TRANSPARENT } else { index_pixel(*number) };
        let image = Image::from_pixels(width, height, numbers.iter().map(pixel).collect());
        Self::Indexed { image, palette, clear }
    }

    pub(crate) fn into_sprite(self) -> Sprite {
        match self {
            Self::Colors(image) => Sprite::from_image(image),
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
        if let Some(color) = palette.get_mut(index) {
            color[3] = 0;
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
