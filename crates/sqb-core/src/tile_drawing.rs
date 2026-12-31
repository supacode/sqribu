//! Drawing pixels on a tilemap: which tiles that changes, adds and removes.

use std::sync::Arc;

use crate::{
    Document, Image, MAX_TILES, Pixel, Sprite, Tile, cels::Cels,
    document::{Merge, State}, memory::Parts, tile_matching::TileFinder,
};

/// What happens to the tiles when their pixels are drawn on.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum TilesetMode {
    /// Changes tiles, wherever they are used. Empty cells stay empty.
    Edit,
    /// The same, but there are new tiles for empty cells.
    #[default]
    EditAndAdd,
    /// Changes only what is drawn on. Tiles come and go as needed for that.
    Automatic,
    /// Changes only what is drawn on, with new tiles. The others all stay.
    Add,
}

impl TilesetMode {
    pub const ALL: [Self; 4] = [Self::Edit, Self::EditAndAdd, Self::Automatic, Self::Add];
}

/// How a tileset was used before someone started to draw with it.
pub(crate) struct TileBase {
    pub(crate) mode: TilesetMode,
    tileset: usize,
    tiles: Vec<Arc<Image>>,
    /// Those of all layers that use it.
    cels: Vec<(usize, Cels)>,
}

impl TileBase {
    /// For the active layer, if that is a tilemap.
    pub(crate) fn of(state: &State, mode: TilesetMode) -> Option<Self> {
        let sprite = &state.sprite;
        let tileset = sprite.layers[state.layer].tileset()?;
        let layers = sprite.layers.iter().enumerate();
        let layers = layers.filter(|(_, layer)| layer.tileset() == Some(tileset));
        Some(Self {
            mode,
            tileset,
            tiles: sprite.tilesets[tileset].tiles.clone(),
            cels: layers.map(|(index, layer)| (index, layer.cels.clone())).collect(),
        })
    }

    /// Adds what is in it to the parts of an undo step.
    pub(crate) fn share(self: &Arc<Self>, parts: &mut Parts) {
        let cels: usize = self.cels.iter().map(|(_, cels)| cels.bytes()).sum();
        parts.share(self, cels + size_of_val(&self.cels[..]) + size_of_val(&self.tiles[..]));
        let images = self.cels.iter().flat_map(|(_, cels)| cels.images());
        self.tiles.iter().chain(images).for_each(|image| parts.image(image));
    }

    /// How many tiles there were.
    pub(crate) fn count(&self) -> usize {
        self.tiles.len()
    }
}

/// Where drawing on a tile ends up.
pub(crate) struct TileSpot {
    tileset: usize,
    tile: Tile,
    /// Whether that is in a new tile, which looks the same so far.
    adds: bool,
    /// Index in the tilemap.
    cell: usize,
    /// Index in the tile.
    pixel: usize,
}

/// A tile that is not flipped.
fn plain(index: usize) -> Tile {
    Tile { index: index as u16, ..Tile::EMPTY }
}

impl State {
    /// Gives all layers with the tileset the tiles that they had.
    pub(crate) fn restore_cels(&mut self, base: &TileBase) {
        for (layer, cels) in &base.cels {
            self.sprite.layers[*layer].cels.clone_from(cels);
        }
    }

    /// Where drawing a pixel of a tilemap ends up. Tiles from `old` on are new,
    /// and only in one cell. `None` if it would not change anything, or is not
    /// possible.
    pub(crate) fn tile_spot(&self, mode: TilesetMode, old: usize, (x, y): (i32, i32), after: Pixel) -> Option<TileSpot> {
        let Self { sprite, layer, frame, .. } = self;
        let tile = sprite.tile_at(*layer, *frame, x, y)?;
        if sprite.pixel_at(*layer, *frame, x, y)? == after {
            return None;
        }
        let tileset = sprite.layers[*layer].tileset()?;
        let set = &sprite.tilesets[tileset];
        let adds = match mode {
            TilesetMode::Edit if tile == Tile::EMPTY => return None,
            TilesetMode::Edit => false,
            TilesetMode::EditAndAdd => tile == Tile::EMPTY,
            TilesetMode::Automatic | TilesetMode::Add => usize::from(tile.index) < old,
        };
        if adds && set.tiles.len() >= MAX_TILES {
            return None;
        }
        let (width, height) = (set.tile_width, set.tile_height);
        let (x, y) = (x as u32, y as u32);
        let cell = (y / height * set.grid_size(sprite.width, 0).0 + x / width) as usize;
        // Diagonally flipped tiles that are not square have dead corners. New
        // ones start without flips.
        let from = if adds { Tile::EMPTY } else { tile };
        let pixel = set.locate(from, x % width, y % height)?;
        Some(TileSpot { tileset, tile, adds, cell, pixel })
    }

    pub(crate) fn put_into_tile(&mut self, spot: &TileSpot, after: Pixel) {
        let set = &mut self.sprite.tilesets[spot.tileset];
        let mut target = usize::from(spot.tile.index);
        if spot.adds {
            target = set.tiles.len();
            set.tiles.push(Arc::new(set.look(spot.tile)));
            let cel = &mut self.sprite.layers[self.layer].cels[self.frame];
            Arc::make_mut(cel).replace(spot.cell, plain(target).to_pixel());
        }
        Arc::make_mut(&mut set.tiles[target]).replace(spot.pixel, after);
    }

    /// After drawing, does without the new tiles that there is another one for,
    /// and in automatic mode without those that were changed everywhere.
    pub(crate) fn settle_tiles(&mut self, base: &TileBase) {
        let Self { sprite, layer, frame, .. } = self;
        let set = &mut sprite.tilesets[base.tileset];
        let (old, automatic) = (base.count(), base.mode == TilesetMode::Automatic);
        if set.tiles.len() <= old && !automatic {
            return;
        }
        let added = set.tiles.split_off(old);
        let mut known = TileFinder::new(set);

        // Only the cel that was drawn on can have them.
        let before = base.cels.iter().find(|(index, _)| index == layer).map(|(_, cels)| &cels[*frame]);
        let Some(before) = before else {
            return;
        };
        let mut cel = Image::clone(&sprite.layers[*layer].cels[*frame]);
        let (mut cells, mut origins) = (Vec::new(), Vec::new());
        for (cell, pixel) in cel.pixels().iter().enumerate() {
            let index = usize::from(Tile::from_pixel(*pixel).index);
            let origin = Tile::from_pixel(before.pixels()[cell]);
            if index != usize::from(origin.index) {
                origins.push(usize::from(origin.index));
            }
            cells.extend(index.checked_sub(old).map(|new| (new, cell, origin)));
        }
        // In the order that they were drawn in.
        cells.sort_unstable_by_key(|(new, ..)| *new);
        cells.retain(|(new, cell, origin)| {
            let picture = &added[*new];
            let same = if set.look(*origin) == **picture {
                Some(*origin)
            } else {
                known.find(set, picture)
            };
            if let Some(tile) = same {
                cel.replace(*cell, tile.to_pixel());
            }
            same.is_none()
        });

        // Tiles that nothing uses any more make room for what they turned into.
        sprite.layers[*layer].cels[*frame] = Arc::new(cel.clone());
        let mut uses = if automatic { sprite.kept_tiles(base.tileset) } else { Vec::new() };
        let set = &mut sprite.tilesets[base.tileset];
        for (new, cell, origin) in cells {
            let (picture, origin) = (&added[new], usize::from(origin.index));
            let tile = known.find(set, picture).unwrap_or_else(|| {
                let index = if automatic && origin != 0 && uses[origin] == 0 {
                    uses[origin] = 1;
                    set.tiles[origin] = Arc::clone(picture);
                    origin
                } else {
                    set.tiles.push(Arc::clone(picture));
                    set.tiles.len() - 1
                };
                known.add(picture, index);
                plain(index)
            });
            cel.replace(cell, tile.to_pixel());
        }
        sprite.layers[*layer].cels[*frame] = Arc::new(cel);
        if automatic {
            let uses = sprite.kept_tiles(base.tileset);
            let gone: Vec<_> = origins.into_iter().filter(|tile| *tile != 0 && uses[*tile] == 0).collect();
            sprite.drop_tiles(base.tileset, &gone);
        }
    }
}

impl Sprite {
    /// In how many cells each tile is, on all layers and frames. Linked cels
    /// count once.
    pub(crate) fn tile_uses(&self, tileset: usize) -> Vec<usize> {
        let mut uses = vec![0; self.tilesets[tileset].tiles.len()];
        let layers = self.layers.iter().filter(|layer| layer.tileset() == Some(tileset));
        for pixel in layers.flat_map(|layer| layer.cels.iter()).flat_map(|cel| cel.sheets()).flatten() {
            // New ones may not have their place yet.
            if let Some(uses) = uses.get_mut(usize::from(Tile::from_pixel(*pixel).index)) {
                *uses += 1;
            }
        }
        uses
    }

    /// The same with the places on the shelf, for which tiles have to stay.
    fn kept_tiles(&self, tileset: usize) -> Vec<usize> {
        let mut uses = self.tile_uses(tileset);
        for (_, tile) in self.tilesets[tileset].shelf.iter() {
            uses[usize::from(tile.index)] += 1;
        }
        uses
    }

    /// Replaces the tiles in all cells, by index. The way they are flipped stays.
    pub(crate) fn map_tiles(&mut self, tileset: usize, new: impl Fn(usize) -> usize) {
        let layers = self.layers.iter_mut().filter(|layer| layer.tileset() == Some(tileset));
        for cel in layers.flat_map(|layer| layer.cels.iter_mut()) {
            let mapped = |pixel: Pixel| {
                let tile = Tile::from_pixel(pixel);
                Tile { index: new(tile.index.into()) as u16, ..tile }.to_pixel()
            };
            if cel.sheets().flatten().any(|pixel| *pixel != mapped(*pixel)) {
                *cel = Arc::new(cel.map(mapped));
            }
        }
    }

    /// Removes tiles. Cells that have them become empty.
    pub(crate) fn drop_tiles(&mut self, tileset: usize, gone: &[usize]) {
        let tiles = &mut self.tilesets[tileset].tiles;
        let mut places = Vec::with_capacity(tiles.len());
        let mut kept = 0;
        for index in 0..tiles.len() {
            let stays = index == 0 || !gone.contains(&index);
            places.push(if stays { kept } else { 0 });
            kept += usize::from(stays);
        }
        if kept == places.len() {
            return;
        }
        let mut index = 0;
        tiles.retain(|_| {
            index += 1;
            index == 1 || places[index - 1] != 0
        });
        // Never of the empty one, as that stays.
        self.tilesets[tileset].follow_tiles(|tile| Some(places[tile]).filter(|place| tile == 0 || *place != 0));
        self.map_tiles(tileset, |tile| places[tile]);
    }
}

impl Document {
    pub fn tileset_mode(&self) -> TilesetMode {
        self.tileset_mode
    }

    pub fn set_tileset_mode(&mut self, mode: TilesetMode) {
        if self.tileset_mode != mode {
            self.commit();
            self.tileset_mode = mode;
        }
    }

    /// Draws a pixel of a tilemap. Returns whether anything changed.
    pub(crate) fn write_into_tile(&mut self, x: i32, y: i32, after: Pixel) -> bool {
        let base = self.tile_base.as_ref().filter(|_| self.merge == Some(Merge::Tiles));
        let old = base.map_or(MAX_TILES, |base| base.count());
        let Some(spot) = self.state.tile_spot(self.tileset_mode, old, (x, y), after) else {
            return false;
        };
        if base.is_none() {
            let name = self.name.take();
            self.commit();
            self.name = name;
            self.tile_base = TileBase::of(&self.state, self.tileset_mode).map(Arc::new);
        }
        self.edit(Some(Merge::Tiles), |state| state.put_into_tile(&spot, after));
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Bounds, Color, TRANSPARENT, Transform};

    const RED: Color = [255, 0, 0, 255];
    const BLUE: Color = [0, 0, 255, 255];

    fn tiles(doc: &Document) -> usize {
        doc.sprite().tilesets()[0].tiles().len()
    }

    fn cells(doc: &Document, layer: usize, frame: usize) -> Vec<u16> {
        let cel = doc.sprite().layers()[layer].cel(frame);
        cel.pixels().iter().map(|pixel| Tile::from_pixel(*pixel).index).collect()
    }

    /// Four tiles in a row: a red dot, the same, a blue dot and nothing.
    fn sample() -> Document {
        let mut doc = Document::new(16, 4);
        doc.add_tilemap(None, 4, 4);
        doc.stamp(0, 0, 1, RED);
        doc.stamp(4, 0, 1, RED);
        doc.stamp(8, 0, 1, BLUE);
        doc.commit();
        assert_eq!((tiles(&doc), cells(&doc, 1, 0)), (3, vec![1, 1, 2, 0]));
        doc
    }

    #[test]
    fn only_editing_leaves_empty_cells_alone() {
        let mut doc = sample();
        doc.set_tileset_mode(TilesetMode::Edit);
        doc.line((0, 2), (15, 2), 1, BLUE);
        doc.commit();
        assert_eq!((tiles(&doc), cells(&doc, 1, 0)), (3, vec![1, 1, 2, 0]));
        assert_eq!(doc.sprite().color_at(0, 6, 2), Some(BLUE));
        assert_eq!(doc.sprite().color_at(0, 13, 2), Some(TRANSPARENT));
        // Nothing to undo if it was only on empty cells.
        let before = doc.sprite().clone();
        doc.line((12, 0), (15, 3), 1, RED);
        doc.commit();
        assert_eq!(doc.sprite(), &before);
        doc.undo();
        assert_eq!(doc.sprite().color_at(0, 6, 2), Some(TRANSPARENT));
    }

    #[test]
    fn automatic_adds_and_removes_as_needed() {
        let mut doc = sample();
        doc.set_tileset_mode(TilesetMode::Automatic);
        // Used twice: the other place stays.
        doc.stamp(1, 1, 1, RED);
        doc.commit();
        assert_eq!((tiles(&doc), cells(&doc, 1, 0)), (4, vec![3, 1, 2, 0]));
        assert_eq!(doc.sprite().color_at(0, 5, 1), Some(TRANSPARENT));
        // Used once: it changes in place.
        doc.stamp(9, 1, 1, RED);
        doc.commit();
        assert_eq!((tiles(&doc), cells(&doc, 1, 0)), (4, vec![3, 1, 2, 0]));
        // The same as another one again, so it goes, and the others move up.
        doc.stamp(5, 1, 1, RED);
        doc.commit();
        assert_eq!((tiles(&doc), cells(&doc, 1, 0)), (3, vec![2, 2, 1, 0]));
        let shown = doc.sprite().flatten(0);
        // Back to how it was, within one stroke.
        doc.stamp(0, 0, 1, BLUE);
        doc.stamp(0, 0, 1, RED);
        doc.commit();
        assert_eq!((tiles(&doc), cells(&doc, 1, 0)), (3, vec![2, 2, 1, 0]));
        assert_eq!(doc.sprite().flatten(0), shown);
        // Nothing left of one.
        doc.line((8, 0), (9, 1), 1, TRANSPARENT);
        doc.commit();
        assert_eq!((tiles(&doc), cells(&doc, 1, 0)), (2, vec![1, 1, 0, 0]));
        doc.clear();
        assert_eq!((tiles(&doc), cells(&doc, 1, 0)), (1, vec![0; 4]));
        for _ in 0..3 {
            doc.undo();
        }
        assert_eq!(doc.sprite().flatten(0), shown);
        assert_eq!((tiles(&doc), cells(&doc, 1, 0)), (3, vec![2, 2, 1, 0]));
    }

    #[test]
    fn other_layers_and_frames_look_the_same() {
        let mut doc = sample();
        doc.add_frame(true);
        doc.add_tilemap(Some(0), 0, 0);
        doc.set_tile_mode(true);
        let flipped = Tile { index: 2, flip_x: true, ..Tile::EMPTY };
        doc.stamp(3, 0, 1, flipped.to_pixel());
        doc.stamp(0, 0, 1, plain(1).to_pixel());
        doc.set_tile_mode(false);
        doc.select_layer(1);
        doc.select_frame(0);
        for mode in [TilesetMode::Automatic, TilesetMode::Add] {
            doc.set_tileset_mode(mode);
            let sprite = doc.sprite().clone();
            doc.fill_similar((9, 2), RED, &crate::FillOptions::default());
            doc.commit();
            let now = doc.sprite();
            assert_eq!(now.flatten(1), sprite.flatten(1));
            assert_eq!(now.pixel_at(2, 1, 15, 0), Some(BLUE));
            assert_eq!(now.pixel_at(1, 0, 9, 2), Some(RED));
            assert_eq!(cells(&doc, 1, 1), [1, 1, 2, 0]);
            doc.undo();
            assert_eq!(doc.sprite(), &sprite);
        }
    }

    #[test]
    fn always_adding_removes_nothing() {
        let mut doc = sample();
        doc.set_tileset_mode(TilesetMode::Add);
        for y in 1..4 {
            doc.stamp(8, y, 1, BLUE);
            doc.commit();
        }
        assert_eq!((tiles(&doc), cells(&doc, 1, 0)), (6, vec![1, 1, 5, 0]));
        // There is one like this.
        doc.line((8, 1), (8, 3), 1, TRANSPARENT);
        doc.commit();
        assert_eq!((tiles(&doc), cells(&doc, 1, 0)), (6, vec![1, 1, 2, 0]));
    }

    #[test]
    fn flipped_tiles_look_the_same_with_a_new_one() {
        let mut doc = Document::new(8, 4);
        doc.add_tilemap(None, 4, 2);
        doc.line((0, 0), (3, 1), 1, RED);
        doc.commit();
        doc.set_tile_mode(true);
        let turned = Tile { index: 1, flip_y: true, swap_axes: true, ..Tile::EMPTY };
        doc.stamp(1, 1, 1, turned.to_pixel());
        doc.set_tile_mode(false);
        doc.set_tileset_mode(TilesetMode::Automatic);
        let mut expected = doc.sprite().flatten(0);
        // Not square, so this has no place in the tile that is there.
        doc.stamp(7, 3, 1, BLUE);
        doc.commit();
        expected.replace(31, BLUE);
        assert_eq!(doc.sprite().flatten(0), expected);
        assert_eq!(cells(&doc, 1, 0), [1, 0, 0, 2]);
    }

    #[test]
    fn moving_what_is_selected_takes_its_tiles_along() {
        let mut doc = sample();
        doc.set_tileset_mode(TilesetMode::Automatic);
        let before = doc.sprite().clone();
        doc.select(doc.rectangle((8, 0), (11, 3)));
        doc.move_selected((12, 0));
        doc.commit();
        assert_eq!((tiles(&doc), cells(&doc, 1, 0)), (3, vec![1, 1, 0, 2]));
        // Half over another one, and on: nothing of that stays.
        doc.move_selected((2, 0));
        doc.commit();
        assert_eq!(tiles(&doc), 3);
        assert_eq!(doc.sprite().color_at(0, 2, 0), Some(BLUE));
        assert_eq!(doc.sprite().color_at(0, 0, 0), Some(RED));
        doc.move_selected((8, 0));
        doc.commit();
        assert_eq!(doc.sprite(), &before);
        doc.transform(Transform::FlipX);
        assert_eq!(doc.sprite().color_at(0, 11, 0), Some(BLUE));
        assert_eq!((tiles(&doc), cells(&doc, 1, 0)), (3, vec![1, 1, 2, 0]));
        doc.clear();
        assert_eq!((tiles(&doc), cells(&doc, 1, 0)), (2, vec![1, 1, 0, 0]));
        let clip = doc.copy();
        assert!(clip.is_none());
        doc.select(doc.rectangle((0, 0), (3, 3)));
        let clip = doc.copy().unwrap();
        doc.paste(&clip, Bounds { x: 12, y: 0, width: 4, height: 4 });
        assert_eq!((tiles(&doc), cells(&doc, 1, 0)), (2, vec![1, 1, 0, 1]));
    }
}
