use std::{error::Error, fmt, io::Cursor};

use crate::{Image, MAX_SIZE};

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

    let mut image = Image::new(width, height);
    // Transformed output is RGBA or, for greyscale sources, grey + alpha.
    if reader.output_color_type().0 == png::ColorType::Rgba {
        reader
            .next_frame(image.as_bytes_mut())
            .map_err(PngError::Decode)?;
    } else {
        let mut grey_alpha = vec![0; width as usize * height as usize * 2];
        reader
            .next_frame(&mut grey_alpha)
            .map_err(PngError::Decode)?;
        let (rgba, _) = image.as_bytes_mut().as_chunks_mut::<4>();
        for (pixel, ga) in rgba.iter_mut().zip(grey_alpha.as_chunks::<2>().0) {
            *pixel = [ga[0], ga[0], ga[0], ga[1]];
        }
    }
    Ok(image)
}

pub fn encode_png(image: &Image) -> Result<Vec<u8>, PngError> {
    let mut out = Vec::new();
    let mut encoder = png::Encoder::new(&mut out, image.width(), image.height());
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header().map_err(PngError::Encode)?;
    writer
        .write_image_data(image.as_bytes())
        .map_err(PngError::Encode)?;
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
        let bytes = encode_png(doc.image()).unwrap();
        assert_eq!(&decode_png(&bytes).unwrap(), doc.image());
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
