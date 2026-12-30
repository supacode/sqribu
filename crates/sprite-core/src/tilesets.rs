//! What can be changed about a tileset as a whole.

use std::sync::Arc;

use crate::{CanvasError, Document, Image, LayerKind, MAX_SIZE, MAX_TILES, Pixel, TRANSPARENT, TileFlips, Tileset, UserData, document::copy_name};

/// What a tileset is called, and how its tiles are counted.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TilesetProperties {
    pub name: String,
    /// The number of the first tile that is not the empty one.
    pub first_number: i16,
    pub flips: TileFlips,
    pub user_data: UserData,
}

/// What tiles to make for a new tilemap.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NewTileset {
    pub tile_width: u32,
    pub tile_height: u32,
    pub flips: TileFlips,
}

impl Tileset {
    pub fn properties(&self) -> TilesetProperties {
        TilesetProperties {
            name: self.name.clone(),
            first_number: self.base_index,
            flips: self.flips,
            user_data: self.user_data.clone(),
        }
    }

    /// One with empty tiles, up to as many as there can be.
    pub fn blank(name: String, tile_width: u32, tile_height: u32, count: usize) -> Self {
        let size = |side: u32| side.clamp(1, MAX_SIZE);
        let mut new = Self::new(name, size(tile_width), size(tile_height));
        let empty = Arc::clone(&new.tiles[0]);
        new.tiles.resize(count.clamp(1, MAX_TILES), empty);
        new
    }

    /// The number that a tile goes by, which may not start at 1.
    pub fn number(&self, index: usize) -> i64 {
        index as i64 + i64::from(self.base_index) - 1
    }
}

impl Document {
    /// The layers that a tileset is for.
    pub fn layers_with(&self, tileset: usize) -> Vec<usize> {
        let layers = self.sprite().layers.iter().enumerate();
        layers.filter(|(_, layer)| layer.tileset() == Some(tileset)).map(|(index, _)| index).collect()
    }

    /// Adds a copy of a tileset. A layer can go on with that one, so that changing
    /// its tiles does nothing to other layers. A locked one stays as it is.
    pub fn duplicate_tileset(&mut self, tileset: usize, layer: Option<usize>) {
        let sprite = self.sprite();
        let layer = layer.filter(|layer| sprite.layers[*layer].tileset() == Some(tileset) && !sprite.is_locked(*layer));
        let mut copy = sprite.tilesets[tileset].clone();
        copy.name = copy_name(&copy.name, |name| sprite.tilesets.iter().any(|set| set.name == name));
        self.named(t!("core.tilesets.duplicate_tileset")).edit(None, |state| {
            let sprite = &mut state.sprite;
            if let Some(layer) = layer {
                sprite.layers[layer].kind = LayerKind::Tilemap { tileset: sprite.tilesets.len() };
            }
            sprite.tilesets.push(copy);
        });
    }

    /// Adds a tileset as it is. No layer uses it yet.
    pub fn add_tileset(&mut self, tileset: Tileset) {
        self.named(t!("core.tilesets.new_tileset")).edit(None, |state| state.sprite.tilesets.push(tileset));
    }

    /// Gives a tile another picture, of which only as much is taken as fits. The
    /// first tile stays empty.
    pub fn set_tile_image(&mut self, tileset: usize, tile: usize, image: &Image) {
        let set = &self.sprite().tilesets[tileset];
        let same_size = (image.width(), image.height()) == (set.tile_width, set.tile_height);
        if tile == 0 || tile >= set.tiles.len() || (same_size && *set.tiles[tile] == *image) {
            return;
        }
        let bounds = set.tiles[0].bounds_at((0, 0));
        let new = Arc::new(Image::from_fn(bounds, |x, y| image.get(x, y).unwrap_or(TRANSPARENT)));
        self.named(t!("core.tilesets.change_tile")).edit(None, |state| state.sprite.tilesets[tileset].tiles[tile] = new);
    }

    /// Draws a pixel of a tile. All of these are one undo step until the next commit,
    /// together with those of [`Self::write_cel`].
    pub fn write_tile(&mut self, tileset: usize, tile: usize, (x, y): (i32, i32), pixel: Pixel) {
        let image = &self.sprite().tilesets[tileset].tiles[tile];
        let Some(index) = image.index(x, y).filter(|_| tile != 0 && image.get(x, y) != Some(pixel)) else {
            return;
        };
        self.start_writing();
        Arc::make_mut(&mut self.state.sprite.tilesets[tileset].tiles[tile]).replace(index, pixel);
        self.everything_changed();
    }

    /// Has a tilemap go on with other tiles, which need to have the same size. Where
    /// there is no tile with the number that is there, nothing shows.
    pub fn set_layer_tileset(&mut self, layer: usize, tileset: usize) -> Result<(), CanvasError> {
        let sets = &self.sprite().tilesets;
        let Some((old, new)) = self.sprite().layers[layer].tileset().and_then(|old| Some((&sets[old], sets.get(tileset)?))) else {
            return Ok(());
        };
        if (old.tile_width, old.tile_height) != (new.tile_width, new.tile_height) {
            return Err(CanvasError::OtherTileSize);
        }
        if self.sprite().layers[layer].tileset() != Some(tileset) {
            self.named(t!("core.tilesets.change_tileset")).edit(None, |state| state.sprite.layers[layer].kind = LayerKind::Tilemap { tileset });
        }
        Ok(())
    }

    /// Not if a locked layer uses it.
    pub fn can_remove_tileset(&self, tileset: usize) -> bool {
        self.layers_with(tileset).into_iter().all(|layer| !self.sprite().is_locked(layer))
    }

    /// Removes a tileset. Layers that use it become plain ones that look the same.
    pub fn remove_tileset(&mut self, tileset: usize) -> Result<(), CanvasError> {
        if !self.can_remove_tileset(tileset) {
            return Ok(());
        }
        self.remove_used_tileset(tileset)
    }

    /// The same, also if locked layers use it.
    pub fn remove_used_tileset(&mut self, tileset: usize) -> Result<(), CanvasError> {
        self.commit();
        let mut sprite = self.sprite().clone();
        for layer in self.layers_with(tileset) {
            sprite.convert_layer(layer, None)?;
        }
        sprite.drop_tilesets(vec![tileset]);
        self.named(t!("core.tilesets.delete_tileset")).edit(None, |state| state.sprite = sprite);
        Ok(())
    }

    pub fn set_tileset_properties(&mut self, tileset: usize, new: TilesetProperties) {
        if self.sprite().tilesets()[tileset].properties() != new {
            self.named(t!("core.tilesets.tileset_properties")).edit(None, |state| {
                let set = &mut state.sprite.tilesets[tileset];
                let TilesetProperties { name, first_number, flips, user_data } = new;
                (set.name, set.base_index, set.flips, set.user_data) = (name, first_number, flips, user_data);
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{CelRange, Color, Layer, decode_aseprite, encode_aseprite};

    #[test]
    fn tilesets_can_be_there_without_a_layer() {
        let mut doc = Document::new(8, 8);
        doc.add_tileset(Tileset::blank(String::new(), 4, 2, 3));
        doc.add_tileset(Tileset::blank("a".into(), 0, 1 << 20, 0));
        let sizes = |doc: &Document| -> Vec<_> {
            doc.sprite().tilesets().iter().map(|set| (set.tile_width(), set.tile_height(), set.tiles().len())).collect()
        };
        assert_eq!(sizes(&doc), [(4, 2, 3), (1, MAX_SIZE, 1)]);
        let image = Image::from_pixels(1, 1, vec![[1, 2, 3, 255]]);
        doc.set_tile_image(0, 2, &image);
        // The first one is always empty, and others are not there.
        doc.set_tile_image(0, 0, &image);
        doc.set_tile_image(0, 3, &image);
        let set = &doc.sprite().tilesets()[0];
        assert_eq!((set.tiles()[2].get(0, 0), set.tiles()[2].width()), (Some([1, 2, 3, 255]), 4));
        assert!(set.tiles()[0].is_blank() && set.tiles()[1].is_blank());
        doc.undo();
        doc.undo();
        assert_eq!(sizes(&doc), [(4, 2, 3)]);
    }

    #[test]
    fn tilesets_of_locked_layers_only_go_if_that_is_meant() {
        let mut doc = Document::new(4, 4);
        doc.add_tilemap(None, 4, 4);
        doc.stamp(0, 0, 1, [9, 9, 9, 255]);
        doc.commit();
        let look = doc.sprite().flatten(0);
        doc.toggle_layer_locked(1);
        doc.remove_tileset(0).unwrap();
        assert_eq!(doc.sprite().tilesets().len(), 1);
        doc.remove_used_tileset(0).unwrap();
        assert!(doc.sprite().tilesets().is_empty() && doc.sprite().layers()[1].tileset().is_none());
        assert_eq!(doc.sprite().flatten(0), look);
    }

    #[test]
    fn names_and_numbers_are_kept_in_files() {
        let mut doc = Document::new(8, 8);
        doc.add_tilemap(None, 4, 4);
        let before = doc.sprite().clone();
        assert_eq!(before.tilesets()[0].number(1), 1);
        let new = TilesetProperties {
            name: "Walls".into(),
            first_number: -7,
            flips: TileFlips { y: true, ..TileFlips::default() },
            user_data: UserData { text: "of the castle".into(), ..UserData::default() },
        };
        doc.set_tileset_properties(0, new.clone());
        // Nothing new.
        doc.set_tileset_properties(0, new.clone());
        assert_eq!((doc.sprite().tilesets()[0].number(1), doc.sprite().tilesets()[0].number(9)), (-7, 1));
        let loaded = decode_aseprite(&encode_aseprite(doc.sprite())).unwrap();
        assert_eq!(loaded.sprite.tilesets()[0].properties(), new);
        doc.undo();
        assert_eq!(doc.sprite(), &before);
    }

    const RED: Color = [255, 0, 0, 255];
    const BLUE: Color = [0, 0, 255, 255];

    /// Two layers with one tileset and one with another, on two linked frames.
    fn sample() -> Document {
        let mut doc = Document::new(8, 4);
        doc.add_tilemap(None, 4, 4);
        doc.stamp(1, 1, 1, RED);
        doc.commit();
        doc.add_frame(true);
        doc.link_cels(&CelRange::between((1, 0), (1, 1)));
        doc.duplicate_layer();
        doc.add_tilemap(None, 2, 2);
        doc.stamp(6, 1, 1, BLUE);
        doc.commit();
        doc
    }

    fn used(doc: &Document) -> Vec<Option<usize>> {
        doc.sprite().layers().iter().map(Layer::tileset).collect()
    }

    #[test]
    fn a_copy_of_a_tileset_is_changed_alone() {
        let mut doc = sample();
        let before = doc.sprite().clone();
        doc.duplicate_tileset(0, Some(2));
        assert_eq!(used(&doc), [None, Some(0), Some(2), Some(1)]);
        assert_eq!(doc.sprite().tilesets()[2].name, "Tileset 1 copy");
        assert_eq!(doc.sprite().flatten(0), before.flatten(0));
        doc.select_layer(2);
        doc.stamp(2, 1, 1, BLUE);
        doc.commit();
        assert_eq!(doc.sprite().pixel_at(1, 0, 2, 1), Some([0; 4]));
        let loaded = decode_aseprite(&encode_aseprite(doc.sprite())).unwrap();
        assert_eq!(&loaded.sprite, doc.sprite());
        doc.undo();
        doc.undo();
        assert_eq!(doc.sprite(), &before);
        // One that nothing uses is there to choose for new layers.
        doc.set_layers_locked(&[1], true);
        doc.duplicate_tileset(0, Some(1));
        assert_eq!((used(&doc), doc.layers_with(2)), (used(&sample()), vec![]));
        doc.add_tilemap(Some(2), 0, 0);
        assert_eq!(doc.layers_with(2).len(), 1);
    }

    #[test]
    fn layers_survive_without_their_tileset() {
        for indexed in [false, true] {
            let mut doc = sample();
            if indexed {
                doc.convert_to_indexed();
            }
            let (before, shown) = (doc.sprite().clone(), [0, 1].map(|frame| doc.sprite().flatten(frame)));
            doc.remove_tileset(0).unwrap();
            assert_eq!(used(&doc), [None, None, None, Some(0)]);
            assert_eq!([0, 1].map(|frame| doc.sprite().flatten(frame)), shown);
            assert!(doc.sprite().layers()[1].are_linked(0, 1));
            let loaded = decode_aseprite(&encode_aseprite(doc.sprite())).unwrap();
            assert_eq!(&loaded.sprite, doc.sprite());
            doc.undo();
            assert_eq!(doc.sprite(), &before);
            doc.set_layers_locked(&[2], true);
            assert!(!doc.can_remove_tileset(0) && doc.can_remove_tileset(1));
            let before = doc.sprite().clone();
            doc.remove_tileset(0).unwrap();
            assert_eq!(doc.sprite(), &before);
        }
    }
}
