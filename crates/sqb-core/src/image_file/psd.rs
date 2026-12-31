//! Reads Photoshop files, PSD and the larger PSB, with their layers and groups.
//! What a sprite has no place for is named, so that nothing gets lost quietly.

mod channels;
mod resources;
#[cfg(test)]
mod tests;

use std::{collections::BTreeSet, sync::Arc};

use super::{ImageError, Picture, Result, checked, reader::Reader};
use crate::{
    BlendMode, Bounds, Color, Image, LayerKind, MAX_SIZE, Sprite, TRANSPARENT, UserData, blend::scale_u8, cels::Cels,
    image::reachable, sprite::Layer,
};
use channels::{Rows, plane};
use resources::Resources;

/// Most pixels of all layers together, with those around their artwork. That is
/// a gigabyte.
const MAX_PIXELS: u64 = 1 << 28;
/// Most pixels of one layer in the file.
const MAX_LAYER: u64 = 1 << 26;
/// Farthest from the corner that a layer can be or reach.
const FARTHEST: i32 = 1 << 20;

type Notes = BTreeSet<&'static str>;

fn be16(reader: &mut Reader) -> Result<u16> {
    reader.array().map(u16::from_be_bytes)
}

fn be32(reader: &mut Reader) -> Result<u32> {
    reader.array().map(u32::from_be_bytes)
}

fn be_i32(reader: &mut Reader) -> Result<i32> {
    reader.array().map(i32::from_be_bytes)
}

/// A length that has more digits in large files.
fn length(reader: &mut Reader, wide: bool) -> Result<usize> {
    let length = if wide { reader.array().map(u64::from_be_bytes)? } else { be32(reader)?.into() };
    usize::try_from(length).map_err(|_| ImageError::Damaged)
}

/// A part of the file that starts with how long it is.
fn section<'a>(reader: &mut Reader<'a>, wide: bool) -> Result<Reader<'a>> {
    let length = length(reader, wide)?;
    Ok(Reader::new(reader.take(length)?))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Colors {
    /// Black where a bit is set.
    Bits,
    Gray,
    Indexed,
    Rgb,
}

struct Header {
    /// Whether it is a PSB.
    large: bool,
    channels: usize,
    width: u32,
    height: u32,
    /// Bits of each channel.
    depth: u16,
    colors: Colors,
}

impl Header {
    fn read(reader: &mut Reader, notes: &mut Notes) -> Result<Self> {
        let [_, _, _, _, _, version] = reader.array()?;
        let large = match version {
            1 => false,
            2 => true,
            _ => return Err(ImageError::Damaged),
        };
        reader.take(6)?;
        let channels = usize::from(be16(reader)?);
        let (height, width) = (be32(reader)?, be32(reader)?);
        let (width, height) = checked(width, height)?;
        let depth = be16(reader)?;
        let colors = match be16(reader)? {
            0 => Colors::Bits,
            1 => Colors::Gray,
            2 => Colors::Indexed,
            3 => Colors::Rgb,
            4 => return Err(ImageError::Unsupported("CMYK colors")),
            8 => {
                notes.insert(t!("formats.psd.duotone_colors"));
                Colors::Gray
            }
            9 => return Err(ImageError::Unsupported(t!("formats.psd.lab_colors"))),
            _ => return Err(ImageError::Unsupported(t!("formats.psd.spot_channels"))),
        };
        let known = match colors {
            Colors::Bits => depth == 1,
            Colors::Indexed => depth == 8,
            Colors::Gray | Colors::Rgb => matches!(depth, 8 | 16 | 32),
        };
        if !known || channels < colors.count() {
            return Err(ImageError::Damaged);
        }
        if depth > 8 {
            notes.insert(t!("formats.psd.high_bit_depth"));
        }
        Ok(Self { large, channels, width, height, depth, colors })
    }
}

impl Colors {
    /// How many channels they take.
    fn count(self) -> usize {
        if self == Self::Rgb { 3 } else { 1 }
    }
}

pub(super) fn decode(bytes: &[u8]) -> Result<(Sprite, Vec<&'static str>)> {
    let mut notes = Notes::new();
    let mut reader = Reader::new(bytes);
    let header = Header::read(&mut reader, &mut notes)?;
    let palette = section(&mut reader, false)?;
    let resources = Resources::read(section(&mut reader, false)?, &mut notes);

    let mut extra = section(&mut reader, header.large)?;
    let (layers, clear) = read_layers(&header, &mut extra, &mut notes)?;
    let mut sprite = if layers.is_empty() {
        merged(&header, reader, palette.rest(), &resources, clear, &mut notes)?
    } else {
        build(&header, layers, &mut notes)?
    };
    sprite.slices = resources.slices;
    // Those with 32 bits have been turned into sRGB.
    if header.depth <= 16 {
        sprite.color_profile = resources.profile;
    }
    Ok((sprite, notes.into_iter().collect()))
}

/// The picture of files without layers.
fn merged(
    header: &Header,
    mut reader: Reader,
    palette: &[u8],
    resources: &Resources,
    clear: bool,
    notes: &mut Notes,
) -> Result<Sprite> {
    let size = (header.width, header.height);
    let count = header.colors.count();
    let extra = header.channels - count;
    // A single one is what other programs write for that. More are selections.
    let has_opacity = extra > 0 && header.colors != Colors::Indexed && (clear || extra == 1);
    if extra > usize::from(has_opacity) {
        notes.insert(t!("formats.psd.extra_channels"));
    }
    let kind = be16(&mut reader)?;
    let mut rows = Rows::new(reader, kind, size, header.depth, header.channels, header.large)?;
    let mut next = |opacity| plane(&mut rows, size, header.depth, opacity);

    if header.colors == Colors::Indexed {
        let numbers = next(false)?;
        let part = palette.len() / 3;
        let color = |i: usize| [palette[i], palette[part + i], palette[2 * part + i], 255];
        let mut palette: Vec<Color> = (0..part.min(256)).map(color).collect();
        if let Some(count) = resources.colors.filter(|count| *count > 0) {
            palette.truncate(count);
        }
        if let Some(clear) = resources.clear.and_then(|clear| palette.get_mut(clear)) {
            clear[3] = 0;
        }
        return Ok(Picture::indexed(size, &numbers, palette).into_sprite());
    }
    let first = next(false)?;
    let others = if count == 3 { Some((next(false)?, next(false)?)) } else { None };
    let opacity = if has_opacity { Some(next(true)?) } else { None };
    Ok(Sprite::from_image(Image::from_pixels(size.0, size.1, mix(&first, others.as_ref(), opacity.as_deref()))))
}

/// Puts channels together. Without the second and third, it is gray.
fn mix(first: &[u8], others: Option<&(Vec<u8>, Vec<u8>)>, opacity: Option<&[u8]>) -> Vec<Color> {
    let color = |(i, first): (usize, &u8)| {
        let (g, b) = others.map_or((*first, *first), |(second, third)| (second[i], third[i]));
        match opacity.map_or(255, |opacity| opacity[i]) {
            0 => TRANSPARENT,
            opacity => [*first, g, b, opacity],
        }
    };
    first.iter().enumerate().map(color).collect()
}

/// Which part of the layer list a record is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Place {
    Layer,
    /// Below the contents of a group.
    Start,
    /// Above them, with everything about the group.
    Group { collapsed: bool },
}

/// Something that goes over the opacity of a layer.
struct Mask {
    bounds: Bounds,
    /// What it is outside of the bounds.
    around: u8,
    disabled: bool,
    inverted: bool,
}

/// What the file says about a layer.
struct Record<'a> {
    name: String,
    bounds: Bounds,
    /// Which channel it is, and what is in it.
    channels: Vec<(i16, Reader<'a>)>,
    lengths: Vec<(i16, usize)>,
    /// `None` for groups whose contents mix with what is below.
    blend: Option<BlendMode>,
    opacity: u8,
    visible: bool,
    locked: bool,
    place: Place,
    mask: Option<Mask>,
    color: Option<Color>,
    /// Whether it only shows on the closest layer below that does not have this.
    clipped: bool,
    /// Whether the blend mode is not for those that are clipped to it.
    blends_alone: bool,
    /// Whether it is made of settings, so that there may be no pixels of it.
    generated: bool,
}

/// What matters about a layer if others are clipped to it, or it is to others.
struct Clipping {
    /// Whether it has artwork that is not known.
    unknown: bool,
    blends_alone: bool,
    /// Whether it is a group with contents that mix with what is below it.
    passes: bool,
}

/// Rows and columns that are too far away would be nothing but trouble.
fn read_bounds(reader: &mut Reader) -> Result<Bounds> {
    let (top, left) = (be_i32(reader)?, be_i32(reader)?);
    let (bottom, right) = (be_i32(reader)?, be_i32(reader)?);
    let size = |from: i32, to: i32| to.checked_sub(from).filter(|size| *size >= 0).ok_or(ImageError::Damaged);
    Ok(Bounds { x: left, y: top, width: size(left, right)?, height: size(top, bottom)? })
}

fn is_near(bounds: Bounds) -> bool {
    let near = |from: i32, size: i32| (-FARTHEST..=FARTHEST).contains(&from) && size <= FARTHEST;
    near(bounds.x, bounds.width) && near(bounds.y, bounds.height)
}

/// The records from bottom to top, and whether the picture of all layers has an
/// opacity.
fn read_layers<'a>(header: &Header, extra: &mut Reader<'a>, notes: &mut Notes) -> Result<(Vec<Record<'a>>, bool)> {
    if extra.rest().is_empty() {
        return Ok((Vec::new(), false));
    }
    let mut info = section(extra, header.large)?;
    if info.rest().is_empty() {
        // With more than 8 bits they are further back.
        if extra.rest().is_empty() {
            return Ok((Vec::new(), false));
        }
        section(extra, false)?;
        let mut found = None;
        while let Some((key, data)) = next_block(extra, header.large)? {
            if matches!(&key, b"Lr16" | b"Lr32" | b"Layr") {
                found = Some(data);
            }
        }
        match found.filter(|data| !data.rest().is_empty()) {
            Some(data) => info = data,
            None => return Ok((Vec::new(), false)),
        }
    }
    let count = be16(&mut info)? as i16;
    let mut records = Vec::new();
    for _ in 0..count.unsigned_abs() {
        records.push(Record::read(header, &mut info, notes)?);
    }
    for record in &mut records {
        for (id, length) in std::mem::take(&mut record.lengths) {
            record.channels.push((id, Reader::new(info.take(length)?)));
        }
    }
    Ok((records, count < 0))
}

/// The next piece of what newer versions of the format have added.
fn next_block<'a>(reader: &mut Reader<'a>, large: bool) -> Result<Option<([u8; 4], Reader<'a>)>> {
    // Some are padded more than others.
    let zeros = reader.rest().iter().take(3).take_while(|byte| **byte == 0).count();
    reader.take(zeros)?;
    if reader.rest().len() < 12 {
        return Ok(None);
    }
    let signature: [u8; 4] = reader.array()?;
    if !matches!(&signature, b"8BIM" | b"8B64") {
        return Err(ImageError::Damaged);
    }
    let key: [u8; 4] = reader.array()?;
    let wide = [
        b"LMsk", b"Lr16", b"Lr32", b"Layr", b"Mt16", b"Mt32", b"Mtrn", b"Alph", b"FMsk", b"lnk2", b"FEid", b"FXid", b"PxSD",
    ];
    let data = section(reader, large && wide.contains(&&key))?;
    if data.rest().len() % 2 == 1 && !reader.rest().is_empty() {
        reader.take(1)?;
    }
    Ok(Some((key, data)))
}

/// Text with two bytes for each character.
fn wide_text(reader: &mut Reader) -> Result<String> {
    let length = be32(reader)? as usize;
    let bytes = reader.take(length.checked_mul(2).ok_or(ImageError::Damaged)?)?;
    let units: Vec<u16> = bytes.as_chunks().0.iter().map(|pair| u16::from_be_bytes(*pair)).collect();
    Ok(String::from_utf16_lossy(&units).trim_end_matches('\0').to_owned())
}

/// `None` for groups that are not merged on their own.
fn blend_mode(key: &[u8; 4], notes: &mut Notes) -> Option<BlendMode> {
    Some(match key {
        b"pass" => return None,
        b"norm" => BlendMode::Normal,
        b"mul " => BlendMode::Multiply,
        b"scrn" => BlendMode::Screen,
        b"over" => BlendMode::Overlay,
        b"dark" => BlendMode::Darken,
        b"lite" => BlendMode::Lighten,
        b"div " => BlendMode::ColorDodge,
        b"idiv" => BlendMode::ColorBurn,
        b"hLit" => BlendMode::HardLight,
        b"sLit" => BlendMode::SoftLight,
        b"diff" => BlendMode::Difference,
        b"smud" => BlendMode::Exclusion,
        b"hue " => BlendMode::Hue,
        b"sat " => BlendMode::Saturation,
        b"colr" => BlendMode::Color,
        b"lum " => BlendMode::Luminosity,
        b"lddg" => BlendMode::Addition,
        b"fsub" => BlendMode::Subtract,
        b"fdiv" => BlendMode::Divide,
        _ => {
            notes.insert(t!("formats.psd.other_blend_modes"));
            BlendMode::Normal
        }
    })
}

/// The colors that layers can be marked with.
fn mark(number: u16) -> Option<Color> {
    let [r, g, b] = match number {
        1 => [226, 91, 91],
        2 => [237, 158, 74],
        3 => [234, 211, 80],
        4 => [120, 184, 86],
        5 => [90, 141, 224],
        6 => [158, 112, 209],
        7 => [142, 142, 142],
        _ => return None,
    };
    Some([r, g, b, 255])
}

impl<'a> Record<'a> {
    fn read(header: &Header, reader: &mut Reader<'a>, notes: &mut Notes) -> Result<Self> {
        let bounds = read_bounds(reader)?;
        let mut lengths = Vec::new();
        for _ in 0..be16(reader)? {
            lengths.push((be16(reader)? as i16, length(reader, header.large)?));
        }
        if reader.array()? != *b"8BIM" {
            return Err(ImageError::Damaged);
        }
        let blend = reader.array()?;
        let [opacity, clipping, flags, _] = reader.array()?;
        let mut extra = section(reader, false)?;
        let mask = Mask::read(section(&mut extra, false)?)?;
        if mask.is_some() {
            notes.insert(t!("formats.psd.layer_masks"));
        }
        let ranges = section(&mut extra, false)?;
        if ranges.rest().as_chunks().0.iter().any(|range| *range != [0, 0, 255, 255]) {
            notes.insert(t!("formats.psd.blend_by_brightness"));
        }
        let name = extra.u8()?;
        let short = extra.take(name.into())?;
        // Together with the length.
        extra.take((4 - (usize::from(name) + 1) % 4) % 4)?;
        let mut record = Self {
            name: std::str::from_utf8(short).map_or_else(|_| short.iter().copied().map(char::from).collect(), str::to_owned),
            bounds,
            channels: Vec::new(),
            lengths,
            blend: blend_mode(&blend, notes),
            opacity,
            visible: flags & 2 == 0,
            locked: false,
            place: Place::Layer,
            mask,
            color: None,
            clipped: clipping != 0,
            blends_alone: false,
            generated: false,
        };
        while let Some((key, data)) = next_block(&mut extra, header.large)? {
            record.add(&key, data, notes)?;
        }
        Ok(record)
    }

    fn add(&mut self, key: &[u8; 4], mut data: Reader, notes: &mut Notes) -> Result<()> {
        match key {
            b"luni" => self.name = wide_text(&mut data)?,
            b"iOpa" => self.opacity = scale_u8(self.opacity, data.u8()?),
            // Colors and position together, or all at once.
            b"lspf" => {
                let locks = be32(&mut data)?;
                self.locked = locks & 0x8000_0000 != 0 || locks & 6 == 6;
            }
            b"clbl" => self.blends_alone = data.u8()? == 0,
            b"lclr" => self.color = mark(be16(&mut data)?),
            b"lsct" | b"lsdk" => {
                self.place = match be32(&mut data)? {
                    kind @ (1 | 2) => Place::Group { collapsed: kind == 2 },
                    3 => Place::Start,
                    _ => Place::Layer,
                };
                if data.rest().len() >= 8 {
                    data.take(4)?;
                    self.blend = blend_mode(&data.array()?, notes);
                }
            }
            _ => {
                let what = match key {
                    b"lfx2" | b"lrFX" | b"lfxs" | b"lmfx" => t!("formats.psd.layer_effects"),
                    b"TySh" | b"tySh" => t!("formats.psd.editable_text"),
                    b"SoLd" | b"SoLE" | b"PlLd" | b"plLd" => t!("formats.psd.smart_objects"),
                    b"vmsk" | b"vsms" => t!("formats.psd.vector_masks"),
                    b"SoCo" | b"GdFl" | b"PtFl" => t!("formats.psd.fill_layers"),
                    b"levl" | b"curv" | b"expA" | b"brit" | b"hue " | b"hue2" | b"blnc" | b"selc" | b"thrs" | b"nvrt" | b"post"
                    | b"mixr" | b"phfl" | b"blwh" | b"vibA" | b"clrL" | b"grdm" => t!("formats.psd.adjustment_layers"),
                    _ => return Ok(()),
                };
                self.generated |= what == t!("formats.psd.fill_layers") || what == t!("formats.psd.adjustment_layers");
                notes.insert(what);
            }
        }
        Ok(())
    }

    /// The artwork and where it is, or `None` if there is none.
    fn image(&self, header: &Header) -> Result<Option<Image>> {
        let size = (self.bounds.width as u32, self.bounds.height as u32);
        let channel = |wanted: i16, size: (u32, u32), opacity: bool| {
            let Some((_, data)) = self.channels.iter().find(|(id, data)| *id == wanted && data.rest().len() >= 2) else {
                return Ok(None);
            };
            let mut data = data.clone();
            let kind = be16(&mut data)?;
            let mut rows = Rows::new(data, kind, size, header.depth, 1, header.large)?;
            plane(&mut rows, size, header.depth, opacity).map(Some)
        };
        let black = || vec![0; size.0 as usize * size.1 as usize];
        let mut opacity = channel(-1, size, true)?;
        let Some(first) = channel(0, size, false)? else {
            return Ok(None);
        };
        let others = match header.colors {
            Colors::Rgb => {
                let (second, third) = (channel(1, size, false)?, channel(2, size, false)?);
                Some((second.unwrap_or_else(black), third.unwrap_or_else(black)))
            }
            _ => None,
        };
        if let Some(mask) = self.mask.as_ref().filter(|mask| !mask.disabled) {
            let there = is_near(mask.bounds)
                && i64::from(mask.bounds.width) * i64::from(mask.bounds.height) <= MAX_LAYER as i64
                && !mask.bounds.is_empty();
            let within = (mask.bounds.width as u32, mask.bounds.height as u32);
            let pixels = if there { channel(-2, within, true)? } else { None };
            let opacity = opacity.get_or_insert_with(|| vec![255; first.len()]);
            for (i, opacity) in opacity.iter_mut().enumerate() {
                let x = self.bounds.x + (i % size.0 as usize) as i32 - mask.bounds.x;
                let y = self.bounds.y + (i / size.0 as usize) as i32 - mask.bounds.y;
                let inside = (0..mask.bounds.width).contains(&x) && (0..mask.bounds.height).contains(&y);
                let strength = match &pixels {
                    Some(pixels) if inside => pixels[y as usize * within.0 as usize + x as usize],
                    _ => mask.around,
                };
                *opacity = scale_u8(*opacity, if mask.inverted { 255 - strength } else { strength });
            }
        }
        Ok(Some(Image::from_pixels(size.0, size.1, mix(&first, others.as_ref(), opacity.as_deref()))))
    }
}

impl Mask {
    fn read(mut data: Reader) -> Result<Option<Self>> {
        if data.rest().is_empty() {
            return Ok(None);
        }
        let bounds = read_bounds(&mut data)?;
        let [around, flags] = data.array()?;
        Ok(Some(Self { bounds, around, disabled: flags & 2 != 0, inverted: flags & 4 != 0 }))
    }
}

/// Makes a sprite of at least one record.
fn build(header: &Header, records: Vec<Record>, notes: &mut Notes) -> Result<Sprite> {
    let canvas = (header.width, header.height);
    let blank = Arc::new(Image::new(canvas.0, canvas.1));
    let area = |bounds: Bounds| bounds.width.max(0) as u64 * bounds.height.max(0) as u64;
    let mut pixels = 0;
    let mut layers: Vec<Layer> = Vec::new();
    let mut clipping = Vec::new();
    let mut level: u16 = 0;
    // Groups that mix with what is below, and the others.
    let (mut passing, mut merging) = (false, false);

    for record in records {
        let kind = match record.place {
            Place::Start => {
                level = level.saturating_add(1);
                continue;
            }
            Place::Group { .. } => {
                level = level.saturating_sub(1);
                LayerKind::Group
            }
            Place::Layer => LayerKind::Image,
        };
        let mut image = Arc::clone(&blank);
        let mut unread = record.generated;
        if kind == LayerKind::Image && !record.bounds.is_empty() {
            let bounds = record.bounds;
            let kept = if is_near(bounds) { reachable(bounds, canvas) } else { Bounds::default() };
            // More than a layer can be read at all.
            if area(bounds) > MAX_LAYER {
                notes.insert(t!("formats.psd.very_large_layers"));
                unread = true;
            } else if is_near(bounds) {
                pixels += area(bounds) + u64::from(canvas.0) * u64::from(canvas.1);
                if pixels > MAX_PIXELS {
                    return Err(ImageError::Other(t!("formats.psd.too_large").into()));
                }
                if let Some(content) = record.image(header)?.filter(|content| !content.is_blank()) {
                    let placed = Image::placed(canvas, (bounds.x, bounds.y), &content);
                    if kept != bounds && placed.painted_anywhere() != content.painted_anywhere() {
                        notes.insert(t!("formats.psd.artwork_far_outside"));
                    }
                    image = Arc::new(placed);
                }
            } else {
                notes.insert(t!("formats.psd.artwork_far_outside"));
            }
        }
        let passes = kind == LayerKind::Group && record.blend.is_none() && has_blending(&layers, level);
        passing |= passes;
        merging |= kind == LayerKind::Group && (record.blend.is_some() || record.opacity != 255);
        let unknown = kind == LayerKind::Image && unread && image.is_blank();
        clipping.push(Clipping { unknown, blends_alone: record.blends_alone, passes });
        // Files call the lowest layer that has no opacity the background.
        let solid = record.channels.iter().all(|(id, _)| *id >= 0);
        let covers = record.bounds == Bounds { x: 0, y: 0, width: canvas.0 as i32, height: canvas.1 as i32 };
        let background = layers.is_empty() && kind == LayerKind::Image && solid && covers;
        layers.push(Layer {
            name: if record.name.is_empty() { t!("names.numbered_layer", layers = layers.len() + 1) } else { record.name },
            kind,
            level,
            visible: record.visible,
            locked: record.locked,
            opacity: record.opacity,
            blend: record.blend.unwrap_or_default(),
            collapsed: record.place == Place::Group { collapsed: true },
            cels: Cels::new(image, 1),
            continuous: false,
            background,
            clipped: record.clipped,
            only_shape: false,
            user_data: UserData { color: record.color, ..UserData::default() },
            id: None,
            key: Default::default(),
        });
    }
    // Groups that have a start but no end.
    while level > 0 {
        level -= 1;
        notes.insert(t!("formats.psd.damaged_groups"));
        let mut group = Sprite::new(1, 1).layers.remove(0);
        (group.name, group.kind, group.level) = (t!("names.group").into(), LayerKind::Group, level);
        group.cels = Cels::new(Arc::clone(&blank), 1);
        layers.push(group);
    }
    if layers.is_empty() {
        return Err(ImageError::Damaged);
    }
    if passing && merging {
        notes.insert(t!("formats.psd.pass_through_groups"));
    }
    let mut sprite = Sprite::new(canvas.0, canvas.1);
    sprite.layers = layers;
    sprite.blend_groups = merging;
    if !sprite.has_proper_background() {
        sprite.layers[0].background = false;
    }
    settle_clipping(&mut sprite, &clipping, notes);
    Ok(sprite)
}

/// Releases layers that have nothing to be clipped to, and says what looks
/// different from how it was. Groups without an end are not in `about`.
fn settle_clipping(sprite: &mut Sprite, about: &[Clipping], notes: &mut Notes) {
    // From the top, as a released one would be a base for those above.
    for layer in (0..sprite.layers.len()).rev() {
        sprite.layers[layer].clipped &= sprite.base_of(layer).is_some();
    }
    for (base, own) in about.iter().enumerate() {
        let clipped = sprite.clipped_to(base);
        if clipped.is_empty() {
            continue;
        }
        if own.unknown {
            // They would all be gone without its shape.
            clipped.iter().for_each(|layer| sprite.layers[*layer].clipped = false);
            notes.insert(t!("formats.psd.clipping_masks"));
            continue;
        }
        if own.blends_alone && sprite.layers[base].blend != BlendMode::Normal {
            notes.insert(t!("formats.psd.clipping_masks_apart"));
        }
        // Stacks are put together on their own.
        if own.passes || clipped.iter().any(|layer| about.get(*layer).is_some_and(|about| about.passes)) {
            notes.insert(t!("formats.psd.pass_through_groups"));
        }
    }
}

/// Whether something in the group that comes next on some level looks different
/// depending on what is below the group.
fn has_blending(layers: &[Layer], level: u16) -> bool {
    layers.iter().rev().take_while(|layer| layer.level > level).any(|layer| layer.blend != BlendMode::Normal)
}

const _: () = assert!(MAX_SIZE as i32 <= FARTHEST);
