//! Indexed colour: pixels that name a palette entry instead of a colour.

use std::{
    collections::{HashMap, HashSet},
    sync::Arc,
};

use crate::{
    Color, Conversion, Image, LayerKind, Pixel, Sprite, TRANSPARENT, background::solid, dithering::Converter, frame_palettes::Colors,
    matching::{Usable, closest},
};

/// Most palette entries an indexed sprite can use.
pub const MAX_INDEXED: usize = 256;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ColorMode {
    #[default]
    Rgb,
    /// Only grays, see [`crate::gray`].
    Gray,
    Indexed {
        /// The palette entry that stands for "nothing here". Pixels do not use
        /// it: empty ones are [`TRANSPARENT`]. Only the background can, where
        /// nothing is empty.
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
        matches!(self.color_mode, ColorMode::Indexed { .. })
    }

    /// Whether a palette entry is the one that means transparent.
    pub fn is_transparent_index(&self, index: usize) -> bool {
        matches!(self.color_mode, ColorMode::Indexed { transparent } if index == transparent.into())
    }

    /// The colour a pixel of an image or tile stands for.
    /// That is by the palette of the active frame.
    pub fn resolve(&self, pixel: Pixel) -> Color {
        self.resolve_in(&self.palette, pixel)
    }

    /// The same with the palette of another frame.
    pub fn resolve_in(&self, palette: &[Color], pixel: Pixel) -> Color {
        match self.color_mode {
            ColorMode::Rgb | ColorMode::Gray => pixel,
            ColorMode::Indexed { .. } if pixel[3] == 0 => TRANSPARENT,
            ColorMode::Indexed { transparent } => {
                let color = palette.get(usize::from(pixel[0])).copied().unwrap_or([0, 0, 0, 255]);
                if pixel[0] == transparent { solid(color) } else { color }
            }
        }
    }

    /// The pixel that draws `color`: the closest palette entry in an indexed
    /// sprite, or a gray that is as light in a grayscale one. `index` settles which one when several look the same.
    pub fn pixel_for(&self, color: Color, index: Option<usize>) -> Pixel {
        self.pixel_in(&self.palette, color, index)
    }

    /// The same with the palette of another frame.
    pub(crate) fn pixel_in(&self, palette: &[Color], color: Color, index: Option<usize>) -> Pixel {
        let ColorMode::Indexed { transparent } = self.color_mode else {
            return self.as_shown(color);
        };
        if color[3] == 0 {
            return TRANSPARENT;
        }
        let usable = |i: &usize| *i != usize::from(transparent) && *i < MAX_INDEXED;
        index
            .filter(|i| usable(i) && palette.get(*i) == Some(&color))
            .or_else(|| {
                let most = palette.len().min(MAX_INDEXED);
                closest(&palette[..most], color, Usable { except: Some(transparent.into()), clear: true })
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
                let except = match self.color_mode {
                    ColorMode::Indexed { transparent } => Some(transparent.into()),
                    _ => None,
                };
                closest(palette, color, Usable { except, clear: false })
            })
    }

    /// Images holding colours, which leaves out tilemaps.
    pub(crate) fn pictures(&self) -> impl Iterator<Item = &Arc<Image>> {
        let layers = self.layers.iter().filter(|l| l.kind == LayerKind::Image);
        let tiles = self.tilesets.iter().flat_map(|t| &t.tiles);
        layers.flat_map(|l| l.cels.iter()).chain(tiles)
    }

    /// Those on the frames that have the palette in use, with all tiles.
    pub(crate) fn own_pictures(&self) -> impl Iterator<Item = &Arc<Image>> {
        let layers = self.layers.iter().filter(|l| l.kind == LayerKind::Image);
        let own = layers.flat_map(|layer| {
            let frames = layer.cels.unique((0..self.frames.len()).filter(|frame| self.uses_palette_in_use(*frame)));
            frames.into_iter().map(|frame| &layer.cels[frame])
        });
        own.chain(self.tilesets.iter().flat_map(|t| &t.tiles))
    }

    pub(crate) fn references(&self) -> impl Iterator<Item = &Arc<Image>> {
        self.layers.iter().filter(|layer| layer.is_reference()).flat_map(|layer| layer.cels.iter())
    }

    /// Rewrites every coloured pixel, also those of references. Images that were shared stay shared.
    pub(crate) fn map_pixels(&mut self, map: impl Fn(Pixel) -> Pixel) {
        self.map_images(None, |image, _| image.map(&map));
    }

    /// The same for whole images, with whether each is a picture to go by. Maybe
    /// only those that are on one frame.
    pub(crate) fn map_images(&mut self, frame: Option<usize>, mut map: impl FnMut(&Image, bool) -> Image) {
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
        for image in self.own_pictures() {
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
        let fits = |frame: usize| self.on_frame(frame).used_colors(MAX_INDEXED - 1).len() < MAX_INDEXED;
        self.palette_frames().into_iter().all(|(_, frame)| fits(frame))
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

    /// The same for all palettes, given with their numbers.
    fn indexed_palettes(&self, add_colors: bool) -> (Vec<(usize, Vec<Color>)>, u8) {
        let mut agreed = None;
        let palettes = self.palette_frames().into_iter().map(|(number, frame)| {
            let (mut palette, transparent) = self.on_frame(frame).indexed_palette(add_colors);
            let agreed = *agreed.get_or_insert(transparent);
            Self::agree_on_transparent(&mut palette, Some(transparent.into()), agreed);
            (number, palette)
        });
        let palettes = palettes.collect();
        (palettes, agreed.unwrap_or(0))
    }

    /// Switches to palette entries.
    pub(crate) fn make_indexed(&mut self, how: &Conversion) {
        if self.is_indexed() {
            return;
        }
        self.leave_gray_profile();
        let (palettes, transparent) = self.indexed_palettes(how.add_colors);
        let new = |(number, palette): &(usize, Vec<Color>)| (*number, Converter::new(palette, transparent, how));
        let mut converters: HashMap<usize, Converter> = palettes.iter().map(new).collect();
        self.map_by_palette(|palette, image, reference| match converters.get_mut(&palette) {
            Some(converter) if reference => converter.convert_plainly(image),
            Some(converter) => converter.convert(image),
            None => image.clone(),
        });
        for (number, palette) in palettes {
            self.put_palette(number, palette.into());
        }
        self.color_mode = ColorMode::Indexed { transparent };
    }

    /// The sprite still with plain colours, but one frame looks the way it would
    /// with palette entries.
    pub(crate) fn as_if_indexed(&self, how: &Conversion, frame: usize) -> Self {
        let (palettes, transparent) = self.indexed_palettes(how.add_colors);
        let wanted = palettes.into_iter().find(|(number, _)| *number == self.frames[frame].palette);
        let palette = wanted.map(|(_, palette)| palette).unwrap_or_default();
        let mut converter = Converter::new(&palette, transparent, how);
        let mut new = self.clone();
        new.map_images(Some(frame), |image, reference| {
            let image = if reference { converter.convert_plainly(image) } else { converter.convert(image) };
            image.map(|pixel| if pixel[3] == 0 { TRANSPARENT } else { palette[usize::from(pixel[0])] })
        });
        new
    }

    /// Whether any pixel refers to a palette entry, also in references.
    fn uses_entry(&self, index: usize) -> bool {
        let mut images = self.pictures().chain(self.references()).filter(|image| !image.is_blank());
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
        if self.uses_entry(old.into()) {
            // The background still needs it.
            let own = self.palette.get(usize::from(old)).copied();
            if let Some(color) = own.filter(|color| color[3] != 255) {
                Arc::make_mut(&mut self.palette)[usize::from(old)] = solid(color);
            }
            for other in self.other_palettes_mut() {
                if let Some(color) = other.palette.get(usize::from(old)).copied().filter(|color| color[3] != 255) {
                    Arc::make_mut(&mut other.palette)[usize::from(old)] = solid(color);
                }
            }
        }
        let mut former = self.all_former_colors();
        if let Some(color) = former.get_mut(usize::from(old)) {
            // Nothing was drawn with it so far.
            *color = self.palette[usize::from(old)];
        }
        self.color_mode = ColorMode::Indexed { transparent: index as u8 };
        // All palettes have to go on meaning the same.
        for other in self.other_palettes_mut() {
            if let Some(former) = &mut other.former
                && let Some(color) = other.palette.get(usize::from(old))
                && usize::from(old) < former.len()
            {
                Arc::make_mut(former)[usize::from(old)] = *color;
            }
        }
        if !used {
            self.keep_former(former);
            return;
        }
        let color = self.palette[index];
        let alike = |i: &usize| {
            let same = |other: &Colors| {
                let former = other.former.as_ref().unwrap_or(&other.palette);
                other.palette.get(*i).is_some_and(|color| Some(color) == other.palette.get(index))
                    && former.get(*i) == former.get(index)
            };
            *i != index && self.palette[*i] == color && former[*i] == former[index] && self.other_palettes().all(same)
        };
        let same = (0..self.palette.len().min(MAX_INDEXED)).find(alike);
        let trades = same.is_none() && usize::from(old) < self.palette.len();
        let new = same.unwrap_or_else(|| {
            let mut palette = self.palette.to_vec();
            let place = if usize::from(old) < palette.len() { usize::from(old) } else { palette.len() };
            let traded = |colors: &Arc<[Color]>| -> Arc<[Color]> {
                let mut colors = colors.to_vec();
                colors.resize(colors.len().max(index.max(place) + 1), [0, 0, 0, 255]);
                colors.swap(index, place);
                colors.into()
            };
            let swapped = |at: usize| Some(if at == index { place } else if at == place { index } else { at });
            if place < palette.len() {
                self.color_names = self.color_names.moved(swapped);
            }
            for other in self.other_palettes_mut() {
                other.palette = traded(&other.palette);
                other.former = other.former.as_ref().map(traded);
                other.names = other.names.moved(swapped);
            }
            let new = if usize::from(old) < palette.len() {
                palette.swap(index, old.into());
                former.swap(index, old.into());
                old.into()
            } else {
                // Files can have one that is not in the palette.
                palette.push(color);
                former.push(former[index]);
                palette.len() - 1
            };
            self.palette = palette.into();
            new
        });
        self.keep_former(former);
        let new = index_pixel(new as u8);
        self.map_pixels(|pixel| match usize::from(pixel[0]) {
            _ if pixel[3] == 0 => pixel,
            place if place == index => new,
            // Only on the background.
            place if place == usize::from(old) && trades => index_pixel(index as u8),
            _ => pixel,
        });
    }

    /// Switches to plain colours, which changes nothing visible.
    pub(crate) fn make_rgb(&mut self) {
        if self.is_gray() {
            self.leave_gray_profile();
            self.color_mode = ColorMode::Rgb;
        }
        if self.is_indexed() {
            let old = self.clone();
            let palettes: HashMap<usize, &[Color]> =
                old.palette_frames().into_iter().map(|(number, frame)| (number, old.palette_of(frame))).collect();
            self.map_by_palette(|palette, image, _| {
                let palette = palettes.get(&palette).copied().unwrap_or(&old.palette);
                image.map(|pixel| old.resolve_in(palette, pixel))
            });
            self.color_mode = ColorMode::Rgb;
            self.former_colors = None;
            self.other_palettes_mut().for_each(|other| other.former = None);
        }
    }
}

/// Roughly how strongly the eye reacts to each channel.
pub(crate) const WEIGHTS: [u32; 4] = [2, 4, 3, 4];
