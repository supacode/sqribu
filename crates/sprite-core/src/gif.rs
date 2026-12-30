//! Writing animated GIFs. Each picture only holds what changed since the one
//! before, as long as nothing has to become transparent again.

use std::{
    collections::{HashMap, HashSet},
    error::Error,
    fmt,
};

use weezl::{BitOrder, encode::Encoder};

use crate::{
    BlendMode, Color, ColorMode, Image, MAX_INDEXED, PixelShape, Region, Sprite, TRANSPARENT, blend::blend,
    palette_change::reduced, progress::counted,
};

/// Colours that are less opaque than this are left out, unless there is a
/// background.
const OPAQUE_FROM: u8 = 128;
/// In hundredths of a second. Viewers slow down anything faster.
const SHORTEST: u64 = 2;
const LONGEST: u64 = u16::MAX as u64;
/// How much of the time it takes to look for the colors.
const LOOKING: f32 = 0.25;
/// Most pixels of a picture.
const MAX_PIXELS: u64 = 1 << 28;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GifOptions {
    /// Whether it starts over at the end, for ever.
    pub loops: bool,
    /// How many pixels wide and high each pixel becomes.
    pub scale: u32,
    /// What the enlarged pixels look like. A GIF itself has square ones.
    pub shape: PixelShape,
    /// What goes behind the artwork. Pixels of a GIF are either opaque or fully
    /// transparent, so without one, faint colours are lost.
    pub background: Option<Color>,
    /// Whether viewers can show a coarse picture while the file is still coming in.
    /// It gets somewhat larger.
    pub interlaced: bool,
}

impl Default for GifOptions {
    fn default() -> Self {
        Self {
            loops: true,
            scale: 1,
            shape: PixelShape::Square,
            background: None,
            interlaced: false,
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum GifError {
    TooLarge { width: u64, height: u64 },
    NoFrames,
}

impl fmt::Display for GifError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::TooLarge { width, height } => {
                write!(f, "{}", t!("core.gif.width_height_is_too_large_for_a", width = width, height = height))
            }
            Self::NoFrames => write!(f, "{}", t!("core.gif.there_are_no_frames_to_write")),
        }
    }
}

impl Error for GifError {}

/// Writes the given frames in that order.
pub fn encode_gif(
    sprite: &Sprite,
    frames: &[usize],
    options: &GifOptions,
) -> Result<Vec<u8>, GifError> {
    let scale = options.scale.max(1);
    let scaled = |side: u32, pixel: u32| u64::from(side) * u64::from(scale) * u64::from(pixel);
    let shape = options.shape.size();
    let (width, height) = (scaled(sprite.width, shape.0), scaled(sprite.height, shape.1));
    if width.max(height) > u64::from(u16::MAX) || width * height > MAX_PIXELS {
        return Err(GifError::TooLarge { width, height });
    }
    if frames.is_empty() {
        return Err(GifError::NoFrames);
    }
    // Its colors are always taken for sRGB.
    let background = options.background.map(|color| sprite.color_in_srgb(color));
    let sprite = &*sprite.in_srgb();
    let table = shared_table(sprite, frames, background);
    let mut writer = Writer {
        out: b"GIF89a".to_vec(),
        width: sprite.width,
        scale: (scale * shape.0, scale * shape.1),
        shown: vec![TRANSPARENT; sprite.width as usize * sprite.height as usize],
        table,
        interlaced: options.interlaced,
    };
    writer.header(width as u16, height as u16, options.loops);

    let render = |frame: &usize| {
        let duration = u64::from(sprite.frames[*frame].duration_ms);
        (render(sprite, *frame, background), duration)
    };
    let mut rendered = counted(frames.iter(), LOOKING..1.0).map(render);
    let mut waiting = rendered.next();
    let mut clock = Clock::default();
    let mut first = true;
    while let Some((picture, mut duration)) = waiting {
        waiting = rendered.next();
        // Frames that look the same become one that shows for longer.
        while let Some((next, more)) = &waiting
            && *next == picture
            && duration + more <= LONGEST * 10
        {
            duration += more;
            waiting = rendered.next();
        }
        let next = waiting.as_ref().map(|(next, _)| next.as_slice());
        writer.picture(picture, next, clock.delay(duration), first);
        first = false;
    }
    writer.out.push(0x3B);
    Ok(writer.out)
}

/// What a frame looks like in a GIF, before it gets enlarged.
pub fn gif_frame(sprite: &Sprite, frame: usize, background: Option<Color>) -> Image {
    Image::from_pixels(sprite.width, sprite.height, render(sprite, frame, background))
}

/// A frame in opaque and fully transparent colours only.
fn render(sprite: &Sprite, frame: usize, background: Option<Color>) -> Vec<Color> {
    let image = sprite.flatten(frame);
    let solid = |color: &Color| match background {
        Some([r, g, b, _]) => blend([r, g, b, 255], *color, 255, BlendMode::Normal),
        None if color[3] < OPAQUE_FROM => TRANSPARENT,
        None => [color[0], color[1], color[2], 255],
    };
    image.pixels().iter().map(solid).collect()
}

/// Turns milliseconds into hundredths of a second without adding up errors.
#[derive(Default)]
struct Clock {
    /// Where it should be, in milliseconds.
    wanted: u64,
    /// Where it is, in hundredths of a second.
    written: u64,
}

impl Clock {
    fn delay(&mut self, duration: u64) -> u16 {
        self.wanted += duration;
        let delay = (self.wanted + 5) / 10;
        let delay = delay.saturating_sub(self.written).clamp(SHORTEST, LONGEST);
        self.written += delay;
        delay as u16
    }
}

/// The colours that numbers in a picture stand for.
pub(crate) struct Table {
    colors: Vec<Color>,
    /// The number that leaves a pixel as it is.
    clear: Option<u8>,
    numbers: HashMap<Color, u8>,
}

impl Table {
    pub(crate) fn new(colors: Vec<Color>, clear: Option<u8>) -> Self {
        let mut numbers = HashMap::new();
        for (index, color) in colors.iter().enumerate() {
            if clear != Some(index as u8) {
                numbers.entry(*color).or_insert(index as u8);
            }
        }
        Self {
            colors,
            clear,
            numbers,
        }
    }

    /// With room for pixels that stay as they are, if there is any.
    fn with_clear(mut colors: Vec<Color>) -> Self {
        let clear = (colors.len() < MAX_INDEXED).then(|| {
            colors.insert(0, TRANSPARENT);
            0
        });
        Self::new(colors, clear)
    }

    pub(crate) fn colors(&self) -> &[Color] {
        &self.colors
    }

    /// The number of a colour, or of the one closest to it.
    pub(crate) fn number(&mut self, color: Color) -> u8 {
        if let Some(number) = self.numbers.get(&color) {
            return *number;
        }
        let distance = |other: &Color| -> u32 {
            let channels = color.iter().zip(other).take(3);
            channels.map(|(a, b)| u32::from(a.abs_diff(*b)).pow(2)).sum()
        };
        let clear = self.clear.map(usize::from);
        let others = self.colors.iter().enumerate().filter(|(i, _)| Some(*i) != clear);
        let closest = others.min_by_key(|(_, other)| distance(other));
        let number = closest.map_or(0, |(index, _)| index as u8);
        self.numbers.insert(color, number);
        number
    }

    /// How many bits it takes to write a number.
    fn bits(&self) -> u8 {
        (1..8).find(|bits| self.colors.len() <= 1 << bits).unwrap_or(8)
    }

    fn write(&self, out: &mut Vec<u8>) {
        let entries = 1 << self.bits();
        let colors = self.colors.iter().copied();
        for [r, g, b, _] in colors.chain(std::iter::repeat([0; 4])).take(entries) {
            out.extend([r, g, b]);
        }
    }
}

/// One table for all pictures, if they do not have too many colours.
fn shared_table(sprite: &Sprite, frames: &[usize], background: Option<Color>) -> Option<Table> {
    let mut seen = HashSet::new();
    let mut colors = Vec::new();
    let mut see_through = false;
    let mut frames_seen = HashSet::new();
    for frame in counted(frames.iter(), 0.0..LOOKING).filter(|frame| frames_seen.insert(**frame)) {
        let picture = render(sprite, *frame, background);
        for run in picture.chunk_by(|a, b| a == b) {
            if run[0][3] == 0 {
                see_through = true;
            } else if seen.insert(run[0]) {
                colors.push(run[0]);
            }
            if colors.len() + usize::from(see_through) > MAX_INDEXED {
                return None;
            }
        }
    }
    // The palette of indexed artwork stays in order.
    let palette = sprite.palette_of(frames[0]);
    if let ColorMode::Indexed { transparent } = sprite.color_mode
        && frames.iter().all(|frame| sprite.palette_of(*frame) == palette)
    {
        let others = palette.iter().enumerate().filter(|(index, _)| *index != usize::from(transparent));
        let mut known: HashSet<Color> = others.map(|(_, color)| *color).collect();
        if seen.is_subset(&known) {
            return Some(Table::new(palette.to_vec(), Some(transparent)));
        }
        // A background can also have the entry that means transparent.
        known.extend(palette.get(usize::from(transparent)));
        if !see_through && seen.is_subset(&known) {
            return Some(Table::new(palette.to_vec(), None));
        }
    }
    Some(Table::with_clear(colors))
}

/// What a viewer does with a picture once its time is over.
#[derive(Clone, Copy)]
enum Disposal {
    Keep = 1,
    Clear = 2,
}

struct Writer {
    out: Vec<u8>,
    /// Of the sprite.
    width: u32,
    /// Across and down.
    scale: (u32, u32),
    /// What a viewer has on screen by now.
    shown: Vec<Color>,
    /// For all pictures. Otherwise each has its own.
    table: Option<Table>,
    interlaced: bool,
}

impl Writer {
    fn number(&mut self, number: u16) {
        self.out.extend(number.to_le_bytes());
    }

    fn header(&mut self, width: u16, height: u16, loops: bool) {
        self.number(width);
        self.number(height);
        let flags = self.table.as_ref().map_or(0, |table| 0x80 | (table.bits() - 1));
        let clear = self.table.as_ref().and_then(|table| table.clear);
        // Eight bits per channel; square pixels.
        self.out.extend([0x70 | flags, clear.unwrap_or(0), 0]);
        if let Some(table) = &self.table {
            table.write(&mut self.out);
        }
        if loops {
            self.out.extend(b"\x21\xFF\x0BNETSCAPE2.0\x03\x01\0\0\0");
        }
    }

    fn picture(&mut self, picture: Vec<Color>, next: Option<&[Color]>, delay: u16, first: bool) {
        let height = picture.len() as u32 / self.width;
        let mut region = self.region(|i| picture[i] != self.shown[i]);
        // The only way to get rid of a pixel is to clear the area once this
        // picture is over.
        let cleared = next.and_then(|next| self.region(|i| picture[i][3] != 0 && next[i][3] == 0));
        let disposal = if cleared.is_some() { Disposal::Clear } else { Disposal::Keep };
        region = match (region, cleared) {
            (Some(a), Some(b)) => Some(a.union(b)),
            (a, b) => a.or(b),
        };
        let whole = Region {
            x: 0,
            y: 0,
            width: self.width,
            height,
        };
        let region = match region {
            // Some viewers expect the first one to cover everything.
            _ if first => whole,
            Some(region) => region,
            None => Region { width: 1, height: 1, ..whole },
        };

        let positions: Vec<usize> = (region.y..region.y + region.height)
            .flat_map(|y| (region.x..region.x + region.width).map(move |x| (x, y)))
            .map(|(x, y)| y as usize * self.width as usize + x as usize)
            .collect();
        let same: Vec<bool> = positions.iter().map(|i| picture[*i] == self.shown[*i]).collect();
        let colors: Vec<Color> = positions.iter().map(|i| picture[*i]).collect();

        let mut own = None;
        let shares = self.table.is_some();
        let table = match &mut self.table {
            Some(table) => table,
            None => own.insert(table_for(&colors, &same)),
        };
        let clear = table.clear;
        let mut numbers = |skip: bool| -> Vec<u8> {
            let pixels = colors.iter().zip(&same);
            let number = |(color, same): (&Color, &bool)| match clear {
                Some(clear) if color[3] == 0 || (skip && *same) => clear,
                _ => table.number(*color),
            };
            pixels.map(number).collect()
        };
        let skipping = numbers(true);
        // Repeating what is there already may make for simpler patterns.
        let repeating = shares.then(|| numbers(false));
        let bits = own.as_ref().or(self.table.as_ref()).map_or(8, Table::bits).max(2);
        let packed = |numbers: &[u8]| compress(numbers, region.width, self.scale, self.interlaced, bits);
        let mut data = packed(&skipping);
        if let Some(other) = repeating.filter(|other| *other != skipping) {
            let other = packed(&other);
            if other.len() < data.len() {
                data = other;
            }
        }

        let flags = (disposal as u8) << 2 | u8::from(clear.is_some());
        self.out.extend([0x21, 0xF9, 4, flags]);
        self.number(delay);
        self.out.extend([clear.unwrap_or(0), 0, 0x2C]);
        let (across, down) = self.scale;
        for side in [region.x * across, region.y * down, region.width * across, region.height * down] {
            self.number(side as u16);
        }
        let order = if self.interlaced { 0x40 } else { 0 };
        match &own {
            Some(table) => {
                self.out.push(0x80 | order | (table.bits() - 1));
                table.write(&mut self.out);
            }
            None => self.out.push(order),
        }
        self.out.push(bits);
        for block in data.chunks(255) {
            self.out.push(block.len() as u8);
            self.out.extend(block);
        }
        self.out.push(0);

        self.shown = picture;
        if let Disposal::Clear = disposal {
            for position in positions {
                self.shown[position] = TRANSPARENT;
            }
        }
    }

    /// The smallest region with all pixels that something is true for.
    fn region(&self, is_in: impl Fn(usize) -> bool) -> Option<Region> {
        let width = self.width as usize;
        let mut found: Option<Region> = None;
        for y in 0..self.shown.len() / width {
            let mut row = y * width..(y + 1) * width;
            let Some(first) = row.clone().find(|i| is_in(*i)) else {
                continue;
            };
            let last = row.rfind(|i| is_in(*i)).unwrap_or(first);
            let row = Region {
                x: (first % width) as u32,
                y: y as u32,
                width: (last - first + 1) as u32,
                height: 1,
            };
            found = Some(found.map_or(row, |region| region.union(row)));
        }
        found
    }
}

/// A table for a single picture. `same` are pixels that can stay as they are.
fn table_for(colors: &[Color], same: &[bool]) -> Table {
    let mut counts: HashMap<Color, usize> = HashMap::new();
    let mut drawn: Vec<(Color, u64)> = Vec::new();
    let mut needs_clear = false;
    for (color, same) in colors.iter().zip(same) {
        if *same || color[3] == 0 {
            needs_clear = true;
            continue;
        }
        let index = *counts.entry(*color).or_insert_with(|| {
            drawn.push((*color, 0));
            drawn.len() - 1
        });
        drawn[index].1 += 1;
    }
    Table::with_clear(reduced(drawn, MAX_INDEXED - usize::from(needs_clear)))
}

/// Which rows come first in an interlaced picture: every eighth one, and then
/// those halfway between.
pub(crate) fn interlaced_rows(height: usize) -> impl Iterator<Item = usize> {
    let passes = [(0, 8), (4, 8), (2, 4), (1, 2)];
    passes.into_iter().flat_map(move |(start, step)| (start..height).step_by(step))
}

/// Each pixel becomes as many pixels wide and high as `scale` on the way.
fn compress(numbers: &[u8], width: u32, scale: (u32, u32), interlaced: bool, bits: u8) -> Vec<u8> {
    let mut large = Vec::new();
    let pixels = if scale == (1, 1) {
        numbers
    } else {
        let (across, down) = (scale.0 as usize, scale.1 as usize);
        large.reserve(numbers.len() * across * down);
        for row in numbers.chunks_exact(width as usize) {
            let start = large.len();
            large.extend(row.iter().flat_map(|number| std::iter::repeat_n(*number, across)));
            let end = large.len();
            for _ in 1..down {
                large.extend_from_within(start..end);
            }
        }
        &large
    };
    let mut ordered = Vec::new();
    let pixels = if interlaced {
        let width = width as usize * scale.0 as usize;
        ordered.reserve(pixels.len());
        interlaced_rows(pixels.len() / width).for_each(|row| ordered.extend(&pixels[row * width..][..width]));
        &ordered
    } else {
        pixels
    };
    let encoded = Encoder::new(BitOrder::Lsb, bits).encode(pixels);
    encoded.expect("every number fits in the bits of its table")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Document;

    /// What a viewer shows, and for how many hundredths of a second.
    struct Shown {
        width: usize,
        loops: bool,
        frames: Vec<(Vec<Color>, u16)>,
        /// The size of each picture, and whether it has its own colours.
        pictures: Vec<(usize, usize, bool)>,
    }

    fn view(bytes: &[u8]) -> Shown {
        assert_eq!(&bytes[..6], b"GIF89a");
        let two = |at: usize| usize::from(u16::from_le_bytes([bytes[at], bytes[at + 1]]));
        let table = |at: usize, flags: u8| {
            let length = if flags & 0x80 == 0 { 0 } else { 3 << ((flags & 7) + 1) };
            let colors: Vec<Color> =
                bytes[at..at + length].chunks(3).map(|c| [c[0], c[1], c[2], 255]).collect();
            (colors, at + length)
        };
        let (width, height) = (two(6), two(8));
        let (shared, mut at) = table(13, bytes[10]);
        let mut shown = Shown {
            width,
            loops: false,
            frames: Vec::new(),
            pictures: Vec::new(),
        };
        let mut screen = vec![TRANSPARENT; width * height];
        let (mut flags, mut delay, mut clear) = (0, 0, 0);
        loop {
            match bytes[at] {
                0x3B => {
                    assert_eq!(at + 1, bytes.len());
                    return shown;
                }
                0x21 => {
                    if bytes[at + 1] == 0xF9 {
                        (flags, delay, clear) = (bytes[at + 3], two(at + 4), bytes[at + 6]);
                    } else {
                        shown.loops |= &bytes[at + 3..at + 14] == b"NETSCAPE2.0";
                    }
                    at += 2;
                    while bytes[at] != 0 {
                        at += usize::from(bytes[at]) + 1;
                    }
                    at += 1;
                }
                0x2C => {
                    let [x, y, w, h] = [1, 3, 5, 7].map(|i| two(at + i));
                    let (own, start) = table(at + 10, bytes[at + 9]);
                    let bits = bytes[start];
                    at = start + 1;
                    let mut data = Vec::new();
                    while bytes[at] != 0 {
                        let end = at + 1 + usize::from(bytes[at]);
                        data.extend(&bytes[at + 1..end]);
                        at = end;
                    }
                    at += 1;
                    let numbers =
                        weezl::decode::Decoder::new(BitOrder::Lsb, bits).decode(&data).unwrap();
                    assert_eq!(numbers.len(), w * h);
                    let colors = if own.is_empty() { &shared } else { &own };
                    let spots = (0..w * h).map(|i| (y + i / w) * width + x + i % w);
                    for (spot, number) in spots.clone().zip(numbers) {
                        if flags & 1 == 0 || number != clear {
                            screen[spot] = colors[usize::from(number)];
                        }
                    }
                    shown.frames.push((screen.clone(), delay as u16));
                    shown.pictures.push((w, h, !own.is_empty()));
                    if flags >> 2 & 7 == 2 {
                        spots.for_each(|spot| screen[spot] = TRANSPARENT);
                    }
                }
                other => panic!("unknown block {other:#x}"),
            }
        }
    }

    const RED: Color = [255, 0, 0, 255];
    const BLUE: Color = [0, 0, 255, 255];

    /// A dot that moves one pixel per frame, over a floor.
    fn moving_dot() -> Document {
        let mut doc = Document::new(6, 4);
        for frame in 0..4 {
            if frame > 0 {
                doc.add_frame(false);
            }
            doc.line((0, 3), (5, 3), 1, BLUE);
            doc.stamp(frame, 1, 1, RED);
            doc.commit();
        }
        doc
    }

    fn all(sprite: &Sprite) -> Vec<usize> {
        (0..sprite.frames().len()).collect()
    }

    #[test]
    fn shows_every_frame_and_stores_only_changes() {
        let doc = moving_dot();
        let sprite = doc.sprite();
        let shown = view(&encode_gif(sprite, &all(sprite), &GifOptions::default()).unwrap());
        assert!(shown.loops);
        assert_eq!(shown.frames.len(), 4);
        for (frame, (picture, delay)) in shown.frames.iter().enumerate() {
            assert_eq!(picture, sprite.flatten(frame).pixels(), "frame {frame}");
            assert_eq!(*delay, 10);
        }
        // Where the dot was has to be cleared, along with the floor.
        assert_eq!(shown.pictures, [(6, 4, false), (6, 3, false), (6, 3, false), (6, 3, false)]);

        // Nothing has to be cleared if everything is opaque.
        let options = GifOptions { background: Some([255; 4]), ..Default::default() };
        let shown = view(&encode_gif(sprite, &all(sprite), &options).unwrap());
        assert_eq!(shown.pictures, [(6, 4, false), (2, 1, false), (2, 1, false), (2, 1, false)]);
        for (frame, (picture, _)) in shown.frames.iter().enumerate() {
            assert_eq!(*picture, render(sprite, frame, options.background));
        }
    }

    #[test]
    fn frames_in_any_order_and_without_a_loop() {
        let doc = moving_dot();
        let options = GifOptions { loops: false, ..Default::default() };
        let shown = view(&encode_gif(doc.sprite(), &[3, 0, 2], &options).unwrap());
        assert!(!shown.loops);
        for ((picture, _), frame) in shown.frames.iter().zip([3, 0, 2]) {
            assert_eq!(picture, doc.sprite().flatten(frame).pixels());
        }
        assert_eq!(encode_gif(doc.sprite(), &[], &options), Err(GifError::NoFrames));
    }

    #[test]
    fn enlarging() {
        let doc = moving_dot();
        let sprite = doc.sprite();
        let options = GifOptions { scale: 3, ..Default::default() };
        let shown = view(&encode_gif(sprite, &all(sprite), &options).unwrap());
        assert_eq!(shown.width, 18);
        for (frame, (picture, _)) in shown.frames.iter().enumerate() {
            let large = crate::scaling::nearest(&sprite.flatten(frame), 18, 12);
            assert_eq!(picture, large.pixels());
        }
        let options = GifOptions { shape: PixelShape::High, ..options };
        let shown = view(&encode_gif(sprite, &all(sprite), &options).unwrap());
        for (frame, (picture, _)) in shown.frames.iter().enumerate() {
            let large = crate::scaling::nearest(&sprite.flatten(frame), 18, 24);
            assert_eq!(picture, large.pixels());
        }
        let options = GifOptions { scale: 20_000, ..Default::default() };
        let error = GifError::TooLarge { width: 120_000, height: 80_000 };
        assert_eq!(encode_gif(sprite, &[0], &options), Err(error));
    }

    #[test]
    fn many_colors_get_a_table_per_picture() {
        let mut doc = Document::new(16, 16);
        let gradient = |doc: &mut Document, blue: u8| {
            for i in 0..=255u8 {
                doc.stamp((i % 16).into(), (i / 16).into(), 1, [i, 255 - i, blue, 255]);
            }
            doc.commit();
        };
        gradient(&mut doc, 0);
        doc.add_frame(true);
        gradient(&mut doc, 99);
        let sprite = doc.sprite();
        let shown = view(&encode_gif(sprite, &[0, 1], &GifOptions::default()).unwrap());
        // 256 at a time are exact.
        assert_eq!(shown.pictures, [(16, 16, true); 2]);
        for (frame, (picture, _)) in shown.frames.iter().enumerate() {
            assert_eq!(picture, sprite.flatten(frame).pixels());
        }

        // More than that are not, but close.
        let pixels: Vec<Color> =
            (0..32 * 32).map(|i| [(i % 32 * 8) as u8, (i / 32 * 8) as u8, 40, 255]).collect();
        let sprite = Sprite::from_image(Image::from_pixels(32, 32, pixels.clone()));
        let shown = view(&encode_gif(&sprite, &[0], &GifOptions::default()).unwrap());
        for (a, b) in shown.frames[0].0.iter().zip(&pixels) {
            assert!(a.iter().zip(b).all(|(a, b)| a.abs_diff(*b) <= 16), "{a:?} {b:?}");
        }
    }

    #[test]
    fn faint_colors_need_a_background() {
        let pixels = vec![[255, 0, 0, 40], [255, 0, 0, 200], TRANSPARENT, RED];
        let sprite = Sprite::from_image(Image::from_pixels(4, 1, pixels));
        let shown = view(&encode_gif(&sprite, &[0], &GifOptions::default()).unwrap());
        assert_eq!(shown.frames[0].0, [TRANSPARENT, RED, TRANSPARENT, RED]);
        let options = GifOptions { background: Some([255; 4]), ..Default::default() };
        let shown = view(&encode_gif(&sprite, &[0], &options).unwrap());
        assert_eq!(shown.frames[0].0, [[255, 215, 215, 255], [255, 55, 55, 255], [255; 4], RED]);
    }

    #[test]
    fn indexed_artwork_keeps_its_palette() {
        let mut doc = moving_dot();
        doc.convert_to_indexed();
        let sprite = doc.sprite();
        let bytes = encode_gif(sprite, &all(sprite), &GifOptions::default()).unwrap();
        for (entry, color) in bytes[13..].chunks(3).zip(sprite.palette()) {
            assert_eq!(entry, &color[..3]);
        }
        for (frame, (picture, _)) in view(&bytes).frames.iter().enumerate() {
            assert_eq!(picture, sprite.flatten(frame).pixels());
        }
    }

    #[test]
    fn frames_that_look_the_same_are_merged_and_times_add_up() {
        let mut doc = moving_dot();
        doc.select_frame(1);
        doc.add_frame(true);
        for (frame, duration) in [33, 33, 33, 33, 1].into_iter().enumerate() {
            doc.set_frame_duration(frame, duration);
        }
        let sprite = doc.sprite();
        let shown = view(&encode_gif(sprite, &all(sprite), &GifOptions::default()).unwrap());
        let delays: Vec<u16> = shown.frames.iter().map(|(_, delay)| *delay).collect();
        // 33, 99 and 132 ms, and then one that is too short.
        assert_eq!(delays, [3, 7, 3, 2]);
    }
}
