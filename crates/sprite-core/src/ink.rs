//! How what is drawn goes together with what is there.

use std::{collections::HashMap, sync::Arc};

use crate::{
    BlendMode, Color, Document, Pixel, Sprite, TRANSPARENT,
    blend::blend,
    document::State,
    jumbling::Jumbling,
};

/// What drawing does to a pixel. Tiles are always replaced.
///
/// All but jumbling go by what was there before the stroke, so going over something
/// twice without letting go does not change it further.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Ink {
    /// Replaces it, along with its transparency.
    #[default]
    Copy,
    /// Blends with it. A color that is fully transparent erases. In indexed
    /// sprites, it replaces the index.
    Simple,
    /// Blends with it, after making the color fainter by the opacity.
    Compose { opacity: u8 },
    /// The same, but it stays as transparent as it was.
    LockAlpha { opacity: u8 },
    /// Goes to the next one in a list of colors instead of using the color that
    /// is drawn with, or `back` to the one before. Other colors stay.
    Shade { colors: Arc<[Color]>, back: bool },
    /// Replaces only what looks like a color.
    Replace { color: Color },
    /// Mixes it with the pixels around it instead of using the color that is
    /// drawn with. Tiles stay.
    Blur { strength: u8 },
    /// Moves the pixels around it there at random, again at every place that
    /// the stroke goes to. Tiles stay.
    Jumble { strength: u8 },
}

/// What there was when a stroke began, and what became of it.
#[derive(Default)]
pub(crate) struct Inking {
    ink: Ink,
    before: Option<Box<State>>,
    /// For pixels and what was drawn on them. Finding the closest color of a
    /// palette takes long.
    known: HashMap<(Pixel, Pixel), Pixel>,
    pub(crate) jumbling: Jumbling,
    /// How often anything was jumbled, which makes each time different.
    pub(crate) steps: u64,
}

impl Inking {
    /// Has the next stroke start with what is there then.
    pub(crate) fn finish(&mut self) {
        self.before = None;
        self.known.clear();
        self.jumbling = Jumbling::default();
    }
}

impl Document {
    /// Changes what drawing does from now on. Without calling this, it replaces
    /// pixels.
    pub fn set_ink(&mut self, ink: Ink) {
        self.commit();
        self.inking.ink = ink;
    }

    pub(crate) fn ink(&self) -> &Ink {
        &self.inking.ink
    }

    /// Has the stroke go by what is there now, unless it has begun already.
    pub(crate) fn remember_before(&mut self) {
        if self.inking.before.is_none() {
            self.inking.before = Some(Box::new(self.state.clone()));
        }
    }

    /// What is below something to be drawn: what was there before the stroke,
    /// or `on_top` of it, what is there by now.
    pub(crate) fn under(&self, x: i32, y: i32, on_top: bool) -> Option<Pixel> {
        let before = self.inking.before.as_deref().filter(|_| !on_top);
        before.unwrap_or(&self.state).read(false, x, y)
    }

    /// Makes a pixel more transparent.
    pub(crate) fn fade(&mut self, x: i32, y: i32, by: u8, on_top: bool) {
        self.remember_before();
        let Some(under) = self.under(x, y, on_top) else {
            return;
        };
        let left = (u32::from(under[3]) * u32::from(255 - by) + 127) / 255;
        let after = match left {
            0 => TRANSPARENT,
            _ if self.sprite().is_indexed() && by < 128 => under,
            _ if self.sprite().is_indexed() => TRANSPARENT,
            _ => [under[0], under[1], under[2], left as u8],
        };
        self.replace(x, y, after);
    }

    /// Whether the ink has to know what was there before.
    fn mixes(&self, pixel: Pixel) -> bool {
        if self.places_tiles() {
            return false;
        }
        match self.inking.ink {
            Ink::Copy => false,
            Ink::Simple => !self.sprite().is_indexed() && !matches!(pixel[3], 0 | 255),
            Ink::Compose { opacity: 255 } => self.sprite().resolve(pixel)[3] != 255,
            _ => true,
        }
    }

    /// What drawing a pixel somewhere turns into. `None` outside of the sprite.
    pub(crate) fn inked(&mut self, x: i32, y: i32, pixel: Pixel, on_top: bool) -> Option<Pixel> {
        if let Ink::Blur { strength } = self.inking.ink {
            return self.blur(x, y, strength);
        }
        if let Ink::Jumble { strength } = self.inking.ink {
            return self.jumbled(x, y, strength);
        }
        if !self.mixes(pixel) {
            return Some(pixel);
        }
        self.remember_before();
        // Shading is one step for each stroke.
        let on_top = on_top && !matches!(self.inking.ink, Ink::Shade { .. });
        let before = self.under(x, y, on_top)?;
        let ink = &self.inking.ink;
        // Blending is faster than looking it up.
        if !self.state.sprite.is_indexed() && !matches!(ink, Ink::Shade { .. }) {
            return Some(ink.apply(&self.state.sprite, before, pixel));
        }
        let sprite = &self.state.sprite;
        let known = self.inking.known.entry((before, pixel));
        Some(*known.or_insert_with(|| ink.apply(sprite, before, pixel)))
    }

    /// What blurring turns a pixel into.
    fn blur(&mut self, x: i32, y: i32, strength: u8) -> Option<Pixel> {
        if self.places_tiles() {
            return None;
        }
        self.remember_before();
        let before = self.under(x, y, false)?;
        let color = self.blurred(x, y, strength)?;
        let sprite = &self.state.sprite;
        // Several entries of the palette may look the same.
        if color == sprite.resolve(before) {
            return Some(before);
        }
        if !sprite.is_indexed() {
            return Some(color);
        }
        let known = self.inking.known.entry((before, color));
        Some(*known.or_insert_with(|| {
            let closest = sprite.pixel_for(color, None);
            // Otherwise, everything would grow into what is next to it.
            let faint = u32::from(color[3]) * 2 < u32::from(sprite.resolve(closest)[3]);
            if faint { TRANSPARENT } else { closest }
        }))
    }

    /// Goes on with a stroke even though part of it has just been committed.
    pub(crate) fn keep_inking<T>(&mut self, change: impl FnOnce(&mut Self) -> T) -> T {
        let before = self.inking.before.take();
        let jumbling = std::mem::take(&mut self.inking.jumbling);
        let result = change(self);
        self.inking.before = before;
        self.inking.jumbling = jumbling;
        result
    }
}

impl Ink {
    /// Whether it matters which color is drawn with.
    pub(crate) fn uses_color(&self) -> bool {
        !matches!(self, Self::Shade { .. } | Self::Blur { .. } | Self::Jumble { .. })
    }

    fn apply(&self, sprite: &Sprite, before: Pixel, pixel: Pixel) -> Pixel {
        let (under, color) = (sprite.resolve(before), sprite.resolve(pixel));
        let after = match self {
            Self::Copy => return pixel,
            // Not without what is around it.
            Self::Blur { .. } | Self::Jumble { .. } => return before,
            Self::Simple => blend(under, color, 255, BlendMode::Normal),
            Self::Compose { opacity } => blend(under, color, *opacity, BlendMode::Normal),
            Self::Replace { color } => {
                let same = under == *color || (under[3] == 0 && color[3] == 0);
                return if same { pixel } else { before };
            }
            Self::LockAlpha { .. } if under[3] == 0 => under,
            Self::LockAlpha { opacity } => {
                let [r, g, b, _] = blend(under, color, *opacity, BlendMode::Normal);
                [r, g, b, under[3]]
            }
            Self::Shade { colors, back } => {
                let Some(at) = colors.iter().position(|color| *color == under) else {
                    return before;
                };
                let next = if *back { at.checked_sub(1) } else { Some(at + 1) };
                next.and_then(|next| colors.get(next)).copied().unwrap_or(under)
            }
        };
        // Several entries of the palette may look the same.
        if after == under {
            return before;
        }
        if after[3] == 0 { TRANSPARENT } else { sprite.pixel_for(after, None) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Bounds, Symmetry};

    const RED: Color = [255, 0, 0, 255];
    const BLUE: Color = [0, 0, 255, 255];
    const FAINT_BLUE: Color = [0, 0, 255, 128];
    /// Red with half of it covered by blue.
    const MIXED: Color = [127, 0, 128, 255];

    fn at(doc: &Document, x: u32) -> Color {
        doc.sprite().color_at(0, x as i32, 0).unwrap_or(TRANSPARENT)
    }

    /// Red on the left, nothing on the right.
    fn half_red() -> Document {
        let mut doc = Document::new(4, 1);
        doc.line((0, 0), (1, 0), 1, RED);
        doc.commit();
        doc
    }

    fn drawn(ink: Ink, color: Color) -> [Color; 2] {
        let mut doc = half_red();
        doc.set_ink(ink);
        doc.line((0, 0), (3, 0), 1, color);
        // Going back does not add to it.
        doc.line((3, 0), (0, 0), 1, color);
        doc.commit();
        assert_eq!((at(&doc, 0), at(&doc, 3)), (at(&doc, 1), at(&doc, 2)));
        let result = [at(&doc, 0), at(&doc, 3)];
        // Nothing to undo if it did not change anything.
        if result != [RED, TRANSPARENT] {
            doc.undo();
        }
        assert_eq!([at(&doc, 0), at(&doc, 3)], [RED, TRANSPARENT]);
        result
    }

    #[test]
    fn inks_on_something_and_on_nothing() {
        assert_eq!(drawn(Ink::Copy, FAINT_BLUE), [FAINT_BLUE; 2]);
        assert_eq!(drawn(Ink::Simple, FAINT_BLUE), [MIXED, FAINT_BLUE]);
        assert_eq!(drawn(Ink::Simple, BLUE), [BLUE; 2]);
        assert_eq!(drawn(Ink::Simple, TRANSPARENT), [TRANSPARENT; 2]);
        let compose = |opacity| Ink::Compose { opacity };
        assert_eq!(drawn(compose(255), BLUE), [BLUE; 2]);
        assert_eq!(drawn(compose(128), BLUE), [MIXED, FAINT_BLUE]);
        assert_eq!(drawn(compose(255), TRANSPARENT), [RED, TRANSPARENT]);
        assert_eq!(drawn(Ink::LockAlpha { opacity: 255 }, BLUE), [BLUE, TRANSPARENT]);
        assert_eq!(drawn(Ink::LockAlpha { opacity: 128 }, BLUE), [MIXED, TRANSPARENT]);
    }

    #[test]
    fn replacing_one_color() {
        assert_eq!(drawn(Ink::Replace { color: RED }, BLUE), [BLUE, TRANSPARENT]);
        assert_eq!(drawn(Ink::Replace { color: RED }, FAINT_BLUE), [FAINT_BLUE, TRANSPARENT]);
        assert_eq!(drawn(Ink::Replace { color: BLUE }, FAINT_BLUE), [RED, TRANSPARENT]);
        // It does not matter which color has been made transparent.
        assert_eq!(drawn(Ink::Replace { color: [9, 9, 9, 0] }, BLUE), [RED, BLUE]);

        let mut doc = half_red();
        doc.convert_to_indexed();
        doc.set_ink(Ink::Replace { color: RED });
        let blue = doc.sprite().pixel_for(BLUE, None);
        let shown = doc.sprite().resolve(blue);
        doc.line((0, 0), (3, 0), 1, blue);
        assert_eq!([at(&doc, 0), at(&doc, 3)], [shown, TRANSPARENT]);
    }

    #[test]
    fn locked_alpha_stays() {
        let mut doc = Document::new(1, 1);
        doc.stamp(0, 0, 1, [255, 0, 0, 100]);
        doc.set_ink(Ink::LockAlpha { opacity: 255 });
        doc.stamp(0, 0, 1, BLUE);
        assert_eq!(at(&doc, 0)[3], 100);
        assert!(at(&doc, 0)[2] > 200);
    }

    #[test]
    fn each_stroke_adds_to_the_last() {
        let mut doc = half_red();
        doc.set_ink(Ink::Compose { opacity: 128 });
        for expected in [128, 192, 224] {
            // The mirror image covers the same pixels.
            doc.set_symmetry(Symmetry { top_bottom: true, ..Default::default() });
            doc.stamp(0, 0, 1, BLUE);
            doc.stamp(0, 0, 1, BLUE);
            doc.commit();
            assert!(at(&doc, 0)[2].abs_diff(expected) <= 2, "{:?}", at(&doc, 0));
        }
        // Shapes are drawn again and again while the pointer moves.
        let before = at(&doc, 0);
        for _ in 0..3 {
            doc.cancel_stroke();
            doc.stamp(0, 0, 1, RED);
        }
        doc.cancel_stroke();
        assert_eq!(at(&doc, 0), before);
    }

    #[test]
    fn shading() {
        let shades = [[10, 0, 0, 255], [20, 0, 0, 255], [30, 0, 0, 255]];
        let ink = |back| Ink::Shade { colors: Arc::from(shades), back };
        let mut doc = Document::new(5, 1);
        for (x, color) in shades.into_iter().chain([RED]).enumerate() {
            doc.stamp(x as i32, 0, 1, color);
        }
        doc.commit();
        let colors = |doc: &Document| [0, 1, 2, 3, 4].map(|x| at(doc, x)[0]);
        doc.set_ink(ink(false));
        // Only one step, however often it goes over them.
        doc.line((0, 0), (4, 0), 1, BLUE);
        doc.line((4, 0), (0, 0), 3, BLUE);
        doc.commit();
        assert_eq!(colors(&doc), [20, 30, 30, 255, 0]);
        doc.set_ink(ink(true));
        doc.line((0, 0), (4, 0), 1, BLUE);
        assert_eq!(colors(&doc), [10, 20, 20, 255, 0]);
        assert_eq!(at(&doc, 4), TRANSPARENT);
    }

    #[test]
    fn indexed_sprites_use_the_closest_color() {
        let mut doc = half_red();
        doc.convert_to_indexed();
        // Changed one by one, which does not merge those that look the same.
        for (i, color) in [RED, BLUE, [130, 0, 130, 255], RED].into_iter().enumerate() {
            doc.set_palette_color(i + 1, color);
        }
        doc.stamp(0, 0, 1, doc.sprite().pixel_for(RED, Some(1)));
        doc.stamp(1, 0, 1, doc.sprite().pixel_for(RED, Some(1)));
        doc.commit();
        let index = |doc: &Document, x| doc.sprite().index_at(0, 0, x, 0);
        let pixel = |doc: &Document, i: usize| doc.sprite().pixel_for(doc.sprite().palette()[i], Some(i));
        assert_eq!(index(&doc, 0), Some(1));
        doc.set_ink(Ink::Compose { opacity: 128 });
        let blue = pixel(&doc, 2);
        doc.stamp(0, 0, 1, blue);
        doc.commit();
        assert_eq!(index(&doc, 0), Some(3));

        // This ink goes by the index.
        doc.set_ink(Ink::Simple);
        let red = pixel(&doc, 4);
        doc.stamp(1, 0, 1, red);
        assert_eq!(index(&doc, 1), Some(4));
        // It stays the second one if it already looks like that.
        doc.set_ink(Ink::LockAlpha { opacity: 255 });
        let first = pixel(&doc, 1);
        doc.stamp(1, 0, 1, first);
        assert_eq!(index(&doc, 1), Some(4));
    }

    #[test]
    fn pixels_of_tiles_are_blended_once() {
        let mut doc = Document::new(4, 2);
        doc.add_tilemap(None, 2, 2);
        doc.set_tile_mode(false);
        doc.draw_shape(crate::Shape::Rectangle, (0, 0), (1, 1), 1, true, RED);
        doc.commit();
        // The same tile twice.
        doc.set_tile_mode(true);
        let tile = doc.active_cel().get(0, 0).unwrap();
        doc.stamp(1, 0, 1, tile);
        doc.set_tile_mode(false);
        doc.set_ink(Ink::Compose { opacity: 128 });
        doc.line((0, 0), (3, 0), 1, BLUE);
        doc.line((3, 0), (0, 0), 1, BLUE);
        doc.commit();
        assert_eq!([0, 1, 2, 3].map(|x| at(&doc, x)), [MIXED; 4]);
        doc.undo();
        assert_eq!([0, 1, 2, 3].map(|x| at(&doc, x)), [RED; 4]);
        doc.select(Some(crate::Selection::rect(Bounds::around((0, 0), (0, 0))).unwrap()));
        doc.line((0, 0), (3, 0), 1, BLUE);
        assert_eq!([0, 1, 2, 3].map(|x| at(&doc, x)), [MIXED, RED, MIXED, RED]);
    }
}
