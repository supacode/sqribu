//! A grid that divides the canvas into cells of the same size.

use crate::{Bounds, Document, MAX_SIZE, Selection, Sprite, Value, clipping::{OWNER, with_property}, document::Merge};

/// What it is called among our own properties in files.
const PROPERTY: &str = "isometric_grid";

/// Where one of the cells starts, and how large all of them are, in pixels. It
/// goes on in all directions.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Grid {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
    /// Whether the cells are diamonds of that size, each between four others.
    pub isometric: bool,
}

impl Default for Grid {
    fn default() -> Self {
        Self { x: 0, y: 0, width: 16, height: 16, isometric: false }
    }
}

impl Grid {
    /// The closest one that is possible.
    pub(crate) fn checked(self) -> Self {
        let most = MAX_SIZE as i32;
        Self {
            x: self.x.clamp(-most, most),
            y: self.y.clamp(-most, most),
            width: self.width.clamp(1, most),
            height: self.height.clamp(1, most),
            ..self
        }
    }

    /// The column and row of the cell that has a pixel. Columns of an isometric one go
    /// down to the right, and rows down to the left.
    pub fn cell(self, (x, y): (i32, i32)) -> (i32, i32) {
        if self.isometric {
            // In parts of a cell, from the middle of pixels.
            let unit = 2 * i64::from(self.width) * i64::from(self.height);
            let across = (2 * i64::from(x - self.x) + 1) * i64::from(self.height);
            let down = (2 * i64::from(y - self.y) + 1) * i64::from(self.width);
            let column = (across + down - unit / 2).div_euclid(unit);
            let row = -(across - down + unit / 2).div_euclid(unit);
            return (column as i32, row as i32);
        }
        ((x - self.x).div_euclid(self.width), (y - self.y).div_euclid(self.height))
    }

    /// Whether two pixels are in the same cell.
    pub fn is_same_cell(self, a: (i32, i32), b: (i32, i32)) -> bool {
        self.cell(a) == self.cell(b)
    }

    /// The pixels of the same cell, or those around it if that is a diamond.
    pub fn cell_bounds(self, at: (i32, i32)) -> Bounds {
        let (column, row) = self.cell(at);
        if self.isometric {
            return Bounds {
                x: self.x + half((column - row) * self.width),
                y: self.y + half((column + row) * self.height),
                width: self.width,
                height: self.height,
            };
        }
        Bounds {
            x: self.x + column * self.width,
            y: self.y + row * self.height,
            width: self.width,
            height: self.height,
        }
    }

    /// All cells that have any of the pixels.
    pub fn cells_around(self, bounds: Bounds) -> Bounds {
        // Diamonds leave gaps at the corners, so those go by the boxes around them.
        let this = Self { isometric: false, ..self };
        let last = (bounds.x + bounds.width - 1, bounds.y + bounds.height - 1);
        this.cell_bounds((bounds.x, bounds.y)).union(this.cell_bounds(last))
    }

    /// The closest crossing of two lines, as the pixel right and below of it.
    pub fn closest(self, (x, y): (i32, i32)) -> (i32, i32) {
        if self.isometric {
            let corner = self.closest_start((x - half(self.width), y));
            return (corner.0 + half(self.width), corner.1);
        }
        (nearest(x, self.x, self.width), nearest(y, self.y, self.height))
    }

    /// The closest pixel where the box around a cell starts.
    pub fn closest_start(self, (x, y): (i32, i32)) -> (i32, i32) {
        if !self.isometric {
            return self.closest((x, y));
        }
        // Every second row of them is half a cell further.
        let row = (2 * (y - self.y)).div_euclid(self.height);
        let starts = (row - 1..=row + 2).map(|row| {
            let shift = half(row.rem_euclid(2) * self.width);
            (nearest(x, self.x + shift, self.width), self.y + half(row * self.height))
        });
        let distance = |(a, b): &(i32, i32)| {
            let (x, y) = (i64::from(a - x), i64::from(b - y));
            x * x + y * y
        };
        starts.min_by_key(distance).unwrap_or((x, y))
    }

    /// The closest way to go that takes corners of cells to others.
    pub fn closest_way(self, by: (i32, i32)) -> (i32, i32) {
        Self { x: 0, y: 0, ..self }.closest_start(by)
    }

    /// The first and the last pixel of the cells that a box between two pixels
    /// is closest to, which is at least the one where it starts.
    pub fn snap_box(self, from: (i32, i32), to: (i32, i32)) -> ((i32, i32), (i32, i32)) {
        let side = |from: i32, to: i32, start: i32, step: i32| {
            let first = nearest(from.min(to), start, step);
            let end = nearest(from.max(to) + 1, start, step);
            let (first, last) = if first < end {
                (first, end - 1)
            } else {
                let first = start + (from - start).div_euclid(step) * step;
                (first, first + step - 1)
            };
            if from <= to { (first, last) } else { (last, first) }
        };
        let across = side(from.0, to.0, self.x, self.width);
        let down = side(from.1, to.1, self.y, self.height);
        ((across.0, down.0), (across.1, down.1))
    }
}

/// Half of a length. Cells with an odd size have a corner between two pixels.
fn half(length: i32) -> i32 {
    length.div_euclid(2)
}

/// The closest line of those every `step` pixels from `start`.
fn nearest(at: i32, start: i32, step: i32) -> i32 {
    start + (2 * (at - start) + step).div_euclid(2 * step) * step
}

impl Sprite {
    /// The grid that is saved with the sprite. Whether it shows is up to the app.
    pub fn grid(&self) -> Grid {
        self.grid
    }

    /// A sprite that starts with that grid.
    pub fn with_grid(mut self, grid: Grid) -> Self {
        self.grid = grid.checked();
        self
    }

    /// For files, whose own grid always has upright cells.
    pub(crate) fn grid_as_data(&mut self) {
        if self.grid.isometric {
            self.user_data.extensions = with_property(&self.user_data.extensions, PROPERTY, Some(Value::Bool(true)));
        }
    }

    /// Takes that out of the properties again.
    pub(crate) fn find_grid(&mut self) {
        let own = self.user_data.extensions.get(OWNER);
        if own.iter().any(|(name, value)| name == PROPERTY && *value == Value::Bool(true)) {
            self.grid.isometric = true;
            self.user_data.extensions = with_property(&self.user_data.extensions, PROPERTY, None);
        }
    }
}

impl Document {
    pub fn set_grid(&mut self, grid: Grid) {
        let grid = grid.checked();
        if grid != self.sprite().grid {
            self.named(t!("undo.grid_settings")).edit(Some(Merge::Grid), |state| state.sprite.grid = grid);
        }
    }

    /// The pixels of the cell of that grid with a position, as far as they are on the
    /// canvas.
    pub fn grid_cell(&self, at: (i32, i32)) -> Option<Selection> {
        let grid = self.layer_grid();
        let within = grid.cell_bounds(at).intersection(self.sprite().whole());
        Selection::from_fn(within, |x, y| grid.is_same_cell(at, (x, y)))
    }

    /// The grid that counts for the active layer. Tilemaps go by their tiles.
    pub fn layer_grid(&self) -> Grid {
        match self.active_tileset() {
            Some(index) => {
                let tileset = &self.sprite().tilesets()[index];
                let (width, height) = (tileset.tile_width() as i32, tileset.tile_height() as i32);
                Grid { x: 0, y: 0, width, height, isometric: false }
            }
            None => self.sprite().grid,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{FillOptions, TRANSPARENT};

    const GRID: Grid = Grid { x: 3, y: -2, width: 8, height: 5, isometric: false };

    #[test]
    fn cells_and_lines() {
        assert_eq!((GRID.cell((3, -2)), GRID.cell((10, 2)), GRID.cell((2, 3))), ((0, 0), (0, 0), (-1, 1)));
        assert_eq!(GRID.cell_bounds((2, 3)), Bounds { x: -5, y: 3, width: 8, height: 5 });
        for x in -30..30 {
            let closest = GRID.closest((x, 0)).0;
            assert!((closest - 3).rem_euclid(8) == 0 && (closest - x).abs() <= 4);
        }
        let cells = GRID.cells_around(Bounds::around((4, 0), (11, 0)));
        assert_eq!(cells, Bounds { x: 3, y: -2, width: 16, height: 5 });
    }

    #[test]
    fn boxes_are_made_of_whole_cells() {
        // A click takes the cell that it is in.
        assert_eq!(GRID.snap_box((9, 1), (9, 1)), ((3, -2), (10, 2)));
        assert_eq!(GRID.snap_box((4, -1), (17, 9)), ((3, -2), (18, 7)));
        // The other way around, it still starts where it did.
        assert_eq!(GRID.snap_box((17, 9), (4, -1)), ((18, 7), (3, -2)));
        for from in -20..20 {
            for to in -20..20 {
                let (start, end) = GRID.snap_box((from, 0), (to, 0));
                let bounds = Bounds::around(start, end);
                assert_eq!((bounds.width % 8, (bounds.x - 3).rem_euclid(8)), (0, 0));
                assert!(bounds.width > 0 && (start.0 <= end.0) == (from <= to));
            }
        }
    }

    #[test]
    fn filling_stops_at_the_grid() {
        const RED: crate::Color = [255, 0, 0, 255];
        let mut doc = Document::new(16, 16);
        doc.set_grid(Grid { x: 2, y: 0, width: 5, height: 8, ..Grid::default() });
        let options = FillOptions { stop_at_grid: true, ..FillOptions::default() };
        for connected in [true, false] {
            doc.fill_similar((3, 9), RED, &FillOptions { connected, ..options });
            for (x, y) in (0..16).flat_map(|y| (0..16).map(move |x| (x, y))) {
                let expected = if (2..7).contains(&x) && y >= 8 { RED } else { TRANSPARENT };
                assert_eq!(doc.active_cel().get(x, y), Some(expected), "{x} {y}");
            }
            doc.commit();
            doc.undo();
        }
        // Tilemaps have their own.
        doc.add_tilemap(None, 4, 4);
        assert_eq!(doc.layer_grid(), Grid { x: 0, y: 0, width: 4, height: 4, ..Grid::default() });
    }

    #[test]
    fn changing_it_is_one_step() {
        let mut doc = Document::new(16, 16);
        for width in [0, 3, 9] {
            doc.set_grid(Grid { width, ..Grid::default() });
        }
        doc.commit();
        assert_eq!(doc.sprite().grid().width, 9);
        doc.undo();
        assert_eq!(doc.sprite().grid(), Grid::default());
        assert!(!doc.can_undo());
    }

    #[test]
    fn trimming_to_whole_cells() {
        let mut doc = Document::new(32, 32);
        doc.set_grid(Grid { x: 0, y: 0, width: 8, height: 8, ..Grid::default() });
        doc.line((9, 10), (17, 10), 1, [255, 0, 0, 255]);
        doc.trim_to_grid().unwrap();
        assert_eq!((doc.sprite().width(), doc.sprite().height()), (16, 8));
        assert_eq!(doc.active_cel().get(1, 2), Some([255, 0, 0, 255]));
        // There is nothing beyond the canvas.
        doc.set_grid(Grid { x: 3, y: 3, width: 30, height: 30, ..Grid::default() });
        doc.trim_to_grid().unwrap();
        assert_eq!((doc.sprite().width(), doc.sprite().height()), (16, 3));
    }

    #[test]
    fn diamonds() {
        for grid in [
            Grid { x: 3, y: -2, width: 32, height: 16, isometric: true },
            Grid { x: 0, y: 0, width: 7, height: 4, isometric: true },
            Grid { x: 1, y: 5, width: 1, height: 1, isometric: true },
        ] {
            let mut sizes = std::collections::HashMap::new();
            for at in (-80..80).flat_map(|y| (-80..80).map(move |x| (x, y))) {
                *sizes.entry(grid.cell(at)).or_insert(0) += 1;
                // Halves of odd sizes may be a pixel off.
                let Bounds { x, y, width, height } = grid.cell_bounds(at);
                assert!(Bounds { x: x - 1, y: y - 1, width: width + 2, height: height + 2 }.contains(at.0, at.1), "{grid:?} {at:?}");
                // All corners are where the boxes around the cells have the middle of a side.
                let corner = grid.closest(at);
                assert_eq!(grid.closest(corner), corner);
                assert!((corner.0 - at.0).abs() <= grid.width / 2 + 1 && (corner.1 - at.1).abs() <= grid.height / 2 + 1);
            }
            if grid.width == 32 {
                // They cover everything without overlapping, and have half of a box each.
                assert!(sizes.iter().filter(|(cell, _)| cell.0.abs() + cell.1.abs() < 2).all(|(_, size)| *size == 256));
                assert_eq!((grid.cell((19, 5)), grid.cell((35, 13)), grid.cell((3, 13))), ((0, 0), (1, 0), (0, 1)));
                assert_eq!((grid.closest((20, 0)), grid.closest((2, 7)), grid.closest((19, 13))), ((19, -2), (3, 6), (19, 14)));
                assert_eq!((grid.closest_start((4, 0)), grid.closest_way((15, 9)), grid.closest_way((1, 1))), ((3, -2), (16, 8), (0, 0)));
                assert_eq!(grid.slope(), (2, 1));
            }
        }
    }

    #[test]
    fn isometric_grids_are_kept_in_files() {
        let mut doc = Document::new(40, 40);
        let grid = Grid { x: 2, y: 3, width: 16, height: 8, isometric: true };
        doc.set_grid(grid);
        doc.commit();
        let bytes = crate::encode_aseprite(doc.sprite());
        let again = crate::decode_aseprite(&bytes).unwrap().sprite;
        assert!(again == *doc.sprite() && again.grid() == grid && again.user_data.is_empty());
        // It fills and selects diamonds.
        let options = FillOptions { stop_at_grid: true, ..FillOptions::default() };
        let cell = doc.grid_cell((10, 7)).unwrap();
        assert_eq!((cell.bounds(), cell.pixels().count()), (Bounds { x: 3, y: 3, width: 14, height: 8 }, 64));
        assert_eq!(doc.similar_by((10, 7), &options), Some(cell));
        doc.fill_similar((10, 7), [9, 9, 9, 255], &options);
        assert_eq!(doc.active_cel().pixels().iter().filter(|pixel| **pixel != TRANSPARENT).count(), 64);
        doc.undo();
        doc.undo();
        assert_eq!(doc.sprite().grid(), Grid::default());
    }
}
