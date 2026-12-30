//! The background: a layer at the very bottom that has no holes. What would be
//! transparent on it has the background color instead.

use std::{
    collections::{HashMap, HashSet},
    sync::Arc,
};

use crate::{
    BlendMode, Color, Document, Image, LayerKind, Pixel, Sprite, blend::blend, canvas::picture_of, cels::Cels,
    document::unused_name,
};

pub(crate) fn usual_name() -> &'static str {
    t!("core.background.background")
}

/// The color without its transparency. Nothing at all is black.
pub(crate) fn solid([r, g, b, a]: Color) -> Color {
    if a == 0 { [0, 0, 0, 255] } else { [r, g, b, 255] }
}

impl Image {
    /// Whether it covers all of the canvas, and nothing else.
    fn is_solid(&self) -> bool {
        !self.has_outside() && self.pixels().iter().all(|pixel| pixel[3] == 255)
    }
}

impl Sprite {
    pub fn has_background(&self) -> bool {
        self.is_background(0)
    }

    /// Whether a layer is the background. There is only one, below all others.
    pub fn is_background(&self, layer: usize) -> bool {
        self.layers.get(layer).is_some_and(|layer| layer.background)
    }

    /// The given layers without the background, which stays where it is.
    pub fn without_background(&self, layers: &[usize]) -> Vec<usize> {
        layers.iter().copied().filter(|layer| !self.is_background(*layer)).collect()
    }

    /// What a pixel looks like on top of a color.
    pub(crate) fn pixel_over(&self, color: Color, pixel: Pixel, opacity: u8) -> Pixel {
        if pixel[3] == 255 && opacity == 255 {
            return pixel;
        }
        let mixed = blend(color, self.resolve(pixel), opacity, BlendMode::Normal);
        self.pixel_for(solid(mixed), None)
    }

    /// The part of an image on the canvas, on top of a color.
    fn image_over(&self, color: Color, image: &Image, opacity: u8) -> Image {
        let mut known: HashMap<Pixel, Pixel> = HashMap::new();
        let pixels = image.pixels().iter().map(|pixel| {
            *known.entry(*pixel).or_insert_with(|| self.pixel_over(color, *pixel, opacity))
        });
        Image::from_pixels(image.width(), image.height(), pixels.collect())
    }

    /// Whether the lowest layer is all that a background has to be.
    pub(crate) fn has_proper_background(&self) -> bool {
        let layer = &self.layers[0];
        let plain = layer.kind == LayerKind::Image && layer.level == 0;
        plain
            && layer.opacity == 255
            && layer.blend == BlendMode::Normal
            && (0..self.frames.len()).all(|frame| layer.cel_opacity(frame) == 255 && layer.z_index(frame) == 0)
            && layer.cels.iter().all(|cel| cel.is_solid())
    }

    /// The images of the background. Holding on to them tells which ones have
    /// changed since.
    pub(crate) fn background_images(&self) -> Vec<Arc<Image>> {
        match self.has_background() {
            true => self.layers[0].cels.iter().cloned().collect(),
            false => Vec::new(),
        }
    }

    /// Makes the background solid again wherever something has left holes. The
    /// `known` images are fine. Shared ones stay shared.
    pub(crate) fn settle_background(&mut self, color: Color, known: &[Arc<Image>]) {
        debug_assert!(self.layers.iter().skip(1).all(|layer| !layer.background));
        if !self.has_background() {
            return;
        }
        let known: HashSet<*const Image> = known.iter().map(Arc::as_ptr).collect();
        let mut done: HashMap<*const Image, Arc<Image>> = HashMap::new();
        let mut cels = self.layers[0].cels.clone();
        let frames = self.frames_of_images();
        for cel in cels.iter_mut() {
            if known.contains(&Arc::as_ptr(cel)) || cel.is_solid() {
                continue;
            }
            // The layer still has the old ones, so this stays unique.
            let solid = done.entry(Arc::as_ptr(cel)).or_insert_with(|| {
                let frame = frames.get(&Arc::as_ptr(cel)).copied().unwrap_or(0);
                Arc::new(self.on_frame(frame).image_over(color, cel, 255))
            });
            *cel = Arc::clone(solid);
        }
        for frame in 0..self.frames.len() {
            cels.set_opacity(frame, 255);
            cels.set_z_index(frame, 0);
        }
        self.layers[0].cels = cels;
    }

    /// Puts what some frames of `cels` show on top of what the background has
    /// there, which starts at the frame `to`. That is for moving them onto it.
    pub(crate) fn put_over_background(&self, cels: &mut Cels, frames: impl Iterator<Item = usize>, to: usize) {
        let before = cels.clone();
        for (offset, frame) in frames.enumerate() {
            let Some(under) = (to + offset < self.frames.len()).then(|| &self.layers[0].cels[to + offset]) else {
                continue;
            };
            let opacity = before.opacity(frame);
            let sprite = self.on_frame(to + offset);
            let pixels = std::iter::zip(before[frame].pixels(), under.pixels()).map(|(pixel, under)| {
                if pixel[3] == 0 { *under } else { sprite.pixel_over(sprite.resolve(*under), *pixel, opacity) }
            });
            let mixed = Image::from_pixels(under.width(), under.height(), pixels.collect());
            cels.set(frame, Arc::new(mixed), 255);
            cels.user_data_mut(frame).clone_from(before.user_data(frame));
        }
    }
}

impl Document {
    /// The color that shows where the background is erased, or left empty by
    /// anything else. It is never transparent.
    pub fn set_background_color(&mut self, color: Color) {
        self.background = solid(color);
    }

    pub fn background_color(&self) -> Color {
        self.background
    }

    pub fn can_make_background(&self, layer: usize) -> bool {
        let sprite = self.sprite();
        !sprite.has_background()
            && matches!(sprite.layers[layer].kind, LayerKind::Image | LayerKind::Tilemap { .. })
            && !sprite.is_locked(layer)
    }

    /// Turns a layer into the background. It goes to the bottom, and what is
    /// transparent gets the background color.
    pub fn make_background(&mut self, layer: usize) {
        self.make_background_with(layer, None);
    }

    /// The same with a palette entry instead of the color, for indexed sprites. That
    /// can be the transparent one, as it is not transparent there.
    pub fn make_background_with(&mut self, layer: usize, entry: Option<u8>) {
        if !self.can_make_background(layer) {
            return;
        }
        let color = self.background;
        let entry = entry.filter(|_| self.sprite().is_indexed());
        self.named(t!("core.background.make_background")).edit(None, |state| {
            let sprite = &mut state.sprite;
            let mut background = sprite.layers.remove(layer);
            let tileset = background.tileset();
            for frame in background.cels.firsts() {
                let opacity = crate::blend::scale_u8(background.opacity, background.cels.opacity(frame));
                let mut image = Arc::clone(&background.cels[frame]);
                if let Some(tileset) = tileset {
                    let size = (sprite.width, sprite.height);
                    image = Arc::new(picture_of(&sprite.tilesets[tileset], &image, size));
                }
                let mut solid = sprite.image_over(color, &image, opacity);
                if let Some(entry) = entry {
                    let pixels = std::iter::zip(solid.pixels(), image.pixels());
                    let pixels = pixels.map(|(pixel, before)| if before[3] == 0 { [entry, 0, 0, 255] } else { *pixel });
                    solid = Image::from_pixels(solid.width(), solid.height(), pixels.collect());
                }
                background.cels[frame] = Arc::new(solid);
            }
            background.kind = LayerKind::Image;
            background.name = usual_name().into();
            background.background = true;
            (background.level, background.opacity, background.blend) = (0, 255, BlendMode::Normal);
            sprite.layers.insert(0, background);
            sprite.drop_tilesets(tileset.into_iter().collect());
            state.layer = 0;
        });
    }

    /// Turns the background into a layer like any other, at the same place.
    pub fn free_background(&mut self) {
        if !self.sprite().has_background() || self.sprite().is_locked(0) {
            return;
        }
        self.named(t!("core.background.layer_from_background")).edit(None, |state| {
            let layers = &state.sprite.layers;
            let name = unused_name(t!("core.background.layer"), 1, |name| layers.iter().any(|layer| layer.name == name));
            let layer = &mut state.sprite.layers[0];
            layer.background = false;
            // Unless it has got a name of its own.
            if layer.name == usual_name() {
                layer.name = name;
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Bounds, CelRange, Selection, TRANSPARENT, Transform, decode_aseprite, encode_aseprite};

    const RED: Color = [200, 40, 30, 255];
    const BLUE: Color = [30, 40, 200, 255];
    const WHITE: Color = [255; 4];

    /// Four pixels: one red, on white, and an empty layer above.
    fn sample() -> Document {
        let mut doc = Document::new(4, 1);
        doc.set_background_color(WHITE);
        doc.stamp(0, 0, 1, RED);
        doc.commit();
        doc.make_background(0);
        doc.add_layer();
        doc.select_layer(0);
        doc
    }

    fn row(doc: &Document, layer: usize, frame: usize) -> Vec<Color> {
        doc.sprite().layers()[layer].cel(frame).pixels().to_vec()
    }

    #[track_caller]
    fn check(doc: &Document) {
        assert!(doc.sprite().has_background() && doc.sprite().has_proper_background());
    }

    #[test]
    fn converting_there_and_back() {
        let mut doc = Document::new(2, 1);
        doc.set_background_color([255, 255, 255, 40]);
        doc.add_layer();
        doc.stamp(0, 0, 1, RED);
        doc.commit();
        doc.group_layer();
        doc.set_layer_opacity(1, 0);
        doc.make_background(1);
        check(&doc);
        assert_eq!(row(&doc, 0, 0), [WHITE, WHITE]);
        assert_eq!((doc.active_layer(), doc.sprite().layers()[0].name.as_str()), (0, "Background"));
        assert!(!doc.can_make_background(1));
        doc.undo();
        doc.set_layer_opacity(1, 255);
        doc.make_background(1);
        assert_eq!(row(&doc, 0, 0), [RED, WHITE]);
        doc.free_background();
        assert!(!doc.sprite().has_background());
        assert_eq!(row(&doc, 0, 0), [RED, WHITE]);
        doc.clear();
        assert!(doc.active_cel().is_blank());
    }

    #[test]
    fn erasing_shows_the_background_color() {
        let mut doc = sample();
        doc.stamp(0, 0, 1, TRANSPARENT);
        doc.stamp(1, 0, 1, [0, 0, 0, 128]);
        doc.commit();
        assert_eq!(row(&doc, 0, 0), [WHITE, [127, 127, 127, 255], WHITE, WHITE]);
        doc.undo();
        doc.set_background_color(BLUE);
        doc.clear();
        assert_eq!(row(&doc, 0, 0), [BLUE; 4]);
        doc.undo();
        doc.select(Selection::rect(Bounds { x: 0, y: 0, width: 1, height: 1 }));
        // What is moved leaves that color, and going on does not lose anything.
        doc.move_selected((1, 0));
        doc.move_selected((2, 0));
        doc.commit();
        assert_eq!(row(&doc, 0, 0), [BLUE, WHITE, RED, WHITE]);
        doc.move_selected((3, 0));
        doc.commit();
        assert_eq!(row(&doc, 0, 0), [BLUE, WHITE, WHITE, RED]);
        check(&doc);
    }

    #[test]
    fn it_stays_at_the_bottom_as_it_is() {
        let mut doc = sample();
        doc.move_layer(1, 0);
        doc.group_layer();
        doc.set_layer_opacity(0, 10);
        doc.set_layer_blend(0, BlendMode::Multiply);
        let cel = CelRange::between((0, 0), (0, 0));
        doc.set_cel_opacity(&cel, 10);
        doc.shift_cel_order(&cel, 1);
        assert!(!doc.can_arrange_cels(&cel) && !doc.can_shift(&cel));
        assert_eq!(doc.sprite().layers().len(), 2);
        check(&doc);
        // Nothing gets below it.
        assert_eq!(doc.move_layers(&[1], 0, 0), [1]);
        assert_eq!(doc.move_layers(&[0, 1], 0, 0), [1]);
        doc.group_layers(&[0, 1]);
        assert_eq!(doc.sprite().layers().len(), 3);
        check(&doc);
        // Copies are plain layers.
        assert_eq!(doc.duplicate_layers(&[0]), [1]);
        assert!(!doc.sprite().is_background(1));
        check(&doc);
    }

    #[test]
    fn there_are_never_holes() {
        let mut doc = sample();
        doc.add_frame(false);
        assert_eq!(row(&doc, 0, 1), [WHITE; 4]);
        doc.set_canvas(Bounds { x: -1, y: 0, width: 6, height: 2 }).unwrap();
        check(&doc);
        assert_eq!(row(&doc, 0, 0)[..3], [WHITE, RED, WHITE]);
        doc.set_canvas(Bounds { x: 0, y: 0, width: 3, height: 1 }).unwrap();
        check(&doc);
        doc.set_canvas(Bounds { x: 0, y: 0, width: 5, height: 1 }).unwrap();
        doc.select_frame(0);
        doc.select_layer(0);
        doc.transform(Transform::Clockwise);
        check(&doc);
        doc.convert_to_indexed();
        check(&doc);
        doc.stamp(0, 0, 1, TRANSPARENT);
        doc.commit();
        check(&doc);
        assert_eq!(doc.sprite().color_at(0, 0, 0), Some(WHITE));
        doc.convert_to_rgb();
        check(&doc);
    }

    #[test]
    fn cels_go_on_top_of_it() {
        let mut doc = sample();
        doc.select_layer(1);
        doc.stamp(2, 0, 1, BLUE);
        doc.commit();
        let (background, above) = (CelRange::between((0, 0), (0, 0)), CelRange::between((1, 0), (1, 0)));
        doc.move_cels(&above, &background, false).unwrap();
        assert_eq!(row(&doc, 0, 0), [RED, WHITE, BLUE, WHITE]);
        doc.move_cels(&background, &above, false).unwrap();
        assert_eq!(row(&doc, 0, 0), [WHITE; 4]);
        assert_eq!(row(&doc, 1, 0), [RED, WHITE, BLUE, WHITE]);
        check(&doc);
    }

    #[test]
    fn merging_and_flattening_keep_it() {
        let mut doc = sample();
        doc.select_layer(1);
        doc.stamp(2, 0, 1, BLUE);
        doc.commit();
        doc.add_layer();
        doc.toggle_layer_visible(2);
        let before = doc.sprite().flatten(0);
        doc.merge_layers(&[1]);
        check(&doc);
        assert_eq!(doc.sprite().flatten(0), before);
        doc.undo();
        doc.flatten_layers(true);
        check(&doc);
        assert_eq!((doc.sprite().flatten(0), doc.sprite().layers().len()), (before.clone(), 2));
        doc.undo();
        // Without it, the result is transparent.
        doc.toggle_layer_visible(0);
        doc.flatten_layers(false);
        assert!(!doc.sprite().has_background());
    }

    #[test]
    fn files_keep_it() {
        let mut doc = sample();
        doc.add_frame(true);
        for indexed in [false, true] {
            if indexed {
                doc.convert_to_indexed();
            }
            assert!(!doc.sprite().is_flat());
            let loaded = decode_aseprite(&encode_aseprite(doc.sprite())).unwrap();
            assert_eq!(loaded.sprite, *doc.sprite());
            assert!(loaded.unsupported.is_empty());
        }
        // One with holes is not what it claims to be.
        let mut sprite = Sprite::new(2, 2);
        sprite.layers[0].background = true;
        let loaded = decode_aseprite(&encode_aseprite(&sprite)).unwrap();
        assert!(!loaded.sprite.has_background() && !loaded.unsupported.is_empty());
    }
}
