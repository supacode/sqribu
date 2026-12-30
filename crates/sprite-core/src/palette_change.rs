//! Changing all of the palette at once.

use std::{cmp::Reverse, collections::{HashMap, HashSet}, sync::Arc};

use crate::{
    Color, ColorMode, ColorNames, Document, MAX_INDEXED, Pixel, Sprite, TRANSPARENT, color_mode::index_pixel,
};

/// What to sort a palette by.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PaletteOrder {
    /// Grays come first, as they have none.
    Hue,
    Saturation,
    Brightness,
    Luminance,
    Red,
    Green,
    Blue,
    Alpha,
}

impl PaletteOrder {
    pub const ALL: [Self; 8] = [
        Self::Hue,
        Self::Saturation,
        Self::Brightness,
        Self::Luminance,
        Self::Red,
        Self::Green,
        Self::Blue,
        Self::Alpha,
    ];

    /// Colours with a lower key go first.
    fn key(self, color: Color) -> (u32, u32) {
        let [r, g, b, a] = color.map(u32::from);
        let (highest, lowest) = (r.max(g).max(b), r.min(g).min(b));
        let range = highest - lowest;
        let luminance = 2126 * r + 7152 * g + 722 * b;
        let main = match self {
            Self::Hue if range == 0 => 0,
            Self::Hue => {
                // From 1, once around the circle.
                let part = |a: u32, b: u32| (1000 * a + 6000 * range - 1000 * b) / range;
                let angle = if highest == r {
                    part(g, b)
                } else if highest == g {
                    part(b, r) + 2000
                } else {
                    part(r, g) + 4000
                };
                1 + angle % 6000
            }
            Self::Saturation => (1000 * range).checked_div(highest).unwrap_or(0),
            Self::Brightness => highest,
            Self::Luminance => luminance,
            Self::Red => r,
            Self::Green => g,
            Self::Blue => b,
            Self::Alpha => a,
        };
        (main, luminance)
    }
}

impl Sprite {
    /// The same sprite with other colours to draw with, for one that is not indexed.
    pub fn with_palette(mut self, colors: &[Color]) -> Self {
        if !self.is_indexed() && !colors.is_empty() {
            self.palette = colors.into();
            self.color_names = ColorNames::default();
        }
        self
    }

    /// Exchanges the palette. In an indexed sprite, pixels either keep their
    /// position in it, as far as there still is one, or take the closest colour.
    pub(crate) fn replace_palette(&mut self, colors: &[Color], keep_positions: bool) {
        let mut palette = colors.to_vec();
        let ColorMode::Indexed { transparent } = self.color_mode else {
            palette.truncate(MAX_INDEXED);
            self.palette = palette.into();
            return;
        };
        let clear = palette.iter().take(MAX_INDEXED).position(|color| color[3] == 0);
        let agreed = self.agreed_transparent();
        if let Some(agreed) = agreed {
            Self::agree_on_transparent(&mut palette, clear, agreed);
        }
        let transparent = agreed.map(usize::from).or(clear).unwrap_or_else(|| {
            let index = usize::from(transparent).min(palette.len());
            palette.insert(index, TRANSPARENT);
            index
        });
        palette.truncate(MAX_INDEXED);
        let count = palette.len();
        let old = self.clone();
        self.palette = palette.into();
        self.color_mode = ColorMode::Indexed {
            transparent: transparent as u8,
        };
        let new: Vec<Pixel> = (0..=u8::MAX)
            .map(|index| {
                let position = usize::from(index);
                if keep_positions && position < count && (position != transparent || old.is_transparent_index(position)) {
                    index_pixel(index)
                } else {
                    self.pixel_for(old.resolve(index_pixel(index)), Some(position))
                }
            })
            .collect();
        self.map_own_pixels(|pixel| if pixel[3] == 0 { pixel } else { new[usize::from(pixel[0])] });
        self.keep_former(if keep_positions { old.all_former_colors() } else { Vec::new() });
    }

    /// The colours of all layers and frames in the order they appear in, and
    /// how often they do. In an indexed sprite, that is only for the frames that
    /// have the palette in use.
    pub(crate) fn color_counts(&self) -> Vec<(Color, u64)> {
        let mut images = HashSet::new();
        let mut positions: HashMap<Color, usize> = HashMap::new();
        let mut counts: Vec<(Color, u64)> = Vec::new();
        let own = self.is_indexed();
        let (all, own) = ((!own).then(|| self.pictures()), own.then(|| self.own_pictures()));
        for image in all.into_iter().flatten().chain(own.into_iter().flatten()) {
            if image.is_blank() || !images.insert(Arc::as_ptr(image)) {
                continue;
            }
            for run in image.sheets().flat_map(|pixels| pixels.chunk_by(|a, b| a == b)) {
                let color = self.resolve(run[0]);
                if color[3] == 0 {
                    continue;
                }
                let position = *positions.entry(color).or_insert_with(|| {
                    counts.push((color, 0));
                    counts.len() - 1
                });
                counts[position].1 += run.len() as u64;
            }
        }
        counts
    }
}

/// Up to `limit` colours that stand for all of the given ones: the median cut
/// algorithm.
pub(crate) fn reduced(colors: Vec<(Color, u64)>, limit: usize) -> Vec<Color> {
    if colors.len() <= limit {
        return colors.into_iter().map(|(color, _)| color).collect();
    }
    // The channel in which the colours of a group differ most.
    let widest = |group: &[(Color, u64)]| {
        let range = |channel: usize| {
            let values = || group.iter().map(|(color, _)| color[channel]);
            values().max().unwrap_or(0) - values().min().unwrap_or(0)
        };
        let channel = (0..4).max_by_key(|channel| (range(*channel), Reverse(*channel)));
        channel.map_or((0, 0), |channel| (range(channel), channel))
    };
    let total = |group: &[(Color, u64)]| group.iter().map(|(_, count)| count).sum::<u64>();
    let measured = |group: Vec<(Color, u64)>| {
        let (range, channel) = widest(&group);
        (u64::from(range) * total(&group), channel, group)
    };
    let mut groups = vec![measured(colors)];
    while groups.len() < limit {
        let Some(index) = (0..groups.len()).max_by_key(|i| groups[*i].0) else {
            break;
        };
        if groups[index].0 == 0 {
            break;
        }
        let (_, channel, mut group) = groups.swap_remove(index);
        group.sort_by_key(|(color, _)| color[channel]);
        let half = total(&group) / 2;
        let mut before = 0;
        let middle = group.iter().position(|(_, count)| {
            before += count;
            before > half
        });
        // Something has to be on both sides.
        let middle = middle.unwrap_or(0).clamp(1, group.len() - 1);
        let rest = group.split_off(middle);
        groups.push(measured(group));
        groups.push(measured(rest));
    }
    let average = |group: &[(Color, u64)]| {
        let count = total(group);
        std::array::from_fn(|channel| {
            let sum: u64 = group.iter().map(|(c, n)| u64::from(c[channel]) * n).sum();
            ((sum + count / 2) / count) as u8
        })
    };
    groups.iter().map(|(_, _, group)| average(group)).collect()
}

impl Document {
    /// Exchanges the palette, up to 256 colours. In an indexed sprite, pixels
    /// take the closest new colour, or the one at the same position. Names go with
    /// the old one.
    pub fn set_palette(&mut self, colors: &[Color], keep_positions: bool) {
        self.set_named_palette(colors, &ColorNames::default(), keep_positions);
    }

    pub fn sort_palette(&mut self, by: PaletteOrder) {
        self.arrange(|palette, positions| positions.sort_by_key(|i| by.key(palette[*i])));
    }

    pub fn reverse_palette(&mut self) {
        self.arrange(|_, positions| positions.reverse());
    }

    /// The entry that means transparent stays where it is.
    fn arrange(&mut self, change: impl Fn(&[Color], &mut Vec<usize>)) {
        self.commit();
        let mut sprite = self.sprite().clone();
        let fixed = |i: &usize| sprite.is_transparent_index(*i);
        let count = sprite.palette().len();
        let mut positions: Vec<usize> = (0..count).filter(|i| !fixed(i)).collect();
        change(sprite.palette(), &mut positions);
        if let Some(index) = (0..count).find(fixed) {
            positions.insert(index, index);
        }
        let entries: Vec<_> = positions.iter().map(|old| (sprite.palette[*old], Some(*old))).collect();
        sprite.rebuild_palette(&entries);
        self.change_palette(sprite);
    }

    /// Makes a palette of the colours that are in use, or of up to `limit` that
    /// come close to them.
    pub fn palette_from_artwork(&mut self, limit: usize) {
        self.commit();
        let most = MAX_INDEXED - usize::from(self.sprite().is_indexed());
        let colors = reduced(self.sprite().color_counts(), limit.clamp(1, most));
        let names = self.sprite().color_names.follow(&self.sprite().palette, &colors);
        self.set_named_palette(&colors, &names, false);
    }

    pub(crate) fn change_palette(&mut self, sprite: Sprite) {
        if sprite != *self.sprite() {
            self.or_named(t!("core.palette_change.change_palette")).edit(None, |state| state.sprite = sprite);
            self.commit();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Image;

    const RED: Color = [255, 0, 0, 255];
    const GREEN: Color = [0, 255, 0, 255];
    const BLUE: Color = [0, 0, 255, 255];
    const GRAY: Color = [90, 90, 90, 255];

    /// One pixel of each colour, and a palette of the same.
    fn indexed(colors: &[Color]) -> Document {
        let image = Image::from_pixels(colors.len() as u32, 1, colors.to_vec());
        let mut doc = Document::from_sprite(Sprite::from_image(image));
        doc.palette_from_artwork(256);
        doc.convert_to_indexed();
        doc
    }

    fn row(doc: &Document) -> Vec<Color> {
        doc.sprite().flatten(0).pixels().to_vec()
    }

    #[test]
    fn sorting_keeps_the_artwork() {
        let colors = [BLUE, GRAY, RED, GREEN];
        let mut doc = indexed(&colors);
        assert_eq!(doc.sprite().palette(), [TRANSPARENT, BLUE, GRAY, RED, GREEN]);
        doc.sort_palette(PaletteOrder::Hue);
        assert_eq!(doc.sprite().palette(), [TRANSPARENT, GRAY, RED, GREEN, BLUE]);
        doc.reverse_palette();
        assert_eq!(doc.sprite().palette(), [TRANSPARENT, BLUE, GREEN, RED, GRAY]);
        for order in PaletteOrder::ALL {
            doc.sort_palette(order);
            assert_eq!(row(&doc), colors);
            assert!(doc.sprite().is_transparent_index(0));
        }
        doc.sort_palette(PaletteOrder::Luminance);
        doc.mark_saved();
        // Already sorted, which is no undo step.
        doc.sort_palette(PaletteOrder::Luminance);
        assert!(!doc.is_modified());
    }

    #[test]
    fn hues_go_around_the_circle() {
        let pink = [255, 0, 40, 255];
        let mut hues = [pink, BLUE, [0, 255, 255, 255], GREEN, [255, 255, 0, 255], RED];
        hues.sort_by_key(|color| PaletteOrder::Hue.key(*color));
        assert_eq!(hues[0], RED);
        assert_eq!(hues[2..4], [GREEN, [0, 255, 255, 255]]);
        assert_eq!(hues[5], pink);
    }

    #[test]
    fn another_palette_for_the_artwork() {
        let (dark, light) = ([100, 0, 0, 255], [150, 150, 255, 255]);
        let mut doc = indexed(&[RED, BLUE, GREEN]);
        doc.set_palette(&[light, dark], false);
        assert_eq!(doc.sprite().palette(), [TRANSPARENT, light, dark]);
        assert_eq!(row(&doc)[..2], [dark, light]);
        doc.undo();
        assert_eq!(row(&doc), [RED, BLUE, GREEN]);
        // The last one has no counterpart, and takes the closest.
        doc.set_palette(&[light, dark], true);
        assert_eq!(row(&doc)[..2], [light, dark]);
        assert!([light, dark].contains(&row(&doc)[2]));
    }

    #[test]
    fn the_transparent_entry_can_move() {
        for keep in [false, true] {
            let mut doc = indexed(&[RED, TRANSPARENT, BLUE]);
            doc.set_palette(&[RED, BLUE, TRANSPARENT, GREEN], keep);
            assert!(doc.sprite().is_transparent_index(2));
            let row = row(&doc);
            assert!(row[0][3] == 255 && row[1] == TRANSPARENT && row[2][3] == 255);
        }
        // Even when there is no room for one.
        let mut doc = indexed(&[RED]);
        let many: Vec<Color> = (0..300).map(|i| [i as u8, 1, (i / 256) as u8, 255]).collect();
        doc.set_palette(&many, false);
        assert_eq!(doc.sprite().palette().len(), 256);
        assert!(doc.sprite().is_transparent_index(0));
        // Nothing to draw with.
        doc.set_palette(&[TRANSPARENT], false);
        assert_eq!(doc.sprite().palette().len(), 256);
    }

    #[test]
    fn plain_colors_do_not_change() {
        let mut doc = Document::new(4, 4);
        doc.stamp(1, 1, 1, RED);
        doc.set_palette(&[GRAY], false);
        assert_eq!(doc.sprite().palette(), [GRAY]);
        assert_eq!(doc.active_cel().get(1, 1), Some(RED));
        // Without artwork there is nothing to take colours from.
        let mut doc = Document::new(4, 4);
        doc.palette_from_artwork(256);
        assert!(!doc.is_modified());
    }

    #[test]
    fn reducing_colors() {
        let ramp = (0..256).map(|i| [i as u8, 0, 0, 255]);
        let all: Vec<Color> = ramp.chain((0..200).map(|i| [0, 0, 55 + i as u8, 255])).collect();
        let mut doc = Document::from_sprite(Sprite::from_image(Image::from_pixels(456, 1, all)));
        for limit in [1, 2, 7, 256] {
            doc.palette_from_artwork(limit);
            assert_eq!(doc.sprite().palette().len(), limit);
        }
        doc.palette_from_artwork(2);
        let mut two = doc.sprite().palette().to_vec();
        two.sort_unstable();
        assert!(two[0][2] > 50 && two[1][0] > 100, "{two:?}");
        doc.convert_to_indexed();
        doc.palette_from_artwork(5);
        let used: HashSet<Color> = row(&doc).into_iter().collect();
        assert!(used.len() <= 5);
    }
}
