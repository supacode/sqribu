use zune_jpeg::{
    JpegDecoder,
    zune_core::{bytestream::ZCursor, colorspace::ColorSpace, options::DecoderOptions},
};

use super::{ImageError, Picture, Result, checked};
use crate::{ColorProfile, Sprite};

const SCAN: [u8; 2] = [0xFF, 0xDA];
const END: [u8; 2] = [0xFF, 0xD9];

pub(super) fn decode(bytes: &[u8]) -> Result<Sprite> {
    // The decoder fills up what is missing. The marks cannot be part of the
    // pixels, but a small preview before them has its own.
    let last = |mark: [u8; 2]| bytes.windows(2).rposition(|pair| pair == mark);
    if last(END) < last(SCAN) {
        return Err(ImageError::Damaged);
    }
    let limit = usize::from(u16::MAX);
    let options = DecoderOptions::default().set_max_width(limit).set_max_height(limit);
    let options = options.jpeg_set_out_colorspace(ColorSpace::RGB);
    let mut decoder = JpegDecoder::new_with_options(ZCursor::new(bytes), options);
    let failed = |error| ImageError::Other(t!("core.image_file.jpeg.the_jpeg_file_cant_be_read_error", error = error));
    decoder.decode_headers().map_err(failed)?;
    let (width, height) = decoder.dimensions().ok_or(ImageError::Damaged)?;
    let size = checked(width as u32, height as u32)?;
    let pixels = decoder.decode().map_err(failed)?;
    let pixels: Vec<_> = pixels.as_chunks().0.iter().map(|&[r, g, b]| [r, g, b, 255]).collect();
    if pixels.len() != width * height {
        return Err(ImageError::Damaged);
    }
    let mut sprite = Picture::colors(size, pixels).into_sprite();
    if let Some(profile) = decoder.icc_profile() {
        sprite.color_profile = ColorProfile::embedded(profile);
    }
    Ok(sprite)
}
