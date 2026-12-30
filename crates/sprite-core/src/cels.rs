//! What a layer has on each frame.

use std::{
    ops::{Index, IndexMut, Range, RangeInclusive},
    sync::Arc,
};

use crate::{
    Area, Bounds, CanvasError, Document, Image, Key, MAX_FRAMES, Sprite, UserData, document::Merge, extension_data::size_of_map,
};

#[derive(Clone, Debug)]
struct Cel {
    image: Arc<Image>,
    opacity: u8,
    /// Where it is, on reference layers.
    area: Area,
    /// See [`Sprite::cel_box`].
    bounds: Option<Bounds>,
    user_data: UserData,
    key: Key,
}

impl Cel {
    fn new(image: Arc<Image>, opacity: u8) -> Self {
        Self { image, opacity, area: Area::default(), bounds: None, user_data: UserData::default(), key: Key::new() }
    }

    /// One that is the same, but not the very same.
    fn copy(&self) -> Self {
        Self { key: Key::new(), ..self.clone() }
    }
}

/// What a frame has of its own, also if its cel is linked.
#[derive(Clone, Copy, Debug)]
struct Place {
    /// The position in [`Cels::cels`].
    cel: usize,
    /// See [`Sprite::drawing_order`].
    z_index: i16,
}

/// One cel per frame. Linked frames have the very same one, so whatever happens
/// to it happens on all of them.
#[derive(Clone, Debug)]
pub(crate) struct Cels {
    /// In no particular order. Every one is on at least one frame.
    cels: Vec<Cel>,
    frames: Vec<Place>,
}

impl Cels {
    /// How much memory it takes without the images.
    pub(crate) fn bytes(&self) -> usize {
        let notes = self.cels.iter().map(|cel| &cel.user_data);
        let text: usize = notes.map(|data| data.text.len() + size_of_map(&data.properties)).sum();
        size_of_val(&self.cels[..]) + size_of_val(&self.frames[..]) + text
    }

    /// The color, text and properties of each cel.
    pub(crate) fn all_user_data(&self) -> impl Iterator<Item = &UserData> {
        self.cels.iter().map(|cel| &cel.user_data)
    }

    /// Those of the cel with a key.
    pub(crate) fn notes_of(&self, key: u64) -> Option<&UserData> {
        self.cels.iter().find(|cel| cel.key.number() == key).map(|cel| &cel.user_data)
    }

    pub(crate) fn notes_of_mut(&mut self, key: u64) -> Option<&mut UserData> {
        self.cels.iter_mut().find(|cel| cel.key.number() == key).map(|cel| &mut cel.user_data)
    }

    pub(crate) fn images(&self) -> impl Iterator<Item = &Arc<Image>> {
        self.cels.iter().map(|cel| &cel.image)
    }

    /// The same image on every frame, but not linked.
    pub(crate) fn new(image: Arc<Image>, count: usize) -> Self {
        Self {
            cels: (0..count).map(|_| Cel::new(Arc::clone(&image), 255)).collect(),
            frames: (0..count).map(|cel| Place { cel, z_index: 0 }).collect(),
        }
    }

    /// One for each frame.
    pub(crate) fn of(images: Vec<Arc<Image>>) -> Self {
        let frames = (0..images.len()).map(|cel| Place { cel, z_index: 0 }).collect();
        Self { cels: images.into_iter().map(|image| Cel::new(image, 255)).collect(), frames }
    }

    #[cfg(test)]
    pub(crate) fn frame_count(&self) -> usize {
        assert_eq!(self.firsts().len(), self.cels.len());
        self.frames.len()
    }

    pub(crate) fn key(&self, frame: usize) -> Key {
        self.cels[self.frames[frame].cel].key
    }

    pub(crate) fn renew_keys(&mut self) {
        self.cels.iter_mut().for_each(|cel| cel.key = Key::new());
    }

    pub(crate) fn opacity(&self, frame: usize) -> u8 {
        self.cels[self.frames[frame].cel].opacity
    }

    pub(crate) fn set_opacity(&mut self, frame: usize, opacity: u8) {
        self.cels[self.frames[frame].cel].opacity = opacity;
    }

    pub(crate) fn area(&self, frame: usize) -> Area {
        self.cels[self.frames[frame].cel].area
    }

    pub(crate) fn set_area(&mut self, frame: usize, area: Area) {
        self.cels[self.frames[frame].cel].area = area;
    }

    /// What it is said to cover, in the pixels or tiles of the image.
    pub(crate) fn bounds(&self, frame: usize) -> Option<Bounds> {
        self.cels[self.frames[frame].cel].bounds
    }

    pub(crate) fn set_bounds(&mut self, frame: usize, bounds: Option<Bounds>) {
        self.cels[self.frames[frame].cel].bounds = bounds;
    }

    pub(crate) fn map_bounds(&mut self, change: impl Fn(Bounds) -> Option<Bounds>) {
        self.cels.iter_mut().for_each(|cel| cel.bounds = cel.bounds.and_then(&change));
    }

    pub(crate) fn user_data(&self, frame: usize) -> &UserData {
        &self.cels[self.frames[frame].cel].user_data
    }

    pub(crate) fn user_data_mut(&mut self, frame: usize) -> &mut UserData {
        &mut self.cels[self.frames[frame].cel].user_data
    }

    pub(crate) fn z_index(&self, frame: usize) -> i16 {
        self.frames[frame].z_index
    }

    pub(crate) fn set_z_index(&mut self, frame: usize, z_index: i16) {
        self.frames[frame].z_index = z_index;
    }

    pub(crate) fn are_linked(&self, a: usize, b: usize) -> bool {
        self.frames[a].cel == self.frames[b].cel
    }

    /// The first frame that has the same cel, which may be this one.
    pub(crate) fn first_link(&self, frame: usize) -> usize {
        self.links(frame).next().unwrap_or(frame)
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
        let new = |frame: &usize| !std::mem::replace(&mut seen[self.frames[*frame].cel], true);
        (0..self.frames.len()).filter(new).collect()
    }

    /// The given frames without those linked to one before them.
    pub(crate) fn unique(&self, frames: impl Iterator<Item = usize>) -> Vec<usize> {
        let mut seen = vec![false; self.cels.len()];
        frames.filter(|frame| !std::mem::replace(&mut seen[self.frames[*frame].cel], true)).collect()
    }

    /// Gives a frame another cel of its own.
    pub(crate) fn set(&mut self, frame: usize, image: Arc<Image>, opacity: u8) {
        self.replace(frame, Cel::new(image, opacity));
    }

    fn replace(&mut self, frame: usize, cel: Cel) {
        if self.is_linked(frame) {
            self.frames[frame].cel = self.cels.len();
            self.cels.push(cel);
        } else {
            let place = self.frames[frame].cel;
            self.cels[place] = cel;
        }
    }

    /// Gives a frame a cel of its own that is like the one of `source`.
    fn set_copy(&mut self, frame: usize, source: usize) {
        self.replace(frame, self.cels[self.frames[source].cel].copy());
    }

    /// Has a frame look just like `source`, with the same cel.
    pub(crate) fn link(&mut self, frame: usize, source: usize) {
        let place = self.frames[source];
        let before = std::mem::replace(&mut self.frames[frame], place);
        self.drop_unused(before.cel);
    }

    pub(crate) fn unlink(&mut self, frame: usize) {
        if self.is_linked(frame) {
            self.set_copy(frame, frame);
        }
    }

    pub(crate) fn insert(&mut self, frame: usize, image: Arc<Image>, opacity: u8) {
        let place = Place {
            cel: self.cels.len(),
            z_index: 0,
        };
        self.frames.insert(frame, place);
        self.cels.push(Cel::new(image, opacity));
    }

    /// Inserts a frame with a cel of its own that is like the one of `source`.
    pub(crate) fn insert_copy(&mut self, frame: usize, source: usize) {
        let Place { cel, z_index } = self.frames[source];
        self.frames.insert(frame, Place { cel: self.cels.len(), z_index });
        self.cels.push(self.cels[cel].copy());
    }

    /// Inserts a frame linked to `source`.
    pub(crate) fn insert_link(&mut self, frame: usize, source: usize) {
        self.frames.insert(frame, self.frames[source]);
    }

    pub(crate) fn remove(&mut self, frame: usize) {
        let before = self.frames.remove(frame);
        self.drop_unused(before.cel);
    }

    pub(crate) fn move_frame(&mut self, from: usize, to: usize) {
        let place = self.frames.remove(from);
        self.frames.insert(to, place);
    }

    /// Puts the frames in another order, given by where each was before.
    pub(crate) fn arrange(&mut self, order: &[usize]) {
        self.frames = order.iter().map(|frame| self.frames[*frame]).collect();
    }

    /// Inserts copies of some frames before the frame `to`. They are linked to
    /// each other as those are, and also to those if they are to be `shared`.
    pub(crate) fn insert_copies(&mut self, frames: &[usize], to: usize, shared: bool) {
        let mut copies = vec![None; self.cels.len()];
        let mut places = Vec::new();
        for frame in frames {
            let Place { mut cel, z_index } = self.frames[*frame];
            if !shared {
                cel = *copies[cel].get_or_insert_with(|| {
                    self.cels.push(self.cels[cel].copy());
                    self.cels.len() - 1
                });
            }
            places.push(Place { cel, z_index });
        }
        self.frames.splice(to..to, places);
    }

    /// Only some frames, linked to each other as they are here.
    pub(crate) fn picked(&self, frames: &[usize]) -> Self {
        let mut picked = self.clone();
        picked.arrange(frames);
        picked.tidy();
        picked
    }

    /// Links frames to others that have the very same, if there are any.
    pub(crate) fn link_to_same(&mut self, frames: Range<usize>) {
        for frame in frames.clone() {
            let cel = &self.cels[self.frames[frame].cel];
            let is_same = |other: &usize| {
                let other = &self.cels[self.frames[*other].cel];
                (other.opacity, other.area) == (cel.opacity, cel.area)
                    && other.user_data == cel.user_data
                    && other.image == cel.image
            };
            let mut others = (0..self.frames.len()).filter(|other| !frames.contains(other));
            let same = others.find(is_same).filter(|_| !cel.image.is_blank());
            if let Some(same) = same {
                self.frames[frame].cel = self.frames[same].cel;
            }
        }
        self.tidy();
    }

    /// Turns the order of some frames around. Each keeps its cel, so those that
    /// were linked still are.
    fn reverse(&mut self, frames: RangeInclusive<usize>) {
        self.frames[frames].reverse();
    }

    fn drop_unused(&mut self, cel: usize) {
        if self.frames.iter().any(|place| place.cel == cel) {
            return;
        }
        self.cels.swap_remove(cel);
        let moved = self.cels.len();
        for other in self.frames.iter_mut().filter(|other| other.cel == moved) {
            other.cel = cel;
        }
    }

    /// Empties a frame, but keeps what it had until [`Self::tidy`].
    fn vacate(&mut self, frame: usize) {
        let blank = blank_like(&self[frame]);
        self.frames[frame] = Place {
            cel: self.cels.len(),
            z_index: 0,
        };
        self.cels.push(Cel::new(blank, 255));
    }

    /// Puts some frames of `source` here, from the frame `to` on. They stay
    /// linked to each other. If they are to be `shared`, `source` is what was
    /// here before, and they also stay linked to the others from there. Needs
    /// [`Self::tidy`] afterwards.
    pub(crate) fn put(&mut self, source: &Self, frames: RangeInclusive<usize>, to: usize, shared: bool) {
        let mut copies = vec![None; source.cels.len()];
        for (offset, frame) in frames.enumerate() {
            let Place { cel, z_index } = source.frames[frame];
            let cel = if shared {
                cel
            } else {
                *copies[cel].get_or_insert_with(|| {
                    self.cels.push(source.cels[cel].copy());
                    self.cels.len() - 1
                })
            };
            self.frames[to + offset] = Place { cel, z_index };
        }
    }

    /// Drops the cels that no frame has any more.
    pub(crate) fn tidy(&mut self) {
        let mut kept = vec![None; self.cels.len()];
        let mut cels = Vec::new();
        for place in &mut self.frames {
            place.cel = *kept[place.cel].get_or_insert_with(|| {
                cels.push(self.cels[place.cel].clone());
                cels.len() - 1
            });
        }
        self.cels = cels;
    }

    /// Exchanges the images, by the frame. Linked frames that get different ones
    /// are no longer linked.
    pub(crate) fn map_frames(&mut self, mut new: impl FnMut(usize, &Arc<Image>) -> Arc<Image>) {
        // The cels that each has become, with one of the frames.
        let mut parts: Vec<Vec<usize>> = vec![Vec::new(); self.cels.len()];
        let mut old: Vec<Option<Arc<Image>>> = vec![None; self.cels.len()];
        for frame in 0..self.frames.len() {
            let cel = self.frames[frame].cel;
            let before = Arc::clone(old[cel].get_or_insert_with(|| Arc::clone(&self.cels[cel].image)));
            let image = new(frame, &before);
            let same = parts[cel].iter().find(|part| {
                let other = &self.cels[**part].image;
                Arc::ptr_eq(other, &image) || *other == image
            });
            self.frames[frame].cel = match same {
                Some(part) => *part,
                None => {
                    let place = if parts[cel].is_empty() {
                        cel
                    } else {
                        self.cels.push(self.cels[cel].copy());
                        self.cels.len() - 1
                    };
                    self.cels[place].image = image;
                    parts[cel].push(place);
                    place
                }
            };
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
        &self.cels[self.frames[frame].cel].image
    }
}

impl IndexMut<usize> for Cels {
    fn index_mut(&mut self, frame: usize) -> &mut Arc<Image> {
        &mut self.cels[self.frames[frame].cel].image
    }
}

/// Whether both have the same on every frame, with the same links.
impl PartialEq for Cels {
    fn eq(&self, other: &Self) -> bool {
        self.frames.len() == other.frames.len()
            && self.cels.len() == other.cels.len()
            && (0..self.frames.len()).all(|frame| {
                self.first_link(frame) == other.first_link(frame)
                    && self.opacity(frame) == other.opacity(frame)
                    && self.z_index(frame) == other.z_index(frame)
                    && self.area(frame) == other.area(frame)
                    && self.user_data(frame) == other.user_data(frame)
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

    /// A range of the same size somewhere else, given its first layer and frame.
    pub fn moved_to(&self, layer: usize, frame: usize) -> Self {
        Self {
            layers: (layer, layer + self.layers.1 - self.layers.0),
            frames: (frame, frame + self.frames.1 - self.frames.0),
        }
    }

    pub fn is_single(&self) -> bool {
        self.layers.0 == self.layers.1 && self.frames.0 == self.frames.1
    }

    pub fn has_several_frames(&self) -> bool {
        self.frames.0 < self.frames.1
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
        self.named(t!("core.cels.link_cels")).edit(None, |state| {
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
        self.named(t!("core.cels.unlink_cels")).edit(None, |state| {
            for layer in layers {
                for frame in range.frames() {
                    state.sprite.layers[layer].cels.unlink(frame);
                }
            }
        });
    }

    /// Turns the order of the frames of a range around, on all layers and with
    /// their durations. Like when moving one, tags and slice keys stay with the
    /// positions they are at.
    pub fn reverse_frames(&mut self, range: &CelRange) {
        self.reverse_order(&range.frames().collect::<Vec<_>>());
    }

    pub fn can_reverse_cels(&self, range: &CelRange) -> bool {
        range.has_several_frames() && self.can_change_cels(range)
    }

    /// The same for only the cels in a range. The durations stay.
    pub fn reverse_cels(&mut self, range: &CelRange) {
        if !self.can_reverse_cels(range) {
            return;
        }
        let layers = self.open_layers(range);
        self.named(t!("core.cels.reverse_cels")).edit(None, |state| {
            for layer in layers {
                state.sprite.layers[layer].cels.reverse(range.frames());
            }
        });
    }

    /// Whether there are any cels in a range that can be changed at all.
    pub fn can_change_cels(&self, range: &CelRange) -> bool {
        !self.open_layers(range).is_empty()
    }

    /// The same without the background, which is always at the bottom and solid.
    fn arranged_layers(&self, range: &CelRange) -> Vec<usize> {
        self.sprite().without_background(&self.open_layers(range))
    }

    /// Whether there are any cels in a range that can be fainter, or go in front
    /// of others.
    pub fn can_arrange_cels(&self, range: &CelRange) -> bool {
        !self.arranged_layers(range).is_empty()
    }

    /// Sets the opacity of the cels in a range, and of those linked to them.
    pub fn set_cel_opacity(&mut self, range: &CelRange, opacity: u8) {
        let layers = self.arranged_layers(range);
        let differs = |layer: &usize| {
            let cels = &self.state.sprite.layers[*layer].cels;
            range.frames().any(|frame| cels.opacity(frame) != opacity)
        };
        if !layers.iter().any(differs) {
            return;
        }
        self.named(t!("core.cels.cel_opacity")).edit(Some(Merge::CelOpacity(*range)), |state| {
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
        self.named(t!("core.cels.clear_cels")).edit(None, |state| {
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
        self.named(t!("core.cels.duplicate_cels")).edit(None, |state| {
            let sprite = &mut state.sprite;
            sprite.extend_frames(copies.frames.1 + 1, count);
            for layer in layers {
                let cels = &mut sprite.layers[layer].cels;
                for frame in range.frames() {
                    if linked {
                        cels.link(frame + count, frame);
                    } else {
                        cels.set_copy(frame + count, frame);
                        cels.set_z_index(frame + count, cels.z_index(frame));
                    }
                }
            }
            state.frame = copies.frames.1.min(state.frame + count);
        });
        copies
    }

    /// Whether the cels of a range could go to `to`, a range of the same size.
    /// It may reach past the last frame, but has to start right after it at
    /// most. Groups in the range are left out, but no cel may end up on one, and
    /// references only on layers for them.
    pub fn can_move_cels(&self, range: &CelRange, to: &CelRange, copy: bool) -> bool {
        let sprite = &self.state.sprite;
        let size = |range: &CelRange| range.moved_to(0, 0);
        let mut cels = std::iter::zip(range.layers(), to.layers())
            .filter(|(from, _)| !sprite.layers[*from].is_group())
            .peekable();
        size(range) == size(to)
            && range != to
            && to.layers.1 < sprite.layers.len()
            && to.frames.0 <= sprite.frames.len()
            && to.frames.1 < MAX_FRAMES
            && cels.peek().is_some()
            && cels.all(|(from, to)| {
                let (source, target) = (&sprite.layers[from], &sprite.layers[to]);
                let open = !target.is_group() && !sprite.is_locked(to);
                open && source.is_reference() == target.is_reference() && (copy || !sprite.is_locked(from))
            })
    }

    /// Moves or copies the cels of a range, over what is there. Adds frames if
    /// the sprite ends before that. Links between them stay, and also those to
    /// others on the same layer, except that copies are only linked on layers
    /// that prefer it. On the background, artwork from other layers goes on top of
    /// what is there. Elsewhere it is cut into tiles on tilemaps, for which their
    /// tilesets may turn out too small.
    pub fn move_cels(&mut self, range: &CelRange, to: &CelRange, copy: bool) -> Result<(), CanvasError> {
        if !self.can_move_cels(range, to, copy) {
            return Ok(());
        }
        self.commit();
        let mut sprite = self.state.sprite.clone();
        sprite.extend_frames(to.frames.1 + 1, 1);
        let mut moving = Vec::new();
        let to_frame = to.frames.0;
        for (from, to) in std::iter::zip(range.layers(), to.layers()) {
            if sprite.layers[from].is_group() {
                continue;
            }
            let mut cels = sprite.layers[from].cels.clone();
            let tilesets = (sprite.layers[from].tileset(), sprite.layers[to].tileset());
            if tilesets.0 != tilesets.1 {
                for frame in range.frames() {
                    // Only once if linked.
                    if (range.frames.0..frame).all(|other| !cels.are_linked(frame, other)) {
                        cels[frame] = sprite.converted(&cels[frame], tilesets.0, tilesets.1)?;
                    }
                }
            }
            if sprite.is_background(to) && from != to {
                sprite.put_over_background(&mut cels, range.frames(), to_frame);
            }
            moving.push((from, to, cels));
        }
        if !copy {
            for (from, _, _) in &moving {
                let cels = &mut sprite.layers[*from].cels;
                range.frames().for_each(|frame| cels.vacate(frame));
            }
        }
        for (from, to_layer, cels) in &moving {
            let layer = &mut sprite.layers[*to_layer];
            let shared = from == to_layer && (!copy || layer.continuous);
            layer.cels.put(cels, range.frames(), to.frames.0, shared);
        }
        for layer in range.layers().chain(to.layers()) {
            sprite.layers[layer].cels.tidy();
        }
        let (layer, frame) = (self.state.layer, self.state.frame);
        self.or_named(t!("core.cels.move_cels")).edit(None, |state| {
            state.sprite = sprite;
            if range.contains(layer, frame) {
                state.layer = layer - range.layers.0 + to.layers.0;
                state.frame = frame - range.frames.0 + to.frames.0;
            }
        });
        Ok(())
    }

    /// Shows the cels in a range further in front of the other layers, or
    /// further behind with a negative number. Those linked to them stay.
    pub fn shift_cel_order(&mut self, range: &CelRange, by: i16) {
        self.set_cel_order(range, |z_index| z_index.saturating_add(by));
    }

    pub fn can_reset_cel_order(&self, range: &CelRange) -> bool {
        self.open_layers(range).into_iter().any(|layer| {
            let cels = &self.state.sprite.layers[layer].cels;
            range.frames().any(|frame| cels.z_index(frame) != 0)
        })
    }

    /// Has the layers decide again.
    pub fn reset_cel_order(&mut self, range: &CelRange) {
        self.set_cel_order(range, |_| 0);
    }

    fn set_cel_order(&mut self, range: &CelRange, change: impl Fn(i16) -> i16) {
        let layers = self.arranged_layers(range);
        let differs = |layer: &usize| {
            let cels = &self.state.sprite.layers[*layer].cels;
            range.frames().any(|frame| change(cels.z_index(frame)) != cels.z_index(frame))
        };
        if !layers.iter().any(differs) {
            return;
        }
        self.named(t!("core.cels.cel_order")).edit(None, |state| {
            for layer in layers {
                let cels = &mut state.sprite.layers[layer].cels;
                for frame in range.frames() {
                    cels.set_z_index(frame, change(cels.z_index(frame)));
                }
            }
        });
    }
}

impl Sprite {
    /// Adds empty frames until there are `count`. Their durations repeat those
    /// of the last few.
    pub(crate) fn extend_frames(&mut self, count: usize, repeat: usize) {
        while self.frames.len() < count {
            let last = self.frames.len();
            self.frames.push(self.frames[last - repeat].clone());
            for layer in &mut self.layers {
                if layer.is_reference() && layer.continuous {
                    layer.cels.insert_link(last, last - 1);
                    continue;
                }
                let blank = blank_like(&layer.cels[last - 1]);
                layer.cels.insert(last, blank, 255);
            }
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
    cels.set_z_index(frame, 0);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Color, decode_aseprite, encode_aseprite};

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
    fn reversing_takes_everything_along() {
        let mut doc = four();
        doc.set_frame_duration(1, 200);
        doc.set_frame_duration(3, 400);
        doc.link_cels(&frames(1, 2));
        doc.set_cel_opacity(&frames(1, 1), 128);
        doc.shift_cel_order(&frames(2, 2), 3);
        doc.add_layer();
        doc.select_frame(3);
        doc.stamp(0, 0, 1, BLUE);
        doc.toggle_layer_locked(1);
        let before = doc.sprite().clone();
        let durations = |doc: &Document| durations_of(doc.sprite());
        let z_indexes = |doc: &Document| [0, 1, 2, 3].map(|frame| doc.sprite().layers()[0].z_index(frame));

        // All layers, whichever the range is of. The active frame stays.
        doc.reverse_frames(&frames(1, 3));
        assert_eq!(durations(&doc), [100, 400, 100, 200]);
        assert_eq!(links(&doc, 0), [0, 1, 2, 2]);
        assert_eq!(z_indexes(&doc), [0, 0, 3, 0]);
        assert_eq!((at(&doc, 1), at(&doc, 3)), (Some(BLUE), Some([255, 0, 0, 128])));
        assert_eq!(doc.active_frame(), 3);
        doc.undo();
        assert!(*doc.sprite() == before);

        // One with links to outside the range.
        doc.reverse_frames(&frames(2, 3));
        assert_eq!(links(&doc, 0), [0, 1, 2, 1]);
        doc.reverse_frames(&frames(2, 3));
        assert!(*doc.sprite() == before);

        // Only the cels of one layer, unless it is locked.
        doc.reverse_cels(&frames(0, 3));
        assert_eq!(durations(&doc), durations_of(&before));
        assert_eq!(links(&doc, 0), [0, 1, 1, 3]);
        assert_eq!(z_indexes(&doc), [0, 3, 0, 0]);
        assert_eq!(at(&doc, 3), Some(BLUE));
        assert!(!doc.can_reverse_cels(&CelRange::between((1, 0), (1, 3))));
        assert!(!doc.can_reverse_cels(&frames(2, 2)));
    }

    fn durations_of(sprite: &Sprite) -> Vec<u16> {
        sprite.frames().iter().map(|frame| frame.duration_ms).collect()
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

    #[test]
    fn moving_keeps_links_and_copying_makes_new_ones() {
        let mut doc = four();
        doc.link_cels(&frames(1, 2));
        doc.set_cel_opacity(&frames(1, 1), 99);
        doc.shift_cel_order(&frames(2, 2), 3);
        // Over itself, and past the end.
        doc.select_frame(1);
        doc.move_cels(&frames(1, 2), &frames(2, 3), false).unwrap();
        assert_eq!(links(&doc, 0), [0, 1, 2, 2]);
        assert_eq!((at(&doc, 1), at(&doc, 2)), (Some([0; 4]), Some([255, 0, 0, 99])));
        let z = |doc: &Document| -> Vec<i16> {
            let layer = &doc.sprite().layers()[0];
            (0..doc.sprite().frames().len()).map(|frame| layer.z_index(frame)).collect()
        };
        assert_eq!((z(&doc), doc.active_frame()), (vec![0, 0, 0, 3], 2));
        doc.move_cels(&frames(3, 3), &frames(4, 4), false).unwrap();
        assert_eq!((links(&doc, 0), z(&doc)), (vec![0, 1, 2, 3, 2], vec![0, 0, 0, 0, 3]));
        // Only right after the end.
        assert!(!doc.can_move_cels(&frames(4, 4), &frames(6, 6), false));

        doc.move_cels(&frames(2, 4), &frames(0, 2), true).unwrap();
        assert_eq!(links(&doc, 0), [0, 1, 0, 3, 4]);
        doc.toggle_layer_continuous(0);
        doc.move_cels(&frames(0, 0), &frames(1, 1), true).unwrap();
        assert_eq!(links(&doc, 0), [0, 0, 0, 3, 4]);
    }

    #[test]
    fn moving_to_other_layers() {
        let mut doc = four();
        doc.link_cels(&frames(1, 2));
        doc.add_layer();
        doc.add_layer();
        doc.group_layer();
        let cel = |layer, frame| CelRange::between((layer, frame), (layer, frame));
        // Not onto a group, and from or to a locked layer.
        assert!(!doc.can_move_cels(&cel(0, 1), &cel(3, 1), false));
        doc.toggle_layer_locked(0);
        assert!(!doc.can_move_cels(&cel(0, 1), &cel(1, 1), false));
        assert!(doc.can_move_cels(&cel(0, 1), &cel(1, 1), true));
        assert!(!doc.can_move_cels(&cel(1, 1), &cel(0, 1), true));
        doc.toggle_layer_locked(0);

        doc.select_layer(0);
        doc.select_frame(2);
        let range = CelRange::between((0, 1), (1, 2));
        doc.move_cels(&range, &range.moved_to(1, 0), false).unwrap();
        assert_eq!((doc.active_layer(), doc.active_frame()), (1, 1));
        assert_eq!((links(&doc, 0), links(&doc, 1)), (vec![0, 1, 2, 3], vec![0, 0, 2, 3]));
        assert!(doc.sprite().layers()[0].cel(1).is_blank());
        doc.undo();
        assert_eq!(links(&doc, 0), [0, 1, 1, 3]);
    }

    #[test]
    fn moving_between_pixels_and_tiles() {
        let mut doc = four();
        doc.link_cels(&frames(1, 2));
        doc.add_tilemap(None, 2, 2);
        let range = frames(1, 2);
        doc.move_cels(&range, &range.moved_to(1, 1), false).unwrap();
        let sprite = doc.sprite();
        assert_eq!((at(&doc, 1), links(&doc, 1)), (Some(RED), vec![0, 1, 1, 3]));
        // The empty tile and one with the pixel.
        assert_eq!((sprite.tilesets()[0].tiles.len(), sprite.layers()[1].cel(1).width()), (2, 2));
        let before = doc.sprite().flatten(1);
        doc.move_cels(&range.moved_to(1, 1), &range, false).unwrap();
        assert!(doc.sprite().layers()[1].cel(1).is_blank());
        assert_eq!((doc.sprite().flatten(1), links(&doc, 0)), (before, vec![0, 1, 1, 3]));
    }

    #[test]
    fn the_order_of_cels_is_that_of_aseprite() {
        let mut doc = Document::new(1, 1);
        for _ in 0..3 {
            doc.add_layer();
        }
        doc.select_layer(2);
        doc.group_layer();
        // In our own order: two layers, one inside a group, the group, and one
        // above it. Aseprite counts the group before its contents.
        let order = |doc: &Document| doc.sprite().drawing_order(0);
        assert_eq!(order(&doc), [0, 1, 2, 3, 4]);
        let cel = |layer| CelRange::between((layer, 0), (layer, 0));
        doc.shift_cel_order(&cel(0), 1);
        assert_eq!(order(&doc), [1, 0, 3, 2, 4]);
        doc.shift_cel_order(&cel(4), -1);
        assert_eq!(order(&doc), [1, 0, 3, 4, 2]);
        doc.shift_cel_order(&cel(0), i16::MAX);
        assert_eq!(order(&doc), [1, 3, 4, 2, 0]);
        // Merged groups stay together, and count as one.
        doc.state.sprite.blend_groups = true;
        assert_eq!(order(&doc), [1, 4, 2, 3, 0]);
        let loaded = decode_aseprite(&encode_aseprite(doc.sprite())).unwrap();
        assert!(loaded.unsupported.is_empty());
        assert_eq!(&loaded.sprite, doc.sprite());
        doc.reset_cel_order(&CelRange::between((0, 0), (4, 0)));
        assert_eq!(order(&doc), [0, 1, 2, 3, 4]);
    }

    #[test]
    fn cels_in_front_are_seen_and_picked() {
        let mut doc = four();
        doc.add_layer();
        doc.select_frame(1);
        doc.stamp(0, 0, 1, BLUE);
        doc.commit();
        assert_eq!((at(&doc, 1), doc.sprite().layer_at(1, 0, 0)), (Some(BLUE), Some(1)));
        doc.shift_cel_order(&frames(1, 1), 1);
        assert_eq!((at(&doc, 1), doc.sprite().layer_at(1, 0, 0)), (Some(RED), Some(0)));
    }
}
