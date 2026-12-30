use std::{io::Cursor, sync::Arc};

use image_webp::WebPDecoder;

use super::{ImageError, MAX_PIXELS, Result, animated_sprite, checked};
use crate::{Color, ColorProfile, Frame, Image, MAX_FRAMES, Sprite};

/// How much the decoder may use for what is not pixels.
const MAX_MEMORY: usize = 1 << 28;

pub(super) fn decode(bytes: &[u8], most: usize) -> Result<Sprite> {
    let failed = |error| ImageError::Other(t!("core.image_file.webp.the_webp_file_cant_be_read_error", error = error));
    // The size without the first 8 bytes. The decoder does not always notice
    // that something is missing.
    let length = bytes.get(4..8).map_or(0, |b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]));
    if (bytes.len() as u64) < u64::from(length) + 8 {
        return Err(ImageError::Damaged);
    }
    let mut decoder = WebPDecoder::new(Cursor::new(bytes)).map_err(failed)?;
    decoder.set_memory_limit(MAX_MEMORY);
    let (width, height) = decoder.dimensions();
    checked(width, height)?;
    let has_alpha = decoder.has_alpha();
    let mut raw = vec![0; decoder.output_buffer_size().ok_or(ImageError::Damaged)?];
    let image = |raw: &[u8]| {
        let pixels: Vec<Color> = if has_alpha {
            raw.as_chunks().0.to_vec()
        } else {
            raw.as_chunks().0.iter().map(|&[r, g, b]| [r, g, b, 255]).collect()
        };
        Image::from_pixels(width, height, pixels)
    };
    // A damaged one is no reason not to open the file.
    let profile = decoder.icc_profile().ok().flatten();
    let with_profile = |mut sprite: Sprite| {
        sprite.color_profile = profile.map_or(ColorProfile::Srgb, ColorProfile::embedded);
        sprite
    };
    if !decoder.is_animated() {
        decoder.read_image(&mut raw).map_err(failed)?;
        return Ok(with_profile(Sprite::from_image(image(&raw))));
    }

    let count = (decoder.num_frames() as usize).min(most);
    if count > MAX_FRAMES || count as u64 * u64::from(width) * u64::from(height) > MAX_PIXELS {
        return Err(ImageError::TooLong);
    }
    let mut frames: Vec<(Arc<Image>, Frame)> = Vec::new();
    for _ in 0..count {
        let duration = decoder.read_frame(&mut raw).map_err(failed)?;
        let image = image(&raw);
        let image = match frames.last() {
            Some((last, _)) if **last == image => Arc::clone(last),
            _ => Arc::new(image),
        };
        frames.push((image, frame(duration)));
    }
    if frames.is_empty() {
        return Err(ImageError::Damaged);
    }
    Ok(with_profile(animated_sprite(frames)))
}

/// Without a duration, it is up to the viewer.
fn frame(duration: u32) -> Frame {
    match duration {
        0 => Frame::default(),
        _ => Frame { duration_ms: duration.min(u16::MAX.into()) as u16, ..Frame::default() },
    }
}
