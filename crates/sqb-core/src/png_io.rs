use std::{error::Error, fmt, io::{Cursor, Write as _}};

use flate2::{Compression, Crc, write::ZlibEncoder};

use crate::{
    Color, ColorProfile, Image, MAX_SIZE,
    image_file::{Numbers, Picture},
};

#[derive(Debug)]
pub enum PngError {
    Decode(png::DecodingError),
    Encode(png::EncodingError),
    TooLarge { width: u32, height: u32 },
}

impl fmt::Display for PngError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Decode(e) => write!(f, "{}", t!("formats.png.unreadable", error = e)),
            Self::Encode(e) => write!(f, "{}", t!("formats.png.not_written", error = e)),
            Self::TooLarge { width, height } => write!(f, "{}", t!("formats.png.too_large", width = width, height = height, max_size = MAX_SIZE)),
        }
    }
}

impl Error for PngError {}

/// Decodes any PNG colour type to 8-bit RGBA. Only the first frame of an
/// animated PNG is read.
pub fn decode_png(bytes: &[u8]) -> Result<Image, PngError> {
    let mut decoder = png::Decoder::new(Cursor::new(bytes));
    decoder.set_transformations(
        png::Transformations::EXPAND | png::Transformations::ALPHA | png::Transformations::STRIP_16,
    );
    let mut reader = decoder.read_info().map_err(PngError::Decode)?;
    let (width, height) = reader.info().size();
    if width > MAX_SIZE || height > MAX_SIZE {
        return Err(PngError::TooLarge { width, height });
    }

    // Transformed output is RGBA or, for greyscale sources, grey + alpha.
    let grey = reader.output_color_type().0 != png::ColorType::Rgba;
    let channels = if grey { 2 } else { 4 };
    let mut raw = vec![0; width as usize * height as usize * channels];
    reader.next_frame(&mut raw).map_err(PngError::Decode)?;
    let pixels = if grey {
        let (pairs, _) = raw.as_chunks();
        pairs.iter().map(|&[g, a]| [g, g, g, a]).collect()
    } else {
        raw.as_chunks().0.to_vec()
    };
    Ok(Image::from_pixels(width, height, pixels))
}

/// The signature and the first part, which always have the same size. A profile
/// comes right after that.
const START: usize = 33;

/// What an image has in 1/100000 that is meant to be sRGB, for programs that only
/// know this: the gamma, and x and y of white, red, green and blue.
const SRGB_GAMMA: u32 = 45_455;
const SRGB_COLORS: [u32; 8] = [31_270, 32_900, 64_000, 33_000, 30_000, 60_000, 15_000, 6_000];

/// What the colors stand for, if the image says anything about that.
fn read_profile(info: &png::Info<'_>) -> Option<ColorProfile> {
    if let Some(profile) = &info.icc_profile {
        let profile = ColorProfile::embedded(profile.to_vec());
        // Grays need one for grays, and others can't have that. Everybody takes no
        // notice of the wrong kind.
        let grays = matches!(info.color_type, png::ColorType::Grayscale | png::ColorType::GrayscaleAlpha);
        return (profile != ColorProfile::None && profile.is_for_grays() == grays).then_some(profile);
    }
    if info.srgb.is_some() {
        return Some(ColorProfile::Srgb);
    }
    let near = |a: u32, b: u32| a.abs_diff(b) <= 100;
    let gamma = info.gama_chunk.map(png::ScaledFloat::into_scaled).filter(|gamma| *gamma > 0);
    let own = gamma.map(|gamma| (65536.0 * 100_000.0 / f64::from(gamma)).round() as i32);
    let Some(colors) = &info.chrm_chunk else {
        return own.map(ColorProfile::Gamma);
    };
    let points = [colors.white, colors.red, colors.green, colors.blue];
    let numbers = points.iter().flat_map(|(x, y)| [x.into_scaled(), y.into_scaled()]);
    if numbers.zip(SRGB_COLORS).all(|(a, b)| near(a, b)) {
        return Some(match own {
            Some(own) if !near(gamma.unwrap_or(0), SRGB_GAMMA) => ColorProfile::Gamma(own),
            _ => ColorProfile::Srgb,
        });
    }
    let [white, red, green, blue] = points.map(|(x, y)| [x.into_value(), y.into_value()]);
    ColorProfile::of_primaries(white, [red, green, blue], own)
}

/// Adds what the colors stand for to a finished image. Those in sRGB don't say it,
/// as it is what everybody takes them for.
pub(crate) fn with_profile(mut image: Vec<u8>, profile: &ColorProfile) -> Vec<u8> {
    let mut part = Vec::new();
    match profile {
        ColorProfile::None | ColorProfile::Srgb => return image,
        ColorProfile::Gamma(gamma) => {
            let gamma = (65536.0 * 100_000.0 / f64::from(*gamma)).round() as u32;
            part.extend(b"gAMA");
            part.extend(gamma.to_be_bytes());
        }
        ColorProfile::Icc(profile) => {
            // Names can only have some letters, and not several spaces in a row.
            let name = profile.name().split_whitespace().collect::<Vec<_>>().join(" ");
            let name: String = name.chars().map(|c| if c.is_ascii() { c } else { '-' }).take(79).collect();
            part.extend(b"iCCP");
            part.extend(name.trim().as_bytes());
            part.extend([0, 0]);
            let mut encoder = ZlibEncoder::new(part, Compression::default());
            // Writing to memory can't fail.
            let _ = encoder.write_all(profile.bytes());
            part = encoder.finish().unwrap_or_default();
        }
    }
    let mut sum = Crc::new();
    sum.update(&part);
    let length = part.len() as u32 - 4;
    let part = [&length.to_be_bytes()[..], &part, &sum.sum().to_be_bytes()].concat();
    image.splice(START..START, part);
    image
}

/// The colors of an indexed image.
pub(crate) fn palette_of(info: &png::Info<'_>) -> Vec<Color> {
    let opacity = info.trns.as_deref().unwrap_or_default().iter().copied().chain(std::iter::repeat(255));
    let colors = info.palette.as_deref().unwrap_or_default().as_chunks().0.iter();
    colors.zip(opacity).map(|(&[r, g, b], a)| [r, g, b, a]).collect()
}

/// One of the numbers in a row. Several share a byte if they have less than 8 bits.
pub(crate) fn number_at(row: &[u8], x: usize, bits: usize) -> u8 {
    let per_byte = 8 / bits;
    let shift = 8 - bits * (x % per_byte + 1);
    row[x / per_byte] >> shift & (0xFF >> (8 - bits))
}

pub(crate) fn set_palette<W: std::io::Write>(encoder: &mut png::Encoder<'_, W>, palette: &[Color]) {
    encoder.set_palette(palette.iter().flat_map(|color| [color[0], color[1], color[2]]).collect::<Vec<u8>>());
    // Only up to the last one that is not opaque.
    if let Some(last) = palette.iter().rposition(|color| color[3] != 255) {
        encoder.set_trns(palette[..=last].iter().map(|color| color[3]).collect::<Vec<u8>>());
    }
}

/// An image the way it is, with its palette if it has one.
pub(crate) struct Read {
    pub(crate) picture: Picture,
    /// Whether there is more than this picture.
    pub(crate) animated: bool,
    pub(crate) profile: Option<ColorProfile>,
}

pub(crate) fn read(bytes: &[u8]) -> Result<Read, PngError> {
    let mut decoder = png::Decoder::new(Cursor::new(bytes));
    decoder.set_transformations(png::Transformations::IDENTITY);
    let mut reader = decoder.read_info().map_err(PngError::Decode)?;
    let info = reader.info();
    let animated = info.animation_control().is_some_and(|control| control.num_frames > 1);
    let profile = read_profile(info);
    match info.color_type {
        png::ColorType::Indexed => {}
        png::ColorType::Grayscale | png::ColorType::GrayscaleAlpha => {
            return Ok(Read { picture: Picture::Grays(decode_png(bytes)?), animated, profile });
        }
        _ => return Ok(Read { picture: Picture::Colors(decode_png(bytes)?), animated, profile }),
    }
    let (width, height) = info.size();
    if width > MAX_SIZE || height > MAX_SIZE {
        return Err(PngError::TooLarge { width, height });
    }
    let palette = palette_of(info);
    let bits = info.bit_depth as usize;
    let length = (width as usize).div_ceil(8 / bits);
    let mut raw = vec![0; length * height as usize];
    reader.next_frame(&mut raw).map_err(PngError::Decode)?;
    let rows = raw.chunks_exact(length);
    let numbers: Vec<u8> = rows.flat_map(|row| (0..width as usize).map(move |x| number_at(row, x, bits))).collect();
    Ok(Read { picture: Picture::indexed((width, height), &numbers, palette), animated, profile })
}

pub(crate) fn encode_numbers(picture: &Numbers) -> Result<Vec<u8>, PngError> {
    let mut out = Vec::new();
    let mut encoder = png::Encoder::new(&mut out, picture.width, picture.height);
    encoder.set_color(png::ColorType::Indexed);
    encoder.set_depth(match picture.bits() {
        1 => png::BitDepth::One,
        4 => png::BitDepth::Four,
        _ => png::BitDepth::Eight,
    });
    set_palette(&mut encoder, &picture.palette);
    let mut writer = encoder.write_header().map_err(PngError::Encode)?;
    writer.write_image_data(&picture.rows().flatten().collect::<Vec<u8>>()).map_err(PngError::Encode)?;
    writer.finish().map_err(PngError::Encode)?;
    Ok(out)
}

pub fn encode_png(image: &Image) -> Result<Vec<u8>, PngError> {
    encode(image, png::ColorType::Rgba, image.pixels().as_flattened())
}

/// The same for a picture of nothing but grays.
pub(crate) fn encode_grays(image: &Image) -> Result<Vec<u8>, PngError> {
    let pixels = image.pixels().iter();
    if pixels.clone().all(|pixel| pixel[3] == 255) {
        return encode(image, png::ColorType::Grayscale, &pixels.map(|pixel| pixel[0]).collect::<Vec<u8>>());
    }
    let pairs: Vec<u8> = pixels.flat_map(|pixel| [pixel[0], pixel[3]]).collect();
    encode(image, png::ColorType::GrayscaleAlpha, &pairs)
}

fn encode(image: &Image, kind: png::ColorType, data: &[u8]) -> Result<Vec<u8>, PngError> {
    let mut out = Vec::new();
    let mut encoder = png::Encoder::new(&mut out, image.width(), image.height());
    encoder.set_color(kind);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header().map_err(PngError::Encode)?;
    writer.write_image_data(data).map_err(PngError::Encode)?;
    writer.finish().map_err(PngError::Encode)?;
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Document;

    #[test]
    fn rgba_round_trips_including_partial_alpha() {
        let mut doc = Document::new(3, 2);
        doc.stamp(0, 0, 1, [255, 0, 10, 255]);
        doc.stamp(2, 1, 1, [1, 2, 3, 77]);
        let bytes = encode_png(doc.active_cel()).unwrap();
        assert_eq!(&decode_png(&bytes).unwrap(), doc.active_cel());
    }

    #[test]
    fn greyscale_and_indexed_sources_become_rgba() {
        let encode = |color, palette: Option<Vec<u8>>, data: &[u8]| {
            let mut out = Vec::new();
            let mut encoder = png::Encoder::new(&mut out, 2, 1);
            encoder.set_color(color);
            encoder.set_depth(png::BitDepth::Eight);
            if let Some(palette) = palette {
                encoder.set_palette(palette);
            }
            let mut writer = encoder.write_header().unwrap();
            writer.write_image_data(data).unwrap();
            writer.finish().unwrap();
            decode_png(&out).unwrap()
        };

        let grey = encode(png::ColorType::Grayscale, None, &[0, 200]);
        assert_eq!(grey.get(1, 0), Some([200, 200, 200, 255]));

        let indexed = encode(
            png::ColorType::Indexed,
            Some(vec![1, 2, 3, 9, 8, 7]),
            &[1, 0],
        );
        assert_eq!(indexed.get(0, 0), Some([9, 8, 7, 255]));
    }

    #[test]
    fn garbage_is_an_error() {
        assert!(decode_png(b"nope").is_err());
    }
}
