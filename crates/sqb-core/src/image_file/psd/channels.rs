//! The pixels of single channels, packed in four different ways.

use std::io::Read;

use flate2::read::ZlibDecoder;

use super::{ImageError, Reader, Result, be16, be32};

/// Unpacks one row after the other, in one or several channels.
pub(super) enum Rows<'a> {
    Plain(Reader<'a>),
    /// Runs of the same byte, and how long each row is in the file.
    Runs { lengths: std::vec::IntoIter<usize>, data: Reader<'a> },
    /// `depth` is there if every value is the difference to the one before.
    Zip { data: Box<ZlibDecoder<&'a [u8]>>, depth: Option<u16> },
}

impl<'a> Rows<'a> {
    pub(super) fn new(
        mut data: Reader<'a>,
        kind: u16,
        (_, height): (u32, u32),
        depth: u16,
        channels: usize,
        large: bool,
    ) -> Result<Self> {
        Ok(match kind {
            0 => Self::Plain(data),
            1 => {
                let mut lengths = Vec::new();
                for _ in 0..height as usize * channels {
                    lengths.push(if large { be32(&mut data)? as usize } else { be16(&mut data)?.into() });
                }
                Self::Runs { lengths: lengths.into_iter(), data }
            }
            2 | 3 => Self::Zip { data: Box::new(ZlibDecoder::new(data.rest())), depth: (kind == 3).then_some(depth) },
            _ => return Err(ImageError::Damaged),
        })
    }

    fn next(&mut self, row: &mut Vec<u8>, length: usize) -> Result<()> {
        row.clear();
        match self {
            Self::Plain(data) => row.extend(data.take(length)?),
            Self::Runs { lengths, data } => {
                let packed = lengths.next().ok_or(ImageError::Damaged)?;
                unpack(Reader::new(data.take(packed)?), row, length)?;
            }
            Self::Zip { data, depth } => {
                let read = data.by_ref().take(length as u64).read_to_end(row);
                if read.map_err(|_| ImageError::Damaged)? != length {
                    return Err(ImageError::Damaged);
                }
                if let Some(depth) = depth {
                    add_up(row, *depth);
                }
            }
        }
        Ok(())
    }
}

fn unpack(mut data: Reader, row: &mut Vec<u8>, length: usize) -> Result<()> {
    while row.len() < length {
        let left = length - row.len();
        match data.u8()? as i8 {
            -128 => {}
            count @ 0.. => row.extend(data.take(count as usize + 1)?.iter().take(left)),
            count => {
                let value = data.u8()?;
                row.extend(std::iter::repeat_n(value, left.min(usize::from(count.unsigned_abs()) + 1)));
            }
        }
    }
    Ok(())
}

/// Turns differences into values.
fn add_up(row: &mut Vec<u8>, depth: u16) {
    if depth == 16 {
        let mut last = 0_u16;
        for pair in row.as_chunks_mut().0 {
            last = last.wrapping_add(u16::from_be_bytes(*pair));
            *pair = last.to_be_bytes();
        }
        return;
    }
    let mut last = 0_u8;
    for byte in row.iter_mut() {
        last = last.wrapping_add(*byte);
        *byte = last;
    }
    if depth == 32 {
        // All first bytes of the row come first, then all second ones.
        let count = row.len() / 4;
        *row = (0..count).flat_map(|i| [row[i], row[count + i], row[2 * count + i], row[3 * count + i]]).collect();
    }
}

/// The next channel, with 8 bits for each pixel. Opacity is always linear.
pub(super) fn plane(rows: &mut Rows, (width, height): (u32, u32), depth: u16, opacity: bool) -> Result<Vec<u8>> {
    let width = width as usize;
    let length = (width * usize::from(depth)).div_ceil(8);
    let mut row = Vec::new();
    let mut pixels = Vec::new();
    for _ in 0..height {
        rows.next(&mut row, length)?;
        match depth {
            1 => pixels.extend((0..width).map(|x| if row[x / 8] >> (7 - x % 8) & 1 == 1 { 0 } else { 255 })),
            8 => pixels.extend_from_slice(&row),
            16 => pixels.extend(row.as_chunks().0.iter().map(|pair| {
                let value = u32::from(u16::from_be_bytes(*pair));
                ((value * 255 + 32767) / 65535) as u8
            })),
            _ => pixels.extend(row.as_chunks().0.iter().map(|bytes| {
                let value = f32::from_be_bytes(*bytes).clamp(0.0, 1.0);
                (if opacity { value } else { from_linear(value) } * 255.0).round() as u8
            })),
        }
    }
    Ok(pixels)
}

/// From the amount of light to how colors usually are in files.
fn from_linear(value: f32) -> f32 {
    if value <= 0.003_130_8 { value * 12.92 } else { 1.055 * value.powf(1.0 / 2.4) - 0.055 }
}
