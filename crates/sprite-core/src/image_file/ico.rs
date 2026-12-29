//! Icons of Windows, which have the same picture in several sizes.

use super::{ImageError, Picture, Result, bmp, reader::Reader};
use crate::png_io;

struct Entry {
    size: u32,
    bits: u16,
    length: usize,
    start: usize,
}

/// Reads the largest one, with the most colors.
pub(super) fn decode(bytes: &[u8]) -> Result<Picture> {
    let mut data = Reader::new(bytes);
    data.take(4)?;
    let mut best: Option<Entry> = None;
    for _ in 0..data.u16()? {
        // 0 is for 256.
        let [width, height, _, _] = data.array()?.map(|byte: u8| if byte == 0 { 256 } else { u32::from(byte) });
        data.u16()?;
        let bits = data.u16()?;
        let (length, start) = (data.u32()? as usize, data.u32()? as usize);
        let entry = Entry { size: width * height, bits, length, start };
        if best.as_ref().is_none_or(|best| (entry.size, entry.bits) > (best.size, best.bits)) {
            best = Some(entry);
        }
    }
    let best = best.ok_or(ImageError::Damaged)?;
    let content = Reader::at(bytes, best.start)?.take(best.length)?;
    if content.starts_with(b"\x89PNG") {
        return Ok(png_io::read(content)?.0);
    }
    bmp::decode_icon(content)
}
