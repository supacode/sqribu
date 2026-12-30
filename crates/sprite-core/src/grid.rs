//! A grid that divides the canvas into cells of the same size.

use crate::{Bounds, Document, MAX_SIZE, Sprite, document::Merge};

/// Where one of the cells starts, and how large all of them are, in pixels. It
/// goes on in all directions.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Grid {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

impl Default for Grid {
    fn default() -> Self {
        Self { x: 0, y: 0, width: 16, height: 16 }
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
        }
    }

    /// The column and row of the cell that has a pixel.
    pub fn cell(self, (x, y): (i32, i32)) -> (i32, i32) {
        ((x - self.x).div_euclid(self.width), (y - self.y).div_euclid(self.height))
    }

    /// The pixels of the same cell.
    pub fn cell_bounds(self, at: (i32, i32)) -> Bounds {
        let (column, row) = self.cell(at);
        Bounds {
            x: self.x + column * self.width,
            y: self.y + row * self.height,
            width: self.width,
            height: self.height,
        }
    }

    /// All cells that have any of the pixels.
    pub fn cells_around(self, bounds: Bounds) -> Bounds {
        let last = (bounds.x + bounds.width - 1, bounds.y + bounds.height - 1);
        self.cell_bounds((bounds.x, bounds.y)).union(self.cell_bounds(last))
    }

    /// The closest crossing of two lines, as the pixel right and below of it.
    pub fn closest(self, (x, y): (i32, i32)) -> (i32, i32) {
        (nearest(x, self.x, self.width), nearest(y, self.y, self.height))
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
}

impl Document {
    pub fn set_grid(&mut self, grid: Grid) {
        let grid = grid.checked();
        if grid != self.sprite().grid {
            self.named(t!("core.grid.grid_settings")).edit(Some(Merge::Grid), |state| state.sprite.grid = grid);
        }
    }

    /// The grid that counts for the active layer. Tilemaps go by their tiles.
    pub fn layer_grid(&self) -> Grid {
        match self.active_tileset() {
            Some(index) => {
                let tileset = &self.sprite().tilesets()[index];
                let (width, height) = (tileset.tile_width() as i32, tileset.tile_height() as i32);
                Grid { x: 0, y: 0, width, height }
            }
            None => self.sprite().grid,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{FillOptions, TRANSPARENT};

    const GRID: Grid = Grid { x: 3, y: -2, width: 8, height: 5 };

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
        doc.set_grid(Grid { x: 2, y: 0, width: 5, height: 8 });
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
        assert_eq!(doc.layer_grid(), Grid { x: 0, y: 0, width: 4, height: 4 });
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
        doc.set_grid(Grid { x: 0, y: 0, width: 8, height: 8 });
        doc.line((9, 10), (17, 10), 1, [255, 0, 0, 255]);
        doc.trim_to_grid().unwrap();
        assert_eq!((doc.sprite().width(), doc.sprite().height()), (16, 8));
        assert_eq!(doc.active_cel().get(1, 2), Some([255, 0, 0, 255]));
        // There is nothing beyond the canvas.
        doc.set_grid(Grid { x: 3, y: 3, width: 30, height: 30 });
        doc.trim_to_grid().unwrap();
        assert_eq!((doc.sprite().width(), doc.sprite().height()), (16, 3));
    }
}
