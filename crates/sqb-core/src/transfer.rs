//! Copying cels, frames and layers, and putting them into the same sprite again
//! or into another one. That may have another size, other colors, layers and
//! tilesets.

use std::{borrow::Cow, collections::HashMap, sync::Arc};

use crate::{
    BlendMode, CanvasError, CelRange, Document, Frame, Image, Layer, LayerKind, MAX_FRAMES, MAX_LAYERS, Pixel, Sprite, Tile,
    canvas::{MAX_PIXELS, picture_of},
    cels::{Cels, blank_like},
    document::{copy_name, new_layer},
};

/// Something copied from a sprite, as it was then.
#[derive(Clone, Debug)]
pub struct Excerpt {
    sprite: Sprite,
    part: Part,
}

#[derive(Clone, Debug)]
enum Part {
    Cels(CelRange),
    /// In order.
    Frames(Vec<usize>),
    /// From bottom to top, without those in others of them. With a frame to show
    /// them on.
    Layers(Vec<usize>, usize),
}

/// Where a copy ended up.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Inserted {
    Cels(CelRange),
    Frames(Vec<usize>),
    Layers(Vec<usize>),
}

impl Excerpt {
    /// None if there are only groups, as those have no cels.
    pub fn of_cels(sprite: &Sprite, range: &CelRange) -> Option<Self> {
        let any = range.fits(sprite) && range.layers().any(|layer| !sprite.layers[layer].is_group());
        any.then(|| Self { sprite: sprite.clone(), part: Part::Cels(*range) })
    }

    pub fn of_frames(sprite: &Sprite, frames: &[usize]) -> Option<Self> {
        let any = !frames.is_empty() && frames.iter().all(|frame| *frame < sprite.frames.len());
        any.then(|| Self { sprite: sprite.clone(), part: Part::Frames(frames.to_vec()) })
    }

    /// With everything that is in them or clipped to them. `frame` is the one that shows.
    pub fn of_layers(sprite: &Sprite, layers: &[usize], frame: usize) -> Option<Self> {
        let layers = sprite.with_clipped(layers);
        (!layers.is_empty()).then(|| Self { sprite: sprite.clone(), part: Part::Layers(layers, frame) })
    }

    /// What it looks like, in plain colors. Only the first frame of several.
    pub fn picture(&self) -> Image {
        let (layers, frame) = match &self.part {
            Part::Frames(frames) => return self.sprite.flatten(frames[0]),
            Part::Cels(range) => (range.layers().collect(), *range.frames().start()),
            Part::Layers(layers, frame) => (layers.clone(), *frame),
        };
        let mut sprite = self.sprite.clone();
        let chosen = match &self.part {
            Part::Layers(..) => sprite.with_contents(&layers),
            _ => (0..sprite.layers.len()).map(|layer| layers.contains(&layer)).collect(),
        };
        for layer in layers {
            let parents: Vec<_> = sprite.parents(layer).collect();
            for index in parents.into_iter().chain([layer]) {
                sprite.layers[index].visible = true;
                if let Some(base) = sprite.base_of(index) {
                    sprite.layers[base].visible = true;
                }
            }
        }
        sprite.with_only(&chosen).flatten(frame)
    }
}

/// An image, with the tilesets and palettes that it had and has.
type Done = (*const Image, Option<usize>, Option<usize>, (usize, usize));

/// Turns what one sprite has into the same for another.
struct Porter<'a> {
    from: &'a Sprite,
    to: Sprite,
    /// The palettes of the frames that are put in, by their numbers in `from` and `to`.
    palettes: Vec<(usize, usize)>,
    /// Those that it is about now.
    pair: (usize, usize),
    colors: HashMap<(Pixel, (usize, usize)), Pixel>,
    /// What has been done, by the image and the tilesets it is for. The images
    /// stay alive as long as `from`.
    done: HashMap<Done, Arc<Image>>,
    /// The tilesets of `from`, with the colors of `to`.
    tiles: HashMap<usize, Vec<Arc<Image>>>,
    /// Which tilesets have become which.
    tilesets: HashMap<usize, usize>,
    /// How many more pixels there may be.
    room: u64,
    /// How many layers have been added below all others.
    raised: usize,
}

impl<'a> Porter<'a> {
    fn new(from: &'a Sprite, to: Sprite) -> Self {
        Self {
            palettes: Vec::new(),
            pair: (0, 0),
            colors: HashMap::new(),
            done: HashMap::new(),
            tiles: HashMap::new(),
            tilesets: HashMap::new(),
            room: MAX_PIXELS.max(to.weight()) - to.weight(),
            raised: 0,
            from,
            to,
        }
    }

    /// Which palettes come together when some frames go to where the one at `at` is.
    fn pair_up(&mut self, frames: &[usize], at: usize) {
        let new = self.to.frames.iter().skip(at);
        let pairs = std::iter::zip(frames, new).map(|(old, new)| (self.from.frames[*old].palette, new.palette));
        self.palettes = pairs.collect();
        self.pair = self.palettes[0];
    }

    fn recolored(&mut self, image: &Arc<Image>) -> Arc<Image> {
        let palettes = (self.from.colors(self.pair.0).0, self.to.colors(self.pair.1).0);
        let same = self.from.color_mode == self.to.color_mode && (!self.from.is_indexed() || palettes.0 == palettes.1);
        if same || image.is_blank() {
            return Arc::clone(image);
        }
        let palettes = (Arc::clone(palettes.0), Arc::clone(palettes.1));
        // Finding the closest color takes long.
        for pixel in image.sheets().flatten() {
            self.colors.entry((*pixel, self.pair)).or_insert_with(|| {
                let index = self.from.is_indexed().then_some(usize::from(pixel[0]));
                self.to.pixel_in(&palettes.1, self.from.resolve_in(&palettes.0, *pixel), index)
            });
        }
        Arc::new(image.map(|pixel| self.colors.get(&(pixel, self.pair)).copied().unwrap_or(pixel)))
    }

    /// The tiles of a tileset in the colors of the other sprite.
    fn recolored_tiles(&mut self, tileset: usize) -> Vec<Arc<Image>> {
        if let Some(tiles) = self.tiles.get(&tileset) {
            return tiles.clone();
        }
        let from = self.from;
        let tiles: Vec<_> = from.tilesets[tileset].tiles.iter().map(|tile| self.recolored(tile)).collect();
        self.tiles.insert(tileset, tiles.clone());
        tiles
    }

    /// Whether the tiles in some cels are the same in both tilesets.
    fn has_tiles(&mut self, tileset: usize, to: usize, cels: &Cels) -> bool {
        let from = self.from;
        let (old, new) = (&from.tilesets[tileset], &self.to.tilesets[to]);
        if (old.tile_width, old.tile_height) != (new.tile_width, new.tile_height) {
            return false;
        }
        let tiles = self.recolored_tiles(tileset);
        let new = &self.to.tilesets[to].tiles;
        let used = cels.iter().flat_map(|cel| cel.sheets().flatten().map(|pixel| Tile::from_pixel(*pixel)));
        let mut known = vec![false; tiles.len()];
        for index in used.map(|tile| usize::from(tile.index)) {
            // A tile that is not there cannot be any other.
            if known.get(index).is_none_or(|known| !known) {
                if tiles.get(index).is_none() || tiles.get(index) != new.get(index) {
                    return false;
                }
                known[index] = true;
            }
        }
        true
    }

    /// The tileset for a layer with these cels. It is added unless there already
    /// is one for them.
    fn tileset(&mut self, tileset: usize, cels: &Cels) -> Result<usize, CanvasError> {
        if let Some(known) = self.tilesets.get(&tileset).copied()
            && self.has_tiles(tileset, known, cels)
        {
            return Ok(known);
        }
        let tiles = self.recolored_tiles(tileset);
        let from = self.from;
        let set = &from.tilesets[tileset];
        let found = (0..self.to.tilesets.len()).find(|index| {
            let same_name = self.to.tilesets[*index].name == set.name;
            let whole = self.to.tilesets[*index].tiles.starts_with(&tiles);
            (same_name || whole) && self.has_tiles(tileset, *index, cels)
        });
        let index = match found {
            Some(index) => index,
            None => {
                self.take_room(tiles.len() as u64 * u64::from(set.tile_width) * u64::from(set.tile_height))?;
                let mut new = set.clone();
                new.name = free_name(&set.name, |name| self.to.tilesets.iter().any(|set| set.name == name));
                new.tiles = tiles;
                self.to.tilesets.push(new);
                self.to.tilesets.len() - 1
            }
        };
        self.tilesets.insert(tileset, index);
        Ok(index)
    }

    fn take_room(&mut self, pixels: u64) -> Result<(), CanvasError> {
        self.room = self.room.checked_sub(pixels).ok_or(CanvasError::TooLarge)?;
        Ok(())
    }

    /// The cels of a layer on some frames, for one of the given kind in the other
    /// sprite.
    fn cels(&mut self, layer: usize, frames: &[usize], kind: LayerKind) -> Result<Cels, CanvasError> {
        let from = self.from;
        let old = &from.layers[layer];
        let mut cels = old.cels.picked(frames);
        let set = old.tileset();
        let target = match kind {
            LayerKind::Tilemap { tileset } => Some(tileset),
            _ => None,
        };
        let same_tiles = match (set, target) {
            (Some(set), Some(target)) => self.has_tiles(set, target, &cels),
            _ => false,
        };
        let mut failed = None;
        let pairs = std::mem::take(&mut self.palettes);
        cels.map_frames(|frame, cel| {
            self.pair = pairs.get(frame).copied().unwrap_or(self.pair);
            let key = (Arc::as_ptr(cel), set, target, self.pair);
            if let Some(done) = self.done.get(&key) {
                return Arc::clone(done);
            }
            let new = self.image(cel, kind, set, same_tiles).unwrap_or_else(|error| {
                failed = Some(error);
                Arc::clone(cel)
            });
            self.done.insert(key, Arc::clone(&new));
            new
        });
        self.pair = pairs.first().copied().unwrap_or(self.pair);
        self.palettes = pairs;
        failed.map_or(Ok(cels), Err)
    }

    /// An image of a layer with a tileset, for a layer of another kind.
    fn image(&mut self, cel: &Arc<Image>, kind: LayerKind, set: Option<usize>, same_tiles: bool) -> Result<Arc<Image>, CanvasError> {
        let from = self.from;
        let target = match kind {
            LayerKind::Tilemap { tileset } => Some(tileset),
            _ => None,
        };
        Ok(match kind {
            LayerKind::Group => Arc::clone(cel),
            LayerKind::Reference => self.recolored(cel),
            _ if same_tiles => {
                let set = &from.tilesets[set.unwrap_or(0)];
                resized(cel, set.grid_size(self.to.width, self.to.height))
            }
            _ => {
                let picture = match set {
                    Some(set) => Arc::new(picture_of(&from.tilesets[set], cel, (from.width, from.height))),
                    None => Arc::clone(cel),
                };
                let size = (self.to.width, self.to.height);
                if !cel.is_blank() && target.is_none() {
                    self.take_room(u64::from(size.0) * u64::from(size.1))?;
                }
                let picture = resized(&self.recolored(&picture), size);
                match target {
                    Some(_) => self.to.converted(&picture, None, target)?,
                    None => picture,
                }
            }
        })
    }

    /// A layer like another, with nothing on it yet, and what it has on some
    /// frames.
    fn layer(&mut self, layer: usize, frames: &[usize]) -> Result<(Layer, Cels), CanvasError> {
        let from = self.from;
        let old = &from.layers[layer];
        let kind = match old.tileset() {
            Some(set) => LayerKind::Tilemap { tileset: self.tileset(set, &old.cels.picked(frames))? },
            None => old.kind,
        };
        let cels = self.cels(layer, frames, kind)?;
        let mut new = Layer {
            name: free_name(&old.name, |name| self.to.layers.iter().any(|layer| layer.name == name)),
            kind,
            background: false,
            id: None,
            cels: new_layer(&self.to, kind, "", 0).cels,
            ..old.clone()
        };
        if new.is_group() && !self.from.blend_groups {
            // It never had any effect.
            (new.opacity, new.blend) = (255, BlendMode::Normal);
        }
        self.to.blend_groups |= new.is_group() && (new.opacity != 255 || new.blend != BlendMode::Normal);
        Ok((new, cels))
    }

    /// Adds a layer above all others that has something on some frames only.
    fn add_on_top(&mut self, layer: usize, frames: &[usize], at: usize) -> Result<usize, CanvasError> {
        if self.to.layers.len() >= MAX_LAYERS {
            return Err(CanvasError::TooManyLayers);
        }
        let (mut new, cels) = self.layer(layer, frames)?;
        (new.level, new.clipped) = (0, false);
        new.cels.put(&cels, 0..=frames.len() - 1, at, false);
        new.cels.tidy();
        self.to.layers.push(new);
        Ok(self.to.layers.len() - 1)
    }

    /// Adds empty frames until there are `count`. They last as long as those that
    /// come to them, the first of which goes to `at`.
    fn extend_frames(&mut self, count: usize, frames: &[usize], at: usize) -> Result<(), CanvasError> {
        if count > MAX_FRAMES {
            return Err(CanvasError::TooManyFrames);
        }
        let before = self.to.frames.len();
        self.to.extend_frames(count, 1);
        for frame in before..self.to.frames.len() {
            if let Some(source) = frame.checked_sub(at).and_then(|offset| frames.get(offset)) {
                self.to.frames[frame].duration_ms = self.from.frames[*source].duration_ms;
            }
        }
        Ok(())
    }

    /// The layers that have something of their own to offer or to take, from top to
    /// bottom. References are for themselves.
    fn drawn_layers(sprite: &Sprite, references: bool) -> Vec<usize> {
        let layers = (0..sprite.layers.len()).rev();
        layers.filter(|i| !sprite.layers[*i].is_group() && sprite.layers[*i].is_reference() == references).collect()
    }

    /// Puts cels over what is there, starting with the topmost on the `active`
    /// layer.
    fn insert_cels(&mut self, range: &CelRange, active: usize, at: usize) -> Result<Inserted, CanvasError> {
        let frames: Vec<_> = range.frames().collect();
        self.extend_frames(at + frames.len(), &frames, at)?;
        self.pair_up(&frames, at);
        let mut used = Vec::new();
        let mut rest = Vec::new();
        for references in [false, true] {
            let mut sources = Self::drawn_layers(self.from, references);
            sources.retain(|layer| range.layers().contains(layer));
            let targets = Self::drawn_layers(&self.to, references);
            let below = targets.iter().filter(|layer| **layer <= active).count();
            // Further up if there are not enough below.
            let count = below.max(sources.len()).min(targets.len());
            let extra = sources.len().saturating_sub(count);
            rest.extend(sources.drain(..extra));
            for (source, target) in std::iter::zip(sources, &targets[targets.len() - count..]) {
                if self.to.is_locked(*target) {
                    return Err(CanvasError::Locked);
                }
                let mut cels = self.cels(source, &frames, self.to.layers[*target].kind)?;
                if self.to.is_background(*target) && !self.from.is_background(source) {
                    self.to.put_over_background(&mut cels, 0..frames.len(), at);
                }
                let layer = &mut self.to.layers[*target];
                layer.cels.put(&cels, 0..=frames.len() - 1, at, false);
                layer.cels.tidy();
                if layer.continuous {
                    layer.cels.link_to_same(at..at + frames.len());
                }
                used.push(*target);
            }
        }
        rest.sort_unstable();
        for source in rest {
            used.push(self.add_on_top(source, &frames, at)?);
        }
        let (bottom, top) = (used.iter().min(), used.iter().max());
        let (bottom, top) = (bottom.copied().unwrap_or(active), top.copied().unwrap_or(active));
        Ok(Inserted::Cels(CelRange::between((bottom, at), (top, at + frames.len() - 1))))
    }

    /// For each layer, the one in the other sprite that it goes with: those with
    /// the same names. If not all have one, but there are as many of the same
    /// kinds, it goes by the order.
    fn partners(&self) -> Vec<(usize, Option<usize>)> {
        let list = |sprite: &Sprite| -> Vec<usize> {
            (0..sprite.layers.len()).filter(|layer| !sprite.layers[*layer].is_group()).collect()
        };
        let kind = |sprite: &Sprite, layer: usize| (sprite.layers[layer].is_reference(), sprite.is_background(layer));
        let (sources, targets) = (list(self.from), list(&self.to));
        let mut free = targets.clone();
        let mut named = Vec::new();
        for source in &sources {
            let same = free.iter().position(|target| {
                kind(self.from, *source) == kind(&self.to, *target)
                    && self.from.layers[*source].name == self.to.layers[*target].name
            });
            named.push((*source, same.map(|same| free.remove(same))));
        }
        let kinds = |sprite: &Sprite, layers: &[usize]| -> Vec<_> { layers.iter().map(|layer| kind(sprite, *layer)).collect() };
        if named.iter().any(|(_, target)| target.is_none()) && kinds(self.from, &sources) == kinds(&self.to, &targets) {
            return std::iter::zip(sources, targets.into_iter().map(Some)).collect();
        }
        // Backgrounds belong together whatever they are called.
        if self.from.has_background() && self.to.has_background() {
            named[0].1 = Some(0);
        }
        named
    }

    /// Adds frames before the one at `at`.
    fn insert_frames(&mut self, frames: &[usize], at: usize) -> Result<Inserted, CanvasError> {
        let count = frames.len();
        if self.to.frames.len() + count > MAX_FRAMES {
            return Err(CanvasError::TooManyFrames);
        }
        // They bring their palettes along if this sprite has them. Otherwise they
        // take that of the frame before.
        let found = |frame: &usize| {
            let palette = self.from.palette_of(*frame);
            let same = (0..self.to.frames.len()).find(|other| self.to.palette_of(*other) == palette);
            let agreed = self.from.color_mode == self.to.color_mode;
            self.to.frames[same.filter(|_| agreed).unwrap_or(at.saturating_sub(1))].palette
        };
        let new: Vec<_> = frames
            .iter()
            .map(|frame| Frame { palette: found(frame), duration_ms: self.from.frames[*frame].duration_ms })
            .collect();
        self.palettes = std::iter::zip(frames, &new).map(|(old, new)| (self.from.frames[*old].palette, new.palette)).collect();
        self.pair = self.palettes[0];
        let partners = self.partners();
        let mut pieces: Vec<Option<Cels>> = vec![None; self.to.layers.len()];
        for (source, target) in &partners {
            if let Some(target) = target {
                pieces[*target] = Some(self.cels(*source, frames, self.to.layers[*target].kind)?);
            }
        }
        self.to.frames.splice(at..at, new);
        let neighbor = at.saturating_sub(1);
        for (layer, piece) in std::iter::zip(&mut self.to.layers, pieces) {
            let shared = layer.continuous && layer.is_reference();
            for frame in at..at + count {
                // The one next to it is one further up if these go to the start.
                let source = if at == 0 { frame } else { neighbor };
                if piece.is_none() && shared {
                    layer.cels.insert_link(frame, source);
                } else if piece.is_none() && layer.background {
                    layer.cels.insert_copy(frame, source);
                } else {
                    let blank = blank_like(&layer.cels[source]);
                    layer.cels.insert(frame, blank, 255);
                }
            }
            if let Some(piece) = piece {
                layer.cels.put(&piece, 0..=count - 1, at, false);
                layer.cels.tidy();
                if layer.continuous {
                    layer.cels.link_to_same(at..at + count);
                }
            }
        }
        self.to.make_room(at, count);
        for (source, _) in partners.iter().filter(|(_, target)| target.is_none()) {
            let from = self.from;
            let old = &from.layers[*source];
            if frames.iter().any(|frame| !old.cels[*frame].is_blank()) {
                self.add_on_top(*source, frames, at)?;
                if self.from.is_background(*source)
                    && let Some(layer) = self.to.layers.pop()
                {
                    // It would hide all others.
                    self.to.layers.insert(0, layer);
                    self.raised += 1;
                }
            }
        }
        Ok(Inserted::Frames((at..at + count).collect()))
    }

    /// Adds layers with all that is in them above the `active` one.
    fn insert_layers(&mut self, tops: &[usize], active: usize) -> Result<Inserted, CanvasError> {
        let from = self.from;
        let all: Vec<usize> = tops.iter().flat_map(|top| from.contents(*top).start..=*top).collect();
        if self.to.layers.len() + all.len() > MAX_LAYERS {
            return Err(CanvasError::TooManyLayers);
        }
        let used = |layer: &usize| {
            let layer = &from.layers[*layer];
            let mut frames = match layer.is_reference() {
                true => layer.cels.firsts(),
                false => (0..from.frames.len()).collect(),
            };
            frames.retain(|frame| !layer.cels[*frame].is_blank());
            frames.last().map_or(0, |last| last + 1)
        };
        let count = all.iter().map(used).max().unwrap_or(0).max(1);
        let frames: Vec<_> = (0..count).collect();
        self.extend_frames(count, &frames, 0)?;
        self.pair_up(&frames, 0);

        let keeps_background = !self.to.has_background();
        let base = self.to.layers[active].level;
        let mut place = active + 1;
        let mut inserted = Vec::new();
        for top in tops {
            let raised = from.layers[*top].level;
            for layer in from.contents(*top).start..=*top {
                let (mut new, cels) = self.layer(layer, &frames)?;
                new.level = new.level - raised + base;
                new.cels.put(&cels, 0..=count - 1, 0, false);
                let background = from.is_background(layer);
                if background || (new.is_reference() && new.continuous) {
                    (count..self.to.frames.len()).for_each(|frame| new.cels.link(frame, count - 1));
                }
                new.cels.tidy();
                if background && keeps_background {
                    new.background = true;
                    new.level = 0;
                    self.to.layers.insert(0, new);
                    inserted.push(0);
                } else {
                    self.to.layers.insert(place, new);
                    if layer == *top {
                        inserted.push(place);
                    }
                }
                place += 1;
            }
        }
        Ok(Inserted::Layers(inserted))
    }
}

/// The same artwork at the same place on another canvas.
fn resized(image: &Arc<Image>, (width, height): (u32, u32)) -> Arc<Image> {
    if (image.width(), image.height()) == (width, height) {
        return Arc::clone(image);
    }
    let bounds = crate::Bounds { x: 0, y: 0, width: width as i32, height: height as i32 };
    Arc::new(image.on_canvas(bounds))
}

/// The name, or that of a copy if it is taken.
fn free_name(name: &str, taken: impl Fn(&str) -> bool) -> String {
    if taken(name) { copy_name(name, taken) } else { name.into() }
}

impl Document {
    /// Puts in what was copied, and selects it. Cels go over what is there, the
    /// first of them where the active one is. Frames go before the one that is at
    /// `before` now, and layers above the active one.
    pub fn insert_excerpt(&mut self, excerpt: &Excerpt, before: usize) -> Result<Inserted, CanvasError> {
        self.commit();
        let (layer, frame) = (self.active_layer(), self.active_frame());
        let mut from = Cow::Borrowed(&excerpt.sprite);
        if from.color_profile != self.sprite().color_profile {
            // If it can't be converted, at least the numbers stay the same.
            let _ = from.to_mut().convert_color_profile(&self.sprite().color_profile);
        }
        let mut porter = Porter::new(&from, self.sprite().clone());
        let inserted = match &excerpt.part {
            Part::Cels(range) => porter.insert_cels(range, layer, frame),
            Part::Frames(frames) => porter.insert_frames(frames, before.min(self.sprite().frames.len())),
            Part::Layers(layers, _) => porter.insert_layers(layers, layer),
        }?;
        let (sprite, raised) = (porter.to, porter.raised);
        self.named(t!("undo.paste")).edit(None, |state| {
            state.sprite = sprite;
            match &inserted {
                Inserted::Cels(range) => state.layer = *range.layers().end(),
                Inserted::Frames(frames) => {
                    state.loop_makes_room(frames[0], frames.len());
                    state.frame = frames[frames.len() - 1];
                    state.layer += raised;
                }
                Inserted::Layers(layers) => state.layer = layers[layers.len() - 1],
            }
        });
        Ok(inserted)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Bounds, Color, Slice, Tag, decode_aseprite, encode_aseprite};

    const RED: Color = [255, 0, 0, 255];
    const GREEN: Color = [0, 255, 0, 255];
    const BLUE: Color = [0, 0, 255, 255];
    const CLEAR: Color = [0; 4];

    fn dot(doc: &mut Document, layer: usize, frame: usize, color: Color) {
        doc.select_layer(layer);
        doc.select_frame(frame);
        doc.stamp(0, 0, 1, doc.sprite().pixel_for(color, None));
        doc.commit();
    }

    /// What a layer has in the corner on each frame.
    fn row(doc: &Document, layer: usize) -> Vec<Color> {
        let sprite = doc.sprite();
        let at = |frame| sprite.pixel_at(layer, frame, 0, 0).map_or(CLEAR, |pixel| sprite.resolve(pixel));
        (0..sprite.frames().len()).map(at).collect()
    }

    fn names(doc: &Document) -> Vec<String> {
        doc.sprite().layers().iter().map(|layer| format!("{}{}", layer.name, layer.level)).collect()
    }

    fn cels(doc: &Document, a: (usize, usize), b: (usize, usize)) -> Excerpt {
        Excerpt::of_cels(doc.sprite(), &CelRange::between(a, b)).unwrap()
    }

    fn frames(doc: &Document, frames: &[usize]) -> Excerpt {
        Excerpt::of_frames(doc.sprite(), frames).unwrap()
    }

    fn layers(doc: &Document, layers: &[usize]) -> Excerpt {
        Excerpt::of_layers(doc.sprite(), layers, 0).unwrap()
    }

    /// Puts something in, and checks that this is one step and can be saved.
    #[track_caller]
    fn insert(doc: &mut Document, excerpt: &Excerpt) -> Inserted {
        let before = doc.sprite().clone();
        let next = doc.active_frame() + 1;
        let inserted = doc.insert_excerpt(excerpt, next).unwrap();
        let after = doc.sprite().clone();
        for layer in after.layers() {
            assert_eq!(layer.cels.frame_count(), after.frames().len());
        }
        assert_eq!(decode_aseprite(&encode_aseprite(&after)).unwrap().sprite, after);
        doc.undo();
        assert_eq!(doc.sprite(), &before);
        doc.redo();
        assert_eq!(doc.sprite(), &after);
        inserted
    }

    /// Two layers and three frames. The lower layer is linked on the last two.
    fn sample() -> Document {
        let mut doc = Document::new(4, 4);
        doc.add_layer();
        doc.add_frame(false);
        doc.add_frame(false);
        dot(&mut doc, 0, 0, RED);
        dot(&mut doc, 0, 1, GREEN);
        dot(&mut doc, 1, 0, BLUE);
        doc.link_cels(&CelRange::between((0, 1), (0, 2)));
        doc.set_cel_opacity(&CelRange::between((0, 1), (0, 1)), 90);
        for frame in 0..3 {
            doc.set_frame_duration(frame, 10 * (frame as u16 + 1));
        }
        doc.commit();
        doc
    }

    #[test]
    fn cels_go_over_others() {
        let mut doc = sample();
        let copy = cels(&doc, (0, 1), (1, 2));
        doc.select_layer(1);
        doc.select_frame(2);
        let range = CelRange::between((0, 2), (1, 3));
        assert_eq!(insert(&mut doc, &copy), Inserted::Cels(range));
        assert_eq!(row(&doc, 0), [RED, GREEN, GREEN, GREEN]);
        assert_eq!(row(&doc, 1), [BLUE, CLEAR, CLEAR, CLEAR]);
        // Linked to each other, not to where they come from.
        let layer = &doc.sprite().layers()[0];
        assert!(layer.are_linked(2, 3) && !layer.are_linked(1, 2));
        assert_eq!(layer.cel_opacity(3), 90);
        assert_eq!(doc.sprite().frames()[3].duration_ms, 30);
        assert_eq!((doc.active_layer(), doc.active_frame()), (1, 2));

        // Emptied since then, and with another layer active.
        doc.clear_cels(&CelRange::between((0, 0), (0, 0)));
        doc.select_frame(0);
        let copy = cels(&sample(), (1, 0), (1, 0));
        doc.select_layer(0);
        insert(&mut doc, &copy);
        assert_eq!(row(&doc, 0)[0], BLUE);
    }

    #[test]
    fn cels_without_a_layer_get_one() {
        let copy = cels(&sample(), (0, 0), (1, 1));
        let mut doc = Document::new(4, 4);
        assert_eq!(insert(&mut doc, &copy), Inserted::Cels(CelRange::between((0, 0), (1, 1))));
        assert_eq!(names(&doc), ["Layer 10", "Layer 20"]);
        assert_eq!((row(&doc, 0), row(&doc, 1)), (vec![RED, GREEN], vec![BLUE, CLEAR]));
        doc.toggle_layer_locked(0);
        let before = doc.sprite().clone();
        assert_eq!(doc.insert_excerpt(&copy, 0), Err(CanvasError::Locked));
        assert_eq!(doc.sprite(), &before);
    }

    #[test]
    fn cels_go_on_top_of_the_background() {
        let mut doc = Document::new(2, 1);
        doc.set_background_color(GREEN);
        doc.make_background(0);
        let mut other = Document::new(2, 1);
        dot(&mut other, 0, 0, RED);
        insert(&mut doc, &cels(&other, (0, 0), (0, 0)));
        assert_eq!(doc.sprite().flatten(0).pixels(), [RED, GREEN]);
        assert!(doc.sprite().has_background());
    }

    #[test]
    fn frames_come_with_all_layers() {
        let mut doc = sample();
        let tag = Tag { from: 1, to: 1, ..doc.suggest_tag() };
        doc.add_tag(tag);
        doc.add_slice(Bounds { x: 0, y: 0, width: 1, height: 1 });
        doc.set_loop_section(Some((1, 2)));
        doc.select_frame(1);
        let copy = frames(&doc, &[0, 2]);
        assert_eq!(insert(&mut doc, &copy), Inserted::Frames(vec![2, 3]));
        assert_eq!(row(&doc, 0), [RED, GREEN, RED, GREEN, GREEN]);
        assert_eq!(row(&doc, 1), [BLUE, CLEAR, BLUE, CLEAR, CLEAR]);
        let sprite = doc.sprite();
        assert_eq!(sprite.frames().iter().map(|f| f.duration_ms).collect::<Vec<_>>(), [10, 20, 10, 30, 30]);
        assert_eq!((sprite.tags()[0].from, sprite.tags()[0].to), (1, 3));
        assert_eq!(sprite.slices().iter().map(Slice::keys).map(<[_]>::len).sum::<usize>(), 1);
        assert_eq!((doc.loop_section(), doc.active_frame()), (Some((1, 4)), 3));
        assert_eq!(names(&doc).len(), 2);
    }

    #[test]
    fn frames_find_their_layers() {
        let mut other = sample();
        other.rename_layer(0, "Body");
        other.rename_layer(1, "Head");
        let copy = frames(&other, &[0]);
        // By name, wherever they are.
        let mut doc = Document::new(4, 4);
        doc.add_layer();
        doc.rename_layer(0, "Head");
        doc.rename_layer(1, "Body");
        insert(&mut doc, &copy);
        assert_eq!((row(&doc, 0), row(&doc, 1)), (vec![CLEAR, BLUE], vec![CLEAR, RED]));
        // By their order.
        doc.rename_layer(0, "Ink");
        doc.rename_layer(1, "Paint");
        insert(&mut doc, &copy);
        assert_eq!((row(&doc, 0)[2], row(&doc, 1)[2]), (RED, BLUE));
        // One that has nothing to go with is added.
        doc.add_layer();
        doc.rename_layer(1, "Body");
        insert(&mut doc, &copy);
        assert_eq!(names(&doc), ["Ink0", "Body0", "Layer 30", "Head0"]);
        assert_eq!((row(&doc, 1)[3], row(&doc, 3)), (RED, vec![CLEAR, CLEAR, CLEAR, BLUE]));
    }

    #[test]
    fn backgrounds_belong_together() {
        let mut other = sample();
        other.make_background(0);
        let mut doc = Document::new(4, 4);
        doc.make_background(0);
        doc.rename_layer(0, "Sky");
        insert(&mut doc, &frames(&other, &[1, 0]));
        assert_eq!(names(&doc), ["Sky0", "Layer 20"]);
        assert_eq!(row(&doc, 0)[2], RED);

        // Without one, it is just the lowest layer.
        let mut doc = Document::new(4, 4);
        dot(&mut doc, 0, 0, GREEN);
        insert(&mut doc, &frames(&other, &[0]));
        assert!(!doc.sprite().has_background());
        assert_eq!((row(&doc, 0), row(&doc, 1)), (vec![CLEAR, RED], vec![GREEN, CLEAR]));
        assert_eq!(doc.active_layer(), 1);

        // Frames without anything for the background still have it.
        let mut doc = Document::new(4, 4);
        doc.set_background_color(BLUE);
        doc.make_background(0);
        insert(&mut doc, &frames(&sample(), &[0]));
        assert_eq!(row(&doc, 0), [BLUE, BLUE]);
    }

    #[test]
    fn layers_bring_what_is_in_them() {
        let mut other = sample();
        other.group_layers(&[0, 1]);
        other.rename_layer(2, "G");
        let mut doc = Document::new(4, 4);
        doc.group_layer();
        doc.select_layer(0);
        // Listed twice, as a child of the group. The sprite gets more frames.
        let copy = layers(&other, &[1, 2]);
        assert_eq!(insert(&mut doc, &copy), Inserted::Layers(vec![3]));
        assert_eq!(names(&doc), ["Layer 11", "Layer 1 copy2", "Layer 22", "G1", "Group 10"]);
        assert_eq!(row(&doc, 1), [RED, GREEN, GREEN]);
        assert!(doc.sprite().layers()[1].are_linked(1, 2));
        assert_eq!(doc.sprite().frames()[2].duration_ms, 30);
        assert_eq!(doc.active_layer(), 3);
    }

    #[test]
    fn there_is_only_one_background() {
        let mut other = sample();
        other.make_background(0);
        let copy = layers(&other, &[0, 1]);
        let mut doc = Document::new(4, 4);
        doc.add_layer();
        assert_eq!(insert(&mut doc, &copy), Inserted::Layers(vec![0, 3]));
        assert!(doc.sprite().has_background());
        assert_eq!(insert(&mut doc, &copy), Inserted::Layers(vec![4, 5]));
        assert_eq!(doc.sprite().layers().iter().filter(|layer| layer.background).count(), 1);

        // It is there for all frames.
        let mut doc = Document::new(4, 4);
        (0..4).for_each(|_| doc.add_frame(false));
        insert(&mut doc, &copy);
        let faint = [0, 90, 0, 255];
        assert_eq!(row(&doc, 0), [RED, faint, faint, faint, faint]);
    }

    #[test]
    fn other_sizes_and_colors() {
        let mut other = Document::new(4, 4);
        dot(&mut other, 0, 0, RED);
        other.stamp(3, 3, 1, BLUE);
        other.commit();
        let mut doc = Document::new(2, 2);
        doc.convert_to_indexed();
        for copy in [cels(&other, (0, 0), (0, 0)), frames(&other, &[0]), layers(&other, &[0])] {
            let inserted = insert(&mut doc, &copy);
            let (sprite, layer) = (doc.sprite(), doc.active_layer());
            let frame = if let Inserted::Layers(_) = inserted { 0 } else { doc.active_frame() };
            let cel = sprite.layers()[layer].cel(frame);
            assert_eq!((cel.width(), cel.height()), (2, 2));
            assert_eq!(cel.get(0, 0), Some(sprite.pixel_for(RED, None)));
            // What does not fit is still there.
            assert_eq!(cel.get_anywhere(3, 3), Some(sprite.pixel_for(BLUE, None)));
        }
        // And back, with the colors of the palette.
        let color = doc.sprite().resolve(doc.sprite().pixel_for(RED, None));
        let mut other = Document::new(8, 3);
        insert(&mut other, &layers(&doc, &[0]));
        assert_eq!(row(&other, 1)[0], color);

        // Another palette.
        let mut same = doc.sprite().clone();
        same.palette = [CLEAR, color, BLUE].into();
        let mut same = Document::from_sprite(same);
        insert(&mut same, &layers(&doc, &[0]));
        let top = same.active_layer();
        assert_eq!(same.sprite().index_at(top, 0, 0, 0), Some(1));
    }

    #[test]
    fn tilemaps_bring_their_tileset() {
        let mut other = Document::new(4, 4);
        other.add_tilemap(None, 2, 2);
        dot(&mut other, 1, 0, RED);
        let copy = layers(&other, &[1]);
        let mut doc = Document::new(6, 2);
        insert(&mut doc, &copy);
        insert(&mut doc, &copy);
        assert_eq!((row(&doc, 1), row(&doc, 2)), (vec![RED], vec![RED]));
        // Once is enough.
        assert_eq!(doc.sprite().tilesets().len(), 1);
        let cel = doc.sprite().layers()[1].cel(0);
        assert_eq!((cel.width(), cel.height()), (3, 1));

        // Unless the tiles look different now.
        dot(&mut doc, 1, 0, BLUE);
        insert(&mut doc, &copy);
        assert_eq!(doc.sprite().tilesets().len(), 2);
        assert_ne!(doc.sprite().tilesets()[0].name, doc.sprite().tilesets()[1].name);
        assert_eq!((row(&doc, 1), row(&doc, 2)), (vec![BLUE], vec![RED]));

        // Onto a plain layer, and the other way around.
        let tiles = cels(&other, (1, 0), (1, 0));
        let mut doc = Document::new(3, 3);
        insert(&mut doc, &tiles);
        assert_eq!((row(&doc, 0), doc.sprite().tilesets().len()), (vec![RED], 0));
        let plain = cels(&doc, (0, 0), (0, 0));
        doc.add_tilemap(None, 1, 1);
        insert(&mut doc, &plain);
        assert_eq!((row(&doc, 1), doc.sprite().tilesets()[0].tiles().len()), (vec![RED], 2));
        // Frames that need one.
        let mut doc = Document::new(4, 4);
        insert(&mut doc, &frames(&other, &[0]));
        assert_eq!((row(&doc, 1), doc.sprite().tilesets().len()), (vec![CLEAR, RED], 1));
    }

    #[test]
    fn references_stay_references() {
        let mut other = sample();
        other.add_reference("Photo", &Image::from_pixels(1, 1, vec![RED]));
        let copy = layers(&other, &[0]);
        let mut doc = Document::new(4, 4);
        insert(&mut doc, &copy);
        assert_eq!(doc.sprite().frames().len(), 1);
        assert!(doc.sprite().layers()[1].is_reference());
        assert_eq!(doc.sprite().layers()[1].area(0), other.sprite().layers()[0].area(0));
        // More frames are linked to it.
        let new = frames(&other, &[0, 1]);
        insert(&mut doc, &new);
        assert_eq!(doc.sprite().layers()[1].links(0).count(), 3);
        // Cels only go to others.
        let photo = cels(&other, (0, 0), (0, 0));
        let mut doc = Document::new(4, 4);
        dot(&mut doc, 0, 0, BLUE);
        insert(&mut doc, &photo);
        assert_eq!((row(&doc, 0), doc.sprite().layers().len()), (vec![BLUE], 2));
    }

    #[test]
    fn there_is_a_most_of_everything() {
        let mut doc = Document::new(1, 1);
        while doc.sprite().frames().len() < MAX_FRAMES / 2 {
            let all: Vec<_> = (0..doc.sprite().frames().len()).collect();
            doc.duplicate_frames(&all);
        }
        let all: Vec<_> = (0..doc.sprite().frames().len()).collect();
        let copy = frames(&doc, &all);
        assert_eq!(doc.insert_excerpt(&copy, 0), Err(CanvasError::TooManyFrames));
        doc.select_frame(all.len() - 1);
        let copy = cels(&doc, (0, 0), (0, all.len() - 1));
        assert!(doc.insert_excerpt(&copy, 0).is_ok());
        doc.select_frame(all.len() + 5);
        assert_eq!(doc.insert_excerpt(&copy, 0), Err(CanvasError::TooManyFrames));

        let mut sprite = Sprite::new(1, 1);
        let layer = sprite.layers[0].clone();
        sprite.layers.resize(MAX_LAYERS - 1, layer);
        let copy = Excerpt::of_layers(&sprite, &[0, 1], 0).unwrap();
        let mut doc = Document::from_sprite(sprite);
        assert_eq!(doc.insert_excerpt(&copy, 0), Err(CanvasError::TooManyLayers));

        // Large pictures.
        let mut small = Document::new(1, 1);
        (0..100).for_each(|_| small.add_layer());
        (0..=100).for_each(|layer| dot(&mut small, layer, 0, RED));
        let copy = layers(&small, &(0..=100).collect::<Vec<_>>());
        let mut large = Document::new(4096, 4096);
        assert_eq!(large.insert_excerpt(&copy, 0), Err(CanvasError::TooLarge));
        assert!(!large.can_undo());
    }

    #[test]
    fn pictures_of_what_is_copied() {
        let mut doc = sample();
        doc.toggle_layer_visible(0);
        let corner = |excerpt: Option<Excerpt>| excerpt.unwrap().picture().get(0, 0).unwrap();
        assert_eq!(corner(Excerpt::of_cels(doc.sprite(), &CelRange::between((0, 0), (0, 1)))), RED);
        assert_eq!(corner(Excerpt::of_layers(doc.sprite(), &[1], 1)), CLEAR);
        assert_eq!(corner(Excerpt::of_frames(doc.sprite(), &[0, 1])), BLUE);
        doc.group_layers(&[1]);
        assert!(Excerpt::of_cels(doc.sprite(), &CelRange::between((2, 0), (2, 0))).is_none());
        assert_eq!(corner(Excerpt::of_layers(doc.sprite(), &[2], 0)), BLUE);
    }
}
