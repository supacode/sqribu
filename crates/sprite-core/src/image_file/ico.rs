//! Icons of Windows, which can have several pictures: often the same one in several
//! sizes. They become frames, and frames become pictures.

use std::{cmp::Reverse, sync::Arc};

use super::{ImageError, MAX_PIXELS, Numbers, Picture, Result, animated_sprite, bmp, indexed_sprite, reader::Reader};
use crate::{Color, Frame, Image, MAX_FRAMES, Sprite, encode_png, png_io};

/// Longest side of a picture that can be written.
pub(super) const MAX_SIDE: u32 = 256;
/// Pictures from this size on are PNG files. Older programs only know that for
/// the largest ones.
const PNG_FROM: u32 = 256;
/// How many pictures may be damaged before the whole file is.
const MOST_DAMAGED: usize = 16;

struct Entry {
    size: u32,
    bits: u16,
    length: usize,
    start: usize,
}

impl Entry {
    fn read(&self, bytes: &[u8]) -> Result<Picture> {
        let content = Reader::at(bytes, self.start)?.take(self.length)?;
        if content.starts_with(b"\x89PNG") {
            return Ok(png_io::read(content)?.picture);
        }
        bmp::decode_icon(content)
    }
}

/// Reads up to `most` pictures, the largest and most colorful ones first. All start
/// at the upper left corner of the largest one. Also tells whether some could not
/// be read.
pub(super) fn decode(bytes: &[u8], most: usize) -> Result<(Sprite, bool)> {
    let mut data = Reader::new(bytes);
    data.take(4)?;
    let mut entries = Vec::new();
    for _ in 0..data.u16()? {
        // 0 is for 256.
        let [width, height, _, _] = data.array()?.map(|byte: u8| if byte == 0 { 256 } else { u32::from(byte) });
        data.u16()?;
        let bits = data.u16()?;
        let (length, start) = (data.u32()? as usize, data.u32()? as usize);
        // Something is missing at the end of the file.
        Reader::at(bytes, start)?.take(length)?;
        entries.push(Entry { size: width * height, bits, length, start });
    }
    entries.sort_by_key(|entry| Reverse((entry.size, entry.bits)));
    let (best, others) = entries.split_first().ok_or(ImageError::Damaged)?;
    let mut pictures = vec![best.read(bytes)?];
    let mut damaged = 0;
    let mut pixels = 0;
    for entry in others.iter().take(most.min(MAX_FRAMES).saturating_sub(1)) {
        match entry.read(bytes) {
            Ok(picture) => {
                pixels += picture.image().pixels().len() as u64;
                pictures.push(picture);
            }
            Err(_) => damaged += 1,
        }
        if damaged > MOST_DAMAGED {
            return Err(ImageError::Damaged);
        }
        if pixels > MAX_PIXELS {
            return Err(ImageError::TooLong);
        }
    }
    let side = |side: fn(&Image) -> u32| pictures.iter().map(|picture| side(picture.image())).max().unwrap_or(1);
    let size = (side(Image::width), side(Image::height));
    if pictures.len() as u64 * u64::from(size.0) * u64::from(size.1) > MAX_PIXELS {
        return Err(ImageError::TooLong);
    }

    // Numbers only mean the same with the same palette.
    let shared = match &pictures[0] {
        Picture::Indexed { palette, clear, .. } => Some((palette.clone(), *clear)),
        Picture::Colors(_) | Picture::Grays(_) => None,
    };
    let shared = shared.filter(|(first, _)| {
        pictures.iter().all(|picture| matches!(picture, Picture::Indexed { palette, .. } if palette == first))
    });
    let is_shared = shared.is_some();
    let frame = |picture: Picture| {
        let image = if is_shared { picture.into_image() } else { picture.into_colors() };
        let same = (image.width(), image.height()) == size;
        let image = if same { image } else { Image::placed(size, (0, 0), &image) };
        (Arc::new(image), Frame::default())
    };
    let frames = pictures.into_iter().map(frame).collect();
    let sprite = match shared {
        Some((palette, clear)) => indexed_sprite(frames, palette, clear),
        None => animated_sprite(frames),
    };
    Ok((sprite, damaged > 0))
}

/// One picture of an icon to write, and how many bits its pixels have.
pub(super) struct Drawn {
    size: (u32, u32),
    /// 0 if there is no palette.
    colors: usize,
    bits: u16,
    content: Vec<u8>,
}

pub(super) fn check(width: u32, height: u32) -> Result<()> {
    if width.max(height) > MAX_SIDE {
        return Err(ImageError::Other(t!("core.image_file.ico.icons_cant_be_larger_than_max_side", max_side = MAX_SIDE)));
    }
    Ok(())
}

impl Drawn {
    pub(super) fn colors(image: &Image) -> Result<Self> {
        let size = (image.width(), image.height());
        check(size.0, size.1)?;
        let content = if size.0.max(size.1) >= PNG_FROM { encode_png(image)? } else { bmp::encode_icon(image) };
        Ok(Self { size, colors: 0, bits: 32, content })
    }

    /// With a palette. Its colors have to be opaque.
    pub(super) fn numbers(picture: &Numbers, transparent: u8) -> Result<Self> {
        let size = (picture.width, picture.height);
        check(size.0, size.1)?;
        let content = if size.0.max(size.1) >= PNG_FROM {
            png_io::encode_numbers(picture)?
        } else {
            bmp::encode_icon_numbers(picture, transparent)
        };
        Ok(Self { size, colors: picture.palette.len(), bits: 8, content })
    }
}

pub(super) fn encode(pictures: &[Drawn]) -> Result<Vec<u8>> {
    let count = u16::try_from(pictures.len()).map_err(|_| ImageError::Other(t!("core.image_file.ico.these_are_too_many_frames_for_an").into()))?;
    let mut out = vec![0, 0, 1, 0];
    out.extend(count.to_le_bytes());
    let mut start = 6 + 16 * u32::from(count);
    for Drawn { size, colors, bits, content } in pictures {
        // What has no room, which is 256, is 0.
        out.extend([size.0 as u8, size.1 as u8, *colors as u8, 0, 1, 0]);
        out.extend(bits.to_le_bytes());
        out.extend((content.len() as u32).to_le_bytes());
        out.extend(start.to_le_bytes());
        start += content.len() as u32;
    }
    pictures.iter().for_each(|picture| out.extend(&picture.content));
    Ok(out)
}

/// Whether a palette can be in an icon, apart from the transparent entry.
pub(super) fn is_solid(palette: &[Color], transparent: u8) -> bool {
    palette.iter().enumerate().all(|(index, color)| index == usize::from(transparent) || color[3] == 255)
}
