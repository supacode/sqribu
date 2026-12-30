//! Adding a layer of any kind at a certain place.

use crate::{
    Document, LayerKind, MAX_LAYERS, NewTileset,
    document::new_layer,
};

/// What to add with [`Document::add_layer_at`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NewLayer {
    Image,
    /// With nothing in it.
    Group,
    /// With a tileset of its own.
    Tilemap(NewTileset),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LayerPlace {
    /// Above everything else.
    Top,
    /// Right above a layer, in the same group.
    Above(usize),
    /// Right below a layer and what is in it. Nothing goes below the background.
    Below(usize),
    /// At the top of a group.
    Within(usize),
}

impl Document {
    /// Adds an empty layer, selects it and returns where it is. Without a name it
    /// gets the usual one. `None` if there are too many.
    pub fn add_layer_at(&mut self, new: NewLayer, name: Option<&str>, place: LayerPlace) -> Option<usize> {
        let layers = &self.sprite().layers;
        if layers.len() >= MAX_LAYERS {
            return None;
        }
        let (index, level) = match place {
            LayerPlace::Below(layer) if layer < layers.len() && !layers[layer].background => {
                (self.sprite().contents(layer).start, layers[layer].level)
            }
            LayerPlace::Above(layer) | LayerPlace::Below(layer) if layer < layers.len() => (layer + 1, layers[layer].level),
            LayerPlace::Within(layer) if layer < layers.len() && layers[layer].is_group() => (layer, layers[layer].level + 1),
            _ => (layers.len(), 0),
        };
        let (usual, step) = match new {
            NewLayer::Image => (t!("core.adding.layer"), t!("core.adding.new_layer")),
            NewLayer::Group => (t!("core.adding.group"), t!("core.adding.new_group")),
            NewLayer::Tilemap(_) => (t!("core.adding.tilemap"), t!("core.adding.new_tilemap")),
        };
        self.named(step).edit(None, |state| {
            let sprite = &mut state.sprite;
            let kind = match new {
                NewLayer::Image => LayerKind::Image,
                NewLayer::Group => LayerKind::Group,
                NewLayer::Tilemap(tileset) => {
                    sprite.tilesets.push(sprite.new_tileset(tileset));
                    LayerKind::Tilemap { tileset: sprite.tilesets.len() - 1 }
                }
            };
            let mut layer = new_layer(sprite, kind, usual, level);
            if let Some(name) = name {
                layer.name = name.to_owned();
            }
            if let LayerPlace::Within(group) = place
                && let Some(group) = sprite.layers.get_mut(group)
            {
                group.collapsed = false;
            }
            sprite.layers.insert(index, layer);
            state.layer = index;
        });
        Some(index)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::TileFlips;

    fn names(doc: &Document) -> Vec<(&str, u16)> {
        doc.sprite().layers().iter().map(|layer| (layer.name.as_str(), layer.level)).collect()
    }

    #[test]
    fn layers_go_where_they_should() {
        let mut doc = Document::new(8, 8);
        doc.rename_layer(0, "a");
        assert_eq!(doc.add_layer_at(NewLayer::Group, Some("g"), LayerPlace::Above(0)), Some(1));
        assert_eq!(doc.add_layer_at(NewLayer::Image, Some("in"), LayerPlace::Within(1)), Some(1));
        assert_eq!(names(&doc), [("a", 0), ("in", 1), ("g", 0)]);
        // Below a group is also below what is in it.
        assert_eq!(doc.add_layer_at(NewLayer::Image, Some("b"), LayerPlace::Below(2)), Some(1));
        assert_eq!(doc.add_layer_at(NewLayer::Image, Some("in 2"), LayerPlace::Above(2)), Some(3));
        assert_eq!(names(&doc), [("a", 0), ("b", 0), ("in", 1), ("in 2", 1), ("g", 0)]);
        assert_eq!(doc.add_layer_at(NewLayer::Image, None, LayerPlace::Top), Some(5));
        assert_eq!(doc.active_layer(), 5);
        doc.undo();
        assert_eq!((names(&doc).len(), doc.active_layer()), (5, 3));
        // What is not there is no reason to panic.
        assert_eq!(doc.add_layer_at(NewLayer::Image, None, LayerPlace::Within(99)), Some(5));
    }

    #[test]
    fn nothing_goes_below_the_background() {
        let mut doc = Document::new(8, 8);
        doc.make_background(0);
        assert_eq!(doc.add_layer_at(NewLayer::Image, Some("a"), LayerPlace::Below(0)), Some(1));
        assert!(doc.sprite().is_background(0));
    }

    #[test]
    fn tilemaps_come_with_their_tileset() {
        let mut doc = Document::new(8, 8);
        let tiles = NewTileset { tile_width: 4, tile_height: 2, flips: TileFlips::default() };
        doc.add_layer_at(NewLayer::Tilemap(tiles), Some("map"), LayerPlace::Below(0));
        assert_eq!((doc.sprite().layers()[0].tileset(), doc.sprite().tilesets()[0].tile_width()), (Some(0), 4));
        doc.undo();
        assert!(doc.sprite().tilesets().is_empty());
    }
}
