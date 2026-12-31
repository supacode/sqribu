//! Moving pixels around at random, for the jumble tool.

use std::collections::HashMap;

use crate::{Document, Ink, Pixel, symmetry::Mirror};

/// One of so many times, a pixel is dragged along with the brush.
const DRAGGED: u64 = 4;

/// What the brush does at one place of a stroke. All pixels move at once.
#[derive(Default)]
pub(crate) struct Jumbling {
    /// Where the brush is, and which way it went. `None` before the first place.
    step: Option<((i32, i32), (i32, i32))>,
    /// What there was at this step before pixels moved.
    before: HashMap<(i32, i32), Pixel>,
    mirrors: Vec<Mirror>,
}

impl Document {
    /// Says where the brush is used next. Returns `false` if jumbling has been
    /// there just now: strokes go on where they have ended.
    pub(crate) fn jumble_at(&mut self, at: (i32, i32)) -> bool {
        if !matches!(self.ink(), Ink::Jumble { .. }) {
            return true;
        }
        let way = match self.inking.jumbling.step {
            Some((last, _)) if last == at => return false,
            Some((last, _)) => ((at.0 - last.0).signum(), (at.1 - last.1).signum()),
            None => (0, 0),
        };
        self.inking.steps += 1;
        self.inking.jumbling = Jumbling {
            step: Some((at, way)),
            before: HashMap::new(),
            mirrors: self.mirrors(),
        };
        true
    }

    /// The pixel that moves to a position: one of those around it, or its own.
    /// Mirror images move alike.
    pub(crate) fn jumbled(&mut self, x: i32, y: i32, strength: u8) -> Option<Pixel> {
        if self.places_tiles() {
            return None;
        }
        let own = self.under(x, y, true)?;
        let Jumbling { step, before, mirrors } = &mut self.inking.jumbling;
        let own = *before.entry((x, y)).or_insert(own);
        let (at, way) = step.unwrap_or_default();

        // Of the position and its images, the one that the pointer is at decides.
        let images = mirrors.iter().map(|mirror| (mirror.inverse().position((x, y)), *mirror));
        let far = |(x, y): (i32, i32)| (x - at.0).pow(2) + (y - at.1).pow(2);
        let (image, mirror) = images.min_by_key(|(image, _)| (far(*image), *image))?;
        let random = scatter(self.inking.steps, image);
        if (random >> 40) % 255 >= u64::from(strength) {
            return Some(own);
        }
        let mut from = (image.0 + (random % 3) as i32 - 1, image.1 + (random / 3 % 3) as i32 - 1);
        if (random >> 32).is_multiple_of(DRAGGED) {
            from = (from.0 - way.0, from.1 - way.1);
        }

        // What is outside looks like the edge, unless the sprite repeats.
        let (x, y) = self.wrap_pixel(mirror.position(from));
        let sprite = self.sprite();
        let from = (x.clamp(0, sprite.width() as i32 - 1), y.clamp(0, sprite.height() as i32 - 1));
        let moved = self.inking.jumbling.before.get(&from).copied();
        moved.or_else(|| self.under(from.0, from.1, true))
    }
}

/// A random number that is always the same for a step and a position, by
/// Sebastiano Vigna's splitmix.
fn scatter(step: u64, (x, y): (i32, i32)) -> u64 {
    let place = u64::from(x as u32) << 32 | u64::from(y as u32);
    let mut mixed = place;
    for add in [step, 0] {
        mixed = mixed.wrapping_add(add).wrapping_add(0x9E37_79B9_7F4A_7C15);
        mixed = (mixed ^ (mixed >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        mixed = (mixed ^ (mixed >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        mixed ^= mixed >> 31;
    }
    mixed
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Bounds, Color, Selection, Symmetry, TRANSPARENT, Tiled};

    const RED: Color = [255, 0, 0, 255];
    const BLUE: Color = [0, 0, 255, 255];

    fn colors(doc: &Document) -> Vec<Color> {
        let (width, height) = (doc.sprite().width() as i32, doc.sprite().height() as i32);
        let all = (0..height).flat_map(|y| (0..width).map(move |x| (x, y)));
        all.map(|(x, y)| doc.sprite().color_at(0, x, y).unwrap()).collect()
    }

    /// Red, with blue from the middle on.
    fn halves(size: u32) -> Document {
        let mut doc = Document::new(size, size);
        doc.flood_fill(0, 0, RED);
        let (middle, size) = (size as i32 / 2, size as i32);
        doc.fill(Bounds { x: middle, y: 0, width: size - middle, height: size }, BLUE);
        doc.commit();
        doc
    }

    #[test]
    fn pixels_move_without_new_colors() {
        let mut doc = halves(16);
        let before = colors(&doc);
        doc.set_ink(Ink::Jumble { strength: 255 });
        doc.stamp(8, 8, 8, TRANSPARENT);
        let once = colors(&doc);
        assert_ne!(once, before);
        assert!(once.iter().all(|color| [RED, BLUE].contains(color)));
        for (i, (old, new)) in before.iter().zip(&once).enumerate() {
            // One step takes them no further than to the next pixel.
            let near = [7, 8].contains(&(i % 16)) && (4..12).contains(&(i / 16));
            assert!(near || old == new, "{i}");
        }
        // Nothing more happens at the same place.
        doc.stamp(8, 8, 8, TRANSPARENT);
        assert_eq!(colors(&doc), once);
        // Unlike when going on.
        doc.stamp(8, 9, 8, TRANSPARENT);
        assert_ne!(colors(&doc), once);
        doc.commit();
        doc.undo();
        assert_eq!(colors(&doc), before);
    }

    #[test]
    fn less_strength_moves_less() {
        let moved = |strength| {
            let mut doc = halves(64);
            let before = colors(&doc);
            doc.set_ink(Ink::Jumble { strength });
            doc.stamp(32, 32, 64, RED);
            colors(&doc).iter().zip(&before).filter(|(new, old)| new != old).count()
        };
        assert_eq!(moved(0), 0);
        assert!(moved(80) > 0 && moved(80) * 2 < moved(255), "{} {}", moved(80), moved(255));
    }

    #[test]
    fn colors_are_dragged_along() {
        let reds = |from, to| {
            let mut doc = halves(48);
            doc.set_ink(Ink::Jumble { strength: 255 });
            doc.line(from, to, 12, RED);
            colors(&doc).iter().filter(|color| **color == RED).count()
        };
        let half = 48 * 24;
        let (right, left) = (reds((10, 24), (38, 24)), reds((38, 24), (10, 24)));
        assert!(right > half + 10 && left < half - 10, "{right} {left}");
    }

    #[test]
    fn mirror_images_move_alike() {
        let mut doc = Document::new(16, 16);
        for i in 0..16 {
            doc.stamp(i, (i * 7) % 16, 1, if i % 2 == 0 { RED } else { BLUE });
            doc.stamp(15 - i, (i * 7) % 16, 1, if i % 2 == 0 { RED } else { BLUE });
        }
        doc.set_symmetry(Symmetry { left_right: true, ..Default::default() });
        // Once more, as some of them were on top of others.
        for y in 0..16 {
            doc.stamp(3, y, 1, RED);
            doc.fill(Bounds { x: 0, y, width: 3, height: 1 }, if y % 2 == 0 { BLUE } else { TRANSPARENT });
        }
        let symmetric = |doc: &Document| colors(doc).chunks(16).all(|row| row.iter().eq(row.iter().rev()));
        doc.fill(Bounds { x: 4, y: 0, width: 4, height: 16 }, TRANSPARENT);
        doc.commit();
        assert!(symmetric(&doc));
        let before = colors(&doc);
        doc.set_ink(Ink::Jumble { strength: 255 });
        // Also where the brush meets its image.
        doc.line((2, 2), (9, 12), 6, RED);
        assert_ne!(colors(&doc), before);
        assert!(symmetric(&doc));
    }

    #[test]
    fn selections_edges_and_tiled_mode() {
        let mut doc = halves(8);
        doc.select(Selection::rect(Bounds { x: 0, y: 0, width: 4, height: 8 }));
        doc.set_ink(Ink::Jumble { strength: 255 });
        doc.stamp(0, 4, 4, RED);
        // What is outside is not transparent.
        assert_eq!(colors(&doc), colors(&halves(8)));
        doc.commit();
        doc.set_tiled(Tiled { x: true, y: true });
        doc.stamp(0, 4, 4, RED);
        let after = colors(&doc);
        assert!((0..8).any(|y| after[y * 8] == BLUE));
        assert!((0..8).all(|y| after[y * 8 + 7] == BLUE));
    }

    #[test]
    fn indexed_sprites_and_tiles() {
        let mut doc = halves(8);
        doc.convert_to_indexed();
        let known = colors(&doc);
        doc.set_ink(Ink::Jumble { strength: 255 });
        doc.line((1, 4), (6, 4), 4, RED);
        assert_ne!(colors(&doc), known);
        assert!(colors(&doc).iter().all(|color| known.contains(color)));

        let mut doc = Document::new(8, 8);
        doc.add_tilemap(None, 4, 4);
        doc.set_tile_mode(false);
        doc.line((3, 0), (3, 7), 1, RED);
        doc.commit();
        let before = colors(&doc);
        doc.set_ink(Ink::Jumble { strength: 255 });
        doc.set_tile_mode(true);
        doc.stamp(0, 0, 2, RED);
        assert_eq!(colors(&doc), before);
        doc.set_tile_mode(false);
        doc.line((3, 1), (3, 6), 4, RED);
        doc.commit();
        assert_ne!(colors(&doc), before);
        doc.undo();
        assert_eq!(colors(&doc), before);
    }
}
