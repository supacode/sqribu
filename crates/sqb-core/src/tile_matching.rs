//! Finding the tile for a picture, also flipped.

use std::{collections::HashMap, sync::Arc};

use crate::{Image, TRANSPARENT, Tile, Tileset};

/// Which ways to flip a tile when looking for one that is there already.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct TileFlips {
    pub x: bool,
    pub y: bool,
    /// Rows and columns swapped. Only for square tiles.
    pub diagonal: bool,
}

/// The flips in the order that they are tried in: left and right, up and down,
/// and the diagonal.
const ORDER: [[bool; 3]; 8] = [
    [false, false, false],
    [true, false, false],
    [false, true, false],
    [true, true, false],
    [false, false, true],
    [true, false, true],
    [true, true, true],
    [false, true, true],
];

/// The tiles of a tileset by what they look like.
pub(crate) struct TileFinder {
    known: HashMap<Arc<Image>, usize>,
    flips: Vec<Tile>,
}

impl TileFinder {
    pub(crate) fn new(set: &Tileset) -> Self {
        let allowed = set.flips;
        let diagonal = allowed.diagonal && set.tile_width == set.tile_height;
        let order = ORDER.into_iter().filter(|[x, y, swapped]| {
            (allowed.x || !x) && (allowed.y || !y) && (diagonal || !swapped)
        });
        let mut finder = Self {
            known: HashMap::with_capacity(set.tiles.len()),
            flips: order.map(|[flip_x, flip_y, swap_axes]| Tile { index: 0, flip_x, flip_y, swap_axes }).collect(),
        };
        for (index, tile) in set.tiles.iter().enumerate() {
            finder.add(tile, index);
        }
        finder
    }

    /// Of equal ones, the first counts.
    pub(crate) fn add(&mut self, picture: &Arc<Image>, index: usize) {
        self.known.entry(Arc::clone(picture)).or_insert(index);
    }

    /// The tile that looks like a picture.
    pub(crate) fn find(&self, set: &Tileset, picture: &Image) -> Option<Tile> {
        let (first, others) = self.flips.split_first()?;
        if let Some(index) = self.known.get(picture) {
            return Some(Tile { index: *index as u16, ..*first });
        }
        others.iter().find_map(|flip| {
            let index = *self.known.get(&set.flipped_back(*flip, picture))?;
            Some(Tile { index: index as u16, ..*flip })
        })
    }
}

impl Tileset {
    /// The picture that looks like another one when it is flipped.
    fn flipped_back(&self, flip: Tile, picture: &Image) -> Image {
        let mut pixels = vec![TRANSPARENT; picture.pixels().len()];
        let (width, height) = (self.tile_width, self.tile_height);
        let places = (0..height).flat_map(|y| (0..width).map(move |x| (x, y)));
        for ((x, y), pixel) in places.zip(picture.pixels()) {
            if let Some(index) = self.locate(flip, x, y) {
                pixels[index] = *pixel;
            }
        }
        Image::from_pixels(width, height, pixels)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Color, Document, NewTileset, Symmetry, TilesetMode, decode_aseprite, encode_aseprite};

    const RED: Color = [255, 0, 0, 255];
    const ALL: TileFlips = TileFlips { x: true, y: true, diagonal: true };

    #[test]
    fn every_way_to_flip_a_tile_is_found() {
        for (width, height) in [(3, 3), (3, 2)] {
            let mut set = Tileset::new(String::new(), width, height);
            let pixels = (0..width * height).map(|i| [i as u8, 0, 0, 255]).collect();
            set.tiles.push(Arc::new(Image::from_pixels(width, height, pixels)));
            for [flip_x, flip_y, swap_axes] in ORDER {
                if swap_axes && width != height {
                    continue;
                }
                let tile = Tile { index: 1, flip_x, flip_y, swap_axes };
                let look = set.look(tile);
                set.flips = ALL;
                assert_eq!(TileFinder::new(&set).find(&set, &look), Some(tile));
                set.flips = TileFlips { x: true, ..TileFlips::default() };
                let found = TileFinder::new(&set).find(&set, &look);
                assert_eq!(found.is_some(), !flip_y && !swap_axes);
            }
        }
    }

    fn sample(flips: TileFlips) -> Document {
        let mut doc = Document::new(8, 8);
        doc.stamp(0, 1, 1, RED);
        doc.stamp(7, 1, 1, RED);
        doc.stamp(0, 6, 1, RED);
        doc.stamp(6, 7, 1, RED);
        doc.commit();
        let before = doc.sprite().flatten(0);
        doc.convert_to_tilemap_with(0, None, NewTileset { tile_width: 4, tile_height: 4, flips }).unwrap();
        assert_eq!(doc.sprite().flatten(0), before);
        doc
    }

    #[test]
    fn converting_reuses_flipped_tiles() {
        let tiles = |flips| sample(flips).sprite().tilesets()[0].tiles().len();
        assert_eq!(tiles(TileFlips::default()), 5);
        assert_eq!(tiles(TileFlips { x: true, ..TileFlips::default() }), 4);
        assert_eq!(tiles(TileFlips { x: true, y: true, diagonal: false }), 3);
        assert_eq!(tiles(ALL), 2);
        // Files say which ones to look for.
        let doc = sample(TileFlips { x: false, y: true, diagonal: true });
        let loaded = decode_aseprite(&encode_aseprite(doc.sprite())).unwrap();
        assert_eq!(&loaded.sprite, doc.sprite());
    }

    #[test]
    fn drawing_reuses_flipped_tiles() {
        for mode in [TilesetMode::EditAndAdd, TilesetMode::Automatic, TilesetMode::Add] {
            let mut doc = Document::new(8, 4);
            doc.add_tilemap_with(None, NewTileset { tile_width: 4, tile_height: 4, flips: ALL });
            doc.set_tileset_mode(mode);
            doc.set_symmetry(Symmetry { left_right: true, ..Symmetry::default() });
            doc.line((0, 0), (2, 1), 1, RED);
            let shown = doc.sprite().flatten(0);
            doc.commit();
            assert_eq!(doc.sprite().tilesets()[0].tiles().len(), 2);
            assert_eq!(doc.sprite().flatten(0), shown);
            let [left, right] = [0, 4].map(|x| doc.sprite().tile_at(1, 0, x, 0).unwrap());
            assert_eq!(right, Tile { flip_x: !left.flip_x, ..left });
            // Drawing on a flipped one, wherever that ends up.
            doc.set_symmetry(Symmetry::default());
            doc.stamp(7, 3, 1, RED);
            assert_eq!(doc.sprite().color_at(0, 7, 3), Some(RED));
            doc.commit();
            assert_eq!(doc.sprite().color_at(0, 7, 3), Some(RED));
            let both = mode == TilesetMode::EditAndAdd;
            assert_eq!(doc.sprite().color_at(0, 0, 3) == Some(RED), both);
        }
    }
}
