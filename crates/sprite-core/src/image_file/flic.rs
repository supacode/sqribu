//! FLI and FLC, the animations of Autodesk Animator. All frames show for the same
//! time, have up to 256 colors, and say what has changed since the one before.

use std::{
    collections::{HashMap, HashSet},
    sync::Arc,
};

use super::{
    ImageError, MAX_PIXELS, Result, animated_sprite, checked, gif::with_palette, indexed_sprite, reader::Reader,
    writing::{Animated, in_front},
};
use crate::{
    Color, Frame, Image, MAX_FRAMES, MAX_INDEXED, Sprite, color_mode::index_pixel, gif::Table, palette_change::reduced,
};

const HEADER: usize = 128;
const FLI: u16 = 0xAF11;
const FLC: u16 = 0xAF12;
const FRAME: u16 = 0xF1FA;
const FRAME_HEADER: usize = 16;

// The parts of a frame.
const COLORS: u16 = 4;
const WORDS: u16 = 7;
/// With 6 bits for each channel.
const OLD_COLORS: u16 = 11;
const LINES: u16 = 12;
const BLACK: u16 = 13;
const RUNS: u16 = 15;
const PLAIN: u16 = 16;

type Rgb = [u8; 3];

/// Longest runs of the same number, or of different ones.
const LONGEST: usize = 127;

/// What is on screen.
struct Screen {
    width: usize,
    numbers: Vec<u8>,
    palette: Vec<Rgb>,
}

impl Screen {
    fn line(&mut self, y: usize) -> Result<&mut [u8]> {
        self.numbers.chunks_exact_mut(self.width).nth(y).ok_or(ImageError::Damaged)
    }

    fn part(&mut self, kind: u16, data: &mut Reader<'_>) -> Result<()> {
        match kind {
            COLORS => self.colors(data, 8),
            OLD_COLORS => self.colors(data, 6),
            WORDS => self.words(data),
            LINES => self.lines(data),
            BLACK => {
                self.numbers.fill(0);
                Ok(())
            }
            RUNS => self.runs(data),
            PLAIN => {
                let count = self.numbers.len();
                self.numbers.copy_from_slice(data.take(count)?);
                Ok(())
            }
            // Small pictures for lists of files, and what nobody knows.
            _ => Ok(()),
        }
    }

    fn colors(&mut self, data: &mut Reader<'_>, bits: u8) -> Result<()> {
        let mut index = 0;
        for _ in 0..data.u16()? {
            index += usize::from(data.u8()?);
            let count = match data.u8()? {
                0 => MAX_INDEXED,
                count => count.into(),
            };
            for _ in 0..count {
                let color: Rgb = data.array()?;
                let wide = |channel: u8| (u32::from(channel.min(63)) * 255 / 63) as u8;
                if index >= MAX_INDEXED {
                    return Err(ImageError::Damaged);
                }
                if self.palette.len() <= index {
                    self.palette.resize(index + 1, [0; 3]);
                }
                self.palette[index] = if bits == 6 { color.map(wide) } else { color };
                index += 1;
            }
        }
        Ok(())
    }

    /// Lines with runs of single numbers.
    fn lines(&mut self, data: &mut Reader<'_>) -> Result<()> {
        let first = usize::from(data.u16()?);
        for y in first..first + usize::from(data.u16()?) {
            let packets = data.u8()?;
            let line = self.line(y)?;
            let mut x = 0;
            for _ in 0..packets {
                x += usize::from(data.u8()?);
                let count = data.u8()? as i8;
                let target = line.get_mut(x..x + usize::from(count.unsigned_abs())).ok_or(ImageError::Damaged)?;
                if count < 0 {
                    target.fill(data.u8()?);
                } else {
                    target.copy_from_slice(data.take(target.len())?);
                }
                x += target.len();
            }
        }
        Ok(())
    }

    /// Lines with runs of two numbers each.
    fn words(&mut self, data: &mut Reader<'_>) -> Result<()> {
        let mut y = 0;
        for _ in 0..data.u16()? {
            let packets = loop {
                let word = data.u16()?;
                match word >> 14 {
                    0b11 => y += usize::from(word.wrapping_neg()),
                    // The last pixel, if the width is not even.
                    0b10 => *self.line(y)?.last_mut().ok_or(ImageError::Damaged)? = word as u8,
                    _ => break word,
                }
            };
            // There may be nothing in a line but its last pixel.
            let line = if packets > 0 { self.line(y)? } else { &mut [] };
            let mut x = 0;
            for _ in 0..packets {
                x += usize::from(data.u8()?);
                let count = data.u8()? as i8;
                let target = line.get_mut(x..x + 2 * usize::from(count.unsigned_abs())).ok_or(ImageError::Damaged)?;
                if count < 0 {
                    let pair: [u8; 2] = data.array()?;
                    target.as_chunks_mut().0.fill(pair);
                } else {
                    target.copy_from_slice(data.take(target.len())?);
                }
                x += target.len();
            }
            y += 1;
        }
        Ok(())
    }

    /// The whole picture.
    fn runs(&mut self, data: &mut Reader<'_>) -> Result<()> {
        for line in self.numbers.chunks_exact_mut(self.width) {
            // How many runs there are, which is wrong in wide pictures.
            data.u8()?;
            let mut x = 0;
            while x < line.len() {
                let count = data.u8()? as i8;
                if count == 0 {
                    return Err(ImageError::Damaged);
                }
                let target = line.get_mut(x..x + usize::from(count.unsigned_abs())).ok_or(ImageError::Damaged)?;
                if count > 0 {
                    target.fill(data.u8()?);
                } else {
                    target.copy_from_slice(data.take(target.len())?);
                }
                x += target.len();
            }
        }
        Ok(())
    }

    fn colored(&self) -> Vec<Color> {
        let color = |number: &u8| self.palette.get(usize::from(*number)).map_or([0, 0, 0, 255], |c| [c[0], c[1], c[2], 255]);
        self.numbers.iter().map(color).collect()
    }
}

/// Reads up to `most` different frames.
pub(super) fn decode(bytes: &[u8], most: usize) -> Result<Sprite> {
    let mut data = Reader::new(bytes);
    let mut header = Reader::new(data.take(HEADER)?);
    header.u32()?;
    let kind = header.u16()?;
    let count = header.u16()?;
    let (width, height) = checked(header.u16()?.into(), header.u16()?.into())?;
    // Some programs leave it out.
    if !matches!(header.u16()?, 0 | 8) {
        return Err(ImageError::Unsupported(t!("core.image_file.flic.more_than_8_bits_per_pixel")));
    }
    header.u16()?;
    let duration = match header.u32()? {
        0 => Frame::default().duration_ms,
        // The older kind counts how often the screen of a PC was drawn.
        speed if kind == FLI => ((speed & 0xFFFF) * 1000 / 70).clamp(1, u16::MAX.into()) as u16,
        speed => speed.min(u16::MAX.into()) as u16,
    };

    let area = width as usize * height as usize;
    let mut screen = Screen { width: width as usize, numbers: vec![0; area], palette: Vec::new() };
    let mut shown: Option<Screen> = None;
    // Numbers at first, and colors once the palette has changed.
    let mut frames: Vec<(Arc<Image>, Frame)> = Vec::new();
    let mut is_colored = false;
    let mut kept = 0;
    let mut read = 0;
    while read < count {
        let size = data.u32()? as usize;
        let kind = data.u16()?;
        let mut frame = Reader::new(data.take(size.checked_sub(6).ok_or(ImageError::Damaged)?)?);
        // There may be other things between the frames.
        if kind != FRAME {
            continue;
        }
        read += 1;
        let parts = frame.u16()?;
        frame.take(8)?;
        for _ in 0..parts {
            let size = frame.u32()? as usize;
            let kind = frame.u16()?;
            // Some programs count the size of the last one wrong.
            let rest = frame.rest().len();
            let part = frame.take(size.checked_sub(6).ok_or(ImageError::Damaged)?.min(rest))?;
            screen.part(kind, &mut Reader::new(part))?;
        }
        let same_colors = shown.as_ref().is_none_or(|shown| shown.palette == screen.palette);
        let same = same_colors && shown.as_ref().is_some_and(|shown| shown.numbers == screen.numbers);
        if let Some((image, last)) = frames.last_mut().filter(|_| same) {
            // It just stays for longer.
            match last.duration_ms.checked_add(duration) {
                Some(sum) => last.duration_ms = sum,
                None => {
                    let image = Arc::clone(image);
                    frames.push((image, Frame { duration_ms: duration, ..Frame::default() }));
                }
            }
            continue;
        }
        if frames.len() == most {
            break;
        }
        kept += area as u64;
        if kept > MAX_PIXELS {
            return Err(ImageError::TooLong);
        }
        if !same_colors && !is_colored {
            is_colored = true;
            let palette = shown.as_ref().map(|shown| shown.palette.clone()).unwrap_or_default();
            super::map_frames(&mut frames, |pixel| {
                palette.get(usize::from(pixel[0])).map_or([0, 0, 0, 255], |c| [c[0], c[1], c[2], 255])
            });
        }
        let pixels = if is_colored { screen.colored() } else { screen.numbers.iter().map(|number| index_pixel(*number)).collect() };
        frames.push((Arc::new(Image::from_pixels(width, height, pixels)), Frame { duration_ms: duration, ..Frame::default() }));
        shown = Some(Screen { width: screen.width, numbers: screen.numbers.clone(), palette: screen.palette.clone() });
    }
    if frames.is_empty() {
        return Err(ImageError::Damaged);
    }
    if frames.len() > MAX_FRAMES {
        return Err(ImageError::TooLong);
    }
    let palette = screen.palette.iter().map(|&[r, g, b]| [r, g, b, 255]).collect();
    Ok(match is_colored {
        true => with_palette(frames, Vec::new(), None),
        false if screen.palette.is_empty() => animated_sprite(frames),
        false => indexed_sprite(frames, palette, None),
    })
}

/// The colors of an animation: one palette for all frames, if they fit in there.
fn shared_palette(animated: &Animated<'_>) -> Option<Vec<Color>> {
    let mut seen = HashSet::new();
    let mut colors = Vec::new();
    for (image, _) in animated.frames(0.0..0.25) {
        for run in image.pixels().chunk_by(|a, b| a == b) {
            let color = in_front(run[0], animated.options.background);
            if seen.insert(color) {
                colors.push(color);
                if colors.len() > MAX_INDEXED {
                    return None;
                }
            }
        }
    }
    // The palette of indexed artwork stays in order.
    if let Some(palette) = animated.palette() {
        let palette: Vec<Color> = palette.iter().map(|color| in_front(*color, animated.options.background)).collect();
        if colors.iter().all(|color| palette.contains(color)) {
            return Some(palette);
        }
    }
    Some(colors)
}

fn palette_for(image: &Image) -> Vec<Color> {
    let mut counts: HashMap<Color, usize> = HashMap::new();
    let mut drawn: Vec<(Color, u64)> = Vec::new();
    for color in image.pixels() {
        let index = *counts.entry(*color).or_insert_with(|| {
            drawn.push((*color, 0));
            drawn.len() - 1
        });
        drawn[index].1 += 1;
    }
    reduced(drawn, MAX_INDEXED)
}

fn put_part(out: &mut Vec<u8>, kind: u16, content: &[u8]) {
    // Everything starts at an even position.
    let length = content.len().next_multiple_of(2);
    out.extend((length as u32 + 6).to_le_bytes());
    out.extend(kind.to_le_bytes());
    out.extend(content);
    out.resize(out.len() + length - content.len(), 0);
}

fn colors_part(palette: &[Color]) -> Vec<u8> {
    // One packet that starts at the first. 0 stands for all 256.
    let mut out = vec![1, 0, 0, palette.len() as u8];
    out.extend(palette.iter().flat_map(|[r, g, b, _]| [r, g, b]));
    out
}

/// Splits numbers into those that repeat for a while, and all others.
fn pieces(numbers: &[u8]) -> Vec<(bool, &[u8])> {
    let mut found = Vec::new();
    let mut start = 0;
    let mut at = 0;
    for run in numbers.chunk_by(|a, b| a == b) {
        if run.len() > 3 {
            found.extend(numbers[start..at].chunks(LONGEST).map(|part| (false, part)));
            found.extend(run.chunks(LONGEST).map(|part| (true, part)));
            start = at + run.len();
        }
        at += run.len();
    }
    found.extend(numbers[start..].chunks(LONGEST).map(|part| (false, part)));
    found
}

/// The whole picture.
fn runs_part(numbers: &[u8], width: usize) -> Vec<u8> {
    let mut out = Vec::new();
    for line in numbers.chunks_exact(width) {
        let pieces = pieces(line);
        out.push(u8::try_from(pieces.len()).unwrap_or(0));
        for (repeats, part) in pieces {
            let count = part.len() as i8;
            out.push(if repeats { count } else { -count } as u8);
            out.extend(if repeats { &part[..1] } else { part });
        }
    }
    out
}

/// What has changed since the picture before. `None` if there is too much in a
/// line.
fn lines_part(before: &[u8], numbers: &[u8], width: usize) -> Option<Vec<u8>> {
    let lines: Vec<_> = std::iter::zip(before.chunks_exact(width), numbers.chunks_exact(width)).collect();
    let first = lines.iter().position(|(a, b)| a != b)?;
    let last = lines.iter().rposition(|(a, b)| a != b)?;
    let mut out = Vec::new();
    out.extend((first as u16).to_le_bytes());
    out.extend((last as u16 + 1 - first as u16).to_le_bytes());
    for (before, line) in &lines[first..=last] {
        let mut packets = Vec::new();
        let mut count = 0_usize;
        // Where the last packet has ended.
        let mut end = 0;
        let mut x = 0;
        while x < width {
            if before[x] == line[x] {
                x += 1;
                continue;
            }
            // A few that are the same are not worth another packet.
            let mut stop = x + 1;
            let mut look = stop;
            while look < width && look - stop < 4 {
                look += 1;
                if before[look - 1] != line[look - 1] {
                    stop = look;
                }
            }
            for (repeats, part) in pieces(&line[x..stop]) {
                while x - end > 255 {
                    packets.extend([255, 0]);
                    end += 255;
                    count += 1;
                }
                let length = part.len() as i8;
                packets.extend([(x - end) as u8, if repeats { -length } else { length } as u8]);
                packets.extend(if repeats { &part[..1] } else { part });
                count += 1;
                x += part.len();
                end = x;
            }
        }
        out.push(u8::try_from(count).ok()?);
        out.extend(packets);
    }
    Some(out)
}

/// How long every frame of the file shows, and how many of them stand for each
/// frame of the sprite.
fn timing(durations: &[u16]) -> Result<(u32, Vec<u16>)> {
    let divisor = |mut a: u64, mut b: u64| {
        while b != 0 {
            (a, b) = (b, a % b);
        }
        a
    };
    let total: u64 = durations.iter().map(|duration| u64::from(*duration)).sum();
    let exact = durations.iter().fold(0, |all, duration| divisor(all, (*duration).into())).max(1);
    // There is no room for more frames than that. A few may need to be longer.
    let speed = exact.max(total.div_ceil(60_000));
    let (mut wanted, mut written) = (0, 0);
    let counts: Vec<u16> = durations.iter().map(|duration| {
        wanted += u64::from(*duration);
        let count = ((wanted + speed / 2) / speed).saturating_sub(written).max(1);
        written += count;
        count as u16
    }).collect();
    if written > u64::from(u16::MAX) {
        return Err(ImageError::Other(t!("core.image_file.flic.the_animation_has_too_many_frames_for").into()));
    }
    Ok((speed as u32, counts))
}

pub(super) fn encode(animated: &Animated<'_>) -> Result<Vec<u8>> {
    let (width, height) = animated.size;
    let (speed, counts) = timing(&animated.durations())?;
    let total: u16 = counts.iter().sum();
    let mut out = vec![0; 4];
    // The last ones are the depth, and that the file is complete.
    for number in [FLC, total, width as u16, height as u16, 8, 3] {
        out.extend(number.to_le_bytes());
    }
    out.extend(speed.to_le_bytes());
    out.resize(38, 0);
    // The shape of a pixel.
    out.extend([1, 0, 1, 0]);
    out.resize(HEADER, 0);

    let shared = shared_palette(animated);
    let is_shared = shared.is_some();
    let mut table = shared.map(|colors| Table::new(colors, None));
    let mut before: Option<(Vec<u8>, Vec<Color>)> = None;
    let mut second = None;
    // The first one comes again at the end, for players that start over.
    let again = animated.frames(1.0..1.0).take(1).map(|(image, _)| (image, 1));
    let frames = animated.frames(0.25..1.0).map(|(image, _)| image).zip(counts);
    for (image, count) in frames.chain(again) {
        let image = image.on_background(animated.options.background);
        if !is_shared {
            table = Some(Table::new(palette_for(&image), None));
        }
        let Some(table) = &mut table else { continue };
        let numbers: Vec<u8> = image.pixels().iter().map(|color| table.number(*color)).collect();
        let mut parts = Vec::new();
        if before.as_ref().is_none_or(|(_, palette)| palette != table.colors()) {
            parts.push((COLORS, colors_part(table.colors())));
        }
        let old = before.as_ref().map(|(numbers, _)| numbers);
        if old != Some(&numbers) {
            let changes = old.and_then(|old| lines_part(old, &numbers, width as usize));
            let changes = changes.map(|changes| (LINES, changes));
            let whole = [(RUNS, runs_part(&numbers, width as usize)), (PLAIN, numbers.clone())];
            parts.extend(changes.into_iter().chain(whole).min_by_key(|(_, content)| content.len()));
        }
        for repeat in 0..count {
            let parts: &[(u16, Vec<u8>)] = if repeat == 0 { &parts } else { &[] };
            let mut content = Vec::new();
            parts.iter().for_each(|(kind, part)| put_part(&mut content, *kind, part));
            out.extend(((content.len() + FRAME_HEADER) as u32).to_le_bytes());
            out.extend(FRAME.to_le_bytes());
            out.extend((parts.len() as u16).to_le_bytes());
            out.extend([0; 8]);
            out.extend(content);
            second.get_or_insert(out.len() as u32);
        }
        before = Some((numbers, table.colors().to_vec()));
    }
    // Where the first two frames are.
    out[80..84].copy_from_slice(&(HEADER as u32).to_le_bytes());
    out[84..88].copy_from_slice(&second.unwrap_or(0).to_le_bytes());
    let size = u32::try_from(out.len()).map_err(|_| ImageError::Other(t!("core.image_file.flic.the_animation_gets_too_large_for_an").into()))?;
    out[..4].copy_from_slice(&size.to_le_bytes());
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn screen(width: usize, height: usize) -> Screen {
        Screen { width, numbers: vec![0; width * height], palette: Vec::new() }
    }

    #[test]
    fn parts_of_other_programs() {
        let mut shown = screen(5, 3);
        // Goes down by one, sets the last pixel, then a pair, and two pairs.
        let words = [1, 0, 0xFF, 0xFF, 9, 0x80, 2, 0, 0, 1, 7, 8, 0, 0xFF, 5, 6];
        shown.part(WORDS, &mut Reader::new(&words)).unwrap();
        assert_eq!(shown.numbers, [0, 0, 0, 0, 0, 7, 8, 5, 6, 9, 0, 0, 0, 0, 0]);
        let lines = [0, 0, 1, 0, 2, 1, 2, 3, 4, 0, 0xFE, 6];
        shown.part(LINES, &mut Reader::new(&lines)).unwrap();
        assert_eq!(shown.numbers[..5], [0, 3, 4, 6, 6]);
        shown.part(OLD_COLORS, &mut Reader::new(&[1, 0, 2, 1, 63, 0, 32])).unwrap();
        assert_eq!(shown.palette, [[0; 3], [0; 3], [255, 0, 129]]);
        shown.part(BLACK, &mut Reader::new(&[])).unwrap();
        assert_eq!(shown.numbers, [0; 15]);
        // Nothing goes past the edges.
        assert!(shown.part(LINES, &mut Reader::new(&[2, 0, 2, 0, 0, 0])).is_err());
        assert!(shown.part(LINES, &mut Reader::new(&[0, 0, 1, 0, 1, 3, 0xFD, 1])).is_err());
        assert!(shown.part(WORDS, &mut Reader::new(&[1, 0, 0xF0, 0xFF, 1, 0, 0, 1, 1, 1])).is_err());
        assert!(shown.part(RUNS, &mut Reader::new(&[1, 6, 1])).is_err());
        assert!(shown.part(RUNS, &mut Reader::new(&[1, 0, 1, 0, 1])).is_err());
    }

    #[test]
    fn changes_find_their_way_back() {
        // Patterns with runs, single ones and long gaps.
        let picture = |seed: usize| -> Vec<u8> {
            (0..700 * 4).map(|i| if i / 90 % 7 == seed { (i % 5 * seed) as u8 } else { (i / 300) as u8 }).collect()
        };
        for (a, b) in [(1, 2), (2, 3), (3, 1), (0, 6)] {
            let (before, after) = (picture(a), picture(b));
            let mut shown = screen(700, 4);
            shown.numbers = before.clone();
            shown.part(LINES, &mut Reader::new(&lines_part(&before, &after, 700).unwrap())).unwrap();
            assert_eq!(shown.numbers, after);
            shown.part(RUNS, &mut Reader::new(&runs_part(&before, 700))).unwrap();
            assert_eq!(shown.numbers, before);
        }
        let same = picture(1);
        assert!(lines_part(&same, &same, 700).is_none());
    }

    #[test]
    fn durations_become_a_number_of_frames() {
        assert_eq!(timing(&[100, 100]).unwrap(), (100, vec![1, 1]));
        assert_eq!(timing(&[40, 100, 60]).unwrap(), (20, vec![2, 5, 3]));
        assert_eq!(timing(&[1, 3]).unwrap(), (1, vec![1, 3]));
        // Too many frames of a millisecond each.
        let (speed, counts) = timing(&[65_535, 65_534, 1]).unwrap();
        assert_eq!((speed, &counts), (3, &vec![21_845, 21_845, 1]));
        assert!(timing(&vec![1; 70_000]).is_err());
    }
}
