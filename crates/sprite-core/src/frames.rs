//! Changing several frames at once. They are given in order, each once.

use crate::{Document, MAX_FRAMES, Sprite, document::Merge};

impl Sprite {
    /// Tells tags and slices about new frames. Tags that end right before those
    /// get them, too, and slices go on.
    pub(crate) fn make_room(&mut self, before: usize, count: usize) {
        for tag in &mut self.tags {
            tag.from += if tag.from >= before { count } else { 0 };
            tag.to += if tag.to + 1 >= before { count } else { 0 };
        }
        for key in self.slices.iter_mut().flat_map(|slice| &mut slice.keys) {
            key.frame += if key.frame >= before.max(1) { count } else { 0 };
        }
    }
}

impl Document {
    /// One has to stay.
    pub fn can_remove_frames(&self, frames: &[usize]) -> bool {
        !frames.is_empty() && frames.len() < self.sprite().frames.len()
    }

    /// Removes frames and selects the one that comes after the last of them. Tags
    /// go away with all of their frames.
    pub fn remove_frames(&mut self, frames: &[usize]) {
        if !self.can_remove_frames(frames) {
            return;
        }
        self.or_named(t!("core.frames.delete_frames")).edit(None, |state| {
            let sprite = &mut state.sprite;
            for frame in frames.iter().rev().copied() {
                sprite.frames.remove(frame);
                for layer in &mut sprite.layers {
                    layer.cels.remove(frame);
                }
                let last = frame == sprite.frames.len();
                sprite.tags.retain_mut(|tag| tag.frame_removed(frame));
                sprite.slices.retain_mut(|slice| slice.frame_removed(frame, last));
            }
            frames.iter().rev().for_each(|frame| state.loop_loses(*frame));
            let next = frames.last().map_or(0, |last| last + 1 - frames.len());
            state.frame = next.min(state.sprite.frames.len() - 1);
        });
    }

    pub fn can_duplicate_frames(&self, frames: &[usize]) -> bool {
        !frames.is_empty() && self.sprite().frames.len() + frames.len() <= MAX_FRAMES
    }

    /// Copies frames to right after the last of them, see [`Self::copy_frames`].
    pub fn duplicate_frames(&mut self, frames: &[usize]) -> Vec<usize> {
        self.copy_frames(frames, frames.last().map_or(0, |last| last + 1))
    }

    /// Copies frames to before the frame that is at `before` now, or to the end.
    /// They are linked on layers that prefer that, and links between them stay
    /// either way. Returns the copies, the last of which is selected.
    pub fn copy_frames(&mut self, frames: &[usize], before: usize) -> Vec<usize> {
        if !self.can_duplicate_frames(frames) {
            return Vec::new();
        }
        let copies: Vec<_> = (before..before + frames.len()).collect();
        self.or_named(t!("core.frames.copy_frames")).edit(None, |state| {
            let sprite = &mut state.sprite;
            let durations: Vec<_> = frames.iter().map(|frame| sprite.frames[*frame].clone()).collect();
            sprite.frames.splice(before..before, durations);
            for layer in &mut sprite.layers {
                layer.cels.insert_copies(frames, before, layer.continuous);
            }
            sprite.make_room(before, frames.len());
            state.loop_makes_room(before, frames.len());
            state.frame = before + frames.len() - 1;
        });
        copies
    }

    /// Moves frames together, to before the frame that is at `before` now, or to
    /// the end. Returns where they are then. A tag goes along if it has no other
    /// frames, and otherwise stays with those. Slice keys stay with the positions
    /// they are at.
    pub fn move_frames(&mut self, frames: &[usize], before: usize) -> Vec<usize> {
        let count = self.sprite().frames.len();
        let mut moves = vec![false; count];
        frames.iter().for_each(|frame| moves[*frame] = true);
        let (mut order, after): (Vec<_>, Vec<_>) =
            (0..count).filter(|frame| !moves[*frame]).partition(|frame| *frame < before);
        let to = order.len();
        order.extend(frames);
        order.extend(after);
        if !order.is_sorted() {
            self.named(t!("core.frames.move_frames")).edit(None, |state| {
                let sprite = &mut state.sprite;
                sprite.frames = order.iter().map(|frame| sprite.frames[*frame].clone()).collect();
                sprite.layers.iter_mut().for_each(|layer| layer.cels.arrange(&order));
                sprite.tags.iter_mut().for_each(|tag| tag.frames_moved(frames, &order));
                state.frame = order.iter().position(|frame| *frame == state.frame).unwrap_or(0);
            });
        }
        (to..to + frames.len()).collect()
    }

    /// Has all of some frames show equally long. Another set of frames needs a
    /// [`Self::commit`] in between, or it is the same undo step.
    pub fn set_frame_durations(&mut self, frames: &[usize], duration_ms: u16) {
        let duration_ms = duration_ms.max(1);
        if frames.iter().any(|other| self.sprite().frames[*other].duration_ms != duration_ms) {
            self.named(t!("core.frames.frame_duration")).edit(Some(Merge::Durations), |state| {
                frames.iter().for_each(|other| state.sprite.frames[*other].duration_ms = duration_ms);
            });
        }
    }

    /// Turns the order of some frames around, on all layers and with their
    /// durations. Those in between stay, and so do tags and slice keys.
    pub fn reverse_order(&mut self, frames: &[usize]) {
        if frames.len() < 2 {
            return;
        }
        let mut order: Vec<_> = (0..self.sprite().frames.len()).collect();
        for (place, frame) in std::iter::zip(frames, frames.iter().rev()) {
            order[*place] = *frame;
        }
        self.or_named(t!("core.frames.reverse_frames")).edit(None, |state| {
            let sprite = &mut state.sprite;
            sprite.frames = order.iter().map(|frame| sprite.frames[*frame].clone()).collect();
            sprite.layers.iter_mut().for_each(|layer| layer.cels.arrange(&order));
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{CelRange, Color, Tag, decode_aseprite, encode_aseprite};

    /// Each frame has another duration, and a pixel of that value.
    fn numbered(count: usize) -> Document {
        let mut doc = Document::new(2, 1);
        for frame in 0..count {
            if frame > 0 {
                doc.add_frame(false);
            }
            doc.stamp(0, 0, 1, color(frame));
            doc.set_frame_duration(frame, frame as u16 + 1);
        }
        doc.commit();
        doc
    }

    fn color(frame: usize) -> Color {
        [frame as u8 + 1, 0, 0, 255]
    }

    /// Which of the frames these were, from their durations. The artwork has to
    /// say the same.
    fn order(doc: &Document) -> Vec<usize> {
        let sprite = doc.sprite();
        let frames = sprite.frames().iter().enumerate().map(|(place, frame)| {
            let number = usize::from(frame.duration_ms) - 1;
            assert_eq!(sprite.layers()[0].cel(place).get(0, 0), Some(color(number)));
            number
        });
        frames.collect()
    }

    fn tag(doc: &mut Document, from: usize, to: usize) {
        let tag = doc.suggest_tag();
        doc.add_tag(Tag { from, to, ..tag });
    }

    fn tags(doc: &Document) -> Vec<(usize, usize)> {
        doc.sprite().tags().iter().map(|tag| (tag.from, tag.to)).collect()
    }

    /// Whether a file gives back the same.
    #[track_caller]
    fn check(sprite: &Sprite) {
        assert_eq!(decode_aseprite(&encode_aseprite(sprite)).unwrap().sprite, *sprite);
    }

    #[test]
    fn removing_several() {
        let mut doc = numbered(6);
        tag(&mut doc, 1, 1);
        tag(&mut doc, 0, 4);
        doc.link_cels(&CelRange::between((0, 0), (0, 0)));
        let before = doc.sprite().clone();
        doc.remove_frames(&[1, 3, 4]);
        assert_eq!(order(&doc), [0, 2, 5]);
        assert_eq!(tags(&doc), [(0, 1)]);
        assert_eq!(doc.active_frame(), 2);
        check(doc.sprite());
        doc.undo();
        assert_eq!(doc.sprite(), &before);

        // One is left, whatever happens.
        assert!(!doc.can_remove_frames(&[0, 1, 2, 3, 4, 5]));
        doc.remove_frames(&[0, 1, 2, 3, 4, 5]);
        assert_eq!(doc.sprite(), &before);
        doc.remove_frames(&[0, 1, 2, 4, 5]);
        assert_eq!((order(&doc), doc.active_frame()), (vec![3], 0));
    }

    #[test]
    fn duplicating_several() {
        let mut doc = numbered(4);
        doc.add_layer();
        doc.toggle_layer_continuous(1);
        doc.link_cels(&CelRange::between((0, 0), (0, 2)));
        doc.set_cel_opacity(&CelRange::between((0, 0), (0, 0)), 90);
        tag(&mut doc, 0, 2);
        tag(&mut doc, 3, 3);
        let before = doc.sprite().clone();
        assert_eq!(doc.duplicate_frames(&[0, 2]), [3, 4]);
        let durations = |doc: &Document| -> Vec<u16> { doc.sprite().frames().iter().map(|f| f.duration_ms).collect() };
        assert_eq!(durations(&doc), [1, 2, 3, 1, 3, 4]);
        assert_eq!((tags(&doc), doc.active_frame()), (vec![(0, 4), (5, 5)], 4));
        // The copies are only linked to each other, unless the layer prefers it.
        let layers = doc.sprite().layers();
        assert!(layers[0].are_linked(3, 4) && !layers[0].are_linked(0, 3));
        assert_eq!((layers[0].cel_opacity(4), layers[0].cel(4)), (90, layers[0].cel(0)));
        assert!(layers[1].are_linked(0, 3) && layers[1].are_linked(2, 4) && !layers[1].are_linked(3, 4));
        check(doc.sprite());
        doc.undo();
        assert_eq!(doc.sprite(), &before);
    }

    #[test]
    fn copying_to_somewhere_else() {
        let mut doc = numbered(4);
        tag(&mut doc, 0, 1);
        tag(&mut doc, 2, 3);
        doc.add_slice(crate::Bounds { x: 0, y: 0, width: 1, height: 1 });
        doc.select_frame(1);
        doc.add_slice_key(0);
        assert_eq!(doc.copy_frames(&[1, 3], 0), [0, 1]);
        assert_eq!((order(&doc), doc.active_frame()), (vec![1, 3, 0, 1, 2, 3], 1));
        assert_eq!(tags(&doc), [(2, 3), (4, 5)]);
        let keys = |doc: &Document| -> Vec<usize> { doc.sprite().slices()[0].keys().iter().map(|key| key.frame).collect() };
        assert_eq!(keys(&doc), [0, 3]);
        doc.undo();
        assert_eq!(doc.copy_frames(&[0], 2), [2]);
        assert_eq!((order(&doc), tags(&doc)), (vec![0, 1, 0, 2, 3], vec![(0, 2), (3, 4)]));
        assert_eq!(keys(&doc), [0, 1]);
        check(doc.sprite());
    }

    #[test]
    fn there_is_a_most_of_frames() {
        let mut doc = Document::new(1, 1);
        while doc.sprite().frames().len() < MAX_FRAMES / 2 {
            let all: Vec<_> = (0..doc.sprite().frames().len()).collect();
            doc.duplicate_frames(&all);
        }
        let all: Vec<_> = (0..doc.sprite().frames().len()).collect();
        assert_eq!(all.len(), 32768);
        assert!(!doc.can_duplicate_frames(&all) && doc.can_duplicate_frames(&all[1..]));
        assert!(doc.duplicate_frames(&all).is_empty());
        assert_eq!(doc.sprite().frames().len(), 32768);
    }

    #[test]
    fn moving_several() {
        let mut doc = numbered(6);
        doc.select_frame(3);
        let before = doc.sprite().clone();
        // They end up together.
        assert_eq!(doc.move_frames(&[1, 3], 5), [3, 4]);
        assert_eq!((order(&doc), doc.active_frame()), (vec![0, 2, 4, 1, 3, 5], 4));
        doc.undo();
        assert_eq!((doc.sprite(), doc.active_frame()), (&before, 3));
        assert_eq!(doc.move_frames(&[1, 3], 0), [0, 1]);
        assert_eq!(order(&doc), [1, 3, 0, 2, 4, 5]);
        doc.undo();
        assert_eq!(doc.move_frames(&[1, 3], 6), [4, 5]);
        assert_eq!(order(&doc), [0, 2, 4, 5, 1, 3]);
        doc.undo();

        // Where they are already, nothing happens.
        for before in 2..=4 {
            assert_eq!(doc.move_frames(&[2, 3], before), [2, 3]);
        }
        assert!(!doc.can_redo() || doc.sprite() == &before);
        assert_eq!(doc.sprite(), &before);
    }

    #[test]
    fn links_stay_when_frames_move() {
        let mut doc = numbered(4);
        doc.link_cels(&CelRange::between((0, 0), (0, 1)));
        doc.move_frames(&[1, 2], 4);
        let layer = &doc.sprite().layers()[0];
        assert!(layer.are_linked(0, 2) && !layer.is_linked(1));
        check(doc.sprite());
    }

    #[test]
    fn tags_follow_their_frames() {
        #[track_caller]
        fn moved(tagged: (usize, usize), frames: &[usize], before: usize) -> (usize, usize) {
            let mut doc = numbered(6);
            tag(&mut doc, tagged.0, tagged.1);
            doc.move_frames(frames, before);
            check(doc.sprite());
            tags(&doc)[0]
        }
        // All of its frames, also with others.
        assert_eq!(moved((1, 2), &[1, 2], 5), (3, 4));
        assert_eq!(moved((1, 2), &[0, 1, 2], 6), (4, 5));
        // None of them: they make room.
        assert_eq!(moved((1, 2), &[4, 5], 0), (3, 4));
        assert_eq!(moved((3, 4), &[0, 1], 6), (1, 2));
        assert_eq!(moved((1, 2), &[4, 5], 2), (1, 4));
        assert_eq!(moved((1, 2), &[4, 5], 1), (3, 4));
        assert_eq!(moved((1, 2), &[4, 5], 3), (1, 2));
        // Another order within.
        assert_eq!(moved((1, 4), &[1, 2], 5), (1, 4));
        assert_eq!(moved((1, 4), &[3, 4], 1), (1, 4));
        // Some leave.
        assert_eq!(moved((1, 4), &[1, 2], 6), (1, 2));
        assert_eq!(moved((1, 4), &[4, 5], 0), (3, 5));
        assert_eq!(moved((1, 4), &[4, 5], 3), (1, 5));
    }

    #[test]
    fn one_duration_for_several() {
        let mut doc = numbered(4);
        let durations = |doc: &Document| -> Vec<u16> { doc.sprite().frames().iter().map(|f| f.duration_ms).collect() };
        for duration in [50, 60, 0] {
            doc.set_frame_durations(&[0, 3], duration);
        }
        assert_eq!(durations(&doc), [1, 2, 3, 1]);
        doc.commit();
        doc.set_frame_durations(&[1, 2], 80);
        doc.set_frame_durations(&[1, 2], 90);
        assert_eq!(durations(&doc), [1, 90, 90, 1]);
        // Dragging is one step.
        doc.undo();
        assert_eq!(durations(&doc), [1, 2, 3, 1]);
        doc.undo();
        assert_eq!(durations(&doc), [1, 2, 3, 4]);
    }

    #[test]
    fn reversing_those_that_are_not_next_to_each_other() {
        let mut doc = numbered(6);
        tag(&mut doc, 0, 2);
        doc.reverse_order(&[0, 2, 5]);
        assert_eq!((order(&doc), tags(&doc)), (vec![5, 1, 2, 3, 4, 0], vec![(0, 2)]));
        doc.reverse_order(&[0, 1, 3]);
        assert_eq!(order(&doc), [3, 1, 2, 5, 4, 0]);
        doc.undo();
        doc.undo();
        assert_eq!(order(&doc), [0, 1, 2, 3, 4, 5]);
        doc.reverse_order(&[4]);
        assert_eq!(order(&doc), [0, 1, 2, 3, 4, 5]);
    }
}
