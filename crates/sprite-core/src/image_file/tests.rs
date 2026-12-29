use super::*;
use crate::{Color, Document, GifOptions, encode_gif};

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

/// Without holes, and with opaque colors only.
fn solid() -> Document {
    let image = artwork().sprite().flatten(0);
    let image = image.map(|color| if color[3] == 255 { color } else { [1, 2, 3, 255] });
    Document::from_sprite(Sprite::from_image(image))
}

fn open(bytes: &[u8]) -> Sprite {
    decode_image(bytes, "").unwrap().1.sprite
}

fn writable() -> impl Iterator<Item = ImageFormat> {
    ImageFormat::ALL.into_iter().filter(|format| format.can_write())
}

/// Files of all formats.
fn files() -> Vec<(&'static str, Vec<u8>)> {
    let mut indexed = artwork();
    indexed.convert_to_indexed();
    let mut files = vec![
        ("gif", encode_gif(artwork().sprite(), &[0], &GifOptions::default()).unwrap()),
        ("bmp", ImageFormat::Bmp.encode(solid().sprite()).unwrap()),
        ("png", ImageFormat::Png.encode(indexed.sprite()).unwrap()),
        ("tga", ImageFormat::Tga.encode(indexed.sprite()).unwrap()),
    ];
    let extension = |format: ImageFormat| format.extensions()[0];
    files.extend(writable().map(|format| (extension(format), format.encode(artwork().sprite()).unwrap())));
    files
}

#[test]
fn colors_come_back_from_every_format_that_can_be_saved() {
    for format in writable() {
        for sprite in [artwork(), solid(), Document::new(3, 2)].map(|doc| doc.sprite().clone()) {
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
    for format in [ImageFormat::Png, ImageFormat::Tga] {
        let again = open_as(&format.encode(sprite).unwrap(), format);
        assert_eq!(&again, sprite, "{format:?}");
    }
    assert!(!ImageFormat::Qoi.can_hold(sprite) && !ImageFormat::Bmp.can_hold(sprite));
    let error = ImageFormat::Bmp.encode(sprite).unwrap_err();
    assert!(error.to_string().contains("BMP can't hold everything"));
}

#[test]
fn small_palettes_come_back_from_all_formats_with_palettes() {
    for count in [1, 2, 3, 16, 17, 255, 256] {
        let palette: Vec<Color> = (0..count).map(|i| [i as u8, 255 - i as u8, 9, 255]).collect();
        // The last ones are not used, or there would be no room for transparency.
        let numbers: Vec<u8> = (0..13 * 5).map(|i| (i % count.min(60)) as u8).collect();
        let sprite = Picture::indexed((13, 5), &numbers, palette.clone()).into_sprite();
        assert!(sprite.is_indexed());
        let added = usize::from(count < 256);
        assert_eq!(sprite.palette().len(), count + added);
        for format in [ImageFormat::Png, ImageFormat::Tga, ImageFormat::Bmp] {
            let bytes = format.encode(&sprite).unwrap();
            let again = open_as(&bytes, format);
            assert_eq!(again.flatten(0), sprite.flatten(0), "{format:?} with {count}");
            assert!(again.is_indexed());
            // Nothing is added to the file, however often it is saved.
            assert_eq!(format.encode(&again).unwrap(), bytes, "{format:?} with {count}");
            if count < 256 {
                assert_eq!(again, sprite, "{format:?} with {count}");
            }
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
    assert!(writable().all(|format| format.can_hold(doc.sprite())));
    assert!(ImageFormat::ALL.iter().filter(|format| format.can_hold(doc.sprite())).count() == 4);
    assert_eq!(ImageFormat::Gif.encode(doc.sprite()), Err(ImageError::CannotWrite(ImageFormat::Gif)));
    doc.add_frame(false);
    assert!(!writable().any(|format| format.can_hold(doc.sprite())));
    assert_eq!(ImageFormat::Qoi.encode(doc.sprite()), Err(ImageError::CannotHold(ImageFormat::Qoi)));
}

#[test]
fn packed_and_flipped_tga() {
    let mut header = vec![0, 0, 2, 0, 0, 0, 0, 0, 0, 0, 0, 0, 2, 0, 2, 0, 24, 0];
    let rows = [1, 1, 1, 2, 2, 2, 3, 3, 3, 4, 4, 4];
    let first = |header: &[u8]| {
        let bytes = [header, &rows].concat();
        open_as(&bytes, ImageFormat::Tga).flatten(0).pixels().iter().map(|pixel| pixel[0]).collect::<Vec<_>>()
    };
    // From the bottom, then from the top, and from the right.
    assert_eq!(first(&header), [3, 4, 1, 2]);
    header[17] = 0x20;
    assert_eq!(first(&header), [1, 2, 3, 4]);
    header[17] = 0x10;
    assert_eq!(first(&header), [4, 3, 2, 1]);
    // Anything may be in a TGA, but not everything is one.
    assert_eq!(decode_image(b"hello there, this is some text", "tga").unwrap_err(), ImageError::Unreadable(ImageFormat::Tga));
}

fn bmp(bits: u16, compression: u32, size: (i32, i32), palette: &[Color], data: &[u8]) -> Vec<u8> {
    let mut out = b"BM".to_vec();
    let start = 54 + palette.len() as u32 * 4;
    for number in [0, 0, start, 40, size.0 as u32, size.1 as u32] {
        out.extend(number.to_le_bytes());
    }
    out.extend([1, 0]);
    out.extend(bits.to_le_bytes());
    for number in [compression, 0, 0, 0, palette.len() as u32, 0] {
        out.extend(number.to_le_bytes());
    }
    out.extend(palette.iter().flat_map(|[r, g, b, _]| [*b, *g, *r, 0]));
    out.extend(data);
    out
}

#[test]
fn bitmaps_of_other_programs() {
    let palette = [RED, BLUE, [9, 9, 9, 255]];
    let numbers = |bytes: &[u8]| {
        let sprite = open(bytes);
        sprite.layers()[0].cel(0).pixels().iter().map(|pixel| pixel[0]).collect::<Vec<_>>()
    };
    // From the bottom and from the top.
    let data = [0b0100_0000, 0, 0, 0, 0b1100_0000, 0, 0, 0];
    assert_eq!(numbers(&bmp(1, 0, (2, 2), &palette[..2], &data)), [1, 1, 0, 1]);
    assert_eq!(numbers(&bmp(1, 0, (2, -2), &palette[..2], &data)), [0, 1, 1, 1]);
    // Runs, single ones, a jump and the end.
    let runs = [3, 1, 0, 0, 0, 3, 2, 1, 2, 0, 0, 2, 1, 1, 1, 2, 0, 1];
    assert_eq!(numbers(&bmp(8, 1, (4, 3), &palette, &runs)), [0, 0, 0, 0, 2, 1, 2, 0, 1, 1, 1, 0]);
    let runs = [3, 0x12, 0, 0, 0, 3, 0x21, 0x20, 0, 1];
    assert_eq!(numbers(&bmp(4, 2, (4, 2), &palette, &runs)), [2, 1, 2, 0, 1, 2, 1, 0]);
    // Without any opacity it is not meant.
    let sprite = open(&bmp(32, 0, (2, 1), &[], &[1, 2, 3, 0, 4, 5, 6, 0]));
    assert_eq!(sprite.flatten(0).pixels(), [[3, 2, 1, 255], [6, 5, 4, 255]]);
    let sprite = open(&bmp(32, 0, (2, 1), &[], &[1, 2, 3, 0, 4, 5, 6, 80]));
    assert_eq!(sprite.flatten(0).get(1, 0), Some([6, 5, 4, 80]));
    let masks = [0, 0xF8, 0, 0, 0xE0, 7, 0, 0, 0x1F, 0, 0, 0, 0xE0, 7, 0x1F, 0];
    let mut bytes = bmp(16, 3, (2, 1), &[], &masks);
    bytes[10] = 66;
    assert_eq!(open(&bytes).flatten(0).pixels(), [[0, 255, 0, 255], BLUE]);
}

fn durations(sprite: &Sprite) -> Vec<u16> {
    sprite.frames().iter().map(|frame| frame.duration_ms).collect()
}

fn animation() -> Document {
    let mut doc = Document::new(6, 4);
    for frame in 0..4 {
        if frame > 0 {
            doc.add_frame(false);
        }
        doc.line((0, 3), (5, 3), 1, BLUE);
        doc.stamp(frame, 1, 1, RED);
        doc.set_frame_duration(frame as usize, 50 * (frame as u16 + 1));
        doc.commit();
    }
    doc
}

#[test]
fn exported_gifs_come_back() {
    let doc = animation();
    let mut indexed = Document::from_sprite(doc.sprite().clone());
    indexed.convert_to_indexed();
    for sprite in [doc.sprite(), indexed.sprite()] {
        let again = open(&encode_gif(sprite, &[0, 1, 2, 3], &GifOptions::default()).unwrap());
        assert_eq!(durations(&again), [50, 100, 150, 200]);
        assert!(again.is_indexed() && again.layers().len() == 1);
        for frame in 0..4 {
            assert_eq!(again.flatten(frame), sprite.flatten(frame), "frame {frame}");
        }
    }
    // The palette is still in order.
    let again = open(&encode_gif(indexed.sprite(), &[0], &GifOptions::default()).unwrap());
    let count = indexed.sprite().palette().len();
    assert_eq!(&again.palette()[..count], indexed.sprite().palette());
    assert_eq!(again.color_mode(), indexed.sprite().color_mode());
}

#[test]
fn gifs_with_many_colors_are_not_indexed() {
    let pixels = |blue: u8| (0..400).map(|i| [(i % 20) as u8 * 5, (i / 20) as u8 * 5, blue, 255]).collect();
    let mut sprite = Sprite::from_image(Image::from_pixels(20, 20, pixels(0)));
    sprite.layers[0].cels = Cels::of(vec![sprite.layers[0].cels[0].clone(), Arc::new(Image::from_pixels(20, 20, pixels(9)))]);
    sprite.frames.push(Frame::default());
    let again = open(&encode_gif(&sprite, &[0, 1], &GifOptions::default()).unwrap());
    assert!(!again.is_indexed());
    assert_eq!(again.frames().len(), 2);
}

/// A GIF of 3×1 pixels with four colors. Each picture has its position, its
/// numbers, how it goes away and which number is clear.
fn gif(pictures: &[(u8, &[u8], u8, Option<u8>)]) -> Vec<u8> {
    let mut out = b"GIF89a\x03\0\x01\0\x81\0\0".to_vec();
    out.extend([0, 0, 0, 255, 0, 0, 0, 0, 255, 0, 255, 0]);
    for (x, numbers, disposal, clear) in pictures {
        out.extend([0x21, 0xF9, 4, disposal << 2 | u8::from(clear.is_some()), 5, 0, clear.unwrap_or(0), 0]);
        out.extend([0x2C, *x, 0, 0, 0, numbers.len() as u8, 0, 1, 0, 0, 2]);
        let data = weezl::encode::Encoder::new(weezl::BitOrder::Lsb, 2).encode(numbers).unwrap();
        out.push(data.len() as u8);
        out.extend(data);
        out.push(0);
    }
    out.push(0x3B);
    out
}

#[test]
fn pictures_of_a_gif_go_away_as_they_say() {
    let numbers = |pictures: &[(u8, &[u8], u8, Option<u8>)]| -> Vec<Vec<Option<usize>>> {
        let sprite = open(&gif(pictures));
        let row = |frame| (0..3).map(|x| sprite.index_at(0, frame, x, 0)).collect();
        (0..sprite.frames().len()).map(row).collect()
    };
    let all: &[u8] = &[1, 2, 3];
    // They stay, except for what is clear.
    let kept = numbers(&[(0, all, 1, Some(0)), (1, &[0, 1], 0, Some(0)), (0, &[2], 1, None)]);
    assert_eq!(kept, [[Some(1), Some(2), Some(3)], [Some(1), Some(2), Some(1)], [Some(2), Some(2), Some(1)]]);
    // Only the part with the picture is cleared.
    let cleared = numbers(&[(0, all, 1, Some(0)), (1, &[1], 2, Some(0)), (0, &[0], 1, Some(0))]);
    assert_eq!(cleared[1..], [[Some(1), Some(1), Some(3)], [Some(1), None, Some(3)]]);
    // Back to what was there.
    let undone = numbers(&[(0, all, 1, Some(0)), (1, &[1, 1], 3, None), (0, &[0], 1, Some(0))]);
    assert_eq!(undone[1..], [[Some(1), Some(1), Some(1)], [Some(1), Some(2), Some(3)]]);
    // What goes past the edge does not matter.
    let past = numbers(&[(0, all, 1, Some(0)), (2, &[1, 1, 1], 1, None)]);
    assert_eq!(past[1], [Some(1), Some(2), Some(1)]);
    // A picture without anything clear has a background with a color.
    let solid = open(&gif(&[(0, &[1], 2, None), (1, &[2], 1, None)]));
    let black = Some([0, 0, 0, 255]);
    assert_eq!([0, 1, 2].map(|x| solid.color_at(1, x, 0)), [black, Some(BLUE), black]);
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
fn huge_images_are_refused() {
    let huge = |result: Result<(ImageFormat, Loaded)>| matches!(result, Err(ImageError::TooLarge { .. }));
    assert!(huge(decode_image(&bmp(24, 0, (5000, 2), &[], &[]), "")));
    assert!(huge(decode_image(&bmp(24, 0, (i32::MAX, i32::MIN), &[], &[]), "")));
    assert!(huge(decode_image(b"qoif\xFF\xFF\xFF\xFF\xFF\xFF\xFF\xFF\x04\0", "")));
    assert!(huge(decode_image(&[0, 0, 2, 0, 0, 0, 0, 0, 0, 0, 0, 0, 255, 255, 255, 255, 32, 0], "tga")));
    let mut wide = gif(&[(0, &[1], 1, None)]);
    wide[7] = 0x20;
    assert!(huge(decode_image(&wide, "")));

    // Small files that would need a lot of memory.
    let mut long = gif(&vec![(0, &[1][..], 2, Some(0)); 40]);
    long[6..10].copy_from_slice(&[0, 16, 0, 16]);
    assert_eq!(decode_image(&long, "").unwrap_err(), ImageError::TooLong);
    assert!(decode_still(&long, "").is_ok());
    // Frames in which nothing happens cost nothing.
    let mut still = gif(&vec![(0, &[1][..], 1, None); 40]);
    still[6..10].copy_from_slice(&[0, 16, 0, 16]);
    assert_eq!(open(&still).frames().len(), 40);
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
