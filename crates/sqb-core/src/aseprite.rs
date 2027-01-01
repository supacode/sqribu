//! Reading and writing `.aseprite` files, following the published format:
//! <https://github.com/aseprite/aseprite/blob/main/docs/ase-file-specs.md>

use std::{collections::BTreeSet, error::Error, fmt, io::Read as _, io::Write, sync::Arc};

use flate2::{Compression, read::ZlibDecoder, write::ZlibEncoder};

use crate::{
    Area, BlendMode, Bounds, Color, ColorMode, ColorProfile, Direction, Frame, Grid, Image, LABEL_COLORS, Layer, LayerKind,
    MAX_INDEXED, MAX_SIZE, MAX_TILES, Pixel, PixelShape, Slice, SliceKey, Sprite, TRANSPARENT, Tag,
    Tile, TileFlips, Tileset, UserData, Uuid, canvas::{picture_at, picture_of}, cels::Cels, color_mode::index_pixel, color_names::ColorNames, progress::{counted, is_stopped}, slice::MAX_EXTENT, external_files::{ExternalFiles, ExternalTileset},
};

mod external;
mod user_data;

const FILE_MAGIC: u16 = 0xA5E0;
const FRAME_MAGIC: u16 = 0xF1FA;
const HEADER_SIZE: usize = 128;

const OLD_PALETTE: u16 = 0x0004;
const OLDER_PALETTE: u16 = 0x0011;
const LAYER: u16 = 0x2004;
const CEL: u16 = 0x2005;
const CEL_EXTRA: u16 = 0x2006;
const COLOR_PROFILE: u16 = 0x2007;
const EXTERNAL_FILES: u16 = 0x2008;
const TAGS: u16 = 0x2018;
const PALETTE: u16 = 0x2019;
const USER_DATA: u16 = 0x2020;
const SLICE: u16 = 0x2022;
const TILESET: u16 = 0x2023;

/// Says that a color profile has a gamma of its own.
const FIXED_GAMMA: u16 = 1;

// Parts of a tile in a tilemap, as this module writes them.
const TILE_INDEX: u32 = 0x1FFF_FFFF;
const TILE_FLIP_X: u32 = 0x8000_0000;
const TILE_FLIP_Y: u32 = 0x4000_0000;
const TILE_SWAP_AXES: u32 = 0x2000_0000;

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
            Self::NotAseprite => write!(f, "{}", t!("formats.aseprite.wrong_kind")),
            Self::Damaged => write!(f, "{}", t!("formats.aseprite.damaged")),
            Self::TooLarge { width, height } => write!(f, "{}", t!("formats.aseprite.too_large", width = width, height = height, max_size = MAX_SIZE)),
            Self::TooManyCels => write!(f, "{}", t!("formats.aseprite.too_many_cels")),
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
    /// Whether the file says what its colors stand for. If not, the profile of the
    /// sprite is just what is usual for such files.
    pub has_profile: bool,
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

    fn i32(&mut self) -> Result<i32> {
        self.array().map(i32::from_le_bytes)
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

/// What the loader needs to remember about a layer, besides the layer itself.
struct FileLayer {
    /// Position in the sprite, for layers we keep.
    index: Option<usize>,
    background: bool,
    /// Kept here because the layer may have to become a plain image.
    tileset: Option<usize>,
}

/// What the next user data chunk belongs to.
#[derive(Clone, Copy)]
enum Owner {
    /// Until the first of the others.
    Sprite,
    Tag(usize),
    Slice(usize),
    /// By its position in [`Loader::sprite`].
    Layer(usize),
    /// The layer and frame.
    Cel(usize, usize),
    /// Those of its tiles come after it.
    Tileset(usize),
    /// The tileset and the tile.
    Tile(usize, usize),
    Other,
}

struct Loader {
    /// Layers are in file order, with groups before their contents, until
    /// [`Self::finish`].
    sprite: Sprite,
    blank: Arc<Image>,
    depth: Depth,
    transparent_index: u8,
    layer_opacity_valid: bool,
    has_profile: bool,
    file_layers: Vec<FileLayer>,
    /// Level of the next layer if it is as deep as possible.
    deepest: u16,
    /// For each tileset, its ID and whether tile 0 is the empty one.
    file_tilesets: Vec<(u32, bool)>,
    external_files: external::Entries,
    owner: Owner,
    /// The layer and frame of the last cel.
    last_cel: Option<(usize, usize)>,
    palette: Vec<Color>,
    names: ColorNames,
    /// What they were at the end of each frame so far.
    palettes: Vec<(Arc<[Color]>, ColorNames)>,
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
    // Square ones may have no size.
    let pixel_shape = PixelShape::of(header.u8()?, header.u8()?);
    let (x, y) = (i32::from(header.i16()?), i32::from(header.i16()?));
    let (grid_width, grid_height) = (i32::from(header.u16()?), i32::from(header.u16()?));
    // Files without a grid have no size for it.
    let grid = if grid_width == 0 || grid_height == 0 {
        Grid::default()
    } else {
        Grid { x, y, width: grid_width, height: grid_height, isometric: false }.checked()
    };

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
            color_mode: match depth {
                Depth::Indexed => ColorMode::Indexed {
                    transparent: transparent_index,
                },
                Depth::Grey => ColorMode::Gray,
                Depth::Rgba => ColorMode::Rgb,
            },
            blend_groups: flags & 2 != 0,
            layer_ids: flags & 4 != 0,
            grid,
            pixel_shape,
            color_profile: ColorProfile::None,
            ..Sprite::new(1, 1)
        },
        blank: Arc::new(Image::new(width, height)),
        depth,
        transparent_index,
        layer_opacity_valid: flags & 1 != 0,
        has_profile: false,
        file_layers: Vec::new(),
        deepest: 0,
        file_tilesets: Vec::new(),
        external_files: external::Entries::new(),
        owner: Owner::Sprite,
        last_cel: None,
        palette: Vec::new(),
        names: ColorNames::default(),
        palettes: Vec::new(),
        new_palette_seen: false,
        unsupported: BTreeSet::new(),
    };
    for frame in counted(0..frame_count, 0.0..1.0) {
        loader.frame(frame, &mut file)?;
    }
    if is_stopped() {
        return Err(AsepriteError::Damaged);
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
        let most = if self.depth == Depth::Indexed { MAX_INDEXED } else { MAX_PALETTE };
        let palette = &self.palette[..self.palette.len().min(most)];
        let same = self.palettes.last().filter(|(last, _)| **last == *palette).map(|(last, _)| Arc::clone(last));
        let names = self.names.moved(|place| (place < palette.len()).then_some(place));
        self.palettes.push((same.unwrap_or_else(|| palette.into()), names));
        Ok(())
    }

    fn chunk(&mut self, frame: usize, kind: u16, mut data: Reader<'_>) -> Result<()> {
        let keeps_owner = match self.owner {
            // Its user data comes after the palette.
            Owner::Sprite => !matches!(kind, LAYER | CEL | TAGS | SLICE | TILESET),
            // This comes between a cel and its user data.
            _ => matches!(kind, USER_DATA | CEL_EXTRA),
        };
        if !keeps_owner {
            self.owner = Owner::Other;
        }
        match kind {
            LAYER => self.layer(&mut data)?,
            CEL => self.cel(frame, &mut data)?,
            CEL_EXTRA => self.cel_extra(&mut data)?,
            PALETTE => self.new_palette(&mut data)?,
            OLD_PALETTE => self.old_palette(&mut data, false)?,
            OLDER_PALETTE => self.old_palette(&mut data, true)?,
            COLOR_PROFILE => self.color_profile(&mut data)?,
            TAGS => self.tags(&mut data)?,
            SLICE => self.slice(&mut data)?,
            TILESET => self.tileset(&mut data)?,
            EXTERNAL_FILES => external::read(&mut data, &mut self.external_files)?,
            USER_DATA => self.user_data(&mut data)?,
            _ => self.note(t!("formats.aseprite.other_extra_data")),
        }
        Ok(())
    }

    fn color_profile(&mut self, data: &mut Reader<'_>) -> Result<()> {
        let (kind, flags, gamma) = (data.u16()?, data.u16()?, data.i32()?);
        self.has_profile = kind <= 2;
        self.sprite.color_profile = match kind {
            // The gamma also counts if there is nothing else.
            0 | 1 if flags & FIXED_GAMMA != 0 => ColorProfile::Gamma(gamma),
            0 => ColorProfile::None,
            1 => ColorProfile::Srgb,
            2 => {
                data.bytes(8)?;
                let length = data.u32()? as usize;
                ColorProfile::embedded(data.bytes(length)?.to_vec())
            }
            _ => {
                self.note(t!("formats.aseprite.unknown_color_profile"));
                return Ok(());
            }
        };
        if flags & !FIXED_GAMMA != 0 || kind == 2 && flags != 0 {
            self.note(t!("formats.aseprite.unknown_color_profile"));
        }
        Ok(())
    }

    fn layer(&mut self, data: &mut Reader<'_>) -> Result<()> {
        let flags = data.u16()?;
        let kind = data.u16()?;
        let level = data.u16()?.min(self.deepest);
        data.bytes(4)?;
        let blend_mode = usize::from(data.u16()?);
        let opacity = data.u8()?;
        data.bytes(3)?;
        let name = data.string()?;

        let background = flags & 8 != 0;
        let mut file_layer = FileLayer {
            index: None,
            background,
            tileset: None,
        };
        let kind = match kind {
            0 if flags & 64 != 0 => LayerKind::Reference,
            0 => LayerKind::Image,
            1 => LayerKind::Group,
            2 => {
                let id = data.u32()?;
                let known = self.file_tilesets.iter().position(|(known, _)| *known == id);
                file_layer.tileset = known;
                if known.is_none() {
                    self.note(t!("formats.aseprite.tilemaps_without_tileset"));
                }
                known.map_or(LayerKind::Image, |tileset| LayerKind::Tilemap { tileset })
            }
            _ => {
                self.note(t!("formats.aseprite.unknown_layer_kinds"));
                self.file_layers.push(file_layer);
                return Ok(());
            }
        };
        // All zeros stand for none.
        let id = if self.sprite.layer_ids { Some(data.array()?).filter(|id| *id != [0; 16]) } else { None };
        let is_group = kind == LayerKind::Group;
        self.deepest = level.saturating_add(u16::from(is_group));

        // Without the file-wide setting these mean nothing for groups.
        let plain = is_group && !self.sprite.blend_groups;
        let blend = match BlendMode::ALL.get(blend_mode) {
            _ if plain => BlendMode::Normal,
            Some(mode) => *mode,
            None => {
                self.note(t!("formats.aseprite.unknown_blend_modes"));
                BlendMode::Normal
            }
        };
        if (self.sprite.layers.len() + 1) * self.sprite.frames.len() > MAX_CELS {
            return Err(AsepriteError::TooManyCels);
        }
        file_layer.index = Some(self.sprite.layers.len());
        self.owner = Owner::Layer(self.sprite.layers.len());
        self.file_layers.push(file_layer);
        let blank = match kind {
            LayerKind::Image => Arc::clone(&self.blank),
            LayerKind::Group | LayerKind::Reference => Arc::new(Image::new(1, 1)),
            LayerKind::Tilemap { tileset } => self.blank_grid(tileset),
        };
        self.sprite.layers.push(Layer {
            name,
            kind,
            level,
            visible: flags & 1 != 0,
            locked: flags & 2 == 0,
            opacity: if self.layer_opacity_valid && !plain {
                opacity
            } else {
                255
            },
            blend,
            collapsed: is_group && flags & 32 != 0,
            cels: Cels::new(blank, self.sprite.frames.len()),
            continuous: flags & 16 != 0 && !is_group,
            background,
            clipped: false,
            only_shape: false,
            user_data: UserData::default(),
            id: id.map(Uuid),
            key: Default::default(),
        });
        Ok(())
    }

    fn blank_grid(&self, tileset: usize) -> Arc<Image> {
        let tileset = &self.sprite.tilesets[tileset];
        let (width, height) = tileset.grid_size(self.sprite.width, self.sprite.height);
        Arc::new(Image::new(width, height))
    }

    fn cel(&mut self, frame: usize, data: &mut Reader<'_>) -> Result<()> {
        let layer = usize::from(data.u16()?);
        let (x, y) = (i32::from(data.i16()?), i32::from(data.i16()?));
        let opacity = data.u8()?;
        let kind = data.u16()?;
        let z_index = data.i16()?;
        data.bytes(5)?;
        let layer = self.file_layers.get(layer).ok_or(AsepriteError::Damaged)?;
        let (background, tileset) = (layer.background, layer.tileset);
        self.last_cel = layer.index.map(|layer| (layer, frame));
        let Some(layer) = layer.index else {
            return Ok(());
        };
        let is_group = self.sprite.layers[layer].is_group();
        if !is_group {
            self.owner = Owner::Cel(layer, frame);
        }
        if kind == 1 {
            let source = usize::from(data.u16()?);
            if source >= self.sprite.frames.len() {
                return Err(AsepriteError::Damaged);
            }
            if !is_group {
                self.sprite.layers[layer].cels.link(frame, source);
                self.sprite.layers[layer].cels.set_z_index(frame, z_index);
            }
            return Ok(());
        }
        if !is_group {
            self.sprite.layers[layer].cels.set_z_index(frame, z_index);
        }
        self.sprite.layers[layer].cels.set_opacity(frame, opacity);
        if kind == 3 {
            return match tileset {
                Some(tileset) => self.tile_cel(frame, layer, tileset, (x, y), data),
                None => Ok(()),
            };
        }
        // Pixels only make sense in image layers.
        if kind > 3 || is_group || tileset.is_some() {
            self.note(t!("formats.aseprite.unknown_cel_kinds"));
            return Ok(());
        }

        let (width, height) = (usize::from(data.u16()?), usize::from(data.u16()?));
        let size = self.pixel_size();
        let raw = unpack(data.0, width * height, size, kind == 2)?;
        if raw.is_empty() {
            return Ok(());
        }
        let pixels = raw.chunks_exact(size).map(|bytes| {
            let pixel = self.pixel(bytes, background);
            if pixel[3] == 0 { TRANSPARENT } else { pixel }
        });
        let content = Image::from_pixels(width as u32, height as u32, pixels.collect());
        if self.sprite.layers[layer].is_reference() {
            let cels = &mut self.sprite.layers[layer].cels;
            // A blank one is nowhere.
            if !content.is_blank() {
                cels[frame] = Arc::new(content);
                cels.set_area(frame, Area::new(x.into(), y.into(), width as f64, height as f64));
            }
            return Ok(());
        }
        self.place_cel(layer, frame, (x, y), &content);
        Ok(())
    }

    /// The exact place of the cel before, which only matters for references.
    fn cel_extra(&mut self, data: &mut Reader<'_>) -> Result<()> {
        let precise = data.u32()? & 1 != 0;
        let area = [data.i32()?, data.i32()?, data.i32()?, data.i32()?];
        let Some((layer, frame)) = self.last_cel.filter(|_| precise) else {
            return Ok(());
        };
        let layer = &mut self.sprite.layers[layer];
        if !layer.is_reference() {
            self.note(t!("formats.aseprite.other_extra_data"));
        } else if area[2] > 0 && area[3] > 0 && !layer.cels[frame].is_blank() {
            layer.cels.set_area(frame, Area::from_file(area));
        }
        Ok(())
    }

    /// Fills a cel, with the corner of `content` at a pixel or cell.
    fn place_cel(&mut self, layer: usize, frame: usize, corner: (i32, i32), content: &Image) {
        let size = match self.sprite.layers[layer].tileset() {
            Some(tileset) => {
                self.sprite.tilesets[tileset].grid_size(self.sprite.width, self.sprite.height)
            }
            None => (self.sprite.width, self.sprite.height),
        };
        let image = Image::placed(size, corner, content);
        if image.painted_anywhere() != content.painted_anywhere() {
            self.note(t!("formats.aseprite.artwork_far_outside"));
        }
        let cels = &mut self.sprite.layers[layer].cels;
        cels[frame] = Arc::new(image);
        cels.set_bounds(frame, Some(content.bounds_at(corner)));
    }

    fn tile_cel(
        &mut self,
        frame: usize,
        layer: usize,
        tileset: usize,
        (left, top): (i32, i32),
        data: &mut Reader<'_>,
    ) -> Result<()> {
        let (width, height) = (usize::from(data.u16()?), usize::from(data.u16()?));
        if data.u16()? != 32 {
            return Err(AsepriteError::Damaged);
        }
        let [index_mask, flip_x, flip_y, swap_axes] =
            [data.u32()?, data.u32()?, data.u32()?, data.u32()?];
        data.bytes(10)?;
        let raw = unpack(data.0, width * height, 4, true)?;

        let count = self.sprite.tilesets[tileset].tiles.len();
        let zero_is_empty = self.file_tilesets[tileset].1;
        let mut missing = false;
        let mut tiles = Vec::with_capacity(width * height);
        for bytes in raw.as_chunks().0 {
            let value = u32::from_le_bytes(*bytes);
            let index = if zero_is_empty {
                (value & index_mask) as usize
            } else if value == u32::MAX {
                0
            } else {
                (value & index_mask) as usize + 1
            };
            missing |= index >= count;
            tiles.push(if index == 0 || index >= count {
                Tile::EMPTY
            } else {
                Tile {
                    index: index as u16,
                    flip_x: value & flip_x != 0,
                    flip_y: value & flip_y != 0,
                    swap_axes: value & swap_axes != 0,
                }
            });
        }
        if missing {
            self.note(t!("formats.aseprite.missing_tiles"));
        }

        let set = &self.sprite.tilesets[tileset];
        let (tile_width, tile_height) = (set.tile_width as i32, set.tile_height as i32);
        let on_grid = left % tile_width == 0 && top % tile_height == 0;
        if !on_grid && self.sprite.layers[layer].kind != LayerKind::Image {
            self.note(t!("formats.aseprite.tilemaps_off_grid"));
            self.make_image(layer);
        }
        if tiles.is_empty() {
            return Ok(());
        }
        let cells = tiles.into_iter().map(|tile| if tile == Tile::EMPTY { TRANSPARENT } else { tile.to_pixel() });
        let cells = Image::from_pixels(width as u32, height as u32, cells.collect());
        if self.sprite.layers[layer].kind != LayerKind::Image {
            self.place_cel(layer, frame, (left / tile_width, top / tile_height), &cells);
            return Ok(());
        }
        let set = &self.sprite.tilesets[tileset];
        let picture = picture_at((left, top), set, &cells, (self.sprite.width, self.sprite.height));
        self.sprite.layers[layer].cels[frame] = Arc::new(picture);
        Ok(())
    }

    /// Turns a tilemap into a plain layer that looks the same.
    fn make_image(&mut self, layer: usize) {
        let Some(tileset) = self.sprite.layers[layer].tileset() else {
            return;
        };
        let size = (self.sprite.width, self.sprite.height);
        for frame in self.sprite.layers[layer].cels.firsts() {
            let cel = &self.sprite.layers[layer].cels[frame];
            let image = if cel.is_blank() {
                Arc::clone(&self.blank)
            } else {
                Arc::new(picture_of(&self.sprite.tilesets[tileset], cel, size))
            };
            self.sprite.layers[layer].cels[frame] = image;
        }
        self.sprite.layers[layer].kind = LayerKind::Image;
    }

    fn tileset(&mut self, data: &mut Reader<'_>) -> Result<()> {
        let id = data.u32()?;
        let flags = data.u32()?;
        let count = data.u32()? as usize;
        let (width, height) = (u32::from(data.u16()?), u32::from(data.u16()?));
        let base_index = data.i16()?;
        data.bytes(14)?;
        let name = data.string()?;
        // Room is needed for an empty tile, which old files do not have.
        if width == 0 || height == 0 || width > MAX_SIZE || height > MAX_SIZE || count >= MAX_TILES
        {
            return Err(AsepriteError::Damaged);
        }
        let zero_is_empty = flags & 4 != 0;
        let mut tileset = Tileset {
            base_index,
            flips: TileFlips { x: flags & 8 != 0, y: flags & 16 != 0, diagonal: flags & 32 != 0 },
            ..Tileset::new(name, width, height)
        };
        let pixels = width as usize * height as usize;
        if flags & 1 != 0 {
            let (file, id) = (data.u32()?, data.u32()?);
            match self.external_files.get(&file) {
                Some(file) => tileset.external = Some(ExternalTileset { file: file.name.clone(), id }),
                None => self.note(t!("formats.aseprite.external_tilesets")),
            }
            if flags & 2 == 0 {
                if pixels * count > MAX_CEL_PIXELS {
                    return Err(AsepriteError::Damaged);
                }
                // The tiles are only in the other file. Tilemaps still have to know them.
                let blank = Arc::clone(&tileset.tiles[0]);
                tileset.tiles.resize((count + usize::from(!zero_is_empty)).max(1), blank);
            }
        }
        if flags & 2 != 0 {
            data.u32()?;
            let raw = unpack(data.0, pixels * count, self.pixel_size(), true)?;
            let size = pixels * self.pixel_size();
            for tile in raw.chunks_exact(size).skip(usize::from(zero_is_empty)) {
                let tile = tile.chunks_exact(self.pixel_size());
                let tile = tile.map(|bytes| self.pixel(bytes, false)).collect();
                let tile = Image::from_pixels(width, height, tile);
                tileset.tiles.push(Arc::new(tile));
            }
        }
        self.file_tilesets.push((id, zero_is_empty));
        self.owner = Owner::Tileset(self.sprite.tilesets.len());
        self.sprite.tilesets.push(tileset);
        Ok(())
    }

    fn tags(&mut self, data: &mut Reader<'_>) -> Result<()> {
        let count = data.u16()?;
        data.bytes(8)?;
        let last_frame = self.sprite.frames.len() - 1;
        self.owner = Owner::Tag(self.sprite.tags.len());
        for _ in 0..count {
            let (from, to) = (usize::from(data.u16()?), usize::from(data.u16()?));
            let direction = usize::from(data.u8()?);
            let repeat = data.u16()?;
            data.bytes(6)?;
            let [r, g, b]: [u8; 3] = data.array()?;
            data.bytes(1)?;
            let to = to.min(last_frame);
            self.sprite.tags.push(Tag {
                from: from.min(to),
                to,
                direction: Direction::ALL.get(direction).copied().unwrap_or_default(),
                repeat,
                color: [r, g, b, 255],
                name: data.string()?,
                text: String::new(),
                properties: Default::default(),
                extensions: Default::default(),
                key: Default::default(),
            });
        }
        Ok(())
    }

    fn slice(&mut self, data: &mut Reader<'_>) -> Result<()> {
        let count = data.u32()?;
        let flags = data.u32()?;
        data.bytes(4)?;
        let name = data.string()?;
        let position = |data: &mut Reader<'_>| -> Result<(i32, i32)> {
            let mut next = || Ok(data.i32()?.clamp(-MAX_EXTENT, MAX_EXTENT));
            Ok((next()?, next()?))
        };
        let bounds = |data: &mut Reader<'_>| -> Result<Bounds> {
            let (x, y) = position(data)?;
            let mut side = || Ok(data.u32()?.min(MAX_EXTENT as u32) as i32);
            Ok(Bounds {
                x,
                y,
                width: side()?,
                height: side()?,
            })
        };
        let mut keys = Vec::new();
        for _ in 0..count {
            let key = SliceKey {
                frame: data.u32()? as usize,
                bounds: bounds(data)?,
                center: (flags & 1 != 0).then(|| bounds(data)).transpose()?,
                pivot: (flags & 2 != 0).then(|| position(data)).transpose()?,
            };
            if key.frame < self.sprite.frames.len() {
                keys.push(key);
            }
        }
        keys.sort_by_key(|key| key.frame);
        keys.dedup_by_key(|key| key.frame);
        if !keys.is_empty() {
            self.owner = Owner::Slice(self.sprite.slices.len());
            self.sprite.slices.push(Slice {
                name,
                color: LABEL_COLORS[0],
                text: String::new(),
                properties: Default::default(),
                extensions: Default::default(),
                keys,
                key: Default::default(),
            });
        }
        Ok(())
    }

    /// Aseprite also writes empty ones, which carry nothing.
    fn user_data(&mut self, data: &mut Reader<'_>) -> Result<()> {
        let (mut found, mut lost) = user_data::read(data, &self.external_files)?;
        match self.owner {
            Owner::Sprite => {
                self.owner = Owner::Other;
                *self.sprite.user_data = std::mem::take(&mut found);
            }
            Owner::Layer(index) => self.sprite.layers[index].user_data = std::mem::take(&mut found),
            Owner::Cel(layer, frame) => {
                *self.sprite.layers[layer].cels.user_data_mut(frame) = std::mem::take(&mut found);
            }
            Owner::Tag(index) => {
                self.owner = Owner::Tag(index + 1);
                if let Some(tag) = self.sprite.tags.get_mut(index) {
                    tag.set_user_data(std::mem::take(&mut found));
                }
            }
            Owner::Slice(index) => self.sprite.slices[index].set_user_data(std::mem::take(&mut found)),
            Owner::Tileset(index) => {
                // Tile 0 may have become tile 1, to make room for the empty one.
                let first = usize::from(!self.file_tilesets[index].1);
                self.owner = Owner::Tile(index, first);
                self.sprite.tilesets[index].user_data = std::mem::take(&mut found);
            }
            Owner::Tile(index, tile) => {
                self.owner = Owner::Tile(index, tile + 1);
                let tileset = &mut self.sprite.tilesets[index];
                if tile < tileset.tiles.len() {
                    tileset.set_tile_user_data(tile, std::mem::take(&mut found));
                }
            }
            Owner::Other => {}
        }
        lost |= !found.is_empty();
        if lost {
            self.note(t!("formats.aseprite.custom_properties"));
        }
        Ok(())
    }

    fn pixel_size(&self) -> usize {
        match self.depth {
            Depth::Rgba => 4,
            Depth::Grey => 2,
            Depth::Indexed => 1,
        }
    }

    fn pixel(&self, bytes: &[u8], background: bool) -> Pixel {
        match *bytes {
            [_, _, _, 0] | [_, 0] => TRANSPARENT,
            [r, g, b, a] => [r, g, b, a],
            [grey, alpha] => [grey, grey, grey, alpha],
            [index] if index != self.transparent_index => index_pixel(index),
            // The background has no holes, so there it is a color.
            [index] if background => index_pixel(index),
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
        for place in first..=last {
            let named = data.u16()? & 1 != 0;
            self.palette[place] = data.array()?;
            let name = if named { data.string()? } else { String::new() };
            self.names.set(place, &name);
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
        // Frames before the first palette have the usual one.
        let usual = Arc::clone(&self.sprite.palette);
        let missing = self.palettes.iter_mut().filter(|(palette, _)| palette.is_empty());
        missing.for_each(|(palette, _)| *palette = Arc::clone(&usual));
        self.sprite.set_palettes(&self.palettes);
        // Groups go above their contents.
        let mut open: Vec<Layer> = Vec::new();
        let mut layers = Vec::with_capacity(self.sprite.layers.len());
        for layer in self.sprite.layers {
            while open.len() > usize::from(layer.level) {
                layers.extend(open.pop());
            }
            if layer.is_group() {
                open.push(layer);
            } else {
                layers.push(layer);
            }
        }
        layers.extend(open.into_iter().rev());
        self.sprite.layers = layers;
        let flagged = self.sprite.layers.iter().filter(|layer| layer.background).count();
        let proper = self.sprite.has_background() && self.sprite.has_proper_background();
        if flagged > 0 && !(flagged == 1 && proper) {
            // It would change if it had to follow our rules.
            self.unsupported.insert(t!("formats.aseprite.unusual_background"));
            self.sprite.layers.iter_mut().for_each(|layer| layer.background = false);
            self.sprite.settle_solid_index(&[]);
        }

        if self.sprite.layers.is_empty() {
            let mut layer = Sprite::new(1, 1).layers.remove(0);
            layer.cels = Cels::new(self.blank, self.sprite.frames.len());
            self.sprite.layers.push(layer);
        }
        self.sprite.settle_layer_ids();
        // Those that saving comes up with anyway need not be kept.
        if !external::Links::of(&self.sprite).are(&self.external_files) {
            self.sprite.external_files = ExternalFiles::new(self.external_files);
        }
        self.sprite.tilesets.iter_mut().for_each(Tileset::find_shelf);
        self.sprite.layers.iter_mut().for_each(Layer::find_clipping);
        self.sprite.find_grid();
        Loaded {
            has_profile: self.has_profile,
            sprite: self.sprite,
            unsupported: self.unsupported.into_iter().collect(),
        }
    }
}

/// Reads `count` items of `size` bytes each.
fn unpack(data: &[u8], count: usize, size: usize, zlib: bool) -> Result<Vec<u8>> {
    if count > MAX_CEL_PIXELS {
        return Err(AsepriteError::Damaged);
    }
    let size = count * size;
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

// Writing.

pub fn encode_aseprite(sprite: &Sprite) -> Vec<u8> {
    if sprite.has_shapes() {
        return encode_aseprite(&sprite.without_shapes());
    }
    if sprite.has_shelves() || sprite.has_clipping() || sprite.grid().isometric {
        let mut sprite = sprite.clone();
        sprite.shelves_as_data();
        sprite.clipping_as_data();
        sprite.grid_as_data();
        return encode(&sprite);
    }
    encode(sprite)
}

fn encode(sprite: &Sprite) -> Vec<u8> {
    let mut out = vec![0; 4];
    put16(&mut out, FILE_MAGIC);
    put16(&mut out, sprite.frames.len() as u16);
    put16(&mut out, sprite.width as u16);
    put16(&mut out, sprite.height as u16);
    let mode = sprite.color_mode;
    let (depth, transparent) = match mode {
        ColorMode::Rgb => (32, 0),
        ColorMode::Gray => (16, 0),
        ColorMode::Indexed { transparent } => (8, transparent),
    };
    put16(&mut out, depth);
    // Layer opacity is valid, and maybe that of groups. Layers may have IDs.
    put32(&mut out, 1 | u32::from(sprite.blend_groups) << 1 | u32::from(sprite.layer_ids) << 2);
    put16(&mut out, sprite.frames[0].duration_ms);
    out.extend([0; 4 + 4]);
    out.push(transparent);
    out.extend([0; 3]);
    put16(&mut out, sprite.palette_of(0).len() as u16);
    let (pixel_width, pixel_height) = sprite.pixel_shape.size();
    out.extend([pixel_width as u8, pixel_height as u8]);
    let Grid { x, y, width, height, .. } = sprite.grid;
    for value in [x, y, width, height] {
        put16(&mut out, value as u16);
    }
    out.resize(HEADER_SIZE, 0);

    let order = sprite.groups_first();
    let links = external::Links::of(sprite);
    for (index, frame) in sprite.frames.iter().enumerate() {
        let mut chunks = Vec::new();
        if index == 0 {
            chunks.push(color_profile_chunk(&sprite.color_profile));
            chunks.push(palette_chunk(sprite, 0));
            // Before everything that refers to it.
            chunks.extend(links.write());
            if !sprite.user_data.is_empty() {
                chunks.push(user_data::write(&sprite.user_data, &links));
            }
            for (id, tileset) in sprite.tilesets.iter().enumerate() {
                chunks.push(tileset_chunk(id, tileset, mode, &links));
                if !tileset.user_data.is_empty() || !tileset.notes.is_empty() {
                    chunks.push(user_data::write(&tileset.user_data, &links));
                }
                // All of them or none, as only their order says whose they are.
                if !tileset.notes.is_empty() {
                    chunks.extend((0..tileset.tiles.len()).map(|tile| user_data::write(tileset.tile_user_data(tile), &links)));
                }
            }
            if !sprite.tags.is_empty() {
                chunks.push(tags_chunk(&sprite.tags));
                chunks.extend(sprite.tags.iter().map(|tag| user_data::write(&tag.user_data(), &links)));
            }
            for layer in order.iter().map(|i| &sprite.layers[*i]) {
                chunks.push(layer_chunk(layer));
                if !layer.user_data.is_empty() {
                    chunks.push(user_data::write(&layer.user_data, &links));
                }
            }
            for slice in sprite.slices.iter().filter(|slice| slice.is_anywhere()) {
                chunks.push(slice_chunk(slice));
                chunks.push(user_data::write(&slice.user_data(), &links));
            }
        } else if sprite.palette_of(index) != sprite.palette_of(index - 1)
            || sprite.color_names_of(index) != sprite.color_names_of(index - 1)
        {
            chunks.push(palette_chunk(sprite, index));
        }
        for (position, layer) in order.iter().enumerate() {
            let layer = &sprite.layers[*layer];
            if layer.is_group() {
                continue;
            }
            let (cel, opacity) = (&layer.cels[index], layer.cels.opacity(index));
            let source = layer.cels.first_link(index);
            // Empty ones are left out, unless there is something to know about
            // them. Those are a single empty pixel, or tile.
            let z_index = layer.cels.z_index(index);
            let data = layer.cels.user_data(index);
            let matters = opacity != 255 || z_index != 0 || layer.cels.is_linked(index) || !data.is_empty();
            // Linked ones share that of the first.
            let data = (source == index && !data.is_empty()).then(|| user_data::write(data, &links));
            let tileset = layer.tileset().map(|i| &sprite.tilesets[i]);
            if layer.is_reference() && !cel.is_blank() {
                let area = layer.cels.area(index);
                let corner = (area.x.floor().max(f64::from(i16::MIN)) as i32, area.y.floor().max(f64::from(i16::MIN)) as i32);
                let link = (source != index).then_some(source);
                let place = CelPlace { layer: position, corner, opacity, z_index, link };
                chunks.push(cel_chunk(place, cel, None, mode));
                chunks.push(cel_extra_chunk(area));
                chunks.extend(data);
                continue;
            }
            let whole = whole_cel(cel, tileset).or_else(|| matters.then(|| ((0, 0), Image::new(1, 1))));
            if let Some((corner, image)) = whole {
                let link = (source != index).then_some(source);
                let place = CelPlace { layer: position, corner, opacity, z_index, link };
                chunks.push(cel_chunk(place, &image, tileset, mode));
                chunks.extend(data);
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

fn put_string(out: &mut Vec<u8>, text: &str) {
    let text = &text[..text.floor_char_boundary(u16::MAX.into())];
    put16(out, text.len() as u16);
    out.extend(text.as_bytes());
}

fn chunk(kind: u16, body: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(body.len() + 6);
    put32(&mut out, (body.len() + 6) as u32);
    put16(&mut out, kind);
    out.extend(body);
    out
}

fn color_profile_chunk(profile: &ColorProfile) -> Vec<u8> {
    let (kind, gamma) = match profile {
        ColorProfile::None => (0, None),
        ColorProfile::Srgb => (1, None),
        ColorProfile::Gamma(gamma) => (1, Some(*gamma)),
        ColorProfile::Icc(_) => (2, None),
    };
    let mut body = Vec::new();
    put16(&mut body, kind);
    put16(&mut body, if gamma.is_some() { FIXED_GAMMA } else { 0 });
    body.extend(gamma.unwrap_or(0).to_le_bytes());
    body.resize(16, 0);
    if let ColorProfile::Icc(profile) = profile {
        put32(&mut body, profile.bytes().len() as u32);
        body.extend(profile.bytes());
    }
    chunk(COLOR_PROFILE, &body)
}

fn palette_chunk(sprite: &Sprite, frame: usize) -> Vec<u8> {
    let (palette, names) = (sprite.palette_of(frame), sprite.color_names_of(frame));
    let mut body = Vec::new();
    put32(&mut body, palette.len() as u32);
    put32(&mut body, 0);
    put32(&mut body, palette.len() as u32 - 1);
    body.extend([0; 8]);
    for (place, color) in palette.iter().enumerate() {
        let name = names.get(place);
        put16(&mut body, name.is_some().into());
        body.extend(color);
        if let Some(name) = name {
            put_string(&mut body, name);
        }
    }
    chunk(PALETTE, &body)
}

fn layer_chunk(layer: &Layer) -> Vec<u8> {
    let mut body = Vec::new();
    let flags = u16::from(layer.visible)
        | u16::from(!layer.locked) << 1
        // The background cannot be moved, which has a flag too.
        | if layer.background { 4 | 8 } else { 0 }
        | u16::from(layer.continuous) << 4
        | u16::from(layer.collapsed) << 5
        | u16::from(layer.is_reference()) << 6;
    put16(&mut body, flags);
    let kind = match layer.kind {
        LayerKind::Image | LayerKind::Reference => 0,
        LayerKind::Group => 1,
        LayerKind::Tilemap { .. } => 2,
    };
    put16(&mut body, kind);
    put16(&mut body, layer.level);
    // Default size 0×0.
    body.extend([0; 2 + 2]);
    put16(&mut body, layer.blend as u16);
    body.push(layer.opacity);
    body.extend([0; 3]);
    put_string(&mut body, &layer.name);
    if let Some(tileset) = layer.tileset() {
        put32(&mut body, tileset as u32);
    }
    if let Some(id) = layer.id {
        body.extend(id.0);
    }
    chunk(LAYER, &body)
}

fn put_pixels(out: &mut impl Write, pixels: &[Pixel], mode: ColorMode) {
    let written = match mode {
        ColorMode::Rgb => out.write_all(pixels.as_flattened()),
        ColorMode::Gray => {
            let bytes: Vec<u8> = pixels.iter().flat_map(|pixel| [pixel[0], pixel[3]]).collect();
            out.write_all(&bytes)
        }
        ColorMode::Indexed { transparent } => {
            let index = |pixel: &Pixel| if pixel[3] == 0 { transparent } else { pixel[0] };
            let bytes: Vec<u8> = pixels.iter().map(index).collect();
            out.write_all(&bytes)
        }
    };
    written.expect("writing to memory cannot fail");
}

fn put_tiles(out: &mut impl Write, pixels: &[Pixel]) {
    let bytes: Vec<u8> = pixels
        .iter()
        .flat_map(|pixel| {
            let tile = Tile::from_pixel(*pixel);
            let flag = |on: bool, mask: u32| if on { mask } else { 0 };
            let value = u32::from(tile.index)
                | flag(tile.flip_x, TILE_FLIP_X)
                | flag(tile.flip_y, TILE_FLIP_Y)
                | flag(tile.swap_axes, TILE_SWAP_AXES);
            value.to_le_bytes()
        })
        .collect();
    out.write_all(&bytes).expect("writing to memory cannot fail");
}

/// Everything in a cel that a file can have, and where its corner is in pixels.
fn whole_cel(cel: &Image, tileset: Option<&Tileset>) -> Option<((i32, i32), Image)> {
    let unit = tileset.map_or((1, 1), |t| (t.tile_width as i32, t.tile_height as i32));
    let (place, image) = cel.whole()?;
    let first = |unit: i32| i32::from(i16::MIN) / unit;
    let count = |unit: i32| i32::from(i16::MAX) / unit - first(unit) + 1;
    let known = Bounds {
        x: first(unit.0),
        y: first(unit.1),
        width: count(unit.0),
        height: count(unit.1),
    };
    // Only tiles can be that far away.
    let part = place.intersection(known);
    if part.is_empty() {
        return None;
    }
    let image = if part == place { image } else { cel.on_canvas(part).without_outside() };
    Some(((part.x * unit.0, part.y * unit.1), image))
}

/// Images are stored in pixels, tilemaps in tiles of their tileset.
struct CelPlace {
    layer: usize,
    corner: (i32, i32),
    opacity: u8,
    z_index: i16,
    /// The earlier frame that has the same cel.
    link: Option<usize>,
}

fn cel_chunk(
    place: CelPlace,
    image: &Image,
    tileset: Option<&Tileset>,
    mode: ColorMode,
) -> Vec<u8> {
    let mut body = Vec::new();
    put16(&mut body, place.layer as u16);
    body.extend((place.corner.0 as i16).to_le_bytes());
    body.extend((place.corner.1 as i16).to_le_bytes());
    body.push(place.opacity);
    let kind = match (place.link, tileset) {
        (Some(_), _) => 1,
        (None, Some(_)) => 3,
        (None, None) => 2,
    };
    put16(&mut body, kind);
    put16(&mut body, place.z_index as u16);
    body.extend([0; 5]);
    if let Some(source) = place.link {
        put16(&mut body, source as u16);
        return chunk(CEL, &body);
    }
    put16(&mut body, image.width() as u16);
    put16(&mut body, image.height() as u16);
    if tileset.is_some() {
        put16(&mut body, 32);
        for mask in [TILE_INDEX, TILE_FLIP_X, TILE_FLIP_Y, TILE_SWAP_AXES] {
            put32(&mut body, mask);
        }
        body.extend([0; 10]);
    }

    let mut zlib = ZlibEncoder::new(body, Compression::default());
    if tileset.is_some() {
        put_tiles(&mut zlib, image.pixels());
    } else {
        put_pixels(&mut zlib, image.pixels(), mode);
    }
    let body = zlib.finish().expect("writing to memory cannot fail");
    chunk(CEL, &body)
}

fn cel_extra_chunk(area: Area) -> Vec<u8> {
    let mut body = Vec::new();
    // It has a precise place.
    put32(&mut body, 1);
    body.extend(area.to_file().into_iter().flat_map(i32::to_le_bytes));
    body.extend([0; 16]);
    chunk(CEL_EXTRA, &body)
}

fn tileset_chunk(id: usize, tileset: &Tileset, mode: ColorMode, links: &external::Links<'_>) -> Vec<u8> {
    let mut body = Vec::new();
    put32(&mut body, id as u32);
    // The tiles are in this file, unless they never were, and tile 0 is the empty one.
    let embedded = !tileset.lacks_tiles();
    let place = u32::from(tileset.external.is_some()) | u32::from(embedded) << 1;
    let TileFlips { x, y, diagonal } = tileset.flips;
    let flips = u32::from(x) << 3 | u32::from(y) << 4 | u32::from(diagonal) << 5;
    put32(&mut body, place | 4 | flips);
    put32(&mut body, tileset.tiles.len() as u32);
    put16(&mut body, tileset.tile_width as u16);
    put16(&mut body, tileset.tile_height as u16);
    body.extend(tileset.base_index.to_le_bytes());
    body.extend([0; 14]);
    put_string(&mut body, &tileset.name);
    if let Some(external) = &tileset.external {
        put32(&mut body, links.tileset_file(&external.file));
        put32(&mut body, external.id);
    }
    if !embedded {
        return chunk(TILESET, &body);
    }
    let mut zlib = ZlibEncoder::new(Vec::new(), Compression::default());
    for tile in &tileset.tiles {
        put_pixels(&mut zlib, tile.pixels(), mode);
    }
    let pixels = zlib.finish().expect("writing to memory cannot fail");
    put32(&mut body, pixels.len() as u32);
    body.extend(pixels);
    chunk(TILESET, &body)
}

fn tags_chunk(tags: &[Tag]) -> Vec<u8> {
    let tags = &tags[..tags.len().min(u16::MAX.into())];
    let mut body = Vec::new();
    put16(&mut body, tags.len() as u16);
    body.extend([0; 8]);
    for tag in tags {
        put16(&mut body, tag.from as u16);
        put16(&mut body, tag.to as u16);
        body.push(tag.direction as u8);
        put16(&mut body, tag.repeat);
        body.extend([0; 6]);
        // Older versions look for the colour here.
        body.extend(&tag.color[..3]);
        body.push(0);
        put_string(&mut body, &tag.name);
    }
    chunk(TAGS, &body)
}

fn slice_chunk(slice: &Slice) -> Vec<u8> {
    let first = &slice.keys[0];
    let mut body = Vec::new();
    put32(&mut body, slice.keys.len() as u32);
    let flags = u32::from(first.center.is_some()) | u32::from(first.pivot.is_some()) << 1;
    put32(&mut body, flags);
    put32(&mut body, 0);
    put_string(&mut body, &slice.name);
    for key in &slice.keys {
        put32(&mut body, key.frame as u32);
        for bounds in [Some(key.bounds), key.center].into_iter().flatten() {
            for value in [bounds.x, bounds.y, bounds.width, bounds.height] {
                body.extend(value.to_le_bytes());
            }
        }
        if let Some((x, y)) = key.pivot {
            body.extend(x.to_le_bytes());
            body.extend(y.to_le_bytes());
        }
    }
    chunk(SLICE, &body)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{CelRange, Document, SpriteProperties, TilesetProperties};

    fn sample() -> Sprite {
        let mut doc = Document::new(20, 12);
        doc.line((3, 2), (15, 9), 2, [200, 40, 30, 255]);
        doc.rename_layer(0, "Körper");
        doc.set_grid(Grid { x: -3, y: 5, width: 7, height: 300, ..Grid::default() });
        doc.add_layer();
        doc.add_frame(true);
        doc.stamp(19, 11, 1, [1, 2, 3, 77]);
        doc.set_layer_opacity(1, 90);
        doc.set_frame_duration(1, 250);
        doc.add_frame(false);
        doc.toggle_layer_visible(0);
        doc.toggle_layer_locked(1);
        doc.group_layer();
        doc.set_layer_blend(1, BlendMode::SoftLight);
        doc.set_layer_opacity(2, 180);
        doc.toggle_group_collapsed(2);
        doc.add_tilemap(None, 8, 8);
        let tilemap = doc.active_layer();
        doc.line((2, 2), (18, 11), 1, [9, 8, 7, 255]);
        doc.rename_layer(tilemap, "Boden");
        let user_data = user_data::tests::sample();
        let (text, properties) = (user_data.text.clone(), user_data.properties.clone());
        doc.add_tag(doc.suggest_tag());
        doc.add_tag(Tag {
            direction: Direction::PingPong,
            repeat: 3,
            text,
            properties,
            ..doc.suggest_tag()
        });
        let walls = TilesetProperties { user_data: user_data.clone(), ..doc.sprite().tilesets()[0].properties() };
        doc.set_tileset_properties(0, walls);
        doc.change_tile_user_data(0, &[0, 2], &UserData::default(), &user_data);
        let slice = doc.add_slice(Bounds::around((-3, 2), (9, 9)));
        let mut key = doc.sprite().slices()[slice].keys()[0];
        key.pivot = Some((4, -1));
        key.center = Some(Bounds::around((2, 2), (5, 5)));
        doc.set_slice_key(slice, key);
        doc.add_slice_key(slice);
        doc.change_user_data(&[1, 2], &UserData::default(), &user_data);
        doc.set_slice_user_data(slice, user_data.clone());
        // Also on the tilemap, and on cels without any artwork.
        let cels = CelRange::between((0, 1), (tilemap, 2));
        doc.change_cel_user_data(&cels, &UserData::default(), &user_data);
        doc.duplicate_cels(&CelRange::between((0, 1), (0, 1)), true);
        let pixel_shape = PixelShape::High;
        doc.set_sprite_properties(SpriteProperties { user_data, pixel_shape, ..doc.sprite().properties() });
        doc.sprite().clone()
    }

    fn indexed_sample() -> Sprite {
        let mut doc = Document::from_sprite(sample());
        doc.convert_to_indexed();
        doc.sprite().clone()
    }

    #[test]
    fn round_trip_keeps_everything() {
        for sprite in [sample(), indexed_sample()] {
            let loaded = decode_aseprite(&encode_aseprite(&sprite)).unwrap();
            assert_eq!(loaded.sprite, sprite);
            assert!(loaded.unsupported.is_empty(), "{:?}", loaded.unsupported);
        }
    }

    /// A file with these chunks in its only frame, laid out by hand.
    fn file_with(chunks: &[(u16, Vec<u8>)]) -> Vec<u8> {
        let mut out = vec![0; 128];
        out[4..6].copy_from_slice(&[0xE0, 0xA5]);
        // One frame, 4 × 3 pixels, RGBA, and layers with an opacity.
        for (at, value) in [(6, 1), (8, 4), (10, 3), (12, 32), (14, 1)] {
            out[at] = value;
        }
        let size: usize = chunks.iter().map(|(_, body)| 6 + body.len()).sum();
        out.extend((16 + size as u32).to_le_bytes());
        out.extend([0xFA, 0xF1, chunks.len() as u8, 0, 100, 0, 0, 0, chunks.len() as u8, 0, 0, 0]);
        for (kind, body) in chunks {
            out.extend((6 + body.len() as u32).to_le_bytes());
            out.extend(kind.to_le_bytes());
            out.extend(body);
        }
        let size = (out.len() as u32).to_le_bytes();
        out[..4].copy_from_slice(&size);
        out
    }

    #[test]
    fn the_sprite_has_the_user_data_after_the_palette() {
        // Two colors from index 0 to 1, neither with a name.
        let mut palette = vec![2, 0, 0, 0, 0, 0, 0, 0, 1, 0, 0, 0];
        palette.extend([0; 8]);
        palette.extend([0, 0, 0, 0, 0, 255, 0, 0, 255, 255, 255, 255]);
        let old_palette = vec![1, 0, 0, 2, 0, 0, 0, 255, 255, 255];
        // Has a text and a color.
        let notes = |text: &str| {
            let mut body = vec![3, 0, 0, 0, text.len() as u8, 0];
            body.extend(text.bytes());
            body.extend([10, 20, 30, 255]);
            body
        };
        // Visible and editable, with a blend mode, an opacity and a name.
        let layer = vec![3, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 255, 0, 0, 0, 1, 0, b'a'];
        let profile = vec![0; 16];

        let chunks = [(0x2007, profile), (0x2019, palette), (0x0004, old_palette), (0x2020, notes("hero")), (0x2004, layer.clone()), (0x2020, notes("arm"))];
        let loaded = decode_aseprite(&file_with(&chunks)).unwrap();
        assert!(loaded.unsupported.is_empty(), "{:?}", loaded.unsupported);
        let named = |text: &str| UserData { color: Some([10, 20, 30, 255]), text: text.into(), ..UserData::default() };
        assert_eq!(*loaded.sprite.user_data, named("hero"));
        assert_eq!(loaded.sprite.layers[0].user_data, named("arm"));
        // It is written at the same place.
        let written = encode_aseprite(&loaded.sprite);
        let kinds = |bytes: &[u8]| {
            let (mut at, mut kinds) = (128 + 16, Vec::new());
            while at < bytes.len() {
                kinds.push(u16::from_le_bytes([bytes[at + 4], bytes[at + 5]]));
                at += u32::from_le_bytes(bytes[at..at + 4].try_into().unwrap()) as usize;
            }
            kinds
        };
        assert_eq!(kinds(&written), [0x2007, 0x2019, 0x2020, 0x2004, 0x2020]);

        // Behind a layer, it is that of the layer.
        let loaded = decode_aseprite(&file_with(&[(0x2004, layer), (0x2020, notes("arm"))])).unwrap();
        assert!(loaded.sprite.user_data.is_empty());
    }

    /// An entry of the chunk with external files.
    fn entry(id: u32, kind: u8, name: &str) -> Vec<u8> {
        let mut out = id.to_le_bytes().to_vec();
        out.push(kind);
        out.extend([0; 7]);
        put_string(&mut out, name);
        out
    }

    fn entries(all: &[Vec<u8>]) -> (u16, Vec<u8>) {
        let mut body = (all.len() as u32).to_le_bytes().to_vec();
        body.extend([0; 8]);
        body.extend(all.concat());
        (0x2008, body)
    }

    #[test]
    fn extensions_keep_their_names_and_numbers() {
        let layer = vec![3, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 255, 0, 0, 0, 1, 0, b'a'];
        // Properties of extension 7: "b" is true.
        let mut notes = vec![4, 0, 0, 0, 20, 0, 0, 0, 1, 0, 0, 0, 7, 0, 0, 0, 1, 0, 0, 0];
        notes.extend([1, 0, b'b', 1, 0, 1]);
        notes[4] = notes.len() as u8 - 4;
        // Also some that nothing refers to, and one of a kind that does not exist yet.
        let files = entries(&[entry(1, 2, "unused"), entry(7, 2, "maker/one"), entry(9, 0, "a.gpl"), entry(12, 200, "?")]);
        let chunks = [files.clone(), (0x2004, layer), (0x2020, notes.clone())];
        let loaded = decode_aseprite(&file_with(&chunks)).unwrap();
        assert!(loaded.unsupported.is_empty(), "{:?}", loaded.unsupported);
        let data = &loaded.sprite.layers[0].user_data;
        assert_eq!(data.extensions.iter().map(|(name, map)| (name, map.len())).collect::<Vec<_>>(), [("maker/one", 1)]);
        let written = encode_aseprite(&loaded.sprite);
        for body in [&files.1, &notes] {
            assert!(written.windows(body.len()).any(|part| part == body));
        }

        // Another extension gets the first number that is free.
        let mut sprite = loaded.sprite;
        let more = [("maker/two".to_owned(), vec![("c".to_owned(), crate::Value::Bool(true))])];
        sprite.user_data.extensions = crate::ExtensionData::new(more.into());
        let again = decode_aseprite(&encode_aseprite(&sprite)).unwrap().sprite;
        assert_eq!(again.user_data, sprite.user_data);
        assert_eq!(again.external_files.iter().map(|(id, _)| id).collect::<Vec<_>>(), [1, 2, 7, 9, 12]);
    }

    #[test]
    fn tilesets_keep_their_links_to_other_files() {
        // Number 0, only a link and tile 0 is empty, three tiles of 2 x 1, the first number and
        // no name. It is tileset 5 of file 8.
        let mut tileset = vec![0, 0, 0, 0, 5, 0, 0, 0, 3, 0, 0, 0, 2, 0, 1, 0, 1, 0];
        tileset.extend([0; 16]);
        tileset.extend([8, 0, 0, 0, 5, 0, 0, 0]);
        let layer = vec![3, 0, 2, 0, 0, 0, 0, 0, 0, 0, 0, 0, 255, 0, 0, 0, 1, 0, b'a', 0, 0, 0, 0];
        // One tile, the second one.
        let mut cel = vec![0, 0, 0, 0, 0, 0, 255, 3, 0, 0, 0, 0, 0, 0, 0, 0, 1, 0, 1, 0, 32, 0];
        [TILE_INDEX, TILE_FLIP_X, TILE_FLIP_Y, TILE_SWAP_AXES].into_iter().for_each(|mask| put32(&mut cel, mask));
        cel.extend([0; 10]);
        let mut zlib = ZlibEncoder::new(cel, Compression::default());
        zlib.write_all(&[2, 0, 0, 0]).unwrap();
        let cel = zlib.finish().unwrap();
        // Something else may have the same name, and nothing looks for the file.
        let files = entries(&[entry(3, 0, "../walls.aseprite"), entry(8, 1, "../walls.aseprite")]);
        let chunks = [files.clone(), (0x2023, tileset.clone()), (0x2004, layer), (0x2005, cel.clone())];
        let loaded = decode_aseprite(&file_with(&chunks)).unwrap();
        assert!(loaded.unsupported.is_empty(), "{:?}", loaded.unsupported);
        let sprite = &loaded.sprite;
        assert_eq!((sprite.tilesets[0].tiles.len(), sprite.tilesets[0].external_file()), (3, Some("../walls.aseprite")));
        assert_eq!(sprite.files_with_tiles(), ["../walls.aseprite"]);
        assert_eq!(Tile::from_pixel(sprite.layers[0].cel(0).pixels()[0]).index, 2);
        // They are written as they were.
        let written = encode_aseprite(sprite);
        for body in [&files.1, &tileset, &cel] {
            assert!(written.windows(body.len()).any(|part| part == body));
        }

        // Tiles that were drawn here are saved here, and the link stays.
        let mut doc = Document::from_sprite(sprite.clone());
        doc.stamp(0, 0, 1, [9, 8, 7, 255]);
        doc.commit();
        doc.duplicate_tileset(0, None);
        assert_eq!(doc.sprite().tilesets[1].external_file(), Some("../walls.aseprite"));
        assert!(doc.sprite().files_with_tiles().is_empty());
        let again = decode_aseprite(&encode_aseprite(doc.sprite())).unwrap();
        assert!(again.unsupported.is_empty() && again.sprite == *doc.sprite());

        // Without its entry the link leads nowhere, and there are no tiles without end.
        let nowhere = decode_aseprite(&file_with(&[(0x2023, tileset.clone())])).unwrap();
        assert_eq!(nowhere.unsupported, ["external tilesets"]);
        tileset[8..16].copy_from_slice(&[0xFF, 0xFF, 0, 0, 0xFF, 0xFF, 0xFF, 0]);
        assert!(decode_aseprite(&file_with(&[files, (0x2023, tileset)])).is_err());
    }

    #[test]
    fn tiles_have_the_user_data_after_their_tileset() {
        for zero_is_empty in [false, true] {
            // An ID, flags, two tiles of 1 × 1, the first number and no name.
            let mut tileset = vec![0, 0, 0, 0, if zero_is_empty { 6 } else { 2 }, 0, 0, 0, 2, 0, 0, 0, 1, 0, 1, 0, 1, 0];
            tileset.extend([0; 16]);
            let mut zlib = ZlibEncoder::new(Vec::new(), Compression::default());
            zlib.write_all(&[0, 0, 0, 0, 9, 9, 9, 255]).unwrap();
            let pixels = zlib.finish().unwrap();
            put32(&mut tileset, pixels.len() as u32);
            tileset.extend(pixels);
            let layer = vec![3, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 255, 0, 0, 0, 1, 0, b'a'];
            let notes = |text: u8| (0x2020, if text == 0 { vec![0; 4] } else { vec![1, 0, 0, 0, 1, 0, text] });
            let chunks = [(0x2023, tileset.clone()), notes(b's'), notes(0), notes(b't'), (0x2004, layer)];
            let loaded = decode_aseprite(&file_with(&chunks)).unwrap();
            assert!(loaded.unsupported.is_empty(), "{:?}", loaded.unsupported);
            let set = &loaded.sprite.tilesets[0];
            let last = set.tiles.len() - 1;
            assert_eq!((last, set.user_data.text.as_str()), (if zero_is_empty { 1 } else { 2 }, "s"));
            assert_eq!((set.tile_user_data(last).text.as_str(), set.notes.len()), ("t", 1));

            // There is no third one.
            let chunks = [(0x2023, tileset), notes(b's'), notes(0), notes(b't'), notes(b'u')];
            assert!(!decode_aseprite(&file_with(&chunks)).unwrap().unsupported.is_empty());
        }
    }

    #[test]
    fn artwork_very_far_away_comes_back() {
        let content = Image::from_pixels(3, 1, vec![[1, 0, 0, 255], [2, 0, 0, 255], [3, 0, 0, 255]]);
        let file = |place| {
            let mut sprite = Sprite::new(64, 48);
            sprite.layers[0].cels = Cels::new(Arc::new(Image::placed((64, 48), place, &content)), 1);
            assert_eq!(sprite.layers[0].cel(0).painted_anywhere(), 3);
            (encode_aseprite(&sprite), sprite)
        };
        for place in [(-32_768, 5), (32_765, 5), (7, 32_767), (-3, -20_000), (62, 0)] {
            let (bytes, sprite) = file(place);
            let loaded = decode_aseprite(&bytes).unwrap();
            assert!(loaded.unsupported.is_empty(), "{place:?}");
            assert_eq!(loaded.sprite, sprite, "{place:?}");
        }
        // One that goes on where no file can say that something is.
        let mut bytes = file((0x7D00, 5)).0;
        let at = bytes.windows(6).position(|part| part == [0, 0, 0, 0x7D, 5, 0]).unwrap();
        bytes[at + 2..at + 4].copy_from_slice(&0x7FFE_u16.to_le_bytes());
        assert_eq!(decode_aseprite(&bytes).unwrap().unsupported, ["artwork far outside the canvas"]);
    }

    #[test]
    fn pixels_have_the_shape_in_the_header() {
        let mut file = file_with(&[]);
        for (ratio, shape) in [
            ([0, 0], PixelShape::Square),
            ([1, 1], PixelShape::Square),
            ([3, 3], PixelShape::Square),
            ([2, 0], PixelShape::Square),
            ([2, 1], PixelShape::Wide),
            ([1, 2], PixelShape::High),
            ([4, 3], PixelShape::Other(4, 3)),
            ([10, 12], PixelShape::Other(5, 6)),
            ([255, 1], PixelShape::Other(255, 1)),
        ] {
            file[34..36].copy_from_slice(&ratio);
            let loaded = decode_aseprite(&file).unwrap();
            assert_eq!(loaded.sprite.pixel_shape(), shape, "{ratio:?}");
            assert!(loaded.unsupported.is_empty());
            let (width, height) = shape.size();
            assert_eq!(encode_aseprite(&loaded.sprite)[34..36], [width as u8, height as u8]);
        }
    }

    #[test]
    fn artwork_outside_the_canvas_is_kept() {
        for indexed in [false, true] {
            let mut doc = Document::from_sprite(if indexed { indexed_sample() } else { sample() });
            doc.set_canvas(Bounds { x: 8, y: 8, width: 5, height: 3 }).unwrap();
            let (sprite, outside) = (doc.sprite().clone(), |sprite: &Sprite| {
                let layers = sprite.layers.iter().filter(|layer| !layer.is_group());
                layers.filter(|layer| layer.cels.iter().any(|cel| cel.has_outside())).count()
            });
            assert_eq!(outside(&sprite), 3);
            let loaded = decode_aseprite(&encode_aseprite(&sprite)).unwrap();
            assert_eq!(loaded.sprite, sprite);
            assert!(loaded.unsupported.is_empty(), "{:?}", loaded.unsupported);
            let mut doc = Document::from_sprite(loaded.sprite);
            doc.set_canvas(Bounds { x: -8, y: -8, width: 20, height: 12 }).unwrap();
            let before = if indexed { indexed_sample() } else { sample() };
            for frame in 0..3 {
                assert_eq!(doc.sprite().flatten(frame), before.flatten(frame));
            }
        }
    }

    #[test]
    fn damaged_files_are_errors_not_crashes() {
        for good in [sample(), indexed_sample()].map(|s| encode_aseprite(&s)) {
            for length in 0..good.len() {
                assert!(decode_aseprite(&good[..length]).is_err());
            }
            // Any outcome is fine here, as long as it returns. This takes a while, so
            // several threads share the positions.
            const THREADS: usize = 6;
            let check = |first: usize| {
                for position in (first..good.len()).step_by(THREADS) {
                    for value in [0, 1, 0x7F, 0xFF] {
                        let mut bad = good.clone();
                        bad[position] = value;
                        if let Ok(loaded) = decode_aseprite(&bad) {
                            encode_aseprite(&loaded.sprite);
                            loaded.sprite.flatten(0);
                        }
                    }
                }
            };
            std::thread::scope(|scope| {
                let check = &check;
                (0..THREADS).for_each(|first| drop(scope.spawn(move || check(first))));
            });
        }
    }

    /// Reads every file in a folder, such as Aseprite's own `tests/sprites`:
    /// `ASEPRITE_SAMPLES=folder cargo test -p sqb-core samples -- --nocapture`
    #[test]
    fn samples() {
        let Some(folder) = std::env::var_os("ASEPRITE_SAMPLES") else {
            return;
        };
        for entry in std::fs::read_dir(folder).unwrap() {
            let path = entry.unwrap().path();
            let bytes = std::fs::read(&path).unwrap();
            if !is_aseprite(&bytes) {
                continue;
            }
            let loaded = decode_aseprite(&bytes).unwrap();
            let name = path.file_name().unwrap();
            println!("{name:?}: {:?}", loaded.unsupported);
            let again = decode_aseprite(&encode_aseprite(&loaded.sprite)).unwrap();
            assert_eq!(again.sprite, loaded.sprite, "{name:?}");
            assert!(again.unsupported.is_empty(), "{name:?}");
        }
    }
}
