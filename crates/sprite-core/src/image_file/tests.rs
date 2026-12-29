use super::*;
use crate::{Color, Document, GifOptions, PixelShape, encode_gif};

const RED: Color = [255, 0, 0, 255];
const BLUE: Color = [0, 0, 255, 255];
const FAINT: Color = [10, 200, 30, 90];

/// 8×8 pixels in one color, more or less.
const JPEG: &str = "ffd8ffe000104a46494600010100000100010000ffdb0043000d090a0b0a080d0b0a0b0e0e0d0f13201513121213271c1e17202e\
    2931302e292d2c333a4a3e333646372c2d405741464c4e525352323e5a615a50604a51524fffdb0043010e0e0e131113261515264f352d354f4f4f4f\
    4f4f4f4f4f4f4f4f4f4f4f4f4f4f4f4f4f4f4f4f4f4f4f4f4f4f4f4f4f4f4f4f4f4f4f4f4f4f4f4f4f4f4f4f4f4f4f4f4f4fffc00011080008000803\
    012200021101031101ffc4001500010100000000000000000000000000000005ffc40014100100000000000000000000000000000000ffc400150101\
    0100000000000000000000000000000506ffc40014110100000000000000000000000000000000ffda000c03010002110311003f008c00d573ffd9";

fn hex(text: &str) -> Vec<u8> {
    let digits: Vec<u8> = text.chars().filter_map(|c| c.to_digit(16)).map(|digit| digit as u8).collect();
    digits.chunks(2).map(|pair| pair[0] << 4 | pair[1]).collect()
}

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
        ("jpg", hex(JPEG)),
        ("webp", animated_webp(&[(RED, 40), (BLUE, 0)])),
        ("gif", encode_gif(artwork().sprite(), &[0], &GifOptions::default()).unwrap()),
        ("pcx", pcx()),
        ("ico", icon(&[(16, 8), (32, 24)])),
        ("bmp", ImageFormat::Bmp.encode(solid().sprite()).unwrap()),
        ("png", ImageFormat::Png.encode(indexed.sprite()).unwrap()),
        ("tga", ImageFormat::Tga.encode(indexed.sprite()).unwrap()),
    ];
    let extension = |format: ImageFormat| format.extensions()[0];
    let order = [0, 1, 2, 3];
    let moving = ImageFormat::ALL.into_iter().filter(|format| format.can_export_animation());
    let options = AnimationOptions::default();
    files.extend(moving.map(|format| (extension(format), format.export_animation(animation().sprite(), &order, &options).unwrap())));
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
    assert_eq!(ImageFormat::Jpeg.encode(doc.sprite()), Err(ImageError::CannotWrite(ImageFormat::Jpeg)));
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

fn icon(sizes: &[(u8, u16)]) -> Vec<u8> {
    let mut out = vec![0, 0, 1, 0, sizes.len() as u8, 0];
    let mut pictures: Vec<u8> = Vec::new();
    for (size, bits) in sizes {
        let (side, start) = (usize::from(*size), 6 + sizes.len() * 16 + pictures.len());
        let palette: &[Color] = if *bits == 8 { &[RED, BLUE] } else { &[] };
        // The upper half is transparent.
        let row = side * usize::from(*bits / 8);
        let mut data = vec![1; row * side];
        data.extend((0..side).flat_map(|y| [if y < side / 2 { 0 } else { 255 }; 4]));
        let picture = &bmp(*bits, 0, (side as i32, side as i32 * 2), palette, &data)[14..];
        out.extend([*size, *size, 0, 0, 1, 0]);
        out.extend(bits.to_le_bytes());
        out.extend((picture.len() as u32).to_le_bytes());
        out.extend((start as u32).to_le_bytes());
        pictures.extend(picture);
    }
    out.extend(pictures);
    out
}

#[test]
fn the_largest_picture_of_an_icon_is_opened() {
    let sprite = open(&icon(&[(8, 24), (32, 24), (16, 8)]));
    assert_eq!((sprite.width(), sprite.height()), (32, 32));
    let image = sprite.flatten(0);
    assert_eq!((image.get(5, 15), image.get(5, 16)), (Some(TRANSPARENT), Some([1, 1, 1, 255])));
    let sprite = open(&icon(&[(16, 8)]));
    assert!(sprite.is_indexed());
    assert_eq!((sprite.color_at(0, 3, 7), sprite.color_at(0, 3, 8)), (Some(TRANSPARENT), Some(BLUE)));
    // Large ones are PNG files.
    let png = ImageFormat::Png.encode(artwork().sprite()).unwrap();
    let mut bytes = vec![0, 0, 1, 0, 1, 0, 0, 0, 0, 0, 1, 0, 32, 0];
    bytes.extend((png.len() as u32).to_le_bytes());
    bytes.extend([22, 0, 0, 0]);
    bytes.extend(png);
    assert_eq!(open(&bytes).flatten(0), artwork().sprite().flatten(0));
}

#[test]
fn all_pictures_of_an_icon_are_frames() {
    let sizes = |bytes: &[u8]| {
        let sprite = open(bytes);
        let regions = (0..sprite.frames().len()).map(|frame| sprite.flatten(frame).painted_region().unwrap());
        // The upper half of each is empty.
        regions.map(|region| (region.x, region.y, region.width, region.height)).collect::<Vec<_>>()
    };
    let bytes = icon(&[(8, 24), (32, 24), (16, 8)]);
    assert_eq!(sizes(&bytes), [(0, 16, 32, 16), (0, 8, 16, 8), (0, 4, 8, 4)]);
    assert!(!open(&bytes).is_indexed());
    assert!(open(&icon(&[(8, 8), (16, 8)])).is_indexed());
    assert_eq!(decode_still(&bytes, "").unwrap().frames().len(), 1);

    // One that can't be read does not hide the others.
    let mut damaged = bytes.clone();
    let start = usize::from(damaged[6 + 12]);
    damaged[start..start + 40].fill(255);
    let loaded = decode_image(&damaged, "").unwrap().1;
    assert_eq!((loaded.sprite.frames().len(), loaded.unsupported), (2, vec!["pictures that are damaged"]));
    // Many small entries for the same large picture.
    let mut huge = vec![0, 0, 1, 0, 100, 0];
    let png = ImageFormat::Png.encode(&Sprite::new(4096, 4096)).unwrap();
    for _ in 0..100 {
        huge.extend([0, 0, 0, 0, 1, 0, 32, 0]);
        huge.extend((png.len() as u32).to_le_bytes());
        huge.extend((6 + 1600_u32).to_le_bytes());
    }
    huge.extend(png);
    assert_eq!(decode_image(&huge, "").unwrap_err(), ImageError::TooLong);
}

#[test]
fn icons_come_back() {
    let options = WriteOptions::default();
    let mut indexed = artwork();
    // Faint colors would not fit in a palette there.
    indexed.stamp(12, 6, 1, RED);
    indexed.commit();
    indexed.convert_to_indexed();
    for (sprite, is_indexed) in [(artwork().sprite(), false), (indexed.sprite(), true)] {
        let bytes = ImageFormat::Ico.export(sprite, &options).unwrap();
        let again = open(&bytes);
        assert_eq!((again.flatten(0), again.is_indexed()), (sprite.flatten(0), is_indexed));
    }
    // Large ones are PNG files inside.
    let large = AnimationOptions { scale: 13, ..AnimationOptions::default() };
    let doc = animation();
    for options in [large, AnimationOptions::default()] {
        let bytes = ImageFormat::Ico.export_animation(doc.sprite(), &[0, 1, 2, 3], &options).unwrap();
        let again = open(&bytes);
        assert_eq!((again.frames().len(), again.width()), (4, 6 * options.scale));
        for frame in 0..4 {
            assert_eq!(again.color_at(frame, frame as i32 * options.scale as i32, options.scale as i32), Some(RED));
        }
    }
    let size = |width| ImageFormat::Ico.export(&Sprite::new(width, 1), &options);
    assert_eq!(open(&size(256).unwrap()).width(), 256);
    assert!(size(257).unwrap_err().to_string().contains("256 × 256"));
}

/// 3×2 pixels with a palette of 256 colors.
fn pcx() -> Vec<u8> {
    let mut out = vec![10, 5, 1, 8, 0, 0, 0, 0, 2, 0, 1, 0];
    out.resize(65, 0);
    out.extend([1, 4, 0, 1, 0]);
    out.resize(128, 0);
    // The last one is higher than what marks runs.
    out.extend([0xC2, 7, 1, 0, 0xC1, 200, 0xC3, 0]);
    out.push(12);
    out.extend((0..=255).flat_map(|i| [i, 0, 255 - i]));
    out
}

#[test]
fn pcx_with_and_without_planes() {
    let sprite = open(&pcx());
    let image = sprite.flatten(0);
    assert_eq!(image.pixels()[..4], [[7, 0, 248, 255], [7, 0, 248, 255], [1, 0, 254, 255], [200, 0, 55, 255]]);

    let mut bytes = pcx();
    bytes.truncate(128);
    bytes[65] = 3;
    bytes.extend((0..2 * 3 * 4).map(|i| i * 2));
    let image = open(&bytes).flatten(0);
    assert_eq!((image.get(0, 0), image.get(2, 1)), (Some([0, 8, 16, 255]), Some([28, 36, 44, 255])));
}

#[test]
fn pcx_comes_back_with_a_background() {
    let options = WriteOptions { background: [20, 210, 200, 9], ..WriteOptions::default() };
    let mut indexed = artwork();
    indexed.convert_to_indexed();
    for (sprite, is_indexed) in [(artwork().sprite(), false), (indexed.sprite(), true)] {
        let bytes = ImageFormat::Pcx.export(sprite, &options).unwrap();
        let again = open_as(&bytes, ImageFormat::Pcx);
        assert_eq!(again.flatten(0), sprite.flatten(0).on_background(options.background));
        assert_eq!(again.is_indexed(), is_indexed);
    }
    // Everything has its old number, also what was transparent.
    let sprite = indexed.sprite();
    let ColorMode::Indexed { transparent } = sprite.color_mode() else { unreachable!() };
    let again = open(&ImageFormat::Pcx.export(sprite, &options).unwrap());
    assert_eq!(again.index_at(0, 0, 18, 6), Some(transparent.into()));
    assert_eq!(again.index_at(0, 0, 3, 0), sprite.index_at(0, 0, 3, 0));
    assert_eq!(again.palette()[usize::from(transparent)], [20, 210, 200, 255]);
    // Long runs, and a width that is not even.
    let image = Image::from_pixels(201, 2, vec![[200, 0, 255, 255]; 402]);
    let bytes = ImageFormat::Pcx.export(&Sprite::from_image(image.clone()), &options).unwrap();
    assert_eq!(open(&bytes).flatten(0), image);
}

fn chunk(name: &[u8; 4], content: &[u8]) -> Vec<u8> {
    let mut out = name.to_vec();
    out.extend((content.len() as u32).to_le_bytes());
    out.extend(content);
    out.resize(out.len().next_multiple_of(2), 0);
    out
}

/// 4×4 pixels, each frame in one color.
fn animated_webp(frames: &[(Color, u8)]) -> Vec<u8> {
    let mut content = b"WEBP".to_vec();
    content.extend(chunk(b"VP8X", &[0b1_0010, 0, 0, 0, 3, 0, 0, 3, 0, 0]));
    content.extend(chunk(b"ANIM", &[0; 6]));
    for (color, duration) in frames {
        let mut still = Vec::new();
        let encoder = image_webp::WebPEncoder::new(&mut still);
        encoder.encode(&color.repeat(16), 4, 4, image_webp::ColorType::Rgba8).unwrap();
        let mut frame = vec![0, 0, 0, 0, 0, 0, 3, 0, 0, 3, 0, 0, *duration, 0, 0, 0];
        // After the header of the file.
        frame.extend(&still[12..]);
        content.extend(chunk(b"ANMF", &frame));
    }
    chunk(b"RIFF", &content)
}

fn durations(sprite: &Sprite) -> Vec<u16> {
    sprite.frames().iter().map(|frame| frame.duration_ms).collect()
}

#[test]
fn animated_webp_has_frames() {
    let sprite = open(&animated_webp(&[(RED, 40), (BLUE, 0), (BLUE, 7)]));
    assert_eq!(durations(&sprite), [40, 100, 7]);
    let colors = [0, 1, 2].map(|frame| sprite.color_at(frame, 3, 3).unwrap());
    assert_eq!(colors, [RED, BLUE, BLUE]);
    assert_eq!(decode_still(&animated_webp(&[(RED, 40), (BLUE, 0)]), "").unwrap().frames().len(), 1);
}

#[test]
fn jpeg_is_opaque() {
    let sprite = open(&hex(JPEG));
    assert_eq!((sprite.width(), sprite.height()), (8, 8));
    let [r, g, b, a] = sprite.color_at(0, 4, 4).unwrap();
    assert!(r.abs_diff(200) < 9 && g.abs_diff(40) < 9 && b.abs_diff(30) < 9 && a == 255);
}

#[test]
fn jpeg_quality() {
    let pixels: Vec<Color> = (0..37 * 21).map(|i| [(i % 37 * 6) as u8, (i / 37 * 12) as u8, (i * 7 % 256) as u8, 255]).collect();
    let sprite = Sprite::from_image(Image::from_pixels(37, 21, pixels.clone()));
    let write = |quality: u8| ImageFormat::Jpeg.export(&sprite, &WriteOptions { quality, ..WriteOptions::default() }).unwrap();
    // How far off the colors are, all together.
    let distance = |bytes: &[u8]| -> u64 {
        let image = open(bytes).flatten(0);
        assert_eq!((image.width(), image.height()), (37, 21));
        let channels = image.pixels().as_flattened().iter().zip(pixels.as_flattened());
        channels.map(|(a, b)| u64::from(a.abs_diff(*b))).sum()
    };
    let files = [0, 10, 50, 90, 100].map(write);
    assert_eq!(files[0], write(1));
    assert!(files.is_sorted_by_key(Vec::len));
    assert!(files.iter().map(|file| std::cmp::Reverse(distance(file))).is_sorted());
    assert!(distance(&files[4]) < 37 * 21 * 4);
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
fn interlaced_gifs_come_back() {
    let doc = animation();
    let sprite = doc.sprite();
    for scale in [1, 5] {
        let options = GifOptions { interlaced: true, scale, ..GifOptions::default() };
        let bytes = encode_gif(sprite, &[0, 1, 2, 3], &options).unwrap();
        let plain = encode_gif(sprite, &[0, 1, 2, 3], &GifOptions { interlaced: false, ..options }).unwrap();
        assert_ne!(bytes, plain);
        assert_eq!(open(&bytes), open(&plain));
        assert_eq!(open(&bytes).flatten(3), crate::scaling::nearest(&sprite.flatten(3), 6 * scale, 4 * scale));
    }
}

#[test]
fn exported_webp_comes_back() {
    let doc = animation();
    let sprite = doc.sprite();
    let write = |order: &[usize], options: AnimationOptions| ImageFormat::WebP.export_animation(sprite, order, &options).unwrap();
    let bytes = write(&[0, 1, 2, 2, 3], AnimationOptions::default());
    let again = open(&bytes);
    assert_eq!(durations(&again), [50, 100, 150, 150, 200]);
    for (place, frame) in [0, 1, 2, 2, 3].into_iter().enumerate() {
        assert_eq!(again.flatten(place), sprite.flatten(frame), "frame {frame}");
    }
    // How often it plays is after the color of the background.
    let plays = |bytes: &[u8]| {
        let start = bytes.windows(4).position(|name| name == b"ANIM").unwrap();
        bytes[start + 12]
    };
    assert_eq!(plays(&bytes), 0);
    let options = AnimationOptions { loops: false, scale: 3, shape: PixelShape::High, ..Default::default() };
    let bytes = write(&[3, 0], options);
    assert_eq!(plays(&bytes), 1);
    let again = open(&bytes);
    assert_eq!((again.width(), again.height()), (18, 24));
    for (place, frame) in [3, 0].into_iter().enumerate() {
        assert_eq!(again.flatten(place), crate::scaling::nearest(&sprite.flatten(frame), 18, 24));
    }

    let huge = AnimationOptions { scale: u32::MAX, ..Default::default() };
    assert!(ImageFormat::WebP.export_animation(sprite, &[0], &huge).is_err());
    assert!(ImageFormat::WebP.export_animation(sprite, &[], &options).is_err());
    assert!(ImageFormat::Png.export_animation(sprite, &[0], &options).is_err());
}

#[test]
fn exported_flc_comes_back() {
    let doc = animation();
    let mut indexed = Document::from_sprite(doc.sprite().clone());
    indexed.convert_to_indexed();
    let background = [9, 80, 70, 255];
    let write = WriteOptions { background, ..WriteOptions::default() };
    for sprite in [doc.sprite(), indexed.sprite()] {
        for scale in [1, 7] {
            let options = AnimationOptions { scale, write, ..AnimationOptions::default() };
            let bytes = ImageFormat::Flic.export_animation(sprite, &[0, 1, 1, 2, 3], &options).unwrap();
            let again = open_as(&bytes, ImageFormat::Flic);
            // Frames that look the same become one.
            assert_eq!(durations(&again), [50, 200, 150, 200]);
            assert!(again.is_indexed());
            for frame in 0..4 {
                let expected = sprite.flatten(frame).on_background(background);
                assert_eq!(again.flatten(frame), crate::scaling::nearest(&expected, 6 * scale, 4 * scale));
            }
        }
    }
    let options = AnimationOptions { write, ..AnimationOptions::default() };
    let again = open(&ImageFormat::Flic.export_animation(indexed.sprite(), &[0], &options).unwrap());
    let palette = indexed.sprite().palette();
    assert_eq!(again.palette()[1..palette.len()], palette[1..]);
    assert_eq!(again.palette()[0], background);
}

#[test]
fn flc_with_many_colors_has_several_palettes() {
    let pixels = |blue: u8| (0..200).map(|i| [(i % 20) as u8 * 5, (i / 20) as u8 * 5, blue, 255]).collect();
    let mut sprite = Sprite::from_image(Image::from_pixels(20, 10, pixels(0)));
    sprite.layers[0].cels = Cels::of(vec![sprite.layers[0].cels[0].clone(), Arc::new(Image::from_pixels(20, 10, pixels(9)))]);
    sprite.frames.push(Frame::default());
    let again = open(&ImageFormat::Flic.export_animation(&sprite, &[0, 1], &AnimationOptions::default()).unwrap());
    assert!(!again.is_indexed());
    assert_eq!([0, 1].map(|frame| again.flatten(frame)), [0, 1].map(|frame| sprite.flatten(frame)));
}

#[test]
fn lossy_webp_keeps_the_transparency() {
    let sprite = artwork().sprite().clone();
    let write = |quality: u8, lossless: bool| {
        let options = WriteOptions { quality, lossless, ..WriteOptions::default() };
        let still = ImageFormat::WebP.export(&sprite, &options).unwrap();
        let options = AnimationOptions { write: options, ..AnimationOptions::default() };
        let moving = ImageFormat::WebP.export_animation(&sprite, &[0, 0], &options).unwrap();
        assert_eq!(open(&moving).flatten(1), open(&still).flatten(0));
        open(&still).flatten(0)
    };
    let exact = sprite.flatten(0);
    assert_eq!(write(1, true), exact);
    for quality in [0, 80, 200] {
        let image = write(quality, false);
        assert_ne!(image, exact);
        assert!(std::iter::zip(image.pixels(), exact.pixels()).all(|(a, b)| a[3] == b[3]));
    }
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

    let mut flic = ImageFormat::Flic.export_animation(animation().sprite(), &[0], &AnimationOptions::default()).unwrap();
    flic[9] = 0x20;
    assert!(huge(decode_image(&flic, "")));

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

mod color_profiles {
    use super::*;
    use crate::{ColorProfile, IccProfile, profile_conversion::tests::{display_p3, linear_gray}};

    /// As numbers of Display P3, which is what plain red is in sRGB.
    const RED_IN_P3: Color = [234, 51, 35, 255];

    fn sprite(profile: ColorProfile) -> Sprite {
        let mut doc = Document::new(3, 2);
        doc.flood_fill(0, 0, RED_IN_P3);
        doc.commit();
        let mut sprite = doc.sprite().clone();
        sprite.set_color_profile(profile);
        sprite
    }

    fn gray(profile: ColorProfile) -> Sprite {
        let mut doc = Document::from_sprite(sprite(ColorProfile::Srgb));
        doc.convert_to_gray(crate::ToGray::Luminance);
        let mut sprite = doc.sprite().clone();
        sprite.set_color_profile(profile);
        sprite
    }

    fn open(bytes: &[u8]) -> Loaded {
        decode_image(bytes, "").unwrap().1
    }

    fn corner(sprite: &Sprite) -> Color {
        sprite.color_at(0, 0, 0).unwrap()
    }

    #[test]
    fn some_formats_have_them() {
        let options = WriteOptions { quality: 100, ..WriteOptions::default() };
        for format in [ImageFormat::Png, ImageFormat::Jpeg, ImageFormat::WebP] {
            for profile in [display_p3(), ColorProfile::Icc(IccProfile::new(b"broken".to_vec()))] {
                let loaded = open(&format.export(&sprite(profile.clone()), &options).unwrap());
                assert_eq!((loaded.sprite.color_profile(), loaded.has_profile), (&profile, true), "{format:?}");
                assert!(crate::clip::close(corner(&loaded.sprite), RED_IN_P3, 3), "{format:?}");
            }
        }
        let animation = AnimationOptions::default();
        let bytes = ImageFormat::WebP.export_animation(&sprite(display_p3()), &[0, 0], &animation).unwrap();
        assert_eq!(open(&bytes).sprite.color_profile(), &display_p3());
    }

    #[test]
    fn a_long_profile_takes_several_parts() {
        let long = ColorProfile::Icc(IccProfile::new((0..200_000_u32).map(|i| (i * 7 / 3) as u8).collect()));
        let loaded = open(&ImageFormat::Jpeg.export(&sprite(long.clone()), &WriteOptions::default()).unwrap());
        assert_eq!(loaded.sprite.color_profile(), &long);
    }

    #[test]
    fn others_get_the_colors_in_srgb() {
        let sprite = sprite(display_p3());
        for format in [ImageFormat::Bmp, ImageFormat::Tga, ImageFormat::Qoi, ImageFormat::Ico, ImageFormat::Pcx] {
            assert!(!format.can_hold(&sprite));
            let bytes = format.export(&sprite, &WriteOptions::default()).unwrap();
            let loaded = decode_image(&bytes, format.extensions()[0]).unwrap().1.sprite;
            assert!(crate::clip::close(corner(&loaded), [255, 0, 0, 255], 1), "{format:?}");
        }
        let gif = open(&crate::encode_gif(&sprite, &[0], &crate::GifOptions::default()).unwrap());
        assert!(crate::clip::close(corner(&gif.sprite), [255, 0, 0, 255], 1));
        assert!(!gif.has_profile && gif.sprite.color_profile() == &ColorProfile::Srgb);
        // Also the color that is put behind.
        let blue = conversion_to_p3([0, 0, 255, 255]);
        let mut empty = Sprite::new(2, 2);
        empty.set_color_profile(display_p3());
        let bytes = ImageFormat::Pcx.export(&empty, &WriteOptions { background: blue, ..WriteOptions::default() }).unwrap();
        assert!(crate::clip::close(corner(&open(&bytes).sprite), [0, 0, 255, 255], 2));
    }

    fn conversion_to_p3(color: Color) -> Color {
        let conversion = crate::ProfileConversion::new(&ColorProfile::Srgb, &display_p3(), false);
        conversion.unwrap().unwrap().color(color)
    }

    #[test]
    fn plain_colors_are_saved_without_a_word_about_them() {
        let image = Sprite::new(4, 4).flatten(0);
        for profile in [ColorProfile::None, ColorProfile::Srgb] {
            let mut sprite = Sprite::new(4, 4);
            sprite.set_color_profile(profile);
            assert!(ImageFormat::Png.can_hold(&sprite) && ImageFormat::Qoi.can_hold(&sprite));
            assert_eq!(ImageFormat::Png.encode(&sprite).unwrap(), encode_png(&image).unwrap());
        }
        let loaded = open(&encode_png(&image).unwrap());
        assert_eq!((loaded.sprite.color_profile(), loaded.has_profile), (&ColorProfile::Srgb, false));
        assert!(open(&ImageFormat::Qoi.encode(&Sprite::new(4, 4)).unwrap()).has_profile);
    }

    #[test]
    fn png_has_other_words_for_them() {
        let with = |parts: &[(png::chunk::ChunkType, Vec<u8>)]| {
            let mut out = Vec::new();
            let mut writer = png::Encoder::new(&mut out, 1, 1).write_header().unwrap();
            parts.iter().for_each(|(kind, data)| writer.write_chunk(*kind, data).unwrap());
            writer.write_image_data(&[90]).unwrap();
            writer.finish().unwrap();
            let loaded = open(&out);
            (loaded.sprite.color_profile().clone(), loaded.has_profile)
        };
        use png::chunk::{cHRM, gAMA, sRGB};
        let numbers = |numbers: &[u32]| numbers.iter().flat_map(|number| number.to_be_bytes()).collect::<Vec<u8>>();
        let usual = numbers(&[31270, 32900, 64000, 33000, 30000, 60000, 15000, 6000]);
        let p3 = numbers(&[31270, 32900, 68000, 32000, 26500, 69000, 15000, 6000]);
        assert_eq!(with(&[(sRGB, vec![0])]), (ColorProfile::Srgb, true));
        assert_eq!(with(&[(gAMA, numbers(&[45455])), (cHRM, usual.clone())]), (ColorProfile::Srgb, true));
        assert_eq!(with(&[(gAMA, numbers(&[100_000])), (cHRM, usual)]), (ColorProfile::Gamma(65536), true));
        assert_eq!(with(&[(gAMA, numbers(&[45455]))]), (ColorProfile::Gamma(144_178), true));
        let (own, has_profile) = with(&[(cHRM, p3)]);
        assert!(has_profile && crate::ProfileConversion::new(&own, &display_p3(), false).unwrap().is_none());
        // Nonsense is the same as nothing.
        assert_eq!(with(&[(cHRM, numbers(&[0; 8]))]), (ColorProfile::Srgb, false));
        assert_eq!(with(&[(cHRM, numbers(&[33000; 8]))]), (ColorProfile::Srgb, false));
        assert_eq!(with(&[(gAMA, numbers(&[0]))]), (ColorProfile::Srgb, false));

        for gamma in [65536, 144_179, 117_965, 235_930] {
            let sprite = sprite(ColorProfile::Gamma(gamma));
            let bytes = ImageFormat::Png.encode(&sprite).unwrap();
            let ColorProfile::Gamma(read) = *open(&bytes).sprite.color_profile() else { panic!() };
            assert!(read.abs_diff(gamma) <= 3, "{read} {gamma}");
            // The others only know profiles.
            let jpeg = ImageFormat::Jpeg.export(&sprite, &WriteOptions::default()).unwrap();
            assert!(open(&jpeg).sprite.color_profile().check(false).is_ok());
        }
    }

    #[test]
    fn grays_have_profiles_of_their_own() {
        let sprite = gray(linear_gray());
        let loaded = open(&ImageFormat::Png.encode(&sprite).unwrap());
        assert_eq!((loaded.sprite.color_profile(), loaded.sprite.is_gray()), (&linear_gray(), true));
        // JPEG files have colors here, and those need a profile for colors.
        let options = WriteOptions { quality: 100, ..WriteOptions::default() };
        let jpeg = open(&ImageFormat::Jpeg.export(&sprite, &options).unwrap()).sprite;
        assert_eq!(jpeg.color_profile(), &ColorProfile::Srgb);
        assert!(corner(&jpeg)[0] > corner(&sprite)[0] + 40);
        // The other way round, a PNG has to have colors.
        let sprite = gray(display_p3());
        assert!(!ImageFormat::Png.can_hold(&sprite));
        let png = open(&ImageFormat::Png.export(&sprite, &options).unwrap()).sprite;
        assert_eq!((png.color_profile(), png.is_gray(), corner(&png)), (&display_p3(), false, corner(&sprite)));
        // A gray picture in a file of colors, with a profile for grays.
        let bytes = super::super::jpeg_writer::encode(&[[128, 128, 128, 255]; 64], 8, 8, 100, match &linear_gray() {
            ColorProfile::Icc(profile) => profile.bytes(),
            _ => panic!(),
        });
        let loaded = open(&bytes);
        assert!(loaded.has_profile && loaded.sprite.color_profile() == &ColorProfile::Srgb);
        assert!(crate::clip::close(corner(&loaded.sprite), [188, 188, 188, 255], 2));
    }
}
