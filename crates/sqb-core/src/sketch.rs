//! Artwork that can still change, such as text that is being typed. It is on
//! the active layer already, but not in the undo history.

use crate::{BlendMode, Color, Document, Pixel, Sprite, TRANSPARENT, blend::blend};

impl Document {
    /// Puts colors on top of the active layer, in place of those from the last
    /// time. They stay with the next commit. The ink makes no difference.
    pub fn sketch(&mut self, pixels: impl IntoIterator<Item = ((i32, i32), Color)>) {
        if self.sketching {
            self.cancel_stroke();
        } else {
            self.commit();
        }
        if !self.can_draw() || self.places_tiles() {
            return;
        }
        self.remember_before();
        for (at, color) in pixels {
            let (x, y) = self.wrap_pixel(at);
            let Some(under) = self.under(x, y, false) else {
                continue;
            };
            let sprite = self.sprite();
            let mixed = blend(sprite.resolve(under), color, 255, BlendMode::Normal);
            let after = sprite.pixel_like(mixed, under);
            self.replace(x, y, after);
        }
        self.sketching = true;
    }

    /// Whether there is a sketch that nothing has been done with yet.
    pub fn is_sketching(&self) -> bool {
        self.sketching
    }

    pub fn cancel_sketch(&mut self) {
        if self.sketching {
            self.cancel_stroke();
            self.commit();
        }
    }
}

impl Sprite {
    /// What comes closest to a mixed color. It stays as it was `before` if that
    /// looks the same, as several entries of the palette may.
    pub(crate) fn pixel_like(&self, color: Color, before: Pixel) -> Pixel {
        if color == self.resolve(before) {
            return before;
        }
        let closest = self.pixel_for(color, None);
        // Palettes rarely have colors for what is only there in part.
        let faint = self.is_indexed() && u32::from(color[3]) * 2 < u32::from(self.resolve(closest)[3]);
        if faint { TRANSPARENT } else { closest }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RED: Color = [255, 0, 0, 255];
    const BLUE: Color = [0, 0, 255, 255];
    const FAINT_BLUE: Color = [0, 0, 255, 128];

    fn row(doc: &Document) -> Vec<Color> {
        (0..4).map(|x| doc.sprite().color_at(0, x, 0).unwrap()).collect()
    }

    fn red() -> Document {
        let mut doc = Document::new(4, 1);
        doc.line((0, 0), (1, 0), 1, RED);
        doc.commit();
        doc
    }

    #[test]
    fn sketches_replace_each_other() {
        let mut doc = red();
        let before = row(&doc);
        doc.sketch([((0, 0), BLUE), ((3, 0), BLUE), ((9, 9), BLUE)]);
        assert_eq!(row(&doc), [BLUE, RED, TRANSPARENT, BLUE]);
        for _ in 0..3 {
            doc.sketch([((1, 0), FAINT_BLUE), ((2, 0), FAINT_BLUE)]);
            assert_eq!(row(&doc), [RED, [127, 0, 128, 255], FAINT_BLUE, TRANSPARENT]);
        }
        assert!(doc.is_sketching());
        doc.commit();
        assert!(!doc.is_sketching());
        // All in one step.
        doc.undo();
        assert_eq!(row(&doc), before);

        doc.sketch([((3, 0), BLUE)]);
        doc.cancel_sketch();
        assert_eq!(row(&doc), before);
        assert!(!doc.is_sketching() && doc.can_redo());
    }

    #[test]
    fn indexed_sprites_leave_out_what_is_faint() {
        let mut doc = red();
        doc.convert_to_indexed();
        doc.sketch([((1, 0), [255, 0, 0, 60]), ((2, 0), [255, 0, 0, 60]), ((3, 0), [255, 0, 0, 200])]);
        let after = row(&doc);
        assert_eq!((after[1], after[2], after[3]), (after[0], TRANSPARENT, after[0]));
    }

    #[test]
    fn sketches_on_tilemaps() {
        let mut doc = Document::new(4, 2);
        doc.add_tilemap(None, 2, 2);
        doc.set_tile_mode(false);
        doc.commit();
        for x in [0, 1, 3] {
            doc.sketch([((x, 0), RED)]);
            let expected: Vec<_> = (0..4).map(|i| if i == x { RED } else { TRANSPARENT }).collect();
            assert_eq!(row(&doc), expected);
        }
        doc.commit();
        doc.undo();
        assert_eq!(row(&doc), [TRANSPARENT; 4]);
        // Tiles are not made of colors.
        doc.set_tile_mode(true);
        doc.sketch([((0, 0), RED)]);
        assert!(!doc.is_sketching());
    }
}
