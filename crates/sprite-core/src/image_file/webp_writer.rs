//! Writing WebP files, also with several frames. Each of those only has the part
//! of the picture that is not the same as before.

use image_webp::{ColorType, EncoderParams, WebPEncoder};

use super::{ImageError, Result, WriteOptions, writing::Animated};
use crate::{IccProfile, Image, Region};

/// Longest duration of a frame, in milliseconds.
const LONGEST: u32 = 0xFF_FFFF;
/// What comes before the parts of a file.
const HEADER: usize = 12;

const TRANSPARENCY: u8 = 0x10;
const ANIMATION: u8 = 2;
const PROFILE: u8 = 0x20;
/// Whether a part takes the place of what is there, or covers it.
const REPLACE: u8 = 2;
const COVER: u8 = 0;

pub(super) fn encode(image: &Image, options: &WriteOptions, profile: Option<&IccProfile>) -> Result<Vec<u8>> {
    let mut out = Vec::new();
    let mut encoder = WebPEncoder::new(&mut out);
    let mut params = EncoderParams::default();
    params.use_lossy = !options.lossless;
    params.lossy_quality = options.quality.clamp(1, 100);
    encoder.set_params(params);
    if let Some(profile) = profile {
        encoder.set_icc_profile(profile.bytes().to_vec());
    }
    let (width, height) = (image.width(), image.height());
    let written = if image.pixels().iter().all(|color| color[3] == 255) {
        let colors: Vec<u8> = image.pixels().iter().flat_map(|&[r, g, b, _]| [r, g, b]).collect();
        encoder.encode(&colors, width, height, ColorType::Rgb8)
    } else {
        encoder.encode(image.pixels().as_flattened(), width, height, ColorType::Rgba8)
    };
    written.map_err(|e| ImageError::Other(t!("core.image_file.webp_writer.the_webp_file_cant_be_written_error", error = e)))?;
    Ok(out)
}

fn chunk(name: &[u8; 4], content: &[u8], out: &mut Vec<u8>) {
    out.extend(name);
    out.extend((content.len() as u32).to_le_bytes());
    out.extend(content);
    out.resize(out.len().next_multiple_of(2), 0);
}

/// Three bytes, the lowest first.
fn put24(out: &mut Vec<u8>, number: u32) {
    out.extend(&number.to_le_bytes()[..3]);
}

pub(super) fn encode_animation(animated: &Animated<'_>, profile: Option<&IccProfile>) -> Result<Vec<u8>> {
    let (width, height) = animated.size;
    let mut content = b"WEBP".to_vec();
    let flag = if profile.is_some() { PROFILE } else { 0 };
    let mut header = vec![ANIMATION | TRANSPARENCY | flag, 0, 0, 0];
    put24(&mut header, width - 1);
    put24(&mut header, height - 1);
    chunk(b"VP8X", &header, &mut content);
    if let Some(profile) = profile {
        chunk(b"ICCP", profile.bytes(), &mut content);
    }
    // No color for the background, and how often it plays. 0 is for ever.
    chunk(b"ANIM", &[0, 0, 0, 0, u8::from(!animated.loops), 0], &mut content);
    let mut shown: Option<Image> = None;
    for (image, duration) in animated.frames(0.0..1.0) {
        let whole = Region { x: 0, y: 0, width, height };
        // If it looks the same, a single empty pixel covers nothing.
        let region = shown.as_ref().map_or(Some(whole), |before| changed(before, &image));
        let (part, how) = match region {
            Some(region) => (part(&image, region), REPLACE),
            None => (Image::new(1, 1), COVER),
        };
        let region = region.unwrap_or(Region { width: 1, height: 1, ..whole });
        let still = encode(&part, &animated.options, None)?;
        let mut frame = Vec::new();
        for number in [region.x / 2, region.y / 2, region.width - 1, region.height - 1, u32::from(duration).min(LONGEST)] {
            put24(&mut frame, number);
        }
        frame.push(how);
        // The header for larger files is not wanted in a frame.
        let parts = &still[HEADER..];
        let skipped = if parts.starts_with(b"VP8X") { 18 } else { 0 };
        frame.extend(&parts[skipped..]);
        chunk(b"ANMF", &frame, &mut content);
        shown = Some(image);
    }
    let mut out = Vec::new();
    chunk(b"RIFF", &content, &mut out);
    Ok(out)
}

/// The part that is not the same, if there is any. It can only start at even
/// positions.
fn changed(before: &Image, image: &Image) -> Option<Region> {
    let width = image.width() as usize;
    let rows = || std::iter::zip(before.pixels().chunks(width), image.pixels().chunks(width));
    let mut rows_with = (0..).zip(rows()).filter(|(_, (a, b))| a != b).map(|(y, _)| y);
    let top: u32 = rows_with.next()?;
    let bottom = rows_with.last().unwrap_or(top);
    let (mut left, mut right) = (width, 0);
    for (a, b) in rows() {
        let mut places = (0..width).filter(|x| a[*x] != b[*x]);
        if let Some(first) = places.next() {
            left = left.min(first);
            right = right.max(places.next_back().unwrap_or(first));
        }
    }
    let (x, y) = (left as u32 & !1, top & !1);
    Some(Region { x, y, width: right as u32 + 1 - x, height: bottom + 1 - y })
}

fn part(image: &Image, region: Region) -> Image {
    Image::from_fn(region.into(), |x, y| image.get(x, y).unwrap_or_default())
}
