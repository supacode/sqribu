//! The undo steps and which states of the sprite they lead to.
//!
//! Every step was made in one state and led to a new one, and that state goes by
//! the number of the step. So the states are a tree, in which each knows the one
//! it was made from. Usually there is just one way through it; there are more
//! once something new is done after undoing, if such steps are kept.
//!
//! A step holds the difference between its two states, for going the way that it
//! was not gone last. That only works from one of the two, so to get from one
//! state to any other, all steps back to where both came from are undone, and
//! those from there on are redone.

use std::{cmp::Reverse, collections::BinaryHeap};

use crate::document::Edit;

/// The number of a state. Later ones have higher numbers, so a state always has a
/// higher one than where it came from.
pub(crate) type StateId = u64;

/// One undo step.
pub(crate) struct Step {
    /// The state that it led to, and the one it was made in.
    pub(crate) id: StateId,
    pub(crate) from: StateId,
    /// Higher for those that were made or redone later.
    used: u64,
    pub(crate) name: &'static str,
    pub(crate) edit: Edit,
}

impl Step {
    /// Whether the sprite is the same without it.
    pub(crate) fn is_harmless(&self) -> bool {
        matches!(self.edit, Edit::Selection { .. })
    }
}

#[derive(Default)]
pub(crate) struct Steps {
    /// In the order they were made.
    all: Vec<Step>,
    /// The state before the oldest step, and the present one.
    start: StateId,
    now: StateId,
    /// Counts what was made or redone.
    clock: u64,
}

impl Steps {
    pub(crate) fn len(&self) -> usize {
        self.all.len()
    }

    pub(crate) fn iter(&self) -> std::slice::Iter<'_, Step> {
        self.all.iter()
    }

    pub(crate) fn iter_mut(&mut self) -> std::slice::IterMut<'_, Step> {
        self.all.iter_mut()
    }

    pub(crate) fn start(&self) -> StateId {
        self.start
    }

    pub(crate) fn now(&self) -> StateId {
        self.now
    }

    /// Where a state is in the list, which begins with the start. `None` if it is
    /// gone.
    pub(crate) fn index_of(&self, id: StateId) -> Option<usize> {
        if id == self.start {
            return Some(0);
        }
        self.all.binary_search_by_key(&id, |step| step.id).ok().map(|index| index + 1)
    }

    pub(crate) fn id_at(&self, index: usize) -> Option<StateId> {
        match index {
            0 => Some(self.start),
            _ => self.all.get(index - 1).map(|step| step.id),
        }
    }

    /// The step that led to a state. The start has none.
    pub(crate) fn step(&self, id: StateId) -> Option<&Step> {
        self.index_of(id)?.checked_sub(1).map(|index| &self.all[index])
    }

    pub(crate) fn edit_mut(&mut self, id: StateId) -> Option<&mut Edit> {
        self.index_of(id)?.checked_sub(1).map(|index| &mut self.all[index].edit)
    }

    /// The state that undoing leads to.
    pub(crate) fn before(&self) -> Option<StateId> {
        self.step(self.now).map(|step| step.from)
    }

    /// The state that redoing leads to: of those made from the present one, that
    /// which was there last.
    pub(crate) fn next(&self) -> Option<StateId> {
        let later = &self.all[self.index_of(self.now)?..];
        later.iter().filter(|step| step.from == self.now).max_by_key(|step| step.used).map(|step| step.id)
    }

    /// Adds a step from the present state, which leads to a new one.
    pub(crate) fn add(&mut self, name: &'static str, edit: Edit) -> &Step {
        self.clock += 1;
        self.all.push(Step { id: self.clock, from: self.now, used: self.clock, name, edit });
        self.now = self.clock;
        &self.all[self.all.len() - 1]
    }

    /// Notes that the step from the present state was undone.
    pub(crate) fn left(&mut self) {
        self.now = self.before().unwrap_or(self.now);
    }

    /// Notes that a step from the present state was redone.
    pub(crate) fn entered(&mut self, id: StateId) {
        if let Some(index) = self.index_of(id).and_then(|index| index.checked_sub(1)) {
            self.clock += 1;
            self.all[index].used = self.clock;
            self.now = id;
        }
    }

    /// The step that led to the present state.
    pub(crate) fn rename_last(&mut self, name: &'static str) {
        if let Some(step) = self.all.last_mut().filter(|step| step.id == self.now) {
            step.name = name;
        }
    }

    /// Takes the last step out, which has to be the one that led to the present
    /// state.
    pub(crate) fn take_last(&mut self) -> Option<Step> {
        let step = self.all.pop_if(|step| step.id == self.now)?;
        self.now = step.from;
        Some(step)
    }

    /// Takes out all steps that did not lead to the present state.
    pub(crate) fn take_undone(&mut self) -> Vec<Step> {
        // Usually there are none.
        if self.now == self.all.last().map_or(self.start, |step| step.id) && !self.has_branches() {
            return Vec::new();
        }
        let path = self.path();
        let mut index = 0;
        let undone = self.all.extract_if(.., |_| {
            index += 1;
            !path[index]
        });
        undone.collect()
    }

    /// Takes out the oldest step, if it led to the present state and there is
    /// another one after it. What it led to is the new start.
    pub(crate) fn take_first(&mut self) -> Option<Step> {
        let first = self.all.first()?;
        if self.now == self.start || self.now == first.id || self.has_branches() {
            return None;
        }
        let step = self.all.remove(0);
        self.start = step.id;
        Some(step)
    }

    /// Takes out a step that no other one follows.
    pub(crate) fn take_end(&mut self, id: StateId) -> Option<Step> {
        let index = self.index_of(id)?.checked_sub(1)?;
        let is_end = id != self.now && self.all[index..].iter().all(|step| step.from != id);
        is_end.then(|| self.all.remove(index))
    }

    /// Whether there is more than one way.
    pub(crate) fn has_branches(&self) -> bool {
        let mut last = self.start;
        self.all.iter().any(|step| std::mem::replace(&mut last, step.id) != step.from)
    }

    /// Where the state before each is in the list. The start has itself.
    pub(crate) fn origins(&self) -> Vec<usize> {
        let of = |step: &Step| self.index_of(step.from).unwrap_or(0);
        std::iter::once(0).chain(self.all.iter().map(of)).collect()
    }

    /// Whether each state in the list is on the way to the present one.
    fn path(&self) -> Vec<bool> {
        let mut path = vec![false; self.all.len() + 1];
        path[0] = true;
        let mut id = self.now;
        for (index, step) in self.all.iter().enumerate().rev() {
            if step.id == id {
                path[index + 1] = true;
                id = step.from;
            }
        }
        path
    }

    /// The same, or can be reached by redoing. This is all if there is just one
    /// way.
    pub(crate) fn way(&self, origins: &[usize]) -> Vec<bool> {
        let mut way = self.path();
        // Which step was used last, of those from each state.
        let mut next: Vec<Option<usize>> = vec![None; way.len()];
        for (index, step) in self.all.iter().enumerate() {
            let next = &mut next[origins[index + 1]];
            if next.is_none_or(|other| self.all[other - 1].used < step.used) {
                *next = Some(index + 1);
            }
        }
        let mut last = self.index_of(self.now).and_then(|now| next[now]);
        while let Some(index) = last {
            way[index] = true;
            last = next[index];
        }
        way
    }

    /// The steps that are not on the way, in the order in which they can go: from
    /// the ends of the branches on, with those that were not used for longest first.
    pub(crate) fn off_the_way(&self) -> Vec<StateId> {
        let origins = self.origins();
        let way = self.way(&origins);
        let mut following = vec![0; way.len()];
        origins.iter().skip(1).for_each(|from| following[*from] += 1);
        let entry = |index: usize| Reverse((self.all[index - 1].used, index));
        let ends = (1..way.len()).filter(|index| !way[*index] && following[*index] == 0);
        let mut ends: BinaryHeap<_> = ends.map(entry).collect();
        let mut order = Vec::new();
        while let Some(Reverse((_, index))) = ends.pop() {
            order.push(self.all[index - 1].id);
            let from = origins[index];
            following[from] -= 1;
            if !way[from] && following[from] == 0 {
                ends.push(entry(from));
            }
        }
        order
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn add(steps: &mut Steps) -> StateId {
        steps.add("", Edit::Selection { selection: None, floating: None }).id
    }

    /// 1 and 2 after the start, 3 and 4 after 1, 5 after the start, and there now.
    fn tree() -> Steps {
        let mut steps = Steps::default();
        add(&mut steps);
        add(&mut steps);
        steps.left();
        add(&mut steps);
        add(&mut steps);
        (0..3).for_each(|_| steps.left());
        add(&mut steps);
        steps
    }

    #[test]
    fn each_state_knows_where_it_came_from() {
        let mut steps = tree();
        assert!(steps.has_branches());
        let origins = steps.origins();
        assert_eq!(origins, [0, 0, 1, 1, 3, 0]);
        assert_eq!(steps.way(&origins), [true, false, false, false, false, true]);
        steps.left();
        assert_eq!((steps.now(), steps.before(), steps.next()), (0, None, Some(5)));
        steps.entered(1);
        // Of the two, this was there last.
        assert_eq!(steps.next(), Some(3));
        assert_eq!(steps.way(&origins), [true, true, false, true, true, false]);
        steps.entered(2);
        steps.left();
        assert_eq!(steps.next(), Some(2));
    }

    #[test]
    fn only_what_no_other_step_needs_can_go() {
        let mut steps = tree();
        assert_eq!(steps.off_the_way(), [2, 4, 3, 1]);
        assert!(steps.take_end(1).is_none() && steps.take_end(5).is_none() && steps.take_first().is_none());
        for id in steps.off_the_way() {
            assert!(steps.take_end(id).is_some());
        }
        assert!(!steps.has_branches() && steps.len() == 1 && steps.take_first().is_none());
        let after = add(&mut steps);
        assert_eq!(steps.take_first().map(|step| step.id), Some(5));
        assert_eq!((steps.index_of(5), steps.index_of(after), steps.index_of(0)), (Some(0), Some(1), None));

        let mut steps = tree();
        steps.left();
        steps.entered(1);
        assert_eq!(steps.take_undone().iter().map(|step| step.id).collect::<Vec<_>>(), [2, 3, 4, 5]);
        assert_eq!((steps.now(), steps.len()), (1, 1));
    }
}
