//! Palettes that differ between frames.
//!
//! A sprite has one palette in use, which is that of the active frame. All that
//! draws or changes colors goes by it. The others are put aside until a frame
//! that has them becomes the active one. Frames next to each other can share a
//! palette, and then a change is for all of them.

use std::{borrow::Cow, collections::HashMap, sync::Arc};

use crate::{Color, ColorMode, Document, Frame, Image, LayerKind, MAX_INDEXED, MAX_TILES, Pixel, Sprite, TRANSPARENT, Tile, color_names::ColorNames};

/// A palette, with what belongs to it.
#[derive(Clone, Debug)]
pub(crate) struct Colors {
    pub(crate) palette: Arc<[Color]>,
    /// See [`Sprite::former_colors`].
    pub(crate) former: Option<Arc<[Color]>>,
    pub(crate) names: ColorNames,
}

impl Colors {
    /// Whether files would see no difference.
    fn is_like(&self, other: &Self) -> bool {
        self.palette == other.palette && self.names == other.names
    }
}

/// The palettes of a sprite with more than one.
#[derive(Clone, Debug, Default)]
pub(crate) struct FramePalettes {
    /// All of them in the order of the frames, or nothing if there is only one.
    /// What it has for the one in use means nothing.
    all: Vec<Colors>,
    current: usize,
}

impl PartialEq for Sprite {
    fn eq(&self, other: &Self) -> bool {
        // All that there is, so that nothing new gets forgotten.
        let Self {
            width, height, layers, frames, palette, former_colors, color_names, palettes, color_mode, color_profile, tilesets, tags, slices,
            blend_groups, layer_ids, grid, user_data, pixel_shape, external_files,
        } = self;
        let durations = |frames: &[Frame]| frames.iter().map(|frame| frame.duration_ms).collect::<Vec<_>>();
        let same_palettes = if palettes.all.is_empty() && other.palettes.all.is_empty() {
            *palette == other.palette && *former_colors == other.former_colors && *color_names == other.color_names
        } else {
            // It does not matter which one is in use.
            frames.len() == other.frames.len()
                && std::iter::zip(frames, &other.frames).all(|(a, b)| {
                    let (a, b) = (self.colors(a.palette), other.colors(b.palette));
                    (Arc::ptr_eq(a.0, b.0) || a.0 == b.0) && a.1 == b.1
                }) && std::iter::zip(frames, &other.frames).all(|(a, b)| {
                    self.names_by_number(a.palette) == other.names_by_number(b.palette)
                })
        };
        same_palettes
            && (*width, *height, *color_mode) == (other.width, other.height, other.color_mode)
            && (*blend_groups, *layer_ids, *grid) == (other.blend_groups, other.layer_ids, other.grid)
            && *pixel_shape == other.pixel_shape
            && *color_profile == other.color_profile
            && durations(frames) == durations(&other.frames)
            && *layers == other.layers
            && *tilesets == other.tilesets
            && *tags == other.tags
            && *slices == other.slices
            && *user_data == other.user_data
            && *external_files == other.external_files
    }
}

impl Eq for Sprite {}

impl Sprite {
    /// A palette by its number, with its former colors.
    pub(crate) fn colors(&self, palette: usize) -> (&Arc<[Color]>, Option<&Arc<[Color]>>) {
        if palette == self.palettes.current {
            (&self.palette, self.former_colors.as_ref())
        } else {
            let colors = &self.palettes.all[palette];
            (&colors.palette, colors.former.as_ref())
        }
    }

    fn names_by_number(&self, palette: usize) -> &ColorNames {
        if palette == self.palettes.current { &self.color_names } else { &self.palettes.all[palette].names }
    }

    /// The names of the colors in [`Self::palette_of`].
    pub fn color_names_of(&self, frame: usize) -> &ColorNames {
        self.names_by_number(self.frames[frame].palette)
    }

    /// All about a palette, for keeping it.
    fn copy_of(&self, palette: usize) -> Colors {
        let (colors, former) = self.colors(palette);
        Colors { palette: Arc::clone(colors), former: former.cloned(), names: self.names_by_number(palette).clone() }
    }

    fn put_in_use(&mut self, colors: Colors) {
        (self.palette, self.former_colors, self.color_names) = (colors.palette, colors.former, colors.names);
    }

    /// The colors that a frame is shown with. [`Self::palette`] has those of the
    /// active frame.
    pub fn palette_of(&self, frame: usize) -> &[Color] {
        self.shared_palette_of(frame)
    }

    pub(crate) fn shared_palette_of(&self, frame: usize) -> &Arc<[Color]> {
        self.colors(self.frames[frame].palette).0
    }

    /// Whether there are frames with another palette than others.
    pub fn has_several_palettes(&self) -> bool {
        !self.palettes.all.is_empty()
    }

    /// Whether two frames share their palette, so that changes are for both.
    pub fn share_palette(&self, a: usize, b: usize) -> bool {
        self.frames[a].palette == self.frames[b].palette
    }

    /// Whether it is the palette in use that a frame has.
    pub(crate) fn uses_palette_in_use(&self, frame: usize) -> bool {
        self.frames[frame].palette == self.palettes.current
    }

    /// The former colors and palettes that are not in use.
    pub(crate) fn other_palettes(&self) -> impl Iterator<Item = &Colors> {
        let others = self.palettes.all.iter().enumerate();
        others.filter(|(index, _)| *index != self.palettes.current).map(|(_, colors)| colors)
    }

    /// The same to change them.
    pub(crate) fn other_palettes_mut(&mut self) -> impl Iterator<Item = &mut Colors> {
        let current = self.palettes.current;
        let others = self.palettes.all.iter_mut().enumerate();
        others.filter(move |(index, _)| *index != current).map(|(_, colors)| colors)
    }

    /// Gives every frame a palette. None of them has former colors.
    pub(crate) fn set_palettes(&mut self, palettes: &[(Arc<[Color]>, ColorNames)]) {
        let mut all: Vec<Colors> = Vec::new();
        for (frame, (palette, names)) in std::iter::zip(&mut self.frames, palettes) {
            if all.last().is_none_or(|last| last.palette != *palette || last.names != *names) {
                all.push(Colors { palette: Arc::clone(palette), former: None, names: names.clone() });
            }
            frame.palette = all.len() - 1;
        }
        self.use_palettes(all, 0);
    }

    fn use_palettes(&mut self, mut all: Vec<Colors>, frame: usize) {
        let current = self.frames[frame].palette;
        self.put_in_use(all[current].clone());
        if all.len() == 1 {
            all.clear();
        }
        self.palettes = FramePalettes { all, current };
    }

    /// Gives all frames the same palette, without former colors and names.
    pub(crate) fn use_one_palette(&mut self, palette: Arc<[Color]>) {
        self.palettes = FramePalettes::default();
        self.frames.iter_mut().for_each(|frame| frame.palette = 0);
        self.put_in_use(Colors { palette, former: None, names: ColorNames::default() });
    }

    /// Adds a color to the palette with a number.
    pub(crate) fn extend_palette(&mut self, number: usize, color: Color) {
        let current = number == self.palettes.current;
        let palette = if current { &mut self.palette } else { &mut self.palettes.all[number].palette };
        *palette = palette.iter().copied().chain([color]).collect();
    }

    /// Exchanges the palette with a number, without its former colors. Names stay
    /// with their colors.
    pub(crate) fn put_palette(&mut self, number: usize, palette: Arc<[Color]>) {
        let old = self.copy_of(number);
        let new = Colors { names: old.names.follow(&old.palette, &palette), palette, former: None };
        if number == self.palettes.current {
            self.put_in_use(new);
        } else {
            self.palettes.all[number] = new;
        }
    }

    /// Uses the palette of a frame.
    pub(crate) fn use_palette_of(&mut self, frame: usize) {
        let wanted = self.frames[frame].palette;
        if wanted != self.palettes.current {
            let current = self.palettes.current;
            self.palettes.all[current] = self.copy_of(current);
            self.put_in_use(self.palettes.all[wanted].clone());
            self.palettes.current = wanted;
        }
    }

    /// Puts the palettes in order after frames have been moved, added or removed,
    /// and uses that of one frame. Frames that got others in between go on with
    /// palettes of their own, just like they would after saving.
    pub(crate) fn settle_palettes(&mut self, frame: usize) {
        if self.palettes.all.is_empty() {
            debug_assert!(self.frames.iter().all(|frame| frame.palette == 0));
            return;
        }
        let mut all: Vec<Colors> = Vec::new();
        let mut last = None;
        let mut frames = std::mem::take(&mut self.frames);
        for frame in &mut frames {
            if last != Some(frame.palette) {
                last = Some(frame.palette);
                all.push(self.copy_of(frame.palette));
            }
            frame.palette = all.len() - 1;
        }
        self.frames = frames;
        self.use_palettes(all, frame);
    }

    /// The same sprite while the palette of some frame is in use.
    pub(crate) fn on_frame(&self, frame: usize) -> Cow<'_, Self> {
        if self.uses_palette_in_use(frame) {
            return Cow::Borrowed(self);
        }
        let mut other = self.clone();
        other.use_palette_of(frame);
        Cow::Owned(other)
    }

    /// Only one frame, with its own palette.
    pub(crate) fn keep_only_frame(&mut self, frame: usize) {
        self.use_palette_of(frame);
        self.palettes = FramePalettes::default();
        self.frames = vec![Frame { duration_ms: self.frames[frame].duration_ms, palette: 0 }];
    }

    /// One frame for each palette, with the number of that.
    pub(crate) fn palette_frames(&self) -> Vec<(usize, usize)> {
        let mut found: Vec<(usize, usize)> = Vec::new();
        for (index, frame) in self.frames.iter().enumerate() {
            if found.iter().all(|(palette, _)| *palette != frame.palette) {
                found.push((frame.palette, index));
            }
        }
        found
    }

    /// The first frame that has each image, by its address.
    pub(crate) fn frames_of_images(&self) -> HashMap<*const Image, usize> {
        let mut found = HashMap::new();
        for layer in &self.layers {
            for frame in layer.cels.firsts() {
                found.entry(Arc::as_ptr(&layer.cels[frame])).or_insert(frame);
            }
        }
        found
    }

    /// Changes all pictures, also those of references. `map` gets the number of
    /// the palette of a frame that has it, and whether it is a reference. Where
    /// several palettes make linked cels or tiles come out differently, they
    /// become several, as far as there is room for more tiles.
    pub(crate) fn map_by_palette(&mut self, mut map: impl FnMut(usize, &Image, bool) -> Image) {
        // The keys stay valid because the old images are kept alive here.
        type Changed = (Arc<Image>, Arc<Image>);
        let mut done: HashMap<(*const Image, usize, bool), Changed> = HashMap::new();
        let mut changed = |palette: usize, image: &Arc<Image>, reference: bool| {
            if image.is_blank() {
                return Arc::clone(image);
            }
            let key = (Arc::as_ptr(image), palette, reference);
            let make = || (Arc::clone(image), Arc::new(map(palette, image, reference)));
            Arc::clone(&done.entry(key).or_insert_with(make).1)
        };
        let of_frames: Vec<usize> = self.frames.iter().map(|frame| frame.palette).collect();
        for layer in &mut self.layers {
            if matches!(layer.kind, LayerKind::Image | LayerKind::Reference) {
                let reference = layer.is_reference();
                layer.cels.map_frames(|frame, image| changed(of_frames[frame], image, reference));
            }
        }
        for index in 0..self.tilesets.len() {
            // The palettes that its tiles are shown with.
            let mut palettes: Vec<usize> = Vec::new();
            for layer in self.layers.iter().filter(|layer| layer.tileset() == Some(index)) {
                for (frame, palette) in of_frames.iter().enumerate() {
                    if !palettes.contains(palette) && !layer.cels[frame].is_blank() {
                        palettes.push(*palette);
                    }
                }
            }
            palettes.sort_unstable();
            let first = palettes.first().copied().unwrap_or(self.palettes.current);
            let set = &mut self.tilesets[index];
            let old = std::mem::take(&mut set.tiles);
            set.tiles = old.iter().map(|tile| changed(first, tile, false)).collect();
            // Where a tile has another one instead, by the palette.
            let mut others: HashMap<(usize, usize), u16> = HashMap::new();
            for palette in palettes.into_iter().skip(1) {
                for (number, tile) in old.iter().enumerate() {
                    let new = changed(palette, tile, false);
                    if new == set.tiles[number] {
                        continue;
                    }
                    let known = others.iter().find(|((_, from), to)| *from == number && set.tiles[usize::from(**to)] == new);
                    let place = match known {
                        Some((_, place)) => *place,
                        None if set.tiles.len() < MAX_TILES => {
                            let data = set.tile_user_data(number).clone();
                            set.tiles.push(new);
                            let place = set.tiles.len() - 1;
                            if !data.is_empty() {
                                set.set_tile_user_data(place, data);
                            }
                            place as u16
                        }
                        None => continue,
                    };
                    others.insert((palette, number), place);
                }
            }
            if others.is_empty() {
                continue;
            }
            for layer in self.layers.iter_mut().filter(|layer| layer.tileset() == Some(index)) {
                let mut known: HashMap<(*const Image, usize), Arc<Image>> = HashMap::new();
                layer.cels.map_frames(|frame, cells| {
                    let palette = of_frames[frame];
                    let new = known.entry((Arc::as_ptr(cells), palette)).or_insert_with(|| {
                        Arc::new(cells.map(|cell| {
                            let tile = Tile::from_pixel(cell);
                            match others.get(&(palette, usize::from(tile.index))) {
                                Some(place) if cell[3] != 0 => Tile { index: *place, ..tile }.to_pixel(),
                                _ => cell,
                            }
                        }))
                    });
                    Arc::clone(new)
                });
            }
        }
    }

    /// Changes the pixels on the frames that have the palette in use.
    pub(crate) fn map_own_pixels(&mut self, map: impl Fn(Pixel) -> Pixel) {
        let current = self.palettes.current;
        self.map_by_palette(|palette, image, _| if palette == current { image.map(&map) } else { image.clone() });
    }

    /// Moves what means transparent in the palette in use to where the other ones
    /// have it. All of them have to agree on that. `entry` is where it is now.
    pub(crate) fn agree_on_transparent(palette: &mut Vec<Color>, entry: Option<usize>, wanted: u8) {
        let wanted = usize::from(wanted);
        if entry == Some(wanted) {
            return;
        }
        if let Some(entry) = entry {
            palette.remove(entry);
        }
        palette.resize(palette.len().max(wanted), [0, 0, 0, 255]);
        palette.insert(wanted, TRANSPARENT);
        palette.truncate(MAX_INDEXED);
    }

    /// The entry that all palettes have to have for what is transparent, if there
    /// is more than one.
    pub(crate) fn agreed_transparent(&self) -> Option<u8> {
        match self.color_mode {
            ColorMode::Indexed { transparent } if self.has_several_palettes() => Some(transparent),
            _ => None,
        }
    }
}

impl Document {
    /// Whether some frames could get a palette of their own, which are given in
    /// order.
    pub fn can_separate_palette(&self, frames: &[usize]) -> bool {
        let sprite = self.sprite();
        let shared = |frame: usize| !frames.contains(&frame) && frames.iter().any(|own| sprite.share_palette(*own, frame));
        !frames.is_empty() && (0..sprite.frames.len()).any(shared)
    }

    /// Gives some frames a palette of their own, that starts out the same. From
    /// then on, changing a color there is not for the frames around them.
    pub fn separate_palette(&mut self, frames: &[usize]) {
        if !self.can_separate_palette(frames) {
            return;
        }
        self.named(t!("core.frame_palettes.separate_palette")).edit(None, |state| {
            let sprite = &mut state.sprite;
            let mut all: Vec<Colors> = sprite.all_colors();
            // Each run gets another one, wherever the frames have been together.
            for (index, frame) in frames.iter().enumerate() {
                let old = sprite.frames[*frame].palette;
                let goes_on = index.checked_sub(1).map(|before| frames[before]).filter(|before| before + 1 == *frame);
                match goes_on.map(|before| sprite.frames[before].palette) {
                    Some(palette) if all[palette].is_like(&all[old]) => sprite.frames[*frame].palette = palette,
                    _ => {
                        all.push(all[old].clone());
                        sprite.frames[*frame].palette = all.len() - 1;
                    }
                }
            }
            sprite.use_palettes(all, state.frame);
        });
    }

    /// Whether [`Self::join_palette`] would do anything.
    pub fn can_join_palette(&self, frames: &[usize]) -> bool {
        let before = frames.first().and_then(|first| first.checked_sub(1));
        before.is_some_and(|before| frames.iter().any(|frame| !self.sprite().share_palette(before, *frame)))
    }

    /// Has some frames share the palette of the one before them. In an indexed
    /// sprite, their pixels keep their places in the palette.
    pub fn join_palette(&mut self, frames: &[usize]) {
        if !self.can_join_palette(frames) {
            return;
        }
        self.named(t!("core.frame_palettes.join_palettes")).edit(None, |state| {
            let sprite = &mut state.sprite;
            let all = sprite.all_colors();
            let palette = sprite.frames[frames[0] - 1].palette;
            frames.iter().for_each(|frame| sprite.frames[*frame].palette = palette);
            // What comes next may have been the same before.
            let mut next = frames[frames.len() - 1] + 1;
            while next < sprite.frames.len() && all[sprite.frames[next].palette].is_like(&all[palette]) {
                sprite.frames[next].palette = palette;
                next += 1;
            }
            sprite.use_palettes(all, state.frame);
        });
    }
}

impl Sprite {
    /// All palettes by their number, also if there is only one.
    fn all_colors(&self) -> Vec<Colors> {
        let count = self.palettes.all.len().max(1);
        (0..count).map(|index| self.copy_of(index)).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        Adjustment, CelRange, Conversion, Effect, Excerpt, GifOptions, NewTileset, PaletteOrder, TileFlips, decode_aseprite, decode_image,
        encode_aseprite, encode_gif,
    };

    const RED: Color = [255, 0, 0, 255];
    const GREEN: Color = [0, 255, 0, 255];
    const BLUE: Color = [0, 0, 255, 255];
    const GRAY: Color = [90, 90, 90, 255];

    /// Three frames with a red pixel, linked. The last two have green instead.
    fn sample() -> Document {
        let mut doc = Document::new(2, 1);
        doc.set_palette(&[TRANSPARENT, RED, BLUE, GRAY], false);
        doc.convert_to_indexed();
        doc.stamp(0, 0, 1, doc.sprite().pixel_for(RED, None));
        doc.commit();
        doc.toggle_layer_continuous(0);
        doc.add_frame(true);
        doc.add_frame(true);
        doc.separate_palette(&[1, 2]);
        doc.set_palette_color(1, GREEN);
        doc.commit();
        doc
    }

    fn colors(doc: &Document) -> Vec<Color> {
        let sprite = doc.sprite();
        (0..sprite.frames.len()).map(|frame| sprite.flatten(frame).pixels()[0]).collect()
    }

    /// Whether a file gives back the same.
    #[track_caller]
    fn check(doc: &Document) {
        let loaded = decode_aseprite(&encode_aseprite(doc.sprite())).unwrap();
        assert!(loaded.unsupported.is_empty(), "{:?}", loaded.unsupported);
        let mut saved = Sprite { former_colors: None, ..doc.sprite().clone() };
        saved.other_palettes_mut().for_each(|other| other.former = None);
        assert_eq!(loaded.sprite, saved);
    }

    #[test]
    fn changes_are_for_the_frames_that_share_a_palette() {
        let mut doc = sample();
        assert_eq!((colors(&doc), doc.active_frame()), (vec![RED, GREEN, GREEN], 2));
        assert_eq!((doc.sprite().palette()[1], doc.sprite().palette_of(0)[1]), (GREEN, RED));
        check(&doc);
        doc.select_frame(0);
        assert_eq!(doc.sprite().palette()[1], RED);
        doc.set_palette_color(1, BLUE);
        assert_eq!(colors(&doc), [BLUE, GREEN, GREEN]);
        doc.undo();
        doc.undo();
        assert_eq!(colors(&doc), [RED; 3]);
        doc.undo();
        assert!(!doc.sprite().has_several_palettes());
        doc.redo();
        doc.redo();
        assert_eq!(colors(&doc), [RED, GREEN, GREEN]);
        assert_eq!(doc.sprite().palette(), doc.sprite().palette_of(doc.active_frame()));
    }

    #[test]
    fn which_frames_can_have_another_palette() {
        let mut doc = sample();
        assert!(!doc.can_separate_palette(&[0]) && !doc.can_separate_palette(&[1, 2]));
        assert!(!doc.can_join_palette(&[0]) && !doc.can_join_palette(&[2]));
        doc.separate_palette(&[1]);
        doc.select_frame(1);
        doc.set_palette_color(1, BLUE);
        assert_eq!(colors(&doc), [RED, BLUE, GREEN]);
        assert!(doc.can_join_palette(&[1]));
        doc.join_palette(&[1]);
        assert_eq!(colors(&doc), [RED, RED, GREEN]);
        doc.join_palette(&[2]);
        assert_eq!(colors(&doc), [RED; 3]);
        assert!(!doc.sprite().has_several_palettes() && !doc.can_join_palette(&[1, 2]));
        check(&doc);
    }

    #[test]
    fn frames_keep_their_palettes() {
        let mut doc = sample();
        doc.move_frames(&[0], 3);
        assert_eq!(colors(&doc), [GREEN, GREEN, RED]);
        doc.undo();
        // Between others it has one of its own.
        doc.move_frames(&[0], 2);
        assert_eq!(colors(&doc), [GREEN, RED, GREEN]);
        assert!(!doc.sprite().share_palette(0, 2));
        doc.select_frame(0);
        doc.set_palette_color(1, BLUE);
        assert_eq!(colors(&doc), [BLUE, RED, GREEN]);
        check(&doc);
        doc.select_frame(1);
        doc.add_frame(false);
        assert!(doc.sprite().share_palette(1, 2));
        doc.duplicate_frames(&[0, 1]);
        assert_eq!(colors(&doc), [BLUE, RED, BLUE, RED, TRANSPARENT, GREEN]);
        doc.reverse_order(&[0, 5]);
        assert_eq!(colors(&doc), [GREEN, RED, BLUE, RED, TRANSPARENT, BLUE]);
        doc.remove_frames(&[0, 1, 2]);
        assert_eq!((colors(&doc), doc.sprite().palette()[1]), (vec![RED, TRANSPARENT, BLUE], RED));
        doc.select_frame(2);
        doc.remove_frame();
        assert!(!doc.sprite().has_several_palettes());
        check(&doc);
    }

    #[test]
    fn artwork_keeps_its_look_on_all_frames() {
        let mut doc = sample();
        doc.sort_palette(PaletteOrder::Blue);
        assert_eq!(colors(&doc), [RED, GREEN, GREEN]);
        assert_eq!(doc.sprite().palette_of(0), [TRANSPARENT, RED, BLUE, GRAY]);
        doc.reverse_palette();
        assert!(doc.sprite().layers()[0].are_linked(1, 2) && !doc.sprite().layers()[0].are_linked(0, 1));
        doc.move_palette_colors(&[1], 4, true);
        // What is transparent has the same place everywhere.
        doc.move_palette_colors(&[0], 3, true);
        doc.insert_palette_colors(&[[1, 2, 3, 255]], 0, true);
        doc.remove_palette_colors(&[1]);
        assert_eq!(colors(&doc), [RED, GREEN, GREEN]);
        assert!(doc.sprite().palette_of(0).starts_with(&[TRANSPARENT]) && doc.sprite().palette().starts_with(&[TRANSPARENT]));
        doc.set_palette(&[GRAY, GREEN, TRANSPARENT], false);
        assert_eq!(doc.sprite().palette(), [TRANSPARENT, GRAY, GREEN]);
        assert_eq!(colors(&doc), [RED, GREEN, GREEN]);
        doc.select_frame(0);
        doc.palette_from_artwork(9);
        assert_eq!(doc.sprite().palette(), [TRANSPARENT, RED]);
        check(&doc);

        let mut doc = sample();
        let properties = crate::SpriteProperties { transparent: Some(1), ..doc.sprite().properties() };
        doc.set_sprite_properties(properties);
        assert!(doc.sprite().is_transparent_index(1));
        assert_eq!(colors(&doc), [RED, GREEN, GREEN]);
        check(&doc);
    }

    #[test]
    fn converting_with_several_palettes() {
        let mut doc = sample();
        doc.convert_to_rgb();
        assert_eq!(colors(&doc), [RED, GREEN, GREEN]);
        assert!(doc.sprite().layers()[0].are_linked(1, 2) && !doc.sprite().layers()[0].are_linked(0, 1));
        doc.stamp(1, 0, 1, [1, 2, 3, 255]);
        doc.commit();
        let before: Vec<_> = (0..3).map(|frame| doc.sprite().flatten(frame)).collect();
        doc.convert_to_indexed_with(&Conversion::default());
        assert_eq!((0..3).map(|frame| doc.sprite().flatten(frame)).collect::<Vec<_>>(), before);
        assert_eq!((doc.sprite().palette_of(0).len(), doc.sprite().palette_of(1).len()), (4, 5));
        check(&doc);
    }

    #[test]
    fn tiles_look_the_same_on_all_frames() {
        let mut doc = sample();
        doc.convert_to_tilemap_with(0, None, NewTileset { tile_width: 1, tile_height: 1, flips: TileFlips::default() }).unwrap();
        assert_eq!((colors(&doc), doc.sprite().tilesets()[0].tiles().len()), (vec![RED, GREEN, GREEN], 2));
        doc.move_palette_colors(&[1], 4, true);
        assert_eq!((colors(&doc), doc.sprite().tilesets()[0].tiles().len()), (vec![RED, GREEN, GREEN], 3));
        doc.convert_to_rgb();
        assert_eq!(colors(&doc), [RED, GREEN, GREEN]);
        check(&doc);
    }

    #[test]
    fn looks_are_kept_where_colors_are_matched() {
        let mut doc = sample();
        // An effect on all frames finds the closest colors of each.
        let effect = Effect::Replace { from: RED, to: BLUE, tolerance: 0 };
        let adjustment = Adjustment { effect, channels: [true; 4], cels: None, palette: false, tiled: doc.tiled() };
        doc.unlink_cels(&CelRange::between((0, 0), (0, 2)));
        doc.adjust(&adjustment);
        assert_eq!(colors(&doc), [BLUE, GREEN, GREEN]);
        doc.undo();
        doc.add_layer();
        doc.merge_layers(&[1]);
        assert_eq!(colors(&doc), [RED, GREEN, GREEN]);
        assert_eq!(doc.sprite().find_color(crate::PickSource::AllLayers, 0, 0, (0.5, 0.5)), Some((RED, Some(1))));
        let mut other = doc.sprite().clone();
        assert_eq!(other.cel_picture(0, 0, (8, 8), true).unwrap().pixels()[0], RED);
        other.use_palette_of(0);
        assert!(other == *doc.sprite());
        other.palette = [TRANSPARENT, GRAY].into();
        assert!(other != *doc.sprite());
    }

    #[test]
    fn pasting_frames_and_cels() {
        let mut doc = sample();
        let first = Excerpt::of_frames(doc.sprite(), &[0]).unwrap();
        doc.insert_excerpt(&first, 3).unwrap();
        assert_eq!(colors(&doc), [RED, GREEN, GREEN, RED]);
        // Another sprite only has its own palette.
        let mut other = Document::new(2, 1);
        other.set_palette(&[TRANSPARENT, GRAY, RED], false);
        other.convert_to_indexed();
        let all = Excerpt::of_frames(doc.sprite(), &[0, 1, 2, 3]).unwrap();
        other.insert_excerpt(&all, 1).unwrap();
        assert_eq!((colors(&other)[1], other.sprite().has_several_palettes()), (RED, false));
        // Cels take the closest colors that there are.
        let cel = Excerpt::of_cels(other.sprite(), &CelRange::between((0, 1), (0, 1))).unwrap();
        doc.select_frame(1);
        doc.set_palette(&[TRANSPARENT, BLUE, [200, 0, 0, 255]], false);
        doc.insert_excerpt(&cel, 0).unwrap();
        assert_eq!(colors(&doc)[1], [200, 0, 0, 255]);
        check(&doc);
    }

    #[test]
    fn exported_frames_have_their_colors() {
        let doc = sample();
        let gif = encode_gif(doc.sprite(), &[0, 1, 2], &GifOptions::default()).unwrap();
        let back = decode_image(&gif, "gif").unwrap().1.sprite;
        assert_eq!((back.flatten(0).pixels()[0], back.flatten(1).pixels()[0]), (RED, GREEN));
        let stills = crate::Stills::new(doc.sprite(), None, crate::PixelShape::Square);
        for (frame, color) in [(0, RED), (1, GREEN)] {
            let file = stills.file(frame, crate::StillScale::Times(1), crate::ImageFormat::Png).unwrap();
            let back = decode_image(&file.bytes, "png").unwrap().1.sprite;
            assert!(!file.lost_palette && back.is_indexed());
            assert_eq!((back.palette()[1], back.flatten(0).pixels()[0]), (color, color));
        }
    }
}
