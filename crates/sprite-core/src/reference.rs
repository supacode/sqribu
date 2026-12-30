//! Reference layers: pictures to go by while drawing. They keep their own
//! resolution, can be anywhere at any size, and are no part of the artwork.
//! Whoever shows the sprite has to paint them, see [`Sprite::pieces`].

use std::{collections::HashMap, sync::Arc};

use crate::{
    Bounds, Color, Document, Image, Layer, LayerKind, MAX_LAYERS, Pixel, Sprite, Transform,
    cels::Cels,
    document::{Merge, new_layer},
};

/// The furthest that files can have them.
const FAR: f64 = 32767.0;
/// Files have this many steps in a pixel.
const STEPS: f64 = 65536.0;
/// Of a side, in pixels.
const SMALLEST: f64 = 1.0;

/// Where a reference picture is, in pixels of the sprite.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Area {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

impl Area {
    /// With the precision that files have.
    pub fn new(x: f64, y: f64, width: f64, height: f64) -> Self {
        let exact = |value: f64| (value * STEPS).round() / STEPS;
        let place = |value: f64| exact(value.clamp(-FAR, FAR));
        let side = |value: f64| exact(value.clamp(SMALLEST, FAR));
        Self { x: place(x), y: place(y), width: side(width), height: side(height) }
    }

    /// As large as fits on the sprite, in the middle of it.
    fn fitted(image: &Image, sprite: &Sprite) -> Self {
        let (width, height) = (f64::from(image.width()), f64::from(image.height()));
        let (across, down) = (f64::from(sprite.width), f64::from(sprite.height));
        let scale = (across / width).min(down / height);
        let (width, height) = (width * scale, height * scale);
        Self::new((across - width) / 2.0, (down - height) / 2.0, width, height)
    }

    pub(crate) fn from_file([x, y, width, height]: [i32; 4]) -> Self {
        let value = |value: i32| f64::from(value) / STEPS;
        Self::new(value(x), value(y), value(width), value(height))
    }

    pub(crate) fn to_file(self) -> [i32; 4] {
        [self.x, self.y, self.width, self.height].map(|value| (value * STEPS).round() as i32)
    }

    pub(crate) fn moved(self, (x, y): (i32, i32)) -> Self {
        Self::new(self.x + f64::from(x), self.y + f64::from(y), self.width, self.height)
    }

    /// The pixels that it touches.
    pub(crate) fn bounds(self) -> Bounds {
        let (left, top) = (self.x.floor() as i32, self.y.floor() as i32);
        Bounds {
            x: left,
            y: top,
            width: (self.x + self.width).ceil() as i32 - left,
            height: (self.y + self.height).ceil() as i32 - top,
        }
    }

    /// With a corner pulled by some distance. Corners are -1 or 1 across and
    /// down. The opposite one stays, or the middle if it is `centered`. The
    /// sides keep their proportions unless it is `free`.
    pub fn pulled(self, corner: (i8, i8), by: (f64, f64), centered: bool, free: bool) -> Self {
        let sign = (f64::from(corner.0), f64::from(corner.1));
        let twice = if centered { 2.0 } else { 1.0 };
        let mut width = self.width + by.0 * sign.0 * twice;
        let mut height = self.height + by.1 * sign.1 * twice;
        let least = (SMALLEST / self.width).max(SMALLEST / self.height);
        let most = (FAR / self.width).min(FAR / self.height);
        if free {
            (width, height) = (width.max(SMALLEST), height.max(SMALLEST));
        } else {
            // Whichever side has been pulled further decides.
            let scale = (width / self.width).max(height / self.height).max(least).min(most);
            (width, height) = (self.width * scale, self.height * scale);
        }
        let start = |start: f64, old: f64, new: f64, sign: f64| match sign {
            _ if centered => start + (old - new) / 2.0,
            sign if sign < 0.0 => start + old - new,
            _ => start,
        };
        Self::new(
            start(self.x, self.width, width, sign.0),
            start(self.y, self.height, height, sign.1),
            width,
            height,
        )
    }

    /// Where it is once a sprite of some size has been turned.
    fn transformed(self, transform: Transform, (across, down): (u32, u32)) -> Self {
        let Self { x, y, width, height } = self;
        let from_right = f64::from(across) - x - width;
        let from_bottom = f64::from(down) - y - height;
        match transform {
            Transform::FlipX => Self::new(from_right, y, width, height),
            Transform::FlipY => Self::new(x, from_bottom, width, height),
            Transform::HalfTurn => Self::new(from_right, from_bottom, width, height),
            Transform::Clockwise => Self::new(from_bottom, x, height, width),
            Transform::Counterclockwise => Self::new(y, from_right, height, width),
        }
    }
}

/// Something to paint, from bottom to top.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Piece {
    /// The sprite with only those layers, for [`Sprite::with_only`].
    Artwork(Vec<bool>),
    /// The picture of a reference layer.
    Reference(usize),
}

impl Layer {
    pub fn is_reference(&self) -> bool {
        self.kind == LayerKind::Reference
    }

    /// Whether it has pixels or tiles that are part of the sprite, unlike groups
    /// and references.
    pub fn is_artwork(&self) -> bool {
        !self.is_group() && !self.is_reference()
    }

    /// Where the picture of a reference layer is on a frame.
    pub fn area(&self, frame: usize) -> Area {
        self.cels.area(frame)
    }

    /// The same as [`Self::cel`], for keeping it.
    pub fn shared_cel(&self, frame: usize) -> Arc<Image> {
        Arc::clone(&self.cels[frame])
    }
}

impl Sprite {
    /// What to paint to show a frame together with its references, which goes in
    /// between the other layers. Just one piece if there are none.
    pub fn pieces(&self, frame: usize) -> Vec<Piece> {
        let mut pieces = Vec::new();
        let nothing = vec![false; self.layers.len()];
        let mut shown = nothing.clone();
        for index in self.drawing_order(frame) {
            let layer = &self.layers[index];
            if layer.is_group() || !self.is_visible(index) {
                continue;
            }
            if layer.is_artwork() {
                shown[index] = true;
            } else if !layer.cels[frame].is_blank() {
                if shown != nothing {
                    pieces.push(Piece::Artwork(std::mem::replace(&mut shown, nothing.clone())));
                }
                pieces.push(Piece::Reference(index));
            }
        }
        if shown != nothing || pieces.is_empty() {
            pieces.push(Piece::Artwork(shown));
        }
        pieces
    }

    /// The sprite with some of its visible layers.
    pub fn with_only(&self, shown: &[bool]) -> Self {
        let mut sprite = self.clone();
        for (layer, shown) in sprite.layers.iter_mut().zip(shown) {
            layer.visible &= *shown || layer.is_group();
        }
        sprite
    }

    /// Changes reference pictures along with where they are. Shared ones stay
    /// shared.
    pub(crate) fn map_references(&mut self, image: impl Fn(&Image) -> Option<Image>, area: impl Fn(Area) -> Area) {
        let mut done: HashMap<*const Image, (Arc<Image>, Arc<Image>)> = HashMap::new();
        for layer in self.layers.iter_mut().filter(|layer| layer.is_reference()) {
            for frame in layer.cels.firsts() {
                let old = Arc::clone(&layer.cels[frame]);
                if old.is_blank() {
                    continue;
                }
                let (_, new) = done.entry(Arc::as_ptr(&old)).or_insert_with(|| {
                    let new = image(&old).map_or_else(|| Arc::clone(&old), Arc::new);
                    (old, new)
                });
                layer.cels[frame] = Arc::clone(new);
                layer.cels.set_area(frame, area(layer.cels.area(frame)));
            }
        }
    }

    pub(crate) fn turn_references(&mut self, transform: Transform, size: (u32, u32)) {
        self.map_references(
            |image| Some(transform.image(image, false)),
            |area| area.transformed(transform, size),
        );
    }
}

impl Document {
    pub fn can_add_reference(&self) -> bool {
        self.sprite().layers.len() < MAX_LAYERS
    }

    /// Adds a reference layer with a picture in plain colors, and selects it. It
    /// goes below all artwork except for the background, on every frame, and is
    /// as large as fits.
    pub fn add_reference(&mut self, name: &str, picture: &Image) {
        if !self.can_add_reference() {
            return;
        }
        let sprite = self.sprite();
        let mut known: HashMap<Color, Pixel> = HashMap::new();
        let pixels = picture.pixels().iter();
        let pixels = pixels.map(|color| *known.entry(*color).or_insert_with(|| sprite.pixel_for(*color, None)));
        let image = Image::from_pixels(picture.width(), picture.height(), pixels.collect());
        let mut layer = new_layer(sprite, LayerKind::Reference, t!("core.reference.reference"), 0);
        if !name.is_empty() {
            layer.name = name.into();
        }
        layer.continuous = true;
        let area = Area::fitted(&image, sprite);
        layer.cels = Cels::new(Arc::new(image), sprite.frames.len());
        (1..sprite.frames.len()).for_each(|frame| layer.cels.link(frame, 0));
        layer.cels.set_area(0, area);
        let place = usize::from(sprite.has_background());
        self.named(t!("core.reference.new_reference")).edit(None, |state| {
            state.sprite.layers.insert(place, layer);
            state.layer = place;
        });
    }

    /// Where the reference picture of the active layer is, if it can be changed.
    pub fn reference_area(&self) -> Option<Area> {
        let (sprite, index) = (self.sprite(), self.active_layer());
        let layer = &sprite.layers[index];
        let open = layer.is_reference() && sprite.is_visible(index) && !sprite.is_locked(index);
        (open && !self.active_cel().is_blank()).then(|| layer.area(self.active_frame()))
    }

    /// Moves or scales it, also on the frames linked to this one. Repeated calls
    /// are one undo step until the next commit.
    pub fn set_reference_area(&mut self, area: Area) {
        if self.reference_area().is_some_and(|before| before != area) {
            self.named(t!("core.reference.move_reference")).edit(Some(Merge::Reference), |state| {
                state.sprite.layers[state.layer].cels.set_area(state.frame, area);
            });
        }
    }

    /// Makes it as large as fits again.
    pub fn fit_reference(&mut self) {
        self.commit();
        let area = Area::fitted(self.active_cel(), self.sprite());
        self.set_reference_area(area);
        self.commit();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{CelRange, OnionSkin, Scaling, TRANSPARENT, decode_aseprite, encode_aseprite};

    const RED: Color = [200, 40, 30, 255];
    const BLUE: Color = [30, 40, 200, 255];

    /// Twice as wide as it is high.
    fn picture() -> Image {
        Image::from_fn(Bounds { x: 0, y: 0, width: 40, height: 20 }, |x, _| [x as u8, 9, 9, 255])
    }

    /// A background, the reference and a layer with some artwork.
    fn sample() -> Document {
        let mut doc = Document::new(10, 10);
        doc.make_background(0);
        doc.add_layer();
        doc.stamp(3, 3, 1, RED);
        doc.commit();
        doc.add_frame(true);
        doc.add_reference("photo", &picture());
        doc
    }

    #[test]
    fn they_are_no_part_of_the_picture() {
        let mut doc = sample();
        assert_eq!(doc.active_layer(), 1);
        assert!(doc.sprite().layers()[1].is_reference());
        assert_eq!(doc.reference_area(), Some(Area::new(0.0, 2.5, 10.0, 5.0)));
        assert_eq!(doc.sprite().color_at(0, 5, 5), Some([0, 0, 0, 255]));
        assert_eq!(doc.sprite().layer_at(0, 5, 5), Some(0));
        // Nothing can be done to its pixels.
        let before = doc.sprite().clone();
        doc.stamp(5, 5, 1, BLUE);
        doc.flood_fill(5, 5, BLUE);
        doc.commit();
        assert!(!doc.can_draw() && !doc.can_clear() && doc.copy().is_none());
        assert!(doc.similar((5, 5), 0, true).is_none());
        assert!(!doc.can_merge_layers(&[1]) && !doc.can_merge_layers(&[1, 2]) && !doc.can_merge_layers(&[2]));
        assert!(!doc.can_make_background(1));
        assert_eq!(*doc.sprite(), before);
        assert!(doc.sprite().onion_skin(1, &OnionSkin::default()).is_some());
    }

    #[test]
    fn they_are_painted_in_between() {
        let mut doc = sample();
        let artwork = |shown: [bool; 3]| Piece::Artwork(shown.to_vec());
        let expected = [artwork([true, false, false]), Piece::Reference(1), artwork([false, false, true])];
        assert_eq!(doc.sprite().pieces(0), expected);
        let above = doc.sprite().with_only(&[false, false, true]).flatten(0);
        assert_eq!((above.get(3, 3), above.get(4, 4)), (Some(RED), Some(TRANSPARENT)));
        doc.toggle_layer_visible(1);
        assert_eq!(doc.sprite().pieces(0), [artwork([true, false, true])]);
    }

    #[test]
    fn moving_and_scaling() {
        let mut doc = sample();
        let cel = CelRange::between((1, 0), (1, 0));
        let shift = doc.grab(&cel).unwrap();
        doc.shift(&shift, (2, 1));
        doc.shift(&shift, (3, 1));
        doc.commit();
        assert_eq!(doc.reference_area(), Some(Area::new(3.0, 3.5, 10.0, 5.0)));
        doc.undo();
        let area = doc.reference_area().unwrap();
        assert_eq!(area.pulled((1, 1), (10.0, 0.0), false, false), Area::new(0.0, 2.5, 20.0, 10.0));
        assert_eq!(area.pulled((-1, -1), (5.0, 2.5), false, false), Area::new(5.0, 5.0, 5.0, 2.5));
        assert_eq!(area.pulled((1, -1), (5.0, -1.0), true, true), Area::new(-5.0, 1.5, 20.0, 7.0));
        let tiny = area.pulled((1, 1), (-90.0, -90.0), false, false);
        assert_eq!((tiny.width, tiny.height), (2.0, 1.0));
        doc.set_reference_area(tiny);
        doc.fit_reference();
        assert_eq!(doc.reference_area(), Some(area));
        doc.toggle_layer_locked(1);
        assert!(doc.reference_area().is_none() && doc.grab(&cel).is_none());
    }

    #[test]
    fn they_go_along_with_the_canvas() {
        let mut doc = sample();
        doc.set_canvas(Bounds { x: -1, y: 0, width: 20, height: 10 }).unwrap();
        assert_eq!(doc.reference_area(), Some(Area::new(1.0, 2.5, 10.0, 5.0)));
        doc.transform_sprite(Transform::Clockwise).unwrap();
        assert_eq!(doc.reference_area(), Some(Area::new(2.5, 1.0, 5.0, 10.0)));
        assert_eq!((doc.active_cel().width(), doc.active_cel().height()), (20, 40));
        doc.transform_sprite(Transform::Counterclockwise).unwrap();
        doc.resize_sprite(40, 20, Scaling::Nearest).unwrap();
        assert_eq!(doc.reference_area(), Some(Area::new(2.0, 5.0, 20.0, 10.0)));
        assert_eq!(*doc.active_cel(), picture());
    }

    #[test]
    fn frames_and_flattening_keep_them() {
        let mut doc = sample();
        doc.add_frame(false);
        doc.add_frame(true);
        let layer = &doc.sprite().layers()[1];
        assert!((0..4).all(|frame| layer.are_linked(0, frame)));
        // One of its own has the same place.
        let area = doc.reference_area();
        doc.unlink_cels(&CelRange::between((1, 2), (1, 2)));
        assert_eq!(doc.sprite().layers()[1].area(2), area.unwrap());
        doc.flatten_layers(false);
        assert_eq!(doc.sprite().layers().len(), 2);
        assert!(doc.sprite().has_background() && doc.sprite().layers()[1].is_reference());
        assert!(!doc.can_flatten(false));
        // Pictures do not turn into artwork, or the other way around.
        doc.add_layer();
        let (from, to) = (CelRange::between((1, 0), (1, 0)), CelRange::between((2, 0), (2, 0)));
        assert!(!doc.can_move_cels(&from, &to, true) && !doc.can_move_cels(&to, &from, true));
    }

    #[test]
    fn files_keep_them() {
        let mut doc = sample();
        doc.set_reference_area(Area::new(-3.3, 1.7, 7.123, 90.0));
        doc.unlink_cels(&CelRange::between((1, 1), (1, 1)));
        for indexed in [false, true] {
            if indexed {
                let used = doc.sprite().palette().len();
                doc.convert_to_indexed();
                // Its many colors are no reason to change the palette.
                assert!(doc.sprite().palette().len() <= used + 3);
            }
            let loaded = decode_aseprite(&encode_aseprite(doc.sprite())).unwrap();
            assert_eq!(loaded.sprite, *doc.sprite());
            assert!(loaded.unsupported.is_empty(), "{:?}", loaded.unsupported);
        }
        doc.convert_to_rgb();
    }
}
