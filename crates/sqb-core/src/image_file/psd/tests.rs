use std::io::Write;

use flate2::{Compression, write::ZlibEncoder};

use super::*;
use crate::{ImageFormat, decode_image, encode_aseprite};

const RED: Color = [255, 0, 0, 255];
const BLUE: Color = [0, 0, 255, 255];

/// How the pixels of a file are written.
#[derive(Clone, Copy)]
struct Way {
    large: bool,
    depth: u16,
    kind: u16,
}

const PLAIN: Way = Way { large: false, depth: 8, kind: 0 };

fn sized(way: Way, bytes: Vec<u8>) -> Vec<u8> {
    let length = bytes.len() as u64;
    let start = if way.large { length.to_be_bytes().to_vec() } else { (length as u32).to_be_bytes().to_vec() };
    [start, bytes].concat()
}

fn small(bytes: Vec<u8>) -> Vec<u8> {
    sized(PLAIN, bytes)
}

fn block(key: &[u8; 4], data: &[u8]) -> Vec<u8> {
    let mut data = data.to_vec();
    data.resize(data.len().next_multiple_of(2), 0);
    [b"8BIM", &key[..], &small(data)].concat()
}

/// Whether a value counts as an opacity, for floating point numbers.
fn value(way: Way, value: u8, opacity: bool) -> Vec<u8> {
    let part = f32::from(value) / 255.0;
    let light = if part <= 0.04045 { part / 12.92 } else { ((part + 0.055) / 1.055).powf(2.4) };
    match way.depth {
        8 => vec![value],
        16 => (u16::from(value) * 257).to_be_bytes().to_vec(),
        _ => (if opacity { part } else { light }).to_be_bytes().to_vec(),
    }
}

/// Rows of one or more channels, all together after what says how they are packed.
fn packed(way: Way, width: usize, channels: &[(Vec<u8>, bool)]) -> Vec<u8> {
    let rows = channels.iter().flat_map(|(values, opacity)| {
        values.chunks(width).map(|row| row.iter().flat_map(|byte| value(way, *byte, *opacity)).collect::<Vec<u8>>())
    });
    let mut out = way.kind.to_be_bytes().to_vec();
    match way.kind {
        0 => out.extend(rows.flatten()),
        1 => {
            // Single bytes and runs, one after the other.
            let rows: Vec<Vec<u8>> = rows
                .map(|row| {
                    let runs = row.chunk_by(|a, b| a == b).flat_map(|run| run.chunks(128));
                    runs.flat_map(|run| [(1 - run.len() as i32) as i8 as u8, run[0]]).collect()
                })
                .collect();
            for row in &rows {
                let length = row.len() as u32;
                if way.large { out.extend(length.to_be_bytes()) } else { out.extend((length as u16).to_be_bytes()) }
            }
            out.extend(rows.concat());
        }
        _ => {
            let mut encoder = ZlibEncoder::new(out, Compression::default());
            for row in rows {
                let row = match (way.kind, way.depth) {
                    (2, _) => row,
                    (_, 16) => {
                        let values: Vec<u16> = row.chunks(2).map(|pair| u16::from_be_bytes([pair[0], pair[1]])).collect();
                        let before = std::iter::once(0).chain(values.iter().copied());
                        values.iter().zip(before).flat_map(|(value, before)| value.wrapping_sub(before).to_be_bytes()).collect()
                    }
                    (_, depth) => {
                        let count = usize::from(depth / 8);
                        let sorted: Vec<u8> = (0..count).flat_map(|i| row.iter().skip(i).step_by(count).copied()).collect();
                        let before = std::iter::once(0).chain(sorted.iter().copied());
                        sorted.iter().zip(before).map(|(byte, before)| byte.wrapping_sub(before)).collect()
                    }
                };
                encoder.write_all(&row).unwrap();
            }
            return encoder.finish().unwrap();
        }
    }
    out
}

struct Piece {
    name: &'static str,
    bounds: (i32, i32, i32, i32),
    pixels: Vec<Color>,
    solid: bool,
    blend: &'static [u8; 4],
    opacity: u8,
    clipping: u8,
    flags: u8,
    /// Its place, color and flags, and what is in it.
    mask: Option<(Vec<u8>, Vec<u8>)>,
    blocks: Vec<Vec<u8>>,
}

fn piece(name: &'static str, (x, y, width, height): (i32, i32, i32, i32), color: Color) -> Piece {
    let pixels = vec![color; (width * height) as usize];
    let bounds = (x, y, width, height);
    Piece { name, bounds, pixels, solid: false, blend: b"norm", opacity: 255, clipping: 0, flags: 0, mask: None, blocks: vec![] }
}

fn part(name: &'static str, kind: u32, blend: &'static [u8; 4]) -> Piece {
    let data = [&kind.to_be_bytes()[..], b"8BIM", blend].concat();
    Piece { blocks: vec![block(b"lsct", &data)], blend: b"pass", ..piece(name, (0, 0, 0, 0), RED) }
}

fn header(way: Way, channels: u16, (width, height): (u32, u32), colors: u16) -> Vec<u8> {
    let version = 1 + u16::from(way.large);
    let mut out = [&b"8BPS"[..], &version.to_be_bytes(), &[0; 6], &channels.to_be_bytes()].concat();
    out.extend([height, width].iter().flat_map(|side| side.to_be_bytes()));
    out.extend([way.depth, colors].iter().flat_map(|value| value.to_be_bytes()));
    out
}

fn channel(pixels: &[Color], index: usize) -> (Vec<u8>, bool) {
    (pixels.iter().map(|pixel| pixel[index]).collect(), index == 3)
}

fn layered(way: Way, size: (u32, u32), resources: Vec<u8>, pieces: &[Piece]) -> Vec<u8> {
    let mut info = (pieces.len() as i16).to_be_bytes().to_vec();
    let mut data = Vec::new();
    for piece in pieces {
        let (x, y, width, height) = piece.bounds;
        info.extend([y, x, y + height, x + width].iter().flat_map(|side| side.to_be_bytes()));
        let mut ids = if piece.solid { vec![0, 1, 2] } else { vec![-1, 0, 1, 2] };
        ids.extend(piece.mask.is_some().then_some(-2));
        info.extend((ids.len() as u16).to_be_bytes());
        for id in ids {
            let bytes = match (&piece.mask, id) {
                (Some((_, mask)), -2) => packed(way, mask.len(), &[(mask.clone(), true)]),
                (_, -1) => packed(way, width.max(1) as usize, &[channel(&piece.pixels, 3)]),
                _ => packed(way, width.max(1) as usize, &[channel(&piece.pixels, id as usize)]),
            };
            info.extend((id as i16).to_be_bytes());
            let length = sized(way, bytes.clone());
            info.extend(&length[..length.len() - bytes.len()]);
            data.extend(bytes);
        }
        info.extend(b"8BIM");
        info.extend(piece.blend);
        info.extend([piece.opacity, piece.clipping, piece.flags, 0]);
        let mut name = vec![piece.name.len() as u8];
        name.extend(piece.name.bytes());
        name.resize(name.len().next_multiple_of(4), 0);
        let mask = piece.mask.as_ref().map_or(Vec::new(), |(place, _)| place.clone());
        info.extend(small([small(mask), small(Vec::new()), name, piece.blocks.concat()].concat()));
    }
    info.extend(data);
    info.resize(info.len().next_multiple_of(4), 0);
    let layers = if way.depth == 8 {
        [sized(way, info), small(Vec::new())].concat()
    } else {
        let key = if way.depth == 16 { b"Lr16" } else { b"Lr32" };
        [sized(way, Vec::new()), small(Vec::new()), b"8BIM".to_vec(), key.to_vec(), sized(way, info)].concat()
    };
    [header(way, 3, size, 3), small(Vec::new()), small(resources), sized(way, layers)].concat()
}

fn flat(way: Way, (channels, width, colors): (u16, u32, u16), palette: Vec<u8>, resources: Vec<u8>, data: Vec<u8>) -> Vec<u8> {
    let height = 2;
    [header(way, channels, (width, height), colors), small(palette), small(resources), sized(way, Vec::new()), data].concat()
}

fn open(bytes: &[u8]) -> (Sprite, Vec<&'static str>) {
    let (format, loaded) = decode_image(bytes, "").unwrap();
    assert_eq!(format, ImageFormat::Psd);
    (loaded.sprite, loaded.unsupported)
}

fn group() -> Vec<Piece> {
    let names: Vec<u8> = "Gruß 👋".encode_utf16().flat_map(u16::to_be_bytes).collect();
    let name = [&((names.len() / 2) as u32).to_be_bytes()[..], &names].concat();
    vec![
        Piece { solid: true, ..piece("Background", (0, 0, 6, 4), RED) },
        part("</Layer group>", 3, b"norm"),
        Piece { flags: 2, blend: b"mul ", ..piece("Hidden", (1, 1, 2, 2), BLUE) },
        Piece {
            opacity: 128,
            blocks: vec![block(b"luni", &name), block(b"iOpa", &[128, 0, 0, 0]), block(b"lclr", &[0, 1, 0, 0])],
            ..piece("Gru", (-3, 2, 5, 9), [10, 20, 30, 200])
        },
        Piece { opacity: 100, ..part("Group", 2, b"scrn") },
        piece("Empty", (0, 0, 0, 0), RED),
    ]
}

#[test]
fn layers_and_groups_are_kept() {
    for large in [false, true] {
        for depth in [8, 16, 32] {
            for kind in 0..4 {
                let (sprite, notes) = open(&layered(Way { large, depth, kind }, (6, 4), Vec::new(), &group()));
                let what: &[&str] = if depth == 8 { &[] } else { &["more than 8 bits for each color"] };
                assert_eq!(notes, what);
                let layers = sprite.layers();
                let names: Vec<(&str, u16)> = layers.iter().map(|layer| (&layer.name[..], layer.level)).collect();
                assert_eq!(names, [("Background", 0), ("Hidden", 1), ("Gruß 👋", 1), ("Group", 0), ("Empty", 0)]);
                assert!(sprite.has_background() && sprite.blend_groups);
                assert_eq!(layers[0].cel(0).pixels(), [RED; 24]);
                assert!(!layers[1].visible && layers[1].blend == BlendMode::Multiply);
                assert_eq!(layers[1].cel(0).get(2, 2), Some(BLUE));
                assert_eq!(layers[1].cel(0).get(3, 2), Some(TRANSPARENT));
                assert_eq!((layers[2].opacity, layers[2].blend), (64, BlendMode::Normal));
                assert_eq!(layers[2].user_data.color, mark(1));
                // What is outside of the canvas is there as well.
                assert_eq!(layers[2].cel(0).get_anywhere(-3, 10), Some([10, 20, 30, 200]));
                assert!(layers[3].is_group() && layers[3].collapsed);
                assert_eq!((layers[3].opacity, layers[3].blend), (100, BlendMode::Screen));
                assert!(layers[4].cel(0).is_blank());
            }
        }
    }
}

#[test]
fn groups_can_mix_with_what_is_below() {
    let pieces = |blend, opacity| {
        vec![part("", 3, b"norm"), Piece { blend: b"mul ", ..piece("a", (0, 0, 1, 1), BLUE) }, Piece { opacity, ..part("g", 1, blend) }]
    };
    let (sprite, notes) = open(&layered(PLAIN, (6, 4), Vec::new(), &pieces(b"pass", 255)));
    assert!(!sprite.blend_groups && notes.is_empty() && !sprite.layers()[1].collapsed);
    let both = pieces(b"pass", 255).into_iter().chain(pieces(b"norm", 255)).collect::<Vec<_>>();
    let (sprite, notes) = open(&layered(PLAIN, (6, 4), Vec::new(), &both));
    assert!(sprite.blend_groups);
    assert_eq!(notes, ["groups that mix with what is below"]);
}

#[test]
fn what_is_missing_is_named() {
    let blocks = [b"lfx2", b"TySh", b"SoLd", b"vmsk", b"curv"].map(|key| block(key, &[0; 4])).to_vec();
    let odd = Piece { blend: b"diss", clipping: 1, blocks, ..piece("odd", (0, 0, 2, 2), RED) };
    let far = piece("far", (90_000, 0, 1, 1), RED);
    let (sprite, notes) = open(&layered(PLAIN, (6, 4), Vec::new(), &[odd, far]));
    assert_eq!(sprite.layers().len(), 2);
    assert_eq!(notes, [
        "adjustment layers",
        "artwork far outside the canvas",
        "layer effects",
        "other blend modes",
        "smart objects",
        "text that can be edited",
        "vector masks",
    ]);
}

#[test]
fn clipped_layers_are_kept() {
    let clip = |piece: Piece| Piece { clipping: 1, ..piece };
    let flags = |sprite: &Sprite| sprite.layers().iter().map(|layer| layer.clipped).collect::<Vec<_>>();
    let green = [0, 255, 0, 255];
    let base = |blocks, blend| Piece { blocks, blend, ..piece("base", (0, 0, 2, 1), RED) };
    let stack = |base| vec![base, clip(piece("a", (1, 0, 3, 1), BLUE)), clip(piece("b", (3, 0, 1, 1), green))];
    let open_row = |pieces: &[Piece]| open(&layered(PLAIN, (4, 1), Vec::new(), pieces));

    let (sprite, notes) = open_row(&stack(base(vec![], b"norm")));
    assert!(notes.is_empty(), "{notes:?}");
    assert_eq!(flags(&sprite), [false, true, true]);
    assert_eq!(sprite.flatten(0).pixels(), [RED, BLUE, TRANSPARENT, TRANSPARENT]);
    // Nothing of the pixels is gone, also after saving.
    let again = crate::decode_aseprite(&encode_aseprite(&sprite)).unwrap().sprite;
    assert_eq!((flags(&again), again.layers()[1].cel(0)), (flags(&sprite), sprite.layers()[1].cel(0)));

    // The lowest ones have nothing to be clipped to, also in a group.
    let pieces = [clip(piece("x", (0, 0, 1, 1), RED)), part("", 3, b"norm"), clip(piece("y", (1, 0, 1, 1), BLUE)), part("g", 1, b"pass")];
    let (sprite, notes) = open_row(&pieces);
    assert_eq!((flags(&sprite), notes.len()), (vec![false; 3], 0));

    // Groups can be clipped, and be the base.
    let inside = || vec![part("", 3, b"norm"), piece("in", (0, 0, 2, 1), BLUE)];
    let (sprite, notes) = open_row(&[vec![piece("base", (0, 0, 1, 1), RED)], inside(), vec![clip(part("g", 1, b"pass"))]].into_iter().flatten().collect::<Vec<_>>());
    assert_eq!((flags(&sprite), notes.len()), (vec![false, false, true], 0));
    assert_eq!(sprite.flatten(0).pixels(), [BLUE, TRANSPARENT, TRANSPARENT, TRANSPARENT]);
    let (sprite, notes) = open_row(&[inside(), vec![part("g", 1, b"pass"), clip(piece("a", (1, 0, 3, 1), RED))]].into_iter().flatten().collect::<Vec<_>>());
    assert_eq!((flags(&sprite), notes.len()), (vec![false, false, true], 0));
    assert_eq!(sprite.flatten(0).pixels(), [BLUE, RED, TRANSPARENT, TRANSPARENT]);

    // Without the pixels of the base, all would be gone.
    let fill = Piece { bounds: (0, 0, 0, 0), pixels: vec![], ..base(vec![block(b"SoCo", &[0; 4])], b"norm") };
    let (sprite, notes) = open_row(&stack(fill));
    assert_eq!((flags(&sprite), notes), (vec![false; 3], vec!["clipping masks", "fill layers"]));
    assert_eq!(sprite.flatten(0).pixels(), [TRANSPARENT, BLUE, BLUE, green]);
    // But one that is just empty hides them.
    let empty = Piece { bounds: (0, 0, 0, 0), pixels: vec![], ..base(vec![], b"norm") };
    let (sprite, notes) = open_row(&stack(empty));
    assert!(sprite.flatten(0).is_blank() && notes.is_empty());

    // Only matters if the base has a blend mode.
    let apart = || vec![block(b"clbl", &[0; 4])];
    assert!(open_row(&stack(base(apart(), b"norm"))).1.is_empty());
    assert_eq!(open_row(&stack(base(apart(), b"mul "))).1, ["clipping masks that do not blend as a group"]);
    assert!(open_row(&stack(base(vec![block(b"clbl", &[1, 0, 0, 0])], b"mul "))).1.is_empty());
}

#[test]
fn masks_are_applied() {
    let place = |flags: u8| [&[0, 0, 0, 0, 0, 0, 0, 1, 0, 0, 0, 1, 0, 0, 0, 3][..], &[255, flags, 0, 0]].concat();
    let alphas = |flags| {
        let layer = Piece { mask: Some((place(flags), vec![0, 100])), ..piece("a", (0, 0, 4, 1), RED) };
        let (sprite, notes) = open(&layered(PLAIN, (4, 1), Vec::new(), &[layer]));
        assert_eq!(notes, ["layer masks"]);
        sprite.layers()[0].cel(0).pixels().iter().map(|pixel| pixel[3]).collect::<Vec<_>>()
    };
    assert_eq!(alphas(0), [255, 0, 100, 255]);
    assert_eq!(alphas(2), [255; 4]);
    assert_eq!(alphas(4), [0, 255, 155, 0]);
}

#[test]
fn pictures_without_layers() {
    let colors = [RED, BLUE, [1, 2, 3, 90], [9, 8, 7, 255]];
    for kind in 0..4 {
        let way = Way { kind, ..PLAIN };
        let data = packed(way, 2, &[0, 1, 2, 3].map(|index| channel(&colors, index)));
        let (sprite, notes) = open(&flat(way, (4, 2, 3), Vec::new(), Vec::new(), data));
        assert_eq!((sprite.flatten(0).pixels(), notes.len()), (&colors[..], 0));
    }
    let gray = packed(PLAIN, 2, &[channel(&colors, 0), channel(&colors, 1), channel(&colors, 2)]);
    let (sprite, notes) = open(&flat(PLAIN, (3, 2, 1), Vec::new(), Vec::new(), gray));
    assert_eq!(sprite.color_at(0, 1, 1), Some([9, 9, 9, 255]));
    assert_eq!(notes, ["extra channels"]);

    let bits = flat(Way { depth: 1, ..PLAIN }, (1, 9, 0), Vec::new(), Vec::new(), vec![0, 0, 0x80, 0x80, 0, 0]);
    let sprite = open(&bits).0;
    assert_eq!([0, 1, 8].map(|x| sprite.color_at(0, x, 0).unwrap()[0]), [0, 255, 0]);

    let resource = |number: u16, data: &[u8]| [&b"8BIM"[..], &number.to_be_bytes(), &[0, 0], &small(data.to_vec())].concat();
    let palette = (0..768).map(|i| if i < 256 { i as u8 } else { 7 }).collect();
    let resources = [resource(1046, &[0, 5]), resource(1047, &[0, 2])].concat();
    let (sprite, _) = open(&flat(PLAIN, (1, 2, 2), palette, resources, vec![0, 0, 1, 2, 3, 4]));
    assert!(sprite.is_indexed() && sprite.palette().len() == 5);
    assert_eq!(sprite.flatten(0).pixels(), [[1, 7, 7, 255], TRANSPARENT, [3, 7, 7, 255], [4, 7, 7, 255]]);
}

#[test]
fn slices_are_kept() {
    let text = |text: &str| {
        let units: Vec<u8> = text.encode_utf16().flat_map(u16::to_be_bytes).collect();
        [&((units.len() / 2) as u32).to_be_bytes()[..], &units].concat()
    };
    let slice = |origin: u32, name: &str| {
        let mut out: Vec<u8> = [1_u32, 0, origin].iter().flat_map(|value| value.to_be_bytes()).collect();
        out.extend(text(name));
        out.extend([1_u32, 1, 2, 4, 3].iter().flat_map(|value| value.to_be_bytes()));
        out.extend((0..4).flat_map(|_| text("")));
        out.push(0);
        out.extend(text(""));
        out.extend([0; 12]);
        out
    };
    let mut data: Vec<u8> = [6_u32, 0, 0, 4, 6].iter().flat_map(|value| value.to_be_bytes()).collect();
    data.extend(text("file"));
    data.extend(2_u32.to_be_bytes());
    data.extend([slice(0, ""), slice(2, "Button")].concat());
    let resources = [&b"8BIM"[..], &1050_u16.to_be_bytes(), &[0, 0], &small(data)].concat();
    let (sprite, notes) = open(&layered(PLAIN, (6, 4), resources, &group()));
    assert!(notes.is_empty());
    let [slice] = sprite.slices() else { panic!("{:?}", sprite.slices()) };
    assert_eq!((&slice.name[..], slice.keys()[0].bounds), ("Button", Bounds { x: 1, y: 2, width: 3, height: 1 }));
}

/// Files that are cut off or have other bytes in them do not have to open, but
/// must do no harm. What does open can be saved.
#[test]
fn damaged_files_do_no_harm() {
    for kind in 0..4 {
        for (large, depth) in [(false, 8), (true, 16)] {
            let bytes = layered(Way { large, depth, kind }, (6, 4), Vec::new(), &group());
            for end in 0..bytes.len() {
                // A few bytes at the end only fill up.
                assert!(decode(&bytes[..end]).is_err() || end + 4 > bytes.len(), "{end} of {}", bytes.len());
            }
            for at in 0..bytes.len() {
                for value in [0, 1, 3, 0x7F, 0x80, 0xFF] {
                    let mut damaged = bytes.clone();
                    damaged[at] = value;
                    if let Ok((sprite, _)) = decode(&damaged) {
                        sprite.flatten(0);
                        encode_aseprite(&sprite);
                    }
                }
            }
        }
    }
}

#[test]
fn groups_without_a_start_or_an_end() {
    let (sprite, notes) = open(&layered(PLAIN, (2, 2), Vec::new(), &[part("a", 1, b"norm"), part("", 3, b"norm"), piece("b", (0, 0, 1, 1), RED)]));
    let levels: Vec<(u16, bool)> = sprite.layers().iter().map(|layer| (layer.level, layer.is_group())).collect();
    assert_eq!(levels, [(0, true), (1, false), (0, true)]);
    assert_eq!(notes, ["groups that are damaged"]);
    // Very many of them.
    let starts = (0..20_000).map(|_| part("", 3, b"norm"));
    let pieces: Vec<Piece> = starts.chain([piece("b", (0, 0, 1, 1), RED)]).collect();
    let (sprite, _) = open(&layered(PLAIN, (2, 2), Vec::new(), &pieces));
    assert_eq!(sprite.layers().len(), 20_001);
    assert_eq!(sprite.color_at(0, 0, 0), Some(RED));
}

#[test]
fn small_files_can_not_use_up_the_memory() {
    let zip = Way { kind: 2, ..PLAIN };
    let mut wide = piece("wide", (0, 0, 1, 1), RED);
    wide.bounds = (0, 0, 1 << 14, 1 << 14);
    let (sprite, notes) = open(&layered(zip, (6, 4), Vec::new(), &[wide]));
    assert!(sprite.layers()[0].cel(0).is_blank());
    assert_eq!(notes, ["very large layers"]);
    let many: Vec<Piece> = (0..20).map(|_| piece("a", (0, 0, 1, 1), RED)).collect();
    let error = decode_image(&layered(PLAIN, (4096, 4096), Vec::new(), &many), "").unwrap_err();
    assert!(error.to_string().contains("too large"));
    assert!(matches!(
        decode_image(&layered(PLAIN, (5000, 1), Vec::new(), &group()), ""),
        Err(ImageError::TooLarge { .. })
    ));
    assert!(matches!(decode_image(&header(PLAIN, 4, (1, 1), 4), ""), Err(ImageError::Unsupported("CMYK colors"))));
}
