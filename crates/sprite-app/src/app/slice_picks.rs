//! Selecting several slices, and changing them together.

use std::collections::BTreeSet;

use eframe::egui::Modifiers;
use sprite_core::{Bounds, SliceKey};

use super::{App, slices::middle};

/// Slices that are selected besides the active one.
#[derive(Default)]
pub(super) struct MoreSlices {
    which: BTreeSet<usize>,
    /// How many slices there were. If that changes, others may be at these places.
    count: usize,
}

impl App {
    /// In order. The active one is always among them.
    pub fn selected_slices(&self) -> Vec<usize> {
        let count = self.project.doc.sprite().slices().len();
        let Some(active) = self.selected_slice() else {
            return Vec::new();
        };
        let more = &self.project.more_slices;
        let mut all = if more.count == count { more.which.clone() } else { BTreeSet::new() };
        all.insert(active);
        all.into_iter().collect()
    }

    /// Selects only these. The first one becomes the active one.
    pub(super) fn select_slices(&mut self, which: impl IntoIterator<Item = usize>) {
        let mut which = which.into_iter().peekable();
        self.project.slice = which.peek().copied();
        let count = self.project.doc.sprite().slices().len();
        self.project.more_slices = MoreSlices { which: which.collect(), count };
    }

    pub(super) fn select_all_slices(&mut self) {
        let active = self.selected_slice();
        self.select_slices(active.into_iter().chain(0..self.project.doc.sprite().slices().len()));
    }

    /// Selects a slice, or with Cmd, adds or removes it. With Shift, `range` tells
    /// whether that also goes for those between it and the active one.
    pub(super) fn click_slice(&mut self, index: usize, modifiers: Modifiers, range: bool) {
        // What comes next is a step of its own.
        self.project.doc.commit();
        let mut all = self.selected_slices();
        let active = self.selected_slice();
        if let Some(active) = active.filter(|_| modifiers.shift && range) {
            let between = active.min(index)..=active.max(index);
            self.select_slices([active].into_iter().chain(between));
        } else if !(modifiers.command || modifiers.shift) {
            self.select_slices([index]);
        } else if all.contains(&index) {
            all.retain(|other| *other != index);
            let first = active.filter(|active| *active != index);
            self.select_slices(first.into_iter().chain(all));
        } else {
            self.select_slices([index].into_iter().chain(all));
        }
    }

    /// Those with a position on the active frame, even if they are hidden there.
    pub(super) fn selected_slice_keys(&self) -> Vec<(usize, SliceKey)> {
        let (frame, slices) = (self.project.doc.active_frame(), self.project.doc.sprite().slices());
        let key = |index: usize| Some((index, *slices[index].key(frame)?));
        self.selected_slices().into_iter().filter_map(key).collect()
    }

    /// Does to all selected slices what turned `before` into `after`.
    pub(super) fn change_slices(&mut self, before: &SliceKey, after: &SliceKey) {
        if before != after {
            let keys = self.selected_slice_keys().into_iter();
            let keys: Vec<_> = keys.map(|(index, key)| (index, changed_like(before, after, key))).collect();
            self.project.doc.set_slice_keys(&keys);
        }
    }

    /// "Delete Slice" or "Delete 3 Slices".
    pub(super) fn slices_label(&self, one: &'static str, many: &'static str) -> String {
        match self.selected_slices().len() {
            0 | 1 => t!(one).to_owned(),
            count => t!(many, count = count),
        }
    }
}

/// Positions move by as much as in the example, sizes become the same. What was
/// not changed stays as it is.
fn changed_like(before: &SliceKey, after: &SliceKey, mut key: SliceKey) -> SliceKey {
    let follow = |value: &mut i32, before: i32, after: i32| {
        if before != after {
            *value = after;
        }
    };
    key.bounds.x += after.bounds.x - before.bounds.x;
    key.bounds.y += after.bounds.y - before.bounds.y;
    follow(&mut key.bounds.width, before.bounds.width, after.bounds.width);
    follow(&mut key.bounds.height, before.bounds.height, after.bounds.height);
    let Bounds { width, height, .. } = key.bounds;
    key.center = match (before.center, after.center, key.center) {
        (Some(before), Some(after), Some(mut center)) => {
            follow(&mut center.x, before.x, after.x);
            follow(&mut center.y, before.y, after.y);
            follow(&mut center.width, before.width, after.width);
            follow(&mut center.height, before.height, after.height);
            Some(center)
        }
        (None, Some(_), None) => Some(middle(key.bounds)),
        (Some(_), None, _) => None,
        (.., center) => center,
    };
    key.pivot = match (before.pivot, after.pivot, key.pivot) {
        (Some(before), Some(after), Some(mut pivot)) => {
            follow(&mut pivot.0, before.0, after.0);
            follow(&mut pivot.1, before.1, after.1);
            Some(pivot)
        }
        (None, Some(_), None) => Some((width / 2, height / 2)),
        (Some(_), None, _) => None,
        (.., pivot) => pivot,
    };
    key
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_what_was_changed_goes_to_the_others() {
        let key = |x: i32, width: i32| SliceKey {
            frame: 0,
            bounds: Bounds { x, y: 2, width, height: 8 },
            center: None,
            pivot: Some((x, 1)),
        };
        let (first, other) = (key(1, 6), key(20, 9));
        let mut after = first;
        (after.bounds.x, after.pivot) = (4, Some((1, 7)));
        let expected = SliceKey { bounds: Bounds { x: 23, ..other.bounds }, pivot: Some((20, 7)), ..other };
        assert_eq!(changed_like(&first, &after, other), expected);
        assert_eq!(changed_like(&first, &after, first), after);

        after = SliceKey { center: Some(middle(first.bounds)), pivot: None, ..first };
        after.bounds.width = 5;
        let expected = SliceKey {
            bounds: Bounds { width: 5, ..other.bounds },
            center: Some(Bounds { x: 1, y: 2, width: 3, height: 4 }),
            pivot: None,
            ..other
        };
        assert_eq!(changed_like(&first, &after, other), expected);
    }
}
