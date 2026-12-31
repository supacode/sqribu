//! What using the brush once would change, for showing it before it is done. It
//! is drawn like anything else, but the pixels go into a layer of their own, so
//! that no picture has to be copied, however large it is.

use crate::{
    Bounds, Dab, Document, Image, Ink, Paint, Pixel, Region, Sprite, TRANSPARENT, Tile,
    tile_drawing::TilesetMode,
};

/// Pixels are kept in squares of this size.
const SQUARE: usize = 32;

type Square = [Option<Pixel>; SQUARE * SQUARE];

/// Pixels on top of others, few of which are there.
#[derive(Clone, PartialEq)]
pub(crate) struct Overlay {
    width: usize,
    height: usize,
    squares: Vec<Option<Box<Square>>>,
}

impl Overlay {
    fn new(width: u32, height: u32) -> Self {
        let (width, height) = (width as usize, height as usize);
        let count = width.div_ceil(SQUARE) * height.div_ceil(SQUARE);
        Self { width, height, squares: vec![None; count] }
    }

    /// The square with a position, and the place in it.
    fn place(&self, x: i32, y: i32) -> Option<(usize, usize)> {
        let (x, y) = (usize::try_from(x).ok()?, usize::try_from(y).ok()?);
        let inside = x < self.width && y < self.height;
        let square = y / SQUARE * self.width.div_ceil(SQUARE) + x / SQUARE;
        inside.then_some((square, y % SQUARE * SQUARE + x % SQUARE))
    }

    pub(crate) fn get(&self, x: i32, y: i32) -> Option<Pixel> {
        let (square, index) = self.place(x, y)?;
        self.squares[square].as_ref()?[index]
    }

    fn set(&mut self, x: i32, y: i32, pixel: Option<Pixel>) {
        let Some((square, index)) = self.place(x, y) else {
            return;
        };
        if pixel.is_some() || self.squares[square].is_some() {
            self.squares[square].get_or_insert_with(|| Box::new([None; SQUARE * SQUARE]))[index] = pixel;
        }
    }

    /// What there is in a square.
    fn bounds(&self, square: usize) -> Option<Bounds> {
        let pixels = self.squares[square].as_ref()?;
        let across = self.width.div_ceil(SQUARE);
        let corner = ((square % across * SQUARE) as i32, (square / across * SQUARE) as i32);
        let set = pixels.iter().enumerate().filter(|(_, pixel)| pixel.is_some());
        set.map(|(index, _)| {
            let (x, y) = ((index % SQUARE) as i32, (index / SQUARE) as i32);
            Bounds { x: corner.0 + x, y: corner.1 + y, width: 1, height: 1 }
        })
        .reduce(union)
    }

    /// Areas around everything there is. What is far from each other is in
    /// different ones.
    fn regions(&self) -> Vec<Bounds> {
        let across = self.width.div_ceil(SQUARE);
        let mut left: Vec<_> = (0..self.squares.len()).map(|square| self.squares[square].is_some()).collect();
        let mut regions = Vec::new();
        for first in 0..left.len() {
            let mut next = vec![];
            if std::mem::take(&mut left[first]) {
                next.push(first);
            }
            let mut region: Option<Bounds> = None;
            while let Some(square) = next.pop() {
                let Some(bounds) = self.bounds(square) else {
                    continue;
                };
                region = Some(region.map_or(bounds, |region| union(region, bounds)));
                let (x, y) = (square % across, square / across);
                for y in y.saturating_sub(1)..(y + 2).min(left.len() / across) {
                    for x in x.saturating_sub(1)..(x + 2).min(across) {
                        if std::mem::take(&mut left[y * across + x]) {
                            next.push(y * across + x);
                        }
                    }
                }
            }
            regions.extend(region);
        }
        regions
    }
}

fn union(a: Bounds, b: Bounds) -> Bounds {
    let (right, bottom) = ((a.x + a.width).max(b.x + b.width), (a.y + a.height).max(b.y + b.height));
    let (x, y) = (a.x.min(b.x), a.y.min(b.y));
    Bounds { x, y, width: right - x, height: bottom - y }
}

/// Something that has been tried on the active layer, but not done.
#[derive(Clone, PartialEq)]
pub struct Trial {
    layer: usize,
    pixels: Overlay,
}

impl Trial {
    /// The parts of the sprite that would look different.
    pub fn regions(&self) -> Vec<Region> {
        let region = |b: Bounds| Region { x: b.x as u32, y: b.y as u32, width: b.width as u32, height: b.height as u32 };
        self.pixels.regions().into_iter().map(region).collect()
    }

    /// Whether it is about that layer.
    pub(crate) fn is_on(&self, layer: usize) -> bool {
        self.layer == layer
    }

    /// The pixel that the layer would have. In a tilemap, too.
    pub(crate) fn pixel(&self, sprite: &Sprite, frame: usize, x: i32, y: i32) -> Pixel {
        let pixel = self.pixels.get(x, y).or_else(|| sprite.pixel_at(self.layer, frame, x, y));
        pixel.unwrap_or(TRANSPARENT)
    }
}

impl Document {
    /// What a click with a brush would do, or with a tool that fills something:
    /// that has only one pixel then, or one tile. Nothing changes here.
    pub fn try_brush(&self, ink: Ink, dab: Dab, paint: &Paint, fills: bool) -> Trial {
        let sprite = self.sprite();
        let mut copy = Self::from_sprite(sprite.clone());
        copy.state.layer = self.state.layer;
        copy.state.frame = self.state.frame;
        copy.state.sprite.use_palette_of(self.state.frame);
        copy.state.selection = self.state.selection.clone();
        copy.tile_mode = self.tile_mode;
        copy.tileset_mode = self.tileset_mode;
        copy.brush = self.brush;
        copy.image_brush = self.image_brush.clone();
        copy.background = self.background;
        copy.set_symmetry(self.symmetry());
        copy.set_tiled(self.tiled());
        copy.set_ink(ink);
        // What is random comes out the same when it is done.
        copy.inking.steps = self.inking.steps;
        let cel = self.active_cel();
        let (width, height) = match self.places_tiles() {
            true => (cel.width(), cel.height()),
            false => (sprite.width(), sprite.height()),
        };
        copy.tried = Some(Overlay::new(width, height));
        if fills {
            copy.start_pattern(dab.at);
            copy.fill(Bounds::around(dab.at, dab.at), paint.pixels[1]);
        } else {
            copy.dab(dab, paint);
        }
        let mut pixels = copy.tried.take().expect("it was put there");
        if self.places_tiles() {
            pixels = self.pixels_of_tiles(&pixels);
        }
        Trial { layer: self.state.layer, pixels }
    }

    /// Draws where nothing else is affected by it. Returns whether that makes a
    /// difference.
    pub(crate) fn try_pixel(&mut self, x: i32, y: i32, after: Pixel) -> bool {
        let same = self.read(x, y) == Some(after);
        let into_tile = self.active_tileset().is_some() && !self.tile_mode;
        if into_tile && !same && self.tileset_mode == TilesetMode::Edit {
            let (layer, frame) = (self.active_layer(), self.active_frame());
            if self.sprite().tile_at(layer, frame, x, y).is_none_or(|tile| tile == Tile::EMPTY) {
                return false;
            }
        }
        if let Some(tried) = &mut self.tried {
            tried.set(x, y, (!same).then_some(after));
        }
        !same
    }

    fn pixels_of_tiles(&self, tiles: &Overlay) -> Overlay {
        let sprite = self.sprite();
        let mut pixels = Overlay::new(sprite.width(), sprite.height());
        let Some(set) = self.active_tileset().map(|index| &sprite.tilesets()[index]) else {
            return pixels;
        };
        let (width, height) = (set.tile_width(), set.tile_height());
        for part in tiles.regions() {
            for (row, column) in (part.y..part.y + part.height).flat_map(|y| (part.x..part.x + part.width).map(move |x| (y, x))) {
                let Some(tile) = tiles.get(column, row).map(Tile::from_pixel) else {
                    continue;
                };
                for (y, x) in (0..height).flat_map(|y| (0..width).map(move |x| (y, x))) {
                    let at = (column * width as i32 + x as i32, row * height as i32 + y as i32);
                    pixels.set(at.0, at.1, Some(set.pixel(tile, x, y)));
                }
            }
        }
        pixels
    }
}

impl Sprite {
    /// Like [`Self::flatten_region`], with something that has been tried.
    pub fn flatten_trial(&self, frame: usize, region: Region, trial: &Trial, above_background: Option<&Image>) -> Image {
        let xs: Vec<u32> = (region.x..region.x + region.width).collect();
        let ys: Vec<u32> = (region.y..region.y + region.height).collect();
        self.sample_with(frame, &xs, &ys, above_background, Some(trial))
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;
    use crate::{BrushImage, Color, ImageBrush, Pattern, Selection, Symmetry, Tiled};

    const RED: Color = [255, 0, 0, 255];
    const BLUE: Color = [0, 0, 255, 255];
    const FAINT: Color = [0, 0, 255, 128];

    fn dab(at: (i32, i32), size: i32) -> Dab {
        Dab { at, size: size as f32, angle: 0.0, mix: 1.0 }
    }

    /// The whole picture with the trial, put together from its parts.
    fn shown(doc: &Document, trial: &Trial) -> Image {
        let mut picture = doc.sprite().flatten(doc.active_frame());
        for region in trial.regions() {
            let part = doc.sprite().flatten_trial(doc.active_frame(), region, trial, None);
            for (index, pixel) in part.pixels().iter().enumerate() {
                let (x, y) = (index as u32 % region.width, index as u32 / region.width);
                let at = picture.index((region.x + x) as i32, (region.y + y) as i32).unwrap();
                picture.replace(at, *pixel);
            }
        }
        picture
    }

    /// Tries it, checks that nothing has changed, and then does it.
    fn check(doc: &mut Document, ink: Ink, dab: Dab, pixel: Pixel) {
        doc.set_ink(ink.clone());
        doc.take_changes();
        let before = (doc.revision(), doc.step_count(), doc.sprite().flatten(0));
        let trial = doc.try_brush(ink, dab, &pixel.into(), false);
        let expected = shown(doc, &trial);
        assert_eq!((doc.revision(), doc.step_count(), doc.sprite().flatten(0)), before);
        assert!(!doc.is_unsettled() && doc.take_changes().region.is_none());
        doc.stroke(dab, dab, &pixel.into(), false);
        assert!(doc.sprite().flatten(0) == expected);
        assert!(expected != before.2);
        doc.commit();
    }

    /// Something to draw on.
    fn artwork() -> Document {
        let mut doc = Document::new(70, 50);
        doc.line((3, 3), (60, 40), 9, RED);
        doc.commit();
        doc
    }

    #[test]
    fn it_looks_like_what_is_drawn() {
        let mut doc = artwork();
        for ink in [
            Ink::Copy,
            Ink::Simple,
            Ink::Compose { opacity: 100 },
            Ink::LockAlpha { opacity: 200 },
            Ink::Replace { color: RED },
            Ink::Shade { colors: Arc::from([RED, FAINT, BLUE]), back: false },
            Ink::Blur { strength: 255 },
            Ink::Jumble { strength: 200 },
        ] {
            check(&mut doc, ink, dab((31, 24), 13), FAINT);
            doc.undo();
        }
        check(&mut doc, Ink::Copy, dab((20, 14), 5), TRANSPARENT);
        doc.select(doc.rectangle((0, 0), (31, 31)));
        check(&mut doc, Ink::Simple, dab((31, 24), 7), BLUE);
    }

    #[test]
    fn images_and_repetitions_are_apart() {
        let mut doc = artwork();
        doc.set_symmetry(Symmetry { left_right: true, top_bottom: true, ..Default::default() });
        check(&mut doc, Ink::Simple, dab((2, 2), 3), FAINT);
        let mut large = Document::new(200, 200);
        large.set_symmetry(doc.symmetry());
        let trial = large.try_brush(Ink::Simple, dab((2, 2), 3), &BLUE.into(), false);
        assert_eq!(trial.regions().len(), 4);
        doc.set_symmetry(Symmetry::default());
        doc.set_tiled(Tiled { x: true, y: true });
        check(&mut doc, Ink::Copy, dab((-70, 50), 6), BLUE);
    }

    #[test]
    fn with_a_picture_and_in_an_indexed_sprite() {
        let mut doc = artwork();
        let image = BrushImage::new(
            Image::from_pixels(2, 2, vec![RED, BLUE, TRANSPARENT, FAINT]),
            Selection::rect(Bounds { x: 0, y: 0, width: 2, height: 2 }).unwrap(),
            (0, 0),
        );
        doc.set_image_brush(Some(ImageBrush { image: Arc::new(image), pattern: Pattern::Plain, own_colors: true }));
        check(&mut doc, Ink::Simple, dab((8, 9), 1), BLUE);
        doc.convert_to_indexed();
        let pixel = doc.sprite().pixel_for(BLUE, None);
        check(&mut doc, Ink::Simple, dab((30, 9), 1), pixel);
        doc.set_image_brush(None);
        check(&mut doc, Ink::Compose { opacity: 128 }, dab((24, 18), 6), pixel);
        // Filling has one pixel to show.
        let trial = doc.try_brush(Ink::Copy, dab((5, 40), 9), &pixel.into(), true);
        assert_eq!(trial.regions(), [Region { x: 5, y: 40, width: 1, height: 1 }]);
    }

    #[test]
    fn on_a_frame_with_its_own_palette() {
        let mut doc = artwork();
        doc.set_palette(&[RED, BLUE], false);
        doc.convert_to_indexed();
        doc.add_frame(true);
        doc.separate_palette(&[1]);
        let pixel = doc.sprite().pixel_for(BLUE, None);
        doc.set_palette_color(pixel[0].into(), [0, 200, 0, 255]);
        doc.commit();
        assert_eq!(doc.active_frame(), 1);
        for ink in [Ink::Copy, Ink::Compose { opacity: 128 }, Ink::Replace { color: RED }] {
            doc.set_ink(ink.clone());
            let trial = doc.try_brush(ink, dab((31, 24), 9), &pixel.into(), false);
            let expected = shown(&doc, &trial);
            doc.stroke(dab((31, 24), 9), dab((31, 24), 9), &pixel.into(), false);
            assert!(doc.sprite().flatten(1) == expected);
            doc.commit();
            doc.undo();
        }
    }

    #[test]
    fn on_tilemaps() {
        let mut doc = Document::new(30, 30);
        doc.add_tilemap(None, 8, 8);
        doc.stamp(3, 3, 3, RED);
        doc.commit();
        check(&mut doc, Ink::Simple, dab((8, 4), 5), BLUE);
        // Empty cells may have to stay so.
        doc.set_tileset_mode(TilesetMode::Edit);
        let trial = doc.try_brush(Ink::Simple, dab((20, 20), 5), &RED.into(), false);
        assert!(trial.regions().is_empty());
        doc.set_tile_mode(true);
        let tile = Tile { index: 1, ..Tile::EMPTY }.to_pixel();
        check(&mut doc, Ink::Copy, dab((3, 3), 2), tile);
        check(&mut doc, Ink::Copy, dab((0, 0), 1), TRANSPARENT);
    }

    #[test]
    fn hidden_layers_have_nothing_to_show() {
        let mut doc = artwork();
        doc.set_layers_visible(&[0], false);
        let trial = doc.try_brush(Ink::Copy, dab((9, 9), 5), &BLUE.into(), false);
        assert!(trial.regions().is_empty());
    }
}
