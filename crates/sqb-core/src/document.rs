use std::{
    collections::BTreeMap,
    sync::Arc,
};

use crate::{
    BlendMode, Bounds, Brush, CelRange, Color, Conversion, FillOptions, Image, Layer, LayerKind, MAX_FRAMES, MAX_INDEXED, MAX_LAYERS,
    NewTileset, Pixel, Region, Selection, Shape, Slice, SliceKey, Sprite, Tag, TileFlips,
    Symmetry, UserData, brush::{Turned, filled_ellipse}, ink::Inking, dynamics::{Dab, Paint}, history::plain_name, memory::Ledger, picture::{ImageBrush, Painting}, tile_drawing::{TileBase, TilesetMode}, cel_boxes::PastEdges, cels::{self, Cels}, floating::{Floating, Opaque}, layers::Solo, placement::Enlarged, shape, steps::{StateId, Steps}, symmetry::Mirror, trial::Overlay,
};

pub(crate) struct PixelChange {
    index: usize,
    before: Pixel,
    after: Pixel,
}

/// The sprite together with what is selected in it.
#[derive(Clone)]
pub(crate) struct State {
    pub(crate) sprite: Sprite,
    pub(crate) layer: usize,
    pub(crate) frame: usize,
    /// Shared, because undo steps keep it too.
    pub(crate) selection: Option<Arc<Selection>>,
    /// What was moved or pasted last, for moving it on without losing what it
    /// covers. Any other change drops it.
    pub(crate) floating: Option<Arc<Floating>>,
    /// See [`Document::set_loop_section`].
    pub(crate) looped: Option<(usize, usize)>,
}

impl State {
    /// The tileset to draw into, unless `tiles` are being placed.
    fn drawn_tileset(&self, tiles: bool) -> Option<usize> {
        self.sprite.layers[self.layer].tileset().filter(|_| !tiles)
    }

    /// The pixel, or tile if those are being placed, at a position.
    pub(crate) fn read(&self, tiles: bool, x: i32, y: i32) -> Option<Pixel> {
        if self.drawn_tileset(tiles).is_some() {
            self.sprite.pixel_at(self.layer, self.frame, x, y)
        } else {
            self.sprite.layers[self.layer].cels[self.frame].get(x, y)
        }
    }

    /// Draws without checking whether that is allowed, and without history. On a
    /// tilemap it is about pixels if there is a `base`.
    pub(crate) fn put(&mut self, base: Option<&TileBase>, x: i32, y: i32, after: Pixel) {
        if let Some(base) = base {
            if let Some(spot) = self.tile_spot(base.mode, base.count(), (x, y), after) {
                self.put_into_tile(&spot, after);
            }
            return;
        }
        let cel = &mut self.sprite.layers[self.layer].cels[self.frame];
        if let Some(index) = cel.index(x, y).filter(|i| cel.pixels()[*i] != after) {
            Arc::make_mut(cel).replace(index, after);
        }
    }
}

/// What an undo step changes.
pub(crate) enum Edit {
    /// Pixel or tile writes on one cel, in the order they happened.
    Pixels {
        layer: usize,
        frame: usize,
        changes: Vec<PixelChange>,
    },
    /// The state on the other side of any other change. Undoing and
    /// redoing swap it with the current one. Cheap, because images are shared.
    Structure(Box<State>),
    /// What was selected on the other side of a change to only that.
    Selection {
        selection: Option<Arc<Selection>>,
        floating: Option<Arc<Floating>>,
    },
}

/// Edits of the same kind merge into one undo step until the next commit, so
/// dragging a slider is a single step.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Merge {
    Opacity(usize),
    CelOpacity(CelRange),
    Duration(usize),
    /// Of several frames.
    Durations,
    LayerOrder,
    FrameOrder,
    PaletteColor(usize),
    Slice(usize),
    /// Moving several.
    Slices,
    /// Together with the artwork.
    SliceArt,
    /// Drawing on the tiles of the active tilemap.
    Tiles,
    Select,
    /// Moving or pasting pixels.
    Float,
    /// Moving everything on some layers.
    Shift,
    /// Moving or scaling a reference picture.
    Reference,
    Grid,
    /// Single pixels anywhere, see [`Document::write_cel`].
    Written,
}

/// The last point of a pixel-perfect stroke. It goes if it turns out to be the
/// corner of a step.
struct Tip {
    before: Option<Dab>,
    dab: Dab,
    /// How many changes there were without it.
    changes: usize,
    /// What there was without it, when drawing on tiles.
    state: Option<Box<State>>,
}

/// What needs redrawing since [`Document::take_changes`] was last called.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Changes {
    /// The part of the active frame that may look different.
    pub region: Option<Region>,
    /// Whether frames other than the active one may look different too.
    pub all_frames: bool,
}

/// A sprite plus its selection and undo history.
///
/// Drawing calls accumulate until [`Document::commit`], so a whole brush
/// stroke undoes in one step. They do nothing on hidden or locked layers.
pub struct Document {
    pub(crate) state: State,
    current: Vec<PixelChange>,
    pub(crate) merge: Option<Merge>,
    /// Whether drawing on a tilemap places tiles rather than changing them.
    pub(crate) tile_mode: bool,
    /// Whether hidden and locked layers can be drawn on.
    draws_anywhere: bool,
    pub(crate) brush: Turned,
    /// Used instead of the brush.
    pub(crate) image_brush: Option<ImageBrush>,
    /// The current stroke with it.
    pub(crate) painting: Option<Box<Painting>>,
    pub(crate) inking: Inking,
    symmetry: Symmetry,
    tiled: Tiled,
    /// Whether the changes of the stroke are a sketch.
    pub(crate) sketching: bool,
    pub(crate) tileset_mode: TilesetMode,
    /// How the tileset was before the current stroke.
    pub(crate) tile_base: Option<Arc<TileBase>>,
    pub(crate) steps: Steps,
    /// Whether steps that were undone stay when something new is done.
    pub(crate) branching: bool,
    /// What the next step is called, and those without a name.
    pub(crate) name: Option<&'static str>,
    pub(crate) usual_name: &'static str,
    pub(crate) revision: u64,
    /// How often steps were undone or done again.
    pub(crate) travels: u64,
    /// How many bytes the steps may take, and whether some are new since that
    /// was checked.
    pub(crate) undo_limit: Option<(usize, bool)>,
    pub(crate) ledger: Option<Ledger>,
    /// The end of a pixel-perfect stroke, until the next commit.
    tip: Option<Tip>,
    /// For selecting it again once nothing is selected.
    pub(crate) last_selection: Option<Arc<Selection>>,
    /// The state that matches the file on disk; `None` once unreachable.
    pub(crate) saved: Option<StateId>,
    pub(crate) changes: Changes,
    /// For turning something repeatedly, until the next commit.
    pub(crate) enlarged: Option<Enlarged>,
    /// The cels that go along with the active one, see [`Self::set_chosen_cels`].
    pub(crate) chosen: Option<CelRange>,
    pub(crate) opaque: Opaque,
    /// What was moved, but not yet on other frames than the active one.
    pub(crate) trailing: Option<(Arc<Floating>, Selection)>,
    /// For showing other layers again, see [`Self::solo_layers`].
    pub(crate) solo: Option<Solo>,
    /// What shows where the background has nothing else.
    pub(crate) background: Color,
    /// The sprite as it is, while another one is shown in its place.
    pub(crate) previewed: Option<Box<Sprite>>,
    /// Takes what is drawn instead of the sprite, see [`Self::try_brush`].
    pub(crate) tried: Option<Overlay>,
    /// Pixels past the edges of the canvas that are not in their images yet.
    pub(crate) past_edges: PastEdges,
    /// How many groups of steps have not ended, see [`Self::start_group`].
    pub(crate) groups: usize,
}

impl Document {
    pub fn new(width: u32, height: u32) -> Self {
        Self::from_sprite(Sprite::new(width, height))
    }

    pub fn from_sprite(sprite: Sprite) -> Self {
        let changes = Changes {
            region: Some(sprite.full_region()),
            all_frames: true,
        };
        let layer = first_layer(&sprite);
        let mut sprite = sprite;
        sprite.use_palette_of(0);
        sprite.settle_solid_index(&[]);
        Self {
            state: State {
                sprite,
                layer,
                frame: 0,
                selection: None,
                floating: None,
                looped: None,
            },
            current: Vec::new(),
            merge: None,
            tile_mode: false,
            draws_anywhere: false,
            brush: Turned::default(),
            image_brush: None,
            painting: None,
            inking: Inking::default(),
            symmetry: Symmetry::default(),
            tiled: Tiled::default(),
            sketching: false,
            tileset_mode: TilesetMode::default(),
            tile_base: None,
            steps: Steps::default(),
            branching: false,
            name: None,
            usual_name: "",
            revision: 0,
            travels: 0,
            undo_limit: None,
            ledger: None,
            tip: None,
            last_selection: None,
            saved: Some(0),
            changes,
            enlarged: None,
            chosen: None,
            opaque: Opaque::default(),
            trailing: None,
            solo: None,
            background: [0, 0, 0, 255],
            previewed: None,
            tried: None,
            past_edges: PastEdges::default(),
            groups: 0,
        }
    }

    pub fn sprite(&self) -> &Sprite {
        &self.state.sprite
    }

    pub fn active_layer(&self) -> usize {
        self.state.layer
    }

    pub fn active_frame(&self) -> usize {
        self.state.frame
    }

    /// The active layer's image: pixels, or tiles if it is a tilemap.
    pub fn active_cel(&self) -> &Image {
        self.state.sprite.layers[self.state.layer].cel(self.state.frame)
    }

    pub fn can_draw(&self) -> bool {
        let State { sprite, layer, .. } = &self.state;
        sprite.layers[*layer].is_artwork()
            && (self.draws_anywhere || sprite.is_visible(*layer) && !sprite.is_locked(*layer))
    }

    /// Lets hidden and locked layers be drawn on as well, for scripts.
    pub fn set_draws_anywhere(&mut self, anywhere: bool) {
        self.commit();
        self.draws_anywhere = anywhere;
    }

    /// The tileset of the active layer, if that is a tilemap.
    pub fn active_tileset(&self) -> Option<usize> {
        self.state.sprite.layers[self.state.layer].tileset()
    }

    /// Whether drawing places whole tiles, with coordinates counting tiles and
    /// pixels made by [`Tile::to_pixel`]. Only ever true on tilemap layers.
    pub fn places_tiles(&self) -> bool {
        self.tile_mode && self.active_tileset().is_some()
    }

    /// Whether they would be, on a tilemap.
    pub fn tile_mode(&self) -> bool {
        self.tile_mode
    }

    pub fn set_tile_mode(&mut self, tile_mode: bool) {
        self.commit();
        self.tile_mode = tile_mode;
    }

    pub fn set_brush(&mut self, brush: Brush) {
        self.brush.brush = brush;
    }

    /// Turns the brush counterclockwise, in degrees. That makes no difference to
    /// round ones and pictures.
    pub fn set_brush_angle(&mut self, angle: i32) {
        self.brush.angle = angle;
    }

    pub fn symmetry(&self) -> Symmetry {
        self.symmetry
    }

    pub fn set_symmetry(&mut self, symmetry: Symmetry) {
        self.commit();
        self.symmetry = symmetry;
    }

    pub fn tiled(&self) -> Tiled {
        self.tiled
    }

    pub fn set_tiled(&mut self, tiled: Tiled) {
        self.commit();
        self.tiled = tiled;
    }

    /// The pixel of the sprite that is seen at a position, if that is on one of
    /// its repetitions.
    pub fn wrap_pixel(&self, at: (i32, i32)) -> (i32, i32) {
        let size = (self.sprite().width() as i32, self.sprite().height() as i32);
        self.tiled.wrap(at, size)
    }

    /// The same for cells.
    pub(crate) fn wrap(&self, at: (i32, i32)) -> (i32, i32) {
        let grid = self.grid();
        self.tiled.wrap(at, (grid.width, grid.height))
    }

    /// The cell at a pixel. Each repetition starts with a whole one, even if
    /// the sprite ends in the middle of one.
    pub fn cell_at(&self, (x, y): (i32, i32)) -> (i32, i32) {
        let (unit, grid, sprite) = (self.cell_size(), self.grid(), self.sprite());
        let cell = |at: i32, unit, cells, size, tiled| match tiled {
            true => at.div_euclid(size) * cells + at.rem_euclid(size) / unit,
            false => at.div_euclid(unit),
        };
        (
            cell(x, unit.0, grid.width, sprite.width() as i32, self.tiled.x),
            cell(y, unit.1, grid.height, sprite.height() as i32, self.tiled.y),
        )
    }

    /// The pixel at the corner of a cell.
    fn corner_of(&self, (x, y): (i32, i32)) -> (i32, i32) {
        let (unit, grid, sprite) = (self.cell_size(), self.grid(), self.sprite());
        let corner = |cell: i32, unit, cells, size, tiled| match tiled {
            true => cell.div_euclid(cells) * size + cell.rem_euclid(cells) * unit,
            false => cell * unit,
        };
        (
            corner(x, unit.0, grid.width, sprite.width() as i32, self.tiled.x),
            corner(y, unit.1, grid.height, sprite.height() as i32, self.tiled.y),
        )
    }

    /// The parts of the sprite that `cells` cover, which are several if they
    /// come in again on the opposite side.
    pub(crate) fn on_sprite(&self, cells: Bounds) -> impl Iterator<Item = Bounds> + use<> {
        let grid = self.grid();
        let across = spans(cells.x, cells.width, grid.width, self.tiled.x);
        let down = spans(cells.y, cells.height, grid.height, self.tiled.y);
        down.into_iter().flat_map(move |(y, height)| {
            across.clone().into_iter().map(move |(x, width)| Bounds {
                x,
                y,
                width,
                height,
            })
        })
    }

    /// Where the lines meet that drawing is mirrored at, in half pixels.
    pub fn symmetry_center(&self) -> (i32, i32) {
        let size = (self.sprite().width as i32, self.sprite().height as i32);
        // The sprite may have become smaller since.
        let within = |(x, y): (i32, i32)| (x.clamp(0, 2 * size.0), y.clamp(0, 2 * size.1));
        self.symmetry.center.map_or(size, within)
    }

    /// How to get from what is drawn to all of its images, itself being last.
    pub(crate) fn mirrors(&self) -> Vec<Mirror> {
        let (center, size) = (self.symmetry_center(), self.cell_size());
        self.symmetry.mirrors((center.0.div_euclid(size.0), center.1.div_euclid(size.1)))
    }

    /// What to draw at the image of a position. Tiles have to be turned over.
    pub(crate) fn mirrored(&self, mirror: Mirror, pixel: Pixel) -> Pixel {
        if !self.places_tiles() {
            return pixel;
        }
        let (width, height) = self.cell_size();
        mirror.tile(pixel, width == height)
    }

    pub fn take_changes(&mut self) -> Changes {
        std::mem::take(&mut self.changes)
    }

    // What is active. Not part of the undo history.

    pub fn select_layer(&mut self, layer: usize) {
        self.commit();
        self.state.layer = layer.min(self.state.sprite.layers.len() - 1);
    }

    pub fn select_frame(&mut self, frame: usize) {
        self.commit();
        let frame = frame.min(self.state.sprite.frames.len() - 1);
        if frame != self.state.frame {
            self.state.frame = frame;
            self.state.sprite.use_palette_of(frame);
            self.changes.region = Some(self.state.sprite.full_region());
        }
    }

    // Selecting pixels. That is part of the undo history, but does not count as
    // a change to the file.

    /// What drawing is limited to, if anything. In pixels, also for tiles.
    pub fn selection(&self) -> Option<&Arc<Selection>> {
        self.state.selection.as_ref()
    }

    /// Repeated calls are one undo step, until the next commit.
    pub fn select(&mut self, selection: Option<Selection>) {
        if self.merge != Some(Merge::Select) {
            self.commit();
        }
        if self.state.selection.as_deref() == selection.as_ref() {
            return;
        }
        if self.merge.is_none() {
            if let Some(selection) = &self.state.selection {
                self.last_selection = Some(selection.clone());
            }
            self.push(Edit::Selection {
                selection: self.state.selection.clone(),
                floating: self.state.floating.clone(),
            }, t!("undo.select"));
            self.merge = Some(Merge::Select);
        }
        self.state.selection = selection.map(Arc::new);
        self.state.floating = None;
    }

    // Drawing. Pixels come from [`Sprite::pixel_for`] or [`Tile::to_pixel`].
    //
    // Drawing pixels on a tilemap changes its tiles, wherever they are used.
    // Empty cells get a new tile.

    /// Puts the brush at (`x`, `y`), clipped to the sprite and the selection.
    /// The ink says what happens to the pixels.
    pub fn stamp(&mut self, x: i32, y: i32, size: i32, pixel: Pixel) {
        if !self.jumble_at((x, y)) {
            return;
        }
        if self.picture().is_some() {
            return self.stamp_picture((x, y), pixel);
        }
        for part in self.brush.parts((x, y), size) {
            self.fill(part, pixel);
        }
    }

    /// What the brush covers at a position, in pixels or tiles.
    pub(crate) fn brush_parts(&self, at: (i32, i32), size: i32) -> Vec<Bounds> {
        match self.picture() {
            Some(brush) => brush.image.parts(at).collect(),
            None => self.brush.parts(at, size),
        }
    }

    /// Also fills the images of `bounds`.
    pub(crate) fn fill(&mut self, bounds: Bounds, pixel: Pixel) {
        if self.picture().is_some() {
            return self.fill_with_picture(bounds, pixel);
        }
        for mirror in self.mirrors() {
            let pixel = self.mirrored(mirror, pixel);
            for part in self.on_sprite(mirror.bounds(bounds)) {
                for y in part.y..part.y + part.height {
                    for x in part.x..part.x + part.width {
                        self.write(x, y, pixel);
                    }
                }
            }
        }
    }

    /// Draws a shape between two points, both included. The outline is as wide
    /// as a brush of that `size` makes it; `filled` ones have none.
    pub fn draw_shape(
        &mut self,
        shape: Shape,
        from: (i32, i32),
        to: (i32, i32),
        size: i32,
        filled: bool,
        pixel: Pixel,
    ) {
        let bounds = Bounds::around(from, to);
        if filled {
            self.start_pattern(from);
        }
        match shape {
            Shape::Line => self.line(from, to, size, pixel),
            Shape::Rectangle if filled => self.fill(bounds, pixel),
            Shape::Rectangle if !self.brush.is_upright_square() || self.picture().is_some() => {
                let last = (bounds.x + bounds.width - 1, bounds.y + bounds.height - 1);
                let corners =
                    [(bounds.x, bounds.y), (last.0, bounds.y), last, (bounds.x, last.1)];
                self.outline(&corners, size, pixel);
            }
            Shape::Rectangle => {
                let first = self.brush.parts((bounds.x, bounds.y), size)[0];
                let (width, height) = (bounds.width - 1 + size, bounds.height - 1 + size);
                let (right, bottom) = (first.x + bounds.width - 1, first.y + bounds.height - 1);
                self.fill(Bounds { width, ..first }, pixel);
                self.fill(Bounds { width, y: bottom, ..first }, pixel);
                self.fill(Bounds { height, ..first }, pixel);
                self.fill(Bounds { height, x: right, ..first }, pixel);
            }
            Shape::Ellipse if filled => {
                for row in filled_ellipse(bounds) {
                    self.fill(row, pixel);
                }
            }
            Shape::Ellipse => {
                for (x, y) in self.path_around(shape::ellipse(bounds), size) {
                    self.stamp(x, y, size, pixel);
                }
            }
        }
    }

    /// Takes back what has been drawn since the last commit, as if it had never
    /// happened.
    pub fn cancel_stroke(&mut self) {
        self.tip = None;
        self.painting = None;
        if self.merge == Some(Merge::Tiles) {
            self.undo_merged();
        }
        self.take_back(0);
    }

    /// Whether an edit is still going on, which may not be complete before the next
    /// [`Self::commit`].
    pub fn is_unsettled(&self) -> bool {
        self.merge.is_some() || !self.current.is_empty()
    }

    /// The sprite as it was before the edit that is still going on. `None` if
    /// there is nothing unsaved in that.
    pub fn settled_sprite(&self) -> Option<Sprite> {
        let now = self.steps.now();
        let before = self.steps.before().filter(|_| self.merge.is_some()).unwrap_or(now);
        if self.is_unsettled() && self.saved == Some(before) {
            return None;
        }
        if self.merge.is_some()
            && let Some(Edit::Structure(before)) = self.steps.step(now).map(|step| &step.edit)
        {
            return Some(before.sprite.clone());
        }
        let mut sprite = self.without_preview().clone();
        if !self.current.is_empty() {
            let cel = Arc::make_mut(&mut sprite.layers[self.state.layer].cels[self.state.frame]);
            for change in self.current.iter().rev() {
                cel.replace(change.index, change.before);
            }
        }
        Some(sprite)
    }

    /// Takes back the edits that are being merged, as if there had been none.
    pub(crate) fn undo_merged(&mut self) {
        self.merge = None;
        self.trailing = None;
        self.tile_base = None;
        self.enlarged = None;
        if let Some(step) = self.steps.take_last() {
            self.forget(&step);
            self.apply_edit(step.edit, true);
        }
    }

    /// Takes back all but the first few changes of the current stroke.
    fn take_back(&mut self, keep: usize) {
        for change in self.current.split_off(keep).into_iter().rev() {
            let State {
                sprite,
                layer,
                frame,
                ..
            } = &mut self.state;
            let cel = Arc::make_mut(&mut sprite.layers[*layer].cels[*frame]);
            cel.replace(change.index, change.before);
            let width = cel.width() as usize;
            self.touch((change.index % width) as u32, (change.index / width) as u32);
        }
    }

    /// All positions that the brush has to go to along a path.
    pub(crate) fn path(&self, path: Vec<(i32, i32)>, size: i32) -> Vec<(i32, i32)> {
        if self.picture().is_some() { path } else { self.brush.along(path, size) }
    }

    /// The same if they are in any order.
    pub(crate) fn path_around(&self, path: Vec<(i32, i32)>, size: i32) -> Vec<(i32, i32)> {
        if self.picture().is_some() { path } else { self.brush.around(path, size) }
    }

    /// Stamps along the line between two points, both ends included.
    pub fn line(&mut self, from: (i32, i32), to: (i32, i32), size: i32, pixel: Pixel) {
        for (x, y) in self.path(shape::line(from, to), size) {
            self.stamp(x, y, size, pixel);
        }
    }

    /// Goes on with a stroke drawn by hand, leaving out the corners of steps so
    /// that it is one pixel thin everywhere.
    pub fn pixel_perfect(&mut self, from: (i32, i32), to: (i32, i32), size: i32, pixel: Pixel) {
        let angle = self.brush.angle as f32;
        let [from, to] = [from, to].map(|at| Dab { at, size: size as f32, angle, mix: 0.0 });
        self.stroke(from, to, &pixel.into(), true);
    }

    /// Goes on to the next place of such a stroke.
    pub(crate) fn perfect_step(&mut self, dab: Dab, paint: &Paint) {
        let before = match self.tip.take() {
            Some(tip) if tip.dab.at == dab.at => {
                self.tip = Some(tip);
                return;
            }
            Some(tip) if tip.before.is_some_and(|before| is_corner(before.at, tip.dab.at, dab.at)) => {
                let before = tip.before;
                match tip.state {
                    Some(state) => {
                        self.state = *state;
                        self.everything_changed();
                    }
                    None => self.take_back(tip.changes),
                }
                before
            }
            Some(tip) => Some(tip.dab),
            None => None,
        };
        let changes = self.current.len();
        // Changes to tiles are not in the list.
        let in_tiles = self.active_tileset().is_some() && !self.places_tiles();
        let state = in_tiles.then(|| Box::new(self.state.clone()));
        if let Some(before) = before {
            self.connect(before, dab, paint);
        }
        self.dab(dab, paint);
        self.tip = Some(Tip {
            before,
            dab,
            changes,
            state,
        });
    }

    /// What [`Self::line`] would cover, in pixels or tiles.
    pub fn line_preview(&self, from: (i32, i32), to: (i32, i32), size: i32) -> Vec<Bounds> {
        if self.picture().is_some() || self.brush.brush == Brush::Line {
            let at = self.path(shape::line(from, to), size).into_iter();
            return self.covered(at.flat_map(|at| self.brush_parts(at, size)));
        }
        // Each row is covered from its first to its last pixel.
        let mut rows: BTreeMap<i32, (i32, i32)> = BTreeMap::new();
        for (x, y) in shape::line(from, to) {
            for part in self.brush.parts((x, y), size) {
                let right = part.x + part.width;
                for y in part.y..part.y + part.height {
                    let (start, end) = rows.entry(y).or_insert((part.x, right));
                    (*start, *end) = ((*start).min(part.x), (*end).max(right));
                }
            }
        }
        let rows = rows.into_iter().map(|(y, (start, end))| Bounds {
            x: start,
            y,
            width: end - start,
            height: 1,
        });
        let grid = self.grid();
        if !self.symmetry.is_on() && self.tiled == Tiled::default() {
            let selected = |x, y| self.is_selected(x, y);
            return rows.flat_map(|row| runs(row.intersection(grid), selected)).collect();
        }
        self.covered(rows)
    }

    /// What filling all of the `parts` would change, each cell only once.
    pub(crate) fn covered(&self, parts: impl IntoIterator<Item = Bounds>) -> Vec<Bounds> {
        let grid = self.grid();
        // The images may overlap, and some of the rows turn into columns.
        let index = |x: i32, y: i32| (y * grid.width + x) as usize;
        let mut covered = vec![false; index(0, grid.height)];
        let mirrors = self.mirrors();
        for part in parts {
            for mirror in &mirrors {
                for part in self.on_sprite(mirror.bounds(part)) {
                    for y in part.y..part.y + part.height {
                        let start = index(part.x, y);
                        covered[start..start + part.width as usize].fill(true);
                    }
                }
            }
        }
        runs(grid, |x, y| covered[index(x, y)] && self.is_selected(x, y))
    }

    /// The lines around what the brush would cover at a position, along with
    /// its images. As pairs of corners of pixels.
    pub fn brush_outline(&self, at: (i32, i32), size: i32) -> Vec<[(i32, i32); 2]> {
        self.dab_outline(Dab { at, size: size as f32, angle: self.brush.angle as f32, mix: 1.0 })
    }

    /// The same for one that may differ from the usual brush.
    pub fn dab_outline(&self, dab: Dab) -> Vec<[(i32, i32); 2]> {
        let lines = match self.picture() {
            Some(brush) => brush.image.outline(dab.at),
            None => {
                let brush = Turned { angle: dab.whole_angle(), ..self.brush };
                let shape = brush.shape(dab.at, dab.whole_size());
                shape.map_or_else(Vec::new, |shape| shape.outline())
            }
        };
        self.mirrored_lines(&lines)
    }

    /// The lines around a single cell and its images.
    pub fn cell_outline(&self, at: (i32, i32)) -> Vec<[(i32, i32); 2]> {
        let cell = Selection::rect(Bounds::around(at, at));
        self.mirrored_lines(&cell.map_or_else(Vec::new, |cell| cell.outline()))
    }

    fn mirrored_lines(&self, lines: &[[(i32, i32); 2]]) -> Vec<[(i32, i32); 2]> {
        let mirrors = self.mirrors().into_iter();
        let images = mirrors.map(|mirror| lines.iter().map(move |line| line.map(|at| self.corner_of(mirror.corner(at)))));
        images.flatten().collect()
    }

    /// Replaces what is connected to a position and has exactly the same pixels.
    pub fn flood_fill(&mut self, x: i32, y: i32, pixel: Pixel) {
        self.fill_similar((x, y), pixel, &FillOptions::default());
    }

    /// Replaces what looks like a position on the active layer.
    pub fn fill_similar(&mut self, at: (i32, i32), pixel: Pixel, options: &FillOptions) {
        if !self.can_draw() {
            return;
        }
        self.start_pattern(at);
        let mut done: Vec<Selection> = Vec::new();
        // What was asked for comes first, as the others may be part of it.
        for mirror in self.mirrors().into_iter().rev() {
            let at = self.wrap(mirror.position(at));
            if done.iter().any(|cells| cells.contains(at.0, at.1)) {
                continue;
            }
            let Some(cells) = self.cells_to_fill(at, options) else {
                continue;
            };
            let pixel = self.mirrored(mirror, pixel);
            if self.picture().is_some() {
                self.fill_cells_with_picture(mirror, &cells, pixel);
            } else {
                for (x, y) in cells.pixels() {
                    self.write(x, y, pixel);
                }
            }
            done.push(cells);
        }
    }

    /// What drawing at a position would replace.
    pub(crate) fn read(&self, x: i32, y: i32) -> Option<Pixel> {
        self.state.read(self.places_tiles(), x, y)
    }

    /// Draws with the ink. Returns whether anything changed.
    pub(crate) fn write(&mut self, x: i32, y: i32, pixel: Pixel) -> bool {
        self.write_over(x, y, pixel, false)
    }

    /// The same, but it may go `on_top` of what the stroke has drawn already.
    pub(crate) fn write_over(&mut self, x: i32, y: i32, pixel: Pixel, on_top: bool) -> bool {
        if !self.can_draw() || !self.is_selected(x, y) {
            return false;
        }
        let after = self.inked(x, y, pixel, on_top);
        after.is_some_and(|after| self.replace(x, y, after))
    }

    /// Draws without the ink. Returns whether anything changed.
    pub(crate) fn replace(&mut self, x: i32, y: i32, after: Pixel) -> bool {
        if !self.can_draw() || !self.is_selected(x, y) {
            return false;
        }
        if self.active_tileset().is_some() && !self.tile_mode && self.tried.is_none() {
            return self.keep_inking(|doc| doc.write_into_tile(x, y, after));
        }
        let after = match self.sprite().is_background(self.active_layer()) {
            true => self.sprite().pixel_over(self.background, after, 255),
            false => after,
        };
        if self.tried.is_some() {
            return self.try_pixel(x, y, after);
        }
        let State {
            sprite,
            layer,
            frame,
            floating,
            ..
        } = &mut self.state;
        let cel = &mut sprite.layers[*layer].cels[*frame];
        let Some(index) = cel.index(x, y).filter(|i| cel.pixels()[*i] != after) else {
            return false;
        };
        *floating = None;
        let before = Arc::make_mut(cel).replace(index, after);
        self.current.push(PixelChange {
            index,
            before,
            after,
        });
        self.touch(x as u32, y as u32);
        true
    }

    /// Has a pixel or tile of the active cel redrawn.
    fn touch(&mut self, x: u32, y: u32) {
        let sprite = &self.state.sprite;
        let (width, height) = self.active_tileset().map_or((1, 1), |i| {
            let tileset = &sprite.tilesets[i];
            (tileset.tile_width, tileset.tile_height)
        });
        // Tiles at the edge may reach past the sprite.
        let (x, y) = (x * width, y * height);
        let changed = Region {
            x,
            y,
            width: width.min(sprite.width - x),
            height: height.min(sprite.height - y),
        };
        let region = &mut self.changes.region;
        *region = Some(region.map_or(changed, |r| r.union(changed)));
    }

    // Layers.

    /// Adds an empty layer above the active one, or inside it if that is a
    /// group, and selects it.
    pub fn add_layer(&mut self) {
        self.add(LayerKind::Image, t!("names.layer"));
    }

    /// Adds a tilemap layer. It uses an existing tileset, or a new one with the
    /// given tile size.
    pub fn add_tilemap(&mut self, tileset: Option<usize>, tile_width: u32, tile_height: u32) {
        let flips = TileFlips::default();
        self.add_tilemap_with(tileset, NewTileset { tile_width, tile_height, flips });
    }

    /// The same with everything that there is to choose about a new tileset.
    pub fn add_tilemap_with(&mut self, tileset: Option<usize>, new: NewTileset) {
        if self.state.sprite.layers.len() >= MAX_LAYERS {
            return;
        }
        let tilesets = &self.state.sprite.tilesets;
        let existing = tileset.filter(|i| *i < tilesets.len());
        let kind = LayerKind::Tilemap {
            tileset: existing.unwrap_or(tilesets.len()),
        };
        if existing.is_none() {
            let new = self.state.sprite.new_tileset(new);
            let stacks = self.state.sprite.stacks();
            self.named(t!("undo.new_tilemap")).edit(None, |state| state.sprite.tilesets.push(new));
            // Adding the layer belongs to the same undo step.
            Self::insert(&mut self.state, kind, t!("names.tilemap"));
            self.state.sprite.settle_keys();
            self.state.sprite.settle_stacks(&stacks);
            self.state.sprite.settle_layer_ids();
        } else {
            self.add(kind, t!("names.tilemap"));
        }
    }

    fn add(&mut self, kind: LayerKind, name: &str) {
        if self.state.sprite.layers.len() < MAX_LAYERS {
            let step = if kind == LayerKind::Image { t!("undo.new_layer") } else { t!("undo.new_tilemap") };
            self.named(step).edit(None, |state| Self::insert(state, kind, name));
        }
    }

    pub(crate) fn insert(state: &mut State, kind: LayerKind, name: &str) {
        let sprite = &mut state.sprite;
        let active = &mut sprite.layers[state.layer];
        let mut level = active.level;
        if active.is_group() {
            active.collapsed = false;
            level += 1;
        } else {
            state.layer += 1;
        }
        let layer = new_layer(sprite, kind, name, level);
        sprite.layers.insert(state.layer, layer);
    }

    pub fn can_clear(&self) -> bool {
        self.can_draw() && self.has_artwork_to_float()
    }

    /// Erases what is selected, on all cels that go along, or everything the
    /// active layer has on the active frame. The latter leaves linked cels alone.
    pub fn clear(&mut self) {
        // The current stroke may be all there is.
        self.commit();
        if self.can_clear() && self.state.selection.is_some() {
            self.clear_selected(false);
        } else if self.can_clear() {
            self.tile_base = self.current_tile_base();
            self.named(t!("undo.clear")).edit(Some(Merge::Float), |state| {
                cels::clear(&mut state.sprite.layers[state.layer].cels, state.frame);
            });
            self.commit();
        }
    }

    pub fn can_ungroup(&self) -> bool {
        let layers = &self.state.sprite.layers;
        layers[self.state.layer].is_group() && layers.len() > 1
    }

    /// Removes the active group but keeps what is in it.
    pub fn ungroup(&mut self) {
        if !self.can_ungroup() {
            return;
        }
        self.named(t!("undo.ungroup")).edit(None, |state| {
            let sprite = &mut state.sprite;
            let (level, clipped) = (sprite.layers[state.layer].level, sprite.layers[state.layer].clipped);
            for i in sprite.contents(state.layer) {
                sprite.layers[i].level -= 1;
                // What was clipped as one stays clipped.
                sprite.layers[i].clipped |= clipped && sprite.layers[i].level == level && !sprite.layers[i].is_reference();
            }
            sprite.layers.remove(state.layer);
            state.layer = state.layer.saturating_sub(1);
        });
    }

    pub fn rename_layer(&mut self, layer: usize, name: &str) {
        if self.state.sprite.layers[layer].name != name {
            self.named(t!("undo.rename_layer")).edit(None, |state| {
                state.sprite.layers[layer].name = name.into();
            });
        }
    }

    /// Folds or unfolds a group in the layer list. Not worth an undo step.
    pub fn toggle_group_collapsed(&mut self, layer: usize) {
        let layer = &mut self.state.sprite.layers[layer];
        layer.collapsed = layer.is_group() && !layer.collapsed;
    }

    // Colours.

    /// Makes pixels refer to palette entries. The palette gains the colours it
    /// lacks if they fit; otherwise pixels take the closest entry.
    pub fn convert_to_indexed(&mut self) {
        self.convert_to_indexed_with(&Conversion::default());
    }

    pub fn convert_to_rgb(&mut self) {
        if self.state.sprite.color_mode != crate::ColorMode::Rgb {
            self.named(t!("undo.convert_to_rgb")).edit(None, |state| state.sprite.make_rgb());
        }
    }

    pub fn set_palette_color(&mut self, index: usize, color: Color) {
        let current = self.state.sprite.palette.get(index);
        if current.is_some_and(|current| *current != color) {
            self.named(t!("undo.change_color")).edit(Some(Merge::PaletteColor(index)), |state| {
                let former = state.sprite.all_former_colors();
                Arc::make_mut(&mut state.sprite.palette)[index] = color;
                state.sprite.keep_former(former);
            });
        }
    }

    pub fn can_add_palette_color(&self) -> bool {
        self.state.sprite.palette.len() < MAX_INDEXED
    }

    /// Adds a colour at the end of the palette and returns where that is.
    pub fn add_palette_color(&mut self, color: Color) -> Option<usize> {
        if !self.can_add_palette_color() {
            return None;
        }
        self.named(t!("undo.add_color")).edit(None, |state| {
            let old = &state.sprite.palette;
            state.sprite.palette = old.iter().copied().chain([color]).collect();
        });
        Some(self.state.sprite.palette.len() - 1)
    }

    pub fn can_remove_palette_color(&self, index: usize) -> bool {
        self.can_remove_palette_colors(&[index])
    }

    /// Removes a palette entry, see [`Self::remove_palette_colors`].
    pub fn remove_palette_color(&mut self, index: usize) {
        self.remove_palette_colors(&[index]);
    }

    // Tags.

    /// A tag for the active frame, ready to be changed and then added.
    pub fn suggest_tag(&self) -> Tag {
        let tags = &self.state.sprite.tags;
        Tag {
            name: unused_name(t!("names.tag"), tags.len() + 1, |name| {
                tags.iter().any(|t| t.name == name)
            }),
            from: self.state.frame,
            to: self.state.frame,
            direction: Default::default(),
            repeat: 0,
            color: LABEL_COLORS[tags.len() % LABEL_COLORS.len()],
            text: String::new(),
            properties: Default::default(),
            extensions: Default::default(),
            key: Default::default(),
        }
    }

    pub fn add_tag(&mut self, tag: Tag) {
        let tag = self.checked_tag(tag);
        self.named(t!("undo.new_tag")).edit(None, |state| state.sprite.tags.push(tag));
    }

    pub fn set_tag(&mut self, index: usize, tag: Tag) {
        let tag = self.checked_tag(tag);
        if self.state.sprite.tags[index] != tag {
            self.named(t!("undo.tag_properties")).edit(None, |state| state.sprite.tags[index] = tag);
        }
    }

    fn checked_tag(&self, mut tag: Tag) -> Tag {
        tag.to = tag.to.min(self.state.sprite.frames.len() - 1);
        tag.from = tag.from.min(tag.to);
        tag
    }

    pub fn remove_tag(&mut self, index: usize) {
        self.named(t!("undo.delete_tag")).edit(None, |state| {
            state.sprite.tags.remove(index);
        });
    }

    // Slices.

    /// Adds a slice that is the same on every frame and returns its position.
    /// Further changes until the next commit belong to the same undo step.
    pub fn add_slice(&mut self, bounds: Bounds) -> usize {
        self.add_slice_in(bounds, None)
    }

    /// The same in a color. Without one, each gets another.
    pub fn add_slice_in(&mut self, bounds: Bounds, color: Option<Color>) -> usize {
        let slices = &self.state.sprite.slices;
        let index = slices.len();
        let slice = Slice {
            name: unused_name(t!("names.slice"), index + 1, |name| {
                slices.iter().any(|s| s.name == name)
            }),
            color: color.unwrap_or(LABEL_COLORS[index % LABEL_COLORS.len()]),
            text: String::new(),
            properties: Default::default(),
            extensions: Default::default(),
            keys: vec![SliceKey {
                frame: 0,
                bounds,
                center: None,
                pivot: None,
            }],
            key: Default::default(),
        };
        self.commit();
        self.named(t!("undo.new_slice")).edit(Some(Merge::Slice(index)), |state| {
            state.sprite.slices.push(slice);
        });
        index
    }

    /// Puts a copy of a slice next to it, or on top if there is no room, and
    /// returns its position.
    pub fn duplicate_slice(&mut self, index: usize) -> usize {
        self.duplicate_slices(&[index])[0]
    }

    pub fn rename_slice(&mut self, index: usize, name: &str) {
        if self.state.sprite.slices[index].name != name {
            self.named(t!("undo.rename_slice")).edit(None, |state| {
                state.sprite.slices[index].name = name.into();
            });
        }
    }

    /// Changes where a slice is, from its last key up to the active frame on.
    pub fn set_slice_key(&mut self, index: usize, key: SliceKey) {
        self.set_slice_keys(&[(index, key)]);
    }

    /// Lets a slice be somewhere else from the active frame on.
    pub fn add_slice_key(&mut self, index: usize) {
        self.add_slice_keys(&[index]);
    }

    pub fn remove_slice(&mut self, index: usize) {
        self.remove_slices(&[index]);
    }

    // Frames.

    /// Adds a frame after the active one and selects it. It starts as a copy
    /// of the active frame, linked to it on layers that prefer that, or empty.
    pub fn add_frame(&mut self, copy: bool) {
        if self.state.sprite.frames.len() >= MAX_FRAMES {
            return;
        }
        self.named(t!("undo.new_frame")).edit(None, |state| {
            let sprite = &mut state.sprite;
            let from = state.frame;
            state.frame += 1;
            let frame = sprite.frames[from].clone();
            sprite.frames.insert(state.frame, frame);
            for layer in &mut sprite.layers {
                // References are for all frames, unless they are not linked.
                let linked = layer.continuous && (copy || layer.is_reference());
                let cels = &mut layer.cels;
                if linked {
                    cels.insert_link(state.frame, from);
                } else if copy {
                    cels.insert_copy(state.frame, from);
                } else {
                    cels.insert(state.frame, cels::blank_like(&cels[from]), 255);
                }
            }
            sprite.tags.iter_mut().for_each(|t| t.frame_added(from));
            sprite.slices.iter_mut().for_each(|s| s.frame_added(from));
            state.loop_makes_room(from + 1, 1);
        });
    }

    /// Removes the active frame, unless it is the only one.
    pub fn remove_frame(&mut self) {
        if self.state.sprite.frames.len() > 1 {
            self.named(t!("undo.delete_frame")).edit(None, |state| {
                let (sprite, frame) = (&mut state.sprite, state.frame);
                sprite.frames.remove(frame);
                for layer in &mut sprite.layers {
                    layer.cels.remove(frame);
                }
                let last = frame == sprite.frames.len();
                sprite.tags.retain_mut(|t| t.frame_removed(frame));
                sprite.slices.retain_mut(|s| s.frame_removed(frame, last));
                state.frame = frame.min(sprite.frames.len() - 1);
                state.loop_loses(frame);
            });
        }
    }

    /// Moves the active frame to another position. Tags and slice keys stay with
    /// the positions they are at.
    pub fn move_frame(&mut self, to: usize) {
        let to = to.min(self.state.sprite.frames.len() - 1);
        if to != self.state.frame {
            self.named(t!("undo.move_frame")).edit(Some(Merge::FrameOrder), |state| {
                let frame = state.sprite.frames.remove(state.frame);
                state.sprite.frames.insert(to, frame);
                for layer in &mut state.sprite.layers {
                    layer.cels.move_frame(state.frame, to);
                }
                state.frame = to;
            });
        }
    }

    pub fn set_frame_duration(&mut self, frame: usize, duration_ms: u16) {
        let duration_ms = duration_ms.max(1);
        if self.state.sprite.frames[frame].duration_ms != duration_ms {
            self.named(t!("undo.frame_duration")).edit(Some(Merge::Duration(frame)), |state| {
                state.sprite.frames[frame].duration_ms = duration_ms;
            });
        }
    }

    /// Makes every frame show as long as the active one.
    pub fn use_duration_for_all(&mut self) {
        let frames = &self.state.sprite.frames;
        let duration_ms = frames[self.state.frame].duration_ms;
        if frames.iter().any(|other| other.duration_ms != duration_ms) {
            self.named(t!("undo.frame_duration")).edit(None, |state| {
                state.sprite.frames.iter_mut().for_each(|frame| frame.duration_ms = duration_ms);
            });
        }
    }

    // History.

    pub(crate) fn edit(&mut self, merge: Option<Merge>, change: impl FnOnce(&mut State)) {
        let name = self.name.take();
        if merge.is_none() || merge != self.merge {
            self.commit();
            self.name = name;
            self.push(Edit::Structure(Box::new(self.state.clone())), plain_name(merge));
            self.merge = merge;
        }
        self.revision += 1;
        self.state.floating = None;
        if merge == Some(Merge::Tiles) {
            // These come one for each pixel, and never change the background.
            change(&mut self.state);
        } else {
            let known = self.state.sprite.background_images();
            let holes = self.state.sprite.images_with_holes();
            // Moving layers takes care of it itself.
            let stacks = if merge == Some(Merge::LayerOrder) { Default::default() } else { self.state.sprite.stacks() };
            change(&mut self.state);
            self.state.sprite.settle_palettes(self.state.frame);
            self.state.sprite.settle_background(self.background, &known);
            self.state.sprite.settle_solid_index(&holes);
            self.state.sprite.settle_keys();
            self.state.sprite.settle_stacks(&stacks);
            self.state.sprite.settle_layer_ids();
        }
        if merge.is_none() {
            self.drop_old_steps();
        }
        self.everything_changed();
    }

    /// Closes the current edit, making it one undo step.
    pub fn commit(&mut self) {
        self.sketching = false;
        self.tip = None;
        self.painting = None;
        self.inking.finish();
        self.enlarged = None;
        self.place_trailing();
        self.finish_writing();
        if matches!(self.merge.take(), Some(Merge::Tiles | Merge::Float)) {
            if let Some(base) = self.tile_base.take() {
                self.state.settle_tiles(&base);
            }
            self.everything_changed();
        }
        if !self.current.is_empty() {
            let edit = Edit::Pixels {
                layer: self.state.layer,
                frame: self.state.frame,
                changes: std::mem::take(&mut self.current),
            };
            self.push(edit, t!("undo.draw"));
            self.revision += 1;
        }
        self.name = None;
        self.drop_old_steps();
    }

    /// `plain` is what it is called if there is no better name.
    pub(crate) fn push(&mut self, edit: Edit, plain: &'static str) {
        if !self.branching {
            self.drop_undone();
        }
        let usual = Some(self.usual_name).filter(|name| !name.is_empty());
        let name = self.name.take().or(usual).unwrap_or(plain);
        let step = self.steps.add(name, edit);
        if let Some(ledger) = &mut self.ledger {
            ledger.add(step);
        }
        if let Some((_, unchecked)) = &mut self.undo_limit {
            *unchecked = true;
        }
    }

    pub fn undo(&mut self) {
        self.commit();
        self.travels += 1;
        self.step_back();
    }

    /// If there are several ways on, this takes the one that was used last.
    pub fn redo(&mut self) {
        self.commit();
        self.travels += 1;
        if let Some(next) = self.steps.next() {
            self.step_on(next);
        }
    }

    /// Goes to the state that the present one was made from.
    pub(crate) fn step_back(&mut self) {
        self.apply(self.steps.now(), true);
        self.steps.left();
    }

    /// Goes to a state that was made from the present one.
    pub(crate) fn step_on(&mut self, next: StateId) {
        self.apply(next, false);
        self.steps.entered(next);
    }

    /// Applies a step in either direction, after which it holds what reverses that.
    fn apply(&mut self, id: StateId, backwards: bool) {
        let Some(step) = self.steps.step(id) else {
            return;
        };
        if let Some(ledger) = &mut self.ledger {
            ledger.remove(step);
        }
        let nothing = Edit::Selection { selection: None, floating: None };
        let edit = self.steps.edit_mut(id).map(|edit| std::mem::replace(edit, nothing));
        let edit = edit.map(|edit| self.apply_edit(edit, backwards));
        if let Some((place, edit)) = self.steps.edit_mut(id).zip(edit) {
            *place = edit;
        }
        if let Some((ledger, step)) = self.ledger.as_mut().zip(self.steps.step(id)) {
            ledger.add(step);
        }
    }

    pub(crate) fn apply_edit(&mut self, mut edit: Edit, backwards: bool) -> Edit {
        match &mut edit {
            Edit::Selection {
                selection,
                floating,
            } => {
                std::mem::swap(&mut self.state.selection, selection);
                std::mem::swap(&mut self.state.floating, floating);
                // The picture is the same.
                return edit;
            }
            Edit::Structure(other) => {
                std::mem::swap(&mut self.state, other);
                self.state.keep_loop(other);
            }
            Edit::Pixels {
                layer,
                frame,
                changes,
            } => {
                // Show the user where the change happened.
                self.state.layer = *layer;
                self.state.frame = *frame;
                self.state.sprite.use_palette_of(*frame);
                self.state.floating = None;
                let cel = &mut self.state.sprite.layers[*layer].cels[*frame];
                let cel = Arc::make_mut(cel);
                if backwards {
                    for change in changes.iter().rev() {
                        cel.replace(change.index, change.before);
                    }
                } else {
                    for change in changes.iter() {
                        cel.replace(change.index, change.after);
                    }
                }
            }
        }
        self.revision += 1;
        self.everything_changed();
        edit
    }

    pub(crate) fn everything_changed(&mut self) {
        self.changes = Changes {
            region: Some(self.state.sprite.full_region()),
            all_frames: true,
        };
    }

    pub fn can_undo(&self) -> bool {
        self.steps.before().is_some() || !self.current.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        self.current.is_empty() && self.steps.next().is_some()
    }

    pub fn is_modified(&self) -> bool {
        let Some(saved) = self.saved else {
            return true;
        };
        !self.current.is_empty() || !self.is_same(saved, self.steps.now())
    }

    pub fn mark_saved(&mut self) {
        self.commit();
        self.saved = Some(self.steps.now());
    }

    /// For when the file no longer holds any state that was here.
    pub fn mark_unsaved(&mut self) {
        self.commit();
        self.saved = None;
    }

    /// Goes on with what the file holds now, as one undo step. The active layer
    /// and frame stay if there still are such.
    pub fn replace_sprite(&mut self, sprite: Sprite) {
        self.commit();
        let layer = self.state.layer;
        let same = |sprite: &Sprite| sprite.layers.get(layer).map(|l| (l.name.clone(), l.is_artwork()));
        let kept = same(&sprite).is_some() && same(&sprite) == same(&self.state.sprite);
        let mut state = State {
            layer: if kept { layer } else { first_layer(&sprite) },
            frame: self.state.frame.min(sprite.frames.len() - 1),
            selection: None,
            floating: None,
            looped: None,
            sprite,
        };
        state.sprite.use_palette_of(state.frame);
        state.sprite.settle_solid_index(&[]);
        let old = std::mem::replace(&mut self.state, state);
        self.push(Edit::Structure(Box::new(old)), t!("undo.load_again"));
        self.revision += 1;
        self.solo = None;
        self.last_selection = None;
        self.everything_changed();
        self.mark_saved();
    }
}

/// The topmost layer that can be drawn on.
fn first_layer(sprite: &Sprite) -> usize {
    let layer = sprite.layers.iter().rposition(Layer::is_artwork);
    layer.unwrap_or(sprite.layers.len() - 1)
}

/// Whether a stroke steps sideways in the middle of three points.
pub(crate) fn is_corner(before: (i32, i32), at: (i32, i32), after: (i32, i32)) -> bool {
    let straight = |a: (i32, i32), b: (i32, i32)| a.0 == b.0 || a.1 == b.1;
    straight(before, at) && straight(at, after) && !straight(before, after)
}

/// Which sides of the sprite count as next to each other. What is drawn beyond
/// one comes in again on the other.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Tiled {
    pub x: bool,
    pub y: bool,
}

impl Tiled {
    pub(crate) fn wrap(self, (x, y): (i32, i32), (width, height): (i32, i32)) -> (i32, i32) {
        let wrap = |at: i32, size, on| if on { at.rem_euclid(size) } else { at };
        (wrap(x, width, self.x), wrap(y, height, self.y))
    }
}

/// The parts of 0 to `size` that so many cells from `start` on cover, as where
/// they start and how many they are.
fn spans(start: i32, length: i32, size: i32, tiled: bool) -> Vec<(i32, i32)> {
    let end = start + length;
    if !tiled {
        let (start, end) = (start.max(0), end.min(size));
        return if start < end { vec![(start, end - start)] } else { Vec::new() };
    }
    if length >= size {
        return vec![(0, size)];
    }
    let start = start.rem_euclid(size);
    let before_edge = length.min(size - start);
    let mut spans = vec![(start, before_edge)];
    if before_edge < length {
        spans.push((0, length - before_edge));
    }
    spans
}

/// The cells within `bounds` that are `wanted`, in pieces that are one row high
/// and do not overlap.
pub(crate) fn runs(bounds: Bounds, wanted: impl Fn(i32, i32) -> bool) -> Vec<Bounds> {
    let mut parts = Vec::new();
    for y in bounds.y..bounds.y + bounds.height {
        let mut part: Option<Bounds> = None;
        for x in bounds.x..bounds.x + bounds.width {
            if wanted(x, y) {
                let start = Bounds {
                    x,
                    y,
                    width: 0,
                    height: 1,
                };
                part.get_or_insert(start).width += 1;
            } else {
                parts.extend(part.take());
            }
        }
        parts.extend(part);
    }
    parts
}

/// Colours for telling tags and slices apart.
pub const LABEL_COLORS: [Color; 6] = [
    [74, 148, 221, 255],
    [232, 87, 74, 255],
    [98, 166, 71, 255],
    [240, 183, 101, 255],
    [196, 108, 196, 255],
    [88, 196, 181, 255],
];

/// "`kind` n" for the first n from `first` up that is not taken.
pub(crate) fn unused_name(kind: &str, first: usize, taken: impl Fn(&str) -> bool) -> String {
    (first..)
        .map(|n| format!("{kind} {n}"))
        .find(|name| !taken(name))
        .unwrap_or_default()
}

/// "`name` copy", or "`name` copy 2" and so on if that is taken.
pub fn copy_name(name: &str, taken: impl Fn(&str) -> bool) -> String {
    // Copies of copies are numbered instead of getting longer.
    let base = match name.rsplit_once(" copy") {
        Some((base, "")) => base,
        Some((base, n)) if n.trim_start().parse::<u32>().is_ok() => base,
        _ => name,
    };
    let first = t!("names.copy", base = base);
    if taken(&first) {
        unused_name(&first, 2, taken)
    } else {
        first
    }
}

pub(crate) fn new_layer(sprite: &Sprite, kind: LayerKind, name: &str, level: u16) -> Layer {
    let (width, height) = match kind {
        LayerKind::Image => (sprite.width, sprite.height),
        LayerKind::Group | LayerKind::Reference => (1, 1),
        LayerKind::Tilemap { tileset } => {
            sprite.tilesets[tileset].grid_size(sprite.width, sprite.height)
        }
    };
    let layers = &sprite.layers;
    let first = match kind {
        LayerKind::Image => layers.len() + 1,
        _ => 1,
    };
    Layer {
        name: unused_name(name, first, |name| layers.iter().any(|l| l.name == name)),
        kind,
        level,
        visible: true,
        locked: false,
        opacity: 255,
        blend: BlendMode::Normal,
        collapsed: false,
        cels: Cels::new(Arc::new(Image::new(width, height)), sprite.frames.len()),
        continuous: false,
        background: false,
        clipped: false,
        only_shape: false,
        user_data: UserData::default(),
        // Those that need one get it at the end of the edit.
        id: None,
        key: Default::default(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{TRANSPARENT, Tile};
    use crate::{Figure, Scaling, Transform};
    const RED: Color = [255, 0, 0, 255];
    const BLUE: Color = [0, 0, 255, 255];

    #[test]
    fn a_stroke_is_one_undo_step() {
        let mut doc = Document::new(8, 8);
        doc.line((0, 0), (4, 2), 1, RED);
        doc.line((4, 2), (7, 7), 3, BLUE);
        doc.commit();
        let drawn = doc.active_cel().clone();

        doc.undo();
        assert_eq!(doc.active_cel(), &Image::new(8, 8));
        assert!(!doc.can_undo());
        doc.redo();
        assert_eq!(doc.active_cel(), &drawn);
    }

    #[test]
    fn shapes() {
        let draw = |shape, size, filled| {
            let mut doc = Document::new(8, 8);
            doc.draw_shape(shape, (6, 5), (1, 1), size, filled, RED);
            let cel = doc.active_cel().clone();
            let dot = |x, y| if cel.get(x, y) == Some(RED) { '#' } else { '.' };
            let row = |y| (0..8).map(|x| dot(x, y)).collect();
            (0..8).map(row).collect::<Vec<String>>()
        };
        let (empty, full) = ("........", ".######.");
        let hollow = ".#....#.";
        assert_eq!(
            draw(Shape::Rectangle, 1, false),
            [empty, full, hollow, hollow, hollow, full, empty, empty]
        );
        assert_eq!(
            draw(Shape::Rectangle, 1, true),
            [empty, full, full, full, full, full, empty, empty]
        );
        assert_eq!(
            draw(Shape::Rectangle, 3, false),
            ["########", "########", "########", "###..###", "########", "########", "########", empty]
        );
        let (cap, side) = ("..####..", ".#....#.");
        assert_eq!(
            draw(Shape::Ellipse, 1, false),
            [empty, cap, side, side, side, cap, empty, empty]
        );
        assert_eq!(
            draw(Shape::Ellipse, 1, true),
            [empty, cap, full, full, full, cap, empty, empty]
        );
    }

    #[test]
    fn constrained_lines_have_even_steps() {
        for end in [(9, 4), (-8, 5), (4, 9), (-5, -9)] {
            let mut doc = Document::new(24, 24);
            let from = (12, 12);
            let to = Shape::Line.constrain(from, (from.0 + end.0, from.1 + end.1));
            doc.draw_shape(Shape::Line, from, to, 1, false, RED);
            let cel = doc.active_cel();
            let wide = end.0.abs() > end.1.abs();
            for a in 0..24 {
                let red = |b: &i32| {
                    let (x, y) = if wide { (*b, a) } else { (a, *b) };
                    cel.get(x, y) == Some(RED)
                };
                assert!(matches!((0..24).filter(red).count(), 0 | 2), "{end:?}");
            }
        }
    }

    #[test]
    fn pixel_perfect_strokes_have_no_corners() {
        let stroke = |doc: &mut Document, perfect| {
            // A staircase, then straight on, then a real corner.
            let points = [(0, 0), (1, 0), (1, 1), (2, 1), (2, 2), (3, 2), (6, 2), (6, 6)];
            for pair in points.windows(2) {
                if perfect {
                    doc.pixel_perfect(pair[0], pair[1], 1, RED);
                } else {
                    doc.line(pair[0], pair[1], 1, RED);
                }
            }
            doc.commit();
            let red = |(x, y): &(i32, i32)| doc.sprite().color_at(0, *x, *y) == Some(RED);
            let all = (0..8).flat_map(|y| (0..8).map(move |x| (x, y)));
            all.filter(red).collect::<Vec<_>>()
        };
        let mut doc = Document::new(8, 8);
        assert_eq!(stroke(&mut doc, false).len(), 13);
        doc.undo();
        let expected = [
            (0, 0), (1, 1), (2, 2), (3, 2), (4, 2), (5, 2), (6, 3), (6, 4), (6, 5), (6, 6),
        ];
        assert_eq!(stroke(&mut doc, true), expected);
        doc.undo();
        assert!(doc.active_cel().is_blank());

        // What was there before comes back, not what is transparent.
        doc.flood_fill(0, 0, BLUE);
        doc.commit();
        assert_eq!(stroke(&mut doc, true), expected);
        assert_eq!(doc.active_cel().get(1, 0), Some(BLUE));

        doc.add_tilemap(None, 4, 4);
        doc.toggle_layer_visible(0);
        assert_eq!(stroke(&mut doc, true), expected);
        assert_eq!(doc.sprite().tilesets()[0].tiles().len(), 4);
        doc.undo();
        assert!(doc.active_cel().is_blank());
    }

    #[test]
    fn line_previews_show_what_will_be_drawn() {
        let diagonal = Symmetry { falling: true, ..Default::default() };
        let straight = Symmetry { left_right: true, center: Some((5, 8)), ..Default::default() };
        let mut cases = Vec::new();
        for end in [((7, 3), 1), ((1, 9), 3), ((-4, 2), 2), ((-3, 1), 6), ((3, -5), 5)] {
            for symmetry in [Symmetry::default(), diagonal, straight] {
                cases.extend([(Brush::Square, 0), (Brush::Square, 30), (Brush::Round, 0), (Brush::Line, 45), (Brush::Line, -20)]
                    .map(|brush| (end, brush, symmetry)));
            }
        }
        let tiled = [Tiled::default(), Tiled { x: true, y: false }, Tiled { x: true, y: true }];
        let cases = cases.iter().flat_map(|case| tiled.map(|tiled| (*case, tiled)));
        for (((to, size), brush, symmetry), tiled) in cases {
            let mut doc = Document::new(8, 8);
            doc.set_brush(brush.0);
            doc.set_brush_angle(brush.1);
            doc.set_symmetry(symmetry);
            doc.set_tiled(tiled);
            doc.select(doc.rectangle((1, 1), (5, 6)));
            let parts = doc.line_preview((4, 4), to, size);
            doc.line((4, 4), to, size, RED);
            for y in 0..8 {
                for x in 0..8 {
                    let times = parts.iter().filter(|part| part.contains(x, y)).count();
                    let drawn = doc.active_cel().get(x, y) == Some(RED);
                    assert_eq!(times, usize::from(drawn), "{x} {y}");
                }
            }
            // Next to the canvas, on any side.
            doc.set_tiled(Tiled::default());
            for (from, to) in [((20, 1), (25, 3)), ((-20, 1), (-15, 6)), ((2, 30), (5, 40))] {
                assert!(doc.line_preview(from, to, size).is_empty());
            }
        }
    }

    fn drawing(doc: &Document) -> Vec<String> {
        let sprite = doc.sprite();
        let dot = |x, y| match sprite.color_at(0, x, y) {
            Some(RED) => '#',
            Some(BLUE) => 'o',
            _ => '.',
        };
        let row = |y| (0..sprite.width() as i32).map(|x| dot(x, y)).collect();
        (0..sprite.height() as i32).map(row).collect()
    }

    #[test]
    fn round_brushes() {
        let stamp = |size| {
            let mut doc = Document::new(6, 6);
            doc.set_brush(Brush::Round);
            doc.stamp(3, 3, size, RED);
            drawing(&doc)
        };
        let (empty, all) = ("......", "######");
        assert_eq!(stamp(1), [empty, empty, empty, "...#..", empty, empty]);
        assert_eq!(stamp(2), [empty, empty, "..##..", "..##..", empty, empty]);
        assert_eq!(stamp(3), [empty, empty, "...#..", "..###.", "...#..", empty]);
        assert_eq!(stamp(6), ["..##..", ".####.", all, all, ".####.", "..##.."]);
        // As wide as they say, all the way up.
        for size in 1..=crate::MAX_BRUSH {
            let mut doc = Document::new(70, 70);
            doc.set_brush(Brush::Round);
            doc.stamp(33, 33, size, RED);
            let row = &drawing(&doc)[33];
            assert_eq!(row.matches('#').count(), size as usize, "{row}");
        }

        let mut doc = Document::new(9, 9);
        doc.set_brush(Brush::Round);
        doc.draw_shape(Shape::Rectangle, (1, 1), (7, 7), 3, false, RED);
        let (cap, full) = (".#######.", "#########");
        let hollow = "###...###";
        assert_eq!(drawing(&doc), [cap, full, full, hollow, hollow, hollow, full, full, cap]);
    }

    #[test]
    fn everything_is_drawn_symmetrically() {
        let mut doc = Document::new(8, 5);
        let both = Symmetry { left_right: true, top_bottom: true, ..Default::default() };
        doc.set_symmetry(both);
        doc.line((0, 0), (2, 1), 1, RED);
        // Something outside may have an image inside.
        doc.set_symmetry(Symmetry { center: Some((10, 5)), ..both });
        doc.stamp(9, 2, 1, BLUE);
        assert_eq!(drawing(&doc), ["#......#", ".##..##.", "o.......", ".##..##.", "#......#"]);

        // Corners of steps also go from the images.
        let mut doc = Document::new(8, 4);
        doc.set_symmetry(Symmetry { left_right: true, ..Default::default() });
        for pair in [(0, 0), (1, 0), (1, 1), (2, 1), (2, 2)].windows(2) {
            doc.pixel_perfect(pair[0], pair[1], 1, RED);
        }
        doc.commit();
        assert_eq!(drawing(&doc), ["#......#", ".#....#.", "..#..#..", "........"]);
        doc.undo();
        assert!(doc.active_cel().is_blank());

        // Filling starts from every image.
        doc.line((3, 0), (3, 3), 1, RED);
        doc.fill_similar((0, 0), BLUE, &FillOptions::default());
        assert_eq!(drawing(&doc), ["ooo##ooo"; 4]);
    }

    #[test]
    fn drawing_goes_on_at_the_opposite_edge() {
        let mut doc = Document::new(6, 3);
        doc.set_tiled(Tiled { x: true, y: false });
        doc.line((4, 1), (7, 1), 1, RED);
        doc.line((4, -1), (7, -1), 1, RED);
        assert_eq!(drawing(&doc), ["......", "##..##", "......"]);
        // So does filling.
        doc.set_tiled(Tiled { x: true, y: true });
        doc.line((0, 0), (0, 2), 1, RED);
        doc.line((3, 0), (3, 2), 1, RED);
        doc.stamp(0, 1, 1, RED);
        doc.fill_similar((4 - 6, 2 + 3), BLUE, &FillOptions::default());
        assert_eq!(drawing(&doc), ["#..#oo", "##.###", "#..#oo"]);
        // More than all of it is all of it.
        doc.draw_shape(Shape::Rectangle, (-9, 1), (30, 1), 1, true, BLUE);
        assert_eq!(drawing(&doc)[1], "oooooo");
    }

    #[test]
    fn repetitions_start_with_a_whole_tile() {
        let mut doc = Document::new(10, 8);
        doc.add_tilemap(None, 4, 4);
        doc.set_tile_mode(true);
        assert_eq!([-1, 9, 10, 14].map(|x| doc.cell_at((x, 0)).0), [-1, 2, 2, 3]);
        doc.set_tiled(Tiled { x: true, y: false });
        assert_eq!([-1, 9, 10, 14].map(|x| doc.cell_at((x, 0)).0), [-1, 2, 3, 4]);
        let xs = |doc: &Document, cell| {
            let lines = doc.brush_outline((cell, 0), 1);
            let mut xs: Vec<i32> = lines.iter().flatten().map(|at| at.0).collect();
            xs.sort_unstable();
            (xs[0], xs[xs.len() - 1])
        };
        assert_eq!(xs(&doc, 1), (4, 8));
        assert_eq!(xs(&doc, 2), (8, 10));
        assert_eq!(xs(&doc, 3), (10, 14));
        assert_eq!(xs(&doc, -1), (-2, 0));
    }

    #[test]
    fn images_of_tiles_are_turned_over() {
        let mut doc = Document::new(16, 16);
        doc.add_tilemap(None, 4, 4);
        doc.line((0, 0), (2, 0), 1, RED);
        doc.stamp(0, 1, 1, BLUE);
        doc.commit();
        doc.set_tile_mode(true);
        let all = Symmetry { left_right: true, rising: true, ..Default::default() };
        doc.set_symmetry(all);
        doc.stamp(0, 0, 1, Tile::EMPTY.to_pixel());
        let tile = Tile { index: 1, ..Tile::EMPTY };
        doc.stamp(1, 0, 1, tile.to_pixel());
        let picture = drawing(&doc);
        assert_eq!(picture.concat().matches('#').count(), 8 * 3, "{picture:?}");
        let pixel = |x, y| doc.sprite().color_at(0, x, y);
        for y in 0..16 {
            for x in 0..16 {
                assert_eq!(pixel(x, y), pixel(15 - x, y), "{picture:?}");
                assert_eq!(pixel(x, y), pixel(y, x), "{picture:?}");
            }
        }
    }

    #[test]
    fn filling_what_is_similar() {
        let near = [250, 5, 0, 255];
        let new = || {
            let mut doc = Document::new(5, 3);
            doc.stamp(0, 0, 1, RED);
            doc.stamp(1, 1, 1, RED);
            doc.stamp(2, 1, 1, near);
            doc.stamp(4, 2, 1, RED);
            doc.commit();
            doc
        };
        let fill = |doc: &mut Document, options: FillOptions| {
            doc.fill_similar((0, 0), BLUE, &options);
            drawing(doc)
        };
        let plain = FillOptions::default();
        assert_eq!(fill(&mut new(), plain), ["o....", ".#...", "....#"]);
        let corners = FillOptions { corners: true, ..plain };
        assert_eq!(fill(&mut new(), corners), ["o....", ".o...", "....#"]);
        let tolerant = FillOptions { tolerance: 5, ..corners };
        assert_eq!(fill(&mut new(), tolerant), ["o....", ".oo..", "....#"]);
        let anywhere = FillOptions { connected: false, ..plain };
        assert_eq!(fill(&mut new(), anywhere), ["o....", ".o...", "....o"]);

        // Lines on another layer keep it in, if asked to.
        let mut doc = new();
        doc.add_layer();
        let all_layers = FillOptions { all_layers: true, ..plain };
        assert_eq!(fill(&mut doc, all_layers), ["o....", ".#...", "....#"]);
        assert_eq!(doc.active_cel().pixels().iter().filter(|pixel| pixel[3] != 0).count(), 1);
        doc.undo();
        assert_eq!(fill(&mut doc, plain), ["ooooo"; 3]);
        // And so does the selection.
        doc.undo();
        doc.select(doc.rectangle((0, 0), (1, 2)));
        assert_eq!(fill(&mut doc, plain), ["oo...", "oo...", "oo..#"]);
    }

    #[test]
    fn a_cancelled_stroke_leaves_no_trace() {
        let mut doc = Document::new(8, 8);
        doc.draw_shape(Shape::Rectangle, (0, 0), (5, 5), 1, true, RED);
        doc.cancel_stroke();
        assert!(doc.active_cel().is_blank() && !doc.can_undo() && !doc.is_modified());
        doc.add_tilemap(None, 4, 4);
        doc.mark_saved();
        doc.stamp(1, 1, 1, RED);
        doc.cancel_stroke();
        assert!(doc.active_cel().is_blank() && !doc.is_modified());
        assert_eq!(doc.sprite().tilesets()[0].tiles().len(), 1);
    }

    #[test]
    fn duplicating_a_group_copies_what_is_in_it() {
        let mut doc = Document::new(4, 4);
        doc.stamp(1, 1, 1, RED);
        doc.group_layer();
        doc.duplicate_layer();
        let names = |doc: &Document| -> Vec<_> {
            doc.sprite().layers().iter().map(|l| (l.name.clone(), l.level)).collect()
        };
        let layer = ("Layer 1".to_owned(), 1);
        let expected = [
            layer.clone(),
            ("Group 1".into(), 0),
            layer.clone(),
            ("Group 1 copy".into(), 0),
        ];
        assert_eq!(names(&doc), expected);
        assert_eq!(doc.active_layer(), 3);
        doc.duplicate_layer();
        assert_eq!(names(&doc)[5], ("Group 1 copy 2".into(), 0));

        // They do not share what is drawn afterwards.
        doc.select_layer(2);
        doc.stamp(1, 1, 1, BLUE);
        let pixel = |layer: usize| doc.sprite().layers()[layer].cel(0).get(1, 1);
        assert_eq!([0, 2, 4].map(pixel), [Some(RED), Some(BLUE), Some(RED)]);
    }

    #[test]
    fn clearing_leaves_other_frames_and_locked_layers_alone() {
        let mut doc = Document::new(4, 4);
        doc.stamp(1, 1, 1, RED);
        doc.add_frame(true);
        doc.toggle_layer_locked(0);
        assert!(!doc.can_clear());
        doc.clear();
        assert!(!doc.active_cel().is_blank());
        doc.toggle_layer_locked(0);
        doc.clear();
        assert!(doc.active_cel().is_blank());
        assert!(!doc.sprite().layers()[0].cel(0).is_blank());
        doc.undo();
        assert_eq!(doc.active_cel().get(1, 1), Some(RED));
    }

    #[test]
    fn copied_slices_go_where_there_is_room() {
        let mut doc = Document::new(16, 16);
        let first = doc.add_slice(Bounds::around((0, 0), (7, 7)));
        let second = doc.duplicate_slice(first);
        let third = doc.duplicate_slice(second);
        let slice = |i: usize| {
            let slice = &doc.sprite().slices()[i];
            (slice.name.as_str(), slice.keys()[0].bounds)
        };
        assert_eq!(slice(second), ("Slice 1 copy", Bounds::around((8, 0), (15, 7))));
        assert_eq!(slice(third), ("Slice 1 copy 2", Bounds::around((8, 8), (15, 15))));
    }

    #[test]
    fn one_duration_for_all_frames() {
        let mut doc = Document::new(4, 4);
        doc.add_frame(true);
        doc.set_frame_duration(1, 250);
        doc.use_duration_for_all();
        assert!(doc.sprite().frames().iter().all(|f| f.duration_ms == 250));
        doc.undo();
        assert_eq!(doc.sprite().frames()[0].duration_ms, 100);
    }

    #[test]
    fn lines_reach_both_ends_in_every_direction() {
        for to in [(8, 4), (0, 4), (4, 0), (4, 8), (7, 8), (1, 0), (4, 4)] {
            let mut doc = Document::new(9, 9);
            doc.line((4, 4), to, 1, RED);
            assert_eq!(doc.active_cel().get(4, 4), Some(RED));
            assert_eq!(doc.active_cel().get(to.0, to.1), Some(RED));
        }
    }

    #[test]
    fn drawing_off_canvas_is_clipped() {
        let mut doc = Document::new(4, 4);
        doc.line((-10, -10), (20, 20), 2, RED);
        doc.flood_fill(-1, 0, RED);
        assert_eq!(doc.active_cel().get(0, 0), Some(RED));
        assert_eq!(doc.active_cel().get(3, 0), Some(TRANSPARENT));
    }

    #[test]
    fn fill_stops_at_borders() {
        let mut doc = Document::new(5, 5);
        doc.line((2, 0), (2, 4), 1, RED);
        doc.flood_fill(0, 0, BLUE);
        assert_eq!(doc.active_cel().get(1, 4), Some(BLUE));
        assert_eq!(doc.active_cel().get(2, 2), Some(RED));
        assert_eq!(doc.active_cel().get(3, 0), Some(TRANSPARENT));
    }

    #[test]
    fn modified_tracks_the_saved_state() {
        let mut doc = Document::new(4, 4);
        assert!(!doc.is_modified());
        doc.stamp(0, 0, 1, RED);
        assert!(doc.is_modified());
        doc.mark_saved();
        assert!(!doc.is_modified());
        doc.undo();
        assert!(doc.is_modified());
        doc.redo();
        assert!(!doc.is_modified());

        // Branching off below the saved state makes it unreachable.
        doc.undo();
        doc.stamp(1, 1, 1, BLUE);
        doc.commit();
        assert!(doc.is_modified());
    }

    #[test]
    fn replacing_the_sprite_is_one_step() {
        let mut doc = Document::new(4, 4);
        doc.add_layer();
        doc.add_frame(false);
        doc.select_layer(0);
        doc.stamp(0, 0, 1, RED);
        let before = doc.sprite().clone();
        doc.replace_sprite(Sprite::new(6, 6));
        assert!(doc.sprite() == &Sprite::new(6, 6) && !doc.is_modified());
        assert_eq!((doc.active_layer(), doc.active_frame()), (0, 0));
        doc.undo();
        assert!(doc.sprite() == &before && doc.is_modified());
        assert_eq!((doc.active_layer(), doc.active_frame()), (0, 1));
        doc.redo();
        assert!(!doc.is_modified());

        // What the file holds now was never here.
        doc.mark_unsaved();
        assert!(doc.is_modified());
        doc.undo();
        assert!(doc.is_modified());
    }

    #[test]
    fn layers_draw_separately_and_merge_in_order() {
        let mut doc = Document::new(2, 1);
        doc.stamp(0, 0, 1, RED);
        doc.stamp(1, 0, 1, RED);
        doc.add_layer();
        doc.stamp(0, 0, 1, BLUE);
        assert_eq!(doc.sprite().layers()[0].cel(0).get(0, 0), Some(RED));
        let shown = |doc: &Document| {
            let image = doc.sprite().flatten(0);
            assert_eq!(doc.sprite().color_at(0, 0, 0), image.get(0, 0));
            [image.get(0, 0).unwrap(), image.get(1, 0).unwrap()]
        };
        assert_eq!(shown(&doc), [BLUE, RED]);
        doc.move_layer(0, 0);
        assert_eq!(shown(&doc), [RED, RED]);
        doc.toggle_layer_visible(1);
        assert_eq!(shown(&doc), [BLUE, TRANSPARENT]);
    }

    #[test]
    fn copied_frames_are_independent() {
        let mut doc = Document::new(2, 2);
        doc.stamp(0, 0, 1, RED);
        doc.add_frame(true);
        assert_eq!(doc.active_frame(), 1);
        assert_eq!(doc.active_cel().get(0, 0), Some(RED));
        doc.stamp(0, 0, 1, BLUE);
        assert_eq!(doc.sprite().color_at(0, 0, 0), Some(RED));
        assert_eq!(doc.sprite().color_at(1, 0, 0), Some(BLUE));
        doc.add_frame(false);
        assert!(doc.active_cel().is_blank());
    }

    #[test]
    fn hidden_and_locked_layers_refuse_drawing() {
        let mut doc = Document::new(2, 2);
        doc.toggle_layer_locked(0);
        doc.stamp(0, 0, 1, RED);
        doc.flood_fill(0, 0, RED);
        doc.toggle_layer_locked(0);
        doc.toggle_layer_visible(0);
        doc.stamp(0, 0, 1, RED);
        assert!(doc.active_cel().is_blank());
        doc.toggle_layer_locked(0);
        doc.set_draws_anywhere(true);
        doc.stamp(0, 0, 1, RED);
        assert_eq!(doc.active_cel().get(0, 0), Some(RED));
    }

    #[test]
    fn the_last_layer_and_frame_stay() {
        let mut doc = Document::new(2, 2);
        doc.remove_layer();
        doc.remove_frame();
        assert!(!doc.can_undo());
        assert_eq!(doc.sprite(), &Sprite::new(2, 2));
    }

    #[test]
    fn slider_drags_merge_until_commit() {
        let mut doc = Document::new(2, 2);
        doc.set_layer_opacity(0, 200);
        doc.set_layer_opacity(0, 100);
        doc.commit();
        doc.set_layer_opacity(0, 50);
        doc.undo();
        assert_eq!(doc.sprite().layers()[0].opacity, 100);
        doc.undo();
        assert_eq!(doc.sprite().layers()[0].opacity, 255);
        assert!(!doc.can_undo());
    }

    #[test]
    fn groups_apply_to_their_contents() {
        let mut doc = Document::new(1, 1);
        doc.stamp(0, 0, 1, RED);
        doc.add_layer();
        doc.stamp(0, 0, 1, BLUE);
        doc.group_layer();
        let names = |doc: &Document| -> Vec<(String, u16)> {
            let layers = doc.sprite().layers().iter();
            layers.map(|l| (l.name.clone(), l.level)).collect()
        };
        let list = |items: &[(&str, u16)]| -> Vec<(String, u16)> {
            items.iter().map(|(n, l)| ((*n).into(), *l)).collect()
        };
        assert_eq!(names(&doc), list(&[("Layer 1", 0), ("Layer 2", 1), ("Group 1", 0)]));
        assert!(!doc.can_draw());

        doc.set_layer_opacity(2, 128);
        assert_eq!(doc.sprite().color_at(0, 0, 0), Some([127, 0, 128, 255]));
        doc.toggle_layer_visible(2);
        assert_eq!(doc.sprite().color_at(0, 0, 0), Some(RED));
        doc.select_layer(1);
        assert!(!doc.can_draw());
        doc.select_layer(2);
        doc.toggle_layer_visible(2);

        // Into the group, below what is there, and out again.
        doc.select_layer(0);
        doc.move_layer(1, 0);
        assert_eq!(names(&doc), list(&[("Layer 2", 1), ("Layer 1", 1), ("Group 1", 0)]));
        doc.move_layer(0, 1);
        assert_eq!(names(&doc), list(&[("Layer 1", 1), ("Layer 2", 1), ("Group 1", 0)]));
        doc.move_layer(0, 0);
        assert_eq!(names(&doc), list(&[("Layer 1", 0), ("Layer 2", 1), ("Group 1", 0)]));

        // A group takes its contents along.
        doc.select_layer(2);
        doc.move_layer(0, 0);
        assert_eq!(names(&doc), list(&[("Layer 2", 1), ("Group 1", 0), ("Layer 1", 0)]));
        doc.ungroup();
        assert_eq!(names(&doc), list(&[("Layer 2", 0), ("Layer 1", 0)]));
        doc.undo();
        doc.remove_layer();
        assert_eq!(names(&doc), list(&[("Layer 1", 0)]));
    }

    #[test]
    fn grouped_blend_modes_stay_in_the_group() {
        let mut doc = Document::new(1, 1);
        doc.stamp(0, 0, 1, RED);
        doc.add_layer();
        doc.stamp(0, 0, 1, BLUE);
        doc.set_layer_blend(1, BlendMode::Addition);
        let both = Some([255, 0, 255, 255]);
        assert_eq!(doc.sprite().color_at(0, 0, 0), both);
        // A plain group changes nothing until it blends as a whole.
        doc.group_layer();
        assert_eq!(doc.sprite().color_at(0, 0, 0), both);
        doc.set_layer_blend(2, BlendMode::Multiply);
        assert_eq!(doc.sprite().color_at(0, 0, 0), Some([0, 0, 0, 255]));
    }

    #[test]
    fn drawing_on_a_tilemap_makes_and_changes_tiles() {
        let mut doc = Document::new(8, 6);
        doc.add_tilemap(None, 4, 4);
        doc.stamp(1, 1, 1, RED);
        doc.commit();
        let tiles = |doc: &Document| doc.sprite().tilesets()[0].tiles().len();
        assert_eq!(tiles(&doc), 2);
        assert_eq!((doc.active_cel().width(), doc.active_cel().height()), (2, 2));

        // Placed again, flipped, it follows changes to the tile.
        doc.set_tile_mode(true);
        let flipped = Tile {
            index: 1,
            flip_x: true,
            ..Tile::EMPTY
        };
        doc.stamp(1, 0, 1, flipped.to_pixel());
        doc.set_tile_mode(false);
        assert_eq!(doc.sprite().color_at(0, 6, 1), Some(RED));
        doc.stamp(7, 3, 1, BLUE);
        assert_eq!(doc.sprite().color_at(0, 0, 3), Some(BLUE));
        assert_eq!(tiles(&doc), 2);
        doc.undo();
        assert_eq!(doc.sprite().color_at(0, 0, 3), Some(TRANSPARENT));

        // Equal new tiles become one. The bottom cells are cut off by the edge.
        doc.add_tilemap(None, 4, 4);
        doc.flood_fill(0, 0, BLUE);
        doc.commit();
        let new = &doc.sprite().tilesets()[1];
        assert_eq!(new.tiles().len(), 3);
        assert_eq!(doc.sprite().color_at(0, 7, 5), Some(BLUE));
        doc.undo();
        assert_eq!(doc.sprite().tilesets()[1].tiles().len(), 1);
        doc.redo();
        doc.remove_tiles(1, &[1]);
        assert_eq!(doc.sprite().color_at(0, 0, 5), Some(BLUE));
        assert!(doc.sprite().color_at(0, 0, 0) != Some(BLUE));
        doc.remove_layer();
        assert_eq!(doc.sprite().tilesets().len(), 1);
    }

    #[test]
    fn indexed_colors_follow_the_palette() {
        let mut doc = Document::new(4, 1);
        let odd = [1, 2, 3, 99];
        doc.stamp(0, 0, 1, RED);
        doc.stamp(1, 0, 1, odd);
        let before = doc.sprite().flatten(0);
        doc.convert_to_indexed();
        assert_eq!(doc.sprite().flatten(0), before);
        let index = doc.sprite().index_at(0, 0, 0, 0).unwrap();
        assert_eq!(doc.sprite().palette()[index], RED);

        doc.set_palette_color(index, BLUE);
        assert_eq!(doc.sprite().color_at(0, 0, 0), Some(BLUE));
        let near = doc.sprite().pixel_for([0, 0, 250, 255], None);
        doc.stamp(2, 0, 1, near);
        assert_eq!(doc.sprite().color_at(0, 2, 0), Some(BLUE));

        doc.remove_palette_color(1);
        assert_eq!(doc.sprite().color_at(0, 0, 0), Some(BLUE));
        assert_eq!(doc.sprite().color_at(0, 1, 0), Some(odd));
        doc.remove_palette_color(index - 1);
        assert!(doc.sprite().color_at(0, 0, 0) != Some(BLUE));
        assert!(!doc.can_remove_palette_color(0));
        let shown = doc.sprite().flatten(0);
        doc.convert_to_rgb();
        assert_eq!(doc.sprite().flatten(0), shown);
    }

    #[test]
    fn converting_many_colors_stays_within_256() {
        for count in [200, 255, 256, 400] {
            let mut doc = Document::new(count, 1);
            for x in 0..count as i32 {
                doc.stamp(x, 0, 1, [x as u8, (x / 256) as u8, 7, 255]);
            }
            let before = doc.sprite().flatten(0);
            doc.convert_to_indexed();
            assert!(doc.sprite().palette().len() <= MAX_INDEXED);
            assert_eq!(doc.sprite().flatten(0) == before, count <= 255, "{count}");
            assert!(doc.sprite().flatten(0).pixels().iter().all(|p| p[3] == 255));
        }
    }

    #[test]
    fn tags_and_slices_follow_their_frames() {
        let mut doc = Document::new(8, 8);
        doc.add_frame(true);
        doc.add_tag(doc.suggest_tag());
        doc.add_frame(true);
        let range = |doc: &Document| doc.sprite().tags().first().map(|t| (t.from, t.to));
        assert_eq!(range(&doc), Some((1, 2)));

        let slice = doc.add_slice(Bounds::around((1, 1), (3, 3)));
        doc.add_slice_key(slice);
        let mut key = *doc.sprite().slices()[slice].key(2).unwrap();
        key.bounds.x = 5;
        doc.set_slice_key(slice, key);
        let x = |doc: &Document, frame| doc.sprite().slices()[0].key(frame).unwrap().bounds.x;
        assert_eq!([x(&doc, 0), x(&doc, 1), x(&doc, 2)], [1, 1, 5]);

        doc.select_frame(1);
        doc.remove_frame();
        assert_eq!(range(&doc), Some((1, 1)));
        assert_eq!([x(&doc, 0), x(&doc, 1)], [1, 5]);
        doc.remove_frame();
        assert_eq!(range(&doc), None);
        assert_eq!(x(&doc, 0), 1);
    }

    /// What has to be true of any sprite, whatever was done to it.
    fn check(sprite: &Sprite) {
        assert_eq!(sprite.layers.last().unwrap().level, 0);
        for pair in sprite.layers.windows(2) {
            let highest = pair[1].level + u16::from(pair[1].is_group());
            assert!(pair[0].level <= highest);
        }
        for layer in &sprite.layers {
            assert_eq!(layer.cels.frame_count(), sprite.frames.len());
            for cel in layer.cels.iter() {
                let painted = cel.sheets().flatten().filter(|p| p[3] != 0).count();
                assert_eq!(cel.painted_anywhere(), painted);
                assert_eq!(cel.is_blank(), painted == 0);
                if let Some(tileset) = layer.tileset() {
                    let tiles = sprite.tilesets[tileset].tiles.len();
                    let used = cel.sheets().flatten().map(|p| Tile::from_pixel(*p).index);
                    assert!(used.map(usize::from).max().unwrap() < tiles);
                }
            }
        }
        if sprite.is_gray() {
            let mut pixels = sprite.pictures().chain(sprite.references()).flat_map(|image| image.sheets().flatten());
            assert!(pixels.all(|pixel| pixel[0] == pixel[1] && pixel[1] == pixel[2]));
        }
        if let Some(index) = sprite.properties().transparent {
            let hidden = crate::color_mode::index_pixel(index);
            let images = sprite.images_with_holes();
            assert!(images.iter().all(|image| image.sheets().flatten().all(|pixel| *pixel != hidden)));
        }
        for tag in &sprite.tags {
            assert!(tag.from <= tag.to && tag.to < sprite.frames.len());
        }
        for slice in &sprite.slices {
            assert!(slice.keys.is_sorted_by(|a, b| a.frame < b.frame));
            assert!(slice.keys.last().unwrap().frame < sprite.frames.len());
        }
        assert!((0..sprite.tilesets.len()).all(|i| sprite.tilesets[i].tiles[0].is_blank()));
        for set in &sprite.tilesets {
            assert!(set.notes.iter().all(|(tile, data)| *tile < set.tiles.len() && !data.is_empty()));
            assert!(set.shelf.iter().all(|(_, tile)| tile.index != 0 && usize::from(tile.index) < set.tiles.len()));
        }

        let loaded = crate::decode_aseprite(&crate::encode_aseprite(sprite)).unwrap();
        assert!(loaded.unsupported.is_empty(), "{:?}", loaded.unsupported);
        // Files do not have what the palette was before.
        let mut saved = Sprite { former_colors: None, ..sprite.clone() };
        saved.other_palettes_mut().for_each(|other| other.former = None);
        assert_eq!(loaded.sprite, saved);
    }

    /// Random edits, then all the way back and forth again.
    #[test]
    fn history_replays_exactly() {
        let mut seed = 7_u32;
        let mut random = |limit: usize| {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (seed >> 16) as usize % limit
        };
        let mut doc = Document::new(6, 5);
        let mut states = vec![doc.sprite().clone()];
        for step in 0..1500 {
            // In phases, so that the usual way gets its share.
            let on = |bit: u32| (step / 40) >> bit & 1 == 1;
            doc.set_symmetry(Symmetry {
                left_right: on(0),
                top_bottom: on(1),
                rising: on(2) && on(3),
                falling: on(4) && on(3),
                center: on(1).then_some((7, 4)),
            });
            doc.set_tiled(Tiled { x: on(1) && on(2), y: on(3) });
            doc.set_brush([Brush::Square, Brush::Round, Brush::Line][random(3)]);
            doc.set_brush_angle(random(180) as i32 - 90);
            doc.set_tileset_mode(TilesetMode::ALL[random(4)]);
            let depth = doc.current_step();
            let layer = random(doc.sprite().layers.len());
            let frame = random(doc.sprite().frames.len());
            if random(3) == 0 {
                let active = (doc.state.layer, doc.state.frame);
                let other = if random(2) == 0 { active } else { (layer, frame) };
                doc.set_chosen_cels(CelRange::between(active, other));
            }
            if random(9) == 0 {
                doc.set_opaque(Opaque { layers: random(2) == 0, background: random(2) == 0 });
                doc.cover_again();
                if doc.current_step() > depth {
                    states.push(doc.sprite().clone());
                    continue;
                }
            }
            match random(73) {
                72 => {
                    let place = random(doc.sprite().palette().len());
                    doc.set_color_name(place, ["", "Skin", "Sky"][random(3)]);
                }
                71 if random(4) == 0 => doc.free_background(),
                71 => doc.make_background(layer),
                70 => {
                    // The entry that means transparent, as a color.
                    let (active, transparent) = (doc.active_layer(), doc.sprite().properties().transparent);
                    if let Some(index) = transparent.filter(|_| doc.sprite().has_background()) {
                        doc.select_layer(0);
                        doc.set_tile_mode(false);
                        let color = doc.sprite().resolve(crate::color_mode::index_pixel(index));
                        let pixel = doc.pixel_for(color, Some(index.into()));
                        assert_eq!(pixel, [index, 0, 0, 255]);
                        doc.line((random(6) as i32, 0), (random(6) as i32, 4), 2, pixel);
                        doc.commit();
                        doc.select_layer(active);
                    }
                }
                69 => doc.convert_to_gray(crate::ToGray::ALL[random(3)]),
                67 | 68 => {
                    let count = doc.sprite().frames.len();
                    let frames: Vec<_> = (frame..count).take(1 + random(3)).collect();
                    if random(4) == 0 { doc.join_palette(&frames) } else { doc.separate_palette(&frames) }
                }
                // More of them would only take longer.
                6 | 7 | 48..=52 if doc.sprite().frames.len() > 16 => doc.remove_frame(),
                0 => doc.add_layer(),
                48..=52 => {
                    let mut cel = || {
                        let sprite = doc.sprite();
                        (random(sprite.layers.len()), random(sprite.frames.len()))
                    };
                    let range = CelRange::between(cel(), cel());
                    match random(11) {
                        7 | 8 => {
                            let (layers, frames) = (range.layers(), range.frames());
                            let to = (random(layers.end() + 2), random(frames.end() + 2));
                            let to = range.moved_to(to.0, to.1);
                            doc.move_cels(&range, &to, random(2) == 0).unwrap();
                        }
                        9 => doc.shift_cel_order(&range, random(7) as i16 - 3),
                        10 => doc.reset_cel_order(&range),
                        0 => doc.unlink_cels(&range),
                        1 => doc.set_cel_opacity(&range, random(256) as u8),
                        2 => doc.toggle_layer_continuous(layer),
                        3 => doc.clear_cels(&range),
                        4 => _ = doc.duplicate_cels(&range, random(2) == 0),
                        _ => doc.link_cels(&range),
                    }
                }
                57 => {
                    let (model, adds) = (crate::HueModel::Hsv, random(2) == 0);
                    let hue = random(360) as i32 - 180;
                    let effect = match random(4) {
                        0 => crate::Effect::Outline {
                            color: [random(256) as u8, 90, 7, 255],
                            background: TRANSPARENT,
                            inside: random(2) == 0,
                            directions: std::array::from_fn(|_| random(2) == 0),
                        },
                        1 => {
                            let made = crate::Matrix::ready_made();
                            crate::Effect::Matrix(made[random(made.len())].matrix.clone())
                        }
                        2 => crate::Effect::Despeckle { width: 1 + random(4) as u8, height: 3 },
                        _ => crate::Effect::HueSaturation { model, adds, hue, saturation: 30, lightness: -9, alpha: -20 },
                    };
                    let cels = (random(2) == 0).then(|| CelRange::between((layer, frame), (layer, 0)));
                    let channels = [true, true, true, random(4) == 0];
                    let palette = random(2) == 0;
                    let adjustment = crate::Adjustment { effect, channels, cels, palette, tiled: doc.tiled() };
                    doc.preview(&adjustment);
                    doc.adjust(&adjustment);
                }
                58 => {
                    let others = [layer, random(8) % doc.sprite().layers.len()];
                    doc.group_layers(&others);
                }
                59 => {
                    let others = [layer, random(8) % doc.sprite().layers.len()];
                    if doc.sprite().layers.len() < 12 {
                        doc.duplicate_layers(&others);
                    }
                }
                60 => {
                    let others = [layer, random(8) % doc.sprite().layers.len()];
                    let moved = doc.move_layers(&others, random(8), random(3) as u16);
                    assert_eq!(doc.sprite().outermost(&moved), moved);
                }
                61 => {
                    let others = [layer, random(8) % doc.sprite().layers.len()];
                    doc.merge_layers(if random(2) == 0 { &others } else { &others[..1] });
                }
                62 if random(4) == 0 => {
                    let picture = doc.sprite().flatten(frame);
                    let visible_only = random(2) == 0;
                    let possible = doc.can_flatten(visible_only);
                    doc.flatten_layers(visible_only);
                    if !doc.sprite().is_indexed() {
                        assert_eq!(doc.sprite().flatten(frame), picture);
                    }
                    assert!(!possible || !doc.can_flatten(visible_only));
                }
                63 => {
                    let frames = CelRange::between((0, frame), (0, 0));
                    doc.layer_from_selection(&[layer], &frames, random(2) == 0);
                }
                64 => doc.solo_layers(&[layer]),
                54 => {
                    if let Some(shift) = doc.grab(&CelRange::between((layer, frame), (layer, frame))) {
                        doc.shift(&shift, (random(9) as i32 - 4, random(9) as i32 - 4));
                    }
                }
                55 => {
                    let mut by = || random(3) as i32 - 1;
                    let bounds = Bounds { x: by(), y: by(), width: 6, height: 5 };
                    if random(4) == 0 {
                        doc.cut_canvas(bounds).unwrap();
                    } else {
                        doc.set_canvas(bounds).unwrap();
                    }
                }
                56 => doc.transform_sprite([Transform::FlipX, Transform::HalfTurn][random(2)]).unwrap(),
                1 => doc.remove_layer(),
                2 => doc.move_layer(layer, random(4) as u16),
                3 => doc.toggle_layer_visible(layer),
                4 => doc.toggle_layer_locked(layer),
                5 => doc.set_layer_opacity(layer, random(256) as u8),
                6 => doc.add_frame(true),
                7 => doc.add_frame(false),
                8 => doc.remove_frame(),
                9 => doc.move_frame(frame),
                10 => doc.set_frame_duration(frame, random(500) as u16),
                11 => doc.rename_layer(layer, &random(99).to_string()),
                12 | 13 => {
                    let pixel = doc.sprite().pixel_for(BLUE, None);
                    let options = FillOptions {
                        tolerance: random(3) as u8 * 60,
                        connected: random(2) == 0,
                        corners: random(2) == 0,
                        all_layers: random(3) == 0,
                        stop_at_grid: random(2) == 0,
                    };
                    if !doc.places_tiles() && random(3) == 0 {
                        let from = (random(6) as i32, random(5) as i32);
                        let gradient = crate::Gradient {
                            kind: crate::GradientKind::Radial,
                            dither: Some(2),
                            pixels: [pixel, crate::TRANSPARENT],
                        };
                        if let Some(area) = doc.gradient_area(from, &options) {
                            doc.draw_gradient(&area, (random(9) as i32, 2), &gradient);
                        }
                    }
                    if !doc.places_tiles() {
                        let at = (random(6) as i32, random(5) as i32);
                        doc.fill_similar(at, pixel, &options);
                    }
                }
                14 | 15 => doc.group_layer(),
                16 => doc.ungroup(),
                17 => {
                    let flips = TileFlips { x: random(2) == 0, y: random(3) == 0, diagonal: random(2) == 0 };
                    let (tile_width, tile_height) = (1 + random(4) as u32, 1 + random(4) as u32);
                    doc.add_tilemap_with(None, NewTileset { tile_width, tile_height, flips });
                }
                18 => doc.add_tilemap(Some(0), 2, 2),
                66 if !doc.sprite().slices.is_empty() => {
                    let slice = random(doc.sprite().slices.len());
                    if let Some(mut grab) = doc.grab_slices(&[slice, 0], &[layer, 0]) {
                        for _ in 0..2 {
                            doc.move_slices(&mut grab, (random(9) as i32 - 4, random(9) as i32 - 4));
                        }
                    }
                }
                65 if !doc.sprite().tilesets.is_empty() => {
                    let tileset = random(doc.sprite().tilesets.len());
                    if random(2) == 0 {
                        doc.duplicate_tileset(tileset, Some(doc.active_layer()));
                    } else {
                        doc.remove_tileset(tileset).unwrap();
                    }
                }
                19 => doc.set_layer_blend(layer, BlendMode::ALL[random(19)]),
                20 => {
                    if let Some(tileset) = doc.active_tileset() {
                        let which = [random(5), random(9)];
                        match random(5) {
                            4 => {
                                let mut shelf = doc.sprite().tilesets[tileset].shelf.clone();
                                let swap_axes = random(2) == 0;
                                shelf.set((random(4) as i32, random(4) as i32), Tile { index: random(6) as u16, swap_axes, ..Tile::EMPTY });
                                doc.set_shelf(tileset, shelf);
                            }
                            3 => {
                                let data = UserData { text: random(99).to_string(), ..UserData::default() };
                                doc.change_tile_user_data(tileset, &which, &UserData::default(), &data);
                            }
                            0 => _ = doc.remove_tiles(tileset, &which),
                            1 => _ = doc.move_tiles(tileset, &which, random(9)),
                            _ => {
                                if let Some((clip, copied)) = doc.copy_tiles(tileset, &which) {
                                    doc.paste_tiles(tileset, &clip, Some(&copied), random(9));
                                }
                            }
                        }
                    }
                }
                21 if random(3) == 0 => doc.convert_to_indexed(),
                21 if random(2) == 0 => doc.convert_to_rgb(),
                22 => doc.set_palette_color(random(40), [random(256) as u8, 9, 9, 255]),
                23 => _ = doc.add_palette_color([random(256) as u8, 1, 1, 200]),
                24 => doc.remove_palette_color(random(40)),
                25 => {
                    let tag = doc.suggest_tag();
                    let to = tag.to + random(3);
                    doc.add_tag(Tag { to, ..tag });
                }
                26 if !doc.sprite().tags.is_empty() => doc.remove_tag(0),
                27 => _ = doc.add_slice(Bounds::around((frame as i32, 0), (3, 4))),
                28 if !doc.sprite().slices.is_empty() => doc.add_slice_key(0),
                29 if !doc.sprite().slices.is_empty() => {
                    if let Some(key) = doc.sprite().slices[0].key(doc.state.frame).copied() {
                        let pivot = (random(2) == 0).then_some((1, 2));
                        doc.set_slice_key(0, SliceKey { pivot, ..key });
                    }
                }
                30 if !doc.sprite().slices.is_empty() => doc.remove_slice(0),
                31..=33 => {
                    let mut corner = || (random(8) as i32 - 1, random(7) as i32 - 1);
                    let new = doc.rectangle(corner(), corner());
                    doc.select(new);
                }
                34 => doc.select(None),
                35 => doc.select(doc.similar((random(6) as i32, random(5) as i32), 9, false)),
                36 if random(2) == 0 => {
                    if let Some(now) = doc.placement() {
                        let handle = (random(3) as i8 - 1, random(3) as i8 - 1);
                        let by = (random(7) as f64 - 3.0, random(5) as f64 - 2.0);
                        let to = now.pulled(handle, by, (0.0, 0.5), random(2) == 0);
                        let mut to = to.turned(now.center, random(9) as f64 * 0.4);
                        if random(3) == 0 {
                            let sides = [(0, 1), (0, -1), (1, 0), (-1, 0)];
                            to = to.skewed(sides[random(4)], by, (0.2, -0.5));
                        }
                        if random(3) == 0 {
                            to = to.distorted(handle, by, random(2) == 0).warped(handle, by);
                        }
                        doc.set_placement(to, [Scaling::Nearest, Scaling::RotSprite][random(2)]);
                    }
                }
                36 | 37 => doc.move_selected((random(8) as i32 - 2, random(7) as i32 - 2)),
                38 if random(2) == 0 => doc.nudge_edges((random(5) as i32 - 2, 1)),
                38 => doc.clear(),
                40 => doc.invert_selection(),
                46 | 47 => {
                    let pixel = if doc.places_tiles() {
                        TRANSPARENT
                    } else {
                        doc.sprite().pixel_for([9, 0, random(256) as u8, 255], None)
                    };
                    let mut from = (3, 3);
                    for _ in 0..12 {
                        let to = (random(6) as i32, random(5) as i32);
                        doc.pixel_perfect(from, to, 1, pixel);
                        from = to;
                    }
                }
                43..=45 => {
                    let pixel = if doc.places_tiles() {
                        TRANSPARENT
                    } else {
                        doc.sprite().pixel_for([9, random(256) as u8, 0, 255], None)
                    };
                    let all = [Shape::Line, Shape::Rectangle, Shape::Ellipse];
                    let shape = all[random(3)];
                    let filled = random(2) == 0;
                    let before = doc.sprite().clone();
                    for _ in 0..3 {
                        doc.cancel_stroke();
                        assert_eq!(doc.sprite(), &before);
                        let mut corner = || (random(10) as i32 - 2, random(9) as i32 - 2);
                        let mut figure = Figure::new(shape, corner(), corner());
                        if random(2) == 0 {
                            (figure.radius, figure.angle) = (random(4) as i32, random(180) as f64);
                        }
                        doc.draw_figure(&figure, 2, filled, pixel);
                    }
                }
                41 | 42 => {
                    let all = [
                        Transform::FlipX,
                        Transform::FlipY,
                        Transform::HalfTurn,
                        Transform::Clockwise,
                        Transform::Counterclockwise,
                    ];
                    doc.transform(all[random(5)]);
                }
                39 => {
                    if let Some(clip) = doc.copy() {
                        doc.select_layer(layer);
                        doc.select_frame(frame);
                        doc.paste(&clip, Bounds::around((random(6) as i32, 0), (5, 4)));
                    }
                }
                _ => {
                    doc.select_layer(layer);
                    doc.select_frame(frame);
                    let to = (random(6) as i32, random(5) as i32);
                    doc.set_tile_mode(random(2) == 0);
                    let tileset = doc.active_tileset().filter(|_| doc.tile_mode);
                    let pixel = if let Some(tileset) = tileset {
                        let index = random(doc.sprite().tilesets[tileset].tiles.len()) as u16;
                        let flip_x = random(2) == 0;
                        let swap_axes = random(2) == 0;
                        let tile = Tile {
                            index,
                            flip_x,
                            swap_axes,
                            ..Tile::EMPTY
                        };
                        tile.to_pixel()
                    } else {
                        doc.sprite().pixel_for([random(256) as u8, 0, 0, 255], None)
                    };
                    doc.line((random(6) as i32, 0), to, 1, pixel);
                }
            }
            doc.commit();
            assert!(doc.current_step() <= depth + 1);
            assert!(!doc.can_redo() && doc.step_count() == doc.current_step());
            if doc.current_step() > depth {
                states.push(doc.sprite().clone());
            }
            check(doc.sprite());
        }
        assert!(states.len() > 300);
        for state in states.iter().rev().skip(1) {
            doc.undo();
            assert_eq!(doc.sprite(), state);
        }
        assert!(!doc.can_undo() && !doc.is_modified());
        for state in &states[1..] {
            doc.redo();
            assert_eq!(doc.sprite(), state);
        }
        assert!(!doc.can_redo());
    }
}
