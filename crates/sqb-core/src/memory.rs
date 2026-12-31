//! How much memory the undo steps take, and dropping the oldest ones when that
//! is too much, after those of other branches.
//!
//! Steps share what has not changed between them, and with the sprite as it is
//! now. So each part counts once, and only if nothing but steps has it.

use std::{collections::HashMap, sync::Arc};

use crate::{
    Document, Image, UserData,
    document::{Edit, State}, steps::{StateId, Step}, tile_notes::TileNotes, extension_data::size_of_map,
};

/// What a step or the current state consists of.
#[derive(Default)]
pub(crate) struct Parts {
    /// The address and size of everything that others may have too.
    shared: Vec<(usize, usize)>,
    /// How many bytes it has for itself.
    own: usize,
}

impl Parts {
    /// `more` is what it has elsewhere.
    pub(crate) fn share<T: ?Sized>(&mut self, part: &Arc<T>, more: usize) {
        let size = size_of_val::<T>(part) + 2 * size_of::<usize>();
        self.shared.push((Arc::as_ptr(part).cast::<()>() as usize, size + more));
    }

    pub(crate) fn image(&mut self, image: &Arc<Image>) {
        self.share(image, image.bytes());
        image.share_outside(self);
    }

    fn list<T>(&mut self, items: &[T]) {
        self.own += size_of_val(items);
    }

    fn user_data(&mut self, data: &UserData) {
        self.own += data.text.len() + size_of_map(&data.properties);
        data.extensions.count(self);
    }

    /// Of the tiles of a tileset.
    pub(crate) fn notes(&mut self, notes: &TileNotes) {
        let text: usize = notes.values().map(|data| data.text.len() + size_of_map(&data.properties)).sum();
        self.share(notes, text + notes.len() * size_of::<(usize, UserData)>());
        notes.values().for_each(|data| data.extensions.count(self));
    }

    fn of_state(state: &State) -> Self {
        let mut parts = Self { own: size_of::<State>(), ..Self::default() };
        let sprite = &state.sprite;
        parts.share(&sprite.palette, 0);
        sprite.former_colors.iter().for_each(|colors| parts.share(colors, 0));
        sprite.color_names.count(&mut parts);
        sprite.color_profile.count(&mut parts);
        for other in sprite.other_palettes() {
            parts.own += size_of_val(other);
            parts.share(&other.palette, 0);
            other.former.iter().for_each(|colors| parts.share(colors, 0));
            other.names.count(&mut parts);
        }
        parts.list(&sprite.layers);
        for layer in &sprite.layers {
            parts.own += layer.name.len() + layer.cels.bytes();
            parts.user_data(&layer.user_data);
            layer.cels.images().for_each(|image| parts.image(image));
            layer.cels.all_user_data().for_each(|data| data.extensions.count(&mut parts));
        }
        parts.list(&sprite.frames);
        parts.list(&sprite.tilesets);
        for tileset in &sprite.tilesets {
            parts.list(&tileset.tiles);
            tileset.tiles.iter().for_each(|tile| parts.image(tile));
            parts.own += tileset.name.len() + tileset.external_file().map_or(0, str::len);
            parts.user_data(&tileset.user_data);
            parts.notes(&tileset.notes);
            tileset.shelf.share(&mut parts);
        }
        parts.list(&sprite.tags);
        for tag in &sprite.tags {
            parts.own += tag.name.len() + tag.text.len() + size_of_map(&tag.properties);
            tag.extensions.count(&mut parts);
        }
        parts.list(&sprite.slices);
        for slice in &sprite.slices {
            parts.own += slice.name.len() + slice.text.len();
            parts.list(&slice.keys);
            parts.own += size_of_map(&slice.properties);
            slice.extensions.count(&mut parts);
        }
        parts.user_data(&sprite.user_data);
        sprite.external_files.count(&mut parts);
        state.selection.iter().for_each(|selection| parts.share(selection, selection.bytes()));
        state.floating.iter().for_each(|floating| floating.share(&mut parts));
        parts
    }

    fn of_step(step: &Step) -> Self {
        let mut parts = match &step.edit {
            Edit::Structure(state) => Self::of_state(state),
            Edit::Pixels { changes, .. } => {
                let mut parts = Self::default();
                parts.list(changes);
                parts
            }
            Edit::Selection { selection, floating } => {
                let mut parts = Self::default();
                selection.iter().for_each(|selection| parts.share(selection, selection.bytes()));
                floating.iter().for_each(|floating| floating.share(&mut parts));
                parts
            }
        };
        parts.own += size_of::<Step>();
        parts
    }
}

/// What all steps have together.
#[derive(Default)]
pub(crate) struct Ledger {
    /// How often each part is there, and its size, by its address.
    shared: HashMap<usize, (usize, usize)>,
    total: usize,
}

impl Ledger {
    pub(crate) fn add(&mut self, step: &Step) {
        let parts = Parts::of_step(step);
        self.total += parts.own;
        for (address, size) in parts.shared {
            let entry = self.shared.entry(address).or_insert((0, size));
            if entry.0 == 0 {
                self.total += size;
            }
            entry.0 += 1;
        }
    }

    /// Has to come before the step goes, or another part could get the address
    /// of one of its own.
    pub(crate) fn remove(&mut self, step: &Step) {
        let parts = Parts::of_step(step);
        self.total -= parts.own;
        for (address, size) in parts.shared {
            if let Some(entry) = self.shared.get_mut(&address) {
                entry.0 -= 1;
                if entry.0 == 0 {
                    self.shared.remove(&address);
                    self.total -= size;
                }
            }
        }
    }

    /// Without what the current state has as well.
    fn size(&self, state: &State) -> usize {
        let mut parts = Parts::of_state(state).shared;
        parts.sort_unstable();
        parts.dedup();
        let common = parts.iter().filter(|(address, _)| self.shared.contains_key(address));
        self.total - common.map(|(_, size)| size).sum::<usize>()
    }
}

impl Document {
    /// How many bytes the undo steps may take, or `None` for any number. The
    /// oldest ones go if it is more, but the last one always stays. Before those,
    /// it is the ends of branches that neither led here nor can be redone, from the
    /// one that was not used for longest on.
    pub fn set_undo_limit(&mut self, limit: Option<usize>) {
        if limit == self.undo_limit.map(|(limit, _)| limit) {
            return;
        }
        self.commit();
        self.undo_limit = limit.map(|limit| (limit, true));
        self.ledger = limit.map(|_| {
            let mut ledger = Ledger::default();
            self.steps.iter().for_each(|step| ledger.add(step));
            ledger
        });
        self.drop_old_steps();
        // Those that were undone are the last to go.
        while self.is_over_limit()
            && let Some(last) = self.steps.id_at(self.steps.len())
            && self.drop_end(last)
        {}
    }

    /// Lets go of a step that no other one needs, if it is not the present one.
    fn drop_end(&mut self, id: StateId) -> bool {
        let Some(step) = self.steps.take_end(id) else {
            return false;
        };
        self.forget(&step);
        if self.saved == Some(step.id) {
            self.saved = step.is_harmless().then_some(step.from);
        }
        true
    }

    /// How many bytes the undo steps take, if there is a limit.
    pub fn undo_memory(&self) -> Option<usize> {
        self.ledger.as_ref().map(|ledger| ledger.size(&self.state))
    }

    fn is_over_limit(&self) -> bool {
        let limit = self.undo_limit.map_or(usize::MAX, |(limit, _)| limit);
        self.undo_memory().is_some_and(|size| size > limit)
    }

    /// Takes a step out of the accounts.
    pub(crate) fn forget(&mut self, step: &Step) {
        if let Some(ledger) = &mut self.ledger {
            ledger.remove(step);
        }
    }

    /// Keeps to the limit after steps were added.
    pub(crate) fn drop_old_steps(&mut self) {
        let Some((_, unchecked)) = &mut self.undo_limit else {
            return;
        };
        if !std::mem::take(unchecked) {
            return;
        }
        if !self.is_over_limit() {
            return;
        }
        for id in self.steps.off_the_way() {
            self.drop_end(id);
            if !self.is_over_limit() {
                return;
            }
        }
        while self.is_over_limit()
            && let Some(step) = self.steps.take_first()
        {
            self.forget(&step);
            if self.saved == Some(step.from) {
                // The state before it is gone, but the one after may be the same.
                self.saved = step.is_harmless().then_some(step.id);
            }
        }
    }
}

#[cfg(test)]
impl Document {
    /// Counts everything again.
    pub(crate) fn check_accounts(&self) {
        let mut ledger = Ledger::default();
        self.steps.iter().for_each(|step| ledger.add(step));
        assert_eq!(self.undo_memory(), Some(ledger.size(&self.state)));
        assert_eq!(self.ledger.as_ref().unwrap().shared.len(), ledger.shared.len());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Color, ExtensionData, Selection, Sprite, Value};

    const RED: Color = [255, 0, 0, 255];
    /// What a cel of the sprites here takes.
    const CEL: usize = 64 * 64 * 4;

    fn document() -> Document {
        let mut doc = Document::new(64, 64);
        doc.set_undo_limit(Some(usize::MAX));
        doc
    }

    fn check(doc: &Document) {
        doc.check_accounts();
    }

    fn whole_cel(doc: &mut Document, x: i32) {
        doc.stamp(x, 0, 1, RED);
        doc.commit();
    }

    #[test]
    fn all_of_the_properties_count() {
        let mut doc = document();
        let map = vec![("list".to_owned(), Value::List(vec![Value::Text("a".repeat(5000))]))];
        doc.add_tag(doc.suggest_tag());
        let tag = crate::Part::Tag(doc.sprite().tags()[0].key.number());
        for part in [crate::Part::Sprite, tag] {
            doc.set_notes(part, crate::UserData { properties: map.clone(), ..Default::default() });
            let before = doc.undo_memory().unwrap();
            doc.add_layer();
            assert!(doc.undo_memory().unwrap() > before + 5000, "{part:?}");
        }
    }

    #[test]
    fn shared_images_count_once() {
        let mut doc = document();
        assert_eq!(doc.undo_memory(), Some(0));
        for _ in 0..10 {
            doc.rename_layer(0, if doc.step_count().is_multiple_of(2) { "a" } else { "b" });
        }
        // They all have the image that is still showing.
        assert!(doc.undo_memory().unwrap() < CEL, "{:?}", doc.undo_memory());
        whole_cel(&mut doc, 0);
        // Now the image from before is only there for undoing.
        let one = doc.undo_memory().unwrap();
        assert!(one > CEL && one < 2 * CEL, "{one}");
        doc.rename_layer(0, "c");
        whole_cel(&mut doc, 1);
        assert!(doc.undo_memory().unwrap() - one > CEL);
        check(&doc);
    }

    #[test]
    fn palettes_of_other_frames_count() {
        let mut doc = document();
        doc.set_palette(&[RED; 200], false);
        doc.add_frame(true);
        doc.separate_palette(&[1]);
        doc.set_palette(&[[0, 255, 0, 255]; 200], false);
        doc.select_frame(0);
        let before = doc.undo_memory().unwrap();
        // From now on only the steps have the palette of the second frame.
        doc.remove_frames(&[1]);
        let more = doc.undo_memory().unwrap() - before;
        assert!(more > 200 * size_of::<Color>(), "{more}");
        check(&doc);
        doc.undo();
        check(&doc);
    }

    #[test]
    fn names_of_colors_count() {
        let mut doc = document();
        doc.set_color_name(0, &"a".repeat(5000));
        let before = doc.undo_memory().unwrap();
        // From now on only the step has it.
        doc.set_color_name(0, "b");
        assert!(doc.undo_memory().unwrap() - before > 5000);
        check(&doc);
    }

    #[test]
    fn color_profiles_count() {
        let mut doc = document();
        let profile = crate::ColorProfile::Icc(crate::IccProfile::new(vec![7; 5000]));
        doc.edit(None, |state| state.sprite.set_color_profile(profile));
        let before = doc.undo_memory().unwrap();
        doc.rename_layer(0, "a");
        // The sprite has it as well, still.
        assert!(doc.undo_memory().unwrap() - before < 5000);
        let before = doc.undo_memory().unwrap();
        doc.edit(None, |state| state.sprite.set_color_profile(crate::ColorProfile::Srgb));
        // Two steps have it, but it is the same one.
        let more = doc.undo_memory().unwrap() - before;
        assert!(more > 5000 && more < 10_000, "{more}");
        check(&doc);
    }

    #[test]
    fn properties_of_extensions_count() {
        let long = |letter: &str| {
            let list = Value::List(vec![Value::Map(vec![("in".into(), Value::Text(letter.repeat(5000)))])]);
            let maps = [("maker/one".to_owned(), vec![("a".to_owned(), list)])].into();
            UserData { extensions: ExtensionData::new(maps), ..UserData::default() }
        };
        let none = UserData::default();
        let cel = crate::CelRange::between((0, 0), (0, 0));
        type Change<'a> = &'a dyn Fn(&mut Document, &UserData, &UserData);
        let changes: [Change<'_>; 7] = [
            &|doc, from, to| doc.change_user_data(&[0], from, to),
            &|doc, from, to| doc.change_cel_user_data(&cel, from, to),
            &|doc, from, to| doc.change_tile_user_data(0, &[0], from, to),
            &|doc, _, to| {
                let set = doc.sprite().tilesets()[0].properties();
                doc.set_tileset_properties(0, crate::TilesetProperties { user_data: to.clone(), ..set });
            },
            &|doc, _, to| doc.set_sprite_properties(crate::SpriteProperties { user_data: to.clone(), ..doc.sprite().properties() }),
            &|doc, _, to| {
                let mut tag = doc.sprite().tags()[0].clone();
                tag.set_user_data(to.clone());
                doc.set_tag(0, tag);
            },
            &|doc, _, to| doc.set_slice_user_data(0, to.clone()),
        ];
        for (index, change) in changes.into_iter().enumerate() {
            let mut doc = document();
            doc.add_tilemap(None, 8, 8);
            doc.add_tag(doc.suggest_tag());
            doc.add_slice(crate::Bounds { x: 0, y: 0, width: 2, height: 2 });
            doc.commit();
            change(&mut doc, &none, &long("a"));
            // Copies share it with each other, and with what is showing.
            doc.duplicate_layer();
            let before = doc.undo_memory().unwrap();
            change(&mut doc, &long("a"), &none);
            doc.remove_layers(&[doc.active_layer()]);
            let more = doc.undo_memory().unwrap() - before;
            assert!((5000..20_000).contains(&more), "{index}: {more}");
            check(&doc);
        }
    }

    #[test]
    fn names_of_other_files_count() {
        use crate::external_files::{ExternalFile, ExternalFiles, ExternalTileset};
        let mut doc = document();
        doc.add_tilemap(None, 8, 8);
        let mut sprite = doc.sprite().clone();
        sprite.tilesets[0].external = Some(ExternalTileset { file: "a".repeat(5000), id: 1 });
        sprite.external_files = ExternalFiles::new([(1, ExternalFile { kind: 0, name: "b".repeat(9000) })].into());
        let mut doc = Document::from_sprite(sprite);
        doc.set_undo_limit(Some(usize::MAX));
        // From now on only the step has the tileset, and then also the rest.
        doc.remove_tileset(0).unwrap();
        let first = doc.undo_memory().unwrap();
        doc.replace_sprite(Sprite::new(1, 1));
        assert!((5000..9000).contains(&first) && doc.undo_memory().unwrap() - first > 9000, "{first}");
        check(&doc);
    }

    #[test]
    fn artwork_being_moved_counts() {
        let mut doc = document();
        whole_cel(&mut doc, 0);
        doc.select_all();
        doc.commit();
        let before = doc.undo_memory().unwrap();
        doc.nudge((3, 3));
        doc.nudge((3, 3));
        doc.commit();
        doc.select(None);
        // The lifted pixels and the cel without them, besides the one from before.
        let more = doc.undo_memory().unwrap() - before;
        assert!(more >= 2 * CEL, "{more}");
        check(&doc);
        doc.undo();
        check(&doc);
    }

    #[test]
    fn the_accounts_stay_right() {
        let mut doc = document();
        doc.select_all();
        whole_cel(&mut doc, 0);
        doc.nudge((3, 3));
        doc.add_tilemap(None, 8, 8);
        doc.stamp(9, 9, 1, RED);
        check(&doc);
        doc.cancel_stroke();
        check(&doc);
        doc.stamp(9, 9, 1, RED);
        doc.set_layer_opacity(0, 9);
        doc.set_layer_opacity(0, 8);
        doc.select(None);
        check(&doc);
        for count in [3, 0, 5, 99, 2] {
            doc.go_to_step(count);
            check(&doc);
        }
        doc.set_layer_opacity(0, 7);
        check(&doc);
        doc.replace_sprite(Sprite::new(9, 9));
        check(&doc);
    }

    #[test]
    fn the_oldest_steps_go_first() {
        let mut doc = document();
        doc.set_undo_limit(Some(3 * CEL));
        for x in 0..20 {
            doc.add_layer();
            whole_cel(&mut doc, x);
            doc.remove_layers(&[doc.active_layer()]);
        }
        let sprite = doc.sprite().clone();
        assert!(doc.step_count() > 3 && doc.step_count() < 60);
        assert!(doc.undo_memory().unwrap() <= 3 * CEL);
        check(&doc);
        // The state that is left is a whole one.
        while doc.can_undo() {
            doc.undo();
        }
        assert!(doc.sprite().layers().len() <= 2);
        doc.go_to_step(usize::MAX);
        assert!(*doc.sprite() == sprite);
        // The last step stays, however large it is.
        doc.set_undo_limit(Some(0));
        assert_eq!((doc.current_step(), doc.step_count()), (1, 1));
        doc.undo();
        doc.redo();
        assert!(*doc.sprite() == sprite);
        doc.set_undo_limit(None);
        assert_eq!(doc.undo_memory(), None);
        (0..50).for_each(|x| whole_cel(&mut doc, x));
        assert_eq!(doc.step_count(), 51);
    }

    #[test]
    fn a_smaller_limit_also_drops_what_was_undone() {
        let mut doc = document();
        (0..9).for_each(|x| {
            doc.add_layer();
            whole_cel(&mut doc, x);
        });
        doc.mark_saved();
        doc.go_to_step(9);
        let sprite = doc.sprite().clone();
        doc.set_undo_limit(Some(CEL));
        assert!(doc.undo_memory().unwrap() <= CEL && doc.step_count() < 18);
        assert!(*doc.sprite() == sprite && doc.saved_step().is_none() && doc.is_modified());
        check(&doc);
        doc.go_to_step(usize::MAX);
        assert!(doc.is_modified());
    }

    #[test]
    fn the_unsaved_mark_stays_right() {
        // Saved in the middle of what stays.
        let steps = |doc: &mut Document, from: i32| (from..from + 4).for_each(|x| whole_cel(doc, x));
        let size = {
            let mut doc = document();
            whole_cel(&mut doc, 0);
            doc.undo_memory().unwrap()
        };
        let mut doc = document();
        doc.set_undo_limit(Some(6 * size));
        steps(&mut doc, 0);
        doc.mark_saved();
        steps(&mut doc, 4);
        assert_eq!((doc.step_count(), doc.saved_step()), (6, Some(2)));
        doc.go_to_step(2);
        assert!(!doc.is_modified());
        doc.undo();
        assert!(doc.is_modified());
        doc.go_to_step(6);

        // The saved state itself is still there as the first one.
        (8..10).for_each(|x| whole_cel(&mut doc, x));
        assert_eq!(doc.saved_step(), Some(0));
        doc.go_to_step(0);
        assert!(!doc.is_modified() && !doc.can_undo());
        doc.go_to_step(6);
        whole_cel(&mut doc, 10);
        assert_eq!(doc.saved_step(), None);
        doc.go_to_step(0);
        assert!(doc.is_modified());

        // Going without a step that only selected something makes no difference.
        let mut doc = document();
        doc.select(Selection::rect(crate::Bounds { x: 0, y: 0, width: 2, height: 2 }));
        doc.commit();
        doc.set_undo_limit(Some(size));
        whole_cel(&mut doc, 0);
        assert_eq!((doc.step_count(), doc.saved_step()), (1, Some(0)));
        doc.undo();
        assert!(!doc.is_modified());
    }

    #[test]
    fn going_to_a_step_while_others_are_dropped() {
        let mut doc = document();
        doc.set_undo_limit(Some(CEL / 100));
        for x in 0..10 {
            doc.stamp(x, 0, 1, RED);
            doc.commit();
        }
        let steps = doc.step_count();
        // A stroke that is not finished pushes the oldest ones out.
        (0..64).for_each(|x| doc.stamp(x, 5, 1, RED));
        doc.go_to_step(steps - 1);
        // It still means the state without the last pixel, or the oldest one left.
        assert!(doc.active_cel().get(9, 0) == Some(crate::TRANSPARENT) || doc.current_step() == 0);
    }

    #[test]
    fn other_branches_go_before_what_led_here() {
        let mut doc = document();
        doc.keep_branches(true);
        // Two pixels, and from the first one on two branches with two each.
        whole_cel(&mut doc, 0);
        for branch in 0..3 {
            doc.go_to_step(1);
            (1..3).for_each(|x| {
                doc.rename_layer(0, &format!("{branch} {x}"));
                whole_cel(&mut doc, x + 4 * branch);
            });
        }
        assert_eq!(doc.step_count(), 13);
        check(&doc);
        // The second one was there last, apart from this one.
        doc.go_to_step(5);
        doc.go_to_step(9);
        doc.mark_saved();
        doc.go_to_step(13);
        let sprite = doc.sprite().clone();
        // Cels that several steps have count once.
        let all = doc.undo_memory().unwrap();
        assert!(all > 6 * CEL && all < 8 * CEL, "{all}");
        doc.set_undo_limit(Some(all - CEL));
        // The first branch gets shorter from its end on.
        let first = (0..=doc.step_count()).filter(|step| doc.steps.id_at(*step).is_some_and(|id| (2..6).contains(&id)));
        let left = first.count();
        assert!(left < 4 && doc.step_count() == 9 + left, "{left}");
        assert!(doc.saved_step().is_some() && *doc.sprite() == sprite);
        check(&doc);
        // The saved state goes together with its branch.
        doc.set_undo_limit(Some(3 * CEL));
        assert!(doc.saved_step().is_none() && doc.is_modified());
        assert_eq!((doc.step_count(), doc.current_step()), (5, 5));
        // Only then it is the turn of the present one.
        doc.set_undo_limit(Some(CEL));
        assert!(doc.step_count() < 5 && *doc.sprite() == sprite);
        check(&doc);
        while doc.can_undo() {
            doc.undo();
        }
        doc.go_to_step(usize::MAX);
        assert!(*doc.sprite() == sprite);
    }

    #[test]
    fn what_can_be_redone_goes_last() {
        let mut doc = document();
        doc.keep_branches(true);
        (0..3).for_each(|x| whole_cel(&mut doc, x));
        doc.go_to_step(1);
        doc.add_layer();
        whole_cel(&mut doc, 5);
        doc.go_to_step(1);
        // Now that is what Redo leads to, and the first two pixels are aside.
        let size = doc.undo_memory().unwrap();
        doc.set_undo_limit(Some(size - 1));
        assert_eq!(doc.steps().collect::<Vec<_>>(), ["Draw", "Draw", "New Layer", "Draw"]);
        doc.set_undo_limit(Some(0));
        assert_eq!((doc.step_count(), doc.current_step()), (1, 1));
        check(&doc);
    }
}
