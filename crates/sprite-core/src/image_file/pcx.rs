//! PCX, of PC Paintbrush.

use super::{ImageError, Numbers, Picture, Result, checked, reader::Reader};
use crate::{Color, Image, MAX_INDEXED};

const HEADER: usize = 128;
/// What comes before a palette with 256 colors, at the end of the file.
const PALETTE_MARK: u8 = 12;
const PALETTE: usize = 768;

fn colors(bytes: &[u8]) -> Vec<Color> {
    bytes.as_chunks().0.iter().map(|&[r, g, b]| [r, g, b, 255]).collect()
}

/// `after` is what follows the pixels.
fn large_palette(bytes: &[u8], after: &[u8], is_gray: bool) -> Result<Vec<Color>> {
    let at_end = bytes.len().checked_sub(PALETTE + 1).filter(|start| *start >= HEADER);
    let at_end = at_end.map(|start| &bytes[start..]).filter(|end| end[0] == PALETTE_MARK);
    let found = at_end.or_else(|| {
        let start = after.iter().position(|byte| *byte == PALETTE_MARK)?;
        after[start..].get(..=PALETTE)
    });
    match found {
        Some(palette) => Ok(colors(&palette[1..])),
        None if is_gray => Ok((0..=255).map(|gray| [gray, gray, gray, 255]).collect()),
        None => Err(ImageError::Damaged),
    }
}

pub(super) fn decode(bytes: &[u8]) -> Result<Picture> {
    let mut data = Reader::new(bytes);
    let mut header = Reader::new(data.take(HEADER)?);
    let [_, version, packed, bits] = header.array()?;
    let [left, top, right, bottom] = [header.u16()?, header.u16()?, header.u16()?, header.u16()?].map(i32::from);
    let side = |from: i32, to: i32| u32::try_from(to - from + 1).map_err(|_| ImageError::Damaged);
    let size = checked(side(left, right)?, side(top, bottom)?)?;
    header.take(4)?;
    let mut palette = colors(header.take(48)?);
    let [_, planes] = header.array()?;
    let length = usize::from(header.u16()?);
    // Files from before there were 256 colors say nothing about it.
    let is_gray = header.u16()? == 2 || version < 5;
    if !matches!((bits, planes), (1, 1..=4) | (2 | 4, 1) | (8, 1 | 3 | 4)) {
        return Err(ImageError::Unsupported(t!("core.image_file.pcx.this_many_bits_per_pixel")));
    }
    let width = size.0 as usize;
    if length < (width * usize::from(bits)).div_ceil(8) {
        return Err(ImageError::Damaged);
    }

    // Every row has one part per plane. Runs may go on in the next one.
    let mut row = vec![0; length * usize::from(planes)];
    let mut run = (0, 0);
    let (mut numbers, mut pixels) = (Vec::new(), Vec::new());
    let per_byte = 8 / usize::from(bits);
    for _ in 0..size.1 {
        for byte in &mut row {
            if run.0 == 0 {
                let head = data.u8()?;
                run = if packed == 1 && head >= 0xC0 { (head & 63, data.u8()?) } else { (1, head) };
                // An empty one still stands for a byte in some files, but not in
                // those that are written right.
                while run.0 == 0 {
                    let head = data.u8()?;
                    run = if head >= 0xC0 { (head & 63, data.u8()?) } else { (1, head) };
                }
            }
            *byte = run.1;
            run.0 -= 1;
        }
        let part = |plane: usize, x: usize| {
            let byte = row[plane * length + x / per_byte];
            let shift = 8 - usize::from(bits) * (x % per_byte + 1);
            byte >> shift & (0xFF >> (8 - bits))
        };
        if bits == 8 && planes > 1 {
            // The fourth plane has no meaning that everyone agrees on.
            pixels.extend((0..width).map(|x| [part(0, x), part(1, x), part(2, x), 255]));
        } else {
            let number = |x: usize| (0..usize::from(planes)).fold(0, |all, plane| all | part(plane, x) << plane);
            numbers.extend((0..width).map(number));
        }
    }
    if bits == 8 && planes > 1 {
        return Ok(Picture::colors(size, pixels));
    }
    match (bits, planes) {
        (8, _) => palette = large_palette(bytes, data.rest(), is_gray)?,
        (1, 1) if palette[0] == palette[1] => palette = vec![[0, 0, 0, 255], [255; 4]],
        _ => palette.truncate(1 << (bits * planes)),
    }
    Ok(Picture::indexed(size, &numbers, palette))
}

/// Rows in the way of the format: the same byte several times is only there once.
/// Runs end with the row.
fn put_row(out: &mut Vec<u8>, row: &[u8]) {
    for run in row.chunk_by(|a, b| a == b).flat_map(|run| run.chunks(63)) {
        // What looks like the start of a run has to be one.
        if run.len() > 1 || run[0] >= 0xC0 {
            out.push(0xC0 | run.len() as u8);
        }
        out.push(run[0]);
    }
}

fn header(width: u32, height: u32, planes: u8) -> Vec<u8> {
    // Version 5, with runs and 8 bits.
    let mut out = vec![10, 5, 1, 8];
    let [right, bottom, width, height] = [width - 1, height - 1, width, height].map(|side| side as u16);
    // Where it is, and how large the screen is.
    for number in [0, 0, right, bottom, width, height] {
        out.extend(number.to_le_bytes());
    }
    // The palette for 16 colors is not used.
    out.resize(65, 0);
    out.push(planes);
    out.extend(width.next_multiple_of(2).to_le_bytes());
    out.extend([1, 0]);
    out.resize(HEADER, 0);
    out
}

/// The opacity does not matter.
pub(super) fn encode(image: &Image) -> Vec<u8> {
    let mut out = header(image.width(), image.height(), 3);
    for pixels in image.pixels().chunks(image.width() as usize) {
        for plane in 0..3 {
            let mut row: Vec<u8> = pixels.iter().map(|color| color[plane]).collect();
            row.resize(row.len().next_multiple_of(2), 0);
            put_row(&mut out, &row);
        }
    }
    out
}

/// The same with a palette.
pub(super) fn encode_numbers(picture: &Numbers) -> Vec<u8> {
    let mut out = header(picture.width, picture.height, 1);
    for numbers in picture.numbers.chunks(picture.width as usize) {
        let mut row = numbers.to_vec();
        row.resize(row.len().next_multiple_of(2), 0);
        put_row(&mut out, &row);
    }
    out.push(PALETTE_MARK);
    let colors = picture.palette.iter().copied().chain(std::iter::repeat([0; 4])).take(MAX_INDEXED);
    out.extend(colors.flat_map(|[r, g, b, _]| [r, g, b]));
    out
}
