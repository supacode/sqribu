//! Shifting artwork so that what goes over an edge comes in at the opposite one.

use std::sync::Arc;

use crate::{Bounds, Document, Image};

/// Shifts the cells of an image that are `on`. Each row and column goes around
/// on its own, passing over cells that are not.
pub(crate) fn shifted(image: &Image, on: impl Fn(i32, i32) -> bool, by: (i32, i32)) -> Image {
    let (width, height) = (image.width() as i32, image.height() as i32);
    let index = |x: i32, y: i32| y as usize * width as usize + x as usize;
    let mut pixels = image.pixels().to_vec();
    let mut turn = |cells: Vec<usize>, by: i32| {
        if !cells.is_empty() {
            let before: Vec<_> = cells.iter().map(|cell| pixels[*cell]).collect();
            let start = (-by).rem_euclid(cells.len() as i32) as usize;
            for (cell, pixel) in cells.iter().zip(before.iter().cycle().skip(start)) {
                pixels[*cell] = *pixel;
            }
        }
    };
    if by.0 != 0 {
        for y in 0..height {
            turn((0..width).filter(|x| on(*x, y)).map(|x| index(x, y)).collect(), by.0);
        }
    }
    if by.1 != 0 {
        for x in 0..width {
            turn((0..height).filter(|y| on(x, *y)).map(|y| index(x, y)).collect(), by.1);
        }
    }
    Image::from_pixels(image.width(), image.height(), pixels)
}

impl Document {
    pub fn can_shift_around(&self) -> bool {
        self.can_draw() && self.has_artwork_to_float()
    }

    /// Shifts what is selected by a number of cells within the selection, which
    /// stays where it is. With no selection, all that the active layer has on the
    /// canvas goes around that, for tilemaps by whole tiles. One undo step.
    pub fn shift_around(&mut self, by: (i32, i32)) {
        self.commit();
        if !self.can_shift_around() {
            return;
        }
        let Some(cells) = self.selected_cells() else {
            let cel = self.active_cel();
            // What is past the edges has nowhere to come in.
            let new = shifted(cel, |_, _| true, by).with_outside(cel, |bounds, outside| (bounds, outside.clone()));
            if new != *cel {
                self.named(t!("core.wrapping.shift")).edit(None, |state| {
                    state.sprite.layers[state.layer].cels[state.frame] = Arc::new(new);
                });
                self.commit();
            }
            return;
        };
        let floating = self.floating().unwrap_or_else(|| self.lift(&cells));
        // Only within the canvas, so that nothing gets out of sight.
        let (Bounds { x: left, y: top, .. }, grid) = (cells.bounds(), self.grid());
        let on = |x: i32, y: i32| cells.contains(left + x, top + y) && grid.contains(left + x, top + y);
        let new = floating.map(|part| part.shifted(on, by));
        if new.differs_from(&floating) {
            self.place(Arc::new(new), &cells);
            self.commit();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Color, Selection, TRANSPARENT};

    const RED: Color = [255, 0, 0, 255];
    const BLUE: Color = [0, 0, 255, 255];

    fn painted(doc: &Document) -> Vec<(i32, i32)> {
        let image = doc.sprite().flatten(0);
        let all = (0..8).flat_map(|y| (0..8).map(move |x| (x, y)));
        all.filter(|(x, y)| image.get(*x, *y).unwrap() != TRANSPARENT).collect()
    }

    #[test]
    fn the_layer_goes_around_the_canvas() {
        let mut doc = Document::new(8, 8);
        doc.stamp(0, 0, 1, RED);
        doc.stamp(3, 7, 1, BLUE);
        doc.commit();
        doc.shift_around((-1, 0));
        assert_eq!(painted(&doc), [(7, 0), (2, 7)]);
        doc.shift_around((0, 1));
        assert_eq!(painted(&doc), [(2, 0), (7, 1)]);
        doc.undo();
        assert_eq!(painted(&doc), [(7, 0), (2, 7)]);
        doc.shift_around((1, 0));
        assert_eq!(painted(&doc), [(0, 0), (3, 7)]);
        doc.toggle_layer_locked(0);
        assert!(!doc.can_shift_around());
        doc.shift_around((1, 0));
        assert_eq!(painted(&doc), [(0, 0), (3, 7)]);
    }

    #[test]
    fn a_selection_goes_around_itself() {
        let mut doc = Document::new(8, 8);
        doc.stamp(0, 2, 1, BLUE);
        doc.stamp(2, 2, 1, RED);
        doc.commit();
        // With a gap in the first row.
        let selection = Selection::from_fn(Bounds::around((2, 2), (5, 3)), |x, y| (x, y) != (4, 2));
        doc.select(selection.clone());
        doc.commit();
        doc.shift_around((-1, 0));
        assert_eq!(painted(&doc), [(0, 2), (5, 2)]);
        doc.shift_around((-1, 0));
        assert_eq!(painted(&doc), [(0, 2), (3, 2)]);
        doc.shift_around((0, 1));
        assert_eq!(painted(&doc), [(0, 2), (3, 3)]);
        doc.shift_around((0, 1));
        assert_eq!(painted(&doc), [(0, 2), (3, 2)]);
        assert_eq!(doc.selection().map(|now| (**now).clone()), selection);
        for _ in 0..4 {
            doc.undo();
        }
        assert_eq!(painted(&doc), [(0, 2), (2, 2)]);
    }

    #[test]
    fn what_is_out_of_sight_stays_there() {
        let mut doc = Document::new(8, 8);
        doc.stamp(1, 1, 1, RED);
        doc.commit();
        doc.select(doc.rectangle((0, 0), (2, 2)));
        doc.move_selected((-1, 0));
        doc.commit();
        assert_eq!(painted(&doc), [(0, 1)]);
        // Two columns are left.
        doc.shift_around((-1, 0));
        assert_eq!(painted(&doc), [(1, 1)]);
    }

    #[test]
    fn the_background_stays_solid() {
        let mut doc = Document::new(8, 8);
        doc.stamp(0, 0, 1, RED);
        doc.commit();
        doc.make_background(0);
        doc.select(doc.rectangle((0, 0), (3, 0)));
        doc.shift_around((1, 0));
        assert_eq!(painted(&doc).len(), 64);
        assert_eq!([0, 1].map(|x| doc.active_cel().get(x, 0).unwrap()), [[0, 0, 0, 255], RED]);
    }

    #[test]
    fn tilemaps_go_by_whole_tiles() {
        let mut doc = Document::new(8, 8);
        doc.add_tilemap(None, 4, 4);
        doc.stamp(0, 0, 1, RED);
        doc.commit();
        doc.shift_around((-1, 0));
        assert_eq!(painted(&doc), [(4, 0)]);
        doc.set_tile_mode(true);
        doc.select(doc.rectangle((1, 0), (1, 1)));
        doc.shift_around((0, 1));
        assert_eq!(painted(&doc), [(4, 4)]);
        assert_eq!(doc.sprite().tilesets()[0].tiles().len(), 2);
        // Pixels of its tiles can be selected too.
        doc.set_tile_mode(false);
        doc.select(doc.rectangle((4, 4), (5, 5)));
        doc.shift_around((-1, -1));
        assert_eq!(painted(&doc), [(5, 5)]);
    }
}
