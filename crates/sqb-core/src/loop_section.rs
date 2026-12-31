//! Frames that loop for now, without a tag for them. The sprite does not have
//! that, so it is no change to it and is not saved.

use crate::{Document, document::State};

impl State {
    /// Follows its frames when others are added, like a tag.
    pub(crate) fn loop_makes_room(&mut self, before: usize, count: usize) {
        if let Some((from, to)) = &mut self.looped {
            *from += if *from >= before { count } else { 0 };
            *to += if *to + 1 >= before { count } else { 0 };
        }
    }

    pub(crate) fn loop_loses(&mut self, frame: usize) {
        if let Some((from, to)) = &mut self.looped {
            *from -= usize::from(*from > frame);
            *to = to.saturating_sub(usize::from(*to >= frame));
        }
        self.looped = self.looped.filter(|(from, to)| from < to);
    }

    /// Undoing something does not bring back what looped before that. It only
    /// has it on the same frames.
    pub(crate) fn keep_loop(&mut self, before: &Self) {
        let count = self.sprite.frames.len();
        if count == before.sprite.frames.len() || before.looped.is_none() {
            self.looped = before.looped;
        }
        self.looped = self.looped.or(before.looped).filter(|(_, to)| *to < count);
    }
}

impl Document {
    /// The first and last of the frames that loop for now.
    pub fn loop_section(&self) -> Option<(usize, usize)> {
        self.state.looped
    }

    /// Loops some frames, or stops that. A single one does not count.
    pub fn set_loop_section(&mut self, section: Option<(usize, usize)>) {
        let count = self.sprite().frames.len();
        self.state.looped = section.filter(|(from, to)| from < to && *to < count);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_follows_its_frames() {
        let mut doc = Document::new(1, 1);
        (0..5).for_each(|_| doc.add_frame(false));
        doc.set_loop_section(Some((3, 9)));
        assert_eq!(doc.loop_section(), None);
        doc.commit();
        doc.mark_saved();
        doc.set_loop_section(Some((2, 4)));
        assert_eq!(doc.loop_section(), Some((2, 4)));
        assert!(!doc.is_modified());

        // Undoing gives back the frames, not other ones.
        doc.copy_frames(&[0, 1], 0);
        assert_eq!(doc.loop_section(), Some((4, 6)));
        doc.undo();
        assert_eq!(doc.loop_section(), Some((2, 4)));
        doc.redo();
        assert_eq!(doc.loop_section(), Some((4, 6)));
        doc.undo();
        doc.select_frame(3);
        doc.add_frame(true);
        assert_eq!(doc.loop_section(), Some((2, 5)));
        doc.remove_frame();
        doc.remove_frames(&[0, 4]);
        assert_eq!(doc.loop_section(), Some((1, 2)));
        doc.remove_frames(&[1]);
        assert_eq!(doc.loop_section(), None);

        // It stays off, too, and what is set later stays.
        doc.undo();
        assert_eq!(doc.loop_section(), None);
        doc.set_loop_section(Some((0, 1)));
        doc.undo();
        assert_eq!(doc.loop_section(), Some((2, 4)));
        doc.set_frame_duration(0, 7);
        doc.set_loop_section(Some((0, 1)));
        doc.undo();
        assert_eq!(doc.loop_section(), Some((0, 1)));
    }
}
