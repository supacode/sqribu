//! Changing several palette colours at once.

use std::{
    collections::{HashMap, HashSet},
    sync::Arc,
};

use crate::{Color, ColorMode, Document, Pixel, Sprite, color_mode::index_pixel};

/// Where the entries of a palette are after a change.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Rearranged {
    /// The new place of each old entry, or `None` if it is gone.
    pub places: Vec<Option<usize>>,
}

impl Sprite {
    /// Uses other palette entries, given with the place they had before. The
    /// artwork keeps its look, or takes the closest colour for what is gone. The
    /// entry that means transparent has to stay among them.
    pub(crate) fn rebuild_palette(&mut self, entries: &[(Color, Option<usize>)]) -> Rearranged {
        let old = self.clone();
        let mut places = vec![None; old.palette.len()];
        for (new, (_, before)) in entries.iter().enumerate() {
            if let Some(before) = before {
                places[*before].get_or_insert(new);
            }
        }
        self.palette = entries.iter().map(|(color, _)| *color).collect();
        if let ColorMode::Indexed { transparent } = &mut self.color_mode {
            if let Some(place) = places.get(usize::from(*transparent)).copied().flatten() {
                *transparent = place as u8;
            }
            let pixels: Vec<Pixel> = (0..=u8::MAX)
                .map(|index| {
                    let before = usize::from(index);
                    match places.get(before) {
                        Some(Some(new)) => index_pixel(*new as u8),
                        // Refers to no entry, before and after.
                        None if before >= self.palette.len() => index_pixel(index),
                        _ => self.pixel_for(old.resolve(index_pixel(index)), None),
                    }
                })
                .collect();
            if (0..=u8::MAX).any(|index| pixels[usize::from(index)] != index_pixel(index)) {
                self.map_pixels(|pixel| if pixel[3] == 0 { pixel } else { pixels[usize::from(pixel[0])] });
            }
        }
        Rearranged { places }
    }

    /// All entries, for [`Self::rebuild_palette`].
    fn entries(&self) -> Vec<(Color, Option<usize>)> {
        self.palette.iter().enumerate().map(|(place, color)| (*color, Some(place))).collect()
    }

    /// Those of some palette entries that exist and may be removed.
    fn removable(&self, which: &[usize]) -> HashSet<usize> {
        let exists = |i: &usize| *i < self.palette.len() && !self.is_transparent_index(*i);
        which.iter().copied().filter(exists).collect()
    }
}

impl Document {
    /// Some have to be left to draw with. The entry that means transparent
    /// always stays, without keeping others from being removed.
    pub fn can_remove_palette_colors(&self, which: &[usize]) -> bool {
        let sprite = self.sprite();
        let count = sprite.removable(which).len();
        count > 0 && sprite.palette.len() - count > usize::from(sprite.is_indexed())
    }

    /// Removes palette entries. In an indexed sprite, pixels using them take the
    /// closest one that is left.
    pub fn remove_palette_colors(&mut self, which: &[usize]) -> Rearranged {
        let can = self.can_remove_palette_colors(which);
        self.rearrange(|sprite| {
            let mut entries = sprite.entries();
            if can {
                let gone = sprite.removable(which);
                entries.retain(|(_, place)| place.is_none_or(|place| !gone.contains(&place)));
            }
            sprite.rebuild_palette(&entries)
        })
    }

    fn rearrange(&mut self, change: impl FnOnce(&mut Sprite) -> Rearranged) -> Rearranged {
        self.commit();
        let mut sprite = self.sprite().clone();
        let rearranged = change(&mut sprite);
        self.change_palette(sprite);
        rearranged
    }

    /// The palette entries that the artwork has, on any layer or frame and in any
    /// tile. In an indexed sprite, the one that means transparent counts as well.
    pub fn used_palette_colors(&self) -> Vec<usize> {
        let sprite = self.sprite();
        let count = sprite.palette.len();
        if !sprite.is_indexed() {
            let colors: HashSet<Color> = sprite.color_counts().into_iter().map(|(color, _)| color).collect();
            return (0..count).filter(|i| colors.contains(&sprite.palette[*i])).collect();
        }
        let mut used = [false; 256];
        let images: HashMap<_, _> = sprite.pictures().chain(sprite.references()).map(|i| (Arc::as_ptr(i), i)).collect();
        for pixel in images.into_values().filter(|image| !image.is_blank()).flat_map(|image| image.sheets().flatten()) {
            used[usize::from(pixel[0])] |= pixel[3] != 0;
        }
        (0..count).filter(|i| used.get(*i) == Some(&true) || sprite.is_transparent_index(*i)).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Image, TRANSPARENT};

    const RED: Color = [255, 0, 0, 255];
    const GREEN: Color = [0, 255, 0, 255];
    const BLUE: Color = [0, 0, 255, 255];
    const GRAY: Color = [90, 90, 90, 255];
    const NAVY: Color = [0, 0, 100, 255];

    /// One pixel of each colour, and a palette of the same.
    fn plain(colors: &[Color]) -> Document {
        let image = Image::from_pixels(colors.len() as u32, 1, colors.to_vec());
        let mut doc = Document::from_sprite(Sprite::from_image(image));
        doc.set_palette(colors, false);
        doc
    }

    /// The same after what is transparent, in an indexed sprite.
    fn indexed(colors: &[Color]) -> Document {
        let mut doc = plain(colors);
        doc.convert_to_indexed();
        assert!(doc.sprite().is_transparent_index(0));
        doc
    }

    fn row(doc: &Document) -> Vec<Color> {
        doc.sprite().flatten(0).pixels().to_vec()
    }

    #[test]
    fn removing_several_colors() {
        let mut doc = indexed(&[RED, GREEN, BLUE, NAVY, GRAY]);
        // What is transparent stays, and what does not exist does not matter.
        let moved = doc.remove_palette_colors(&[0, 4, 2, 3, 99]);
        assert_eq!(doc.sprite().palette(), [TRANSPARENT, RED, GRAY]);
        assert_eq!(moved.places, [Some(0), Some(1), None, None, None, Some(2)]);
        assert_eq!(row(&doc)[0], RED);
        assert_eq!(row(&doc)[3..], [GRAY, GRAY]);
        doc.undo();
        assert_eq!(row(&doc), [RED, GREEN, BLUE, NAVY, GRAY]);
        // Something has to be left.
        for which in [&[0][..], &[], &[7], &[0, 1, 2, 3, 4, 5]] {
            assert!(!doc.can_remove_palette_colors(which));
            doc.remove_palette_colors(which);
            assert_eq!(doc.sprite().palette().len(), 6);
        }
        let mut doc = plain(&[RED, GREEN]);
        assert!(!doc.can_remove_palette_colors(&[0, 1]));
        doc.remove_palette_colors(&[0]);
        assert_eq!((doc.sprite().palette(), row(&doc)), (&[GREEN][..], vec![RED, GREEN]));
    }

    #[test]
    fn the_transparent_entry_moves_up() {
        let mut doc = Document::from_sprite(Sprite::from_image(Image::from_pixels(2, 1, vec![BLUE, TRANSPARENT])));
        doc.set_palette(&[RED, GREEN, TRANSPARENT, BLUE], false);
        doc.convert_to_indexed();
        assert!(doc.sprite().is_transparent_index(2));
        doc.remove_palette_colors(&[0, 1]);
        assert!(doc.sprite().is_transparent_index(0));
        assert_eq!(doc.sprite().palette(), [TRANSPARENT, BLUE]);
        assert_eq!(row(&doc), [BLUE, TRANSPARENT]);
    }

    #[test]
    fn used_colors() {
        let mut doc = plain(&[RED, GREEN]);
        doc.set_palette(&[GRAY, GREEN, RED, GREEN], false);
        assert_eq!(doc.used_palette_colors(), [1, 2, 3]);
        // There, equal colours are not the same.
        doc.convert_to_indexed();
        assert_eq!(doc.used_palette_colors(), [0, 2, 3]);
        assert_eq!(Document::new(4, 4).used_palette_colors(), []);
        // Also in palettes that are larger than usual.
        let mut sprite = Sprite::from_image(Image::from_pixels(1, 1, vec![RED]));
        sprite.palette = (0..300).map(|i| if i == 299 { RED } else { [0, 0, i as u8, 255] }).collect();
        let mut doc = Document::from_sprite(sprite);
        assert_eq!(doc.used_palette_colors(), [299]);
        doc.remove_palette_colors(&(0..298).collect::<Vec<_>>());
        assert_eq!(doc.sprite().palette(), [[0, 0, 42, 255], RED]);
    }
}
