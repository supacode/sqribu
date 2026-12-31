use std::sync::Arc;

use crate::{Bounds, Image, Key, Pixel, TRANSPARENT, TileFlips, UserData, external_files::ExternalTileset, shelf::Shelf, tile_notes::TileNotes};

/// Most tiles one tileset can hold, the empty one included.
pub const MAX_TILES: usize = 1 << 16;
/// Largest tile width or height offered for new tilesets.
pub const MAX_TILE_SIZE: u32 = 256;

/// One cell of a tilemap. Index 0 is the empty tile.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Tile {
    pub index: u16,
    pub flip_x: bool,
    pub flip_y: bool,
    /// Swaps rows and columns, after the flips. Only useful on square tiles.
    pub swap_axes: bool,
}

impl Tile {
    pub const EMPTY: Self = Self {
        index: 0,
        flip_x: false,
        flip_y: false,
        swap_axes: false,
    };

    /// How a tilemap's image stores this tile.
    pub fn to_pixel(self) -> Pixel {
        if self.index == 0 {
            return TRANSPARENT;
        }
        let [low, high] = self.index.to_le_bytes();
        let flags = u8::from(self.flip_x)
            | u8::from(self.flip_y) << 1
            | u8::from(self.swap_axes) << 2;
        [low, high, flags, 255]
    }

    pub fn from_pixel([low, high, flags, used]: Pixel) -> Self {
        if used == 0 {
            return Self::EMPTY;
        }
        Self {
            index: u16::from_le_bytes([low, high]),
            flip_x: flags & 1 != 0,
            flip_y: flags & 2 != 0,
            swap_axes: flags & 4 != 0,
        }
    }
}

/// Same-sized pictures that tilemap layers are put together from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Tileset {
    pub name: String,
    pub(crate) tile_width: u32,
    pub(crate) tile_height: u32,
    /// The first one is always there, and always blank.
    pub(crate) tiles: Vec<Arc<Image>>,
    /// The number shown for the first tile after the empty one.
    pub(crate) base_index: i16,
    /// Which flipped copies to do without.
    pub(crate) flips: TileFlips,
    pub user_data: UserData,
    /// The same for its tiles.
    pub(crate) notes: TileNotes,
    /// Tiles laid out for drawing with them.
    pub(crate) shelf: Shelf,
    /// Where its tiles are really from.
    pub(crate) external: Option<ExternalTileset>,
    pub key: Key,
}

impl Tileset {
    pub fn new(name: String, tile_width: u32, tile_height: u32) -> Self {
        Self {
            name,
            tile_width,
            tile_height,
            tiles: vec![Arc::new(Image::new(tile_width, tile_height))],
            base_index: 1,
            flips: TileFlips::default(),
            user_data: UserData::default(),
            notes: TileNotes::default(),
            shelf: Shelf::default(),
            external: None,
            key: Key::default(),
        }
    }

    pub fn tile_width(&self) -> u32 {
        self.tile_width
    }

    pub fn tile_height(&self) -> u32 {
        self.tile_height
    }

    /// All tiles, starting with the empty one.
    pub fn tiles(&self) -> &[Arc<Image>] {
        &self.tiles
    }

    /// How many cells it takes to cover a sprite.
    pub(crate) fn grid_size(&self, width: u32, height: u32) -> (u32, u32) {
        (
            width.div_ceil(self.tile_width),
            height.div_ceil(self.tile_height),
        )
    }

    /// Which pixel of the tile's picture shows at (`x`, `y`) within a cell.
    pub(crate) fn locate(&self, tile: Tile, x: u32, y: u32) -> Option<usize> {
        let mut x = x as i32;
        let mut y = y as i32;
        if tile.flip_x {
            x = self.tile_width as i32 - 1 - x;
        }
        if tile.flip_y {
            y = self.tile_height as i32 - 1 - y;
        }
        if tile.swap_axes {
            std::mem::swap(&mut x, &mut y);
        }
        self.tiles[0].index(x, y)
    }

    /// What shows at a pixel of a cell with this tile.
    pub fn pixel(&self, tile: Tile, x: u32, y: u32) -> Pixel {
        let image = self.tiles.get(usize::from(tile.index));
        match (image, self.locate(tile, x, y)) {
            (Some(image), Some(index)) => image.pixels()[index],
            _ => TRANSPARENT,
        }
    }

    /// What a cell with this tile looks like.
    pub(crate) fn look(&self, tile: Tile) -> Image {
        let bounds = Bounds { x: 0, y: 0, width: self.tile_width as i32, height: self.tile_height as i32 };
        Image::from_fn(bounds, |x, y| self.pixel(tile, x as u32, y as u32))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tiles_survive_being_stored() {
        for index in [1, 255, 256, u16::MAX] {
            for flags in 0..8 {
                let tile = Tile {
                    index,
                    flip_x: flags & 1 != 0,
                    flip_y: flags & 2 != 0,
                    swap_axes: flags & 4 != 0,
                };
                assert_eq!(Tile::from_pixel(tile.to_pixel()), tile);
            }
        }
        assert_eq!(Tile::from_pixel(TRANSPARENT), Tile::EMPTY);
    }
}
