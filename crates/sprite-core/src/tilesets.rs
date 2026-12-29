//! What can be changed about a tileset as a whole.

use crate::{Document, Tileset};

/// What a tileset is called, and how its tiles are counted.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TilesetProperties {
    pub name: String,
    /// The number of the first tile that is not the empty one.
    pub first_number: i16,
}

impl Tileset {
    pub fn properties(&self) -> TilesetProperties {
        TilesetProperties { name: self.name.clone(), first_number: self.base_index }
    }

    /// The number that a tile goes by, which may not start at 1.
    pub fn number(&self, index: usize) -> i64 {
        index as i64 + i64::from(self.base_index) - 1
    }
}

impl Document {
    pub fn set_tileset_properties(&mut self, tileset: usize, new: TilesetProperties) {
        if self.sprite().tilesets()[tileset].properties() != new {
            self.edit(None, |state| {
                let set = &mut state.sprite.tilesets[tileset];
                let TilesetProperties { name, first_number } = new;
                (set.name, set.base_index) = (name, first_number);
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{decode_aseprite, encode_aseprite};

    #[test]
    fn names_and_numbers_are_kept_in_files() {
        let mut doc = Document::new(8, 8);
        doc.add_tilemap(None, 4, 4);
        let before = doc.sprite().clone();
        assert_eq!(before.tilesets()[0].number(1), 1);
        let new = TilesetProperties { name: "Walls".into(), first_number: -7 };
        doc.set_tileset_properties(0, new.clone());
        // Nothing new.
        doc.set_tileset_properties(0, new.clone());
        assert_eq!((doc.sprite().tilesets()[0].number(1), doc.sprite().tilesets()[0].number(9)), (-7, 1));
        let loaded = decode_aseprite(&encode_aseprite(doc.sprite())).unwrap();
        assert_eq!(loaded.sprite.tilesets()[0].properties(), new);
        doc.undo();
        assert_eq!(doc.sprite(), &before);
    }
}
