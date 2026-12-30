//! Making one undo step of several edits, whatever they are.

use std::{
    collections::HashSet,
    sync::{Mutex, PoisonError},
};

use crate::{Document, document::Edit, steps::StateId};

/// How many names of steps there can be that are not the app's own.
const MAX_NAMES: usize = 1000;
const MAX_NAME: usize = 100;

/// The name for an undo step that comes from outside of the app, such as from a
/// script. Every one of them stays in memory, but only once.
pub fn step_name(name: &str) -> &'static str {
    static NAMES: Mutex<Option<HashSet<&'static str>>> = Mutex::new(None);
    let name: String = name.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(MAX_NAME).collect();
    if name.is_empty() {
        return t!("core.grouping.script");
    }
    let mut names = NAMES.lock().unwrap_or_else(PoisonError::into_inner);
    let names = names.get_or_insert_default();
    if let Some(known) = names.get(name.as_str()) {
        return known;
    }
    if names.len() >= MAX_NAMES {
        return t!("core.grouping.script");
    }
    let name: &'static str = Box::leak(name.into_boxed_str());
    names.insert(name);
    name
}

/// Where edits that belong together have started, see [`Document::start_group`].
#[derive(Debug)]
pub struct StepGroup(StateId);

impl Document {
    /// Everything from now on until [`Self::end_group`] or [`Self::cancel_group`]
    /// belongs together.
    pub fn start_group(&mut self) -> StepGroup {
        self.commit();
        self.groups += 1;
        StepGroup(self.steps.now())
    }

    /// Makes one undo step of what was done since. If more than that was undone
    /// meanwhile, all steps stay as they are.
    pub fn end_group(&mut self, group: StepGroup, name: &'static str) {
        self.commit();
        self.groups = self.groups.saturating_sub(1);
        let Some(count) = self.steps_since(&group).filter(|count| *count > 0) else {
            return;
        };
        if count == 1 {
            self.steps.rename_last(name);
            return;
        }
        let was_saved = !self.is_modified();
        let after = self.state.clone();
        let harmless = self.take_back_steps(count);
        let before = std::mem::replace(&mut self.state, after);
        let edit = if harmless {
            Edit::Selection { selection: before.selection, floating: before.floating }
        } else {
            Edit::Structure(Box::new(before))
        };
        self.name = Some(name);
        self.push(edit, name);
        if was_saved {
            self.saved = Some(self.steps.now());
        }
        self.revision += 1;
        self.everything_changed();
        self.drop_old_steps();
    }

    /// Goes back to how everything was at the start, as if nothing had been done.
    pub fn cancel_group(&mut self, group: StepGroup) {
        self.commit();
        self.groups = self.groups.saturating_sub(1);
        if let Some(count) = self.steps_since(&group) {
            self.take_back_steps(count);
        }
    }

    /// How many steps were done since, if they are the last ones.
    fn steps_since(&self, group: &StepGroup) -> Option<usize> {
        let mut id = self.steps.now();
        for (count, step) in self.steps.iter().rev().enumerate() {
            if id == group.0 {
                return Some(count);
            }
            if step.id != id {
                return None;
            }
            id = step.from;
        }
        (id == group.0).then_some(self.steps.len())
    }

    /// Whether they made no difference to the sprite.
    fn take_back_steps(&mut self, count: usize) -> bool {
        let mut harmless = true;
        for _ in 0..count {
            let Some(step) = self.steps.take_last() else { break };
            harmless &= step.is_harmless();
            self.forget(&step);
            self.apply_edit(step.edit, true);
        }
        harmless
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Bounds, Selection};

    const RED: crate::Color = [255, 0, 0, 255];

    fn names(doc: &Document) -> Vec<&'static str> {
        doc.steps().collect()
    }

    #[test]
    fn a_group_is_one_step() {
        let mut doc = Document::new(8, 8);
        doc.add_layer();
        let before = doc.sprite().clone();
        let count = names(&doc).len();
        let group = doc.start_group();
        doc.stamp(1, 1, 1, RED);
        doc.add_frame(true);
        doc.add_layer();
        doc.end_group(group, step_name(" Make  a\nscene "));
        assert_eq!(names(&doc).len(), count + 1);
        assert_eq!(names(&doc).last(), Some(&"Make a scene"));
        let after = doc.sprite().clone();
        doc.undo();
        assert_eq!(doc.sprite().layers(), before.layers());
        assert_eq!(doc.sprite().frames().len(), 1);
        doc.redo();
        assert_eq!(doc.sprite().layers(), after.layers());
    }

    #[test]
    fn groups_can_be_in_others_and_be_cancelled() {
        let mut doc = Document::new(8, 8);
        doc.mark_saved();
        let outer = doc.start_group();
        doc.stamp(1, 1, 1, RED);
        let inner = doc.start_group();
        doc.add_layer();
        doc.add_layer();
        doc.end_group(inner, "Inner");
        let failed = doc.start_group();
        doc.add_frame(false);
        doc.stamp(5, 5, 1, RED);
        doc.cancel_group(failed);
        assert_eq!((doc.sprite().layers().len(), doc.sprite().frames().len()), (3, 1));
        doc.end_group(outer, "Outer");
        assert_eq!(names(&doc).iter().filter(|name| **name == "Outer").count(), 1);
        assert!(!names(&doc).contains(&"Inner") && doc.is_modified());
        doc.undo();
        assert!(!doc.is_modified() && !doc.can_undo());
    }

    #[test]
    fn groups_without_edits_and_of_selections_change_nothing() {
        let mut doc = Document::new(8, 8);
        doc.mark_saved();
        let group = doc.start_group();
        doc.end_group(group, "Nothing");
        assert!(!doc.can_undo());
        let group = doc.start_group();
        doc.select(Selection::rect(Bounds::around((0, 0), (2, 2))));
        doc.commit();
        doc.select(Selection::rect(Bounds::around((1, 1), (4, 4))));
        doc.end_group(group, "Select");
        assert!(doc.can_undo() && !doc.is_modified());
        doc.undo();
        assert!(doc.selection().is_none());
    }

    #[test]
    fn undoing_past_the_start_leaves_the_steps_alone() {
        let mut doc = Document::new(8, 8);
        doc.add_layer();
        doc.add_layer();
        let group = doc.start_group();
        doc.undo();
        doc.add_frame(false);
        doc.end_group(group, "Group");
        assert!(!names(&doc).contains(&"Group"));
        doc.undo();
        assert_eq!(doc.sprite().layers().len(), 2);
    }

    #[test]
    fn what_was_saved_in_a_group_still_counts_as_saved() {
        let mut doc = Document::new(8, 8);
        let group = doc.start_group();
        doc.add_layer();
        doc.add_layer();
        doc.mark_saved();
        doc.end_group(group, "Group");
        assert!(!doc.is_modified());
        doc.undo();
        assert!(doc.is_modified());
    }

    #[test]
    fn names_are_only_kept_once() {
        assert!(std::ptr::eq(step_name("Shine"), step_name(" Shine ")));
        assert_eq!(step_name("\n"), "Script");
    }
}
