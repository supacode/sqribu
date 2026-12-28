//! What a layer has on each frame.

use std::{
    ops::{Index, IndexMut, RangeInclusive},
    sync::Arc,
};

use crate::{Document, Frame, Image, MAX_FRAMES, Sprite, document::Merge};

#[derive(Clone, Debug)]
struct Cel {
    image: Arc<Image>,
    opacity: u8,
}

/// One cel per frame. Linked frames have the very same one, so whatever happens
/// to it happens on all of them.
#[derive(Clone, Debug)]
pub(crate) struct Cels {
    /// In no particular order. Every one is on at least one frame.
    cels: Vec<Cel>,
    /// The position in `cels` for each frame.
    frames: Vec<usize>,
}

impl Cels {
    /// The same image on every frame, but not linked.
    pub(crate) fn new(image: Arc<Image>, count: usize) -> Self {
        let cel = Cel {
            image,
            opacity: 255,
        };
        Self {
            cels: vec![cel; count],
            frames: (0..count).collect(),
        }
    }

    #[cfg(test)]
    pub(crate) fn frame_count(&self) -> usize {
        assert_eq!(self.firsts().len(), self.cels.len());
        self.frames.len()
    }

    pub(crate) fn opacity(&self, frame: usize) -> u8 {
        self.cels[self.frames[frame]].opacity
    }

    pub(crate) fn set_opacity(&mut self, frame: usize, opacity: u8) {
        self.cels[self.frames[frame]].opacity = opacity;
    }

    pub(crate) fn are_linked(&self, a: usize, b: usize) -> bool {
        self.frames[a] == self.frames[b]
    }

    /// The first frame that has the same cel, which may be this one.
    pub(crate) fn first_link(&self, frame: usize) -> usize {
        let same = |other: &usize| *other == self.frames[frame];
        self.frames.iter().position(same).unwrap_or(frame)
    }

    pub(crate) fn is_linked(&self, frame: usize) -> bool {
        self.links(frame).nth(1).is_some()
    }

    /// Every frame that has the same cel, with this one.
    pub(crate) fn links(&self, frame: usize) -> impl Iterator<Item = usize> {
        (0..self.frames.len()).filter(move |other| self.are_linked(frame, *other))
    }

    /// The first frame of each cel.
    pub(crate) fn firsts(&self) -> Vec<usize> {
        let mut seen = vec![false; self.cels.len()];
        let new = |frame: &usize| !std::mem::replace(&mut seen[self.frames[*frame]], true);
        (0..self.frames.len()).filter(new).collect()
    }

    /// Gives a frame another cel of its own.
    pub(crate) fn set(&mut self, frame: usize, image: Arc<Image>, opacity: u8) {
        let cel = Cel { image, opacity };
        if self.is_linked(frame) {
            self.frames[frame] = self.cels.len();
            self.cels.push(cel);
        } else {
            self.cels[self.frames[frame]] = cel;
        }
    }

    pub(crate) fn link(&mut self, frame: usize, source: usize) {
        if !self.are_linked(frame, source) {
            let shared = self.frames[source];
            let before = std::mem::replace(&mut self.frames[frame], shared);
            self.drop_unused(before);
        }
    }

    pub(crate) fn unlink(&mut self, frame: usize) {
        if self.is_linked(frame) {
            self.set(frame, Arc::clone(&self[frame]), self.opacity(frame));
        }
    }

    pub(crate) fn insert(&mut self, frame: usize, image: Arc<Image>, opacity: u8) {
        self.frames.insert(frame, self.cels.len());
        self.cels.push(Cel { image, opacity });
    }

    /// Inserts a frame linked to `source`.
    pub(crate) fn insert_link(&mut self, frame: usize, source: usize) {
        self.frames.insert(frame, self.frames[source]);
    }

    pub(crate) fn remove(&mut self, frame: usize) {
        let before = self.frames.remove(frame);
        self.drop_unused(before);
    }

    pub(crate) fn move_frame(&mut self, from: usize, to: usize) {
        let cel = self.frames.remove(from);
        self.frames.insert(to, cel);
    }

    fn drop_unused(&mut self, cel: usize) {
        if self.frames.contains(&cel) {
            return;
        }
        self.cels.swap_remove(cel);
        let moved = self.cels.len();
        for other in self.frames.iter_mut().filter(|other| **other == moved) {
            *other = cel;
        }
    }

    /// Every image once, in the order of the frames.
    pub(crate) fn iter(&self) -> impl Iterator<Item = &Arc<Image>> {
        self.firsts().into_iter().map(|frame| &self[frame])
    }

    /// Every image once.
    pub(crate) fn iter_mut(&mut self) -> impl Iterator<Item = &mut Arc<Image>> {
        self.cels.iter_mut().map(|cel| &mut cel.image)
    }
}

impl Index<usize> for Cels {
    type Output = Arc<Image>;

    fn index(&self, frame: usize) -> &Arc<Image> {
        &self.cels[self.frames[frame]].image
    }
}

impl IndexMut<usize> for Cels {
    fn index_mut(&mut self, frame: usize) -> &mut Arc<Image> {
        &mut self.cels[self.frames[frame]].image
    }
}

/// Whether both look the same with the same links.
impl PartialEq for Cels {
    fn eq(&self, other: &Self) -> bool {
        self.frames.len() == other.frames.len()
            && self.cels.len() == other.cels.len()
            && (0..self.frames.len()).all(|frame| {
                self.first_link(frame) == other.first_link(frame)
                    && self.opacity(frame) == other.opacity(frame)
                    && self[frame] == other[frame]
            })
    }
}

impl Eq for Cels {}

/// A rectangle of the grid that layers and frames make.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CelRange {
    /// The first and the last one.
    layers: (usize, usize),
    frames: (usize, usize),
}

impl CelRange {
    /// Between two cels, given as layer and frame. Both are included.
    pub fn between(a: (usize, usize), b: (usize, usize)) -> Self {
        Self {
            layers: (a.0.min(b.0), a.0.max(b.0)),
            frames: (a.1.min(b.1), a.1.max(b.1)),
        }
    }

    pub fn layers(&self) -> RangeInclusive<usize> {
        self.layers.0..=self.layers.1
    }

    pub fn frames(&self) -> RangeInclusive<usize> {
        self.frames.0..=self.frames.1
    }

    pub fn contains(&self, layer: usize, frame: usize) -> bool {
        self.layers().contains(&layer) && self.frames().contains(&frame)
    }

    pub fn is_single(&self) -> bool {
        self.layers.0 == self.layers.1 && self.frames.0 == self.frames.1
    }

    /// Whether a sprite has all of it.
    pub fn fits(&self, sprite: &Sprite) -> bool {
        self.layers.1 < sprite.layers.len() && self.frames.1 < sprite.frames.len()
    }
}

impl Document {
    /// The layers of a range whose cels may be changed.
    fn open_layers(&self, range: &CelRange) -> Vec<usize> {
        let sprite = &self.state.sprite;
        let open = |layer: &usize| !sprite.layers[*layer].is_group() && !sprite.is_locked(*layer);
        range.layers().filter(open).collect()
    }

    /// The frame whose cel the others in a range would get: the first with any
    /// artwork.
    fn link_source(&self, layer: usize, range: &CelRange) -> Option<usize> {
        let cels = &self.state.sprite.layers[layer].cels;
        let source = range.frames().find(|frame| !cels[*frame].is_blank())?;
        let changes = (source..=range.frames.1).any(|frame| !cels.are_linked(source, frame));
        changes.then_some(source)
    }

    pub fn can_link_cels(&self, range: &CelRange) -> bool {
        let layers = self.open_layers(range);
        layers.into_iter().any(|layer| self.link_source(layer, range).is_some())
    }

    /// Has the frames of a range share one cel on each layer: the first with
    /// any artwork. Those before it stay empty.
    pub fn link_cels(&mut self, range: &CelRange) {
        let layers = self.open_layers(range).into_iter();
        let sources: Vec<_> = layers
            .filter_map(|layer| Some((layer, self.link_source(layer, range)?)))
            .collect();
        if sources.is_empty() {
            return;
        }
        self.edit(None, |state| {
            for (layer, source) in sources {
                for frame in source + 1..=range.frames.1 {
                    state.sprite.layers[layer].cels.link(frame, source);
                }
            }
        });
    }

    pub fn can_unlink_cels(&self, range: &CelRange) -> bool {
        self.open_layers(range).into_iter().any(|layer| {
            let cels = &self.state.sprite.layers[layer].cels;
            range.frames().any(|frame| cels.is_linked(frame))
        })
    }

    /// Makes every cel in a range one of its own.
    pub fn unlink_cels(&mut self, range: &CelRange) {
        if !self.can_unlink_cels(range) {
            return;
        }
        let layers = self.open_layers(range);
        self.edit(None, |state| {
            for layer in layers {
                for frame in range.frames() {
                    state.sprite.layers[layer].cels.unlink(frame);
                }
            }
        });
    }

    /// Whether there are any cels in a range that can be changed at all.
    pub fn can_change_cels(&self, range: &CelRange) -> bool {
        !self.open_layers(range).is_empty()
    }

    /// Sets the opacity of the cels in a range, and of those linked to them.
    pub fn set_cel_opacity(&mut self, range: &CelRange, opacity: u8) {
        let layers = self.open_layers(range);
        let differs = |layer: &usize| {
            let cels = &self.state.sprite.layers[*layer].cels;
            range.frames().any(|frame| cels.opacity(frame) != opacity)
        };
        if !layers.iter().any(differs) {
            return;
        }
        self.edit(Some(Merge::CelOpacity(*range)), |state| {
            for layer in layers {
                for frame in range.frames() {
                    state.sprite.layers[layer].cels.set_opacity(frame, opacity);
                }
            }
        });
    }

    pub fn can_clear_cels(&self, range: &CelRange) -> bool {
        self.open_layers(range).into_iter().any(|layer| {
            let cels = &self.state.sprite.layers[layer].cels;
            range.frames().any(|frame| !cels[frame].is_blank())
        })
    }

    /// Empties the cels in a range. Others linked to them keep their artwork.
    pub fn clear_cels(&mut self, range: &CelRange) {
        if !self.can_clear_cels(range) {
            return;
        }
        let layers = self.open_layers(range);
        self.edit(None, |state| {
            for layer in layers {
                let cels = &mut state.sprite.layers[layer].cels;
                for frame in range.frames() {
                    clear(cels, frame);
                }
            }
        });
    }

    pub fn can_duplicate_cels(&self, range: &CelRange) -> bool {
        let count = range.frames.1 - range.frames.0 + 1;
        self.can_change_cels(range) && range.frames.1 + count < MAX_FRAMES
    }

    /// Copies the cels of a range to the frames right after it, over what is
    /// there. Adds frames if the sprite ends before that. Returns where the
    /// copies are.
    pub fn duplicate_cels(&mut self, range: &CelRange, linked: bool) -> CelRange {
        if !self.can_duplicate_cels(range) {
            return *range;
        }
        let count = range.frames.1 - range.frames.0 + 1;
        let copies = CelRange {
            frames: (range.frames.0 + count, range.frames.1 + count),
            ..*range
        };
        let layers = self.open_layers(range);
        self.edit(None, |state| {
            let sprite = &mut state.sprite;
            while sprite.frames.len() <= copies.frames.1 {
                let last = sprite.frames.len();
                let frame: Frame = sprite.frames[last - count].clone();
                sprite.frames.push(frame);
                for layer in &mut sprite.layers {
                    let blank = blank_like(&layer.cels[last - 1]);
                    layer.cels.insert(last, blank, 255);
                }
            }
            for layer in layers {
                let cels = &mut sprite.layers[layer].cels;
                for frame in range.frames() {
                    if linked {
                        cels.link(frame + count, frame);
                    } else {
                        cels.set(frame + count, Arc::clone(&cels[frame]), cels.opacity(frame));
                    }
                }
            }
            state.frame = copies.frames.1.min(state.frame + count);
        });
        copies
    }

    /// Whether new frames get links to what a layer has, instead of copies.
    pub fn toggle_layer_continuous(&mut self, layer: usize) {
        if !self.state.sprite.layers[layer].is_group() {
            self.edit(None, |state| {
                let layer = &mut state.sprite.layers[layer];
                layer.continuous = !layer.continuous;
            });
        }
    }
}

/// An image of the same size, sharing it if it is blank already.
pub(crate) fn blank_like(image: &Arc<Image>) -> Arc<Image> {
    if image.is_blank() {
        Arc::clone(image)
    } else {
        Arc::new(Image::new(image.width(), image.height()))
    }
}

/// Empties one frame, leaving those linked to it alone.
pub(crate) fn clear(cels: &mut Cels, frame: usize) {
    cels.set(frame, blank_like(&cels[frame]), 255);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Bounds, Color, decode_aseprite, encode_aseprite};

    const RED: Color = [255, 0, 0, 255];
    const BLUE: Color = [0, 0, 255, 255];

    /// Which frames have the same cel, by the first one of them.
    fn links(doc: &Document, layer: usize) -> Vec<usize> {
        let sprite = doc.sprite();
        let cels = &sprite.layers()[layer].cels;
        (0..sprite.frames().len()).map(|frame| cels.first_link(frame)).collect()
    }

    fn frames(from: usize, to: usize) -> CelRange {
        CelRange::between((0, from), (0, to))
    }

    fn at(doc: &Document, frame: usize) -> Option<Color> {
        doc.sprite().color_at(frame, 0, 0)
    }

    /// Four frames with something only on the second.
    fn four() -> Document {
        let mut doc = Document::new(4, 4);
        for _ in 0..3 {
            doc.add_frame(false);
        }
        doc.select_frame(1);
        doc.stamp(0, 0, 1, RED);
        doc.commit();
        doc
    }

    #[test]
    fn linked_cels_change_together() {
        let mut doc = four();
        assert!(!doc.can_link_cels(&frames(2, 3)));
        doc.link_cels(&frames(0, 3));
        // From the first with artwork on.
        assert_eq!(links(&doc, 0), [0, 1, 1, 1]);
        assert!(!doc.can_link_cels(&frames(0, 3)));
        assert_eq!(at(&doc, 0), Some([0; 4]));
        doc.select_frame(3);
        doc.stamp(0, 0, 1, BLUE);
        doc.set_cel_opacity(&frames(2, 2), 128);
        doc.commit();
        for frame in 1..4 {
            assert_eq!(at(&doc, frame), Some([0, 0, 255, 128]));
        }

        doc.unlink_cels(&frames(2, 2));
        assert_eq!(links(&doc, 0), [0, 1, 2, 1]);
        doc.select_frame(2);
        doc.stamp(0, 0, 1, RED);
        doc.commit();
        assert_eq!(at(&doc, 2), Some([255, 0, 0, 128]));
        assert_eq!(at(&doc, 1), Some([0, 0, 255, 128]));

        for _ in 0..5 {
            doc.undo();
        }
        assert_eq!(links(&doc, 0), [0, 1, 2, 3]);
        assert_eq!(at(&doc, 1), Some(RED));
        for _ in 0..5 {
            doc.redo();
        }
        assert_eq!(links(&doc, 0), [0, 1, 2, 1]);
        assert_eq!(at(&doc, 3), Some([0, 0, 255, 128]));
    }

    #[test]
    fn links_survive_other_changes_to_frames() {
        let mut doc = four();
        doc.link_cels(&frames(1, 3));
        doc.select_frame(3);
        doc.move_frame(0);
        assert_eq!(links(&doc, 0), [0, 1, 0, 0]);
        doc.select_frame(0);
        doc.remove_frame();
        assert_eq!(links(&doc, 0), [0, 1, 1]);
        // Clearing is about one frame only.
        doc.select_frame(1);
        doc.clear();
        assert_eq!(links(&doc, 0), [0, 1, 2]);
        assert_eq!((at(&doc, 1), at(&doc, 2)), (Some([0; 4]), Some(RED)));
        doc.undo();
        // Changes to all of the sprite keep them.
        doc.set_canvas(Bounds { x: 0, y: 0, width: 9, height: 3 }).unwrap();
        doc.convert_to_indexed();
        assert_eq!(links(&doc, 0), [0, 1, 1]);
        assert_eq!(at(&doc, 2), Some(RED));
        doc.duplicate_layer();
        assert_eq!(links(&doc, 1), [0, 1, 1]);
    }

    #[test]
    fn new_frames_link_on_layers_that_prefer_it() {
        let mut doc = four();
        doc.add_layer();
        doc.toggle_layer_continuous(0);
        doc.add_frame(true);
        assert_eq!(links(&doc, 0), [0, 1, 1, 3, 4]);
        assert_eq!(links(&doc, 1), [0, 1, 2, 3, 4]);
        doc.add_frame(false);
        assert_eq!(links(&doc, 0), [0, 1, 1, 3, 4, 5]);
    }

    #[test]
    fn duplicating_goes_past_the_end() {
        let mut doc = four();
        let copies = doc.duplicate_cels(&frames(1, 1), true);
        assert_eq!((copies, doc.active_frame()), (frames(2, 2), 2));
        assert_eq!(links(&doc, 0), [0, 1, 1, 3]);
        doc.select_frame(2);
        let copies = doc.duplicate_cels(&frames(1, 2), false);
        assert_eq!(copies, frames(3, 4));
        assert_eq!(links(&doc, 0), [0, 1, 1, 3, 4]);
        assert_eq!(doc.active_frame(), 4);
        assert_eq!((at(&doc, 3), at(&doc, 4)), (Some(RED), Some(RED)));
        doc.undo();
        assert_eq!(doc.sprite().frames().len(), 4);
        // Nothing happens on a locked layer.
        doc.toggle_layer_locked(0);
        let range = frames(1, 2);
        assert!(!doc.can_duplicate_cels(&range) && !doc.can_unlink_cels(&range));
        assert!(!doc.can_change_cels(&range) && !doc.can_clear_cels(&range));
    }

    #[test]
    fn ranges_cover_several_layers() {
        let mut doc = four();
        doc.duplicate_layer();
        doc.group_layer();
        let range = CelRange::between((2, 3), (0, 1));
        assert!(range.contains(1, 2) && !range.contains(1, 0) && range.fits(doc.sprite()));
        assert!(!CelRange::between((0, 0), (3, 0)).fits(doc.sprite()));
        doc.link_cels(&range);
        assert_eq!((links(&doc, 0), links(&doc, 1)), (vec![0, 1, 1, 1], vec![0, 1, 1, 1]));
        assert_eq!(links(&doc, 2), [0, 1, 2, 3]);
        doc.clear_cels(&CelRange::between((0, 1), (1, 1)));
        assert_eq!((at(&doc, 1), at(&doc, 2)), (Some([0; 4]), Some(RED)));
    }

    #[test]
    fn links_and_opacity_are_saved() {
        let mut doc = four();
        doc.link_cels(&frames(1, 2));
        doc.set_cel_opacity(&frames(1, 1), 77);
        // Even those of empty cels.
        doc.select_frame(3);
        doc.duplicate_cels(&frames(3, 3), true);
        doc.set_cel_opacity(&frames(3, 3), 9);
        doc.toggle_layer_continuous(0);
        doc.add_tilemap(None, 2, 2);
        doc.select_frame(0);
        doc.stamp(1, 1, 1, BLUE);
        doc.commit();
        doc.link_cels(&CelRange::between((1, 0), (1, 4)));
        doc.set_cel_opacity(&CelRange::between((1, 2), (1, 2)), 200);
        for _ in 0..2 {
            let loaded = decode_aseprite(&encode_aseprite(doc.sprite())).unwrap();
            assert!(loaded.unsupported.is_empty(), "{:?}", loaded.unsupported);
            assert_eq!(&loaded.sprite, doc.sprite());
            doc.convert_to_indexed();
        }
        assert_eq!(links(&doc, 0), [0, 1, 1, 3, 3]);
        assert_eq!(links(&doc, 1), [0; 5]);
        assert_eq!(doc.sprite().color_at(4, 1, 1), Some([0, 0, 255, 200]));
    }

    #[test]
    fn opacities_multiply() {
        let mut doc = Document::new(1, 1);
        doc.stamp(0, 0, 1, RED);
        assert!(doc.sprite().is_flat());
        doc.set_layer_opacity(0, 128);
        doc.set_cel_opacity(&frames(0, 0), 128);
        assert_eq!(at(&doc, 0), Some([255, 0, 0, 64]));
        doc.set_layer_opacity(0, 255);
        assert!(!doc.sprite().is_flat());
    }
}
