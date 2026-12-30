//! The undo steps by name, and going to any of them.

use crate::{Document, document::Merge, steps::StateId};

/// What an undo step is called if nothing says more about it.
pub(crate) fn plain_name(merge: Option<Merge>) -> &'static str {
    match merge {
        Some(Merge::Tiles) => t!("core.history.draw"),
        Some(Merge::Float) => t!("core.history.move"),
        Some(Merge::Select) => t!("core.history.select"),
        _ => t!("core.history.change"),
    }
}

/// How the states in the list of undo steps belong together. The first one is the
/// start.
pub struct Branches {
    /// Which state each was made from. The start has itself.
    pub origins: Vec<usize>,
    /// Whether undoing or redoing from the present state leads to it.
    pub way: Vec<bool>,
}

impl Document {
    /// Names the undo step that the next edit makes.
    pub(crate) fn named(&mut self, name: &'static str) -> &mut Self {
        self.name = Some(name);
        self
    }

    /// The same if there is no name for everything that is done now.
    pub(crate) fn or_named(&mut self, name: &'static str) -> &mut Self {
        if self.name.is_none() && self.usual_name.is_empty() {
            self.name = Some(name);
        }
        self
    }

    /// The name of all undo steps from now on that do not have one of their own,
    /// such as that of the tool. Empty for none.
    pub fn set_step_name(&mut self, name: &'static str) {
        self.usual_name = name;
    }

    /// Whether steps that were undone stay when something new is done, so that there
    /// are several ways on from there. Those that are there when this is turned off
    /// stay until then.
    pub fn keep_branches(&mut self, keep: bool) {
        self.branching = keep;
    }

    /// The names of the undo steps in the order they were made. Unless there are
    /// branches, those that were undone are at the end.
    pub fn steps(&self) -> impl ExactSizeIterator<Item = &'static str> + use<'_> {
        self.steps.iter().map(|step| step.name)
    }

    pub fn step_count(&self) -> usize {
        self.steps.len()
    }

    /// `None` if there is just one way.
    pub fn branches(&self) -> Option<Branches> {
        self.steps.has_branches().then(|| {
            let origins = self.steps.origins();
            Branches { way: self.steps.way(&origins), origins }
        })
    }

    /// Which of the steps led to the present state, counted from 1, or 0 for the
    /// start. Without branches, this is how many are not undone.
    pub fn current_step(&self) -> usize {
        self.steps.index_of(self.steps.now()).unwrap_or(0)
    }

    /// Which of them led to what the file holds, if that can be reached.
    pub fn saved_step(&self) -> Option<usize> {
        self.steps.index_of(self.saved?)
    }

    /// Goes to where a step led, or to the start for 0.
    pub fn go_to_step(&mut self, step: usize) {
        let target = self.steps.id_at(step);
        self.commit();
        self.travels += 1;
        // Finishing a stroke may have removed some steps, the oldest or undone ones.
        let target = match target {
            Some(id) if self.steps.index_of(id).is_some() => id,
            Some(id) if id < self.steps.start() => self.steps.start(),
            Some(_) if self.branching => return,
            _ => self.steps.id_at(self.steps.len()).unwrap_or(self.steps.start()),
        };
        // The later one of two different states can't be where the other came
        // from. So going back from that leads to where both did.
        let mut way_on = Vec::new();
        let mut id = target;
        while id != self.steps.now() {
            if self.steps.now() > id {
                self.step_back();
            } else {
                way_on.push(id);
                id = self.origin(id);
            }
        }
        way_on.into_iter().rev().for_each(|id| self.step_on(id));
    }

    /// The state that another one was made from.
    fn origin(&self, id: StateId) -> StateId {
        self.steps.step(id).map_or(self.steps.start(), |step| step.from)
    }

    /// Whether only selecting makes a difference between two states.
    pub(crate) fn is_same(&self, mut one: StateId, mut other: StateId) -> bool {
        while one != other {
            // As when going there, back from the later one.
            let later = if one > other { &mut one } else { &mut other };
            match self.steps.step(*later) {
                Some(step) if step.is_harmless() => *later = step.from,
                _ => return false,
            }
        }
        true
    }

    /// Lets go of all steps that did not lead to the present state.
    pub(crate) fn drop_undone(&mut self) {
        let same = !self.is_modified();
        let undone = self.steps.take_undone();
        undone.iter().for_each(|step| self.forget(step));
        if self.saved.is_some_and(|saved| self.steps.index_of(saved).is_none()) {
            // The way there is lost, unless this is the same.
            self.saved = same.then_some(self.steps.now());
        }
    }

    /// Another number whenever the sprite may have changed. Selecting does not
    /// count.
    pub fn revision(&self) -> u64 {
        self.revision
    }

    /// Another number whenever steps were undone or done again, rather than added.
    pub fn travels(&self) -> u64 {
        self.travels
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Color, Selection};

    const RED: Color = [255, 0, 0, 255];

    fn names(doc: &Document) -> Vec<&'static str> {
        doc.steps().collect()
    }

    /// With a drawn pixel, a layer, a selection and another pixel.
    fn drawing() -> Document {
        let mut doc = Document::new(8, 8);
        doc.set_step_name("Pencil");
        doc.stamp(0, 0, 1, RED);
        doc.add_layer();
        doc.set_step_name("");
        doc.select(doc.rectangle((0, 0), (3, 3)));
        doc.stamp(1, 1, 1, RED);
        doc.commit();
        doc
    }

    #[test]
    fn steps_have_names() {
        let mut doc = drawing();
        assert_eq!(names(&doc), ["Pencil", "New Layer", "Select", "Draw"]);
        doc.undo();
        doc.undo();
        assert_eq!(names(&doc), ["Pencil", "New Layer", "Select", "Draw"]);
        assert_eq!(doc.current_step(), 2);
        doc.fill_selection(RED);
        // There is no selection, so nothing happened.
        assert_eq!(doc.step_count(), 4);
        // The name of what did not happen is not for the next step.
        doc.stamp(3, 3, 1, RED);
        doc.commit();
        assert_eq!(names(&doc), ["Pencil", "New Layer", "Draw"]);
    }

    #[test]
    fn what_there_was_before_an_edit_that_goes_on() {
        let mut doc = Document::new(8, 8);
        doc.stamp(0, 0, 1, RED);
        // There is nothing unsaved before it.
        assert!(doc.is_unsettled() && doc.settled_sprite().is_none());
        doc.commit();
        let drawn = doc.sprite().clone();
        assert!(!doc.is_unsettled() && doc.settled_sprite() == Some(drawn.clone()));
        // In the middle of a stroke, of moving pixels and of dragging a slider.
        doc.stamp(0, 0, 3, [0, 0, 255, 255]);
        assert!(doc.is_unsettled() && *doc.sprite() != drawn);
        assert!(doc.settled_sprite() == Some(drawn));
        doc.commit();
        let sprite = doc.sprite().clone();
        doc.select(doc.rectangle((0, 0), (1, 1)));
        doc.commit();
        doc.move_selected((3, 3));
        assert!(doc.is_unsettled() && *doc.sprite() != sprite);
        assert!(doc.settled_sprite() == Some(sprite));
        doc.commit();
        let sprite = doc.sprite().clone();
        doc.set_layer_opacity(0, 90);
        doc.set_layer_opacity(0, 80);
        assert!(doc.settled_sprite() == Some(sprite));
        // Looking did not end it.
        doc.set_layer_opacity(0, 70);
        doc.commit();
        doc.undo();
        assert_eq!(doc.sprite().layers()[0].opacity, 255);
    }

    #[test]
    fn a_stroke_before_another_edit_keeps_its_name() {
        let mut doc = Document::new(8, 8);
        doc.set_step_name("Pencil");
        doc.stamp(0, 0, 1, RED);
        doc.rename_layer(0, "Sky");
        doc.set_layer_opacity(0, 90);
        doc.set_layer_opacity(0, 80);
        assert_eq!(names(&doc), ["Pencil", "Rename Layer", "Layer Opacity"]);
    }

    #[test]
    fn drawing_on_tiles_is_named_after_the_tool() {
        let mut doc = Document::new(8, 8);
        doc.add_tilemap(None, 4, 4);
        doc.set_step_name("Pencil");
        doc.stamp(0, 0, 1, RED);
        doc.commit();
        doc.select(Selection::rect(doc.sprite().whole()));
        doc.fill_selection(RED);
        assert_eq!(names(&doc), ["New Tilemap", "Pencil", "Pencil", "Fill Selection"]);
    }

    #[test]
    fn going_to_any_step() {
        let mut doc = drawing();
        let last = doc.sprite().clone();
        doc.mark_saved();
        doc.go_to_step(0);
        assert!(doc.sprite() == Document::new(8, 8).sprite() && doc.selection().is_none());
        assert_eq!((doc.current_step(), doc.saved_step()), (0, Some(4)));
        assert!(doc.is_modified());
        doc.go_to_step(2);
        assert_eq!((doc.sprite().layers().len(), doc.current_step()), (2, 2));
        doc.go_to_step(99);
        assert!(doc.sprite() == &last && !doc.is_modified() && doc.selection().is_some());
    }

    #[test]
    fn revisions_are_for_the_sprite() {
        let mut doc = Document::new(8, 8);
        let mut known = doc.revision();
        let mut changed = |doc: &Document| std::mem::replace(&mut known, doc.revision()) != doc.revision();
        doc.select_all();
        doc.undo();
        assert!(!changed(&doc));
        doc.stamp(0, 0, 1, RED);
        doc.commit();
        assert!(changed(&doc));
        doc.commit();
        assert!(!changed(&doc));
        doc.set_layer_opacity(0, 9);
        assert!(changed(&doc));
        doc.set_layer_opacity(0, 8);
        assert!(changed(&doc));
        doc.undo();
        assert!(changed(&doc));
        doc.redo();
        assert!(changed(&doc));

        let travels = doc.travels();
        doc.set_layer_opacity(0, 7);
        assert_eq!(doc.travels(), travels);
        doc.undo();
        doc.go_to_step(0);
        assert_eq!(doc.travels(), travels + 2);
    }

    /// Two ways on after the first pixel: a second one, or a layer.
    fn branched() -> Document {
        let mut doc = Document::new(8, 8);
        doc.keep_branches(true);
        doc.set_step_name("Pencil");
        for x in 0..2 {
            doc.stamp(x, 0, 1, RED);
            doc.commit();
        }
        doc.undo();
        doc.add_layer();
        doc
    }

    #[test]
    fn steps_that_were_undone_can_stay() {
        let mut doc = branched();
        let layers = doc.sprite().clone();
        assert_eq!(names(&doc), ["Pencil", "Pencil", "New Layer"]);
        assert_eq!((doc.current_step(), doc.can_redo()), (3, false));
        let branches = doc.branches().unwrap();
        assert_eq!((branches.origins, branches.way), (vec![0, 0, 1, 1], vec![true, true, false, true]));
        assert!(drawing().branches().is_none());
        doc.go_to_step(2);
        assert!(doc.sprite().layers().len() == 1 && doc.active_cel().get(1, 0) == Some(RED));
        // Redo goes where it was last.
        doc.undo();
        doc.redo();
        assert_eq!(doc.current_step(), 2);
        doc.go_to_step(3);
        assert!(*doc.sprite() == layers);
        doc.undo();
        doc.redo();
        assert_eq!(doc.current_step(), 3);
        // An edit that is taken back leaves everything as it was.
        doc.go_to_step(1);
        let next = doc.steps.next();
        doc.select(doc.rectangle((0, 0), (3, 3)));
        assert!(doc.step_count() == 4 && !doc.can_redo());
        doc.cancel_move();
        assert!(doc.step_count() == 3 && doc.steps.next() == next);
        // Going on from a stroke that was not finished keeps that too.
        doc.stamp(5, 5, 1, RED);
        doc.go_to_step(2);
        assert_eq!((doc.current_step(), doc.step_count()), (2, 4));
        doc.go_to_step(4);
        assert!(doc.active_cel().get(5, 5) == Some(RED));
    }

    #[test]
    fn branches_stay_until_the_next_edit_after_turning_them_off() {
        let mut doc = branched();
        doc.keep_branches(false);
        doc.go_to_step(2);
        assert_eq!((doc.current_step(), doc.step_count()), (2, 3));
        doc.go_to_step(3);
        doc.stamp(4, 4, 1, RED);
        doc.commit();
        assert_eq!(names(&doc), ["Pencil", "New Layer", "Pencil"]);
        assert!(!doc.steps.has_branches() && doc.current_step() == 3);
    }

    #[test]
    fn the_saved_state_can_be_on_another_branch() {
        let mut doc = branched();
        doc.go_to_step(2);
        doc.mark_saved();
        doc.go_to_step(3);
        assert!(doc.is_modified() && doc.saved_step() == Some(2));
        // What is being drawn is unsaved, and so is what there was before.
        doc.stamp(4, 4, 1, RED);
        assert!(doc.settled_sprite().is_some());
        doc.cancel_stroke();
        doc.go_to_step(2);
        assert!(!doc.is_modified());
        doc.set_layer_opacity(0, 9);
        assert!(doc.is_unsettled() && doc.settled_sprite().is_none());
        doc.undo();
        // Only selecting something else on two branches makes no difference.
        doc.select_all();
        doc.undo();
        doc.select(doc.rectangle((0, 0), (3, 3)));
        doc.mark_saved();
        doc.go_to_step(doc.current_step() - 1);
        assert!(!doc.is_modified() && doc.selection().unwrap().bounds().width == 8);
        // Nor does it if that is what goes.
        doc.keep_branches(false);
        doc.undo();
        doc.select(doc.rectangle((0, 0), (1, 1)));
        doc.commit();
        assert!(!doc.is_modified() && doc.saved_step() == Some(2));
        doc.go_to_step(0);
        doc.add_layer();
        assert!(doc.is_modified() && doc.saved_step().is_none());

        // Loading the file again is a branch like any other.
        let mut doc = branched();
        doc.undo();
        doc.replace_sprite(crate::Sprite::new(3, 3));
        assert!(!doc.is_modified() && doc.saved_step() == Some(4));
        doc.go_to_step(3);
        assert!(doc.is_modified() && doc.sprite().layers().len() == 2);
        doc.mark_unsaved();
        assert_eq!(doc.saved_step(), None);
    }

    /// Numbers that are the same every time.
    struct Dice(u64);

    impl Dice {
        fn roll(&mut self, sides: usize) -> usize {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            (self.0 >> 20) as usize % sides
        }
    }

    /// What a state has to look like when it is there again.
    #[derive(Clone, PartialEq)]
    struct Copy {
        sprite: crate::Sprite,
        selection: Option<Selection>,
    }

    impl Copy {
        fn of(doc: &Document) -> Self {
            Self { sprite: doc.sprite().clone(), selection: doc.selection().map(|selection| (**selection).clone()) }
        }
    }

    /// One edit of some kind, which may turn out to do nothing.
    fn any_edit(doc: &mut Document, dice: &mut Dice) {
        let (x, y) = (dice.roll(16) as i32, dice.roll(16) as i32);
        let color = [dice.roll(256) as u8, dice.roll(256) as u8, 0, 255];
        match dice.roll(12) {
            0..4 => {
                doc.stamp(x, y, 1, color);
                doc.stamp(x + 1, y, 1, color);
            }
            4 => doc.select(doc.rectangle((x, y), (x + 4, y + 4))),
            5 => doc.select(None),
            6 => {
                doc.move_selected((x, y));
                doc.move_selected((y, x));
            }
            7 => doc.add_layer(),
            8 => {
                doc.remove_layers(&[doc.active_layer()]);
            }
            9 => {
                doc.set_layer_opacity(0, color[0]);
                doc.set_layer_opacity(0, color[1]);
            }
            10 => doc.add_frame(true),
            _ => doc.rename_layer(0, if color[0] > 99 { "Sky" } else { "Sea" }),
        }
    }

    /// Does many things in any order and compares each state with a copy of what
    /// was there the first time.
    fn wander(seed: u64, branching: bool, limit: Option<usize>) {
        let mut dice = Dice(seed);
        let mut doc = Document::new(16, 16);
        doc.keep_branches(branching);
        doc.set_undo_limit(limit);
        // By the number of the state, with that of the one before it.
        let mut copies = std::collections::HashMap::from([(0, (Copy::of(&doc), 0))]);
        // Without branches: what undo and redo have to go through.
        let (mut path, mut undone) = (vec![0], Vec::new());
        let mut saved = Some(Copy::of(&doc));
        for _ in 0..400 {
            let now = doc.steps.now();
            let choice = dice.roll(20);
            match choice {
                0..9 => {
                    any_edit(&mut doc, &mut dice);
                    if dice.roll(6) == 0 {
                        doc.cancel_stroke();
                        doc.cancel_move();
                    }
                    let unsettled = doc.is_unsettled();
                    let before = doc.settled_sprite();
                    if unsettled && let Some(before) = before {
                        assert!(before == copies[&now].0.sprite);
                    }
                    doc.commit();
                }
                9..13 => {
                    let way_back = doc.can_undo().then(|| copies[&now].1);
                    doc.undo();
                    assert_eq!(doc.steps.now(), way_back.unwrap_or(now));
                }
                13..16 => {
                    let could = doc.can_redo();
                    doc.redo();
                    assert!(if could { copies[&doc.steps.now()].1 == now } else { doc.steps.now() == now });
                }
                16..18 => {
                    let step = dice.roll(doc.step_count() + 1);
                    doc.go_to_step(step);
                    assert_eq!(doc.current_step(), step);
                }
                18 => {
                    doc.mark_saved();
                    saved = Some(Copy::of(&doc));
                }
                _ if dice.roll(4) == 0 => {
                    doc.mark_unsaved();
                    saved = None;
                }
                _ => {}
            }
            let new = doc.steps.now();
            if let Some((copy, _)) = copies.get(&new) {
                assert!(*copy == Copy::of(&doc), "state {new} of {seed}");
            } else {
                copies.insert(new, (Copy::of(&doc), now));
                let fits = |limit| doc.undo_memory().is_some_and(|size| size <= limit);
                assert!(limit.is_none_or(fits) || doc.step_count() == 1);
            }
            if !doc.is_modified() {
                assert!(saved.as_ref().is_some_and(|saved| saved.sprite == *doc.sprite()));
            }
            if doc.saved_step() == Some(doc.current_step()) {
                assert!(!doc.is_modified());
            }
            if limit.is_some() {
                doc.check_accounts();
            }
            if !branching && limit.is_none() {
                // An edit that was taken back has only taken away what was undone.
                if choice < 9 && new == now && !doc.can_redo() {
                    undone.clear();
                }
                // The two stacks that undo and redo usually are.
                if let Some(at) = path.iter().position(|id| *id == new) {
                    undone.extend(path.drain(at + 1..).rev());
                } else if let Some(at) = undone.iter().position(|id| *id == new) {
                    path.extend(undone.drain(at..).rev());
                } else {
                    undone.clear();
                    path.push(new);
                }
                let all: Vec<_> = path.iter().chain(undone.iter().rev()).copied().collect();
                assert_eq!((0..=doc.step_count()).map(|step| doc.steps.id_at(step).unwrap()).collect::<Vec<_>>(), all);
                assert_eq!((doc.current_step(), doc.can_redo()), (path.len() - 1, !undone.is_empty()));
            }
        }
        // Every state that is left can be reached from every other one.
        for _ in 0..200 {
            doc.go_to_step(dice.roll(doc.step_count() + 1));
            assert!(copies[&doc.steps.now()].0 == Copy::of(&doc));
        }
        if limit.is_some() {
            assert!(doc.step_count() + 1 < copies.len());
        } else if branching {
            assert!(doc.steps.has_branches() && doc.step_count() + 1 == copies.len());
        }
    }

    #[test]
    fn states_are_the_same_whenever_they_are_there_again() {
        for seed in 1..=12 {
            for branching in [true, false] {
                wander(seed, branching, None);
                wander(seed, branching, Some(20_000));
            }
        }
    }
}
