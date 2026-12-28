//! Reading and writing `.aseprite` files, following the published format:
//! <https://github.com/aseprite/aseprite/blob/main/docs/ase-file-specs.md>

use std::{collections::BTreeSet, error::Error, fmt, io::Read as _, io::Write as _, sync::Arc};

use flate2::{Compression, read::ZlibDecoder, write::ZlibEncoder};

use crate::{
    Color, Frame, Image, Layer, MAX_SIZE, Region, Sprite, TRANSPARENT, palette, sprite::scale_u8,
};

const FILE_MAGIC: u16 = 0xA5E0;
const FRAME_MAGIC: u16 = 0xF1FA;
const HEADER_SIZE: usize = 128;

const OLD_PALETTE: u16 = 0x0004;
const OLDER_PALETTE: u16 = 0x0011;
const LAYER: u16 = 0x2004;
const CEL: u16 = 0x2005;
const COLOR_PROFILE: u16 = 0x2007;
const TAGS: u16 = 0x2018;
const PALETTE: u16 = 0x2019;
const USER_DATA: u16 = 0x2020;
const SLICE: u16 = 0x2022;
const TILESET: u16 = 0x2023;

/// Keeps a small malicious file from asking for absurd amounts of memory.
const MAX_CELS: usize = 1 << 22;
const MAX_CEL_PIXELS: usize = 1 << 26;
const MAX_PALETTE: usize = 1 << 16;

#[derive(Debug, PartialEq, Eq)]
pub enum AsepriteError {
    NotAseprite,
    Damaged,
    TooLarge { width: u32, height: u32 },
    TooManyCels,
}

impl fmt::Display for AsepriteError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotAseprite => write!(f, "not an Aseprite file"),
            Self::Damaged => write!(f, "the file is damaged or incomplete"),
            Self::TooLarge { width, height } => write!(
                f,
                "sprite is {width}×{height}; the limit is {MAX_SIZE}×{MAX_SIZE}"
            ),
            Self::TooManyCels => write!(f, "too many layers and frames"),
        }
    }
}

impl Error for AsepriteError {}

type Result<T> = std::result::Result<T, AsepriteError>;

/// An opened file.
#[derive(Debug)]
pub struct Loaded {
    pub sprite: Sprite,
    /// Features the file uses that were converted or dropped. If this is not
    /// empty, saving over the original would lose something.
    pub unsupported: Vec<&'static str>,
}

/// Whether the data looks like an Aseprite file, whatever its name.
pub fn is_aseprite(bytes: &[u8]) -> bool {
    bytes.get(4..6) == Some(&FILE_MAGIC.to_le_bytes())
}

// Reading.

struct Reader<'a>(&'a [u8]);

impl<'a> Reader<'a> {
    fn bytes(&mut self, count: usize) -> Result<&'a [u8]> {
        let (head, tail) = self
            .0
            .split_at_checked(count)
            .ok_or(AsepriteError::Damaged)?;
        self.0 = tail;
        Ok(head)
    }

    fn array<const N: usize>(&mut self) -> Result<[u8; N]> {
        let mut out = [0; N];
        out.copy_from_slice(self.bytes(N)?);
        Ok(out)
    }

    fn u8(&mut self) -> Result<u8> {
        Ok(self.array::<1>()?[0])
    }

    fn u16(&mut self) -> Result<u16> {
        self.array().map(u16::from_le_bytes)
    }

    fn i16(&mut self) -> Result<i16> {
        self.array().map(i16::from_le_bytes)
    }

    fn u32(&mut self) -> Result<u32> {
        self.array().map(u32::from_le_bytes)
    }

    fn string(&mut self) -> Result<String> {
        let length = self.u16()?.into();
        Ok(String::from_utf8_lossy(self.bytes(length)?).into_owned())
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Depth {
    Rgba,
    Grey,
    Indexed,
}

/// A layer as numbered in the file, which counts groups too.
struct FileLayer {
    /// Position in the sprite, for layers we keep.
    index: Option<usize>,
    background: bool,
}

struct Loader {
    sprite: Sprite,
    blank: Arc<Image>,
    depth: Depth,
    transparent_index: u8,
    layer_opacity_valid: bool,
    file_layers: Vec<FileLayer>,
    /// Visibility of the groups around the next layer, outermost first.
    groups: Vec<bool>,
    palette: Vec<Color>,
    new_palette_seen: bool,
    unsupported: BTreeSet<&'static str>,
}

pub fn decode_aseprite(bytes: &[u8]) -> Result<Loaded> {
    if !is_aseprite(bytes) {
        return Err(AsepriteError::NotAseprite);
    }
    let mut file = Reader(bytes);
    let mut header = Reader(file.bytes(HEADER_SIZE)?);
    header.bytes(6)?;
    let frame_count = usize::from(header.u16()?);
    let (width, height) = (u32::from(header.u16()?), u32::from(header.u16()?));
    let depth = match header.u16()? {
        32 => Depth::Rgba,
        16 => Depth::Grey,
        8 => Depth::Indexed,
        _ => return Err(AsepriteError::Damaged),
    };
    let flags = header.u32()?;
    header.bytes(2 + 4 + 4)?;
    let transparent_index = header.u8()?;
    header.bytes(3 + 2)?;
    let pixel_ratio = (header.u8()?, header.u8()?);

    if frame_count == 0 || width == 0 || height == 0 {
        return Err(AsepriteError::Damaged);
    }
    if width > MAX_SIZE || height > MAX_SIZE {
        return Err(AsepriteError::TooLarge { width, height });
    }

    let mut loader = Loader {
        sprite: Sprite {
            width,
            height,
            layers: Vec::new(),
            frames: vec![Frame::default(); frame_count],
            palette: palette::DEFAULT.into(),
        },
        blank: Arc::new(Image::new(width, height)),
        depth,
        transparent_index,
        layer_opacity_valid: flags & 1 != 0,
        file_layers: Vec::new(),
        groups: Vec::new(),
        palette: Vec::new(),
        new_palette_seen: false,
        unsupported: BTreeSet::new(),
    };
    if depth != Depth::Rgba {
        loader.note("indexed or grayscale color");
    }
    if pixel_ratio.0 != pixel_ratio.1 && pixel_ratio.0 != 0 && pixel_ratio.1 != 0 {
        loader.note("non-square pixels");
    }
    for frame in 0..frame_count {
        loader.frame(frame, &mut file)?;
    }
    Ok(loader.finish())
}

impl Loader {
    fn note(&mut self, feature: &'static str) {
        self.unsupported.insert(feature);
    }

    fn frame(&mut self, frame: usize, file: &mut Reader<'_>) -> Result<()> {
        let size = file.u32()? as usize;
        let mut data = Reader(file.bytes(size.checked_sub(4).ok_or(AsepriteError::Damaged)?)?);
        if data.u16()? != FRAME_MAGIC {
            return Err(AsepriteError::Damaged);
        }
        let old_count = u32::from(data.u16()?);
        self.sprite.frames[frame].duration_ms = data.u16()?.max(1);
        data.bytes(2)?;
        let count = match data.u32()? {
            0 => old_count,
            count => count,
        };
        for _ in 0..count {
            let size = data.u32()? as usize;
            let kind = data.u16()?;
            let body = data.bytes(size.checked_sub(6).ok_or(AsepriteError::Damaged)?)?;
            self.chunk(frame, kind, Reader(body))?;
        }
        Ok(())
    }

    fn chunk(&mut self, frame: usize, kind: u16, mut data: Reader<'_>) -> Result<()> {
        match kind {
            LAYER => self.layer(&mut data)?,
            CEL => self.cel(frame, &mut data)?,
            PALETTE => self.new_palette(&mut data)?,
            OLD_PALETTE => self.old_palette(&mut data, false)?,
            OLDER_PALETTE => self.old_palette(&mut data, true)?,
            COLOR_PROFILE => {
                let (profile, flags) = (data.u16()?, data.u16()?);
                if profile > 1 || flags != 0 {
                    self.note("a color profile");
                }
            }
            TAGS => {
                if data.u16()? > 0 {
                    self.note("animation tags");
                }
            }
            SLICE => self.note("slices"),
            TILESET => self.note("tilemaps"),
            // Aseprite also writes empty ones, which carry nothing.
            USER_DATA => {
                if data.u32()? != 0 {
                    self.note("custom labels or properties");
                }
            }
            _ => self.note("other extra data"),
        }
        Ok(())
    }

    fn layer(&mut self, data: &mut Reader<'_>) -> Result<()> {
        let flags = data.u16()?;
        let kind = data.u16()?;
        let level = usize::from(data.u16()?);
        data.bytes(4)?;
        let blend_mode = data.u16()?;
        let opacity = data.u8()?;
        data.bytes(3)?;
        let name = data.string()?;

        self.groups.truncate(level);
        let visible = flags & 1 != 0 && self.groups.last() != Some(&false);
        let background = flags & 8 != 0;
        if background {
            self.note("a background layer");
        }
        if kind == 1 {
            self.note("layer groups");
            self.groups.push(visible);
        } else if kind != 0 {
            self.note("tilemaps");
        } else if flags & 64 != 0 {
            self.note("reference layers");
        }
        if kind != 0 || flags & 64 != 0 {
            self.file_layers.push(FileLayer {
                index: None,
                background,
            });
            return Ok(());
        }
        if blend_mode != 0 {
            self.note("blend modes");
        }
        if (self.sprite.layers.len() + 1) * self.sprite.frames.len() > MAX_CELS {
            return Err(AsepriteError::TooManyCels);
        }
        self.file_layers.push(FileLayer {
            index: Some(self.sprite.layers.len()),
            background,
        });
        self.sprite.layers.push(Layer {
            name,
            visible,
            locked: flags & 2 == 0,
            opacity: if self.layer_opacity_valid {
                opacity
            } else {
                255
            },
            cels: vec![Arc::clone(&self.blank); self.sprite.frames.len()],
        });
        Ok(())
    }

    fn cel(&mut self, frame: usize, data: &mut Reader<'_>) -> Result<()> {
        let layer = usize::from(data.u16()?);
        let (x, y) = (i32::from(data.i16()?), i32::from(data.i16()?));
        let opacity = data.u8()?;
        let kind = data.u16()?;
        let z_index = data.i16()?;
        data.bytes(5)?;
        let layer = self.file_layers.get(layer).ok_or(AsepriteError::Damaged)?;
        let background = layer.background;
        let Some(layer) = layer.index else {
            return Ok(());
        };
        if z_index != 0 {
            self.note("per-frame layer order");
        }

        let packed = match kind {
            0 | 2 => {
                let (width, height) = (usize::from(data.u16()?), usize::from(data.u16()?));
                self.unpack(data.0, width, height, kind == 2)
                    .map(|raw| (width, raw))?
            }
            1 => {
                let source = usize::from(data.u16()?);
                self.note("linked cels");
                let cels = &mut self.sprite.layers[layer].cels;
                let source = cels.get(source).ok_or(AsepriteError::Damaged)?;
                cels[frame] = Arc::clone(source);
                return Ok(());
            }
            _ => {
                self.note("tilemaps");
                return Ok(());
            }
        };

        if opacity != 255 {
            self.note("per-frame opacity");
        }
        let (width, raw) = packed;
        let mut image = Image::new(self.sprite.width, self.sprite.height);
        let mut cropped = false;
        for (i, bytes) in raw.chunks_exact(self.pixel_size()).enumerate() {
            let mut color = self.color(bytes, background);
            color[3] = scale_u8(color[3], opacity);
            if color[3] == 0 {
                continue;
            }
            let (column, row) = ((i % width) as i32, (i / width) as i32);
            match image.index(x + column, y + row) {
                Some(index) => {
                    image.replace(index, color);
                }
                None => cropped = true,
            }
        }
        if cropped {
            self.note("artwork outside the canvas");
        }
        self.sprite.layers[layer].cels[frame] = Arc::new(image);
        Ok(())
    }

    fn pixel_size(&self) -> usize {
        match self.depth {
            Depth::Rgba => 4,
            Depth::Grey => 2,
            Depth::Indexed => 1,
        }
    }

    fn unpack(&self, data: &[u8], width: usize, height: usize, zlib: bool) -> Result<Vec<u8>> {
        if width * height > MAX_CEL_PIXELS {
            return Err(AsepriteError::Damaged);
        }
        let size = width * height * self.pixel_size();
        let mut raw = Vec::new();
        if zlib {
            ZlibDecoder::new(data)
                .take(size as u64)
                .read_to_end(&mut raw)
                .map_err(|_| AsepriteError::Damaged)?;
        } else {
            raw.extend_from_slice(&data[..size.min(data.len())]);
        }
        if raw.len() == size {
            Ok(raw)
        } else {
            Err(AsepriteError::Damaged)
        }
    }

    fn color(&self, bytes: &[u8], background: bool) -> Color {
        match *bytes {
            [r, g, b, a] => [r, g, b, a],
            [grey, alpha] => [grey, grey, grey, alpha],
            [index] if index == self.transparent_index && !background => TRANSPARENT,
            [index] => {
                let color = self.palette.get(usize::from(index));
                color.copied().unwrap_or([0, 0, 0, 255])
            }
            _ => TRANSPARENT,
        }
    }

    fn new_palette(&mut self, data: &mut Reader<'_>) -> Result<()> {
        let size = data.u32()? as usize;
        let (first, last) = (data.u32()? as usize, data.u32()? as usize);
        data.bytes(8)?;
        if size > MAX_PALETTE || first > last || last >= size {
            return Err(AsepriteError::Damaged);
        }
        self.new_palette_seen = true;
        self.palette.resize(size, [0, 0, 0, 255]);
        for entry in &mut self.palette[first..=last] {
            let named = data.u16()? & 1 != 0;
            *entry = data.array()?;
            if named {
                data.string()?;
                self.unsupported.insert("palette color names");
            }
        }
        Ok(())
    }

    fn old_palette(&mut self, data: &mut Reader<'_>, six_bit: bool) -> Result<()> {
        if self.new_palette_seen {
            return Ok(());
        }
        let mut index = 0;
        for _ in 0..data.u16()? {
            index += usize::from(data.u8()?);
            let count = match data.u8()? {
                0 => 256,
                count => usize::from(count),
            };
            for _ in 0..count {
                let mut rgb: [u8; 3] = data.array()?;
                if six_bit {
                    rgb = rgb.map(|c| (u32::from(c.min(63)) * 255 / 63) as u8);
                }
                if index >= self.palette.len() {
                    self.palette.resize(index + 1, [0, 0, 0, 255]);
                }
                self.palette[index] = [rgb[0], rgb[1], rgb[2], 255];
                index += 1;
            }
        }
        Ok(())
    }

    fn finish(mut self) -> Loaded {
        if !self.palette.is_empty() {
            self.sprite.palette = self.palette.into();
        }
        if self.sprite.layers.is_empty() {
            let mut layer = Sprite::new(1, 1).layers.remove(0);
            layer.cels = vec![self.blank; self.sprite.frames.len()];
            self.sprite.layers.push(layer);
        }
        Loaded {
            sprite: self.sprite,
            unsupported: self.unsupported.into_iter().collect(),
        }
    }
}

// Writing.

pub fn encode_aseprite(sprite: &Sprite) -> Vec<u8> {
    let mut out = vec![0; 4];
    put16(&mut out, FILE_MAGIC);
    put16(&mut out, sprite.frames.len() as u16);
    put16(&mut out, sprite.width as u16);
    put16(&mut out, sprite.height as u16);
    put16(&mut out, 32);
    // Layer opacity is valid.
    put32(&mut out, 1);
    put16(&mut out, sprite.frames[0].duration_ms);
    out.extend([0; 4 + 4 + 1 + 3]);
    put16(&mut out, sprite.palette.len() as u16);
    // Square pixels, then the default 16×16 grid at 0, 0.
    out.extend([1, 1, 0, 0, 0, 0, 16, 0, 16, 0]);
    out.resize(HEADER_SIZE, 0);

    for (index, frame) in sprite.frames.iter().enumerate() {
        let mut chunks = Vec::new();
        if index == 0 {
            chunks.push(color_profile_chunk());
            chunks.push(palette_chunk(&sprite.palette));
            chunks.extend(sprite.layers.iter().map(layer_chunk));
        }
        for (layer, content) in sprite.layers.iter().enumerate() {
            if let Some(region) = content.cels[index].painted_region() {
                chunks.push(cel_chunk(layer, &content.cels[index], region));
            }
        }
        let size: usize = chunks.iter().map(Vec::len).sum();
        put32(&mut out, (16 + size) as u32);
        put16(&mut out, FRAME_MAGIC);
        put16(&mut out, chunks.len().min(0xFFFF) as u16);
        put16(&mut out, frame.duration_ms);
        put16(&mut out, 0);
        put32(&mut out, chunks.len() as u32);
        chunks.iter().for_each(|chunk| out.extend(chunk));
    }
    let size = out.len() as u32;
    out[..4].copy_from_slice(&size.to_le_bytes());
    out
}

fn put16(out: &mut Vec<u8>, value: u16) {
    out.extend(value.to_le_bytes());
}

fn put32(out: &mut Vec<u8>, value: u32) {
    out.extend(value.to_le_bytes());
}

fn chunk(kind: u16, body: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(body.len() + 6);
    put32(&mut out, (body.len() + 6) as u32);
    put16(&mut out, kind);
    out.extend(body);
    out
}

fn color_profile_chunk() -> Vec<u8> {
    let mut body = Vec::new();
    // sRGB, no special gamma.
    put16(&mut body, 1);
    body.resize(16, 0);
    chunk(COLOR_PROFILE, &body)
}

fn palette_chunk(palette: &[Color]) -> Vec<u8> {
    let mut body = Vec::new();
    put32(&mut body, palette.len() as u32);
    put32(&mut body, 0);
    put32(&mut body, palette.len() as u32 - 1);
    body.extend([0; 8]);
    for color in palette {
        put16(&mut body, 0);
        body.extend(color);
    }
    chunk(PALETTE, &body)
}

fn layer_chunk(layer: &Layer) -> Vec<u8> {
    let mut body = Vec::new();
    put16(
        &mut body,
        u16::from(layer.visible) | u16::from(!layer.locked) << 1,
    );
    // Normal layer, level 0, default size 0×0, normal blending.
    body.extend([0; 2 + 2 + 2 + 2 + 2]);
    body.push(layer.opacity);
    body.extend([0; 3]);
    let name = &layer.name[..layer.name.floor_char_boundary(u16::MAX.into())];
    put16(&mut body, name.len() as u16);
    body.extend(name.as_bytes());
    chunk(LAYER, &body)
}

fn cel_chunk(layer: usize, image: &Image, region: Region) -> Vec<u8> {
    let mut body = Vec::new();
    put16(&mut body, layer as u16);
    put16(&mut body, region.x as u16);
    put16(&mut body, region.y as u16);
    body.push(255);
    put16(&mut body, 2);
    body.extend([0; 2 + 5]);
    put16(&mut body, region.width as u16);
    put16(&mut body, region.height as u16);

    let Region {
        x,
        y,
        width,
        height,
    } = region;
    let mut zlib = ZlibEncoder::new(body, Compression::default());
    let rows = image.pixels().chunks_exact(image.width() as usize);
    for row in rows.skip(y as usize).take(height as usize) {
        let row = &row[x as usize..(x + width) as usize];
        zlib.write_all(row.as_flattened())
            .expect("writing to memory cannot fail");
    }
    let body = zlib.finish().expect("writing to memory cannot fail");
    chunk(CEL, &body)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Document;

    fn sample() -> Sprite {
        let mut doc = Document::new(20, 12);
        doc.line((3, 2), (15, 9), 2, [200, 40, 30, 255]);
        doc.rename_layer(0, "Körper");
        doc.add_layer();
        doc.add_frame(true);
        doc.stamp(19, 11, 1, [1, 2, 3, 77]);
        doc.set_layer_opacity(1, 90);
        doc.set_frame_duration(1, 250);
        doc.add_frame(false);
        doc.toggle_layer_visible(0);
        doc.toggle_layer_locked(1);
        doc.sprite().clone()
    }

    #[test]
    fn round_trip_keeps_everything() {
        let sprite = sample();
        let loaded = decode_aseprite(&encode_aseprite(&sprite)).unwrap();
        assert_eq!(loaded.sprite, sprite);
        assert!(loaded.unsupported.is_empty(), "{:?}", loaded.unsupported);
    }

    #[test]
    fn damaged_files_are_errors_not_crashes() {
        let good = encode_aseprite(&sample());
        for length in 0..good.len() {
            assert!(decode_aseprite(&good[..length]).is_err());
        }
        // Any outcome is fine here, as long as it returns.
        for position in 0..good.len() {
            for value in [0, 1, 0x7F, 0xFF] {
                let mut bad = good.clone();
                bad[position] = value;
                if let Ok(loaded) = decode_aseprite(&bad) {
                    encode_aseprite(&loaded.sprite);
                }
            }
        }
    }
}
