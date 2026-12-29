//! Selecting by color, and moving, copying and pasting what is selected.
//!
//! While tiles are being placed, all of this works on whole cells of the
//! tilemap. "Cells" are pixels otherwise.

use std::{collections::HashMap, sync::Arc};

use crate::{
    BlendMode, Bounds, Color, ColorMode, Document, Image, Pixel, Selection, Sprite, TRANSPARENT, Tile,
    Transform, blend::blend, document::Merge, document::State, placement::Placed,
};

/// Pixels that were lifted or pasted, and the picture without them. They lie
/// where the selection is.
pub(crate) struct Floating {
    layer: usize,
    frame: usize,
    /// Whether it consists of tiles.
    tiles: bool,
    /// Transparent where nothing is selected.
    pub(crate) content: Image,
    /// Where it comes from, if it was scaled or turned.
    pub(crate) placed: Option<Placed>,
    /// What is below.
    cel: Arc<Image>,
    /// The tiles of a tilemap whose pixels are being changed.
    tileset: Vec<Arc<Image>>,
}

/// Colours as pixels for a sprite. If they had entries in a palette, those are
/// `indexed`.
pub(crate) fn fit(colors: &Image, indexed: Option<&Image>, sprite: &Sprite) -> Image {
    if !sprite.is_indexed() {
        return colors.clone();
    }
    // Finding the closest colour takes long.
    let mut known: HashMap<(Color, Option<usize>), Pixel> = HashMap::new();
    let pixels = colors.pixels().iter().enumerate().map(|(i, color)| {
        let index = indexed.map(|image| image.pixels()[i]);
        let index = index.filter(|p| p[3] != 0).map(|p| usize::from(p[0]));
        *known
            .entry((*color, index))
            .or_insert_with(|| sprite.pixel_for(*color, index))
    });
    Image::from_pixels(colors.width(), colors.height(), pixels.collect())
}

impl Floating {
    /// Other content above the same picture.
    pub(crate) fn with(&self, content: Image, placed: Option<Placed>) -> Self {
        Self {
            content,
            placed,
            cel: Arc::clone(&self.cel),
            tileset: self.tileset.clone(),
            ..*self
        }
    }
}

/// Something that was copied.
pub struct Clip {
    /// The copied pixels, where they were.
    pub(crate) selection: Selection,
    /// As large as the bounds of the selection.
    pub(crate) colors: Image,
    /// The palette entries, from an indexed sprite.
    pub(crate) indexed: Option<Image>,
    pub(crate) tiles: Option<TileClip>,
    /// The palette of the sprite that it is from, and how that uses it.
    pub(crate) origin: Option<(Arc<[Color]>, ColorMode)>,
    /// Whether to paste it where it was.
    pub(crate) placed: bool,
}

pub(crate) struct TileClip {
    cells: Selection,
    /// As large as the bounds of the cells.
    content: Image,
    tile_size: (i32, i32),
    /// What each tile looked like.
    looks: HashMap<u16, Image>,
}

impl Clip {
    /// Something from outside, that has no place in the sprite.
    pub fn from_image(colors: Image) -> Self {
        let size = (colors.width() as i32 - 1, colors.height() as i32 - 1);
        let bounds = Bounds::around((0, 0), size);
        Self {
            // Images are never empty.
            selection: Selection::rect(bounds).expect("a rectangle"),
            colors,
            indexed: None,
            tiles: None,
            origin: None,
            placed: false,
        }
    }

    pub fn image(&self) -> &Image {
        &self.colors
    }

    /// The colours as pixels for a sprite, which may have another palette.
    fn pixels_for(&self, sprite: &Sprite) -> Image {
        fit(&self.colors, self.indexed.as_ref(), sprite)
    }

    /// Where to paste it, so that it can be seen.
    fn position(&self, view: Bounds) -> (i32, i32) {
        let bounds = self.selection.bounds();
        if self.placed && !bounds.intersection(view).is_empty() {
            return (bounds.x, bounds.y);
        }
        (
            view.x + ((view.width - bounds.width) / 2).max(0),
            view.y + ((view.height - bounds.height) / 2).max(0),
        )
    }
}

impl TileClip {
    /// Whether a tileset has all the tiles, looking the same.
    pub(crate) fn fits(&self, sprite: &Sprite, tileset: usize) -> bool {
        let set = &sprite.tilesets()[tileset];
        (set.tile_width() as i32, set.tile_height() as i32) == self.tile_size
            && self.looks.iter().all(|(index, look)| {
                let index = usize::from(*index);
                index < set.tiles().len() && sprite.tile_image(tileset, index) == *look
            })
    }
}

impl State {
    /// Puts back what is below, without the floating pixels.
    fn remove_floating(&mut self, floating: &Floating) {
        let layer = &mut self.sprite.layers[self.layer];
        layer.cels[self.frame] = Arc::clone(&floating.cel);
        if let Some(tileset) = layer.tileset().filter(|_| !floating.tiles) {
            self.sprite.tilesets[tileset].tiles.clone_from(&floating.tileset);
        }
    }

    /// Shows the floating pixels with their corner at a cell.
    fn place(&mut self, floating: Arc<Floating>, (left, top): (i32, i32)) {
        self.remove_floating(&floating);
        let mixes = !floating.tiles && !self.sprite.is_indexed();
        let width = floating.content.width() as usize;
        for (i, pixel) in floating.content.pixels().iter().enumerate() {
            let mut pixel = *pixel;
            if pixel[3] == 0 {
                continue;
            }
            let (x, y) = (left + (i % width) as i32, top + (i / width) as i32);
            if mixes && pixel[3] != 255 {
                let under = self.read(false, x, y).unwrap_or(TRANSPARENT);
                pixel = blend(under, pixel, 255, BlendMode::Normal);
            }
            self.put(floating.tiles, x, y, pixel);
        }
        self.floating = Some(floating);
    }
}

pub(crate) fn close(a: Color, b: Color, tolerance: u8) -> bool {
    (a[3] == 0 && b[3] == 0) || a.iter().zip(b).all(|(a, b)| a.abs_diff(b) <= tolerance)
}

/// What the paint bucket replaces.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FillOptions {
    /// How much each channel may differ.
    pub tolerance: u8,
    /// Whether to leave out what cannot be reached.
    pub connected: bool,
    /// Whether pixels that only touch at a corner are connected.
    pub corners: bool,
    /// Whether to go by what is visible, rather than by the active layer.
    pub all_layers: bool,
    /// Whether to stay in the cell of the grid. Only for pixels, not for tiles.
    pub stop_at_grid: bool,
}

impl Default for FillOptions {
    fn default() -> Self {
        Self {
            tolerance: 0,
            connected: true,
            corners: false,
            all_layers: false,
            stop_at_grid: false,
        }
    }
}

impl Document {
    /// Size of a cell, in pixels.
    pub fn cell_size(&self) -> (i32, i32) {
        match self.active_tileset().filter(|_| self.places_tiles()) {
            Some(index) => {
                let tileset = &self.sprite().tilesets()[index];
                (tileset.tile_width() as i32, tileset.tile_height() as i32)
            }
            None => (1, 1),
        }
    }

    /// All cells of the sprite.
    pub(crate) fn grid(&self) -> Bounds {
        let (width, height) = self.cell_size();
        Bounds {
            x: 0,
            y: 0,
            width: (self.sprite().width() as i32 + width - 1) / width,
            height: (self.sprite().height() as i32 + height - 1) / height,
        }
    }

    /// Whether a cell may be drawn on. The middle of a tile decides.
    pub(crate) fn is_selected(&self, x: i32, y: i32) -> bool {
        let Some(selection) = self.selection() else {
            return true;
        };
        // The last tiles may reach past the sprite.
        let middle = |cell: i32, size: i32, limit: u32| {
            let (start, limit) = (cell * size, limit as i32);
            let middle = start + size / 2;
            if start < limit { middle.min(limit - 1) } else { middle }
        };
        let (width, height) = self.cell_size();
        selection.contains(
            middle(x, width, self.sprite().width()),
            middle(y, height, self.sprite().height()),
        )
    }

    /// The selection in cells.
    pub(crate) fn selected_cells(&self) -> Option<Selection> {
        let selection = self.selection()?;
        let size = self.cell_size();
        if size == (1, 1) {
            return Some(Selection::clone(selection));
        }
        let Bounds {
            x,
            y,
            width,
            height,
        } = selection.bounds();
        let cell = |x: i32, y: i32| (x.div_euclid(size.0), y.div_euclid(size.1));
        let bounds = Bounds::around(cell(x, y), cell(x + width - 1, y + height - 1));
        Selection::from_fn(bounds, |x, y| self.is_selected(x, y))
    }

    /// The rectangle between two cells, as far as it is inside the sprite.
    pub fn rectangle(&self, from: (i32, i32), to: (i32, i32)) -> Option<Selection> {
        let cells = Bounds::around(from, to).intersection(self.grid());
        Some(Selection::rect(cells)?.scaled(self.cell_size()))
    }

    pub fn select_all(&mut self) {
        let grid = self.grid();
        let all = self.rectangle((0, 0), (grid.width - 1, grid.height - 1));
        self.select(all);
        self.commit();
    }

    /// Selects what is not selected, and the other way around.
    pub fn invert_selection(&mut self) {
        let (grid, cells) = (self.grid(), self.selected_cells());
        let rest = Selection::from_fn(grid, |x, y| {
            !cells.as_ref().is_some_and(|cells| cells.contains(x, y))
        });
        self.select(rest.map(|rest| rest.scaled(self.cell_size())));
        self.commit();
    }

    /// The cells on the active layer that look like the one at a position, with
    /// up to `tolerance` difference in each channel. `connected` leaves out
    /// those that cannot be reached from there.
    pub fn similar(&self, at: (i32, i32), tolerance: u8, connected: bool) -> Option<Selection> {
        let options = FillOptions {
            tolerance,
            connected,
            ..FillOptions::default()
        };
        let sprite = self.sprite();
        let look = |pixel| if self.places_tiles() { pixel } else { sprite.resolve(pixel) };
        let at = self.wrap(at);
        let cells = self.matching(at, &options, |x, y| self.read(x, y).map(look))?;
        Some(cells.scaled(self.cell_size()))
    }

    /// The cells that filling replaces. The selection keeps it in.
    pub(crate) fn cells_to_fill(&self, at: (i32, i32), options: &FillOptions) -> Option<Selection> {
        let limit = options.stop_at_grid && !self.places_tiles();
        let limit = limit.then(|| self.layer_grid().cell_bounds(at));
        let selected = |x, y| self.is_selected(x, y) && limit.is_none_or(|cell| cell.contains(x, y));
        if options.all_layers && !self.places_tiles() {
            let image = self.sprite().flatten(self.active_frame());
            let look = |x, y| image.get(x, y).filter(|_| selected(x, y));
            return self.matching(at, options, look);
        }
        // Entries of a palette can look the same without being the same.
        let exact = self.places_tiles() || options.tolerance == 0;
        self.matching(at, options, |x, y| {
            let pixel = self.read(x, y).filter(|_| selected(x, y))?;
            Some(if exact { pixel } else { self.sprite().resolve(pixel) })
        })
    }

    /// The cells for which `look` has much the same to say as for the one at a
    /// position.
    fn matching(
        &self,
        at: (i32, i32),
        options: &FillOptions,
        look: impl Fn(i32, i32) -> Option<Pixel>,
    ) -> Option<Selection> {
        if !self.sprite().layers()[self.active_layer()].is_artwork() {
            return None;
        }
        let target = look(at.0, at.1)?;
        let tolerance = if self.places_tiles() { 0 } else { options.tolerance };
        let matches = |x, y| look(x, y).is_some_and(|other| close(target, other, tolerance));
        let grid = self.grid();
        if !options.connected {
            return Selection::from_fn(grid, matches);
        }
        let index = |x: i32, y: i32| (y * grid.width + x) as usize;
        let mut found = vec![false; index(0, grid.height)];
        let mut stack = vec![at];
        while let Some(at) = stack.pop() {
            let (x, y) = self.wrap(at);
            if grid.contains(x, y) && !found[index(x, y)] && matches(x, y) {
                found[index(x, y)] = true;
                stack.extend([(x + 1, y), (x - 1, y), (x, y + 1), (x, y - 1)]);
                if options.corners {
                    stack.extend([(x + 1, y + 1), (x - 1, y + 1), (x + 1, y - 1), (x - 1, y - 1)]);
                }
            }
        }
        Selection::from_fn(grid, |x, y| found[index(x, y)])
    }

    /// Whether there is anything to copy or clear.
    pub fn has_artwork(&self) -> bool {
        let painted = |x, y| self.read(x, y).is_some_and(|pixel| pixel[3] != 0);
        if !self.sprite().layers()[self.active_layer()].is_artwork() {
            return false;
        }
        match self.selected_cells() {
            Some(cells) => cells.pixels().any(|(x, y)| painted(x, y)),
            None => !self.active_cel().is_blank(),
        }
    }

    /// The smallest rectangle of cells around everything on the active layer.
    fn painted_cells(&self) -> Option<Selection> {
        let painted = |x, y| self.read(x, y).is_some_and(|pixel| pixel[3] != 0);
        Selection::rect(Selection::from_fn(self.grid(), painted)?.bounds())
    }

    /// The floating pixels, if nothing has happened to them since.
    pub(crate) fn floating(&self) -> Option<Arc<Floating>> {
        let floating = self.state.floating.as_ref().filter(|floating| {
            (floating.layer, floating.frame) == (self.active_layer(), self.active_frame())
                && floating.tiles == self.places_tiles()
        });
        floating.cloned()
    }

    /// Makes `content` float above the active cel of `state`.
    pub(crate) fn float_above(&self, state: &State, content: Image) -> Arc<Floating> {
        let tileset = self.active_tileset().filter(|_| !self.places_tiles());
        Arc::new(Floating {
            layer: state.layer,
            frame: state.frame,
            tiles: self.places_tiles(),
            content,
            placed: None,
            cel: Arc::clone(&state.sprite.layers[state.layer].cels[state.frame]),
            tileset: tileset.map_or_else(Vec::new, |i| state.sprite.tilesets[i].tiles.clone()),
        })
    }

    /// Takes the given cells out of the picture.
    pub(crate) fn lift(&self, cells: &Selection) -> Arc<Floating> {
        let content = Image::from_fn(cells.bounds(), |x, y| {
            let pixel = self.read(x, y).filter(|_| cells.contains(x, y));
            pixel.unwrap_or(TRANSPARENT)
        });
        let mut below = self.state.clone();
        for (x, y) in cells.pixels() {
            below.put(self.places_tiles(), x, y, TRANSPARENT);
        }
        self.float_above(&below, content)
    }

    pub(crate) fn clear_selected(&mut self) {
        if let Some(cells) = self.selected_cells() {
            let floating = self.floating().unwrap_or_else(|| self.lift(&cells));
            self.edit(None, |state| state.remove_floating(&floating));
        }
    }

    /// The cell at the corner of the selection, for [`Self::move_selected`].
    pub fn selected_corner(&self) -> Option<(i32, i32)> {
        let bounds = self.selected_cells()?.bounds();
        Some((bounds.x, bounds.y))
    }

    /// Moves what is selected, so that its corner is at a cell. Some of it
    /// stays inside the sprite. Repeated calls are one undo step until the next
    /// commit, and even after that do not lose what is covered on the way.
    pub fn move_selected(&mut self, corner: (i32, i32)) {
        if !self.can_draw() {
            return;
        }
        let Some(cells) = self.selected_cells() else {
            return;
        };
        let bounds = cells.bounds();
        let corner = self.reachable(corner, bounds);
        if corner == (bounds.x, bounds.y) {
            return;
        }
        if self.merge != Some(Merge::Float) {
            self.commit();
        }
        let floating = self.floating().unwrap_or_else(|| self.lift(&cells));
        self.place(floating, &cells.at(corner));
    }

    /// The same with a copy of what is selected, which leaves it where it is.
    /// Moving the copy further is for [`Self::move_selected`]. Returns whether
    /// there is one.
    pub fn move_copy(&mut self, corner: (i32, i32)) -> bool {
        let Some(cells) = self.selected_cells().filter(|_| self.can_draw()) else {
            return false;
        };
        let bounds = cells.bounds();
        let corner = self.reachable(corner, bounds);
        if corner == (bounds.x, bounds.y) {
            return false;
        }
        self.commit();
        let floating = self.floating().unwrap_or_else(|| self.lift(&cells));
        let copy = self.float_above(&self.state, floating.content.clone());
        self.place(copy, &cells.at(corner));
        true
    }

    /// The closest corner where some of `bounds` is inside the sprite.
    fn reachable(&self, corner: (i32, i32), bounds: Bounds) -> (i32, i32) {
        let grid = self.grid();
        (
            corner.0.clamp(1 - bounds.width, grid.width - 1),
            corner.1.clamp(1 - bounds.height, grid.height - 1),
        )
    }

    /// Moves what is selected by a number of cells, as one undo step.
    pub fn nudge(&mut self, (x, y): (i32, i32)) {
        self.commit();
        if let Some(corner) = self.selected_corner() {
            self.move_selected((corner.0 + x, corner.1 + y));
            self.commit();
        }
    }

    pub fn can_transform(&self, transform: Transform) -> bool {
        // Turning tiles that are not square would leave holes. Pixels of a
        // tilemap can be turned if they are selected.
        let whole = self.places_tiles() || self.selection().is_none();
        let square = self.active_tileset().filter(|_| whole).is_none_or(|i| {
            let tileset = &self.sprite().tilesets()[i];
            tileset.tile_width() == tileset.tile_height()
        });
        self.can_draw() && self.has_artwork() && (square || !transform.swaps_sides())
    }

    /// Flips or turns what is selected, or everything on the active layer,
    /// around its middle.
    pub fn transform(&mut self, transform: Transform) {
        self.commit();
        if !self.can_transform(transform) {
            return;
        }
        let Some(cells) = self.selected_cells() else {
            self.transform_cel(transform);
            return;
        };
        let Some(turned) = cells.transformed(transform) else {
            return;
        };
        let floating = self.floating().unwrap_or_else(|| self.lift(&cells));
        let content = transform.image(&floating.content, floating.tiles);
        let floating = Arc::new(floating.with(content, None));
        let bounds = turned.bounds();
        self.place(floating, &turned.at(self.reachable((bounds.x, bounds.y), bounds)));
        self.commit();
    }

    /// The same for all there is on the active layer, even outside of the sprite.
    /// Some of it ends up inside.
    fn transform_cel(&mut self, transform: Transform) {
        let Some((place, content)) = self.active_cel().whole() else {
            return;
        };
        // Changing the pixels of tiles would change every place that they are
        // used in.
        let is_tilemap = self.active_tileset().is_some();
        let content = transform.image(&content, is_tilemap);
        let size = (self.active_cel().width(), self.active_cel().height());
        let turned = transform.bounds(place);
        let corner = (
            turned.x.clamp(1 - turned.width, size.0 as i32 - 1),
            turned.y.clamp(1 - turned.height, size.1 as i32 - 1),
        );
        self.edit(None, |state| {
            state.sprite.layers[state.layer].cels[state.frame] = Arc::new(Image::placed(size, corner, &content));
        });
        self.commit();
    }

    pub(crate) fn place(&mut self, floating: Arc<Floating>, cells: &Selection) {
        let selection = Arc::new(cells.scaled(self.cell_size()));
        let corner = (cells.bounds().x, cells.bounds().y);
        // Drawing on a tilemap may add tiles.
        let changes_tiles = !floating.tileset.is_empty();
        self.old_tiles = match self.active_tileset() {
            Some(_) if changes_tiles => floating.tileset.len(),
            Some(tileset) => self.sprite().tilesets()[tileset].tiles().len(),
            None => 0,
        };
        let all_frames = self.changes.all_frames;
        self.edit(Some(Merge::Float), |state| {
            state.selection = Some(selection);
            state.place(floating, corner);
        });
        // Other frames only have the tiles in common.
        self.changes.all_frames = all_frames || changes_tiles;
    }

    /// What is selected on the active layer, or everything on it. `None` if
    /// that is nothing.
    pub fn copy(&self) -> Option<Clip> {
        if !self.has_artwork() {
            return None;
        }
        let (sprite, grid) = (self.sprite(), self.grid());
        let cells = match self.selected_cells() {
            Some(cells) => Selection::from_fn(cells.bounds().intersection(grid), |x, y| {
                cells.contains(x, y)
            })?,
            None => self.painted_cells()?,
        };
        let selection = cells.scaled(self.cell_size());
        let selection = Selection::from_fn(selection.bounds(), |x, y| {
            selection.contains(x, y) && sprite.contains(x, y)
        })?;
        let (layer, frame) = (self.active_layer(), self.active_frame());
        let pixels = Image::from_fn(selection.bounds(), |x, y| {
            let pixel = sprite.pixel_at(layer, frame, x, y);
            pixel.filter(|_| selection.contains(x, y)).unwrap_or(TRANSPARENT)
        });
        let tileset = self.active_tileset().filter(|_| self.places_tiles());
        let tiles = tileset.map(|tileset| {
            let content = Image::from_fn(cells.bounds(), |x, y| {
                let tile = self.read(x, y).filter(|_| cells.contains(x, y));
                tile.unwrap_or(TRANSPARENT)
            });
            let used = content.pixels().iter().map(|p| Tile::from_pixel(*p).index);
            let mut looks = HashMap::new();
            for index in used {
                looks
                    .entry(index)
                    .or_insert_with(|| sprite.tile_image(tileset, index.into()));
            }
            TileClip {
                cells: cells.clone(),
                content,
                tile_size: self.cell_size(),
                looks,
            }
        });
        Some(Clip {
            selection,
            colors: pixels.map(|pixel| sprite.resolve(pixel)),
            indexed: sprite.is_indexed().then_some(pixels),
            tiles,
            origin: Some((Arc::clone(&sprite.palette), sprite.color_mode())),
            placed: true,
        })
    }

    /// Puts something copied on the active layer and selects it. It goes where
    /// it was if that is in `view`, the pixels that are on screen, and in the
    /// middle of that otherwise.
    ///
    /// Tiles stay tiles if the tileset has them. Everything else is pasted as
    /// pixels, which ends placing tiles.
    pub fn paste(&mut self, clip: &Clip, view: Bounds) {
        if !self.can_draw() {
            return;
        }
        self.commit();
        let tileset = self.active_tileset().filter(|_| self.places_tiles());
        let tiles = clip.tiles.as_ref().filter(|tiles| {
            tileset.is_some_and(|tileset| tiles.fits(self.sprite(), tileset))
        });
        if tiles.is_none() && tileset.is_some() {
            self.set_tile_mode(false);
        }
        let (content, cells) = self.content_of(clip, tiles, view);
        let floating = self.float_above(&self.state, content);
        self.place(floating, &cells);
        self.commit();
    }

    /// What to put on a layer for something copied, and on which cells. That is
    /// about its pixels, unless the `tiles` it has are given.
    pub(crate) fn content_of(&self, clip: &Clip, tiles: Option<&TileClip>, view: Bounds) -> (Image, Selection) {
        let whole = self.sprite().whole();
        let view = Some(view.intersection(whole)).filter(|view| !view.is_empty());
        let at = clip.position(view.unwrap_or(whole));
        match tiles {
            Some(tiles) => {
                let size = tiles.tile_size;
                let at = (at.0.div_euclid(size.0), at.1.div_euclid(size.1));
                (tiles.content.clone(), tiles.cells.at(at))
            }
            None => (clip.pixels_for(self.sprite()), clip.selection.at(at)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Combine;

    const RED: Color = [255, 0, 0, 255];
    const BLUE: Color = [0, 0, 255, 255];
    const ALL: Bounds = Bounds {
        x: 0,
        y: 0,
        width: 8,
        height: 8,
    };

    fn select(doc: &mut Document, from: (i32, i32), to: (i32, i32)) {
        doc.select(doc.rectangle(from, to));
        doc.commit();
    }

    fn at(doc: &Document, x: i32, y: i32) -> Color {
        doc.sprite().color_at(doc.active_frame(), x, y).unwrap()
    }

    #[test]
    fn drawing_stays_inside_the_selection() {
        let mut doc = Document::new(8, 8);
        select(&mut doc, (2, 2), (4, 4));
        doc.stamp(2, 2, 3, RED);
        assert_eq!((at(&doc, 1, 1), at(&doc, 2, 2)), (TRANSPARENT, RED));
        doc.flood_fill(4, 4, BLUE);
        doc.commit();
        assert_eq!((at(&doc, 4, 2), at(&doc, 5, 4)), (BLUE, TRANSPARENT));
        doc.flood_fill(7, 7, BLUE);
        assert_eq!(at(&doc, 7, 7), TRANSPARENT);
        doc.clear();
        assert!(doc.active_cel().is_blank());
        assert!(!doc.can_clear());
    }

    #[test]
    fn selecting_can_be_undone_but_is_no_change_to_the_file() {
        let mut doc = Document::new(8, 8);
        doc.select_all();
        assert!(doc.can_undo() && !doc.is_modified());
        doc.stamp(0, 0, 1, RED);
        assert!(doc.is_modified());
        doc.mark_saved();
        select(&mut doc, (0, 0), (1, 1));
        select(&mut doc, (0, 0), (2, 2));
        assert!(!doc.is_modified());
        doc.undo();
        assert_eq!(doc.selection().unwrap().bounds(), Bounds::around((0, 0), (1, 1)));
        doc.mark_saved();
        // Leaves the saved state behind, but not what the file has.
        doc.undo();
        assert!(!doc.is_modified());
        doc.select(None);
        doc.commit();
        assert!(!doc.is_modified());
        doc.undo();
        doc.undo();
        assert!(doc.is_modified());
        doc.redo();
        assert!(!doc.is_modified());
    }

    #[test]
    fn moving_does_not_lose_what_it_passes() {
        let mut doc = Document::new(8, 8);
        doc.stamp(0, 0, 1, RED);
        doc.stamp(3, 0, 1, BLUE);
        select(&mut doc, (0, 0), (1, 1));
        doc.move_selected((2, 0));
        doc.move_selected((3, 0));
        doc.commit();
        assert_eq!((at(&doc, 0, 0), at(&doc, 3, 0)), (TRANSPARENT, RED));
        assert_eq!(doc.selected_corner(), Some((3, 0)));
        // Also after letting go, and past the edge.
        doc.move_selected((-9, 5));
        doc.commit();
        assert_eq!(at(&doc, 3, 0), BLUE);
        assert_eq!(doc.selected_corner(), Some((-1, 5)));
        doc.move_selected((5, 5));
        doc.commit();
        assert_eq!((at(&doc, 5, 5), at(&doc, 3, 0)), (RED, BLUE));

        // Each time was one step.
        doc.undo();
        doc.undo();
        assert_eq!(at(&doc, 3, 0), RED);
        doc.undo();
        assert_eq!((at(&doc, 0, 0), at(&doc, 3, 0)), (RED, BLUE));

        // Once something else has been done, it is part of the picture.
        doc.move_selected((3, 0));
        doc.commit();
        doc.select(None);
        select(&mut doc, (3, 0), (3, 0));
        doc.move_selected((6, 6));
        assert_eq!((at(&doc, 3, 0), at(&doc, 6, 6)), (TRANSPARENT, RED));
    }

    #[test]
    fn inverting() {
        let mut doc = Document::new(8, 8);
        select(&mut doc, (0, 0), (7, 2));
        doc.invert_selection();
        assert_eq!(doc.selection().unwrap().bounds(), Bounds::around((0, 3), (7, 7)));
        doc.invert_selection();
        assert_eq!(doc.selection().unwrap().bounds(), Bounds::around((0, 0), (7, 2)));
        doc.select_all();
        doc.invert_selection();
        assert!(doc.selection().is_none());
        doc.invert_selection();
        assert_eq!(doc.selection().unwrap().pixels().count(), 64);
    }

    #[test]
    fn flipping_and_turning() {
        // An L: down, then right.
        let mut doc = Document::new(8, 8);
        doc.line((2, 2), (2, 5), 1, RED);
        doc.stamp(3, 5, 1, BLUE);
        doc.commit();
        let start = doc.active_cel().clone();
        let blue = |doc: &Document| {
            let i = doc.active_cel().pixels().iter().position(|p| *p == BLUE).unwrap() as i32;
            (i % 8, i / 8)
        };
        for (transform, expected) in [
            (Transform::FlipX, (2, 5)),
            (Transform::FlipY, (3, 2)),
            (Transform::HalfTurn, (2, 2)),
            (Transform::Clockwise, (1, 4)),
            (Transform::Counterclockwise, (4, 3)),
        ] {
            doc.transform(transform);
            assert_eq!(blue(&doc), expected, "{transform:?}");
            assert!(doc.selection().is_none());
            doc.undo();
            assert_eq!(doc.active_cel(), &start);
        }
        for _ in 0..4 {
            doc.transform(Transform::Clockwise);
        }
        assert_eq!(doc.active_cel(), &start);

        // Only what is selected, bringing back what it covered.
        doc.stamp(0, 3, 1, BLUE);
        select(&mut doc, (2, 2), (2, 5));
        doc.transform(Transform::Clockwise);
        assert_eq!([0, 1, 4, 5].map(|x| at(&doc, x, 3)), [BLUE, RED, RED, TRANSPARENT]);
        doc.nudge((-1, 0));
        assert_eq!(at(&doc, 0, 3), RED);
        doc.transform(Transform::Counterclockwise);
        assert_eq!((at(&doc, 0, 3), at(&doc, 1, 5)), (BLUE, RED));
        assert_eq!(doc.selection().unwrap().bounds(), Bounds::around((1, 2), (1, 5)));
    }

    #[test]
    fn turning_does_not_cut_off_what_sticks_out() {
        let mut doc = Document::new(8, 3);
        doc.line((0, 1), (7, 1), 1, RED);
        doc.commit();
        let start = doc.active_cel().clone();
        doc.transform(Transform::Clockwise);
        assert!(doc.selection().is_none() && doc.active_cel().has_outside());
        // Not even drawing cuts it off.
        doc.stamp(0, 0, 1, BLUE);
        doc.commit();
        doc.undo();
        doc.transform(Transform::Counterclockwise);
        assert_eq!(doc.active_cel(), &start);
    }

    #[test]
    fn turning_tilemaps() {
        let mut doc = Document::new(8, 8);
        doc.add_tilemap(None, 4, 4);
        doc.stamp(0, 0, 1, RED);
        doc.stamp(1, 0, 1, BLUE);
        doc.stamp(5, 6, 1, BLUE);
        doc.commit();
        let turns = [
            Transform::FlipX,
            Transform::Clockwise,
            Transform::FlipY,
            Transform::Counterclockwise,
            Transform::Counterclockwise,
            Transform::HalfTurn,
        ];
        for transform in turns {
            let expected = transform.image(&doc.sprite().flatten(0), false);
            doc.transform(transform);
            assert_eq!(doc.sprite().flatten(0), expected, "{transform:?}");
            assert!(!doc.places_tiles() && doc.selection().is_none());
        }
        assert_eq!(doc.sprite().tilesets()[0].tiles().len(), 3);

        doc.add_tilemap(None, 4, 2);
        doc.stamp(0, 0, 1, RED);
        doc.commit();
        assert!(!doc.can_transform(Transform::Clockwise));
        assert!(doc.can_transform(Transform::FlipX));
        select(&mut doc, (0, 0), (2, 1));
        assert!(doc.can_transform(Transform::Clockwise));
    }

    #[test]
    fn copies_leave_the_original_where_it_is() {
        let mut doc = Document::new(8, 8);
        doc.stamp(1, 1, 1, [255, 0, 0, 255]);
        doc.commit();
        doc.select(doc.rectangle((1, 1), (2, 2)));
        doc.commit();
        assert!(!doc.move_copy((1, 1)));
        assert!(doc.move_copy((3, 1)));
        doc.move_selected((5, 4));
        doc.commit();
        let painted = |doc: &Document| -> Vec<_> {
            let all = (0..8).flat_map(|y| (0..8).map(move |x| (x, y)));
            all.filter(|(x, y)| doc.active_cel().get(*x, *y).unwrap()[3] != 0).collect()
        };
        assert_eq!(painted(&doc), [(1, 1), (5, 4)]);
        // A copy of the copy.
        doc.move_copy((3, 6));
        doc.commit();
        assert_eq!(painted(&doc), [(1, 1), (5, 4), (3, 6)]);
        doc.undo();
        doc.undo();
        assert_eq!(painted(&doc), [(1, 1)]);
    }

    #[test]
    fn floating_pixels_stay_on_their_layer() {
        let mut doc = Document::new(8, 8);
        doc.stamp(0, 0, 1, RED);
        doc.add_layer();
        doc.stamp(4, 4, 1, BLUE);
        doc.commit();
        doc.select_layer(0);
        select(&mut doc, (0, 0), (0, 0));
        doc.move_selected((4, 4));
        doc.commit();
        doc.select(None);
        doc.select_layer(1);
        doc.undo();
        doc.move_selected((5, 5));
        let pixel = |layer: usize, x, y| doc.sprite().layers()[layer].cel(0).get(x, y);
        assert_eq!((pixel(0, 4, 4), pixel(1, 5, 5)), (Some(RED), Some(BLUE)));
    }

    #[test]
    fn magic_wand() {
        let mut doc = Document::new(8, 8);
        doc.line((3, 0), (3, 7), 1, RED);
        doc.stamp(6, 6, 1, [250, 4, 0, 255]);
        let count = |at, tolerance, connected| {
            doc.similar(at, tolerance, connected).map(|s| s.pixels().count())
        };
        assert_eq!(count((0, 0), 0, true), Some(24));
        assert_eq!(count((0, 0), 0, false), Some(55));
        assert_eq!(count((3, 3), 4, false), Some(8));
        assert_eq!(count((3, 3), 5, false), Some(9));
        assert_eq!(count((3, 3), 5, true), Some(8));
        assert_eq!(count((8, 0), 0, true), None);
    }

    #[test]
    fn copying_and_pasting() {
        let mut doc = Document::new(8, 8);
        assert!(doc.copy().is_none());
        doc.stamp(1, 1, 1, RED);
        doc.stamp(2, 1, 1, [0, 0, 255, 100]);
        doc.stamp(5, 5, 1, BLUE);
        doc.commit();
        let ring = doc.rectangle((0, 0), (2, 2));
        let ring = Selection::combine(ring.as_ref(), doc.rectangle((1, 1), (1, 1)), Combine::Subtract);
        doc.select(ring);
        let clip = doc.copy().unwrap();
        assert_eq!(clip.image().get(1, 1), Some(TRANSPARENT));
        doc.add_layer();
        doc.paste(&clip, ALL);
        assert_eq!(doc.active_cel().get(1, 1), Some(TRANSPARENT));
        assert_eq!(doc.active_cel().get(2, 1), Some([0, 0, 255, 100]));
        doc.undo();
        assert!(doc.active_cel().is_blank());

        // In the middle of what is showing, if it would be out of sight.
        doc.paste(&clip, Bounds::around((4, 4), (7, 7)));
        assert_eq!(doc.selected_corner(), Some((4, 4)));
        // Everything, without a selection.
        doc.select(None);
        doc.select_layer(0);
        assert_eq!((doc.copy().unwrap().image().width()), 5);

        // Images may be larger than the sprite, and keep all of it at first.
        let large = Image::from_pixels(20, 1, [vec![BLUE; 19], vec![RED]].concat());
        doc.paste(&Clip::from_image(large), ALL);
        assert_eq!(at(&doc, 7, 3), BLUE);
        doc.move_selected((-12, 0));
        assert_eq!(at(&doc, 7, 0), RED);
        // Clearing takes it away again.
        doc.clear();
        assert_eq!(at(&doc, 0, 0), TRANSPARENT);
        assert_eq!(at(&doc, 1, 1), RED);
    }

    #[test]
    fn indexed_sprites_keep_their_entries() {
        let mut doc = Document::new(8, 8);
        doc.stamp(0, 0, 1, RED);
        doc.convert_to_indexed();
        let twin = doc.add_palette_color(RED).unwrap();
        let pixel = doc.sprite().pixel_for(RED, Some(twin));
        doc.stamp(1, 0, 1, pixel);
        doc.commit();
        let clip = doc.copy().unwrap();
        doc.add_layer();
        doc.paste(&clip, ALL);
        assert_eq!(doc.sprite().index_at(1, 0, 1, 0), Some(twin));
        assert_ne!(doc.sprite().index_at(1, 0, 0, 0), Some(twin));
        // From elsewhere, the closest colour has to do.
        doc.paste(&Clip::from_image(Image::from_pixels(1, 1, vec![[250, 3, 3, 255]])), ALL);
        assert_eq!(doc.selection().unwrap().pixels().count(), 1);
        let (x, y) = doc.selected_corner().unwrap();
        assert_eq!(at(&doc, x, y), RED);
    }

    #[test]
    fn tiles_and_their_pixels() {
        let mut doc = Document::new(8, 6);
        doc.add_tilemap(None, 4, 4);
        doc.stamp(0, 0, 1, RED);
        doc.commit();
        let tiles = |doc: &Document| doc.sprite().tilesets()[0].tiles().len();

        // Whole tiles, even where the sprite ends before they do.
        doc.set_tile_mode(true);
        select(&mut doc, (0, 0), (0, 0));
        assert_eq!(doc.selection().unwrap().pixels().count(), 16);
        doc.move_selected((1, 1));
        doc.commit();
        assert_eq!((at(&doc, 0, 0), at(&doc, 4, 4)), (TRANSPARENT, RED));
        let clip = doc.copy().unwrap();
        doc.paste(&clip, Bounds::around((0, 0), (3, 3)));
        assert!(doc.places_tiles());
        assert_eq!((at(&doc, 0, 0), at(&doc, 4, 4), tiles(&doc)), (RED, RED, 2));

        // Pixels move from tile to tile, and leave no unused ones on the way.
        doc.set_tile_mode(false);
        select(&mut doc, (0, 0), (1, 1));
        for x in [2, 5, 6] {
            doc.move_selected((x, 0));
        }
        doc.commit();
        assert_eq!((at(&doc, 6, 0), at(&doc, 0, 0), tiles(&doc)), (RED, TRANSPARENT, 3));
        doc.move_selected((0, 0));
        doc.commit();
        assert_eq!((at(&doc, 6, 0), at(&doc, 0, 0), tiles(&doc)), (TRANSPARENT, RED, 2));

        // Tiles that have changed since are pasted as they were.
        doc.select(None);
        doc.stamp(1, 1, 1, BLUE);
        doc.set_tile_mode(true);
        doc.paste(&clip, Bounds::around((4, 0), (7, 3)));
        assert!(!doc.places_tiles());
        assert_eq!((at(&doc, 4, 1), at(&doc, 5, 2)), (RED, TRANSPARENT));
        assert_eq!(at(&doc, 1, 1), BLUE);
    }
}
