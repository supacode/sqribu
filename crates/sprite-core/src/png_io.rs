use std::{error::Error, fmt, io::Cursor};

use crate::{
    Color, Image, MAX_SIZE,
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
            Self::Decode(e) => write!(f, "not a readable PNG: {e}"),
            Self::Encode(e) => write!(f, "could not write PNG: {e}"),
            Self::TooLarge { width, height } => write!(
                f,
                "image is {width}×{height}; the limit is {MAX_SIZE}×{MAX_SIZE}"
            ),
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

/// Reads a PNG the way it is, with its palette if it has one. Also tells whether
/// it is animated, as only the first frame is read.
pub(crate) fn read(bytes: &[u8]) -> Result<(Picture, bool), PngError> {
    let mut decoder = png::Decoder::new(Cursor::new(bytes));
    decoder.set_transformations(png::Transformations::IDENTITY);
    let mut reader = decoder.read_info().map_err(PngError::Decode)?;
    let info = reader.info();
    let animated = info.animation_control().is_some_and(|control| control.num_frames > 1);
    match info.color_type {
        png::ColorType::Indexed => {}
        png::ColorType::Grayscale | png::ColorType::GrayscaleAlpha => {
            return Ok((Picture::Grays(decode_png(bytes)?), animated));
        }
        _ => return Ok((Picture::Colors(decode_png(bytes)?), animated)),
    }
    let (width, height) = info.size();
    if width > MAX_SIZE || height > MAX_SIZE {
        return Err(PngError::TooLarge { width, height });
    }
    let opacity = info.trns.as_deref().unwrap_or_default().iter().copied().chain(std::iter::repeat(255));
    let colors = info.palette.as_deref().unwrap_or_default().as_chunks().0.iter();
    let palette: Vec<Color> = colors.zip(opacity).map(|(&[r, g, b], a)| [r, g, b, a]).collect();

    // Several numbers share a byte if they have less than 8 bits.
    let bits = info.bit_depth as usize;
    let per_byte = 8 / bits;
    let length = (width as usize).div_ceil(per_byte);
    let mut raw = vec![0; length * height as usize];
    reader.next_frame(&mut raw).map_err(PngError::Decode)?;
    let number = |row: &[u8], x: usize| {
        let shift = 8 - bits * (x % per_byte + 1);
        row[x / per_byte] >> shift & (0xFF >> (8 - bits))
    };
    let rows = raw.chunks_exact(length);
    let numbers: Vec<u8> = rows.flat_map(|row| (0..width as usize).map(move |x| number(row, x))).collect();
    Ok((Picture::indexed((width, height), &numbers, palette), animated))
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
    encoder.set_palette(picture.palette.iter().flat_map(|color| [color[0], color[1], color[2]]).collect::<Vec<u8>>());
    // Only up to the last one that is not opaque.
    if let Some(last) = picture.palette.iter().rposition(|color| color[3] != 255) {
        encoder.set_trns(picture.palette[..=last].iter().map(|color| color[3]).collect::<Vec<u8>>());
    }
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
