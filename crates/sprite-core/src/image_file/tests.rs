use super::*;
use crate::{Color, Document};

const RED: Color = [255, 0, 0, 255];
const BLUE: Color = [0, 0, 255, 255];
const FAINT: Color = [10, 200, 30, 90];

/// With runs, single pixels, faint ones and holes.
fn artwork() -> Document {
    let mut doc = Document::new(19, 7);
    doc.line((0, 0), (18, 0), 1, RED);
    doc.line((2, 2), (9, 5), 1, BLUE);
    for x in 0..19 {
        doc.stamp(x, 4, 1, [x as u8 * 13, 255 - x as u8, 7, 255]);
    }
    doc.stamp(12, 6, 1, FAINT);
    doc.commit();
    doc
}

/// Files of all formats.
fn files() -> Vec<(&'static str, Vec<u8>)> {
    let mut indexed = artwork();
    indexed.convert_to_indexed();
    let mut files = vec![
        ("png", ImageFormat::Png.encode(indexed.sprite()).unwrap()),
    ];
    let extension = |format: ImageFormat| format.extensions()[0];
    files.extend(ImageFormat::ALL.into_iter().map(|format| (extension(format), format.encode(artwork().sprite()).unwrap())));
    files
}

#[test]
fn colors_come_back_from_every_format_that_can_be_saved() {
    for format in ImageFormat::ALL {
        for sprite in [artwork(), Document::new(3, 2)].map(|doc| doc.sprite().clone()) {
            assert!(format.can_hold(&sprite));
            let bytes = format.encode(&sprite).unwrap();
            let (found, loaded) = decode_image(&bytes, format.extensions()[0]).unwrap();
            assert_eq!(found, format);
            assert_eq!(loaded.sprite.flatten(0), sprite.flatten(0), "{format:?}");
            assert!(loaded.unsupported.is_empty() && !loaded.sprite.is_indexed());
        }
    }
}

#[test]
fn indexed_sprites_keep_their_palette() {
    let mut doc = artwork();
    doc.convert_to_indexed();
    let sprite = doc.sprite();
    assert_eq!(&open_as(&ImageFormat::Png.encode(sprite).unwrap(), ImageFormat::Png), sprite);
}

#[test]
fn small_palettes_come_back() {
    for count in [1, 2, 3, 16, 17, 255, 256] {
        let palette: Vec<Color> = (0..count).map(|i| [i as u8, 255 - i as u8, 9, 255]).collect();
        // The last ones are not used, or there would be no room for transparency.
        let numbers: Vec<u8> = (0..13 * 5).map(|i| (i % count.min(60)) as u8).collect();
        let sprite = Picture::indexed((13, 5), &numbers, palette.clone()).into_sprite();
        assert!(sprite.is_indexed());
        let added = usize::from(count < 256);
        assert_eq!(sprite.palette().len(), count + added);
        let bytes = ImageFormat::Png.encode(&sprite).unwrap();
        let again = open_as(&bytes, ImageFormat::Png);
        assert_eq!(again.flatten(0), sprite.flatten(0), "{count}");
        assert!(again.is_indexed());
        // Nothing is added to the file, however often it is saved.
        assert_eq!(ImageFormat::Png.encode(&again).unwrap(), bytes, "{count}");
        if count < 256 {
            assert_eq!(again, sprite, "{count}");
        }
    }
}

fn open_as(bytes: &[u8], format: ImageFormat) -> Sprite {
    let (found, loaded) = decode_image(bytes, format.extensions()[0]).unwrap();
    assert_eq!(found, format);
    loaded.sprite
}

#[test]
fn full_palettes_without_transparency_become_colors() {
    let palette: Vec<Color> = (0..256).map(|i| [i as u8, 0, 0, 255]).collect();
    let numbers: Vec<u8> = (0..=255).collect();
    let sprite = Picture::indexed((16, 16), &numbers, palette.clone()).into_sprite();
    assert!(!sprite.is_indexed());
    assert_eq!(sprite.palette(), palette);
    assert_eq!(sprite.flatten(0).get(3, 2), Some([35, 0, 0, 255]));
}

#[test]
fn only_flat_sprites_can_be_held() {
    let mut doc = artwork();
    assert!(ImageFormat::ALL.into_iter().all(|format| format.can_hold(doc.sprite())));
    doc.add_frame(false);
    assert!(!ImageFormat::ALL.into_iter().any(|format| format.can_hold(doc.sprite())));
    assert_eq!(ImageFormat::Png.encode(doc.sprite()), Err(ImageError::CannotHold(ImageFormat::Png)));
}

#[test]
fn half_a_file_is_an_error() {
    for (extension, bytes) in files() {
        assert!(decode_image(&bytes, extension).is_ok(), "{extension}");
        for end in 0..bytes.len() {
            // What comes at the very end may not matter. It must only not panic.
            let result = decode_image(&bytes[..end], extension);
            assert!(result.is_err() || end > bytes.len() / 2, "{extension} up to {end}");
            let _ = decode_still(&bytes[..end], extension);
        }
        for at in 0..bytes.len().min(200) {
            for value in [0, 1, 0x7F, 0xFF] {
                let mut damaged = bytes.clone();
                damaged[at] = value;
                let _ = decode_still(&damaged, extension);
            }
        }
    }
    assert_eq!(decode_image(b"hello", "txt").unwrap_err(), ImageError::Unknown);
    assert_eq!(decode_image(b"hello", "PNG").unwrap_err(), ImageError::Unreadable(ImageFormat::Png));
}

#[test]
fn animated_png_is_opened_as_a_copy() {
    let mut out = Vec::new();
    let mut encoder = png::Encoder::new(&mut out, 1, 1);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_animated(2, 0).unwrap();
    let mut writer = encoder.write_header().unwrap();
    writer.write_image_data(&RED).unwrap();
    writer.write_image_data(&BLUE).unwrap();
    writer.finish().unwrap();
    let (_, loaded) = decode_image(&out, "").unwrap();
    assert_eq!(loaded.sprite.color_at(0, 0, 0), Some(RED));
    assert!(!loaded.unsupported.is_empty());
}
