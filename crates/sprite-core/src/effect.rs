//! Effects that change colours. Those where the pixels around one matter are in
//! [`crate::around`], but are used the same way.

use std::{cell::Cell, cell::RefCell, collections::HashMap, sync::Arc};

use crate::{
    Bounds, CelRange, Color, ColorMode, Directions, Document, Image, Matrix, Pixel, Selection, Sprite,
    TRANSPARENT, Tile, Tiled, curve::Curve,
};

/// How to describe a colour for changing it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum HueModel {
    /// Lighter ends in white.
    #[default]
    Hsl,
    /// Brighter ends in the pure colour.
    Hsv,
}

/// A change of a picture.
#[derive(Clone, Debug, PartialEq)]
pub enum Effect {
    Replace {
        from: Color,
        to: Color,
        /// How much each channel may differ from the first colour.
        tolerance: u8,
    },
    Invert,
    /// Both in percent, from -100 to 100.
    BrightnessContrast { brightness: i32, contrast: i32 },
    HueSaturation {
        model: HueModel,
        /// Whether to add to saturation and lightness, rather than multiplying
        /// them. That also colours grays.
        adds: bool,
        /// In degrees, from -180 to 180.
        hue: i32,
        /// These are in percent, from -100 to 100.
        saturation: i32,
        lightness: i32,
        alpha: i32,
    },
    Curve(Curve),
    Outline {
        color: Color,
        /// What counts as empty, besides what is transparent.
        background: Color,
        /// Whether to use the edge of the artwork, not what is next to it.
        inside: bool,
        directions: Directions,
    },
    Matrix(Matrix),
    /// Gives each pixel the median of an area around it, at most
    /// [`crate::MAX_DESPECKLE`] wide and high.
    Despeckle { width: u8, height: u8 },
}

/// Which of red, green, blue and alpha to change.
pub type Channels = [bool; 4];

/// An effect with what to use it on.
#[derive(Clone, Debug, PartialEq)]
pub struct Adjustment {
    pub effect: Effect,
    pub channels: Channels,
    /// Where to change the artwork, or everywhere. Only on layers that can be
    /// drawn on, and only what is selected.
    pub cels: Option<CelRange>,
    /// Whether to change the colours of the palette instead. Only for indexed
    /// sprites, where that changes all of the artwork.
    pub palette: bool,
    /// Which sides of the artwork count as next to each other. Only matters if
    /// the pixels around one do.
    pub tiled: Tiled,
}

/// Something that is given per channel, for each value it can have.
fn table(value: impl Fn(u8) -> u8) -> [u8; 256] {
    std::array::from_fn(|index| value(index as u8))
}

impl Effect {
    /// What an effect does to all channels of a colour, if only that matters.
    fn prepared(&self) -> Box<dyn Fn(Color) -> Color + '_> {
        match self {
            // This one depends on the channels, see below.
            Self::Replace { to, .. } => Box::new(|_| *to),
            Self::Invert => Box::new(|color| color.map(|value| 255 - value)),
            Self::BrightnessContrast { brightness, contrast } => {
                let part = |percent: i32| 1.0 + f64::from(percent) / 100.0;
                let (brightness, contrast) = (part(*brightness), part(*contrast));
                let table = table(|value| {
                    let value = f64::from(value) / 255.0;
                    let value = ((value - 0.5) * contrast + 0.5) * brightness;
                    (value.clamp(0.0, 1.0) * 255.0).round() as u8
                });
                Box::new(move |[r, g, b, a]| {
                    let [r, g, b] = [r, g, b].map(|value| table[usize::from(value)]);
                    [r, g, b, a]
                })
            }
            Self::HueSaturation { model, adds, hue, saturation, lightness, alpha } => {
                let percent = |value: &i32| f64::from(*value) / 100.0;
                let (hue, alpha) = (f64::from(*hue), 1.0 + percent(alpha));
                let (saturation, lightness) = (percent(saturation), percent(lightness));
                Box::new(move |[r, g, b, a]| {
                    let change = |value: f64, by: f64| {
                        let value = if *adds { value + by } else { value * (1.0 + by) };
                        value.clamp(0.0, 1.0)
                    };
                    let [h, s, l] = to_hue([r, g, b], *model);
                    let new = [
                        (h + hue).rem_euclid(360.0),
                        change(s, saturation),
                        change(l, lightness),
                    ];
                    let [r, g, b] = from_hue(new, *model);
                    [r, g, b, (f64::from(a) * alpha).round().clamp(0.0, 255.0) as u8]
                })
            }
            Self::Curve(curve) => {
                let table = curve.values();
                Box::new(move |color| color.map(|value| table[usize::from(value)]))
            }
            Self::Outline { .. } | Self::Matrix(_) | Self::Despeckle { .. } => Box::new(|color| color),
        }
    }

    /// Whether a colour is one that this is about at all.
    fn concerns(&self, color: Color, channels: Channels) -> bool {
        let Self::Replace { from, tolerance, .. } = self else {
            return true;
        };
        // Those that are not to be changed may be anything.
        (0..4).all(|i| !channels[i] || color[i].abs_diff(from[i]) <= *tolerance)
    }
}

/// Hue in degrees, saturation and lightness or value.
fn to_hue(color: [u8; 3], model: HueModel) -> [f64; 3] {
    let [r, g, b] = color.map(|value| f64::from(value) / 255.0);
    let (highest, lowest) = (r.max(g).max(b), r.min(g).min(b));
    let range = highest - lowest;
    let hue = if range == 0.0 {
        0.0
    } else if highest == r {
        60.0 * ((g - b) / range).rem_euclid(6.0)
    } else if highest == g {
        60.0 * ((b - r) / range + 2.0)
    } else {
        60.0 * ((r - g) / range + 4.0)
    };
    let share = |of: f64| if range == 0.0 { 0.0 } else { range / of };
    match model {
        HueModel::Hsv => [hue, share(highest), highest],
        HueModel::Hsl => {
            let lightness = (highest + lowest) / 2.0;
            [hue, share(1.0 - (2.0 * lightness - 1.0).abs()), lightness]
        }
    }
}

fn from_hue([hue, saturation, light]: [f64; 3], model: HueModel) -> [u8; 3] {
    let (range, lowest) = match model {
        HueModel::Hsv => (light * saturation, light * (1.0 - saturation)),
        HueModel::Hsl => {
            let range = (1.0 - (2.0 * light - 1.0).abs()) * saturation;
            (range, light - range / 2.0)
        }
    };
    let part = |offset: f64| {
        let position = (hue / 60.0 + offset).rem_euclid(6.0);
        let share = ((position - 3.0).abs() - 1.0).clamp(0.0, 1.0);
        ((lowest + range * share) * 255.0).round().clamp(0.0, 255.0) as u8
    };
    [part(0.0), part(4.0), part(2.0)]
}

impl Adjustment {
    /// The change as a function of colours.
    fn colors(&self) -> impl Fn(Color) -> Color {
        let change = self.effect.prepared();
        move |color| {
            if !self.effect.concerns(color, self.channels) {
                return color;
            }
            let new = change(color);
            let new: Color = std::array::from_fn(|i| if self.channels[i] { new[i] } else { color[i] });
            // Nothing is nothing, whatever colour it had.
            if new[3] == 0 { TRANSPARENT } else { new }
        }
    }
}

/// Which pixels of an image to change. `None` stands for all of them.
type Mask = Option<Vec<bool>>;

impl Sprite {
    /// The cels an adjustment is about, each only once if linked.
    fn cels_to_adjust(&self, cels: Option<&CelRange>) -> Vec<(usize, usize)> {
        if cels.is_some_and(|range| !range.fits(self)) {
            return Vec::new();
        }
        let chosen = |layer: usize| {
            let within = |layer| cels.is_none_or(|range| range.layers().contains(&layer));
            within(layer) || self.parents(layer).any(within)
        };
        let frames = cels.map_or(0..=self.frames.len() - 1, CelRange::frames);
        let layers = (0..self.layers.len()).filter(|layer| {
            let open = self.is_visible(*layer) && !self.is_locked(*layer);
            open && self.layers[*layer].is_artwork() && chosen(*layer)
        });
        let found = layers.flat_map(|layer| {
            let cels = &self.layers[layer].cels;
            let first = frames.clone().filter({
                let frames = frames.clone();
                move |frame| !(*frames.start()..*frame).any(|other| cels.are_linked(*frame, other))
            });
            first.filter(|frame| !cels[*frame].is_blank()).map(move |frame| (layer, frame))
        });
        found.collect()
    }

    /// The same sprite with other colours. If it is only `shown` with one frame,
    /// what cannot be seen there may be left as it is.
    fn adjusted(&self, by: &Adjustment, selection: Option<&Selection>, shown: Option<usize>) -> Self {
        let mut new = self.clone();
        let colors = by.colors();
        let looks_around = by.effect.reach().is_some();
        if let (true, false, ColorMode::Indexed { transparent }) = (by.palette, looks_around, self.color_mode) {
            let entries = self.palette.iter().enumerate();
            let entries = entries.map(|(index, color)| {
                if index == usize::from(transparent) { *color } else { colors(*color) }
            });
            new.palette = entries.collect();
            return new;
        }

        // Finding the closest entry of a palette takes long, and there are many
        // more pixels than colours.
        let known: RefCell<HashMap<Pixel, Pixel>> = RefCell::default();
        let last = Cell::new(None);
        let change = |pixel: Pixel| {
            if let Some((before, after)) = last.get()
                && before == pixel
            {
                return after;
            }
            let after = *known.borrow_mut().entry(pixel).or_insert_with(|| {
                let old = self.resolve(pixel);
                let new = colors(old);
                if new == old { pixel } else { self.pixel_for(new, None) }
            });
            last.set(Some((pixel, after)));
            after
        };
        let closest: RefCell<HashMap<Color, Pixel>> = RefCell::default();
        let to_pixel = |color: Color| match self.color_mode {
            ColorMode::Rgb => color,
            ColorMode::Indexed { .. } => {
                *closest.borrow_mut().entry(color).or_insert_with(|| self.pixel_for(color, None))
            }
        };
        let around = |image: &Image, part: Option<(Bounds, &dyn Fn(i32, i32) -> bool)>| {
            let how = (by.channels, by.tiled);
            by.effect.applied_around(image, part, how, |pixel| self.resolve(pixel), to_pixel)
        };

        let mut done: HashMap<*const Image, Arc<Image>> = HashMap::new();
        // Tiles are changed once, however often they are used.
        let mut tiles: HashMap<(usize, usize), Mask> = HashMap::new();
        for (layer, frame) in self.cels_to_adjust(by.cels.as_ref()) {
            let cels = &self.layers[layer].cels;
            let cel = &cels[frame];
            if let Some(tileset) = self.layers[layer].tileset() {
                self.tiles_to_adjust(layer, frame, tileset, selection, &mut tiles);
                continue;
            }
            if shown.is_some_and(|shown| shown != frame && !cels.are_linked(shown, frame)) {
                continue;
            }
            let changed = done.entry(Arc::as_ptr(cel)).or_insert_with(|| {
                Arc::new(match selection {
                    _ if looks_around => {
                        let within = |x, y| selection.is_none_or(|selection| selection.contains(x, y));
                        around(cel, selection.map(|selection| (selection.bounds(), &within as _)))
                    }
                    Some(selection) => {
                        let mut image = Image::clone(cel);
                        for (x, y) in selection.pixels() {
                            if let Some(index) = image.index(x, y) {
                                image.replace(index, change(image.pixels()[index]));
                            }
                        }
                        image
                    }
                    None => cel.map_filled(&change),
                })
            });
            new.layers[layer].cels[frame] = Arc::clone(changed);
        }
        for ((tileset, tile), mask) in tiles {
            let tile = &mut new.tilesets[tileset].tiles[tile];
            if looks_around {
                let (width, height) = (tile.width() as i32, tile.height() as i32);
                let within = |x, y| {
                    let index = tile.index(x, y);
                    mask.as_ref().is_none_or(|mask| index.is_some_and(|index| mask[index]))
                };
                *tile = Arc::new(around(tile, Some((Bounds { x: 0, y: 0, width, height }, &within))));
                continue;
            }
            let mut image = Image::clone(tile);
            for index in 0..image.pixels().len() {
                if mask.as_ref().is_none_or(|mask| mask[index]) {
                    image.replace(index, change(image.pixels()[index]));
                }
            }
            *tile = Arc::new(image);
        }
        new
    }

    /// Notes down which pixels of which tiles a cel shows, as far as they are
    /// selected.
    fn tiles_to_adjust(
        &self,
        layer: usize,
        frame: usize,
        tileset: usize,
        selection: Option<&Selection>,
        tiles: &mut HashMap<(usize, usize), Mask>,
    ) {
        let set = &self.tilesets[tileset];
        let exists = |tile: Tile| tile.index != 0 && usize::from(tile.index) < set.tiles.len();
        let Some(selection) = selection else {
            let cells = self.layers[layer].cels[frame].sheets().flatten();
            for tile in cells.map(|cell| Tile::from_pixel(*cell)).filter(|tile| exists(*tile)) {
                tiles.insert((tileset, tile.index.into()), None);
            }
            return;
        };
        for (x, y) in selection.pixels().filter(|(x, y)| self.contains(*x, *y)) {
            let Some(tile) = self.tile_at(layer, frame, x, y).filter(|tile| exists(*tile)) else {
                continue;
            };
            let within = (x as u32 % set.tile_width, y as u32 % set.tile_height);
            let count = (set.tile_width * set.tile_height) as usize;
            let mask = tiles.entry((tileset, tile.index.into()));
            let mask = mask.or_insert_with(|| Some(vec![false; count]));
            if let (Some(mask), Some(index)) = (mask, set.locate(tile, within.0, within.1)) {
                mask[index] = true;
            }
        }
    }
}

impl Document {
    /// Whether there is anything to change the colours of, in some cels or
    /// everywhere.
    pub fn can_adjust(&self, cels: Option<&CelRange>) -> bool {
        self.sprite().is_indexed() || self.has_cels_to_adjust(cels)
    }

    /// The same without the palette.
    pub fn has_cels_to_adjust(&self, cels: Option<&CelRange>) -> bool {
        !self.without_preview().cels_to_adjust(cels).is_empty()
    }

    fn adjusted(&self, by: &Adjustment, shown: Option<usize>) -> Sprite {
        let selection = self.selection().map(|selection| &**selection);
        let before = self.without_preview();
        let mut sprite = before.adjusted(by, selection, shown);
        sprite.settle_background(self.background, &before.background_images());
        sprite
    }

    /// Changes the colours as one undo step.
    pub fn adjust(&mut self, by: &Adjustment) {
        self.end_preview();
        self.commit();
        let sprite = self.adjusted(by, None);
        if sprite != *self.sprite() {
            self.edit(None, |state| state.sprite = sprite);
            self.commit();
        }
    }

    /// Shows what [`Self::adjust`] would do to the active frame, until
    /// [`Self::end_preview`]. That has to come before any other change.
    pub fn preview(&mut self, by: &Adjustment) {
        if self.previewed.is_none() {
            self.commit();
        }
        let sprite = self.adjusted(by, Some(self.active_frame()));
        let before = std::mem::replace(&mut self.state.sprite, sprite);
        self.previewed.get_or_insert_with(|| Box::new(before));
        self.everything_changed();
    }

    /// Shows the sprite as it is again.
    pub fn end_preview(&mut self) {
        if let Some(before) = self.previewed.take() {
            self.state.sprite = *before;
            self.everything_changed();
        }
    }

    /// The sprite as it is, whatever is being previewed.
    pub fn without_preview(&self) -> &Sprite {
        self.previewed.as_deref().unwrap_or(&self.state.sprite)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RED: Color = [200, 40, 30, 255];
    const FAINT: Color = [10, 20, 30, 100];
    const ALL: Channels = [true; 4];
    const RGB: Channels = [true, true, true, false];

    fn adjustment(effect: Effect, channels: Channels) -> Adjustment {
        Adjustment { effect, channels, cels: None, palette: false, tiled: Tiled::default() }
    }

    fn turned(hue: i32, saturation: i32, lightness: i32, alpha: i32) -> Effect {
        let (model, adds) = (HueModel::Hsl, false);
        Effect::HueSaturation { model, adds, hue, saturation, lightness, alpha }
    }

    fn changed(effect: Effect, channels: Channels, color: Color) -> Color {
        adjustment(effect, channels).colors()(color)
    }

    #[test]
    fn colors_that_nothing_is_done_to_stay_the_same() {
        let neutral = [
            Effect::BrightnessContrast { brightness: 0, contrast: 0 },
            turned(0, 0, 0, 0),
            Effect::HueSaturation {
                model: HueModel::Hsv,
                adds: true,
                hue: 0,
                saturation: 0,
                lightness: 0,
                alpha: 0,
            },
            Effect::Curve(Curve::default()),
        ];
        for effect in neutral {
            let adjustment = adjustment(effect, ALL);
            let colors = adjustment.colors();
            for r in (0..=255).step_by(15) {
                for g in (0..=255).step_by(17) {
                    for b in 0..=255 {
                        assert_eq!(colors([r, g, b, 200]), [r, g, b, 200]);
                    }
                }
            }
        }
    }

    #[test]
    fn what_each_effect_does() {
        assert_eq!(changed(Effect::Invert, RGB, RED), [55, 215, 225, 255]);
        assert_eq!(changed(Effect::Invert, [true, false, false, false], RED), [55, 40, 30, 255]);
        let light = |brightness, contrast| Effect::BrightnessContrast { brightness, contrast };
        assert_eq!(changed(light(50, 0), ALL, FAINT), [15, 30, 45, 100]);
        assert_eq!(changed(light(0, -100), ALL, RED), [128, 128, 128, 255]);
        assert_eq!(changed(light(0, 100), ALL, RED), [255, 0, 0, 255]);
        assert_eq!(changed(turned(120, 0, 0, 0), ALL, [255, 0, 0, 255]), [0, 255, 0, 255]);
        assert_eq!(changed(turned(-120, 0, 0, 0), ALL, [255, 0, 0, 255]), [0, 0, 255, 255]);
        assert_eq!(changed(turned(0, -100, 0, 0), ALL, RED), [115, 115, 115, 255]);
        assert_eq!(changed(turned(0, 0, 100, 0), ALL, [255, 0, 0, 255]), [255; 4]);
        assert_eq!(changed(turned(0, 0, 0, -50), ALL, FAINT), [10, 20, 30, 50]);
        assert_eq!(changed(turned(0, 0, 0, -100), ALL, RED), TRANSPARENT);
    }

    #[test]
    fn replacing_colors() {
        let replace = |tolerance| Effect::Replace { from: RED, to: [1, 2, 3, 128], tolerance };
        assert_eq!(changed(replace(0), ALL, RED), [1, 2, 3, 128]);
        let near = [205, 35, 30, 255];
        assert_eq!(changed(replace(4), ALL, near), near);
        assert_eq!(changed(replace(5), ALL, near), [1, 2, 3, 128]);
        // Channels that stay are not compared either.
        assert_eq!(changed(replace(0), RGB, [200, 40, 30, 9]), [1, 2, 3, 9]);
        // Nothing is a colour, too.
        let fill = Effect::Replace { from: TRANSPARENT, to: RED, tolerance: 0 };
        assert_eq!(changed(fill, ALL, TRANSPARENT), RED);
    }

    #[test]
    fn only_what_was_asked_for_changes() {
        let mut doc = Document::new(4, 1);
        doc.line((0, 0), (2, 0), 1, RED);
        doc.commit();
        doc.add_frame(true);
        doc.link_cels(&CelRange::between((0, 0), (0, 1)));
        doc.add_frame(true);
        doc.unlink_cels(&CelRange::between((0, 2), (0, 2)));
        doc.add_layer();
        doc.stamp(3, 0, 1, FAINT);
        doc.commit();
        let row = |doc: &Document, layer: usize, frame: usize| {
            doc.sprite().layers()[layer].cel(frame).pixels().to_vec()
        };
        let before = doc.sprite().clone();
        let mut invert = adjustment(Effect::Invert, RGB);
        invert.cels = Some(CelRange::between((0, 1), (0, 1)));
        doc.select(Selection::rect(Bounds { x: 1, y: 0, width: 9, height: 1 }));
        doc.adjust(&invert);
        let inverted = [55, 215, 225, 255];
        assert_eq!(row(&doc, 0, 1), [RED, inverted, inverted, TRANSPARENT]);
        // Linked cels are the same one.
        assert_eq!(row(&doc, 0, 0), row(&doc, 0, 1));
        assert!(doc.sprite().layers()[0].is_linked(0));
        assert_eq!(row(&doc, 0, 2), [RED, RED, RED, TRANSPARENT]);
        assert_eq!(row(&doc, 1, 2), row(&Document::from_sprite(before.clone()), 1, 2));
        doc.undo();
        assert_eq!(doc.sprite(), &before);

        // Locked and hidden layers never change.
        doc.select(None);
        doc.toggle_layer_locked(1);
        invert.cels = None;
        doc.adjust(&invert);
        assert_eq!(row(&doc, 0, 2), [inverted, inverted, inverted, TRANSPARENT]);
        assert_eq!(row(&doc, 1, 2)[3], FAINT);
        doc.toggle_layer_visible(0);
        assert!(!doc.can_adjust(None));
    }

    #[test]
    fn artwork_outside_changes_without_filling_the_surroundings() {
        let mut doc = Document::new(4, 1);
        doc.stamp(0, 0, 1, RED);
        doc.stamp(3, 0, 1, RED);
        doc.commit();
        doc.set_canvas(Bounds { x: 1, y: 0, width: 1, height: 1 }).unwrap();
        doc.adjust(&adjustment(Effect::Invert, ALL));
        assert_eq!(doc.active_cel().pixels(), [[255; 4]]);
        // They are opaque, so inverting takes them away.
        assert!(!doc.active_cel().has_outside());
        doc.undo();
        doc.adjust(&adjustment(Effect::Invert, RGB));
        doc.set_canvas(Bounds { x: -1, y: 0, width: 4, height: 1 }).unwrap();
        let inverted = [55, 215, 225, 255];
        assert_eq!(doc.active_cel().pixels(), [inverted, TRANSPARENT, TRANSPARENT, inverted]);
    }

    #[test]
    fn tiles_change_once() {
        let mut doc = Document::new(8, 4);
        doc.add_tilemap(None, 4, 4);
        let layer = doc.active_layer();
        doc.set_tile_mode(false);
        doc.stamp(0, 0, 1, RED);
        doc.stamp(1, 0, 1, RED);
        doc.commit();
        doc.set_tile_mode(true);
        let tile = Tile { index: 1, ..Tile::EMPTY };
        doc.stamp(1, 0, 1, Tile { flip_x: true, ..tile }.to_pixel());
        doc.commit();
        let row = |doc: &Document| [0, 1, 6, 7].map(|x| doc.sprite().color_at(0, x, 0).unwrap());
        assert_eq!(row(&doc), [RED; 4]);
        let invert = adjustment(Effect::Invert, RGB);
        let inverted = [55, 215, 225, 255];
        doc.adjust(&invert);
        assert_eq!(row(&doc), [inverted; 4]);
        doc.undo();
        // The same pixel of the tile, in both of its places.
        doc.select(Selection::from_fn(Bounds { x: 0, y: 0, width: 8, height: 1 }, |x, _| x == 0 || x == 7));
        doc.adjust(&invert);
        assert_eq!(row(&doc), [inverted, RED, RED, inverted]);
        assert_eq!(doc.sprite().tilesets()[0].tiles().len(), 2);
        assert_eq!(doc.sprite().tile_at(layer, 0, 0, 0), Some(tile));
    }

    #[test]
    fn indexed_sprites_change_pixels_or_the_palette() {
        let mut doc = Document::new(2, 1);
        doc.stamp(0, 0, 1, RED);
        doc.commit();
        doc.convert_to_indexed();
        doc.set_palette(&[TRANSPARENT, RED, [60, 210, 220, 255], [0, 0, 0, 255]], false);
        let mut invert = adjustment(Effect::Invert, RGB);
        doc.adjust(&invert);
        // The closest there is.
        assert_eq!(doc.sprite().color_at(0, 0, 0), Some([60, 210, 220, 255]));
        assert_eq!(doc.sprite().palette()[1], RED);
        doc.undo();
        invert.palette = true;
        doc.adjust(&invert);
        assert_eq!(doc.sprite().color_at(0, 0, 0), Some([55, 215, 225, 255]));
        assert_eq!(doc.sprite().palette()[0], TRANSPARENT);
        assert_eq!(doc.sprite().palette()[3], [255; 4]);
    }

    #[test]
    fn previews_leave_no_trace() {
        let mut doc = Document::new(4, 1);
        doc.stamp(0, 0, 1, RED);
        doc.commit();
        doc.add_frame(true);
        doc.stamp(1, 0, 1, RED);
        doc.commit();
        doc.undo();
        doc.mark_saved();
        let before = doc.sprite().clone();
        let invert = adjustment(Effect::Invert, RGB);
        doc.preview(&invert);
        doc.preview(&invert);
        // Not twice, and only what shows.
        assert_eq!(doc.active_cel().get(0, 0), Some([55, 215, 225, 255]));
        assert_eq!(doc.sprite().layers()[0].cel(0).get(0, 0), Some(RED));
        assert_eq!(doc.without_preview(), &before);
        doc.end_preview();
        assert_eq!(doc.sprite(), &before);
        assert!(!doc.is_modified() && doc.can_redo());
        doc.preview(&invert);
        doc.adjust(&invert);
        assert_eq!(doc.sprite().layers()[0].cel(0).get(0, 0), Some([55, 215, 225, 255]));
        doc.undo();
        assert_eq!(doc.sprite(), &before);
        // What changes nothing is no undo step.
        let undone = doc.can_redo();
        doc.adjust(&adjustment(turned(0, 0, 0, 0), ALL));
        assert_eq!(doc.can_redo(), undone);
    }
}
