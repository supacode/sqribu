//! Cels as pictures that have a place and a size of their own, for those who want
//! to see them that way, such as scripts.
//!
//! Everything else has an image as large as the canvas on every frame, and whether
//! there is a cel only depends on whether anything is painted. Here a cel can also
//! be said to cover something, painted or not.

use std::{collections::HashMap, sync::Arc};

use crate::{
    Area, Bounds, CanvasError, Document, Image, LayerKind, Pixel, Sprite, TRANSPARENT, Tile,
    canvas::MAX_PIXELS, cels, document::Merge, slice::MAX_EXTENT,
};

/// By the layer and frame of the cel, and then by the position.
pub(crate) type PastEdges = HashMap<(usize, usize), HashMap<(i32, i32), Pixel>>;

/// The size of a tile, or of a pixel.
type Unit = (i32, i32);

pub(crate) fn in_pixels(bounds: Bounds, unit: Unit) -> Bounds {
    Bounds { x: bounds.x * unit.0, y: bounds.y * unit.1, width: bounds.width * unit.0, height: bounds.height * unit.1 }
}

/// The whole units around some pixels.
pub(crate) fn in_units(bounds: Bounds, unit: Unit) -> Bounds {
    let (x, y) = (bounds.x.div_euclid(unit.0), bounds.y.div_euclid(unit.1));
    let last = ((bounds.x + bounds.width - 1).div_euclid(unit.0), (bounds.y + bounds.height - 1).div_euclid(unit.1));
    Bounds { x, y, width: last.0 - x + 1, height: last.1 - y + 1 }
}

fn within(position: i32) -> i32 {
    position.clamp(-MAX_EXTENT, MAX_EXTENT)
}

impl Sprite {
    pub(crate) fn unit_of(&self, tileset: Option<usize>) -> Unit {
        tileset.map_or((1, 1), |index| {
            let tileset = &self.tilesets[index];
            (tileset.tile_width as i32, tileset.tile_height as i32)
        })
    }

    /// Whether a layer has a cel on a frame. It can be one with nothing in it, and
    /// the background always has them.
    pub fn has_cel(&self, layer: usize, frame: usize) -> bool {
        let layer = &self.layers[layer];
        !layer.is_group() && (layer.background || !layer.cels[frame].is_blank() || (!layer.is_reference() && layer.cels.bounds(frame).is_some()))
    }

    /// The part of the image of a cel that belongs to it, in tiles on a tilemap.
    /// It covers what it is said to and everything that is painted.
    pub fn cel_box(&self, layer: usize, frame: usize) -> Option<Bounds> {
        if !self.has_cel(layer, frame) {
            return None;
        }
        let layer = &self.layers[layer];
        let image = &layer.cels[frame];
        if layer.background || layer.is_reference() {
            return Some(image.bounds_at((0, 0)));
        }
        match (layer.cels.bounds(frame), image.painted_bounds()) {
            (Some(said), Some(painted)) => Some(said.union(painted)),
            (said, painted) => said.or(painted),
        }
    }

    /// Where a cel is, in pixels of the sprite.
    pub fn cel_bounds(&self, layer: usize, frame: usize) -> Option<Bounds> {
        let bounds = self.cel_box(layer, frame)?;
        let layer = &self.layers[layer];
        Some(match layer.is_reference() {
            true => layer.area(frame).bounds(),
            false => in_pixels(bounds, self.unit_of(layer.tileset())),
        })
    }

    /// The image of a cel, only as large as that is.
    pub fn cel_image(&self, layer: usize, frame: usize) -> Option<Image> {
        let bounds = self.cel_box(layer, frame)?;
        let image = &self.layers[layer].cels[frame];
        if bounds == image.bounds_at((0, 0)) {
            return Some(Image::clone(image).without_outside());
        }
        Some(Image::from_fn(bounds, |x, y| image.get_anywhere(x, y).unwrap_or(TRANSPARENT)))
    }

    /// Says that every layer has a cel as large as the canvas on every frame.
    #[must_use]
    pub fn with_whole_cels(mut self) -> Self {
        let whole = self.whole();
        for layer in self.layers.iter_mut().filter(|layer| layer.kind == LayerKind::Image) {
            for frame in 0..self.frames.len() {
                if layer.cels.bounds(frame).is_none() {
                    layer.cels.set_bounds(frame, Some(whole));
                }
            }
        }
        self
    }

    /// Changes what cels are said to cover, in pixels. They came from `old`, where
    /// tiles may have had another size.
    pub(crate) fn map_cel_boxes(&mut self, old: &Self, change: impl Fn(Bounds) -> Option<Bounds>) {
        let units: Vec<_> = self.layers.iter().map(|layer| (old.unit_of(layer.tileset()), self.unit_of(layer.tileset()))).collect();
        for (layer, (from, to)) in std::iter::zip(&mut self.layers, units) {
            layer.cels.map_bounds(|bounds| change(in_pixels(bounds, from)).map(|new| in_units(new, to)));
        }
    }

    /// A pixel that a layer can have. That takes care of tiles that don't exist, and
    /// of the palette entry that means transparent.
    fn proper_pixel(&self, layer: usize, pixel: Pixel) -> Pixel {
        match self.layers[layer].tileset() {
            Some(tileset) if usize::from(Tile::from_pixel(pixel).index) >= self.tilesets[tileset].tiles.len() => TRANSPARENT,
            None if !self.layers[layer].background && self.is_transparent_index(pixel[0].into()) => TRANSPARENT,
            _ if pixel[3] == 0 => TRANSPARENT,
            _ => pixel,
        }
    }

    /// The image for a layer that has `content` with its corner at a position.
    fn placed_on(&self, layer: usize, frame: usize, content: &Image, at: (i32, i32)) -> Result<Arc<Image>, CanvasError> {
        let old = &self.layers[layer].cels[frame];
        let content = content.map(|pixel| self.proper_pixel(layer, pixel));
        if content.is_blank() {
            return Ok(cels::blank_like(old));
        }
        let size = (old.width(), old.height());
        let new = Image::placed(size, at, &content);
        if old.is_blank() && self.weight() + u64::from(size.0) * u64::from(size.1) + new.outside_size() > MAX_PIXELS {
            return Err(CanvasError::TooLarge);
        }
        Ok(Arc::new(new))
    }
}

/// These change one cel, whether its layer is locked or not.
impl Document {
    /// From now on, the cel covers what it does now, even if less of that is
    /// painted. That makes no difference to the artwork.
    pub fn keep_cel_box(&mut self, layer: usize, frame: usize) {
        let bounds = self.sprite().cel_box(layer, frame);
        self.state.sprite.layers[layer].cels.set_bounds(frame, bounds);
    }

    /// The other way around: from now on, the cel only covers what is painted.
    pub fn trim_cel_box(&mut self, layer: usize, frame: usize) {
        let cels = &mut self.state.sprite.layers[layer].cels;
        let bounds = cels[frame].painted_bounds();
        cels.set_bounds(frame, bounds);
    }

    /// A pixel or tile of a cel, by where it is in the image of the layer.
    pub fn read_cel(&self, layer: usize, frame: usize, (x, y): (i32, i32)) -> Pixel {
        let image = &self.sprite().layers[layer].cels[frame];
        let past = || self.past_edges.get(&(layer, frame))?.get(&(x, y)).copied();
        image.get(x, y).or_else(past).or_else(|| image.get_anywhere(x, y)).unwrap_or(TRANSPARENT)
    }

    /// Draws a pixel or tile, without the ink or the selection. All of these are one
    /// undo step until the next commit. Fast enough for whole pictures.
    pub fn write_cel(&mut self, layer: usize, frame: usize, (x, y): (i32, i32), pixel: Pixel) {
        let sprite = self.sprite();
        let mut pixel = sprite.proper_pixel(layer, pixel);
        if sprite.is_background(layer) {
            pixel = sprite.pixel_over(self.background, pixel, 255);
        }
        if self.read_cel(layer, frame, (x, y)) == pixel {
            return;
        }
        self.start_writing();
        let image = &mut self.state.sprite.layers[layer].cels[frame];
        match image.index(x, y) {
            Some(index) => _ = Arc::make_mut(image).replace(index, pixel),
            // These would each need a larger image.
            None => _ = self.past_edges.entry((layer, frame)).or_default().insert((x, y), pixel),
        }
        self.everything_changed();
    }

    pub(crate) fn start_writing(&mut self) {
        if self.merge != Some(Merge::Written) {
            self.named(t!("core.cel_boxes.draw")).edit(Some(Merge::Written), |_| {});
        }
    }

    /// Whether pixels were drawn that way since the last commit.
    pub fn is_writing(&self) -> bool {
        self.merge == Some(Merge::Written)
    }

    /// Has the images show all that was written so far. The undo step goes on.
    pub fn settle_writing(&mut self) {
        for ((layer, frame), pixels) in std::mem::take(&mut self.past_edges) {
            let pixels: Vec<_> = pixels.into_iter().map(|((x, y), pixel)| (x, y, pixel)).collect();
            Arc::make_mut(&mut self.state.sprite.layers[layer].cels[frame]).change(&pixels, true);
        }
    }

    pub(crate) fn finish_writing(&mut self) {
        if self.merge == Some(Merge::Written) {
            self.settle_writing();
            self.revision += 1;
            self.everything_changed();
        }
    }

    /// Exchanges the image of a cel and those linked to it, or makes a new cel if it
    /// is to be `fresh`, which is linked to none. The corner of the `content` is at
    /// a pixel or tile of the canvas. References stay where they are.
    fn place_image(&mut self, (layer, frame): (usize, usize), content: &Image, at: (i32, i32), fresh: bool) -> Result<(), CanvasError> {
        self.commit();
        let sprite = self.sprite();
        if sprite.layers[layer].is_group() {
            return Ok(());
        }
        let at = (within(at.0), within(at.1));
        let (image, area) = if sprite.layers[layer].is_reference() {
            let (old, area) = (&sprite.layers[layer].cels[frame], sprite.layers[layer].area(frame));
            let (width, height) = (f64::from(content.width()), f64::from(content.height()));
            let area = match fresh || old.is_blank() {
                true => Area::new(at.0.into(), at.1.into(), width, height),
                false => Area::new(area.x, area.y, area.width * width / f64::from(old.width()), area.height * height / f64::from(old.height())),
            };
            (Arc::new(content.clone()), area)
        } else {
            (sprite.placed_on(layer, frame, content, at)?, Area::default())
        };
        let name = if fresh { t!("core.cel_boxes.new_cel") } else { t!("core.cel_boxes.draw") };
        self.or_named(name).edit(None, |state| {
            let cels = &mut state.sprite.layers[layer].cels;
            if fresh {
                cels.set(frame, image, 255);
            } else {
                cels[frame] = image;
            }
            cels.set_area(frame, area);
            cels.set_bounds(frame, Some(content.bounds_at(at)));
        });
        Ok(())
    }

    /// Puts a new cel on a frame, in the place of what is there.
    pub fn new_cel(&mut self, layer: usize, frame: usize, content: &Image, at: (i32, i32)) -> Result<(), CanvasError> {
        self.place_image((layer, frame), content, at, true)
    }

    /// Changes the image of a cel and where that is, also for those linked to it.
    pub fn set_cel_image(&mut self, layer: usize, frame: usize, content: &Image, at: (i32, i32)) -> Result<(), CanvasError> {
        self.place_image((layer, frame), content, at, false)
    }

    /// Takes a cel off a frame. The background becomes empty instead.
    pub fn remove_cel(&mut self, layer: usize, frame: usize) {
        self.commit();
        if self.sprite().has_cel(layer, frame) {
            self.or_named(t!("core.cel_boxes.clear_cels")).edit(None, |state| cels::clear(&mut state.sprite.layers[layer].cels, frame));
        }
    }

    /// Moves a cel, with its corner to a pixel of the sprite. Tilemaps only go by
    /// whole tiles. The background stays.
    pub fn place_cel(&mut self, layer: usize, frame: usize, (x, y): (i32, i32)) {
        self.commit();
        let sprite = self.sprite();
        let Some(bounds) = sprite.cel_bounds(layer, frame).filter(|old| (old.x, old.y) != (x, y)) else {
            return;
        };
        if sprite.is_background(layer) {
            return;
        }
        let (x, y) = (within(x), within(y));
        if sprite.layers[layer].is_reference() {
            let area = sprite.layers[layer].area(frame).moved((x - bounds.x, y - bounds.y));
            self.or_named(t!("core.cel_boxes.move_cels")).edit(None, |state| state.sprite.layers[layer].cels.set_area(frame, area));
            return;
        }
        let unit = sprite.unit_of(sprite.layers[layer].tileset());
        let to = ((x + unit.0 / 2).div_euclid(unit.0), (y + unit.1 / 2).div_euclid(unit.1));
        let Some(old) = sprite.cel_box(layer, frame).filter(|old| (old.x, old.y) != to) else {
            return;
        };
        let image = &sprite.layers[layer].cels[frame];
        let moved = image.whole().map(|(place, content)| {
            let at = (place.x + to.0 - old.x, place.y + to.1 - old.y);
            Arc::new(Image::placed((image.width(), image.height()), at, &content))
        });
        self.or_named(t!("core.cel_boxes.move_cels")).edit(None, |state| {
            let cels = &mut state.sprite.layers[layer].cels;
            if let Some(moved) = moved {
                cels[frame] = moved;
            }
            cels.set_bounds(frame, Some(Bounds { x: to.0, y: to.1, ..old }));
        });
    }

    /// Moves a cel to another frame of its layer, over what is there.
    pub fn move_cel(&mut self, layer: usize, from: usize, to: usize) {
        self.commit();
        if from != to && self.sprite().has_cel(layer, from) {
            self.or_named(t!("core.cel_boxes.move_cels")).edit(None, |state| {
                let cels = &mut state.sprite.layers[layer].cels;
                cels.link(to, from);
                cels::clear(cels, from);
            });
        }
    }

    pub fn set_one_cel_opacity(&mut self, layer: usize, frame: usize, opacity: u8) {
        self.commit();
        let cels = &self.sprite().layers[layer].cels;
        if cels.opacity(frame) != opacity && !self.sprite().is_background(layer) {
            self.or_named(t!("core.cel_boxes.cel_opacity")).edit(None, |state| state.sprite.layers[layer].cels.set_opacity(frame, opacity));
        }
    }

    pub fn set_z_index(&mut self, layer: usize, frame: usize, z_index: i16) {
        self.commit();
        let cels = &self.sprite().layers[layer].cels;
        if cels.z_index(frame) != z_index && !self.sprite().is_background(layer) {
            self.or_named(t!("core.cel_boxes.cel_order")).edit(None, |state| state.sprite.layers[layer].cels.set_z_index(frame, z_index));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Color, Scaling, Transform, decode_aseprite, encode_aseprite};

    const RED: Color = [255, 0, 0, 255];
    const BLUE: Color = [0, 0, 255, 255];

    fn bounds(x: i32, y: i32, width: i32, height: i32) -> Bounds {
        Bounds { x, y, width, height }
    }

    fn red(width: u32, height: u32) -> Image {
        Image::new(width, height).map(|_| RED)
    }

    /// With a red cel of 2×2 pixels at (3, 1), on a canvas of 8×6.
    fn drawing() -> Document {
        let mut doc = Document::new(8, 6);
        doc.new_cel(0, 0, &red(2, 2), (3, 1)).unwrap();
        doc
    }

    #[test]
    fn cels_can_be_empty() {
        let mut doc = Document::new(8, 6);
        assert!(!doc.sprite().has_cel(0, 0));
        assert_eq!(doc.sprite().cel_box(0, 0), None);
        doc.new_cel(0, 0, &Image::new(3, 2), (-1, 4)).unwrap();
        assert_eq!(doc.sprite().cel_bounds(0, 0), Some(bounds(-1, 4, 3, 2)));
        // Drawing by hand makes it larger.
        doc.stamp(7, 0, 1, RED);
        assert_eq!(doc.sprite().cel_box(0, 0), Some(bounds(-1, 0, 9, 6)));
        doc.remove_cel(0, 0);
        assert!(!doc.sprite().has_cel(0, 0));
        doc.undo();
        doc.undo();
        assert_eq!(doc.sprite().cel_bounds(0, 0), Some(bounds(-1, 4, 3, 2)));
        doc.undo();
        assert!(!doc.sprite().has_cel(0, 0));
        assert!(Document::from_sprite(Sprite::new(4, 4).with_whole_cels()).sprite().has_cel(0, 0));
    }

    #[test]
    fn cels_go_where_they_are_put() {
        let mut doc = drawing();
        let key = doc.sprite().layers()[0].cel_key(0).number();
        doc.place_cel(0, 0, (-1, 5));
        assert_eq!(doc.sprite().cel_bounds(0, 0), Some(bounds(-1, 5, 2, 2)));
        assert_eq!(doc.sprite().cel_image(0, 0), Some(red(2, 2)));
        doc.place_cel(0, 0, (0, 0));
        assert_eq!(doc.sprite().layers()[0].cel(0).get(1, 1), Some(RED));
        assert_eq!(doc.sprite().layers()[0].cel_key(0).number(), key);
        doc.place_cel(0, 0, (i32::MAX, i32::MIN));
        assert_eq!(doc.steps().last(), Some("Move Cels"));
        doc.undo();
        doc.undo();
        doc.undo();
        assert_eq!(doc.sprite().cel_bounds(0, 0), Some(bounds(3, 1, 2, 2)));
        // The background can't go anywhere.
        doc.make_background(0);
        let steps = doc.step_count();
        doc.place_cel(0, 0, (2, 2));
        doc.set_z_index(0, 0, 3);
        doc.set_one_cel_opacity(0, 0, 3);
        assert_eq!((doc.step_count(), doc.sprite().cel_bounds(0, 0)), (steps, Some(bounds(0, 0, 8, 6))));
    }

    #[test]
    fn single_pixels_are_one_step() {
        let mut doc = drawing();
        doc.set_undo_limit(Some(usize::MAX));
        doc.keep_cel_box(0, 0);
        let steps = doc.step_count();
        for x in 0..2 {
            for y in 0..2 {
                doc.write_cel(0, 0, (3 + x, 1 + y), TRANSPARENT);
            }
        }
        assert_eq!(doc.read_cel(0, 0, (3, 1)), TRANSPARENT);
        assert!(doc.is_unsettled());
        assert_eq!(doc.settled_sprite().unwrap().cel_image(0, 0), Some(red(2, 2)));
        doc.commit();
        assert_eq!(doc.step_count(), steps + 1);
        // It still covers the same, with nothing in it.
        assert_eq!(doc.sprite().cel_image(0, 0), Some(Image::new(2, 2)));
        // The step has the image as it was.
        assert!(doc.undo_memory().unwrap() >= 8 * 6 * 4);
        doc.undo();
        assert_eq!(doc.sprite().cel_image(0, 0), Some(red(2, 2)));
        doc.redo();
        assert!(doc.sprite().layers()[0].cel(0).is_blank());
        // What is there already is no step.
        doc.write_cel(0, 0, (3, 1), TRANSPARENT);
        doc.commit();
        assert_eq!(doc.step_count(), steps + 1);
    }

    #[test]
    fn pixels_can_be_past_the_edges() {
        let mut doc = drawing();
        doc.place_cel(0, 0, (-1, 0));
        let steps = doc.step_count();
        doc.write_cel(0, 0, (-1, 0), BLUE);
        doc.write_cel(0, 0, (0, 0), BLUE);
        assert_eq!((doc.read_cel(0, 0, (-1, 0)), doc.read_cel(0, 0, (-1, 1))), (BLUE, RED));
        doc.settle_writing();
        assert_eq!(doc.sprite().cel_image(0, 0).unwrap().pixels(), [BLUE, BLUE, RED, RED]);
        doc.write_cel(0, 0, (-1, 1), TRANSPARENT);
        doc.commit();
        assert_eq!(doc.sprite().cel_image(0, 0).unwrap().pixels(), [BLUE, BLUE, TRANSPARENT, RED]);
        assert_eq!(doc.step_count(), steps + 1);
        doc.undo();
        assert_eq!(doc.sprite().cel_image(0, 0), Some(red(2, 2)));
    }

    #[test]
    fn links_change_together() {
        let mut doc = drawing();
        doc.set_layers_continuous(&[0], true);
        doc.add_frame(true);
        assert!(doc.sprite().layers()[0].is_linked(0));
        doc.set_cel_image(0, 1, &Image::new(4, 1).map(|_| BLUE), (2, 2)).unwrap();
        assert_eq!(doc.sprite().cel_bounds(0, 0), Some(bounds(2, 2, 4, 1)));
        doc.write_cel(0, 1, (2, 2), RED);
        assert_eq!(doc.read_cel(0, 0, (2, 2)), RED);
        // A new one is on its own, and so is a frame that has lost its cel.
        doc.new_cel(0, 1, &red(1, 1), (0, 0)).unwrap();
        assert_eq!(doc.sprite().cel_bounds(0, 0), Some(bounds(2, 2, 4, 1)));
        doc.undo();
        doc.remove_cel(0, 0);
        assert!(!doc.sprite().has_cel(0, 0) && doc.sprite().has_cel(0, 1));
        let key = doc.sprite().layers()[0].cel_key(1).number();
        doc.move_cel(0, 1, 0);
        assert!(doc.sprite().has_cel(0, 0) && !doc.sprite().has_cel(0, 1));
        assert_eq!(doc.sprite().layers()[0].cel_key(0).number(), key);
    }

    #[test]
    fn what_cels_cover_follows_the_canvas() {
        let mut doc = Document::new(8, 6);
        doc.new_cel(0, 0, &Image::new(4, 2), (2, 2)).unwrap();
        doc.set_canvas(bounds(1, 1, 4, 4)).unwrap();
        assert_eq!(doc.sprite().cel_box(0, 0), Some(bounds(1, 1, 4, 2)));
        doc.resize_sprite(8, 8, Scaling::Nearest).unwrap();
        assert_eq!(doc.sprite().cel_box(0, 0), Some(bounds(2, 2, 8, 4)));
        doc.transform_sprite(Transform::FlipY).unwrap();
        assert_eq!(doc.sprite().cel_box(0, 0), Some(bounds(2, 2, 8, 4)));
        doc.transform_sprite(Transform::Clockwise).unwrap();
        assert_eq!(doc.sprite().cel_box(0, 0), Some(bounds(2, 2, 4, 8)));
        doc.cut_canvas(bounds(0, 0, 8, 8)).unwrap();
        assert_eq!(doc.sprite().cel_box(0, 0), Some(bounds(2, 2, 4, 8)));
        doc.cut_canvas(bounds(0, 0, 8, 6)).unwrap();
        assert_eq!(doc.sprite().cel_box(0, 0), Some(bounds(2, 2, 4, 4)));
        doc.cut_canvas(bounds(0, 0, 1, 1)).unwrap();
        assert!(!doc.sprite().has_cel(0, 0));
    }

    #[test]
    fn tilemaps_go_by_tiles() {
        let mut doc = Document::new(8, 8);
        doc.stamp(0, 0, 1, RED);
        doc.commit();
        doc.add_tilemap(None, 4, 4);
        doc.stamp(1, 1, 1, RED);
        doc.commit();
        let layer = doc.active_layer();
        assert_eq!(doc.sprite().cel_box(layer, 0), Some(bounds(0, 0, 1, 1)));
        assert_eq!(doc.sprite().cel_bounds(layer, 0), Some(bounds(0, 0, 4, 4)));
        doc.place_cel(layer, 0, (5, 3));
        assert_eq!(doc.sprite().cel_bounds(layer, 0), Some(bounds(4, 4, 4, 4)));
        // Tiles that there are none of stay empty.
        let missing = Tile { index: 900, ..Tile::EMPTY }.to_pixel();
        doc.write_cel(layer, 0, (0, 0), missing);
        assert_eq!(doc.read_cel(layer, 0, (0, 0)), TRANSPARENT);
        doc.set_cel_image(layer, 0, &Image::new(2, 1).map(|_| missing), (0, 0)).unwrap();
        assert_eq!(doc.sprite().cel_bounds(layer, 0), Some(bounds(0, 0, 8, 4)));
        assert!(doc.sprite().layers()[layer].cel(0).is_blank());
    }

    #[test]
    fn the_background_stays_solid() {
        let mut doc = drawing();
        doc.set_background_color(BLUE);
        doc.make_background(0);
        doc.write_cel(0, 0, (3, 1), TRANSPARENT);
        doc.commit();
        assert_eq!(doc.sprite().layers()[0].cel(0).get(3, 1), Some(BLUE));
        doc.new_cel(0, 0, &red(2, 2), (0, 0)).unwrap();
        assert!(doc.sprite().layers()[0].cel(0).pixels().iter().all(|pixel| pixel[3] == 255));
        assert_eq!(doc.sprite().cel_bounds(0, 0), Some(bounds(0, 0, 8, 6)));
        doc.remove_cel(0, 0);
        assert_eq!(doc.sprite().layers()[0].cel(0).get(0, 0), Some(BLUE));
    }

    #[test]
    fn files_say_what_cels_cover() {
        let bytes = encode_aseprite(drawing().sprite());
        let mut doc = Document::from_sprite(decode_aseprite(&bytes).unwrap().sprite);
        for at in [(3, 1), (4, 1), (3, 2), (4, 2)] {
            doc.write_cel(0, 0, at, TRANSPARENT);
        }
        doc.commit();
        assert_eq!(doc.sprite().cel_box(0, 0), Some(bounds(3, 1, 2, 2)));
    }
}
