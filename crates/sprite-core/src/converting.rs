//! Turning plain layers into tilemaps, and back.

use crate::{
    CanvasError, Document, LayerKind, MAX_TILE_SIZE, NewTileset, Sprite, TileFlips, Tileset, background, document::unused_name,
};

impl Sprite {
    /// An empty tileset with a name that is not taken yet.
    pub(crate) fn new_tileset(&self, new: NewTileset) -> Tileset {
        let sets = &self.tilesets;
        let name = unused_name(t!("core.converting.tileset"), sets.len() + 1, |name| sets.iter().any(|set| set.name == name));
        let size = |side: u32| side.clamp(1, MAX_TILE_SIZE);
        Tileset { flips: new.flips, ..Tileset::new(name, size(new.tile_width), size(new.tile_height)) }
    }
}

impl Document {
    /// Whether a layer can become a tilemap. The background can, too.
    pub fn can_convert_to_tilemap(&self, layer: usize) -> bool {
        let sprite = self.sprite();
        sprite.layers[layer].kind == LayerKind::Image && !sprite.is_locked(layer)
    }

    /// Cuts the artwork of a layer into tiles, on all frames. They are added to an
    /// existing tileset unless it has them, or to a new one with the given tile
    /// size. Nothing looks different, and links between cels stay. The background
    /// becomes a layer that can have holes.
    pub fn convert_to_tilemap(
        &mut self,
        layer: usize,
        tileset: Option<usize>,
        tile_width: u32,
        tile_height: u32,
    ) -> Result<(), CanvasError> {
        let flips = TileFlips::default();
        self.convert_to_tilemap_with(layer, tileset, NewTileset { tile_width, tile_height, flips })
    }

    /// The same with everything that there is to choose about a new tileset.
    pub fn convert_to_tilemap_with(
        &mut self,
        layer: usize,
        tileset: Option<usize>,
        new: NewTileset,
    ) -> Result<(), CanvasError> {
        if !self.can_convert_to_tilemap(layer) {
            return Ok(());
        }
        self.commit();
        let mut sprite = self.sprite().clone();
        let tileset = tileset.filter(|index| *index < sprite.tilesets.len()).unwrap_or_else(|| {
            sprite.tilesets.push(sprite.new_tileset(new));
            sprite.tilesets.len() - 1
        });
        sprite.convert_layer(layer, Some(tileset))?;
        if std::mem::take(&mut sprite.layers[layer].background) && sprite.layers[layer].name == background::usual_name() {
            let layers = &sprite.layers;
            let name = unused_name(t!("core.converting.tilemap"), 1, |name| layers.iter().any(|layer| layer.name == name));
            sprite.layers[layer].name = name;
        }
        self.named(t!("core.converting.convert_to_tilemap")).edit(None, |state| state.sprite = sprite);
        Ok(())
    }

    pub fn can_convert_to_plain(&self, layer: usize) -> bool {
        let sprite = self.sprite();
        sprite.layers[layer].tileset().is_some() && !sprite.is_locked(layer)
    }

    /// Turns a tilemap into a plain layer that looks the same. Its tileset goes
    /// away if no other layer uses it.
    pub fn convert_to_plain(&mut self, layer: usize) -> Result<(), CanvasError> {
        let Some(tileset) = self.sprite().layers[layer].tileset() else {
            return Ok(());
        };
        if !self.can_convert_to_plain(layer) {
            return Ok(());
        }
        self.commit();
        let mut sprite = self.sprite().clone();
        sprite.convert_layer(layer, None)?;
        sprite.drop_tilesets(vec![tileset]);
        self.named(t!("core.converting.convert_to_layer")).edit(None, |state| state.sprite = sprite);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{BlendMode, CelRange, Color, Image, decode_aseprite, encode_aseprite};

    const RED: Color = [200, 40, 30, 255];
    const FAINT: Color = [10, 220, 30, 100];

    fn pictures(doc: &Document) -> Vec<Image> {
        let sprite = doc.sprite();
        (0..sprite.frames().len()).map(|frame| sprite.flatten(frame)).collect()
    }

    fn tiles(doc: &Document) -> Vec<usize> {
        doc.sprite().tilesets().iter().map(|set| set.tiles().len()).collect()
    }

    /// A dot in the first and third cell of a grid of 4 × 4, on a canvas that the
    /// grid does not fit. The second frame is linked, the third has another dot.
    fn sample() -> Document {
        let mut doc = Document::new(10, 6);
        for x in [1, 9] {
            doc.stamp(x, 1, 1, RED);
            doc.commit();
        }
        doc.add_frame(true);
        doc.add_frame(true);
        doc.stamp(5, 5, 1, FAINT);
        doc.commit();
        doc.link_cels(&CelRange::between((0, 0), (0, 1)));
        doc.set_cel_opacity(&CelRange::between((0, 2), (0, 2)), 90);
        doc.shift_cel_order(&CelRange::between((0, 2), (0, 2)), 1);
        doc.set_layer_opacity(0, 200);
        doc.set_layer_blend(0, BlendMode::Multiply);
        doc
    }

    #[test]
    fn converting_there_and_back_looks_the_same() {
        let mut doc = sample();
        let (plain, before) = (doc.sprite().clone(), pictures(&doc));
        doc.convert_to_tilemap(0, None, 4, 4).unwrap();
        // Equal pictures share a tile, also between frames.
        assert_eq!((tiles(&doc), pictures(&doc)), (vec![3], before.clone()));
        let layer = &doc.sprite().layers()[0];
        assert_eq!((layer.name.as_str(), layer.opacity, layer.blend), ("Layer 1", 200, BlendMode::Multiply));
        assert!(layer.are_linked(0, 1) && !layer.are_linked(0, 2));
        assert_eq!((layer.cel_opacity(2), layer.z_index(2)), (90, 1));
        assert!(!doc.can_convert_to_tilemap(0));

        let opened = decode_aseprite(&encode_aseprite(doc.sprite())).unwrap();
        assert_eq!((0..3).map(|frame| opened.sprite.flatten(frame)).collect::<Vec<_>>(), before);

        doc.convert_to_plain(0).unwrap();
        assert_eq!(doc.sprite(), &plain);
        // Each was one step.
        doc.undo();
        assert_eq!(tiles(&doc), [3]);
        doc.undo();
        assert_eq!(doc.sprite(), &plain);
    }

    #[test]
    fn artwork_outside_the_canvas_is_kept() {
        let mut doc = Document::new(8, 8);
        doc.stamp(6, 6, 1, RED);
        doc.commit();
        doc.set_canvas(crate::Bounds { x: 0, y: 0, width: 4, height: 4 }).unwrap();
        let before = doc.sprite().clone();
        assert!(before.has_outside());
        doc.convert_to_tilemap(0, None, 4, 4).unwrap();
        assert!(doc.sprite().has_outside());
        doc.convert_to_plain(0).unwrap();
        assert_eq!(doc.sprite(), &before);
    }

    #[test]
    fn tilesets_are_shared_and_go_away_with_their_last_layer() {
        let mut doc = sample();
        doc.duplicate_layer();
        doc.convert_to_tilemap(0, None, 4, 4).unwrap();
        doc.convert_to_tilemap(1, Some(0), 1, 1).unwrap();
        assert_eq!(tiles(&doc), [3]);
        doc.convert_to_plain(0).unwrap();
        assert_eq!(tiles(&doc), [3]);
        doc.convert_to_plain(1).unwrap();
        assert!(tiles(&doc).is_empty());
    }

    #[test]
    fn backgrounds_become_tilemaps_and_the_other_way() {
        let mut doc = sample();
        doc.make_background(0);
        let before = pictures(&doc);
        doc.convert_to_tilemap(0, None, 5, 3).unwrap();
        assert!(!doc.sprite().has_background());
        assert_eq!(doc.sprite().layers()[0].name, "Tilemap 1");
        assert_eq!(pictures(&doc), before);
        doc.make_background(0);
        assert!(doc.sprite().has_background() && tiles(&doc).is_empty());
        assert_eq!(pictures(&doc), before);
        doc.undo();
        assert!(!doc.sprite().has_background());
        assert_eq!(pictures(&doc), before);
    }

    #[test]
    fn indexed_sprites_keep_their_indices() {
        let mut doc = sample();
        doc.convert_to_indexed();
        let before = doc.sprite().clone();
        doc.convert_to_tilemap(0, None, 4, 4).unwrap();
        doc.convert_to_plain(0).unwrap();
        assert_eq!(doc.sprite(), &before);
    }

    #[test]
    fn nothing_changes_if_there_are_too_many_tiles_or_it_is_locked() {
        // Every pixel is different.
        let mut doc = Document::new(300, 300);
        let pixels = (0..300 * 300u32).map(|i| [i as u8, (i >> 8) as u8, (i >> 16) as u8, 255]);
        let picture = Image::from_pixels(300, 300, pixels.collect());
        doc.edit(None, |state| state.sprite.layers[0].cels[0] = std::sync::Arc::new(picture));
        let before = doc.sprite().clone();
        assert_eq!(doc.convert_to_tilemap(0, None, 1, 1), Err(CanvasError::TooManyTiles));
        assert_eq!(doc.sprite(), &before);
        doc.set_layers_locked(&[0], true);
        doc.convert_to_tilemap(0, None, 8, 8).unwrap();
        assert!(tiles(&doc).is_empty());
    }
}
