//! Color, text and properties of the tiles of a tileset.

use std::{collections::BTreeMap, sync::Arc};

use crate::{Document, ExtensionData, Tileset, UserData};

/// Those of the tiles that have any, by index.
pub(crate) type TileNotes = Arc<BTreeMap<usize, UserData>>;

/// Of a tile without any.
static NONE: UserData = UserData { color: None, text: String::new(), properties: Vec::new(), extensions: ExtensionData::NONE };

impl Tileset {
    pub fn tile_user_data(&self, index: usize) -> &UserData {
        self.notes.get(&index).unwrap_or(&NONE)
    }

    pub(crate) fn set_tile_user_data(&mut self, index: usize, data: UserData) {
        if *self.tile_user_data(index) == data {
            return;
        }
        let notes = Arc::make_mut(&mut self.notes);
        if data.is_empty() {
            notes.remove(&index);
        } else {
            notes.insert(index, data);
        }
    }

    /// Takes them, and what is on the shelf, along to where the tiles are now, or
    /// nowhere.
    pub(crate) fn follow_tiles(&mut self, place: impl Fn(usize) -> Option<usize>) {
        self.shelf.follow(&place);
        if !self.notes.is_empty() {
            let old = std::mem::take(Arc::make_mut(&mut self.notes));
            let moved = old.into_iter().filter_map(|(index, data)| Some((place(index)?, data)));
            self.notes = Arc::new(moved.collect());
        }
    }
}

impl Document {
    /// Changes the color, text and properties of tiles the way that `before` was
    /// changed to `after`. What is the same in both stays as it is on each.
    pub fn change_tile_user_data(&mut self, tileset: usize, which: &[usize], before: &UserData, after: &UserData) {
        let mut set = self.sprite().tilesets[tileset].clone();
        let count = set.tiles.len();
        for index in which.iter().copied().filter(|index| *index < count) {
            let mut data = set.tile_user_data(index).clone();
            data.follow(before, after);
            set.set_tile_user_data(index, data);
        }
        if set != self.sprite().tilesets[tileset] {
            self.named(t!("undo.tile_properties")).edit(None, |state| state.sprite.tilesets[tileset] = set);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Bounds, Color, Selection, TilesetMode, Transform, Value, decode_aseprite, encode_aseprite};

    fn note(text: &str) -> UserData {
        UserData { text: text.into(), ..UserData::default() }
    }

    /// Four tiles next to each other, called a to d.
    fn sample() -> Document {
        let mut doc = Document::new(8, 4);
        doc.add_tilemap(None, 2, 2);
        for x in 0..4 {
            doc.stamp(2 * x, 0, 1, [50 * x as u8, 9, 9, 255]);
        }
        doc.commit();
        for (index, text) in ["a", "b", "c", "d"].into_iter().enumerate() {
            doc.change_tile_user_data(0, &[index + 1], &NONE, &note(text));
        }
        doc
    }

    fn texts(doc: &Document) -> String {
        let set = &doc.sprite().tilesets()[0];
        assert!(set.notes.keys().all(|index| *index < set.tiles.len()));
        let loaded = decode_aseprite(&encode_aseprite(doc.sprite())).unwrap();
        assert!(loaded.unsupported.is_empty(), "{:?}", loaded.unsupported);
        assert_eq!(&loaded.sprite, doc.sprite());
        let text = |index| Some(set.tile_user_data(index).text.as_str()).filter(|text| !text.is_empty());
        (1..set.tiles.len()).map(|index| text(index).unwrap_or("-")).collect()
    }

    #[test]
    fn only_what_was_changed_goes_to_all_tiles() {
        let mut doc = sample();
        let color: Option<Color> = Some([1, 2, 3, 255]);
        let after = UserData { color, properties: vec![("solid".into(), Value::Bool(true))], ..note("a") };
        doc.change_tile_user_data(0, &[1, 2, 99], &note("a"), &after);
        assert_eq!(texts(&doc), "abcd");
        let set = &doc.sprite().tilesets()[0];
        assert_eq!(*set.tile_user_data(2), UserData { text: "b".into(), ..after.clone() });
        assert!(set.tile_user_data(3).color.is_none());
        doc.undo();
        assert_eq!(*doc.sprite().tilesets()[0].tile_user_data(1), note("a"));
        // Nothing to do is nothing to undo.
        doc.change_tile_user_data(0, &[1, 2], &note("a"), &note("a"));
        doc.undo();
        assert_eq!(texts(&doc), "abc-");
    }

    #[test]
    fn they_stay_with_their_tiles() {
        let mut doc = sample();
        doc.move_tiles(0, &[1, 3], 9);
        assert_eq!(texts(&doc), "bdac");
        doc.undo();
        assert_eq!(texts(&doc), "abcd");
        doc.remove_tiles(0, &[2]);
        assert_eq!(texts(&doc), "acd");
        let (clip, copied) = doc.copy_tiles(0, &[1, 3]).unwrap();
        doc.paste_tiles(0, &clip, Some(&copied), 2);
        assert_eq!(texts(&doc), "aadcd");
        doc.duplicate_tileset(0, None);
        assert_eq!(doc.sprite().tilesets()[0].notes, doc.sprite().tilesets()[1].notes);
        doc.transform_sprite(Transform::Clockwise).unwrap();
        assert_eq!(texts(&doc), "aadcd");
    }

    #[test]
    fn they_come_back_with_tiles_that_were_gone() {
        let mut doc = sample();
        doc.set_tileset_mode(TilesetMode::Automatic);
        // The first tile goes away while its pixels are somewhere else.
        doc.select(Selection::rect(Bounds { x: 0, y: 0, width: 2, height: 2 }));
        doc.move_selected((1, 2));
        doc.commit();
        assert!(!texts(&doc).contains('a'), "{}", texts(&doc));
        doc.move_selected((0, 0));
        doc.commit();
        assert_eq!(texts(&doc), "abcd");

        // What a tile was changed into keeps them.
        doc.select(None);
        doc.stamp(1, 1, 1, [7, 7, 7, 255]);
        doc.commit();
        assert_eq!(texts(&doc), "abcd");
    }
}
