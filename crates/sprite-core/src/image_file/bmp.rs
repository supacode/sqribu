//! Windows bitmaps, also those inside of icons.

use super::{ImageError, Numbers, Picture, Result, checked, fix_opacity, reader::Reader};
use crate::{Color, Image, TRANSPARENT};

const FILE_HEADER: usize = 14;
/// The oldest header, of OS/2, and the one that nearly all others start with.
const OLD_HEADER: u32 = 12;
const HEADER: u32 = 40;
/// One that also has the bits of the channels, opacity included.
const HEADER_WITH_MASKS: u32 = 108;

const PLAIN: u32 = 0;
const RUNS_OF_8: u32 = 1;
const RUNS_OF_4: u32 = 2;
const MASKS: u32 = 3;
const MASKS_WITH_ALPHA: u32 = 6;

/// 72 dots per inch, in dots per meter.
const RESOLUTION: u32 = 2835;

/// Where a channel is in the number of a pixel.
#[derive(Clone, Copy)]
struct Channel {
    shift: u32,
    most: u32,
}

impl Channel {
    fn new(mask: u32) -> Self {
        let shift = if mask == 0 { 0 } else { mask.trailing_zeros() };
        Self { shift, most: mask >> shift }
    }

    /// From 0 to 255, or `None` if there is no such channel.
    fn of(self, pixel: u32) -> Option<u8> {
        let value = u64::from(pixel >> self.shift & self.most);
        let most = u64::from(self.most);
        (most != 0).then(|| ((value * 255 + most / 2) / most) as u8)
    }
}

struct Header {
    size: (u32, u32),
    from_top: bool,
    bits: u16,
    compression: u32,
    /// Red, green, blue and opacity.
    masks: Option<[u32; 4]>,
    palette: Vec<Color>,
}

/// The header with all that comes before the pixels. In icons the height is that
/// of the picture and its mask together. `room` is how much there is before the
/// pixels, if that is known.
fn header(data: &mut Reader<'_>, icon: bool, room: Option<usize>) -> Result<Header> {
    let before = data.rest().len();
    let length = data.u32()?;
    let mut header = Reader::new(data.take((length as usize).checked_sub(4).ok_or(ImageError::Damaged)?)?);
    let old = length == OLD_HEADER;
    if !old && length < HEADER {
        return Err(ImageError::Unsupported(t!("core.image_file.bmp.a_header_of_this_kind")));
    }
    let (width, height) = if old {
        (u32::from(header.u16()?), i32::from(header.u16()?))
    } else {
        (header.u32()?, header.u32()? as i32)
    };
    header.u16()?;
    let bits = header.u16()?;
    let (mut compression, mut colors, mut masks) = (PLAIN, 0, None);
    if !old {
        compression = header.u32()?;
        header.take(12)?;
        colors = header.u32()?;
        header.u32()?;
    }
    if matches!(compression, MASKS | MASKS_WITH_ALPHA) {
        // Newer headers have them inside, older ones are followed by them.
        let inside = length >= 52;
        let source = if inside { &mut header } else { &mut *data };
        let rgb = [source.u32()?, source.u32()?, source.u32()?];
        let alpha = if compression == MASKS_WITH_ALPHA || length >= 56 { source.u32()? } else { 0 };
        masks = Some([rgb[0], rgb[1], rgb[2], alpha]);
    }

    let rows = if icon { height.unsigned_abs() / 2 } else { height.unsigned_abs() };
    let size = checked(width, rows)?;
    let fits = match compression {
        PLAIN => matches!(bits, 1 | 2 | 4 | 8 | 16 | 24 | 32),
        RUNS_OF_8 => bits == 8,
        RUNS_OF_4 => bits == 4,
        MASKS | MASKS_WITH_ALPHA => matches!(bits, 16 | 32),
        _ => return Err(ImageError::Unsupported(t!("core.image_file.bmp.this_kind_of_compression"))),
    };
    if !fits {
        return Err(ImageError::Unsupported(t!("core.image_file.bmp.this_many_bits_per_pixel")));
    }

    let mut palette = Vec::new();
    if bits <= 8 {
        let most = 1 << bits;
        let mut count = if colors == 0 { most } else { most.min(colors as usize) };
        let each = if old { 3 } else { 4 };
        if let Some(room) = room {
            let room = room.saturating_sub(before - data.rest().len());
            count = count.min(room / each);
        }
        let entries = data.take(count * each)?.chunks_exact(each);
        palette = entries.map(|entry| [entry[2], entry[1], entry[0], 255]).collect();
    }
    Ok(Header { size, from_top: height < 0, bits, compression, masks, palette })
}

fn row_length(width: u32, bits: u16) -> usize {
    (width as usize * usize::from(bits)).div_ceil(32) * 4
}

/// Rows of numbers with some bits each, from top to bottom. Leaves `data` at
/// what comes after them.
fn numbers(data: &mut Reader<'_>, (width, height): (u32, u32), bits: u16, from_top: bool) -> Result<Vec<u32>> {
    let length = row_length(width, bits);
    let used = (width as usize * usize::from(bits)).div_ceil(8);
    let mut rows = Vec::with_capacity(height as usize);
    for row in 0..height {
        // Some files end without filling up the last one.
        let short = row + 1 == height && data.rest().len() < length;
        rows.push(data.take(if short { used } else { length })?);
    }
    if !from_top {
        rows.reverse();
    }
    let mut all = Vec::with_capacity(width as usize * height as usize);
    for row in rows {
        if bits < 8 {
            let per_byte = 8 / usize::from(bits);
            let number = |x: usize| {
                let shift = 8 - usize::from(bits) * (x % per_byte + 1);
                u32::from(row[x / per_byte]) >> shift & ((1 << bits) - 1)
            };
            all.extend((0..width as usize).map(number));
        } else {
            let pixels = row.chunks_exact(usize::from(bits / 8)).take(width as usize);
            all.extend(pixels.map(|bytes| bytes.iter().rev().fold(0, |all, byte| all << 8 | u32::from(*byte))));
        }
    }
    Ok(all)
}

/// Compressed rows of palette entries. Those that are left out have the first.
fn runs(data: &mut Reader<'_>, (width, height): (u32, u32), bits: u16, from_top: bool) -> Result<Vec<u8>> {
    let (width, height) = (width as usize, height as usize);
    let mut all = vec![0; width * height];
    let (mut x, mut y) = (0, 0);
    let mut put = |x: usize, y: usize, number: u8| {
        if x < width && y < height {
            let y = if from_top { y } else { height - 1 - y };
            all[y * width + x] = number;
        }
    };
    // Two of the numbers with 4 bits fit in a byte.
    let nth = |byte: u8, index: usize| match (bits, index % 2) {
        (8, _) => byte,
        (_, 0) => byte >> 4,
        _ => byte & 15,
    };
    while y < height {
        let [count, value] = data.array()?;
        match (count, value) {
            (0, 0) => (x, y) = (0, y + 1),
            (0, 1) => break,
            (0, 2) => {
                let [right, up] = data.array()?;
                x += usize::from(right);
                y += usize::from(up);
            }
            (0, count) => {
                let count = usize::from(count);
                let length = if bits == 8 { count } else { count.div_ceil(2) };
                let bytes = data.take(length)?;
                for index in 0..count {
                    let byte = if bits == 8 { bytes[index] } else { bytes[index / 2] };
                    put(x + index, y, nth(byte, index));
                }
                // They fill whole pairs of bytes. The last one may be missing.
                if length % 2 == 1 && !data.rest().is_empty() {
                    data.u8()?;
                }
                x += count;
            }
            (count, value) => {
                (0..usize::from(count)).for_each(|index| put(x + index, y, nth(value, index)));
                x += usize::from(count);
            }
        }
    }
    Ok(all)
}

fn pixels(data: &mut Reader<'_>, header: &Header) -> Result<Picture> {
    let Header { size, from_top, bits, .. } = *header;
    if bits <= 8 {
        let numbers = if header.compression == PLAIN {
            numbers(data, size, bits, from_top)?.into_iter().map(|number| number as u8).collect()
        } else {
            runs(data, size, bits, from_top)?
        };
        return Ok(Picture::indexed(size, &numbers, header.palette.clone()));
    }
    let masks = header.masks.unwrap_or(match bits {
        16 => [0x7C00, 0x03E0, 0x001F, 0x8000],
        24 => [0xFF_0000, 0xFF00, 0xFF, 0],
        _ => [0xFF_0000, 0xFF00, 0xFF, 0xFF00_0000],
    });
    let [r, g, b, a] = masks.map(Channel::new);
    let color = |pixel: u32| {
        let color = [r, g, b].map(|channel| channel.of(pixel).unwrap_or(0));
        [color[0], color[1], color[2], a.of(pixel).unwrap_or(255)]
    };
    let mut colors: Vec<Color> = numbers(data, size, bits, from_top)?.into_iter().map(color).collect();
    fix_opacity(&mut colors);
    Ok(Picture::colors(size, colors))
}

pub(super) fn decode(bytes: &[u8]) -> Result<Picture> {
    let mut data = Reader::new(bytes);
    data.take(10)?;
    let start = data.u32()? as usize;
    let room = start.checked_sub(FILE_HEADER).filter(|room| *room > 0);
    let header = header(&mut data, false, room)?;
    if room.is_some() {
        data = Reader::at(bytes, start)?;
    }
    pixels(&mut data, &header)
}

/// A picture in an icon. It has no header for a file, and ends with a mask of
/// what is transparent.
pub(super) fn decode_icon(bytes: &[u8]) -> Result<Picture> {
    let mut data = Reader::new(bytes);
    let header = header(&mut data, true, None)?;
    let start = data.clone();
    let picture = pixels(&mut data, &header)?;
    // With real opacity, the mask does not count.
    if header.bits == 32 && numbers(&mut start.clone(), header.size, 32, true)?.iter().any(|pixel| pixel >> 24 != 0) {
        return Ok(picture);
    }
    // Some programs write a mask that is too short, and expect it to be ignored.
    let Ok(mask) = numbers(&mut data, header.size, 1, header.from_top) else {
        return Ok(picture);
    };
    let cut = |image: &Image| {
        let pixels = image.pixels().iter().zip(&mask);
        let pixels = pixels.map(|(pixel, masked)| if *masked == 1 { TRANSPARENT } else { *pixel });
        Image::from_pixels(image.width(), image.height(), pixels.collect())
    };
    Ok(match picture {
        Picture::Colors(image) => Picture::Colors(cut(&image)),
        Picture::Grays(image) => Picture::Grays(cut(&image)),
        Picture::Indexed { image, palette, clear } => Picture::Indexed { image: cut(&image), palette, clear },
    })
}

/// Both headers. The palette and the pixels come after them.
fn headers(size: (u32, u32), bits: u16, colors: usize) -> Vec<u8> {
    let (width, height) = size;
    let (length, compression) = if bits == 32 { (HEADER_WITH_MASKS, MASKS) } else { (HEADER, PLAIN) };
    let start = FILE_HEADER as u32 + length + colors as u32 * 4;
    let pixels = row_length(width, bits) as u32 * height;
    let mut out = b"BM".to_vec();
    for number in [start + pixels, 0, start, length, width, height] {
        out.extend(number.to_le_bytes());
    }
    out.extend(1_u16.to_le_bytes());
    out.extend(bits.to_le_bytes());
    for number in [compression, pixels, RESOLUTION, RESOLUTION, colors as u32, 0] {
        out.extend(number.to_le_bytes());
    }
    if bits == 32 {
        for mask in [0xFF_0000_u32, 0xFF00, 0xFF, 0xFF00_0000] {
            out.extend(mask.to_le_bytes());
        }
        // The usual color space, for which the rest does not matter.
        out.extend(b"BGRs");
        out.extend([0; 48]);
    }
    out
}

/// The rows, starting at the bottom.
fn put_rows(out: &mut Vec<u8>, pixels: &[Color], width: u32, put: impl Fn(&mut Vec<u8>, &Color)) {
    for row in pixels.chunks(width as usize).rev() {
        let start = out.len();
        row.iter().for_each(|pixel| put(out, pixel));
        let length = (out.len() - start).next_multiple_of(4);
        out.resize(start + length, 0);
    }
}

pub(super) fn encode(image: &Image) -> Vec<u8> {
    let opaque = image.pixels().iter().all(|pixel| pixel[3] == 255);
    let mut out = headers((image.width(), image.height()), if opaque { 24 } else { 32 }, 0);
    put_rows(&mut out, image.pixels(), image.width(), |out, color| {
        // Whatever has no opacity has no color either.
        let [r, g, b, a] = if color[3] == 0 { TRANSPARENT } else { *color };
        out.extend([b, g, r]);
        if !opaque {
            out.push(a);
        }
    });
    out
}

pub(super) fn encode_numbers(picture: &Numbers) -> Vec<u8> {
    let mut out = headers((picture.width, picture.height), picture.bits().into(), picture.palette.len());
    out.extend(picture.palette.iter().flat_map(|[r, g, b, _]| [*b, *g, *r, 0]));
    for mut row in picture.rows().rev() {
        row.resize(row.len().next_multiple_of(4), 0);
        out.extend(row);
    }
    out
}

/// The header of a picture in an icon. It counts the mask as rows of its own.
fn icon_header(size: (u32, u32), bits: u16, colors: usize) -> Vec<u8> {
    let (width, height) = size;
    let mut out = Vec::new();
    for number in [HEADER, width, 2 * height] {
        out.extend(number.to_le_bytes());
    }
    out.extend(1_u16.to_le_bytes());
    out.extend(bits.to_le_bytes());
    let length = (row_length(width, bits) + row_length(width, 1)) as u32 * height;
    for number in [PLAIN, length, 0, 0, colors as u32, 0] {
        out.extend(number.to_le_bytes());
    }
    out
}

/// One bit for each pixel, which is set where there is nothing.
fn put_mask(out: &mut Vec<u8>, width: u32, empty: &[bool]) {
    for row in empty.chunks(width as usize).rev() {
        let start = out.len();
        let byte = |part: &[bool]| (0..8).zip(part).fold(0, |byte, (place, on)| byte | u8::from(*on) << (7 - place));
        out.extend(row.chunks(8).map(byte));
        out.resize(start + row_length(width, 1), 0);
    }
}

/// A picture for an icon.
pub(super) fn encode_icon(image: &Image) -> Vec<u8> {
    let width = image.width();
    let mut out = icon_header((width, image.height()), 32, 0);
    put_rows(&mut out, image.pixels(), width, |out, color| {
        let [r, g, b, a] = if color[3] == 0 { TRANSPARENT } else { *color };
        out.extend([b, g, r, a]);
    });
    let empty: Vec<bool> = image.pixels().iter().map(|color| color[3] == 0).collect();
    put_mask(&mut out, width, &empty);
    out
}

/// The same with a palette. Old programs only know full bytes.
pub(super) fn encode_icon_numbers(picture: &Numbers, transparent: u8) -> Vec<u8> {
    let mut out = icon_header((picture.width, picture.height), 8, picture.palette.len());
    // Where there is nothing, what is behind shows best through black.
    let color = |(index, color): (usize, &Color)| {
        let [r, g, b, _] = if index == usize::from(transparent) { TRANSPARENT } else { *color };
        [b, g, r, 0]
    };
    out.extend(picture.palette.iter().enumerate().flat_map(color));
    for row in picture.numbers.chunks(picture.width as usize).rev() {
        let start = out.len();
        out.extend(row);
        out.resize(start + row_length(picture.width, 8), 0);
    }
    let empty: Vec<bool> = picture.numbers.iter().map(|number| *number == transparent).collect();
    put_mask(&mut out, picture.width, &empty);
    out
}
