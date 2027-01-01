//! Animation in PNG files. Each frame is only the part that is not the same as
//! before.

use std::{collections::HashMap, io::Cursor, sync::Arc};

use png::{BlendOp, DisposeOp};

use super::{
    ImageError, MAX_PIXELS, Result, animated_sprite, checked, indexed_sprite, transparent_entry,
    webp_writer::{changed, part},
    writing::Animated,
};
use crate::{
    BlendMode, Color, ColorMode, Frame, Image, MAX_FRAMES, Pixel, PngError, Region, Sprite, TRANSPARENT, blend::blend,
    color_mode::index_pixel, gray::gray_palette, png_io,
};

/// What the pixels of a file are.
enum Kind {
    Colors,
    Grays,
    /// Numbers of palette entries.
    Numbers(Vec<Color>),
}

/// The frames of a PNG that has an animation, and whether some of them are
/// damaged and left out.
pub(super) fn decode(bytes: &[u8]) -> Result<(Sprite, bool)> {
    // A palette can't have the colors that come from covering others with faint ones.
    match read(bytes, true)? {
        Some(found) => Ok(found),
        None => read(bytes, false)?.ok_or(ImageError::Damaged),
    }
}

/// `None` if a palette should be kept, but does not have all colors.
fn read(bytes: &[u8], keep_palette: bool) -> Result<Option<(Sprite, bool)>> {
    let failed = |error| ImageError::from(PngError::Decode(error));
    let mut decoder = png::Decoder::new(Cursor::new(bytes));
    let indexed = decoder.read_header_info().map_err(failed)?.color_type == png::ColorType::Indexed;
    decoder.set_transformations(if indexed && keep_palette {
        png::Transformations::IDENTITY
    } else {
        png::Transformations::EXPAND | png::Transformations::ALPHA | png::Transformations::STRIP_16
    });
    let mut reader = decoder.read_info().map_err(failed)?;
    let info = reader.info();
    let (width, height) = checked(info.width, info.height)?;
    let count = info.animation_control().map_or(1, |control| control.num_frames) as usize;
    if count > MAX_FRAMES {
        return Err(ImageError::TooLong);
    }
    let (bits, interlaced) = (info.bit_depth as usize, info.interlaced);
    let kind = match reader.output_color_type().0 {
        png::ColorType::Indexed => Kind::Numbers(png_io::palette_of(info)),
        png::ColorType::GrayscaleAlpha => Kind::Grays,
        _ => Kind::Colors,
    };
    let clear = if let Kind::Numbers(palette) = &kind { transparent_entry(palette) } else { None };
    let pixel = |row: &[u8], x: usize| -> Pixel {
        match kind {
            Kind::Colors => row.as_chunks().0[x],
            Kind::Grays => {
                let [gray, opacity] = row.as_chunks().0[x];
                [gray, gray, gray, opacity]
            }
            Kind::Numbers(_) => match png_io::number_at(row, x, bits) {
                number if clear == Some(number) => TRANSPARENT,
                number => index_pixel(number),
            },
        }
    };

    let mut raw = vec![0; reader.output_buffer_size().ok_or(ImageError::Damaged)?];
    // The picture for programs that know nothing of animation does not have to be
    // one of the frames.
    if reader.info().frame_control().is_none() {
        reader.next_frame(&mut raw).map_err(failed)?;
    }
    let mut shown = vec![TRANSPARENT; width as usize * height as usize];
    let mut frames: Vec<(Arc<Image>, Frame)> = Vec::new();
    let mut total = 0;
    while frames.len() < count {
        let Ok(output) = reader.next_frame(&mut raw) else { break };
        let Some(control) = reader.info().frame_control().copied() else { break };
        // Interlaced ones have rows as long as those of the whole picture.
        let length = if interlaced { raw.len() / height as usize } else { output.line_size };
        // The decoder makes sure that it is within the picture.
        let (left, right) = (control.x_offset as usize, (control.x_offset + control.width) as usize);
        let places = (control.y_offset..control.y_offset + control.height).map(|y| {
            let row = y as usize * width as usize;
            row + left..row + right
        });
        let before = (control.dispose_op == DisposeOp::Previous).then(|| shown.clone());
        for (place, row) in places.clone().zip(raw.chunks_exact(length)) {
            for (x, under) in shown[place].iter_mut().enumerate() {
                let new = pixel(row, x);
                let opacity = match &kind {
                    Kind::Numbers(palette) if new[3] != 0 => palette.get(usize::from(new[0])).map_or(255, |color| color[3]),
                    _ => new[3],
                };
                *under = match opacity {
                    _ if control.blend_op == BlendOp::Source => new,
                    0 => continue,
                    255 => new,
                    _ if under[3] == 0 => new,
                    _ if matches!(kind, Kind::Numbers(_)) => return Ok(None),
                    _ => blend(*under, new, 255, BlendMode::Normal),
                };
            }
        }
        let image = match frames.last() {
            Some((last, _)) if last.pixels() == shown => Arc::clone(last),
            _ => {
                total += shown.len() as u64;
                if total > MAX_PIXELS {
                    return Err(ImageError::TooLong);
                }
                Arc::new(Image::from_pixels(width, height, shown.clone()))
            }
        };
        frames.push((image, Frame { duration_ms: duration(control.delay_num, control.delay_den), ..Frame::default() }));
        match (control.dispose_op, before) {
            (DisposeOp::None, _) => {}
            // There is nothing to go back to before the first one.
            (DisposeOp::Previous, Some(before)) if frames.len() > 1 => shown = before,
            _ => places.for_each(|place| shown[place].fill(TRANSPARENT)),
        }
    }
    if frames.is_empty() {
        return Err(ImageError::Damaged);
    }
    let damaged = frames.len() < count;
    let sprite = match kind {
        Kind::Numbers(palette) => indexed_sprite(frames, palette, clear),
        Kind::Grays => Sprite { color_mode: ColorMode::Gray, palette: gray_palette().into(), ..animated_sprite(frames) },
        Kind::Colors => animated_sprite(frames),
    };
    Ok(Some((sprite, damaged)))
}

/// In milliseconds. Without a duration, it is up to the viewer.
fn duration(number: u16, per_second: u16) -> u16 {
    // That is what 0 stands for.
    let per_second = if per_second == 0 { 100 } else { u32::from(per_second) };
    match (u32::from(number) * 1000 + per_second / 2) / per_second {
        0 if number == 0 => Frame::default().duration_ms,
        duration => duration.clamp(1, u16::MAX.into()) as u16,
    }
}

/// Numbers for the colors of a palette, if it has all of them.
fn as_numbers(image: &Image, numbers: &HashMap<Color, u8>) -> Option<Vec<u8>> {
    let empty = numbers.get(&TRANSPARENT).copied();
    image.pixels().iter().map(|color| if color[3] == 0 { empty } else { numbers.get(color).copied() }).collect()
}

pub(super) fn encode(animated: &Animated<'_>, grays: bool) -> Result<Vec<u8>> {
    // Layers and opacity can make colors that the palette does not have.
    let palette = animated.palette().filter(|palette| !palette.is_empty());
    let numbers = palette.as_ref().map(|palette| {
        // The first of those that are the same.
        let colors = palette.iter().enumerate().rev();
        colors.map(|(number, color)| (if color[3] == 0 { TRANSPARENT } else { *color }, number as u8)).collect::<HashMap<Color, u8>>()
    });
    let indexed = palette.zip(numbers).filter(|(_, numbers)| {
        animated.frames(0.0..0.3).all(|(image, _)| as_numbers(&image, numbers).is_some())
    });

    let failed = |error| ImageError::from(PngError::Encode(error));
    let (width, height) = animated.size;
    let mut out = Vec::new();
    let mut encoder = png::Encoder::new(&mut out, width, height);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.set_color(match &indexed {
        Some(_) => png::ColorType::Indexed,
        None if grays => png::ColorType::GrayscaleAlpha,
        None => png::ColorType::Rgba,
    });
    if let Some((palette, _)) = &indexed {
        png_io::set_palette(&mut encoder, palette);
    }
    encoder.set_animated(animated.durations().len() as u32, u32::from(!animated.loops)).map_err(failed)?;
    let mut writer = encoder.write_header().map_err(failed)?;
    let mut shown: Option<Image> = None;
    let start = if indexed.is_some() { 0.3 } else { 0.0 };
    for (image, duration) in animated.frames(start..1.0) {
        // If it looks the same, a single pixel is put there again.
        let region = match &shown {
            Some(before) => changed(before, &image).unwrap_or(Region { x: 0, y: 0, width: 1, height: 1 }),
            None => Region { x: 0, y: 0, width, height },
        };
        if shown.is_some() {
            writer.reset_frame_position().map_err(failed)?;
            writer.set_frame_dimension(region.width, region.height).map_err(failed)?;
            writer.set_frame_position(region.x, region.y).map_err(failed)?;
        }
        writer.set_frame_delay(duration, 1000).map_err(failed)?;
        let part = part(&image, region);
        let data = match &indexed {
            Some((_, numbers)) => as_numbers(&part, numbers).ok_or(ImageError::Damaged)?,
            None if grays => part.pixels().iter().flat_map(|color| [color[0], color[3]]).collect(),
            None => part.pixels().as_flattened().to_vec(),
        };
        writer.write_image_data(&data).map_err(failed)?;
        shown = Some(image);
    }
    writer.finish().map_err(failed)?;
    Ok(out)
}

#[cfg(test)]
mod tests {
    use std::io::Write as _;

    use flate2::{Compression, Crc, write::ZlibEncoder};

    use super::*;
    use crate::{AnimationOptions, Document, ImageFormat, decode_image, decode_still};

    const RED: Color = [255, 0, 0, 255];
    const BLUE: Color = [0, 0, 255, 255];
    const FAINT: Color = [0, 0, 255, 128];

    type Written = (Region, Vec<u8>, BlendOp, DisposeOp, (u16, u16));

    fn chunk(name: &[u8; 4], content: &[u8]) -> Vec<u8> {
        let named = [&name[..], content].concat();
        let mut sum = Crc::new();
        sum.update(&named);
        [&(content.len() as u32).to_be_bytes()[..], &named, &sum.sum().to_be_bytes()].concat()
    }

    /// The rows of a picture, each after a byte that says they are plain. In seven
    /// rounds if it is interlaced.
    fn packed(region: Region, data: &[u8], interlaced: bool) -> Vec<u8> {
        let (width, height) = (region.width as usize, region.height as usize);
        let bytes = data.len() / (width * height);
        let rounds: &[[usize; 4]] = if interlaced {
            &[[0, 0, 8, 8], [4, 0, 8, 8], [0, 4, 4, 8], [2, 0, 4, 4], [0, 2, 2, 4], [1, 0, 2, 2], [0, 1, 1, 2]]
        } else {
            &[[0, 0, 1, 1]]
        };
        let mut out = ZlibEncoder::new(Vec::new(), Compression::default());
        for [left, top, across, down] in rounds.iter().filter(|round| round[0] < width) {
            for y in (*top..height).step_by(*down) {
                out.write_all(&[0]).unwrap();
                for x in (*left..width).step_by(*across) {
                    let start = (y * width + x) * bytes;
                    out.write_all(&data[start..start + bytes]).unwrap();
                }
            }
        }
        out.finish().unwrap()
    }

    /// A file with whatever can be in one. `still` is a picture of its own in front.
    fn file(size: (u32, u32), kind: u8, more: &[u8], interlaced: bool, still: Option<&[u8]>, frames: &[Written]) -> Vec<u8> {
        let mut out = b"\x89PNG\r\n\x1a\n".to_vec();
        let header = [&size.0.to_be_bytes()[..], &size.1.to_be_bytes(), &[8, kind, 0, 0, u8::from(interlaced)]].concat();
        out.extend(chunk(b"IHDR", &header));
        out.extend(more);
        out.extend(chunk(b"acTL", &[&(frames.len() as u32).to_be_bytes()[..], &[0; 4]].concat()));
        let whole = Region { x: 0, y: 0, width: size.0, height: size.1 };
        if let Some(still) = still {
            out.extend(chunk(b"IDAT", &packed(whole, still, interlaced)));
        }
        let mut count = 0_u32;
        for (index, (region, data, blend, dispose, (number, per_second))) in frames.iter().enumerate() {
            let mut control = count.to_be_bytes().to_vec();
            [region.width, region.height, region.x, region.y].iter().for_each(|number| control.extend(number.to_be_bytes()));
            control.extend([number.to_be_bytes(), per_second.to_be_bytes()].concat());
            control.extend([*dispose as u8, *blend as u8]);
            out.extend(chunk(b"fcTL", &control));
            count += 1;
            let data = packed(*region, data, interlaced);
            if index == 0 && still.is_none() {
                out.extend(chunk(b"IDAT", &data));
            } else {
                out.extend(chunk(b"fdAT", &[&count.to_be_bytes()[..], &data].concat()));
                count += 1;
            }
        }
        out.extend(chunk(b"IEND", &[]));
        out
    }

    fn open(bytes: &[u8]) -> Sprite {
        let loaded = decode_image(bytes, "").unwrap().1;
        assert_eq!(loaded.unsupported, Vec::<&str>::new());
        loaded.sprite
    }

    fn durations(sprite: &Sprite) -> Vec<u16> {
        sprite.frames().iter().map(|frame| frame.duration_ms).collect()
    }

    fn at(x: u32, y: u32, width: u32, height: u32) -> Region {
        Region { x, y, width, height }
    }

    /// The colors of a picture with a single row.
    fn row(sprite: &Sprite, frame: usize) -> Vec<Color> {
        sprite.flatten(frame).pixels().to_vec()
    }

    #[test]
    fn frames_replace_cover_and_go_away() {
        let none = TRANSPARENT;
        let frames = [
            (at(0, 0, 3, 1), [RED, RED, none].concat(), BlendOp::Source, DisposeOp::None, (1, 10)),
            // Covers, but where it is empty nothing happens. Then it goes back.
            (at(1, 0, 2, 1), [FAINT, none].concat(), BlendOp::Over, DisposeOp::Previous, (1, 0)),
            // Replaces, also with nothing. Then its part is cleared.
            (at(0, 0, 2, 1), [none, BLUE].concat(), BlendOp::Source, DisposeOp::Background, (0, 0)),
            (at(2, 0, 1, 1), FAINT.to_vec(), BlendOp::Over, DisposeOp::None, (u16::MAX, 1)),
        ];
        let mixed = blend(RED, FAINT, 255, BlendMode::Normal);
        let looks = [[RED, RED, none], [RED, mixed, none], [none, BLUE, none], [none, none, FAINT]];
        for still in [None, Some(BLUE.repeat(3))] {
            let sprite = open(&file((3, 1), 6, &[], false, still.as_deref(), &frames));
            assert_eq!([0, 1, 2, 3].map(|frame| row(&sprite, frame)), looks);
            assert_eq!(durations(&sprite), [100, 10, 100, u16::MAX]);
        }
        // Small pictures of files show the one that is meant for that.
        let bytes = file((3, 1), 6, &[], false, Some(&BLUE.repeat(3)), &frames);
        assert_eq!(row(&decode_still(&bytes, "").unwrap(), 0), [BLUE; 3]);
    }

    #[test]
    fn palettes_are_kept_unless_colors_mix() {
        let palette = [RED, TRANSPARENT, BLUE, FAINT];
        let colors: Vec<u8> = palette.iter().flat_map(|color| color[..3].to_vec()).collect();
        let more = [chunk(b"PLTE", &colors), chunk(b"tRNS", &palette.map(|color| color[3]))].concat();
        let write = |second: [u8; 3]| {
            let frames = [
                (at(0, 0, 3, 1), vec![0, 1, 2], BlendOp::Source, DisposeOp::None, (1, 10)),
                (at(0, 0, 3, 1), second.to_vec(), BlendOp::Over, DisposeOp::None, (1, 10)),
            ];
            file((3, 1), 3, &more, false, None, &frames)
        };
        let sprite = open(&write([2, 3, 1]));
        assert_eq!((sprite.color_mode(), sprite.palette()), (ColorMode::Indexed { transparent: 1 }, &palette[..]));
        assert_eq!([0, 1].map(|frame| row(&sprite, frame)), [[RED, TRANSPARENT, BLUE], [BLUE, FAINT, BLUE]]);
        let sprite = open(&write([3, 1, 1]));
        assert!(!sprite.is_indexed());
        assert_eq!(row(&sprite, 1), [blend(RED, FAINT, 255, BlendMode::Normal), TRANSPARENT, BLUE]);
    }

    #[test]
    fn interlaced_parts() {
        let color = |x: u32, y: u32| [x as u8 * 20, y as u8 * 20, 7, 255];
        let first: Vec<u8> = (0..9 * 11).flat_map(|i| color(i % 9, i / 9)).collect();
        let second: Vec<u8> = (0..5 * 6).flat_map(|i| color(i / 5 + 3, i % 5 + 1)).collect();
        let frames = [
            (at(0, 0, 9, 11), first, BlendOp::Source, DisposeOp::None, (1, 10)),
            (at(3, 4, 5, 6), second, BlendOp::Source, DisposeOp::None, (1, 10)),
        ];
        let [interlaced, plain] = [true, false].map(|interlaced| open(&file((9, 11), 6, &[], interlaced, None, &frames)));
        assert!(interlaced == plain);
        assert_eq!(plain.color_at(1, 4, 6), Some(color(5, 2)));
    }

    #[test]
    fn damaged_frames_are_left_out() {
        let frame = |color: Color| (at(0, 0, 1, 1), color.to_vec(), BlendOp::Source, DisposeOp::None, (1, 10));
        let bytes = file((1, 1), 6, &[], false, None, &[frame(RED), frame(BLUE), frame(FAINT)]);
        let place = bytes.windows(4).rposition(|name| name == b"fdAT").unwrap();
        for bytes in [bytes[..place].to_vec(), [&bytes[..place + 10], &[1; 30]].concat()] {
            let (_, loaded) = decode_image(&bytes, "").unwrap();
            assert_eq!(loaded.sprite.frames().len(), 2);
            assert!(!loaded.unsupported.is_empty());
        }
        for length in 0..bytes.len() {
            let _ = decode_image(&bytes[..length], "");
        }
    }

    #[test]
    fn exported_animations_come_back() {
        let mut doc = Document::new(7, 5);
        for frame in 0..4 {
            if frame > 0 {
                doc.add_frame(false);
            }
            // The last one looks like the one before.
            doc.stamp(frame.min(2) + 1, 2, 2, if frame == 1 { [200, 10, 30, 90] } else { RED });
            doc.set_frame_duration(frame as usize, [50, 1, u16::MAX, 20][frame as usize]);
            doc.commit();
        }
        let mut indexed = Document::from_sprite(doc.sprite().clone());
        indexed.convert_to_indexed();
        let mut gray = Document::from_sprite(doc.sprite().clone());
        gray.convert_to_gray(crate::ToGray::default());
        // With colors that are not in the palette.
        let mut faint = Document::from_sprite(indexed.sprite().clone());
        faint.set_layer_opacity(0, 100);
        faint.commit();

        for (sprite, kind) in [(doc.sprite(), 6), (indexed.sprite(), 3), (gray.sprite(), 4), (faint.sprite(), 6)] {
            for (scale, loops) in [(1, true), (3, false)] {
                let options = AnimationOptions { scale, loops, ..AnimationOptions::default() };
                let bytes = ImageFormat::Apng.export_animation(sprite, &[0, 1, 2, 3, 0], &options).unwrap();
                assert_eq!(bytes[25], kind);
                let start = bytes.windows(4).position(|name| name == b"acTL").unwrap();
                assert_eq!(bytes[start + 4..start + 12], [0, 0, 0, 5, 0, 0, 0, u8::from(!loops)]);
                let again = open(&bytes);
                assert_eq!(durations(&again), [50, 1, u16::MAX, 20, 50]);
                assert_eq!((again.is_gray(), again.is_indexed()), (kind == 4, kind == 3));
                for (place, frame) in [0, 1, 2, 3, 0].into_iter().enumerate() {
                    let look = crate::scaling::nearest(&sprite.flatten(frame), 7 * scale, 5 * scale);
                    assert_eq!(again.flatten(place), look, "frame {place}");
                }
                if kind == 3 {
                    assert_eq!(&again.palette()[..sprite.palette().len()], sprite.palette());
                }
                // Programs without animation see the first frame.
                assert_eq!(decode_still(&bytes, "").unwrap().flatten(0), again.flatten(0));
            }
        }
    }
}
