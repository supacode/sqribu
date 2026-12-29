//! Taking a part of an animation out of a sprite.

use crate::{Bounds, Region, SliceKey, Sprite, Tag};

impl Sprite {
    /// For taking a sprite apart. Documents have
    /// [`crate::Document::set_layers_visible`].
    pub fn show_layer(&mut self, layer: usize, visible: bool) {
        self.layers[layer].visible = visible;
    }

    /// The smallest bounds around all that can be seen, over all frames.
    pub fn shown_content(&self) -> Option<Bounds> {
        let frames = (0..self.frames.len()).filter_map(|frame| self.flatten(frame).painted_region());
        frames.reduce(Region::union).map(Bounds::from)
    }

    /// Only some frames, in any order and as often as they are given. Linked cels
    /// stay linked. If the frames follow each other here, tags are cut down to
    /// them, and otherwise dropped. There has to be at least one frame.
    pub fn with_frames(&self, frames: &[usize]) -> Self {
        let mut taken = self.clone();
        taken.frames = frames.iter().map(|frame| self.frames[*frame].clone()).collect();
        for layer in &mut taken.layers {
            layer.cels = layer.cels.picked(frames);
        }
        let (first, last) = (frames[0], frames[frames.len() - 1]);
        let in_a_row = frames.iter().copied().eq(first..=last);
        let within = |tag: &Tag| (tag.from <= last && first <= tag.to).then(|| Tag {
            from: tag.from.max(first) - first,
            to: tag.to.min(last) - first,
            ..tag.clone()
        });
        taken.tags = self.tags.iter().filter(|_| in_a_row).filter_map(within).collect();
        for slice in &mut taken.slices {
            let mut keys: Vec<SliceKey> = Vec::new();
            for (place, frame) in frames.iter().enumerate() {
                let old = slice.key(*frame).map(|key| SliceKey { frame: place, ..*key });
                let same = |key: &SliceKey| keys.last().is_some_and(|last| SliceKey { frame: key.frame, ..*last } == *key);
                keys.extend(old.filter(|key| !same(key)));
            }
            slice.keys = keys;
        }
        taken.slices.retain(|slice| !slice.keys.is_empty());
        taken
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Bounds, CelRange, Document, decode_aseprite, encode_aseprite};

    /// Six frames that show for 1 to 6 ms.
    fn six() -> Document {
        let mut doc = Document::new(4, 4);
        for frame in 0..6 {
            if frame > 0 {
                doc.add_frame(false);
            }
            doc.stamp(0, 0, 1, [frame as u8 + 1, 0, 0, 255]);
            doc.set_frame_duration(frame, frame as u16 + 1);
        }
        doc.commit();
        doc
    }

    fn look(sprite: &Sprite) -> Vec<(u16, u8)> {
        let frames = sprite.frames().iter().enumerate();
        frames.map(|(place, frame)| (frame.duration_ms, sprite.flatten(place).get(0, 0).unwrap()[0])).collect()
    }

    #[test]
    fn a_few_frames() {
        let mut doc = six();
        let tag = |from, to| Tag { from, to, ..six().suggest_tag() };
        for (from, to) in [(0, 1), (1, 3), (4, 5)] {
            doc.add_tag(tag(from, to));
        }
        doc.link_cels(&CelRange::between((0, 2), (0, 3)));
        let bounds = Bounds { x: 0, y: 0, width: 2, height: 2 };
        doc.select_frame(0);
        let slice = doc.add_slice(bounds);
        doc.select_frame(3);
        doc.add_slice_key(slice);
        doc.set_slice_key(slice, SliceKey { frame: 3, bounds: Bounds { x: 1, ..bounds }, center: None, pivot: None });
        doc.commit();

        let taken = doc.sprite().with_frames(&[2, 3, 4]);
        assert_eq!(look(&taken), [(3, 3), (4, 3), (5, 5)]);
        assert!(taken.layers()[0].are_linked(0, 1));
        assert_eq!(taken.tags().iter().map(|tag| (tag.from, tag.to)).collect::<Vec<_>>(), [(0, 1), (2, 2)]);
        let keys: Vec<_> = taken.slices()[0].keys().iter().map(|key| (key.frame, key.bounds.x)).collect();
        assert_eq!(keys, [(0, 0), (1, 1)]);
        assert_eq!(decode_aseprite(&encode_aseprite(&taken)).unwrap().sprite, taken);

        let mixed = doc.sprite().with_frames(&[5, 0, 5]);
        assert_eq!(look(&mixed), [(6, 6), (1, 1), (6, 6)]);
        assert!(mixed.tags().is_empty());
        assert_eq!(mixed.slices()[0].keys().len(), 3);
    }
}
