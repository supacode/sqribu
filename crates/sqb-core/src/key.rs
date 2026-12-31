//! What tells the parts of a sprite apart while the app runs, wherever they move
//! and whatever they are called. It is not saved. See [`crate::Uuid`] for IDs that
//! are.

use std::{
    collections::HashSet,
    sync::atomic::{AtomicU64, Ordering},
};

use crate::{Layer, Sprite};

/// A number that no other part has. Undoing brings a part back with the same one.
#[derive(Clone, Copy, Debug)]
pub struct Key(u64);

impl Key {
    pub(crate) fn new() -> Self {
        static LAST: AtomicU64 = AtomicU64::new(0);
        Self(LAST.fetch_add(1, Ordering::Relaxed) + 1)
    }

    pub fn number(self) -> u64 {
        self.0
    }
}

impl Default for Key {
    fn default() -> Self {
        Self::new()
    }
}

/// It is not a part of the artwork, so it makes no difference between two sprites.
impl PartialEq for Key {
    fn eq(&self, _: &Self) -> bool {
        true
    }
}

impl Eq for Key {}

/// Gives a new one to what has the same as something before it, and says which
/// those are.
fn renew<'a>(keys: impl Iterator<Item = &'a mut Key>) -> Vec<usize> {
    let mut taken = HashSet::new();
    let mut renewed = Vec::new();
    for (index, key) in keys.enumerate() {
        if !taken.insert(key.0) {
            *key = Key::new();
            renewed.push(index);
        }
    }
    renewed
}

impl Sprite {
    /// Tells copies from what they were made of, which is below them or came first.
    pub(crate) fn settle_keys(&mut self) {
        for layer in renew(self.layers.iter_mut().map(|layer| &mut layer.key)) {
            self.layers[layer].cels.renew_keys();
        }
        renew(self.tags.iter_mut().map(|tag| &mut tag.key));
        renew(self.slices.iter_mut().map(|slice| &mut slice.key));
        renew(self.tilesets.iter_mut().map(|tileset| &mut tileset.key));
    }
}

impl Layer {
    pub fn key(&self) -> Key {
        self.key
    }

    /// Linked cels have the same one.
    pub fn cel_key(&self, frame: usize) -> Key {
        self.cels.key(frame)
    }
}

#[cfg(test)]
mod tests {
    use crate::{Bounds, Document};

    /// Of the layers, and of the cels on each.
    fn keys(doc: &Document) -> Vec<(u64, Vec<u64>)> {
        let frames = 0..doc.sprite().frames().len();
        let layers = doc.sprite().layers().iter();
        layers.map(|layer| (layer.key().number(), frames.clone().map(|frame| layer.cel_key(frame).number()).collect())).collect()
    }

    fn is_unique(doc: &Document) -> bool {
        let mut all: Vec<_> = keys(doc).into_iter().flat_map(|(layer, cels)| [vec![layer], cels].concat()).collect();
        let count = all.len();
        all.sort_unstable();
        all.dedup();
        all.len() == count
    }

    #[test]
    fn keys_stay_with_what_moves() {
        let mut doc = Document::new(4, 4);
        doc.add_layer();
        doc.add_frame(true);
        let before = keys(&doc);
        assert!(is_unique(&doc));
        doc.move_layers(&[0], 1, 0);
        doc.move_frame(0);
        let turned: Vec<_> = before.iter().rev().map(|(layer, cels)| (*layer, cels.iter().rev().copied().collect::<Vec<_>>())).collect();
        assert_eq!(keys(&doc), turned);
        doc.select_layer(0);
        doc.remove_layer();
        doc.undo();
        assert_eq!(keys(&doc), turned);
    }

    #[test]
    fn copies_get_keys_of_their_own() {
        let mut doc = Document::new(4, 4);
        doc.stamp(1, 1, 1, [1, 2, 3, 255]);
        let first = keys(&doc);
        doc.add_frame(true);
        doc.duplicate_layer();
        assert!(is_unique(&doc));
        assert_eq!((keys(&doc)[0].0, keys(&doc)[0].1[0]), (first[0].0, first[0].1[0]));
        doc.add_tag(doc.suggest_tag());
        doc.add_tag(doc.sprite().tags()[0].clone());
        let slice = doc.add_slice(Bounds { x: 0, y: 0, width: 2, height: 2 });
        doc.duplicate_slice(slice);
        let sprite = doc.sprite();
        assert_ne!(sprite.tags()[0].key.number(), sprite.tags()[1].key.number());
        assert_ne!(sprite.slices()[0].key.number(), sprite.slices()[1].key.number());
        // Which makes no difference to the sprite.
        assert_eq!(sprite.tags()[0], sprite.tags()[1]);
    }
}
