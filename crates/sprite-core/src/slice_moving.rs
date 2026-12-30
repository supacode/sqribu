//! Moving slices together with the artwork that they cover.

use std::sync::Arc;

use crate::{
    BlendMode, Bounds, Document, Image, Pixel, SliceKey, Sprite, TRANSPARENT, TilesetMode, blend::blend,
    document::{Merge, State}, tile_drawing::TileBase,
};

/// Slices about to be moved, for [`Document::move_slices`].
pub struct SliceGrab {
    /// Everything as it was.
    sprite: Sprite,
    slices: Vec<(usize, SliceKey)>,
    layers: Vec<usize>,
    /// How far they went so far.
    by: (i32, i32),
}

fn moved(bounds: Bounds, by: (i32, i32)) -> Bounds {
    Bounds { x: bounds.x + by.0, y: bounds.y + by.1, ..bounds }
}

fn covers(areas: &[Bounds], x: i32, y: i32) -> bool {
    areas.iter().any(|area| area.contains(x, y))
}

/// What is at a position after some areas were moved. Where they were is empty.
fn after_move(areas: &[Bounds], by: (i32, i32), mixes: bool, (x, y): (i32, i32), read: impl Fn(i32, i32) -> Pixel) -> Pixel {
    let below = if covers(areas, x, y) { TRANSPARENT } else { read(x, y) };
    let from = (x - by.0, y - by.1);
    let above = if covers(areas, from.0, from.1) { read(from.0, from.1) } else { TRANSPARENT };
    match above[3] {
        0 => below,
        255 => above,
        _ if mixes => blend(below, above, 255, BlendMode::Normal),
        _ => above,
    }
}

/// Moves areas of an image, also those outside of it.
fn move_areas(image: &Image, areas: &[Bounds], by: (i32, i32), mixes: bool) -> Option<Image> {
    let place = image.painted_bounds()?;
    if areas.iter().all(|area| area.intersection(place).is_empty()) {
        return None;
    }
    let bounds = place.union(moved(place, by));
    let read = |x, y| image.get_anywhere(x, y).unwrap_or(TRANSPARENT);
    let content = Image::from_fn(bounds, |x, y| after_move(areas, by, mixes, (x, y), read));
    Some(Image::placed((image.width(), image.height()), (bounds.x, bounds.y), &content))
}

impl State {
    fn move_areas(&mut self, layer: usize, areas: &[Bounds], by: (i32, i32), mode: TilesetMode) {
        let (sprite, frame) = (&self.sprite, self.frame);
        let mixes = !sprite.is_indexed();
        let Some(tileset) = sprite.layers[layer].tileset() else {
            let image = move_areas(&sprite.layers[layer].cels[frame], areas, by, mixes);
            // Nothing is kept past the edges of the background.
            let image = image.map(|image| if sprite.is_background(layer) { image.without_outside() } else { image });
            if let Some(image) = image {
                self.sprite.layers[layer].cels[frame] = Arc::new(image);
            }
            return;
        };

        // Whole tiles can stay the ones they are.
        let set = &sprite.tilesets[tileset];
        let (width, height) = (set.tile_width() as i32, set.tile_height() as i32);
        let fits = |x: i32, y: i32| x % width == 0 && y % height == 0;
        if fits(by.0, by.1) && areas.iter().all(|area| fits(area.x, area.y) && fits(area.width, area.height)) {
            let cells = |area: &Bounds| Bounds {
                x: area.x / width,
                y: area.y / height,
                width: area.width / width,
                height: area.height / height,
            };
            let cells: Vec<Bounds> = areas.iter().map(cells).collect();
            let image = move_areas(&sprite.layers[layer].cels[frame], &cells, (by.0 / width, by.1 / height), false);
            if let Some(image) = image {
                self.sprite.layers[layer].cels[frame] = Arc::new(image);
            }
            return;
        }

        let canvas = Bounds { x: 0, y: 0, width: sprite.width() as i32, height: sprite.height() as i32 };
        let around = areas.iter().map(|area| area.union(moved(*area, by))).reduce(Bounds::union);
        let around = around.unwrap_or_default().intersection(canvas);
        let read = |x, y| sprite.pixel_at(layer, frame, x, y).unwrap_or(TRANSPARENT);
        let places = (around.y..around.y + around.height).flat_map(|y| (around.x..around.x + around.width).map(move |x| (x, y)));
        let places = places.filter(|(x, y)| covers(areas, *x, *y) || covers(areas, x - by.0, y - by.1));
        let pixels: Vec<_> = places.map(|place| (place, after_move(areas, by, mixes, place, read))).collect();
        let active = std::mem::replace(&mut self.layer, layer);
        if let Some(base) = TileBase::of(self, mode) {
            for ((x, y), pixel) in pixels {
                self.put(Some(&base), x, y, pixel);
            }
            self.settle_tiles(&base);
        }
        self.layer = active;
    }
}

impl Document {
    /// Gets hold of slices, and of what they cover on some layers on the active
    /// frame. Groups stand for everything in them, and locked and hidden layers
    /// stay as they are. `None` if there is no artwork to move.
    pub fn grab_slices(&mut self, which: &[usize], layers: &[usize]) -> Option<SliceGrab> {
        self.commit();
        let (sprite, frame) = (self.sprite(), self.active_frame());
        let chosen = |layer: usize| layers.contains(&layer) || sprite.parents(layer).any(|group| layers.contains(&group));
        let moves = |layer: &usize| {
            chosen(*layer) && sprite.layers[*layer].is_artwork() && sprite.is_visible(*layer) && !sprite.is_locked(*layer)
        };
        let layers: Vec<usize> = (0..sprite.layers.len()).filter(moves).collect();
        let key = |index: &usize| Some((*index, *sprite.slices[*index].visible_key(frame)?));
        let slices = which.iter().filter_map(key).collect();
        (!layers.is_empty()).then(|| SliceGrab { sprite: sprite.clone(), slices, layers, by: (0, 0) })
    }

    /// Moves slices with their artwork, by a number of pixels from where they were
    /// grabbed. Repeated calls are one undo step until the next commit.
    ///
    /// On tilemaps, whole tiles are moved if everything is on the grid. Otherwise
    /// there are new tiles, so that nothing changes anywhere else.
    pub fn move_slices(&mut self, grab: &mut SliceGrab, by: (i32, i32)) {
        if std::mem::replace(&mut grab.by, by) == by {
            return;
        }
        if by == (0, 0) {
            if self.merge == Some(Merge::SliceArt) {
                self.undo_merged();
            }
            return;
        }
        let areas: Vec<Bounds> = grab.slices.iter().map(|(_, key)| key.bounds).collect();
        // Tiles are only removed by those who want that.
        let mode = match self.tileset_mode() {
            TilesetMode::Automatic => TilesetMode::Automatic,
            _ => TilesetMode::Add,
        };
        self.named(t!("core.slice_moving.move_slices")).edit(Some(Merge::SliceArt), |state| {
            state.sprite = grab.sprite.clone();
            for (index, key) in &grab.slices {
                let key = SliceKey { bounds: moved(key.bounds, by), ..*key };
                state.sprite.slices[*index].set_key(state.frame, key);
            }
            for layer in &grab.layers {
                state.move_areas(*layer, &areas, by, mode);
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{CelRange, Color, decode_aseprite, encode_aseprite};

    const RED: Color = [255, 0, 0, 255];
    const BLUE: Color = [0, 0, 255, 255];

    fn area(x: i32, y: i32, width: i32, height: i32) -> Bounds {
        Bounds { x, y, width, height }
    }

    fn check(doc: &Document) {
        let loaded = decode_aseprite(&encode_aseprite(doc.sprite())).unwrap();
        assert_eq!(&loaded.sprite, doc.sprite());
    }

    fn color(doc: &Document, layer: usize, x: i32, y: i32) -> Pixel {
        doc.sprite().pixel_at(layer, doc.active_frame(), x, y).unwrap()
    }

    #[test]
    fn artwork_goes_along_with_its_slices() {
        let mut doc = Document::new(12, 8);
        doc.stamp(1, 1, 1, RED);
        doc.stamp(5, 1, 1, BLUE);
        doc.stamp(10, 1, 1, RED);
        doc.duplicate_layer();
        doc.duplicate_layer();
        doc.toggle_layer_locked(0);
        doc.add_slice(area(0, 0, 3, 3));
        doc.add_slice(area(4, 0, 3, 3));
        doc.commit();
        let before = doc.sprite().clone();
        let mut grab = doc.grab_slices(&[0, 1], &[0, 1]).unwrap();
        for by in [(1, 1), (4, 0), (5, 0)] {
            doc.move_slices(&mut grab, by);
        }
        doc.commit();
        // One lands where the other was, and what is not covered stays.
        assert_eq!([1, 5, 6, 10].map(|x| color(&doc, 1, x, 1)), [TRANSPARENT, TRANSPARENT, RED, BLUE]);
        for layer in [0, 2] {
            assert_eq!(doc.sprite().layers()[layer], before.layers()[layer]);
        }
        assert_eq!(doc.sprite().slices()[1].keys()[0].bounds, area(9, 0, 3, 3));
        check(&doc);
        doc.undo();
        assert_eq!(doc.sprite(), &before);
        // Back at the start there is nothing to undo.
        let mut grab = doc.grab_slices(&[0], &[1]).unwrap();
        doc.move_slices(&mut grab, (2, 0));
        doc.move_slices(&mut grab, (0, 0));
        assert_eq!(doc.sprite(), &before);
        assert!(doc.grab_slices(&[0], &[0]).is_none());
    }

    #[test]
    fn artwork_is_kept_past_the_edges() {
        let mut doc = Document::new(8, 8);
        doc.stamp(1, 1, 1, RED);
        doc.add_slice(area(0, 0, 3, 3));
        let mut grab = doc.grab_slices(&[0], &[0]).unwrap();
        doc.move_slices(&mut grab, (-4, 0));
        doc.commit();
        assert_eq!(color(&doc, 0, 1, 1), TRANSPARENT);
        let mut grab = doc.grab_slices(&[0], &[0]).unwrap();
        doc.move_slices(&mut grab, (5, 0));
        doc.commit();
        assert_eq!(color(&doc, 0, 2, 1), RED);
    }

    #[test]
    fn the_background_has_no_holes() {
        for indexed in [false, true] {
            let mut doc = Document::new(8, 8);
            doc.stamp(1, 1, 1, RED);
            doc.make_background(0);
            if indexed {
                doc.convert_to_indexed();
            }
            let art = color(&doc, 0, 1, 1);
            doc.add_slice(area(0, 0, 3, 3));
            let mut grab = doc.grab_slices(&[0], &[0]).unwrap();
            doc.move_slices(&mut grab, (3, 0));
            doc.move_slices(&mut grab, (4, 0));
            doc.commit();
            assert_eq!(color(&doc, 0, 5, 1), art);
            assert!([1, 4].iter().all(|x| color(&doc, 0, *x, 1)[3] == 255 && color(&doc, 0, *x, 1) != art));
            check(&doc);
        }
    }

    /// Two tiles of 2 × 2, and the first one again in the last column, on two
    /// linked frames.
    fn tilemap() -> Document {
        let mut doc = Document::new(8, 4);
        doc.add_tilemap(None, 2, 2);
        doc.stamp(0, 0, 1, RED);
        doc.stamp(2, 0, 1, BLUE);
        doc.stamp(6, 0, 1, RED);
        doc.commit();
        doc.add_frame(true);
        doc.link_cels(&CelRange::between((1, 0), (1, 1)));
        assert_eq!(doc.sprite().tilesets()[0].tiles().len(), 3);
        doc
    }

    #[test]
    fn whole_tiles_stay_the_same_ones() {
        let mut doc = tilemap();
        doc.add_slice(area(0, 0, 2, 2));
        let mut grab = doc.grab_slices(&[0], &[1]).unwrap();
        // On the way there are other tiles.
        doc.move_slices(&mut grab, (3, 1));
        assert!(doc.sprite().tilesets()[0].tiles().len() > 3);
        doc.move_slices(&mut grab, (4, 2));
        doc.commit();
        assert_eq!(doc.sprite().tilesets()[0].tiles().len(), 3);
        let tile = |x, y| doc.sprite().tile_at(1, 0, x, y).unwrap().index;
        assert_eq!([tile(0, 0), tile(4, 2), tile(6, 0)], [0, 1, 1]);
        assert!(doc.sprite().layers()[1].are_linked(0, 1));
        check(&doc);
    }

    #[test]
    fn tiles_elsewhere_look_the_same() {
        for mode in TilesetMode::ALL {
            let mut doc = tilemap();
            doc.set_tileset_mode(mode);
            doc.add_slice(area(0, 0, 2, 2));
            let before = doc.sprite().clone();
            let mut grab = doc.grab_slices(&[0], &[1]).unwrap();
            doc.move_slices(&mut grab, (1, 1));
            doc.commit();
            let found = [(0, 0), (1, 1), (2, 0), (6, 0)].map(|(x, y)| color(&doc, 1, x, y));
            assert_eq!(found, [TRANSPARENT, RED, BLUE, RED], "{mode:?}");
            check(&doc);
            doc.undo();
            assert_eq!(doc.sprite(), &before);
        }
    }
}
