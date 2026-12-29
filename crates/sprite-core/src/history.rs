//! The undo steps by name, and going to any of them.

use crate::{Document, document::Merge};

/// What an undo step is called if nothing says more about it.
pub(crate) fn plain_name(merge: Option<Merge>) -> &'static str {
    match merge {
        Some(Merge::Tiles) => "Draw",
        Some(Merge::Float) => "Move",
        Some(Merge::Select) => "Select",
        _ => "Change",
    }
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

    /// The names of the undo steps from the oldest on, with those that were
    /// undone at the end.
    pub fn steps(&self) -> impl ExactSizeIterator<Item = &'static str> + use<'_> {
        (0..self.step_count()).map(|index| self.step_at(index))
    }

    pub fn step_count(&self) -> usize {
        self.undo.len() + self.redo.len()
    }

    fn step_at(&self, index: usize) -> &'static str {
        let undone = || &self.redo[self.step_count() - 1 - index];
        self.undo.get(index).unwrap_or_else(undone).name
    }

    /// How many of the steps are not undone.
    pub fn current_step(&self) -> usize {
        self.undo.len()
    }

    /// How many of them led to what the file holds, if that can be reached.
    pub fn saved_step(&self) -> Option<usize> {
        self.saved_at
    }

    /// Undoes or redoes until `count` steps are left.
    pub fn go_to_step(&mut self, count: usize) {
        let dropped = self.dropped;
        self.commit();
        // Finishing a stroke may leave no room for the oldest ones.
        let count = count.saturating_sub(self.dropped - dropped).min(self.step_count());
        while self.undo.len() > count {
            self.undo();
        }
        while self.undo.len() < count {
            self.redo();
        }
    }

    /// Another number whenever the sprite may have changed. Selecting does not
    /// count.
    pub fn revision(&self) -> u64 {
        self.revision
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
    }
}
