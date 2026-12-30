//! Truevision TGA, with or without compression.

use super::{ImageError, Numbers, Picture, Result, checked, fix_opacity, reader::Reader};
use crate::{Color, Image, MAX_INDEXED, TRANSPARENT};

const INDEXED: u8 = 1;
const COLORS: u8 = 2;
const GRAY: u8 = 3;
/// Added to those.
const PACKED: u8 = 8;
const RIGHT_TO_LEFT: u8 = 0x10;
const TOP_TO_BOTTOM: u8 = 0x20;
const LONGEST: usize = 128;

/// With 5 bits per channel.
fn from_5_bits(value: u16) -> Color {
    let channel = |shift: u16| {
        let five = (value >> shift & 31) as u8;
        five << 3 | five >> 2
    };
    [channel(10), channel(5), channel(0), if value >> 15 == 0 { 0 } else { 255 }]
}

fn color(bytes: &[u8]) -> Color {
    match *bytes {
        [low, high] => from_5_bits(u16::from_le_bytes([low, high])),
        [b, g, r] => [r, g, b, 255],
        [b, g, r, a] => [r, g, b, a],
        _ => TRANSPARENT,
    }
}

pub(super) fn decode(bytes: &[u8]) -> Result<Picture> {
    let mut data = Reader::new(bytes);
    let [id_length, has_palette, kind] = data.array()?;
    let (start, count, depth) = (data.u16()?, data.u16()?, data.u8()?);
    data.take(4)?;
    let (width, height) = (u32::from(data.u16()?), u32::from(data.u16()?));
    let [bits, flags] = data.array()?;
    let packed = kind & PACKED != 0;
    let kind = kind & !PACKED;
    // Nothing else tells that it is a TGA at all.
    if has_palette > 1 || !(INDEXED..=GRAY).contains(&kind) || (kind == INDEXED && has_palette == 0) {
        return Err(ImageError::Unreadable(super::ImageFormat::Tga));
    }
    let size = checked(width, height)?;
    if !matches!((kind, bits), (INDEXED, 8) | (COLORS, 15 | 16 | 24 | 32) | (GRAY, 8 | 16)) {
        return Err(ImageError::Unsupported(t!("core.image_file.tga.this_many_bits_per_pixel")));
    }
    data.take(id_length.into())?;

    let mut palette = Vec::new();
    if has_palette == 1 {
        let bytes = data.take(usize::from(count) * usize::from(depth).div_ceil(8))?;
        if kind == INDEXED {
            if !matches!(depth, 15 | 16 | 24 | 32) || usize::from(start) + usize::from(count) > MAX_INDEXED {
                return Err(ImageError::Unsupported(t!("core.image_file.tga.a_palette_of_this_kind")));
            }
            palette.resize(start.into(), [0, 0, 0, 255]);
            let mut colors: Vec<Color> = bytes.chunks_exact(usize::from(depth).div_ceil(8)).map(color).collect();
            if depth < 24 {
                colors.iter_mut().for_each(|color| color[3] = 255);
            } else if colors.len() > 1 {
                fix_opacity(&mut colors);
            }
            palette.extend(colors);
        }
    }

    let each = usize::from(bits).div_ceil(8);
    let pixels = width as usize * height as usize;
    let mut raw = Vec::new();
    let raw = if packed {
        raw.reserve_exact(pixels * each);
        while raw.len() < pixels * each {
            let head = data.u8()?;
            let count = usize::from(head & 127) + 1;
            // One that is too long goes on past the end.
            let count = count.min(pixels - raw.len() / each);
            if head & 128 == 0 {
                raw.extend(data.take(count * each)?);
            } else {
                let pixel = data.take(each)?;
                (0..count).for_each(|_| raw.extend(pixel));
            }
        }
        &raw[..]
    } else {
        data.take(pixels * each)?
    };

    let place = |index: usize| {
        let (x, y) = (index % width as usize, index / width as usize);
        let x = if flags & RIGHT_TO_LEFT == 0 { x } else { width as usize - 1 - x };
        let y = if flags & TOP_TO_BOTTOM == 0 { height as usize - 1 - y } else { y };
        (y * width as usize + x) * each
    };
    let pixel = |index: usize| &raw[place(index)..][..each];
    if kind == INDEXED {
        let numbers: Vec<u8> = (0..pixels).map(|index| pixel(index)[0]).collect();
        return Ok(Picture::indexed(size, &numbers, palette));
    }
    let mut colors: Vec<Color> = (0..pixels)
        .map(|index| match (kind, pixel(index)) {
            (GRAY, [gray]) => [*gray, *gray, *gray, 255],
            (GRAY, [gray, a]) => [*gray, *gray, *gray, *a],
            (_, bytes) => color(bytes),
        })
        .collect();
    if bits == 15 {
        colors.iter_mut().for_each(|color| color[3] = 255);
    } else {
        fix_opacity(&mut colors);
    }
    Ok(Picture::colors(size, colors))
}

fn header(out: &mut Vec<u8>, kind: u8, palette: (u16, u8), (width, height): (u32, u32), bits: u8, flags: u8) {
    out.extend([0, u8::from(kind == INDEXED), kind | PACKED, 0, 0]);
    out.extend(palette.0.to_le_bytes());
    out.extend([palette.1, 0, 0, 0, 0]);
    out.extend((width as u16).to_le_bytes());
    out.extend((height as u16).to_le_bytes());
    out.extend([bits, TOP_TO_BOTTOM | flags]);
}

/// Rows of pixels, each written with `put`. Packets end with their row.
fn pack<T: PartialEq>(out: &mut Vec<u8>, pixels: &[T], width: u32, put: impl Fn(&mut Vec<u8>, &T)) {
    for mut row in pixels.chunks(width as usize) {
        while let [first, ..] = row {
            let run = row.iter().take(LONGEST).take_while(|pixel| *pixel == first).count();
            if run > 1 {
                out.push(128 | (run - 1) as u8);
                put(out, first);
                row = &row[run..];
                continue;
            }
            // Up to where the next run starts.
            let run = row.windows(2).take(LONGEST).position(|pair| pair[0] == pair[1]);
            let count = run.unwrap_or(row.len().min(LONGEST));
            out.push((count - 1) as u8);
            row[..count].iter().for_each(|pixel| put(out, pixel));
            row = &row[count..];
        }
    }
    out.extend([0; 8]);
    out.extend(b"TRUEVISION-XFILE.\0");
}

pub(super) fn encode(image: &Image) -> Vec<u8> {
    let opaque = image.pixels().iter().all(|pixel| pixel[3] == 255);
    let (bits, flags) = if opaque { (24, 0) } else { (32, 8) };
    let mut out = Vec::new();
    header(&mut out, COLORS, (0, 0), (image.width(), image.height()), bits, flags);
    pack(&mut out, image.pixels(), image.width(), |out, color| {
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
    let opaque = picture.palette.iter().all(|color| color[3] == 255);
    let depth = if opaque { 24 } else { 32 };
    let mut out = Vec::new();
    header(&mut out, INDEXED, (picture.palette.len() as u16, depth), (picture.width, picture.height), 8, 0);
    for [r, g, b, a] in &picture.palette {
        out.extend([*b, *g, *r]);
        if !opaque {
            out.push(*a);
        }
    }
    pack(&mut out, &picture.numbers, picture.width, |out, number| out.push(*number));
    out
}
