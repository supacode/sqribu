//! What the eyedropper takes from the colour it finds.

use crate::{Color, Pixel, Sprite, TRANSPARENT};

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
            Self::ColorAndAlpha => t!("core.picking.color_and_opacity"),
            Self::Color => t!("core.picking.color"),
            Self::Alpha => t!("core.picking.opacity"),
            Self::GrayAndAlpha => t!("core.picking.gray_and_opacity"),
            Self::Gray => t!("core.picking.gray"),
            Self::Closest => t!("core.picking.closest_in_palette"),
        }
    }
}

/// Where the eyedropper looks for a colour.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PickSource {
    /// The artwork as it looks, which leaves out references.
    #[default]
    AllLayers,
    /// The plain pixels of one layer, whatever its opacity, and even if it is hidden.
    CurrentLayer,
    /// The topmost visible reference that has something there, or the artwork
    /// if there are no visible references.
    Reference,
}

impl PickSource {
    pub const ALL: [Self; 3] = [Self::AllLayers, Self::CurrentLayer, Self::Reference];

    pub fn name(self) -> &'static str {
        match self {
            Self::AllLayers => t!("core.picking.all_layers"),
            Self::CurrentLayer => t!("core.picking.current_layer"),
            Self::Reference => t!("core.picking.reference_layer"),
        }
    }
}

/// A colour, and the palette entry it is from, if any.
type Entry = (Color, Option<usize>);

impl Sprite {
    /// The colour at a position. That has fractions of a pixel, as references can
    /// have finer ones. `None` next to the sprite, and for groups.
    pub fn find_color(&self, source: PickSource, layer: usize, frame: usize, at: (f64, f64)) -> Option<Entry> {
        let (x, y) = (at.0.floor() as i32, at.1.floor() as i32);
        if !self.contains(x, y) {
            return None;
        }
        let of_layer = |index: usize| {
            let pixel = if self.layers[index].is_reference() {
                self.reference_pixel(index, frame, at)
            } else {
                self.pixel_at(index, frame, x, y)
            };
            let pixel = pixel.unwrap_or(TRANSPARENT);
            let index = (self.is_indexed() && pixel[3] != 0).then_some(pixel[0].into());
            (self.resolve_in(self.palette_of(frame), pixel), index)
        };
        let shown = |index: &usize| self.layers[*index].is_reference() && self.is_visible(*index);
        match source {
            PickSource::CurrentLayer => (!self.layers[layer].is_group()).then(|| of_layer(layer)),
            PickSource::Reference if (0..self.layers.len()).any(|index| shown(&index)) => {
                let order = self.drawing_order(frame).into_iter().rev().filter(shown);
                let found = order.map(of_layer).find(|(color, _)| color[3] != 0);
                Some(found.unwrap_or((TRANSPARENT, None)))
            }
            _ => {
                let color = self.color_at(frame, x, y)?;
                // The current layer may know which one of several equal entries it is.
                let index = self.index_at(layer, frame, x, y);
                Some((color, index.filter(|i| self.palette_of(frame).get(*i) == Some(&color))))
            }
        }
    }

    /// The pixel of a reference picture that is at a position on the sprite.
    fn reference_pixel(&self, layer: usize, frame: usize, at: (f64, f64)) -> Option<Pixel> {
        let layer = &self.layers[layer];
        let (image, area) = (layer.cel(frame), layer.area(frame));
        let across = (at.0 - area.x) / area.width * f64::from(image.width());
        let down = (at.1 - area.y) / area.height * f64::from(image.height());
        image.get(across.floor() as i32, down.floor() as i32)
    }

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
    use crate::{Area, Bounds, Document, Image};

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
    fn finds_colors_in_layers_and_references() {
        const RED: Color = [200, 40, 30, 255];
        const BLUE: Color = [30, 40, 200, 255];
        let mut doc = Document::new(10, 10);
        doc.stamp(3, 3, 1, RED);
        doc.commit();
        doc.add_layer();
        doc.stamp(3, 3, 1, BLUE);
        doc.commit();
        let find = |doc: &Document, source, layer, at| {
            doc.sprite().find_color(source, layer, 0, at).map(|(color, _)| color)
        };
        let at = (3.5, 3.5);
        assert_eq!(find(&doc, PickSource::AllLayers, 0, at), Some(BLUE));
        assert_eq!(find(&doc, PickSource::CurrentLayer, 0, at), Some(RED));
        assert_eq!(find(&doc, PickSource::CurrentLayer, 0, (5.0, 5.0)), Some(TRANSPARENT));
        // Without references, it is the artwork.
        assert_eq!(find(&doc, PickSource::Reference, 0, at), Some(BLUE));

        // Four of its pixels are on one of the sprite, below the middle of it.
        let bounds = Bounds { x: 0, y: 0, width: 20, height: 10 };
        doc.add_reference("", &Image::from_fn(bounds, |x, y| [x as u8, y as u8, 9, 255]));
        doc.set_reference_area(Area::new(0.0, 5.0, 10.0, 5.0));
        doc.commit();
        assert_eq!(find(&doc, PickSource::Reference, 1, (3.2, 6.7)), Some([6, 3, 9, 255]));
        assert_eq!(find(&doc, PickSource::Reference, 1, (3.7, 6.2)), Some([7, 2, 9, 255]));
        assert_eq!(find(&doc, PickSource::Reference, 1, at), Some(TRANSPARENT));
        assert_eq!(find(&doc, PickSource::CurrentLayer, 0, (3.2, 6.7)), Some([6, 3, 9, 255]));
        assert_eq!(find(&doc, PickSource::AllLayers, 0, (3.2, 6.7)), Some(TRANSPARENT));
        for source in PickSource::ALL {
            assert_eq!(find(&doc, source, 0, (-0.5, 6.0)), None);
        }
        doc.toggle_layer_visible(0);
        assert_eq!(find(&doc, PickSource::Reference, 1, at), Some(BLUE));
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
