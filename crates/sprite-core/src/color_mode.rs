//! Indexed colour: pixels that name a palette entry instead of a colour.

use std::{
    collections::{HashMap, HashSet},
    sync::Arc,
};

use crate::{Color, Conversion, Image, LayerKind, Pixel, Sprite, TRANSPARENT, dithering::Converter};

/// Most palette entries an indexed sprite can use.
pub const MAX_INDEXED: usize = 256;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ColorMode {
    #[default]
    Rgb,
    Indexed {
        /// The palette entry that stands for "nothing here". Pixels never use
        /// it: empty ones are [`TRANSPARENT`].
        transparent: u8,
    },
}

/// How an indexed image stores a palette entry.
pub(crate) fn index_pixel(index: u8) -> Pixel {
    [index, 0, 0, 255]
}

impl Sprite {
    pub fn color_mode(&self) -> ColorMode {
        self.color_mode
    }

    pub fn is_indexed(&self) -> bool {
        self.color_mode != ColorMode::Rgb
    }

    /// Whether a palette entry is the one that means transparent.
    pub fn is_transparent_index(&self, index: usize) -> bool {
        matches!(self.color_mode, ColorMode::Indexed { transparent } if index == transparent.into())
    }

    /// The colour a pixel of an image or tile stands for.
    pub fn resolve(&self, pixel: Pixel) -> Color {
        match self.color_mode {
            ColorMode::Rgb => pixel,
            ColorMode::Indexed { .. } if pixel[3] == 0 => TRANSPARENT,
            ColorMode::Indexed { .. } => {
                let color = self.palette.get(usize::from(pixel[0]));
                color.copied().unwrap_or([0, 0, 0, 255])
            }
        }
    }

    /// The pixel that draws `color`: the closest palette entry in an indexed
    /// sprite. `index` settles which one when several look the same.
    pub fn pixel_for(&self, color: Color, index: Option<usize>) -> Pixel {
        let ColorMode::Indexed { transparent } = self.color_mode else {
            return color;
        };
        if color[3] == 0 {
            return TRANSPARENT;
        }
        let usable = |i: &usize| *i != usize::from(transparent) && *i < MAX_INDEXED;
        index
            .filter(|i| usable(i) && self.palette.get(*i) == Some(&color))
            .or_else(|| {
                (0..self.palette.len())
                    .filter(usable)
                    .min_by_key(|i| distance(self.palette[*i], color))
            })
            .map_or(TRANSPARENT, |i| index_pixel(i as u8))
    }

    /// The palette entry that looks most like `color`, leaving out transparent ones.
    /// `index` settles which one when several look the same.
    pub(crate) fn closest_entry(&self, color: Color, index: Option<usize>) -> Option<usize> {
        let palette = self.palette();
        let usable = |i: &usize| palette[*i][3] != 0 && !self.is_transparent_index(*i);
        index
            .filter(|i| palette.get(*i) == Some(&color) && usable(i))
            .or_else(|| {
                let entries = (0..palette.len()).filter(usable);
                entries.min_by_key(|i| distance(palette[*i], color))
            })
    }

    /// Images holding colours, which leaves out tilemaps.
    pub(crate) fn pictures(&self) -> impl Iterator<Item = &Arc<Image>> {
        let layers = self.layers.iter().filter(|l| l.kind == LayerKind::Image);
        let tiles = self.tilesets.iter().flat_map(|t| &t.tiles);
        layers.flat_map(|l| l.cels.iter()).chain(tiles)
    }

    /// Rewrites every coloured pixel, also those of references. Images that were shared stay shared.
    pub(crate) fn map_pixels(&mut self, map: impl Fn(Pixel) -> Pixel) {
        self.map_images(None, |image, _| image.map(&map));
    }

    /// The same for whole images, with whether each is a picture to go by. Maybe
    /// only those that are on one frame.
    fn map_images(&mut self, frame: Option<usize>, mut map: impl FnMut(&Image, bool) -> Image) {
        // The keys stay valid because the old images are kept alive here.
        let mut done: HashMap<*const Image, (Arc<Image>, Arc<Image>)> = HashMap::new();
        let layers = self.layers.iter_mut();
        let layers = layers.filter(|l| matches!(l.kind, LayerKind::Image | LayerKind::Reference));
        let cels = layers.flat_map(|l| {
            let reference = l.is_reference();
            let only = frame.map(|frame| Arc::as_ptr(&l.cels[frame]));
            let wanted = l.cels.iter_mut().filter(move |cel| only.is_none_or(|only| only == Arc::as_ptr(cel)));
            wanted.map(move |cel| (cel, reference))
        });
        let tiles = self.tilesets.iter_mut().flat_map(|t| &mut t.tiles).map(|tile| (tile, false));
        for (image, reference) in cels.chain(tiles) {
            if image.is_blank() {
                continue;
            }
            let (_, new) = done
                .entry(Arc::as_ptr(image))
                .or_insert_with(|| (Arc::clone(image), Arc::new(map(image, reference))));
            *image = Arc::clone(new);
        }
    }

    /// Up to `limit` + 1 different colours, in order of appearance.
    fn used_colors(&self, limit: usize) -> Vec<Color> {
        let mut images = HashSet::new();
        let mut seen = HashSet::new();
        let mut colors = Vec::new();
        for image in self.pictures() {
            if image.is_blank() || !images.insert(Arc::as_ptr(image)) {
                continue;
            }
            let mut last = TRANSPARENT;
            for pixel in image.sheets().flatten().filter(|p| p[3] != 0) {
                if *pixel != last && seen.insert(*pixel) {
                    colors.push(*pixel);
                    if colors.len() > limit {
                        return colors;
                    }
                }
                last = *pixel;
            }
        }
        colors
    }

    /// Whether the palette can have all colours of the artwork.
    pub(crate) fn fits_palette(&self) -> bool {
        self.used_colors(MAX_INDEXED - 1).len() < MAX_INDEXED
    }

    /// What the palette has to be like for palette entries, and the one that
    /// means transparent. Colours it lacks are added as long as they all fit.
    fn indexed_palette(&self, add_colors: bool) -> (Vec<Color>, u8) {
        let mut palette = self.palette.to_vec();
        let transparent = match palette.iter().take(MAX_INDEXED).position(|c| c[3] == 0) {
            Some(index) => index,
            None => {
                palette.insert(0, TRANSPARENT);
                0
            }
        };
        let used = if add_colors { self.used_colors(MAX_INDEXED - 1) } else { Vec::new() };
        if used.len() < MAX_INDEXED {
            let known: HashSet<Color> = palette.iter().copied().collect();
            palette.extend(used.iter().filter(|c| !known.contains(*c)));
            if palette.len() > MAX_INDEXED {
                // Make room by dropping entries nothing uses.
                let used: HashSet<Color> = used.into_iter().collect();
                let mut excess = palette.len() - MAX_INDEXED;
                let mut index = palette.len();
                while excess > 0 && index > 0 {
                    index -= 1;
                    if index != transparent && !used.contains(&palette[index]) {
                        palette.remove(index);
                        excess -= 1;
                    }
                }
            }
        }
        // Dropping entries may have moved the transparent one.
        let transparent = palette
            .iter()
            .take(MAX_INDEXED)
            .position(|c| c[3] == 0)
            .unwrap_or(transparent);
        // Doubles can still keep it above the limit.
        palette.truncate(MAX_INDEXED);
        (palette, transparent as u8)
    }

    /// Switches to palette entries.
    pub(crate) fn make_indexed(&mut self, how: &Conversion) {
        if self.is_indexed() {
            return;
        }
        let (palette, transparent) = self.indexed_palette(how.add_colors);
        let mut converter = Converter::new(&palette, transparent, *how);
        self.map_images(None, |image, reference| {
            if reference { converter.convert_plainly(image) } else { converter.convert(image) }
        });
        self.palette = palette.into();
        self.color_mode = ColorMode::Indexed { transparent };
    }

    /// The sprite still with plain colours, but one frame looks the way it would
    /// with palette entries.
    pub(crate) fn as_if_indexed(&self, how: &Conversion, frame: usize) -> Self {
        let (palette, transparent) = self.indexed_palette(how.add_colors);
        let mut converter = Converter::new(&palette, transparent, *how);
        let mut new = self.clone();
        new.map_images(Some(frame), |image, reference| {
            let image = if reference { converter.convert_plainly(image) } else { converter.convert(image) };
            image.map(|pixel| if pixel[3] == 0 { TRANSPARENT } else { palette[usize::from(pixel[0])] })
        });
        new
    }

    /// Whether any pixel refers to a palette entry, also in references.
    fn uses_entry(&self, index: usize) -> bool {
        let references = self.layers.iter().filter(|layer| layer.is_reference()).flat_map(|layer| layer.cels.iter());
        let mut images = self.pictures().chain(references).filter(|image| !image.is_blank());
        images.any(|image| image.sheets().flatten().any(|pixel| pixel[3] != 0 && usize::from(pixel[0]) == index))
    }

    /// Makes another palette entry the one that means transparent, without
    /// changing how anything looks. What is drawn with it goes to an entry of the
    /// same colour. If there is none, the two entries trade places.
    pub(crate) fn set_transparent_index(&mut self, index: usize) {
        let ColorMode::Indexed { transparent: old } = self.color_mode else {
            return;
        };
        if index >= self.palette.len().min(MAX_INDEXED) || index == usize::from(old) {
            return;
        }
        let used = self.uses_entry(index);
        self.color_mode = ColorMode::Indexed { transparent: index as u8 };
        if !used {
            return;
        }
        let color = self.palette[index];
        let same = (0..self.palette.len().min(MAX_INDEXED)).find(|i| *i != index && self.palette[*i] == color);
        let new = same.unwrap_or_else(|| {
            let mut palette = self.palette.to_vec();
            let new = if usize::from(old) < palette.len() {
                palette.swap(index, old.into());
                old.into()
            } else {
                // Files can have one that is not in the palette.
                palette.push(color);
                palette.len() - 1
            };
            self.palette = palette.into();
            new
        });
        let new = index_pixel(new as u8);
        self.map_pixels(|pixel| if pixel[3] != 0 && usize::from(pixel[0]) == index { new } else { pixel });
    }

    /// Switches to plain colours, which changes nothing visible.
    pub(crate) fn make_rgb(&mut self) {
        if self.is_indexed() {
            let old = self.clone();
            self.map_pixels(|pixel| old.resolve(pixel));
            self.color_mode = ColorMode::Rgb;
        }
    }

    /// Removes a palette entry. Pixels using it take the closest other one.
    pub(crate) fn remove_palette_entry(&mut self, index: usize) {
        let color = self.palette[index];
        let mut palette = self.palette.to_vec();
        palette.remove(index);
        self.palette = palette.into();
        if let ColorMode::Indexed { transparent } = &mut self.color_mode {
            *transparent -= u8::from(usize::from(*transparent) > index);
            let replacement = self.pixel_for(color, None);
            self.map_pixels(|pixel| match usize::from(pixel[0]) {
                _ if pixel[3] == 0 => pixel,
                i if i == index => replacement,
                i if i > index => index_pixel(pixel[0] - 1),
                _ => pixel,
            });
        }
    }
}

/// Roughly how strongly the eye reacts to each channel.
pub(crate) const WEIGHTS: [u32; 4] = [2, 4, 3, 4];

fn distance(a: Color, b: Color) -> u32 {
    (0..4).map(|i| WEIGHTS[i] * u32::from(a[i].abs_diff(b[i])).pow(2)).sum()
}
