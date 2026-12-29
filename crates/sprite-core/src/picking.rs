//! What the eyedropper takes from the colour it finds.

use crate::{Color, Sprite};

/// Which part of a found colour replaces the one there was.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Picking {
    #[default]
    ColorAndAlpha,
    /// Keeps the alpha there was.
    Color,
    /// Keeps the colour there was.
    Alpha,
    GrayAndAlpha,
    /// Keeps the alpha there was.
    Gray,
    /// The palette entry that looks most like it.
    Closest,
}

impl Picking {
    pub const ALL: [Self; 6] = [
        Self::ColorAndAlpha,
        Self::Color,
        Self::Alpha,
        Self::GrayAndAlpha,
        Self::Gray,
        Self::Closest,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::ColorAndAlpha => "Color and opacity",
            Self::Color => "Color",
            Self::Alpha => "Opacity",
            Self::GrayAndAlpha => "Gray and opacity",
            Self::Gray => "Gray",
            Self::Closest => "Closest in palette",
        }
    }
}

/// A colour, and the palette entry it is from, if any.
type Entry = (Color, Option<usize>);

impl Sprite {
    /// What `current` becomes when `found` is picked. Where there is nothing, there
    /// is no colour to take either, only its alpha.
    pub fn picked(&self, picking: Picking, found: Entry, current: Entry) -> Entry {
        let (color, index) = found;
        let [r, g, b, alpha] = color;
        let [old_r, old_g, old_b, old_alpha] = current.0;
        // Halfway between the strongest and the weakest channel.
        let gray = r.max(g).max(b).midpoint(r.min(g).min(b));
        let (color, index) = match picking {
            Picking::ColorAndAlpha => found,
            Picking::Alpha => ([old_r, old_g, old_b, alpha], current.1),
            Picking::GrayAndAlpha => ([gray, gray, gray, alpha], None),
            _ if alpha == 0 => return current,
            Picking::Color => ([r, g, b, old_alpha], index),
            Picking::Gray => ([gray, gray, gray, old_alpha], None),
            Picking::Closest => match self.closest_entry(color, index) {
                Some(closest) => (self.palette()[closest], Some(closest)),
                None => return current,
            },
        };
        (color, index.filter(|i| self.palette().get(*i) == Some(&color)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Document, TRANSPARENT};

    const FOUND: Color = [200, 100, 50, 128];
    const OLD: Color = [10, 20, 30, 255];

    fn with_palette(colors: &[Color]) -> Document {
        let mut doc = Document::new(4, 4);
        doc.set_palette(colors, false);
        doc
    }

    #[test]
    fn takes_the_chosen_part() {
        let doc = with_palette(&[OLD]);
        let pick = |picking, found| doc.sprite().picked(picking, (found, None), (OLD, Some(0)));
        for (picking, color) in [
            (Picking::ColorAndAlpha, FOUND),
            (Picking::Color, [200, 100, 50, 255]),
            (Picking::Alpha, [10, 20, 30, 128]),
            (Picking::GrayAndAlpha, [125, 125, 125, 128]),
            (Picking::Gray, [125, 125, 125, 255]),
        ] {
            assert_eq!(pick(picking, FOUND), (color, None), "{picking:?}");
        }
        // The same alpha as before does not change anything.
        assert_eq!(pick(Picking::Alpha, [1, 2, 3, 255]), (OLD, Some(0)));
    }

    #[test]
    fn nothing_has_no_color() {
        let doc = with_palette(&[TRANSPARENT, OLD]);
        let pick = |picking| doc.sprite().picked(picking, (TRANSPARENT, None), (OLD, Some(1)));
        for picking in [Picking::Color, Picking::Gray, Picking::Closest] {
            assert_eq!(pick(picking), (OLD, Some(1)), "{picking:?}");
        }
        assert_eq!(pick(Picking::ColorAndAlpha).0, TRANSPARENT);
        assert_eq!(pick(Picking::Alpha), ([10, 20, 30, 0], None));
    }

    #[test]
    fn closest_palette_entry() {
        let (red, blue) = ([250, 0, 0, 255], [0, 0, 250, 255]);
        let doc = with_palette(&[TRANSPARENT, blue, red, red]);
        let pick = |found| doc.sprite().picked(Picking::Closest, found, (OLD, None));
        assert_eq!(pick(([200, 40, 40, 255], None)), (red, Some(2)));
        // Of equal ones, it is the one that was used.
        assert_eq!(pick((red, Some(3))), (red, Some(3)));
        // Dark ones do not become transparent.
        let white = [255; 4];
        let light = with_palette(&[TRANSPARENT, white]);
        let picked = light.sprite().picked(Picking::Closest, ([0, 0, 5, 255], None), (OLD, None));
        assert_eq!(picked, (white, Some(1)));
    }
}
