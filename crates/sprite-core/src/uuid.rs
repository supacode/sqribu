//! Unique IDs, by which other programs can tell layers apart whatever they are
//! called and wherever they are.

use std::{collections::HashSet, fmt, sync::OnceLock};

use crate::{Document, Key, Layer, Sprite};

/// A number so large that random ones are never the same.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Uuid(pub [u8; 16]);

impl Uuid {
    /// # Panics
    ///
    /// If the system has no random numbers.
    pub fn random() -> Self {
        let mut bytes = [0; 16];
        getrandom::fill(&mut bytes).expect("the system should have random numbers");
        Self::marked(bytes)
    }

    fn marked(mut bytes: [u8; 16]) -> Self {
        // This says that it is random: version 4, variant 1.
        bytes[6] = bytes[6] & 0x0F | 0x40;
        bytes[8] = bytes[8] & 0x3F | 0x80;
        Self(bytes)
    }

    /// The one for a key, which is the same for as long as the app runs, and never
    /// again after that.
    fn of_key(key: Key) -> Self {
        static BASE: OnceLock<Uuid> = OnceLock::new();
        let mut bytes = BASE.get_or_init(Self::random).0;
        // There won't be so many keys that the first byte of them matters.
        for (byte, part) in bytes[9..].iter_mut().zip(&key.number().to_be_bytes()[1..]) {
            *byte ^= part;
        }
        Self::marked(bytes)
    }
}

impl fmt::Display for Uuid {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (index, byte) in self.0.iter().enumerate() {
            write!(f, "{}{byte:02x}", if matches!(index, 4 | 6 | 8 | 10) { "-" } else { "" })?;
        }
        Ok(())
    }
}

impl Sprite {
    /// Whether every layer has a unique ID. Otherwise none has.
    pub fn has_layer_ids(&self) -> bool {
        self.layer_ids
    }

    /// Gives IDs to layers that have none, or the same as one below, if this sprite
    /// has them.
    pub(crate) fn settle_layer_ids(&mut self) {
        if !self.layer_ids {
            return;
        }
        let mut taken = HashSet::new();
        for layer in &mut self.layers {
            layer.id = Some(layer.any_id());
            while !layer.id.is_some_and(|id| taken.insert(id)) {
                layer.id = Some(Uuid::random());
            }
        }
    }
}

impl Layer {
    /// The unique ID, or the one that it would get if the sprite had them.
    pub fn any_id(&self) -> Uuid {
        self.id.unwrap_or_else(|| Uuid::of_key(self.key))
    }
}

impl Document {
    /// Gives every layer a unique ID that stays with it, now and from now on, or
    /// takes them all away. They are saved in the file.
    pub fn set_layer_ids(&mut self, on: bool) {
        if self.sprite().layer_ids != on {
            // New ones are made for all layers without one.
            self.named(t!("core.uuid.layer_ids")).edit(None, |state| {
                state.sprite.layer_ids = on;
                state.sprite.layers.iter_mut().for_each(|layer| layer.id = None);
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{decode_aseprite, encode_aseprite};

    fn ids(doc: &Document) -> Vec<Option<Uuid>> {
        doc.sprite().layers().iter().map(|layer| layer.id()).collect()
    }

    /// All there, and all different.
    #[track_caller]
    fn check(doc: &Document) {
        let ids = ids(doc);
        assert!(ids.iter().all(Option::is_some));
        assert_eq!(ids.iter().collect::<HashSet<_>>().len(), ids.len());
    }

    #[test]
    fn random_ones_say_so() {
        let id = Uuid::random();
        assert_ne!(id, Uuid::random());
        let text = id.to_string();
        assert_eq!((text.len(), &text[14..15]), (36, "4"));
        assert!("89ab".contains(&text[19..20]));
    }

    #[test]
    fn layers_keep_their_ids() {
        let mut doc = Document::new(4, 4);
        doc.add_layer();
        assert_eq!(ids(&doc), [None, None]);
        let coming = doc.sprite().layers().iter().map(|layer| Some(layer.any_id())).collect::<Vec<_>>();
        doc.set_layer_ids(true);
        check(&doc);
        assert_eq!(ids(&doc), coming);
        let before = ids(&doc);
        doc.rename_layer(0, "Other");
        doc.move_layers(&[0], 1, 0);
        assert_eq!(ids(&doc), [before[1], before[0]]);
        doc.undo();
        doc.convert_to_tilemap(0, None, 2, 2).unwrap();
        doc.make_background(0);
        assert_eq!(ids(&doc), before);
        // Merging keeps the lower one.
        doc.merge_layers(&[1]);
        assert_eq!(ids(&doc), before[..1]);

        doc.set_layer_ids(false);
        assert_eq!(ids(&doc), [None]);
        doc.undo();
        assert_eq!(ids(&doc), before[..1]);
    }

    #[test]
    fn new_layers_and_copies_get_their_own() {
        let mut doc = Document::new(4, 4);
        doc.set_layer_ids(true);
        let first = ids(&doc)[0];
        doc.add_layer();
        doc.add_tilemap(None, 2, 2);
        doc.add_tilemap(Some(0), 2, 2);
        check(&doc);
        doc.group_layers(&[0, 1]);
        check(&doc);
        let before = ids(&doc);
        doc.duplicate_layers(&[2]);
        check(&doc);
        assert_eq!(ids(&doc)[..3], before[..3]);
        assert!(ids(&doc)[3..6].iter().all(|id| !before.contains(id)));
        assert_eq!(ids(&doc)[0], first);
        // Also when nothing is left of the others.
        doc.flatten_layers(false);
        check(&doc);
    }

    #[test]
    fn files_have_them_if_the_sprite_does() {
        let mut doc = Document::new(4, 4);
        doc.add_tilemap(None, 2, 2);
        doc.group_layer();
        assert_eq!(encode_aseprite(doc.sprite())[14] & 4, 0);
        doc.set_layer_ids(true);
        let file = encode_aseprite(doc.sprite());
        assert_eq!(file[14] & 4, 4);
        let loaded = decode_aseprite(&file).unwrap();
        assert_eq!(&loaded.sprite, doc.sprite());
        assert!(loaded.unsupported.is_empty());

        // One that is not there, or there twice, is replaced.
        let id = ids(&doc)[1].unwrap().0;
        for other in [[0; 16], ids(&doc)[0].unwrap().0] {
            let at = file.windows(16).position(|bytes| bytes == id).unwrap();
            let mut file = file.clone();
            file[at..at + 16].copy_from_slice(&other);
            check(&Document::from_sprite(decode_aseprite(&file).unwrap().sprite));
        }
    }
}
