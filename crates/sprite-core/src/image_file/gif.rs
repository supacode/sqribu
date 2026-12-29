//! Reading GIFs. Every picture in one is put on top of what is there already,
//! so the frames of the sprite are what a viewer shows.

use std::{
    collections::{HashMap, HashSet},
    sync::Arc,
};

use weezl::{BitOrder, LzwStatus, decode::Decoder};

use super::{ImageError, MAX_PIXELS, Result, animated_sprite, checked, indexed_sprite, map_frames, reader::Reader};
use crate::{Color, Frame, Image, MAX_FRAMES, MAX_INDEXED, Pixel, Sprite, TRANSPARENT, color_mode::index_pixel};

/// Most pixels of all pictures together, which are cheaper than those of frames.
const MAX_DRAWN: u64 = 1 << 30;

/// What happens to a picture once its time is over.
#[derive(Clone, Copy, PartialEq)]
enum Disposal {
    Keep,
    Clear,
    /// Back to how it was before.
    Undo,
}

struct Picture<'a> {
    x: usize,
    y: usize,
    width: usize,
    height: usize,
    interlaced: bool,
    /// The colors it uses, three bytes for each.
    table: &'a [u8],
    bits: u8,
    blocks: Reader<'a>,
    disposal: Disposal,
    /// The number of pixels that leave everything as it is.
    clear: Option<u8>,
    /// In hundredths of a second.
    delay: u16,
}

/// A table with colors, if the flags say that there is one.
fn table<'a>(data: &mut Reader<'a>, flags: u8) -> Result<Option<&'a [u8]>> {
    if flags & 0x80 == 0 { Ok(None) } else { data.take(3 << ((flags & 7) + 1)).map(Some) }
}

/// Calls `each` with every part of some data, up to the empty one at its end.
fn blocks<'a>(data: &mut Reader<'a>, mut each: impl FnMut(&'a [u8])) -> Result<()> {
    loop {
        let length = data.u8()?;
        if length == 0 {
            return Ok(());
        }
        each(data.take(length.into())?);
    }
}

/// Finds the first pictures, without looking at their pixels.
fn pictures<'a>(data: &mut Reader<'a>, shared: Option<&'a [u8]>, most: usize) -> Result<Vec<Picture<'a>>> {
    let mut found = Vec::new();
    let mut control = None;
    while found.len() < most {
        // The mark at the end is missing in some files.
        match if data.rest().is_empty() && !found.is_empty() { 0x3B } else { data.u8()? } {
            0x3B => break,
            0x21 => {
                let kind = data.u8()?;
                blocks(data, |block| {
                    if let (0xF9, [flags, low, high, clear, ..]) = (kind, block) {
                        control = Some((*flags, u16::from_le_bytes([*low, *high]), *clear));
                    }
                })?;
            }
            0x2C => {
                let [x, y, width, height] = [data.u16()?, data.u16()?, data.u16()?, data.u16()?];
                let flags = data.u8()?;
                let table = table(data, flags)?.or(shared).ok_or(ImageError::Damaged)?;
                let bits = data.u8()?;
                let pixels = data.clone();
                blocks(data, |_| {})?;
                let (flags_for, delay, clear) = control.take().unwrap_or_default();
                found.push(Picture {
                    x: x.into(),
                    y: y.into(),
                    width: width.into(),
                    height: height.into(),
                    interlaced: flags & 0x40 != 0,
                    table,
                    bits,
                    blocks: pixels,
                    disposal: match flags_for >> 2 & 7 {
                        2 => Disposal::Clear,
                        3 => Disposal::Undo,
                        _ => Disposal::Keep,
                    },
                    clear: (flags_for & 1 != 0).then_some(clear),
                    delay,
                });
            }
            // Some programs write more ends of data than there should be.
            0 => {}
            _ => return Err(ImageError::Damaged),
        }
    }
    if found.is_empty() {
        return Err(ImageError::Damaged);
    }
    if found.len() > MAX_FRAMES {
        return Err(ImageError::TooLong);
    }
    Ok(found)
}

impl Picture<'_> {
    /// The numbers of its pixels, in the order of the file.
    fn numbers(&self) -> Result<Vec<u8>> {
        if !(1..=8).contains(&self.bits) {
            return Err(ImageError::Damaged);
        }
        let mut packed = Vec::new();
        blocks(&mut self.blocks.clone(), |block| packed.extend(block))?;
        let mut numbers = vec![0; self.width * self.height];
        let mut decoder = Decoder::new(BitOrder::Lsb, self.bits);
        let (mut read, mut written) = (0, 0);
        while written < numbers.len() {
            let result = decoder.decode_bytes(&packed[read..], &mut numbers[written..]);
            read += result.consumed_in;
            written += result.consumed_out;
            let done = !matches!(result.status, Ok(LzwStatus::Ok));
            if written < numbers.len() && (done || result.consumed_in + result.consumed_out == 0) {
                return Err(ImageError::Damaged);
            }
        }
        Ok(numbers)
    }

    /// Where the rows go, in the order of the file.
    fn rows(&self) -> Vec<usize> {
        if !self.interlaced {
            return (0..self.height).collect();
        }
        let passes = [(0, 8), (4, 8), (2, 4), (1, 2)];
        passes.into_iter().flat_map(|(start, step)| (start..self.height).step_by(step)).collect()
    }

    fn color(&self, number: u8) -> Color {
        let start = usize::from(number) * 3;
        // Numbers without a color are black.
        self.table.get(start..start + 3).map_or([0, 0, 0, 255], |c| [c[0], c[1], c[2], 255])
    }
}

/// What a viewer has on screen.
struct Screen {
    width: usize,
    height: usize,
    pixels: Vec<Pixel>,
}

impl Screen {
    /// The positions of the part of a row that is on screen.
    fn row(&self, picture: &Picture<'_>, y: usize) -> std::ops::Range<usize> {
        let y = picture.y + y;
        let end = (picture.x + picture.width).min(self.width);
        if y >= self.height || picture.x >= end { 0..0 } else { y * self.width + picture.x..y * self.width + end }
    }

    /// Returns whether anything has changed.
    fn draw(&mut self, picture: &Picture<'_>, numbers: &[u8], pixel: impl Fn(u8) -> Pixel) -> bool {
        let mut changed = false;
        for (row, y) in numbers.chunks_exact(picture.width.max(1)).zip(picture.rows()) {
            let range = self.row(picture, y);
            for (target, number) in self.pixels[range].iter_mut().zip(row) {
                if picture.clear != Some(*number) {
                    let pixel = pixel(*number);
                    changed |= *target != pixel;
                    *target = pixel;
                }
            }
        }
        changed
    }
}

pub(super) fn decode(bytes: &[u8], most: usize) -> Result<Sprite> {
    let mut data = Reader::new(bytes);
    data.take(6)?;
    let (width, height) = (data.u16()?, data.u16()?);
    let [flags, background, _] = data.array()?;
    let shared = table(&mut data, flags)?;
    let pictures = pictures(&mut data, shared, most)?;
    let (width, height) = checked(width.into(), height.into())?;
    let drawn = pictures.iter().map(|picture| picture.width as u64 * picture.height as u64);
    if let Some(large) = pictures.iter().find(|p| checked(p.width.max(1) as u32, p.height.max(1) as u32).is_err()) {
        return Err(ImageError::TooLarge { width: large.width as u32, height: large.height as u32 });
    }
    if drawn.sum::<u64>() > MAX_DRAWN {
        return Err(ImageError::TooLong);
    }

    // With the same table for all of them, their numbers can be kept.
    let first = &pictures[0];
    let same = pictures.iter().all(|picture| picture.table == first.table);
    // If the first one has no transparency, the background is not transparent
    // either, but has a color of its own.
    let behind = shared.filter(|_| first.clear.is_none());
    let behind = behind.and_then(|table| table.as_chunks().0.get(usize::from(background)));
    let same = same && (behind.is_none() || shared == Some(first.table));
    let empty = match behind {
        Some(_) if same => index_pixel(background),
        Some(&[r, g, b]) => [r, g, b, 255],
        None => TRANSPARENT,
    };
    let mut screen = Screen {
        width: width as usize,
        height: height as usize,
        pixels: vec![empty; width as usize * height as usize],
    };
    let area = u64::from(width) * u64::from(height);
    let mut frames: Vec<(Arc<Image>, Frame)> = Vec::new();
    let mut kept = 0;
    // Whether the screen is not what the last frame shows.
    let mut changed = true;
    for picture in &pictures {
        let numbers = picture.numbers()?;
        let mut before = Vec::new();
        if picture.disposal == Disposal::Undo {
            (0..picture.height).for_each(|y| before.extend(&screen.pixels[screen.row(picture, y)]));
        }
        changed |= if same {
            screen.draw(picture, &numbers, index_pixel)
        } else {
            screen.draw(picture, &numbers, |number| picture.color(number))
        };
        let image = match frames.last() {
            Some((last, _)) if !changed => Arc::clone(last),
            _ => {
                kept += area;
                if kept > MAX_PIXELS {
                    return Err(ImageError::TooLong);
                }
                Arc::new(Image::from_pixels(width, height, screen.pixels.clone()))
            }
        };
        let duration_ms = match picture.delay {
            // It is up to the viewer.
            0 => Frame::default().duration_ms,
            delay => delay.saturating_mul(10),
        };
        frames.push((image, Frame { duration_ms }));

        changed = false;
        if picture.disposal != Disposal::Keep {
            let mut before = before.into_iter();
            for y in 0..picture.height {
                for position in screen.row(picture, y) {
                    let pixel = before.next().unwrap_or(empty);
                    changed |= screen.pixels[position] != pixel;
                    screen.pixels[position] = pixel;
                }
            }
        }
    }

    let table = |picture: &Picture<'_>| -> Vec<Color> {
        picture.table.as_chunks().0.iter().map(|&[r, g, b]| [r, g, b, 255]).collect()
    };
    if same {
        return Ok(indexed_sprite(frames, table(first), first.clear));
    }
    let shares = shared.is_some_and(|shared| shared == first.table);
    let start = if shares { table(first) } else { Vec::new() };
    let clear = first.clear.filter(|clear| usize::from(*clear) < start.len());
    Ok(with_palette(frames, start, clear))
}

/// Makes an indexed sprite out of images with colors, as long as there are few
/// enough. The palette begins with `start` if everything fits.
fn with_palette(mut frames: Vec<(Arc<Image>, Frame)>, start: Vec<Color>, clear: Option<u8>) -> Sprite {
    let mut seen = HashSet::new();
    let mut used = Vec::new();
    for (image, _) in &frames {
        // What was next to it most likely looks the same.
        for run in image.pixels().chunk_by(|a, b| a == b) {
            if run[0][3] != 0 && seen.insert(run[0]) {
                used.push(run[0]);
                if used.len() > MAX_INDEXED {
                    return animated_sprite(frames);
                }
            }
        }
    }
    let palette = |start: Vec<Color>, clear: Option<u8>| {
        let mut numbers: HashMap<Color, usize> = HashMap::new();
        for (index, color) in start.iter().enumerate() {
            if clear.map(usize::from) != Some(index) {
                numbers.entry(*color).or_insert(index);
            }
        }
        let mut palette = start;
        for color in &used {
            numbers.entry(*color).or_insert_with(|| {
                palette.push(*color);
                palette.len() - 1
            });
        }
        (palette, numbers, clear)
    };
    let mut all = palette(start, clear);
    if all.0.len() > MAX_INDEXED {
        all = palette(Vec::new(), None);
    }
    let (palette, numbers, clear) = all;
    let pixel = |color: Pixel| if color[3] == 0 { TRANSPARENT } else { index_pixel(numbers[&color] as u8) };
    map_frames(&mut frames, pixel);
    indexed_sprite(frames, palette, clear)
}
