//! Selections in files of their own, as Animator Pro has them.

use std::fmt;

use crate::{Bounds, Selection};

/// What a picture has after its size.
const MAGIC: u16 = 0x9500;
const HEADER: usize = 64;
/// The type of a block with one bit for each pixel.
const BITS: u16 = 2;
/// Sides can't be longer than this.
const LONGEST: i32 = 9999;
/// Files of the first Animator are nothing but a screen full of bits.
const OLD_SIZE: (i32, i32) = (320, 200);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MaskError {
    Unreadable,
    /// There is nothing selected in it.
    Empty,
}

impl fmt::Display for MaskError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Unreadable => t!("core.mask_file.this_is_not_a_file_with_a"),
            Self::Empty => t!("core.mask_file.there_is_nothing_selected_in_it"),
        })
    }
}

impl std::error::Error for MaskError {}

/// How many bytes a row takes.
fn stride(width: i32) -> usize {
    (width as usize).div_ceil(8)
}

/// A file with a selection, which has to be within a sprite.
pub fn encode_mask(selection: &Selection) -> Vec<u8> {
    let Bounds { x, y, width, height } = selection.bounds();
    let row = stride(width);
    let block = 6 + row * height as usize;
    let mut file = Vec::with_capacity(HEADER + block);
    file.extend(((HEADER + block) as u32).to_le_bytes());
    file.extend(MAGIC.to_le_bytes());
    for number in [width, height, x, y] {
        file.extend((number as u16).to_le_bytes());
    }
    file.extend([0; 4]);
    // One bit for each pixel.
    file.push(1);
    file.resize(HEADER, 0);
    file.extend((block as u32).to_le_bytes());
    file.extend(BITS.to_le_bytes());
    let start = file.len();
    file.resize(start + row * height as usize, 0);
    for (px, py) in selection.pixels() {
        let (px, py) = ((px - x) as usize, (py - y) as usize);
        file[start + py * row + px / 8] |= 0x80 >> (px % 8);
    }
    file
}

/// What such a file selects. That may be outside of any sprite.
pub fn decode_mask(file: &[u8]) -> Result<Selection, MaskError> {
    let short = |at: usize| Some(u16::from_le_bytes(file.get(at..at + 2)?.try_into().ok()?));
    let long = |at: usize| Some(u32::from_le_bytes(file.get(at..at + 4)?.try_into().ok()?) as usize);
    let (bounds, bits) = if long(0) == Some(file.len()) && short(4) == Some(MAGIC) && file.len() >= HEADER {
        let number = |at: usize| short(at).map_or(0, i32::from);
        // Those who can start before the sprite write that as a negative number.
        let place = |at: usize| short(at).map_or(0, |number| i32::from(number as i16));
        let bounds = Bounds { x: place(10), y: place(12), width: number(6), height: number(8) };
        let sides = 1..=LONGEST;
        if !sides.contains(&bounds.width) || !sides.contains(&bounds.height) || file[18] != 1 {
            return Err(MaskError::Unreadable);
        }
        let mut at = HEADER;
        loop {
            let (Some(size), Some(kind)) = (long(at), short(at + 4)) else {
                return Err(MaskError::Unreadable);
            };
            let end = at.checked_add(size).filter(|end| size >= 6 && *end <= file.len());
            let end = end.ok_or(MaskError::Unreadable)?;
            if kind == BITS {
                break (bounds, &file[at + 6..end]);
            }
            at = end;
        }
    } else {
        let (width, height) = OLD_SIZE;
        (Bounds { x: 0, y: 0, width, height }, file)
    };
    let row = stride(bounds.width);
    if bits.len() != row * bounds.height as usize {
        return Err(MaskError::Unreadable);
    }
    let selected = |x: i32, y: i32| {
        let (x, y) = ((x - bounds.x) as usize, (y - bounds.y) as usize);
        bits[y * row + x / 8] & (0x80 >> (x % 8)) != 0
    };
    Selection::from_fn(bounds, selected).ok_or(MaskError::Empty)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn some() -> Selection {
        let bounds = Bounds { x: 3, y: 5, width: 10, height: 2 };
        Selection::from_fn(bounds, |x, y| x != 4 && (y == 5 || x < 12)).unwrap()
    }

    #[test]
    fn what_is_written() {
        let file = encode_mask(&some());
        assert_eq!(file.len(), 64 + 6 + 4);
        assert_eq!(file[..20], [74, 0, 0, 0, 0, 0x95, 10, 0, 2, 0, 3, 0, 5, 0, 0, 0, 0, 0, 1, 0]);
        assert_eq!(file[64..], [10, 0, 0, 0, 2, 0, 0b1011_1111, 0b1100_0000, 0b1011_1111, 0b1000_0000]);
        assert_eq!(decode_mask(&file), Ok(some()));
    }

    #[test]
    fn what_others_write() {
        // With a palette in front, and starting before the sprite.
        let mut file = encode_mask(&some());
        file.splice(64..64, [8, 0, 0, 0, 0, 0, 1, 2]);
        file[0] += 8;
        file[10..12].copy_from_slice(&(-2_i16).to_le_bytes());
        assert_eq!(decode_mask(&file), Ok(some().at((-2, 5))));
        // The old kind.
        let mut old = vec![0; 8000];
        (old[0], old[40 * 199 + 39]) = (0b0100_0000, 1);
        let found = decode_mask(&old).unwrap();
        assert_eq!(found.pixels().collect::<Vec<_>>(), [(1, 0), (319, 199)]);
    }

    #[test]
    fn unreadable_ones() {
        assert_eq!(decode_mask(&[0; 8000]), Err(MaskError::Empty));
        let file = encode_mask(&some());
        for length in 0..file.len() {
            assert_eq!(decode_mask(&file[..length]), Err(MaskError::Unreadable));
            // Also when it claims to be complete.
            let mut short = file[..length].to_vec();
            if length >= 4 {
                short[..4].copy_from_slice(&(length as u32).to_le_bytes());
            }
            assert_eq!(decode_mask(&short), Err(MaskError::Unreadable));
        }
        for (at, value) in [(6, 0), (7, 0xff), (18, 8), (64, 0), (64, 5), (64, 11), (67, 0xff), (68, 1)] {
            let mut broken = file.clone();
            broken[at] = value;
            assert_eq!(decode_mask(&broken), Err(MaskError::Unreadable), "{at}");
        }
    }
}
