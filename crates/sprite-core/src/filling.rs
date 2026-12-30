//! Filling what is selected, and drawing along its edge.

use crate::{Document, Pixel, Reshape, Selection, selecting::reshaped};

impl Document {
    pub fn can_fill_selection(&self) -> bool {
        self.selection().is_some() && self.can_draw()
    }

    /// Replaces everything that is selected, as one undo step. While placing
    /// tiles, that is with a tile.
    pub fn fill_selection(&mut self, pixel: Pixel) {
        self.replace_cells(self.selected_cells(), pixel, t!("core.filling.fill_selection"));
    }

    /// The same for only the outermost cells of the selection.
    pub fn stroke_selection(&mut self, pixel: Pixel) {
        let cells = self.selected_cells();
        let edge = cells.and_then(|cells| reshaped(&cells, Reshape::Border, 1, true, self.grid()));
        self.replace_cells(edge, pixel, t!("core.filling.stroke_selection"));
    }

    /// The ink makes no difference here, or parts of what was there would be left.
    fn replace_cells(&mut self, cells: Option<Selection>, pixel: Pixel, name: &'static str) {
        self.commit();
        self.named(name);
        for (x, y) in cells.iter().flat_map(Selection::pixels) {
            self.replace(x, y, pixel);
        }
        self.commit();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{TRANSPARENT, Tile};

    const RED: Pixel = [255, 0, 0, 255];

    /// With a square from 2 to 5 selected.
    fn selected() -> Document {
        let mut doc = Document::new(8, 8);
        doc.select(doc.rectangle((2, 2), (5, 5)));
        doc
    }

    fn painted(doc: &Document) -> usize {
        doc.sprite().flatten(0).pixels().iter().filter(|pixel| pixel[3] != 0).count()
    }

    #[test]
    fn filling_and_stroking() {
        let mut doc = selected();
        doc.stroke_selection(RED);
        assert_eq!(painted(&doc), 12);
        assert_eq!(doc.active_cel().get(3, 3), Some(TRANSPARENT));
        doc.fill_selection([0, 0, 255, 9]);
        assert_eq!(painted(&doc), 16);
        // It does not mix with what was there.
        assert_eq!(doc.active_cel().get(2, 2), Some([0, 0, 255, 9]));
        doc.undo();
        assert_eq!(painted(&doc), 12);
        doc.undo();
        assert!(painted(&doc) == 0 && doc.selection().is_some());
    }

    #[test]
    fn only_where_drawing_is_possible() {
        let mut doc = selected();
        for change in [Document::toggle_layer_locked, Document::toggle_layer_visible] {
            change(&mut doc, 0);
            assert!(!doc.can_fill_selection());
            doc.fill_selection(RED);
            assert!(doc.active_cel().is_blank());
            change(&mut doc, 0);
        }
        assert!(doc.can_fill_selection());
        doc.select(None);
        assert!(!doc.can_fill_selection());
        doc.fill_selection(RED);
        doc.stroke_selection(RED);
        assert!(doc.active_cel().is_blank());
    }

    #[test]
    fn the_background_stays_solid() {
        let mut doc = selected();
        doc.set_background_color([0, 255, 0, 255]);
        doc.make_background(0);
        doc.fill_selection(TRANSPARENT);
        assert_eq!(painted(&doc), 64);
        doc.fill_selection([255, 0, 0, 128]);
        assert_eq!(doc.active_cel().get(3, 3).unwrap()[3], 255);
    }

    #[test]
    fn tilemaps_get_pixels_or_whole_tiles() {
        let mut doc = Document::new(32, 32);
        doc.add_tilemap(None, 8, 8);
        doc.select(doc.rectangle((4, 4), (11, 11)));
        doc.fill_selection(RED);
        assert_eq!((painted(&doc), doc.sprite().tilesets()[0].tiles().len()), (64, 5));
        doc.undo();
        assert_eq!((painted(&doc), doc.sprite().tilesets()[0].tiles().len()), (0, 1));
        doc.redo();

        doc.set_tile_mode(true);
        let tile = Tile { index: 1, ..Tile::EMPTY };
        doc.select_all();
        doc.stroke_selection(tile.to_pixel());
        let placed = |doc: &Document| doc.active_cel().pixels().iter().filter(|p| **p == tile.to_pixel()).count();
        // Without the four in the middle.
        assert_eq!(placed(&doc), 12);
        doc.fill_selection(tile.to_pixel());
        assert_eq!(placed(&doc), 16);
        doc.undo();
        assert_eq!(placed(&doc), 12);
    }
}
