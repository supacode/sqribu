//! Changing several palette colours at once.

use std::{
    borrow::Cow,
    collections::{HashMap, HashSet},
    ops::RangeInclusive,
    sync::Arc,
};

use crate::{
    Color, ColorMode, Document, HueModel, MAX_INDEXED, Pixel, Sprite, TRANSPARENT,
    color_mode::index_pixel,
    hue::{from_hue, to_hue},
};

/// Where the entries of a palette are after a change.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Rearranged {
    /// The new place of each old entry, or `None` if it is gone.
    pub places: Vec<Option<usize>>,
    /// Where new ones are.
    pub added: Vec<usize>,
}

impl Sprite {
    /// Uses other palette entries, given with the place they had before. The
    /// artwork keeps its look, or takes the closest colour for what is gone. The
    /// entry that means transparent has to stay among them.
    pub(crate) fn rebuild_palette(&mut self, entries: &[(Color, Option<usize>)]) -> Rearranged {
        let old = self.clone();
        let mut entries = Cow::Borrowed(entries);
        if let Some(agreed) = self.agreed_transparent().map(usize::from) {
            // It has to stay where it is, for the other palettes.
            let entries = entries.to_mut();
            if let Some(now) = entries.iter().position(|(_, before)| *before == Some(agreed)) {
                let entry = entries.remove(now);
                entries.resize(entries.len().max(agreed), ([0, 0, 0, 255], None));
                entries.insert(agreed, entry);
            }
        }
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
                self.map_own_pixels(|pixel| if pixel[3] == 0 { pixel } else { pixels[usize::from(pixel[0])] });
            }
        }
        self.color_names = old.color_names.moved(|place| places.get(place).copied().flatten());
        self.former_colors = None;
        if old.former_colors.is_some() {
            let former = |(color, before): &(Color, Option<usize>)| before.map_or(*color, |i| old.former_color(i));
            self.keep_former(entries.iter().map(former).collect());
        }
        let added = (0..entries.len()).filter(|new| entries[*new].1.is_none()).collect();
        Rearranged { places, added }
    }

    /// The same for entries of which none are gone. Unless `keep_artwork`, pixels
    /// keep their positions in the palette instead of their look, and what means
    /// transparent keeps its own.
    fn reorder_palette(&mut self, mut entries: Vec<(Color, Option<usize>)>, keep_artwork: bool) -> Rearranged {
        let ColorMode::Indexed { transparent } = self.color_mode else {
            return self.rebuild_palette(&entries);
        };
        if keep_artwork {
            return self.rebuild_palette(&entries);
        }
        let fixed = usize::from(transparent);
        if let Some(now) = entries.iter().position(|(_, before)| *before == Some(fixed)) {
            let entry = entries.remove(now);
            entries.insert(fixed, entry);
        }
        let former = self.all_former_colors();
        // What only refers to places does not care about them.
        self.color_mode = ColorMode::Rgb;
        let rearranged = self.rebuild_palette(&entries);
        self.color_mode = ColorMode::Indexed { transparent };
        self.keep_former(former);
        rearranged
    }

    /// What pixels using an entry were meant to look like.
    fn former_color(&self, index: usize) -> Color {
        let former = self.former_colors.as_ref().and_then(|former| former.get(index));
        former.or(self.palette.get(index).filter(|_| !self.is_transparent_index(index))).copied().unwrap_or(TRANSPARENT)
    }

    /// That of every entry, to be given to [`Self::keep_former`] after changing
    /// the palette without the pixels.
    pub(crate) fn all_former_colors(&self) -> Vec<Color> {
        if !self.is_indexed() {
            return Vec::new();
        }
        (0..self.palette.len()).map(|index| self.former_color(index)).collect()
    }

    pub(crate) fn keep_former(&mut self, colors: Vec<Color>) {
        let differs = |(index, color): (usize, &Color)| {
            !self.is_transparent_index(index) && self.palette.get(index).is_some_and(|now| now != color)
        };
        let any = self.is_indexed() && colors.iter().enumerate().any(differs);
        self.former_colors = any.then(|| colors.into());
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

    /// Moves palette entries next to each other, to before the one at a place.
    /// The artwork of an indexed sprite looks the same if it is to be kept, and
    /// otherwise keeps its positions in the palette.
    pub fn move_palette_colors(&mut self, which: &[usize], before: usize, keep_artwork: bool) -> Rearranged {
        self.rearrange(|sprite| {
            let is_moved = |(_, place): &(Color, Option<usize>)| place.is_some_and(|place| which.contains(&place));
            let mut start = sprite.entries();
            let end = start.split_off(before.min(start.len()));
            let (moved, mut entries): (Vec<_>, Vec<_>) = start.into_iter().partition(is_moved);
            let (more, end): (Vec<_>, Vec<_>) = end.into_iter().partition(is_moved);
            entries.extend(moved.into_iter().chain(more).chain(end));
            sprite.reorder_palette(entries, keep_artwork)
        })
    }

    /// Adds as many colours as there is room for, before the entry at a place.
    /// See [`Self::move_palette_colors`] for the artwork. Indexed sprites have only
    /// one entry for what is transparent, so colours that are get left out.
    pub fn insert_palette_colors(&mut self, colors: &[Color], before: usize, keep_artwork: bool) -> Rearranged {
        self.rearrange(|sprite| {
            let mut entries = sprite.entries();
            let room = MAX_INDEXED.saturating_sub(entries.len());
            let fits = colors.iter().filter(|color| color[3] != 0 || !sprite.is_indexed());
            let end = entries.split_off(before.min(entries.len()));
            entries.extend(fits.take(room).map(|color| (*color, None)));
            entries.extend(end);
            sprite.reorder_palette(entries, keep_artwork)
        })
    }

    /// The fewest and the most colours that the palette can be set to have.
    pub fn palette_sizes(&self) -> RangeInclusive<usize> {
        let sprite = self.sprite();
        1 + usize::from(sprite.is_indexed())..=MAX_INDEXED.max(sprite.palette.len())
    }

    /// Adds black at the end of the palette, or removes the last entries like
    /// [`Self::remove_palette_colors`] does.
    pub fn resize_palette(&mut self, count: usize) -> Rearranged {
        let count = count.clamp(*self.palette_sizes().start(), *self.palette_sizes().end());
        self.rearrange(|sprite| {
            let mut entries = sprite.entries();
            for place in (0..entries.len()).rev() {
                if entries.len() > count && !sprite.is_transparent_index(place) {
                    entries.remove(place);
                }
            }
            entries.resize(entries.len().max(count), ([0, 0, 0, 255], None));
            sprite.rebuild_palette(&entries)
        })
    }

    /// The entries for a gradient from the first to the last one given. Of only
    /// two, it is all between them. What means transparent does not take part.
    fn gradient_places(&self, which: &[usize]) -> Vec<usize> {
        let sprite = self.sprite();
        let mut places: Vec<usize> = sprite.removable(which).into_iter().collect();
        places.sort_unstable();
        if let [first, last] = places[..] {
            places = (first..=last).filter(|place| !sprite.is_transparent_index(*place)).collect();
        }
        places
    }

    pub fn can_make_gradient(&self, which: &[usize]) -> bool {
        self.gradient_places(which).len() > 2
    }

    /// Changes the palette entries between the first and the last one in even
    /// steps, as they are or by hue, the shorter way around. The pixels keep
    /// their entries.
    pub fn make_gradient(&mut self, which: &[usize], by_hue: bool) {
        let places = self.gradient_places(which);
        self.rearrange(|sprite| {
            let former = sprite.all_former_colors();
            let mut palette = sprite.palette.to_vec();
            if let [first, between @ .., last] = &places[..] {
                let ends = (palette[*first], palette[*last]);
                for (step, place) in between.iter().enumerate() {
                    let share = (step + 1) as f64 / (between.len() + 1) as f64;
                    palette[*place] = mixed(ends, share, by_hue);
                }
            }
            sprite.palette = palette.into();
            sprite.keep_former(former);
            Rearranged::default()
        });
    }

    /// Whether the palette of an indexed sprite was changed without the artwork.
    pub fn can_remap_artwork(&self) -> bool {
        self.sprite().former_colors.is_some()
    }

    /// Gives the artwork the palette entries that look like the ones it was drawn
    /// with, or the closest ones, after the palette was changed or reordered.
    pub fn remap_artwork(&mut self) {
        self.commit();
        if !self.can_remap_artwork() {
            return;
        }
        let mut sprite = self.sprite().clone();
        let pixels: Vec<Pixel> = (0..=u8::MAX)
            .map(|index| match usize::from(index) {
                // On the background it is what it was.
                i if sprite.is_transparent_index(i) => index_pixel(index),
                i if i < sprite.palette.len() => sprite.pixel_for(sprite.former_color(i), Some(i)),
                _ => index_pixel(index),
            })
            .collect();
        sprite.map_own_pixels(|pixel| if pixel[3] == 0 { pixel } else { pixels[usize::from(pixel[0])] });
        sprite.former_colors = None;
        self.change_palette(sprite);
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

/// A colour between two others.
fn mixed((from, to): (Color, Color), share: f64, by_hue: bool) -> Color {
    let between = |a: f64, b: f64| a + (b - a) * share;
    let channel = |i: usize| between(from[i].into(), to[i].into()).round() as u8;
    if !by_hue {
        return std::array::from_fn(channel);
    }
    let [mut start, mut end] = [from, to].map(|[r, g, b, _]| to_hue([r, g, b], HueModel::Hsv));
    // Grays have no hue of their own.
    if start[1] == 0.0 {
        start[0] = end[0];
    } else if end[1] == 0.0 {
        end[0] = start[0];
    }
    let turn = (end[0] - start[0] + 180.0).rem_euclid(360.0) - 180.0;
    let hue = (start[0] + turn * share).rem_euclid(360.0);
    let [r, g, b] = from_hue([hue, between(start[1], end[1]), between(start[2], end[2])], HueModel::Hsv);
    [r, g, b, channel(3)]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Image;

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
    fn moving_colors_keeps_the_artwork() {
        let mut doc = indexed(&[RED, GREEN, BLUE, NAVY, GRAY]);
        let moved = doc.move_palette_colors(&[5, 2], 1, true);
        assert_eq!(doc.sprite().palette(), [TRANSPARENT, GREEN, GRAY, RED, BLUE, NAVY]);
        assert_eq!(moved.places, [0, 3, 1, 4, 5, 2].map(Some));
        assert_eq!((row(&doc), moved.added), (vec![RED, GREEN, BLUE, NAVY, GRAY], vec![]));
        // Also what is transparent.
        doc.move_palette_colors(&[0, 4], 6, true);
        assert_eq!(doc.sprite().palette(), [GREEN, GRAY, RED, NAVY, TRANSPARENT, BLUE]);
        assert!(doc.sprite().is_transparent_index(4));
        assert_eq!(row(&doc), [RED, GREEN, BLUE, NAVY, GRAY]);
        doc.undo();
        doc.undo();
        doc.mark_saved();
        // To where they are.
        doc.move_palette_colors(&[2, 3], 3, true);
        doc.move_palette_colors(&[2, 3], 4, false);
        assert!(!doc.is_modified());
    }

    #[test]
    fn moving_colors_without_the_artwork() {
        let mut doc = indexed(&[RED, GREEN, BLUE]);
        let moved = doc.move_palette_colors(&[0, 3], 0, false);
        // What is transparent stays.
        assert_eq!(doc.sprite().palette(), [TRANSPARENT, BLUE, RED, GREEN]);
        assert!(doc.sprite().is_transparent_index(0));
        assert_eq!(moved.places, [0, 2, 3, 1].map(Some));
        assert_eq!(row(&doc), [BLUE, RED, GREEN]);
        doc.undo();
        let moved = doc.insert_palette_colors(&[GRAY], 0, false);
        assert_eq!((moved.added, doc.sprite().palette()[1]), (vec![1], GRAY));
        assert_eq!(row(&doc), [GRAY, RED, GREEN]);
    }

    #[test]
    fn remapping_after_changes() {
        let mut doc = indexed(&[RED, GREEN, BLUE]);
        assert!(!doc.can_remap_artwork());
        doc.move_palette_colors(&[3], 1, false);
        doc.move_palette_colors(&[2], 4, false);
        assert_eq!(doc.sprite().palette(), [TRANSPARENT, BLUE, GREEN, RED]);
        assert_eq!(row(&doc), [BLUE, GREEN, RED]);
        // Sorting keeps the artwork as it is, but does not forget how it was.
        doc.sort_palette(crate::PaletteOrder::Hue);
        assert_eq!(row(&doc), [BLUE, GREEN, RED]);
        doc.remap_artwork();
        assert_eq!(row(&doc), [RED, GREEN, BLUE]);
        assert!(!doc.can_remap_artwork());
        doc.undo();
        assert!(doc.can_remap_artwork());
        assert_eq!(row(&doc), [BLUE, GREEN, RED]);

        // With another palette, or after editing a colour.
        let mut doc = indexed(&[RED, GREEN, BLUE]);
        doc.set_palette(&[TRANSPARENT, NAVY, RED, GRAY, GREEN], true);
        assert_eq!(row(&doc), [NAVY, RED, GRAY]);
        doc.set_palette_color(4, [0, 250, 0, 255]);
        doc.remap_artwork();
        assert_eq!(row(&doc), [RED, [0, 250, 0, 255], NAVY]);
        doc.set_palette_color(2, GRAY);
        assert!(doc.can_remap_artwork());
        // Back to what it was.
        doc.set_palette_color(2, RED);
        assert!(!doc.can_remap_artwork());
        doc.set_palette_color(2, GRAY);
        doc.convert_to_rgb();
        assert!(!doc.can_remap_artwork());
        doc.set_palette_color(1, GREEN);
        assert!(!doc.can_remap_artwork());
    }

    #[test]
    fn remapping_after_choosing_the_transparent_color() {
        let mut doc = indexed(&[RED, GREEN, BLUE]);
        let choose = |doc: &mut Document, index| {
            let properties = crate::SpriteProperties { transparent: Some(index), ..doc.sprite().properties() };
            doc.set_sprite_properties(properties);
        };
        choose(&mut doc, 2);
        assert_eq!(doc.sprite().palette(), [GREEN, RED, TRANSPARENT, BLUE]);
        // That alone is nothing to undo by remapping.
        assert!(!doc.can_remap_artwork());
        doc.move_palette_colors(&[3], 0, false);
        assert_eq!(doc.sprite().palette(), [BLUE, GREEN, TRANSPARENT, RED]);
        assert_eq!(row(&doc), [GREEN, BLUE, RED]);
        choose(&mut doc, 0);
        assert_eq!(doc.sprite().palette(), [TRANSPARENT, GREEN, BLUE, RED]);
        assert_eq!(row(&doc), [GREEN, BLUE, RED]);
        doc.remap_artwork();
        assert_eq!(row(&doc), [RED, GREEN, BLUE]);
    }

    #[test]
    fn inserting_colors() {
        let mut doc = indexed(&[RED, GREEN]);
        let moved = doc.insert_palette_colors(&[GRAY, TRANSPARENT, NAVY], 0, true);
        assert_eq!(doc.sprite().palette(), [GRAY, NAVY, TRANSPARENT, RED, GREEN]);
        assert_eq!((moved.places, moved.added), ([2, 3, 4].map(Some).to_vec(), vec![0, 1]));
        assert!(doc.sprite().is_transparent_index(2));
        assert_eq!(row(&doc), [RED, GREEN]);
        // As many as fit.
        let moved = doc.insert_palette_colors(&[BLUE; 300], 9, true);
        assert_eq!((moved.added.len(), doc.sprite().palette().len()), (251, 256));
        assert!(doc.insert_palette_colors(&[BLUE], 0, true).added.is_empty());
        let mut doc = plain(&[RED]);
        doc.insert_palette_colors(&[TRANSPARENT, GRAY], 1, false);
        assert_eq!(doc.sprite().palette(), [RED, TRANSPARENT, GRAY]);
    }

    #[test]
    fn setting_the_number_of_colors() {
        const BLACK: Color = [0, 0, 0, 255];
        let mut doc = indexed(&[RED, GREEN, NAVY, BLUE]);
        doc.resize_palette(4);
        assert_eq!(doc.sprite().palette(), [TRANSPARENT, RED, GREEN, NAVY]);
        assert_eq!(row(&doc), [RED, GREEN, NAVY, NAVY]);
        let moved = doc.resize_palette(6);
        assert_eq!(doc.sprite().palette(), [TRANSPARENT, RED, GREEN, NAVY, BLACK, BLACK]);
        assert_eq!((moved.added, row(&doc)), (vec![4, 5], vec![RED, GREEN, NAVY, NAVY]));
        // What is transparent stays, also at the end.
        doc.move_palette_colors(&[0], 6, true);
        doc.resize_palette(0);
        assert_eq!(doc.sprite().palette(), [RED, TRANSPARENT]);
        assert!(doc.sprite().is_transparent_index(1));
        doc.undo();
        assert_eq!((doc.sprite().palette().len(), row(&doc)), (6, vec![RED, GREEN, NAVY, NAVY]));
        doc.resize_palette(1000);
        assert_eq!(doc.sprite().palette().len(), 256);

        let mut sprite = Sprite::from_image(Image::from_pixels(1, 1, vec![RED]));
        sprite.palette = vec![GRAY; 300].into();
        let mut doc = Document::from_sprite(sprite);
        assert_eq!(doc.palette_sizes(), 1..=300);
        doc.resize_palette(300);
        assert!(!doc.is_modified());
        doc.resize_palette(1);
        assert_eq!((doc.sprite().palette(), row(&doc)), (&[GRAY][..], vec![RED]));
    }

    #[test]
    fn gradients() {
        const PINK: Color = [255, 0, 100, 255];
        let mut doc = plain(&[RED, GRAY, GREEN, GRAY, [0, 0, 255, 55]]);
        // Of two, it is all between them.
        doc.make_gradient(&[4, 0], false);
        let even = [RED, [191, 0, 64, 205], [128, 0, 128, 155], [64, 0, 191, 105], [0, 0, 255, 55]];
        assert_eq!(doc.sprite().palette(), even);
        doc.undo();
        // Otherwise the others stay.
        doc.make_gradient(&[0, 1, 4], false);
        assert_eq!(doc.sprite().palette(), [RED, even[2], GREEN, GRAY, even[4]]);
        assert!(!doc.can_make_gradient(&[1, 2]) && !doc.can_make_gradient(&[1]) && !doc.can_make_gradient(&[]));

        // The hue goes the shorter way, also across red.
        let mut doc = plain(&[RED, GRAY, GREEN]);
        doc.make_gradient(&[0, 2], true);
        assert_eq!(doc.sprite().palette()[1], [255, 255, 0, 255]);
        let mut doc = plain(&[PINK, GRAY, [255, 100, 0, 255]]);
        doc.make_gradient(&[0, 2], true);
        assert_eq!(doc.sprite().palette()[1], RED);
        // From gray, there is only the other one.
        let mut doc = plain(&[[100, 100, 100, 255], RED, [0, 0, 100, 255]]);
        doc.make_gradient(&[0, 2], true);
        assert_eq!(doc.sprite().palette()[1], [50, 50, 100, 255]);
    }

    #[test]
    fn gradients_of_indexed_sprites() {
        let mut doc = indexed(&[RED, GREEN, GRAY, BLUE]);
        doc.move_palette_colors(&[0], 3, true);
        assert_eq!(doc.sprite().palette(), [RED, GREEN, TRANSPARENT, GRAY, BLUE]);
        assert!(!doc.can_make_gradient(&[1, 2, 3]));
        doc.make_gradient(&[0, 4], false);
        let colors = [RED, [170, 0, 85, 255], [85, 0, 170, 255], BLUE];
        assert_eq!(row(&doc), colors);
        assert_eq!(doc.sprite().palette()[2], TRANSPARENT);
        assert!(doc.can_remap_artwork());
        doc.undo();
        assert_eq!(row(&doc), [RED, GREEN, GRAY, BLUE]);
        assert!(!doc.can_remap_artwork());
    }

    /// Everything with what is transparent in the middle, on two layers, one of
    /// which is hidden and locked.
    #[test]
    fn any_entry_can_mean_transparent() {
        let colors = [RED, GREEN, BLUE, NAVY, GRAY];
        let mut doc = indexed(&colors);
        doc.duplicate_layers(&[0]);
        doc.set_layers_visible(&[0], false);
        doc.set_layers_locked(&[0], true);
        doc.set_sprite_properties(crate::SpriteProperties { transparent: Some(3), ..doc.sprite().properties() });
        let start = [RED, GREEN, BLUE].map(|color| doc.sprite().palette().iter().position(|c| *c == color).unwrap());
        assert_eq!(doc.sprite().palette(), [BLUE, RED, GREEN, TRANSPARENT, NAVY, GRAY]);
        assert_eq!(start, [1, 2, 0]);
        let both = |doc: &Document| {
            let sprite = doc.sprite();
            let layers = sprite.layers().iter().map(|layer| layer.cel(0).pixels().iter().map(|p| sprite.resolve(*p)).collect());
            layers.collect::<Vec<Vec<Color>>>()
        };
        let clear = |doc: &Document| doc.sprite().palette().iter().position(|color| *color == TRANSPARENT).unwrap();
        assert_eq!(both(&doc), [colors, colors]);
        assert_eq!(doc.used_palette_colors(), [0, 1, 2, 3, 4, 5]);

        // From one side of it to the other, around it, and with it.
        for (which, before) in [(&[4, 5][..], 0), (&[0], 6), (&[2, 3], 0), (&[3], 1)] {
            doc.move_palette_colors(which, before, true);
            assert!(doc.sprite().is_transparent_index(clear(&doc)));
            assert_eq!(both(&doc), [colors, colors]);
            doc.undo();
        }
        doc.move_palette_colors(&[0, 5], 3, false);
        assert_eq!(doc.sprite().palette(), [RED, GREEN, BLUE, TRANSPARENT, GRAY, NAVY]);
        assert!(doc.sprite().is_transparent_index(3));
        assert_ne!(both(&doc), [colors, colors]);
        doc.remap_artwork();
        assert_eq!(both(&doc), [colors, colors]);
        doc.undo();
        doc.undo();

        doc.remove_palette_colors(&[0, 1, 3]);
        assert_eq!(doc.sprite().palette(), [GREEN, TRANSPARENT, NAVY, GRAY]);
        assert!(doc.sprite().is_transparent_index(1));
        assert_eq!(both(&doc)[0], both(&doc)[1]);
        assert_eq!((both(&doc)[0][1], &both(&doc)[0][3..]), (GREEN, &[NAVY, GRAY][..]));
        doc.undo();

        doc.resize_palette(3);
        assert_eq!(doc.sprite().palette(), [BLUE, RED, TRANSPARENT]);
        assert!(doc.sprite().is_transparent_index(2));
        assert_eq!(both(&doc)[1][..1], [RED]);
        doc.resize_palette(5);
        assert_eq!(doc.sprite().palette().len(), 5);
        assert!(doc.sprite().is_transparent_index(2));
        doc.undo();
        doc.undo();
        assert_eq!(both(&doc), [colors, colors]);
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
