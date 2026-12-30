//! The notes on any part of a sprite, by the key of the part. They can also be
//! changed without an undo step, for programs that keep something of their own in
//! them.

use std::{borrow::Cow, collections::{HashMap, HashSet}, sync::Arc};

use crate::{Document, Sprite, UserData, document::Edit, tile_notes::TileNotes};

/// What can have a color, a text and properties. The numbers are those of a
/// [`crate::Key`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Part {
    Sprite,
    Layer(u64),
    /// With all that are linked to it.
    Cel(u64),
    Tag(u64),
    Slice(u64),
    Tileset(u64),
    /// By its index in a tileset.
    Tile(u64, usize),
}

impl Part {
    fn step_name(self) -> &'static str {
        match self {
            Self::Sprite => t!("core.quiet_notes.sprite_properties"),
            Self::Layer(_) => t!("core.quiet_notes.layer_properties"),
            Self::Cel(_) => t!("core.quiet_notes.cel_properties"),
            Self::Tag(_) => t!("core.quiet_notes.tag_properties"),
            Self::Slice(_) => t!("core.quiet_notes.slice_properties"),
            Self::Tileset(_) => t!("core.quiet_notes.tileset_properties"),
            Self::Tile(..) => t!("core.quiet_notes.tile_properties"),
        }
    }
}

impl Sprite {
    /// The color, text and properties of a part, if there is such a one.
    pub fn notes(&self, part: Part) -> Option<Cow<'_, UserData>> {
        Some(match part {
            Part::Sprite => Cow::Borrowed(&self.user_data),
            Part::Layer(key) => Cow::Borrowed(&self.layers.iter().find(|layer| layer.key.number() == key)?.user_data),
            Part::Cel(key) => Cow::Borrowed(self.layers.iter().find_map(|layer| layer.cels.notes_of(key))?),
            Part::Tag(key) => Cow::Owned(self.tags.iter().find(|tag| tag.key.number() == key)?.user_data()),
            Part::Slice(key) => Cow::Owned(self.slices.iter().find(|slice| slice.key.number() == key)?.user_data()),
            Part::Tileset(key) => Cow::Borrowed(&self.tilesets.iter().find(|set| set.key.number() == key)?.user_data),
            Part::Tile(key, index) => {
                let set = self.tilesets.iter().find(|set| set.key.number() == key)?;
                Cow::Borrowed((index < set.tiles.len()).then(|| set.tile_user_data(index))?)
            }
        })
    }

    fn put_notes(&mut self, part: Part, data: UserData) {
        let _ = || -> Option<()> {
            match part {
                Part::Sprite => *self.user_data = data,
                Part::Layer(key) => self.layers.iter_mut().find(|layer| layer.key.number() == key)?.user_data = data,
                Part::Cel(key) => *self.layers.iter_mut().find_map(|layer| layer.cels.notes_of_mut(key))? = data,
                Part::Tag(key) => self.tags.iter_mut().find(|tag| tag.key.number() == key)?.set_user_data(data),
                Part::Slice(key) => self.slices.iter_mut().find(|slice| slice.key.number() == key)?.set_user_data(data),
                Part::Tileset(key) => self.tilesets.iter_mut().find(|set| set.key.number() == key)?.user_data = data,
                Part::Tile(key, index) => {
                    let set = self.tilesets.iter_mut().find(|set| set.key.number() == key)?;
                    set.set_tile_user_data(index, data);
                }
            }
            Some(())
        }();
    }

    /// The notes on the tiles of a tileset, as they are shared between copies.
    fn tile_notes_mut(&mut self, key: u64) -> Option<&mut TileNotes> {
        self.tilesets.iter_mut().find(|set| set.key.number() == key).map(|set| &mut set.notes)
    }
}

/// What a change does to a sprite of earlier or later. Only what was the same there
/// follows it.
fn followed(there: &UserData, before: &UserData, after: &UserData) -> Option<UserData> {
    let mut new = there.clone();
    if there.properties == before.properties {
        new.properties.clone_from(&after.properties);
    }
    if there.extensions == before.extensions {
        new.extensions = after.extensions.clone();
    }
    (new != *there).then_some(new)
}

impl Document {
    /// Gives a part another color, text and properties. Tags and slices keep their
    /// color if there is none.
    pub fn set_notes(&mut self, part: Part, data: UserData) {
        let is_other = |now: Cow<'_, UserData>| {
            let keeps_color = matches!(part, Part::Tag(_) | Part::Slice(_)) && data.color.is_none();
            let color = if keeps_color { now.color } else { data.color };
            (now.color, &now.text, &now.properties, &now.extensions) != (color, &data.text, &data.properties, &data.extensions)
        };
        if self.sprite().notes(part).is_some_and(is_other) {
            self.named(part.step_name()).edit(None, |state| state.sprite.put_notes(part, data));
        }
    }

    /// Changes only the properties of a part, without an undo step. Undoing and
    /// redoing other steps leaves them alone, unless those have changed them too.
    /// The sprite does not count as modified.
    pub fn set_properties_quietly(&mut self, part: Part, data: UserData) {
        self.commit();
        let Some(before) = self.sprite().notes(part).map(Cow::into_owned) else {
            return;
        };
        let Some(new) = followed(&before, &before, &data) else {
            return;
        };
        self.revision += 1;
        if let Part::Tile(key, index) = part {
            return self.set_tile_properties_quietly(key, index, &before, &new);
        }
        self.state.sprite.put_notes(part, new.clone());
        for step in self.steps.iter_mut() {
            let Edit::Structure(state) = &step.edit else { continue };
            let there = state.sprite.notes(part);
            let Some(followed) = there.and_then(|there| followed(&there, &before, &new)) else { continue };
            if let Some(ledger) = &mut self.ledger {
                ledger.remove(step);
            }
            if let Edit::Structure(state) = &mut step.edit {
                state.sprite.put_notes(part, followed);
            }
            if let Some(ledger) = &mut self.ledger {
                ledger.add(step);
            }
        }
    }

    /// There can be many tiles, so their notes stay shared between the steps.
    fn set_tile_properties_quietly(&mut self, key: u64, index: usize, before: &UserData, after: &UserData) {
        let mut own: Vec<usize> = Vec::new();
        for (place, step) in self.steps.iter().enumerate() {
            if let Edit::Structure(state) = &step.edit
                && state.sprite.tilesets.iter().any(|set| set.key.number() == key)
            {
                own.push(place);
                if let Some(ledger) = &mut self.ledger {
                    ledger.remove(step);
                }
            }
        }
        let own_places: HashSet<usize> = own.into_iter().collect();
        let steps = self.steps.iter_mut().enumerate().filter(|(place, _)| own_places.contains(place));
        let states = steps.filter_map(|(_, step)| match &mut step.edit {
            Edit::Structure(state) => Some(&mut **state),
            _ => None,
        });
        // Taking them out leaves only one that has each, which can be changed.
        let none = TileNotes::default();
        let mut groups: HashMap<usize, (TileNotes, Vec<&mut TileNotes>)> = HashMap::new();
        for state in std::iter::once(&mut self.state).chain(states) {
            if let Some(place) = state.sprite.tile_notes_mut(key) {
                let notes = std::mem::replace(place, Arc::clone(&none));
                let address = Arc::as_ptr(&notes) as usize;
                groups.entry(address).or_insert_with(|| (notes, Vec::new())).1.push(place);
            }
        }
        for (mut notes, places) in groups.into_values() {
            let there = notes.get(&index).cloned().unwrap_or_default();
            if let Some(new) = followed(&there, before, after) {
                let notes = Arc::make_mut(&mut notes);
                if new.is_empty() {
                    notes.remove(&index);
                } else {
                    notes.insert(index, new);
                }
            }
            for place in places {
                *place = Arc::clone(&notes);
            }
        }
        if let Some(ledger) = &mut self.ledger {
            let steps = self.steps.iter().enumerate().filter(|(place, _)| own_places.contains(place));
            steps.for_each(|(_, step)| ledger.add(step));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Tileset, Value};

    fn data(properties: &[(&str, i128)]) -> UserData {
        let properties = properties.iter().map(|(name, value)| ((*name).to_owned(), Value::Whole(*value)));
        UserData { properties: properties.collect(), ..UserData::default() }
    }

    /// One of every kind.
    fn parts(doc: &mut Document) -> Vec<Part> {
        doc.add_tag(doc.suggest_tag());
        doc.add_slice(crate::Bounds { x: 0, y: 0, width: 2, height: 2 });
        doc.add_tileset(Tileset::blank("".into(), 2, 2, 3));
        let sprite = doc.sprite();
        let set = sprite.tilesets()[0].key.number();
        vec![
            Part::Sprite,
            Part::Layer(sprite.layers()[0].key().number()),
            Part::Cel(sprite.layers()[0].cel_key(0).number()),
            Part::Tag(sprite.tags()[0].key.number()),
            Part::Slice(sprite.slices()[0].key.number()),
            Part::Tileset(set),
            Part::Tile(set, 1),
        ]
    }

    fn value(doc: &Document, part: Part) -> Vec<(String, Value)> {
        doc.sprite().notes(part).unwrap().properties.clone()
    }

    #[test]
    fn every_part_has_notes() {
        let mut doc = Document::new(4, 4);
        for part in parts(&mut doc) {
            let count = doc.current_step();
            doc.set_notes(part, UserData { text: "a".into(), ..data(&[("x", 1)]) });
            assert_eq!((doc.current_step(), value(&doc, part)), (count + 1, data(&[("x", 1)]).properties), "{part:?}");
            // Nothing to do is nothing to undo.
            doc.set_notes(part, UserData { text: "a".into(), ..data(&[("x", 1)]) });
            assert_eq!(doc.current_step(), count + 1, "{part:?}");
            doc.undo();
            assert_eq!(value(&doc, part), [], "{part:?}");
        }
        assert!(doc.sprite().notes(Part::Tag(0)).is_none());
        let set = doc.sprite().tilesets()[0].key.number();
        assert!(doc.sprite().notes(Part::Tile(set, 3)).is_none());
    }

    #[test]
    fn quiet_changes_stay_when_others_are_undone() {
        let mut doc = Document::new(4, 4);
        doc.set_undo_limit(Some(100_000_000));
        for part in parts(&mut doc) {
            doc.mark_saved();
            doc.add_layer();
            let count = doc.step_count();
            doc.mark_saved();
            doc.set_properties_quietly(part, data(&[("x", 1)]));
            assert!(doc.step_count() == count && !doc.is_modified(), "{part:?}");
            doc.undo();
            assert_eq!(value(&doc, part), data(&[("x", 1)]).properties, "{part:?}");
            doc.redo();
            // One that was changed in a step goes back to what it was before that.
            doc.set_notes(part, data(&[("x", 2)]));
            doc.set_properties_quietly(part, data(&[("x", 3)]));
            doc.undo();
            assert_eq!(value(&doc, part), data(&[("x", 1)]).properties, "{part:?}");
            doc.redo();
            assert_eq!(value(&doc, part), data(&[("x", 3)]).properties, "{part:?}");
            // The accounts are still right.
            doc.check_accounts();
        }
    }

    #[test]
    fn quiet_changes_leave_color_and_text_alone() {
        let mut doc = Document::new(4, 4);
        doc.set_notes(Part::Sprite, UserData { text: "a".into(), ..UserData::default() });
        doc.set_properties_quietly(Part::Sprite, data(&[("x", 1)]));
        assert_eq!(doc.sprite().notes(Part::Sprite).unwrap().text, "a");
    }
}
