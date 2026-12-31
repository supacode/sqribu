//! What is selected, picked up from one or several cels and put down again
//! somewhere else.
//!
//! The picture always shows it where it is by now. What it covers is kept, so
//! that moving it on brings that back.

use std::{
    collections::{BTreeMap, HashMap},
    sync::Arc,
};

use crate::{
    BlendMode, Bounds, CelRange, Color, Document, Image, MAX_TILES, Pixel, Selection, Sprite, TRANSPARENT, Tile, Transform,
    blend::blend,
    document::{Merge, State}, memory::Parts,
    placement::Placed, shelf::Shelf, tile_drawing::TileBase, tile_matching::TileFinder, tile_notes::TileNotes, wrapping,
};

/// What was lifted or pasted, and the picture without it.
#[derive(Clone)]
pub(crate) struct Floating {
    /// One for each cel. That of the active layer and frame is the first.
    pub(crate) parts: Vec<Part>,
    /// All cels that were to be changed at the time. Pasting only goes to one.
    cels: Vec<(usize, usize)>,
    /// Whether the first part consists of tiles.
    tiles: bool,
    /// Where it comes from, if it was scaled or turned.
    pub(crate) placed: Option<Placed>,
    /// The former tiles of tilesets that get others from this, with their notes.
    tilesets: Vec<(usize, Vec<Arc<Image>>, TileNotes, Shelf)>,
    /// How a single tilemap was before, with everything in its place, if its pixels
    /// are being changed.
    base: Option<Arc<TileBase>>,
}

/// What one cel has of it.
#[derive(Clone)]
pub(crate) struct Part {
    layer: usize,
    frame: usize,
    /// Whether it consists of tiles.
    pub(crate) tiles: bool,
    /// How many of its cells make one of the selection. More than one for the
    /// pixels that move along with tiles.
    unit: (i32, i32),
    /// Transparent where nothing is selected.
    pub(crate) content: Arc<Image>,
    /// Where that starts, seen from the corner of the selection.
    pub(crate) offset: (i32, i32),
    /// What is below.
    cel: Arc<Image>,
}

/// Whether what is moved covers what is below also where it is empty.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Opaque {
    /// On all layers but the background.
    pub layers: bool,
    /// The background has its color where it is empty.
    pub background: bool,
}

impl Default for Opaque {
    fn default() -> Self {
        Self { layers: false, background: true }
    }
}

type Change = (i32, i32, Pixel);
/// The tiles of each tileset, by what they look like.
type Known = HashMap<usize, TileFinder>;

impl Floating {
    /// The same pictures with other parts above them.
    fn with(&self, parts: Vec<Part>, placed: Option<Placed>) -> Self {
        Self {
            cels: self.cels.clone(),
            tilesets: self.tilesets.clone(),
            base: self.base.clone(),
            tiles: self.tiles,
            parts,
            placed,
        }
    }

    /// Changes what each part that has anything consists of, with where it starts.
    pub(crate) fn map(&self, change: impl Fn(&Part) -> (Image, (i32, i32))) -> Self {
        let parts = self.parts.iter().map(|part| {
            let (content, offset) = change(part);
            part.with(content, offset)
        });
        self.with(parts.collect(), None)
    }

    /// Scaled or turned as `placed` says. What is not live keeps what it has
    /// until [`Self::completed`].
    pub(crate) fn placed(&self, first: Image, placed: Placed, mut look: impl FnMut(usize) -> Option<(Image, (i32, i32))>) -> Self {
        let mut first = Some(first);
        let parts = self.parts.iter().enumerate().map(|(index, part)| {
            if let Some(content) = first.take() {
                return part.with(content, (0, 0));
            }
            let look = self.is_live(part).then(|| look(index)).flatten();
            look.map_or_else(|| part.clone(), |(content, offset)| part.with(content, offset))
        });
        self.with(parts.collect(), Some(placed))
    }

    /// With the parts that were not live as they should look by now.
    fn completed(&self) -> Self {
        let parts = self.parts.iter().enumerate().map(|(index, part)| {
            let placed = self.placed.as_ref().filter(|_| !self.is_live(part));
            let look = placed.and_then(|placed| placed.look(index));
            look.map_or_else(|| part.clone(), |(content, offset)| part.with(content, offset))
        });
        self.with(parts.collect(), self.placed.clone())
    }

    /// Whether any part looks different.
    pub(crate) fn differs_from(&self, other: &Self) -> bool {
        let look = |part: &Part| (Arc::clone(&part.content), part.offset);
        std::iter::zip(&self.parts, &other.parts).any(|(a, b)| look(a) != look(b))
    }

    /// Whether a part changes at once, even while the pointer still moves.
    /// Others are not in sight and can wait. Tilesets are shared, so what has
    /// to do with their pixels stays together.
    pub(crate) fn is_live(&self, part: &Part) -> bool {
        part.frame == self.parts[0].frame || !self.tilesets.is_empty()
    }

    fn is_several(&self) -> bool {
        self.parts.len() > 1
    }
}

impl Floating {
    /// Adds what is in it to the parts of an undo step.
    pub(crate) fn share(self: &Arc<Self>, parts: &mut Parts) {
        let tiles: usize = self.tilesets.iter().map(|(_, tiles, ..)| size_of_val(&tiles[..])).sum();
        parts.share(self, size_of_val(&self.parts[..]) + size_of_val(&self.cels[..]) + tiles);
        for part in &self.parts {
            parts.image(&part.content);
            parts.image(&part.cel);
        }
        for (_, tiles, notes, shelf) in &self.tilesets {
            tiles.iter().for_each(|tile| parts.image(tile));
            parts.notes(notes);
            shelf.share(parts);
        }
        self.base.iter().for_each(|base| base.share(parts));
        self.placed.iter().for_each(|placed| placed.share(parts));
    }
}

impl Part {
    fn with(&self, content: Image, offset: (i32, i32)) -> Self {
        Self {
            content: Arc::new(content),
            offset,
            cel: Arc::clone(&self.cel),
            ..*self
        }
    }

    /// Flipped or turned along with a selection of that size.
    pub(crate) fn transformed(&self, transform: Transform, (width, height): (i32, i32)) -> (Image, (i32, i32)) {
        let size = (width * self.unit.0, height * self.unit.1);
        let to = transform.place(self.content.bounds_at(self.offset), size);
        (transform.image(&self.content, self.tiles), (to.x, to.y))
    }

    /// Shifted by whole cells, around those of the selection that are `on`.
    pub(crate) fn shifted(&self, on: impl Fn(i32, i32) -> bool, by: (i32, i32)) -> (Image, (i32, i32)) {
        let on = |x: i32, y: i32| {
            on((x + self.offset.0).div_euclid(self.unit.0), (y + self.offset.1).div_euclid(self.unit.1))
        };
        (wrapping::shifted(&self.content, on, (by.0 * self.unit.0, by.1 * self.unit.1)), self.offset)
    }
}

/// How to put it down.
#[derive(Clone, Copy)]
struct Look {
    opaque: Opaque,
    background: Color,
}

impl State {
    /// Puts back what is below.
    fn remove_floating(&mut self, floating: &Floating, live: bool) {
        if let Some(base) = floating.base.as_ref().filter(|_| live) {
            self.restore_cels(base);
        }
        for part in floating.parts.iter().filter(|part| floating.is_live(part) == live) {
            self.sprite.layers[part.layer].cels[part.frame] = Arc::clone(&part.cel);
        }
        if live {
            for (tileset, tiles, notes, shelf) in &floating.tilesets {
                let set = &mut self.sprite.tilesets[*tileset];
                set.tiles.clone_from(tiles);
                set.notes.clone_from(notes);
                set.shelf.clone_from(shelf);
            }
        }
    }

    /// Shows either the parts that are live or the others where the selected
    /// `cells` are. `None` if there is no room for the tiles that would take.
    fn place(&mut self, floating: &Floating, cells: &Selection, look: Look, live: bool) -> Option<()> {
        self.remove_floating(floating, live);
        let mut known = Known::new();
        for part in floating.parts.iter().filter(|part| floating.is_live(part) == live) {
            let changes = self.changes(part, cells, look);
            self.change(part, &changes, floating.base.as_deref(), &mut known)?;
        }
        Some(())
    }

    /// What a part does to its cel where the selected `cells` are.
    fn changes(&self, part: &Part, cells: &Selection, look: Look) -> Vec<Change> {
        let left = cells.bounds().x * part.unit.0 + part.offset.0;
        let top = cells.bounds().y * part.unit.1 + part.offset.1;
        let mixes = !part.tiles && !self.sprite.is_indexed();
        let width = part.content.width() as usize;
        let on_background = self.sprite.is_background(part.layer);
        let covers = if on_background { look.opaque.background } else { look.opaque.layers };
        let mut changes = Vec::new();
        if covers && !on_background {
            // What it has comes after that.
            changes.extend(cells.scaled(part.unit).pixels().map(|(x, y)| (x, y, TRANSPARENT)));
        }
        let selected = covers.then(|| cells.scaled(part.unit));
        let palette = self.sprite.palette_of(part.frame);
        for (i, pixel) in part.content.pixels().iter().enumerate() {
            let mut pixel = *pixel;
            if pixel[3] == 0 || (on_background && !covers && self.sprite.resolve_in(palette, pixel) == look.background) {
                continue;
            }
            let (x, y) = (left + (i % width) as i32, top + (i / width) as i32);
            let mixes = mixes && !selected.as_ref().is_some_and(|selected| selected.contains(x, y));
            if mixes && pixel[3] != 255 {
                let under = self.sprite.pixel_of(part, x, y).unwrap_or(TRANSPARENT);
                pixel = blend(under, pixel, 255, BlendMode::Normal);
            }
            changes.push((x, y, pixel));
        }
        changes
    }

    /// Changes the cel of a part. Drawing on a single tilemap, which has a `base`,
    /// does to its tiles what that always does. Several cels at once may have
    /// tiles in common, so each gets the tiles that it takes to look right.
    fn change(&mut self, part: &Part, changes: &[Change], base: Option<&TileBase>, known: &mut Known) -> Option<()> {
        let tilemap = !part.tiles && self.sprite.layers[part.layer].tileset().is_some();
        if tilemap && base.is_none() {
            return self.sprite.retile(part, changes, known);
        }
        if tilemap {
            for (x, y, pixel) in changes {
                self.put(base, *x, *y, *pixel);
            }
            return Some(());
        }
        // The background ends where the canvas does.
        let ends = self.sprite.is_background(part.layer);
        let cel = &mut self.sprite.layers[part.layer].cels[part.frame];
        Arc::make_mut(cel).change(changes, !ends);
        Some(())
    }
}

impl Sprite {
    /// What the cel of a part has at one of its cells, even past the edges.
    fn pixel_of(&self, part: &Part, x: i32, y: i32) -> Option<Pixel> {
        if !part.tiles && self.layers[part.layer].tileset().is_some() {
            return self.pixel_at(part.layer, part.frame, x, y);
        }
        self.layers[part.layer].cels[part.frame].get_anywhere(x, y)
    }

    /// Changes pixels of a tilemap by using other tiles, which are added if there
    /// are none that look like it. So nothing else changes.
    fn retile(&mut self, part: &Part, changes: &[Change], known: &mut Known) -> Option<()> {
        let tileset = self.layers[part.layer].tileset()?;
        let set = &self.tilesets[tileset];
        let (width, height) = (set.tile_width as i32, set.tile_height as i32);
        let columns = set.grid_size(self.width, 0).0 as i32;
        let mut cells: BTreeMap<usize, Vec<Change>> = BTreeMap::new();
        for (x, y, pixel) in changes {
            if self.contains(*x, *y) {
                let cell = cells.entry((y / height * columns + x / width) as usize).or_default();
                cell.push((x % width, y % height, *pixel));
            }
        }
        let known = known.entry(tileset).or_insert_with(|| TileFinder::new(set));
        let mut cel = Image::clone(&self.layers[part.layer].cels[part.frame]);
        let mut added = Vec::new();
        for (cell, changes) in cells {
            let tile = Tile::from_pixel(cel.pixels()[cell]);
            let all = Bounds { x: 0, y: 0, width, height };
            let before = Image::from_fn(all, |x, y| set.pixel(tile, x as u32, y as u32));
            let mut look = before.clone();
            look.change(&changes, false);
            if look == before {
                continue;
            }
            let next = set.tiles.len() + added.len();
            let tile = match known.find(set, &look) {
                Some(tile) => tile,
                None if next >= MAX_TILES => return None,
                None => {
                    let look = Arc::new(look);
                    known.add(&look, next);
                    added.push(look);
                    Tile { index: next as u16, ..Tile::EMPTY }
                }
            };
            cel.replace(cell, tile.to_pixel());
        }
        self.tilesets[tileset].tiles.extend(added);
        self.layers[part.layer].cels[part.frame] = Arc::new(cel);
        Some(())
    }
}

impl Document {
    /// Has moving, scaling, turning and clearing what is selected go for all
    /// cels of a range, as long as the active one is among them.
    pub fn set_chosen_cels(&mut self, range: CelRange) {
        if self.chosen != Some(range) {
            if self.merge == Some(Merge::Float) {
                self.commit();
            }
            self.chosen = Some(range);
        }
    }

    /// How moving goes from now on.
    pub fn set_opaque(&mut self, opaque: Opaque) {
        if self.opaque != opaque {
            if self.merge == Some(Merge::Float) {
                self.commit();
            }
            self.opaque = opaque;
        }
    }

    /// Has what was moved cover what is below as set by now, as one undo step.
    pub fn cover_again(&mut self) {
        self.commit();
        if let (Some(floating), Some(cells)) = (self.floating(), self.selected_cells()) {
            self.place(floating, &cells);
            self.commit();
        }
    }

    fn look(&self) -> Look {
        Look { opaque: self.opaque, background: self.background }
    }

    /// The cels that what is selected can be moved on, the active one first and
    /// linked ones only once. Hidden and locked layers are left out. None if the
    /// active one can't be changed.
    fn cels_to_float(&self) -> Vec<(usize, usize)> {
        let (sprite, layer, frame) = (self.sprite(), self.active_layer(), self.active_frame());
        if !self.can_draw() {
            return Vec::new();
        }
        let active = (layer, frame);
        let range = self.chosen.filter(|range| range.contains(layer, frame) && range.fits(sprite));
        let Some(range) = range.filter(|range| !range.is_single()) else {
            return vec![active];
        };
        let size = |layer: usize| {
            let tileset = &sprite.tilesets()[sprite.layers()[layer].tileset()?];
            Some((tileset.tile_width(), tileset.tile_height()))
        };
        // Groups stand for everything in them.
        let chosen = |other: &usize| {
            range.layers().contains(other) || sprite.parents(*other).any(|group| range.layers().contains(&group))
        };
        let open = |other: &usize| {
            // Tiles can't go by the steps of tiles of another size.
            let fits = !self.places_tiles() || size(*other).is_none() || size(*other) == size(layer);
            sprite.layers()[*other].is_artwork() && sprite.is_visible(*other) && !sprite.is_locked(*other) && fits
        };
        let layers = (0..sprite.layers().len()).filter(|other| chosen(other) && open(other));
        let cels = layers.flat_map(|other| {
            let frames = std::iter::once(frame).chain(range.frames().filter(|other| *other != frame));
            let own = sprite.layers()[other].cels.unique(frames);
            own.into_iter().map(move |frame| (other, frame))
        });
        let others: Vec<_> = cels.filter(|cel| *cel != active).collect();
        std::iter::once(active).chain(others).collect()
    }

    /// Whether what is selected has any artwork, on any cel that goes along.
    pub(crate) fn has_artwork_to_float(&self) -> bool {
        if self.has_artwork() {
            return true;
        }
        let Some(cells) = self.selected_cells() else {
            return false;
        };
        self.cels_to_float().into_iter().skip(1).any(|cel| {
            let part = self.part(cel);
            let sprite = self.sprite();
            !sprite.layers()[part.layer].cel(part.frame).is_blank()
                && cells.scaled(part.unit).pixels().any(|(x, y)| sprite.pixel_of(&part, x, y).is_some_and(|p| p[3] != 0))
        })
    }

    /// A part without any content yet.
    fn part(&self, (layer, frame): (usize, usize)) -> Part {
        let tiles = self.places_tiles() && self.sprite().layers()[layer].tileset().is_some();
        Part {
            layer,
            frame,
            tiles,
            unit: if tiles { (1, 1) } else { self.cell_size() },
            content: Arc::new(Image::new(1, 1)),
            offset: (0, 0),
            cel: Arc::clone(&self.sprite().layers()[layer].cels[frame]),
        }
    }

    /// What floats, if nothing has happened to it since.
    pub(crate) fn floating(&self) -> Option<Arc<Floating>> {
        let floating = self.state.floating.as_ref()?;
        let active = (self.active_layer(), self.active_frame());
        let first = &floating.parts[0];
        let same = (first.layer, first.frame) == active
            && floating.tiles == self.places_tiles()
            && floating.cels == self.cels_to_float()
            && floating.base.as_ref().is_none_or(|base| base.mode == self.tileset_mode());
        same.then(|| Arc::clone(floating))
    }

    /// For going back to the tiles there are now, unless those are being placed.
    pub(crate) fn current_tile_base(&self) -> Option<Arc<TileBase>> {
        let base = (!self.places_tiles()).then(|| TileBase::of(&self.state, self.tileset_mode()));
        base.flatten().map(Arc::new)
    }

    fn floating_from(
        &self,
        state: &State,
        parts: Vec<Part>,
        cels: Vec<(usize, usize)>,
        base: Option<Arc<TileBase>>,
    ) -> Arc<Floating> {
        let pixels = parts.iter().filter(|part| !part.tiles);
        let mut tilesets: Vec<_> = pixels.filter_map(|part| state.sprite.layers[part.layer].tileset()).collect();
        tilesets.sort_unstable();
        tilesets.dedup();
        let tilesets = tilesets.into_iter().map(|index| {
            let set = &state.sprite.tilesets[index];
            (index, set.tiles.clone(), Arc::clone(&set.notes), set.shelf.clone())
        });
        let below = |part: Part| Part {
            cel: Arc::clone(&state.sprite.layers[part.layer].cels[part.frame]),
            ..part
        };
        Arc::new(Floating {
            tiles: self.places_tiles(),
            placed: None,
            tilesets: tilesets.collect(),
            base,
            parts: parts.into_iter().map(below).collect(),
            cels,
        })
    }

    /// Makes `content` float above the active cel.
    pub(crate) fn float_above(&self, content: Image) -> Arc<Floating> {
        let active = self.part((self.active_layer(), self.active_frame()));
        let part = Part { content: Arc::new(content), unit: (1, 1), ..active };
        self.floating_from(&self.state, vec![part], self.cels_to_float(), self.current_tile_base())
    }

    /// The same content above what there is by now.
    pub(crate) fn float_copy(&self, floating: &Floating) -> Arc<Floating> {
        let base = self.current_tile_base().filter(|_| !floating.is_several());
        self.floating_from(&self.state, floating.parts.clone(), floating.cels.clone(), base)
    }

    /// Takes the given cells out of all pictures that they are to be moved on.
    pub(crate) fn lift(&self, cells: &Selection) -> Arc<Floating> {
        self.lift_from(cells, self.cels_to_float())
    }

    fn lift_from(&self, cells: &Selection, cels: Vec<(usize, usize)>) -> Arc<Floating> {
        let base = self.current_tile_base().filter(|_| cels.len() == 1);
        // Reads all of them first, as they may have tiles in common.
        let mut blank: HashMap<(u32, u32), Arc<Image>> = HashMap::new();
        let mut parts = Vec::new();
        for cel in &cels {
            let mut part = self.part(*cel);
            let cells = cells.scaled(part.unit);
            let content = Image::from_fn(cells.bounds(), |x, y| {
                let pixel = cells.contains(x, y).then(|| self.sprite().pixel_of(&part, x, y));
                pixel.flatten().unwrap_or(TRANSPARENT)
            });
            let size = (content.width(), content.height());
            // Empty ones share a single image.
            part.content = match content.is_blank() {
                true => Arc::clone(blank.entry(size).or_insert_with(|| Arc::new(content))),
                false => Arc::new(content),
            };
            parts.push(part);
        }
        let mut below = self.state.clone();
        let mut known = Known::new();
        parts.retain(|part| {
            if part.content.is_blank() {
                return true;
            }
            let holes: Vec<_> = cells.scaled(part.unit).pixels().map(|(x, y)| (x, y, TRANSPARENT)).collect();
            // Without room for more tiles, that cel stays as it is.
            below.change(part, &holes, base.as_deref(), &mut known).is_some()
        });
        below.sprite.settle_background(self.background, &self.sprite().background_images());
        self.floating_from(&below, parts, cels, base)
    }

    /// Takes away what is selected, on all cels that go along or `only_active`.
    pub(crate) fn clear_selected(&mut self, only_active: bool) {
        self.commit();
        let Some(cells) = self.selected_cells() else {
            return;
        };
        let active = (self.active_layer(), self.active_frame());
        let floating = self.floating().unwrap_or_else(|| {
            let cels = if only_active { vec![active] } else { self.cels_to_float() };
            self.lift_from(&cells, cels)
        });
        self.tile_base.clone_from(&floating.base);
        self.named(t!("undo.clear")).edit(Some(Merge::Float), |state| {
            if only_active && floating.is_several() {
                // The others may need the tiles that there are by now.
                let first = &floating.parts[0];
                state.sprite.layers[first.layer].cels[first.frame] = Arc::clone(&first.cel);
                return;
            }
            state.remove_floating(&floating, true);
            state.remove_floating(&floating, false);
        });
        self.commit();
    }

    /// Shows what floats where the selected `cells` are. Cels on other frames
    /// follow with the next commit. Does nothing if there is no room for the
    /// tiles that would take.
    pub(crate) fn place(&mut self, floating: Arc<Floating>, cells: &Selection) {
        let mut next = self.state.clone();
        if next.place(&floating, cells, self.look(), true).is_none() {
            return;
        }
        next.selection = Some(Arc::new(cells.scaled(self.cell_size())));
        next.floating = Some(Arc::clone(&floating));
        let changes_tiles = !floating.tilesets.is_empty();
        let all_frames = self.changes.all_frames;
        self.edit(Some(Merge::Float), |state| *state = next);
        self.tile_base.clone_from(&floating.base);
        // Other frames only have the tiles in common.
        self.changes.all_frames = all_frames || changes_tiles;
        let waiting = floating.parts.iter().any(|part| !floating.is_live(part));
        self.trailing = waiting.then(|| (floating, cells.clone()));
    }

    /// Has the cels on other frames follow what was done on the active one.
    pub(crate) fn place_trailing(&mut self) {
        let Some((floating, cells)) = self.trailing.take() else {
            return;
        };
        let (complete, look) = (Arc::new(floating.completed()), self.look());
        let known = self.state.sprite.background_images();
        // Only tilemaps can run out of room, and those are never late.
        let _ = self.state.place(&complete, &cells, look, false);
        self.state.sprite.settle_background(self.background, &known);
        if self.state.floating.as_ref().is_some_and(|shown| Arc::ptr_eq(shown, &floating)) {
            self.state.floating = Some(complete);
        }
    }

    /// Takes back moving or changing what is selected, or moving only its edges,
    /// since the last commit.
    pub fn cancel_move(&mut self) {
        if matches!(self.merge, Some(Merge::Float | Merge::Select)) {
            self.undo_merged();
        }
    }
}

#[cfg(test)]
mod tests {
    use std::f64::consts::PI;

    use super::*;
    use crate::{Scaling, TilesetMode, Transform, UserData};

    const RED: Color = [255, 0, 0, 255];
    const BLUE: Color = [0, 0, 255, 255];
    const GREEN: Color = [0, 200, 0, 255];

    /// What a cel has, by position.
    fn painted(doc: &Document, layer: usize, frame: usize) -> Vec<(i32, i32, Color)> {
        let sprite = doc.sprite();
        let all = (0..8).flat_map(|y| (0..8).map(move |x| (x, y)));
        all.filter_map(|(x, y)| Some((x, y, sprite.pixel_at(layer, frame, x, y).filter(|p| p[3] != 0)?))).collect()
    }

    fn draw(doc: &mut Document, layer: usize, frame: usize, at: (i32, i32), color: Color) {
        doc.select_layer(layer);
        doc.select_frame(frame);
        doc.stamp(at.0, at.1, 1, color);
        doc.commit();
    }

    fn select(doc: &mut Document, from: (i32, i32), to: (i32, i32)) {
        doc.select(doc.rectangle(from, to));
        doc.commit();
    }

    /// Two layers with two frames that all have a pixel at 1, 1, and a selection
    /// around it. The lower layer is active on the first frame.
    fn four() -> Document {
        let mut doc = Document::new(8, 8);
        doc.add_layer();
        doc.add_frame(false);
        for (layer, frame, color) in [(1, 0, BLUE), (0, 1, GREEN), (1, 1, BLUE), (0, 0, RED)] {
            draw(&mut doc, layer, frame, (1, 1), color);
        }
        select(&mut doc, (0, 0), (2, 2));
        doc.set_chosen_cels(CelRange::between((0, 0), (1, 1)));
        doc
    }

    const ALL: [(usize, usize, Color); 4] = [(0, 0, RED), (1, 0, BLUE), (0, 1, GREEN), (1, 1, BLUE)];

    #[test]
    fn moving_several_cels() {
        let mut doc = four();
        let before = doc.sprite().clone();
        doc.move_selected((3, 0));
        doc.move_selected((4, 3));
        // Other frames wait until it is let go.
        assert_eq!(painted(&doc, 1, 0), [(5, 4, BLUE)]);
        assert_eq!(painted(&doc, 0, 1), [(1, 1, GREEN)]);
        doc.commit();
        for (layer, frame, color) in ALL {
            assert_eq!(painted(&doc, layer, frame), [(5, 4, color)]);
        }
        doc.nudge((1, 0));
        doc.transform(Transform::FlipX);
        doc.clear();
        assert!(ALL.iter().all(|(layer, frame, _)| painted(&doc, *layer, *frame).is_empty()));
        for _ in 0..4 {
            doc.undo();
        }
        assert_eq!(doc.sprite(), &before);
        doc.redo();
        assert_eq!(painted(&doc, 0, 1), [(5, 4, GREEN)]);
        // Any other cel that is chosen ends it.
        doc.set_chosen_cels(CelRange::between((0, 0), (0, 0)));
        doc.nudge((-1, 0));
        assert_eq!((painted(&doc, 0, 0), painted(&doc, 0, 1)), (vec![(4, 4, RED)], vec![(5, 4, GREEN)]));
    }

    #[test]
    fn going_elsewhere_halfway_leaves_nothing_behind() {
        let elsewhere: [fn(&mut Document); 6] = [
            |doc| doc.select_frame(1),
            |doc| doc.select_layer(1),
            |doc| doc.set_tile_mode(true),
            |doc| doc.select(None),
            |doc| doc.set_frame_duration(0, 500),
            |doc| doc.set_chosen_cels(CelRange::between((0, 0), (0, 0))),
        ];
        for go in elsewhere {
            let mut doc = four();
            let before = doc.sprite().clone();
            doc.move_selected((3, 2));
            go(&mut doc);
            for (layer, frame, color) in ALL {
                assert_eq!(painted(&doc, layer, frame), [(4, 3, color)]);
            }
            while doc.sprite() != &before {
                assert!(doc.can_undo());
                doc.undo();
            }
        }
        // Undoing halfway takes all of it back.
        let mut doc = four();
        let before = doc.sprite().clone();
        doc.move_selected((3, 2));
        doc.undo();
        assert_eq!(doc.sprite(), &before);
        doc.redo();
        assert_eq!(painted(&doc, 1, 1), [(4, 3, BLUE)]);
    }

    #[test]
    fn scaling_and_turning_several_cels() {
        for how in [Scaling::Nearest, Scaling::RotSprite] {
            let mut doc = four();
            let start = doc.placement().unwrap();
            doc.set_placement(start.pulled((1, 1), (3.0, 3.0), (-0.5, -0.5), false), how);
            doc.commit();
            for (layer, frame, color) in ALL {
                let looks = painted(&doc, layer, frame);
                assert!(looks.contains(&(2, 2, color)) && looks.contains(&(3, 3, color)));
                assert_eq!(looks.len(), painted(&doc, 0, 0).len());
            }
            // Back to what it was, from what there was at first.
            doc.set_placement(start.turned(start.center, PI / 2.0), how);
            doc.set_placement(start, how);
            doc.commit();
            for (layer, frame, color) in ALL {
                assert_eq!(painted(&doc, layer, frame), [(1, 1, color)]);
            }
            doc.shift_around((1, 0));
            assert_eq!(painted(&doc, 1, 1), [(2, 1, BLUE)]);
        }
    }

    #[test]
    fn what_covers_nothing_on_the_active_cel_still_moves_others() {
        let mut doc = four();
        doc.select(None);
        draw(&mut doc, 0, 0, (1, 1), TRANSPARENT);
        select(&mut doc, (0, 0), (2, 2));
        assert!(doc.can_clear() && doc.can_transform(Transform::FlipX));
        doc.nudge((1, 0));
        assert_eq!(painted(&doc, 0, 1), [(2, 1, GREEN)]);
        // Nothing to cut, so nothing goes.
        assert!(doc.cut().is_none());
        assert_eq!(painted(&doc, 0, 1), [(2, 1, GREEN)]);
    }

    #[test]
    fn locked_hidden_and_linked_ones() {
        let mut doc = four();
        doc.toggle_layer_locked(1);
        doc.nudge((1, 0));
        assert_eq!((painted(&doc, 1, 0), painted(&doc, 1, 1)), (vec![(1, 1, BLUE)], vec![(1, 1, BLUE)]));
        assert_eq!(painted(&doc, 0, 1), [(2, 1, GREEN)]);
        doc.toggle_layer_locked(1);
        doc.toggle_layer_visible(1);
        doc.nudge((1, 0));
        assert_eq!(painted(&doc, 1, 1), [(1, 1, BLUE)]);
        doc.toggle_layer_visible(1);

        // Linked ones move once and stay linked.
        let mut doc = four();
        doc.link_cels(&CelRange::between((1, 0), (1, 1)));
        doc.nudge((2, 0));
        assert_eq!((painted(&doc, 1, 0), painted(&doc, 1, 1)), (vec![(3, 1, BLUE)], vec![(3, 1, BLUE)]));
        assert!(doc.sprite().layers()[1].cels.is_linked(0));

        // Groups stand for what is in them.
        let mut doc = four();
        doc.select_layer(1);
        doc.group_layer();
        doc.select_layer(1);
        doc.set_chosen_cels(CelRange::between((1, 0), (2, 0)));
        doc.nudge((1, 1));
        assert_eq!((painted(&doc, 1, 0), painted(&doc, 0, 0)), (vec![(2, 2, BLUE)], vec![(1, 1, RED)]));
    }

    #[test]
    fn moving_can_be_cancelled() {
        let mut doc = four();
        let before = doc.sprite().clone();
        let selection = doc.selection().cloned();
        doc.move_selected((4, 4));
        doc.cancel_move();
        doc.commit();
        assert_eq!((doc.sprite(), doc.selection()), (&before, selection.as_ref()));
        // Only what was not let go yet.
        doc.nudge((1, 0));
        let start = doc.placement().unwrap();
        doc.set_placement(start.turned(start.center, 0.4), Scaling::RotSprite);
        doc.cancel_move();
        assert_eq!((painted(&doc, 0, 0), painted(&doc, 1, 1)), (vec![(2, 1, RED)], vec![(2, 1, BLUE)]));
        // Nothing more to take back.
        doc.cancel_move();
        assert_eq!(painted(&doc, 0, 0), [(2, 1, RED)]);
        doc.undo();
        assert_eq!(doc.sprite(), &before);
    }

    #[test]
    fn what_goes_past_the_edges_comes_back() {
        let mut doc = four();
        doc.nudge((-2, -2));
        assert!(ALL.iter().all(|(layer, frame, _)| painted(&doc, *layer, *frame).is_empty()));
        doc.select(None);
        doc.commit();
        // Even as part of something else.
        doc.select_all();
        doc.select(doc.selection().map(|all| all.at((-1, -1))));
        doc.commit();
        doc.nudge((3, 3));
        for (layer, frame, color) in ALL {
            assert_eq!(painted(&doc, layer, frame), [(2, 2, color)]);
        }
    }

    #[test]
    fn pixels_of_several_tilemaps() {
        let mut doc = Document::new(8, 8);
        doc.add_tilemap(None, 4, 4);
        doc.stamp(1, 1, 1, RED);
        doc.commit();
        doc.set_tile_mode(true);
        let tile = doc.sprite().layers()[1].cel(0).get(0, 0).unwrap();
        doc.stamp(1, 1, 1, tile);
        doc.commit();
        doc.set_tile_mode(false);
        doc.add_frame(true);
        doc.unlink_cels(&CelRange::between((1, 0), (1, 1)));
        let before = doc.sprite().clone();
        select(&mut doc, (0, 0), (3, 3));
        doc.set_chosen_cels(CelRange::between((1, 0), (1, 1)));
        doc.nudge((1, 0));
        // The other place with the same tile stays as it is.
        for frame in 0..2 {
            assert_eq!(painted(&doc, 1, frame), [(2, 1, RED), (5, 5, RED)]);
        }
        assert_eq!(doc.sprite().tilesets()[0].tiles().len(), 3);
        doc.undo();
        assert_eq!(doc.sprite(), &before);

        // Whole tiles go along with the pixels of other layers.
        draw(&mut doc, 0, 0, (0, 0), BLUE);
        doc.select_layer(1);
        doc.set_tile_mode(true);
        doc.set_chosen_cels(CelRange::between((0, 0), (1, 0)));
        select(&mut doc, (0, 0), (0, 0));
        doc.nudge((1, 0));
        assert_eq!((painted(&doc, 0, 0), painted(&doc, 1, 0)), (vec![(4, 0, BLUE)], vec![(5, 1, RED), (5, 5, RED)]));
    }

    #[test]
    fn covering_what_is_below() {
        let mut doc = Document::new(8, 8);
        doc.stamp(1, 1, 1, RED);
        doc.stamp(5, 2, 1, BLUE);
        doc.commit();
        select(&mut doc, (0, 0), (2, 2));
        doc.move_selected((4, 0));
        assert_eq!(painted(&doc, 0, 0), [(5, 1, RED), (5, 2, BLUE)]);
        doc.set_opaque(Opaque { layers: true, ..Opaque::default() });
        doc.cover_again();
        assert_eq!(painted(&doc, 0, 0), [(5, 1, RED)]);
        // It comes back when it goes on.
        doc.nudge((0, 3));
        assert_eq!(painted(&doc, 0, 0), [(5, 2, BLUE), (5, 4, RED)]);
        doc.nudge((0, -1));
        assert_eq!(painted(&doc, 0, 0), [(5, 3, RED)]);
        doc.clear();
        assert_eq!(painted(&doc, 0, 0), [(5, 2, BLUE)]);
        doc.undo();
        doc.undo();
        doc.undo();
        doc.undo();
        assert_eq!(painted(&doc, 0, 0), [(5, 1, RED), (5, 2, BLUE)]);

        // What is half transparent is not mixed, and only the selection covers.
        let mut doc = Document::new(8, 8);
        doc.line((0, 4), (7, 4), 1, BLUE);
        let half = [255, 0, 0, 100];
        doc.stamp(1, 1, 1, half);
        doc.commit();
        doc.set_opaque(Opaque { layers: true, background: true });
        doc.select(Selection::from_fn(Bounds::around((0, 0), (2, 2)), |x, y| (x, y) != (0, 1)));
        doc.commit();
        doc.nudge((3, 3));
        assert_eq!([2, 3, 4, 5, 6].map(|x| doc.sprite().pixel_at(0, 0, x, 4)), [BLUE, BLUE, half, TRANSPARENT, BLUE].map(Some));

        // Tiles as well.
        doc.select(None);
        doc.add_tilemap(None, 2, 2);
        doc.stamp(0, 0, 1, RED);
        doc.stamp(4, 0, 1, BLUE);
        doc.commit();
        doc.set_tile_mode(true);
        select(&mut doc, (0, 0), (1, 0));
        doc.nudge((1, 0));
        assert_eq!(painted(&doc, 1, 0), [(2, 0, RED)]);
    }

    #[test]
    fn the_background_color_can_be_see_through() {
        for indexed in [false, true] {
            let mut doc = Document::new(8, 8);
            doc.stamp(1, 1, 1, RED);
            doc.stamp(5, 2, 1, BLUE);
            doc.commit();
            doc.set_background_color(GREEN);
            doc.make_background(0);
            if indexed {
                doc.convert_to_indexed();
            }
            let color = |doc: &Document, x, y| doc.sprite().color_at(0, x, y).unwrap();
            let blue = color(&doc, 5, 2);
            select(&mut doc, (0, 0), (2, 2));
            doc.nudge((4, 0));
            assert_eq!([color(&doc, 5, 1), color(&doc, 5, 2), color(&doc, 1, 1)], [RED, color(&doc, 0, 0), color(&doc, 0, 0)]);
            doc.set_opaque(Opaque { layers: false, background: false });
            doc.set_background_color(color(&doc, 0, 0));
            doc.cover_again();
            assert_eq!([color(&doc, 5, 1), color(&doc, 5, 2)], [RED, blue]);
        }
    }

    #[test]
    fn backgrounds_among_several_stay_solid() {
        let mut doc = four();
        doc.set_background_color(GREEN);
        doc.make_background(0);
        doc.nudge((1, 0));
        for frame in 0..2 {
            assert!(doc.sprite().layers()[0].cel(frame).pixels().iter().all(|p| p[3] == 255));
            assert_eq!(painted(&doc, 1, frame), [(2, 1, BLUE)]);
        }
        assert_eq!(doc.sprite().pixel_at(0, 0, 2, 1), Some(RED));
        doc.nudge((-3, 0));
        doc.select(None);
        doc.commit();
        assert!(!doc.sprite().layers()[0].cel(1).has_outside());
    }

    #[test]
    fn tiles_elsewhere_and_their_notes_stay() {
        let note = UserData { text: "grass".into(), ..UserData::default() };
        for mode in TilesetMode::ALL {
            for several in [false, true] {
                let mut doc = Document::new(8, 8);
                doc.add_tilemap(None, 4, 4);
                doc.stamp(1, 1, 1, RED);
                doc.commit();
                doc.change_tile_user_data(0, &[1], &UserData::default(), &note);
                doc.set_tile_mode(true);
                let tile = doc.sprite().layers()[1].cel(0).get(0, 0).unwrap();
                doc.stamp(1, 1, 1, tile);
                doc.commit();
                doc.set_tile_mode(false);
                doc.add_frame(true);
                doc.unlink_cels(&CelRange::between((1, 0), (1, 1)));
                doc.select_frame(0);
                doc.set_tileset_mode(mode);
                let before = doc.sprite().clone();
                select(&mut doc, (0, 0), (3, 3));
                doc.set_chosen_cels(CelRange::between((1, 0), (1, usize::from(several))));
                doc.move_selected((1, 0));
                doc.move_selected((0, 1));
                doc.commit();
                assert!(painted(&doc, 1, 0).contains(&(1, 2, RED)), "{mode:?} {several}");
                let separate = several || matches!(mode, TilesetMode::Automatic | TilesetMode::Add);
                if separate {
                    assert_eq!(painted(&doc, 1, 0), [(1, 2, RED), (5, 5, RED)], "{mode:?} {several}");
                    let other = if several { 2 } else { 1 };
                    assert_eq!(painted(&doc, 1, 1), [(1, other, RED), (5, 5, RED)], "{mode:?} {several}");
                }
                assert_eq!(doc.sprite().tilesets()[0].tile_user_data(1), &note);
                let after = doc.sprite().clone();
                // Moving it back does not need any more tiles.
                doc.move_selected((0, 0));
                doc.commit();
                assert_eq!(painted(&doc, 1, 0), [(1, 1, RED), (5, 5, RED)], "{mode:?} {several}");
                assert_eq!(doc.sprite().tilesets(), before.tilesets(), "{mode:?} {several}");
                doc.undo();
                assert_eq!(doc.sprite(), &after);
                doc.undo();
                assert_eq!(doc.sprite(), &before);
            }
        }
    }
}
