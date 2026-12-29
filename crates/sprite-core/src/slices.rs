//! Changing several slices together.

use crate::{Bounds, Document, SliceKey, UserData, document::{Merge, copy_name}};

impl Document {
    /// Changes where slices are, from their last keys up to the active frame on.
    pub fn set_slice_keys(&mut self, keys: &[(usize, SliceKey)]) {
        let (frame, slices) = (self.active_frame(), self.sprite().slices());
        let changes = |(index, key): &&(usize, SliceKey)| slices[*index].key(frame).is_some_and(|current| current != key);
        let changed: Vec<_> = keys.iter().filter(changes).copied().collect();
        if changed.is_empty() {
            return;
        }
        let merge = match keys {
            [(index, _)] => Merge::Slice(*index),
            _ => Merge::Slices,
        };
        self.named("Change Slice").edit(Some(merge), |state| {
            for (index, key) in changed {
                state.sprite.slices[index].set_key(frame, key);
            }
        });
    }

    /// Lets slices be somewhere else from the active frame on.
    pub fn add_slice_keys(&mut self, which: &[usize]) {
        let (frame, slices) = (self.active_frame(), self.sprite().slices());
        if which.iter().any(|index| slices[*index].key(frame).is_some_and(|key| key.frame != frame)) {
            self.named("Change Slice").edit(None, |state| which.iter().for_each(|index| state.sprite.slices[*index].add_key(frame)));
        }
    }

    /// Puts copies of slices next to them, or on top if there is no room. Together
    /// they look like the ones they are of. Returns their positions.
    pub fn duplicate_slices(&mut self, which: &[usize]) -> Vec<usize> {
        let (frame, sprite) = (self.active_frame(), self.sprite());
        let mut slices = sprite.slices.clone();
        let mut around: Option<Bounds> = None;
        for index in which {
            let mut copy = slices[*index].clone();
            copy.name = copy_name(&copy.name, |name| slices.iter().any(|slice| slice.name == name));
            let bounds = copy.key(frame).unwrap_or(&copy.keys[0]).bounds;
            around = Some(around.map_or(bounds, |around| around.union(bounds)));
            slices.push(copy);
        }
        let Some(Bounds { x, y, width, height }) = around else {
            return Vec::new();
        };
        let offset = if x + 2 * width <= sprite.width as i32 {
            (width, 0)
        } else if y + 2 * height <= sprite.height as i32 {
            (0, height)
        } else {
            (0, 0)
        };
        let copies = sprite.slices.len()..slices.len();
        for key in slices[copies.clone()].iter_mut().flat_map(|slice| &mut slice.keys) {
            key.bounds.x += offset.0;
            key.bounds.y += offset.1;
        }
        self.named("Duplicate Slice").edit(None, |state| state.sprite.slices = slices);
        copies.collect()
    }

    pub fn remove_slices(&mut self, which: &[usize]) {
        if !which.is_empty() {
            self.named("Delete Slice").edit(None, |state| {
                let mut index = 0;
                state.sprite.slices.retain(|_| {
                    index += 1;
                    !which.contains(&(index - 1))
                });
            });
        }
    }

    /// Changes the color, text and properties of slices the way that `before` was
    /// changed to `after`. What is the same in both stays as it is on each.
    pub fn change_slice_user_data(&mut self, which: &[usize], before: &UserData, after: &UserData) {
        let mut slices = self.sprite().slices.clone();
        for index in which {
            let mut data = slices[*index].user_data();
            data.follow(before, after);
            slices[*index].set_user_data(data);
        }
        if slices != self.sprite().slices {
            self.named("Slice Properties").edit(None, |state| state.sprite.slices = slices);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bounds(doc: &Document, frame: usize) -> Vec<Bounds> {
        doc.sprite().slices().iter().map(|slice| slice.key(frame).unwrap().bounds).collect()
    }

    fn names(doc: &Document) -> Vec<&str> {
        doc.sprite().slices().iter().map(|slice| slice.name.as_str()).collect()
    }

    /// Two slices next to each other, and a third.
    fn sample() -> Document {
        let mut doc = Document::new(16, 16);
        for (from, to) in [((0, 0), (3, 3)), ((4, 0), (7, 7)), ((9, 9), (9, 9))] {
            doc.add_slice(Bounds::around(from, to));
        }
        doc.commit();
        doc
    }

    #[test]
    fn several_slices_change_in_one_step() {
        let mut doc = sample();
        doc.add_frame(true);
        let before = doc.sprite().clone();
        doc.add_slice_keys(&[0, 1]);
        doc.add_slice_keys(&[0, 1]);
        for x in [1, 2] {
            let key = |index: usize| {
                let key = *before.slices()[index].key(1).unwrap();
                (index, SliceKey { bounds: Bounds { x: key.bounds.x + x, ..key.bounds }, ..key })
            };
            doc.set_slice_keys(&[key(0), key(1)]);
        }
        doc.commit();
        assert_eq!(bounds(&doc, 0), before.slices().iter().map(|slice| slice.keys()[0].bounds).collect::<Vec<_>>());
        assert_eq!(bounds(&doc, 1).iter().map(|bounds| bounds.x).collect::<Vec<_>>(), [2, 6, 9]);
        doc.undo();
        assert_eq!(bounds(&doc, 1), bounds(&doc, 0));
        doc.undo();
        assert_eq!(doc.sprite(), &before);
    }

    #[test]
    fn copies_of_several_slices_stay_together() {
        let mut doc = sample();
        let before = doc.sprite().clone();
        assert_eq!(doc.duplicate_slices(&[0, 1]), [3, 4]);
        assert_eq!(names(&doc)[3..], ["Slice 1 copy", "Slice 2 copy"]);
        assert_eq!(bounds(&doc, 0)[3..], [Bounds::around((8, 0), (11, 3)), Bounds::around((12, 0), (15, 7))]);
        doc.undo();
        assert_eq!(doc.sprite(), &before);
        doc.remove_slices(&[2, 0]);
        assert_eq!(names(&doc), ["Slice 2"]);
        doc.undo();
        assert_eq!(doc.sprite(), &before);
    }

    #[test]
    fn only_what_was_changed_goes_to_all_slices() {
        let mut doc = sample();
        let first = doc.sprite().slices()[0].user_data();
        doc.change_slice_user_data(&[0, 1, 2], &first, &UserData { text: "door".into(), ..first.clone() });
        let slices = doc.sprite().slices();
        assert!(slices.iter().all(|slice| slice.text == "door"));
        assert_ne!(slices[0].color, slices[1].color);
        doc.undo();
        assert!(doc.sprite().slices().iter().all(|slice| slice.text.is_empty()));
    }
}
