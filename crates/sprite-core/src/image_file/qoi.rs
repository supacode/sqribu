//! The "Quite OK Image" format. It has no palettes.

use super::{ImageError, Picture, Result, checked, reader::Reader};
use crate::{Color, Image, TRANSPARENT};

const END: [u8; 8] = [0, 0, 0, 0, 0, 0, 0, 1];
/// Longest run of the same color in one byte.
const LONGEST: u8 = 62;

/// Where a color is among those seen lately.
fn place([r, g, b, a]: Color) -> usize {
    let sum = usize::from(r) * 3 + usize::from(g) * 5 + usize::from(b) * 7 + usize::from(a) * 11;
    sum % 64
}

pub(super) fn decode(bytes: &[u8]) -> Result<Picture> {
    let mut data = Reader::new(bytes);
    data.take(4)?;
    let mut side = || data.array().map(u32::from_be_bytes);
    let size = checked(side()?, side()?)?;
    let [channels, _] = data.array()?;

    let count = size.0 as usize * size.1 as usize;
    let mut pixels = Vec::with_capacity(count);
    let mut seen = [TRANSPARENT; 64];
    let mut color: Color = [0, 0, 0, 255];
    while pixels.len() < count {
        let byte = data.u8()?;
        let low = byte & 63;
        let mut run = 1;
        match byte {
            0xFE => {
                let [r, g, b] = data.array()?;
                color = [r, g, b, color[3]];
            }
            0xFF => color = data.array()?,
            0..=63 => color = seen[usize::from(low)],
            64..=127 => {
                let by = [low >> 4, low >> 2 & 3, low & 3];
                for (channel, by) in color.iter_mut().zip(by) {
                    *channel = channel.wrapping_add(by).wrapping_sub(2);
                }
            }
            128..=191 => {
                let next = data.u8()?;
                let green = low.wrapping_sub(32);
                let by = [(next >> 4).wrapping_sub(8), 0, (next & 15).wrapping_sub(8)];
                for (channel, by) in color.iter_mut().zip(by) {
                    *channel = channel.wrapping_add(green).wrapping_add(by);
                }
            }
            _ => run = usize::from(low) + 1,
        }
        seen[place(color)] = color;
        if run > count - pixels.len() {
            return Err(ImageError::Damaged);
        }
        pixels.extend(std::iter::repeat_n(color, run));
    }
    if channels == 3 {
        pixels.iter_mut().for_each(|pixel| pixel[3] = 255);
    }
    Ok(Picture::colors(size, pixels))
}

/// Whether it says that its colors are the usual ones. Those that don't mean all
/// kinds of things.
pub(super) fn is_srgb(bytes: &[u8]) -> bool {
    bytes.get(13) == Some(&0)
}

pub(super) fn encode(image: &Image) -> Vec<u8> {
    let mut out = b"qoif".to_vec();
    out.extend(image.width().to_be_bytes());
    out.extend(image.height().to_be_bytes());
    let opaque = image.pixels().iter().all(|pixel| pixel[3] == 255);
    out.extend([if opaque { 3 } else { 4 }, 0]);

    let mut seen = [TRANSPARENT; 64];
    let mut last: Color = [0, 0, 0, 255];
    let mut run = 0;
    for color in image.pixels() {
        if *color == last {
            run += 1;
            if run == LONGEST {
                out.push(0xC0 | (run - 1));
                run = 0;
            }
            continue;
        }
        if run > 0 {
            out.push(0xC0 | (run - 1));
            run = 0;
        }
        let place = place(*color);
        if seen[place] == *color {
            out.push(place as u8);
        } else if color[3] != last[3] {
            out.push(0xFF);
            out.extend(color);
        } else {
            let [r, g, b] = [0, 1, 2].map(|i| color[i].wrapping_sub(last[i]));
            // Moved up, so that all that fits starts at 0.
            let small = [r, g, b].map(|by| by.wrapping_add(2));
            let (green, red, blue) =
                (g.wrapping_add(32), r.wrapping_sub(g).wrapping_add(8), b.wrapping_sub(g).wrapping_add(8));
            if small.iter().all(|by| *by < 4) {
                out.push(0x40 | small[0] << 4 | small[1] << 2 | small[2]);
            } else if green < 64 && red < 16 && blue < 16 {
                out.extend([0x80 | green, red << 4 | blue]);
            } else {
                out.push(0xFE);
                out.extend(&color[..3]);
            }
        }
        seen[place] = *color;
        last = *color;
    }
    if run > 0 {
        out.push(0xC0 | (run - 1));
    }
    out.extend(END);
    out
}
