//! Making a pixel more like those around it, for the blur tool.

use crate::{Color, Document, TRANSPARENT};

impl Document {
    /// The color at a position when it is mixed with the eight around it. With
    /// less than the full strength of 255, more of its own color stays. All of
    /// it goes by what was there before the stroke.
    pub(crate) fn blurred(&self, x: i32, y: i32, strength: u8) -> Option<Color> {
        let sprite = self.sprite();
        let own = sprite.resolve(self.under(x, y, false)?);
        let mut mix = Mix::default();
        mix.add(own, 9 * u32::from(255 - strength));
        let (right, bottom) = (sprite.width() as i32 - 1, sprite.height() as i32 - 1);
        for down in -1..=1 {
            for across in -1..=1 {
                // What is outside looks like the edge, unless the sprite repeats.
                let (x, y) = self.wrap_pixel((x + across, y + down));
                let near = self.under(x.clamp(0, right), y.clamp(0, bottom), false);
                mix.add(near.map_or(TRANSPARENT, |near| sprite.resolve(near)), u32::from(strength));
            }
        }
        Some(mix.color())
    }
}

/// The average of colors. The more transparent one is, the less it matters what
/// color it has.
#[derive(Default)]
struct Mix {
    colors: [u32; 3],
    alpha: u32,
    weight: u32,
}

impl Mix {
    fn add(&mut self, [r, g, b, alpha]: Color, weight: u32) {
        let solid = u32::from(alpha) * weight;
        for (sum, part) in self.colors.iter_mut().zip([r, g, b]) {
            *sum += u32::from(part) * solid;
        }
        self.alpha += solid;
        self.weight += weight;
    }

    fn color(&self) -> Color {
        // Rounded, as blurring again and again would make it darker otherwise.
        let divide = |sum: u32, by: u32| ((sum + by / 2) / by) as u8;
        let alpha = divide(self.alpha, self.weight.max(1));
        if alpha == 0 {
            return TRANSPARENT;
        }
        let [r, g, b] = self.colors.map(|sum| divide(sum, self.alpha));
        [r, g, b, alpha]
    }
}

#[cfg(test)]
mod tests {
    use crate::{Bounds, Color, Document, Ink, Selection, TRANSPARENT, Tiled};

    const BLACK: Color = [0, 0, 0, 255];
    const WHITE: Color = [255, 255, 255, 255];
    const RED: Color = [255, 0, 0, 255];

    fn at(doc: &Document, x: i32, y: i32) -> Color {
        doc.sprite().color_at(0, x, y).unwrap()
    }

    /// Black, with white from the fourth column on.
    fn halves() -> Document {
        let mut doc = Document::new(6, 3);
        for x in 0..6 {
            doc.line((x, 0), (x, 2), 1, if x < 3 { BLACK } else { WHITE });
        }
        doc.commit();
        doc
    }

    fn blur(doc: &mut Document, strength: u8) {
        doc.set_ink(Ink::Blur { strength });
        // The color does not matter.
        doc.line((0, 1), (5, 1), 1, TRANSPARENT);
        doc.line((5, 1), (0, 1), 1, RED);
        doc.commit();
    }

    fn row(doc: &Document) -> [u8; 6] {
        [0, 1, 2, 3, 4, 5].map(|x| at(doc, x, 1)[0])
    }

    #[test]
    fn edges_get_softer_once_for_each_stroke() {
        let mut doc = halves();
        blur(&mut doc, 255);
        assert_eq!(row(&doc), [0, 0, 85, 170, 255, 255]);
        // Only where the brush was.
        assert_eq!(at(&doc, 2, 0), BLACK);
        blur(&mut doc, 255);
        assert!(row(&doc)[1] > 0);
        doc.undo();
        doc.undo();
        assert_eq!(row(&doc), [0, 0, 0, 255, 255, 255]);

        blur(&mut doc, 128);
        assert_eq!(row(&doc), [0, 0, 43, 212, 255, 255]);
        doc.undo();
        doc.set_tiled(Tiled { x: true, y: false });
        blur(&mut doc, 255);
        assert_eq!(row(&doc), [85, 0, 85, 170, 255, 170]);
    }

    #[test]
    fn what_looks_the_same_stays() {
        let color = [201, 102, 53, 77];
        let mut doc = Document::new(4, 4);
        doc.flood_fill(0, 0, color);
        doc.commit();
        doc.set_ink(Ink::Blur { strength: 200 });
        assert!(!doc.write(0, 0, RED) && !doc.write(1, 1, RED));
    }

    #[test]
    fn transparent_pixels_do_not_change_the_color() {
        let mut doc = Document::new(5, 5);
        doc.stamp(2, 2, 1, RED);
        doc.commit();
        doc.select(Selection::rect(Bounds { x: 0, y: 0, width: 3, height: 5 }));
        doc.set_ink(Ink::Blur { strength: 255 });
        doc.stamp(2, 2, 5, RED);
        assert_eq!(at(&doc, 2, 2), [255, 0, 0, 28]);
        assert_eq!(at(&doc, 1, 1), [255, 0, 0, 28]);
        assert_eq!(at(&doc, 0, 2), TRANSPARENT);
        // It is not selected.
        assert_eq!(at(&doc, 3, 2), TRANSPARENT);
    }

    #[test]
    fn indexed_sprites_stay_within_the_palette() {
        let mut doc = Document::new(5, 5);
        doc.line((0, 0), (0, 4), 1, RED);
        doc.line((1, 0), (1, 4), 1, RED);
        doc.commit();
        doc.convert_to_indexed();
        let before = doc.sprite().clone();
        doc.set_ink(Ink::Blur { strength: 255 });
        doc.line((2, 0), (2, 4), 1, RED);
        doc.commit();
        // A third of it would be there, which is closer to nothing.
        assert_eq!(at(&doc, 2, 2), TRANSPARENT);
        doc.line((1, 0), (1, 4), 1, RED);
        assert_eq!(at(&doc, 1, 2), before.color_at(0, 1, 2).unwrap());
    }

    #[test]
    fn tiles_are_blurred_as_pixels_only() {
        let mut doc = Document::new(4, 2);
        doc.add_tilemap(None, 2, 2);
        doc.set_tile_mode(false);
        doc.stamp(1, 0, 1, RED);
        doc.commit();
        doc.set_ink(Ink::Blur { strength: 255 });
        doc.set_tile_mode(true);
        assert!(!doc.write(1, 0, RED));
        doc.set_tile_mode(false);
        assert!(doc.write(1, 0, RED));
    }
}
