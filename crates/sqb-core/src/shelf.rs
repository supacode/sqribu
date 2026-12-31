//! Tiles laid out next to a tileset, to draw with them. They can be there several
//! times, flipped, and with space between them. The tileset stays as it is.

use std::{collections::{BTreeMap, BTreeSet}, sync::Arc};

use crate::{
    Bounds, BrushImage, Clip, Document, ExtensionData, Image, Properties, Selection, Sprite, TRANSPARENT, Tile, Tileset, Transform, Value,
};

/// How far from the middle tiles can be, in any direction.
pub const MAX_SHELF: i32 = 512;

/// Whose properties they are in files. Files have it, so it stays even if the app
/// gets another name.
const OWNER: &str = "sqribu";
const PROPERTY: &str = "shelf";

/// Which tile is where. Copies share it until one of them changes.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Shelf(Arc<BTreeMap<(i32, i32), Tile>>);

impl Shelf {
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub fn len(&self) -> usize {
        self.0.len()
    }

    pub fn get(&self, x: i32, y: i32) -> Option<Tile> {
        self.0.get(&(y, x)).copied()
    }

    /// From top to bottom and left to right.
    pub fn iter(&self) -> impl Iterator<Item = ((i32, i32), Tile)> {
        self.0.iter().map(|((y, x), tile)| ((*x, *y), *tile))
    }

    /// Around all tiles.
    pub fn bounds(&self) -> Option<Bounds> {
        let mut places = self.iter().map(|(at, _)| at);
        let first = places.next()?;
        let ends = places.fold((first, first), |(low, high), (x, y)| ((low.0.min(x), low.1.min(y)), (high.0.max(x), high.1.max(y))));
        Some(Bounds::around(ends.0, ends.1))
    }

    /// Puts a tile somewhere, or takes the one there away.
    pub fn set(&mut self, (x, y): (i32, i32), tile: Tile) {
        // The empty one is the same whichever way it is turned.
        let tile = if tile.index == 0 { Tile::EMPTY } else { tile };
        if x.abs() > MAX_SHELF || y.abs() > MAX_SHELF || self.get(x, y).unwrap_or(Tile::EMPTY) == tile {
            return;
        }
        let tiles = Arc::make_mut(&mut self.0);
        if tile == Tile::EMPTY {
            tiles.remove(&(y, x));
        } else {
            tiles.insert((y, x), tile);
        }
    }

    pub fn clear(&mut self, places: impl IntoIterator<Item = (i32, i32)>) {
        places.into_iter().for_each(|at| self.set(at, Tile::EMPTY));
    }

    /// Puts something there with its corner at a place. Its empty cells change nothing.
    pub fn put(&mut self, stamp: &BrushImage, (x, y): (i32, i32)) {
        stamp.tiles().for_each(|(at, tile)| self.set((at.0 + x, at.1 + y), tile));
    }

    /// The tiles at some places, to draw with them. `None` if there are not any.
    pub fn take(&self, places: impl IntoIterator<Item = (i32, i32)>) -> Option<BrushImage> {
        BrushImage::of_tiles(places.into_iter().filter_map(|(x, y)| Some(((x, y), self.get(x, y)?))))
    }

    /// The place next to all of them to put something, which is the first one if
    /// there are not any.
    pub fn free_place(&self) -> (i32, i32) {
        self.bounds().map_or((0, 0), |bounds| (bounds.x, bounds.y + bounds.height + 1))
    }

    /// The same with other tiles, or without those that are nothing any more.
    fn map(&mut self, new: impl Fn(Tile) -> Tile) {
        if self.0.values().any(|tile| new(*tile) != *tile) {
            let tiles = self.0.iter().map(|(at, tile)| (*at, new(*tile)));
            self.0 = Arc::new(tiles.filter(|(_, tile)| *tile != Tile::EMPTY).collect());
        }
    }

    /// Takes them along to where the tiles of the tileset are now, or nowhere.
    pub(crate) fn follow(&mut self, place: impl Fn(usize) -> Option<usize>) {
        self.map(|tile| match place(tile.index.into()) {
            Some(index) if index != 0 => Tile { index: index as u16, ..tile },
            _ => Tile::EMPTY,
        });
    }

    /// For tiles that are not square and have been turned themselves.
    pub(crate) fn turn_flips(&mut self) {
        self.map(|tile| Tile { flip_x: tile.flip_y, flip_y: tile.flip_x, ..tile });
    }

    /// Only as a tileset can have them, which may have changed.
    pub(crate) fn settle(&mut self, count: usize, square: bool) {
        self.map(|tile| match usize::from(tile.index) < count {
            true => Tile { swap_axes: tile.swap_axes && square, ..tile },
            false => Tile::EMPTY,
        });
    }

    /// Adds what is in it to the parts of an undo step.
    pub(crate) fn share(&self, parts: &mut crate::memory::Parts) {
        parts.share(&self.0, self.len() * size_of::<((i32, i32), Tile)>());
    }

    /// As numbers: the place, the tile, and its flips.
    fn to_value(&self) -> Value {
        let numbers = self.iter().flat_map(|((x, y), tile)| {
            let [_, _, flips, _] = tile.to_pixel();
            [x, y, tile.index.into(), flips.into()]
        });
        Value::List(numbers.map(|number| Value::Whole(number.into())).collect())
    }

    fn from_value(value: &Value) -> Option<Self> {
        let Value::List(values) = value else {
            return None;
        };
        let numbers: Option<Vec<i32>> = values.iter().map(|value| match value {
            Value::Whole(number) => i32::try_from(*number).ok(),
            _ => None,
        }).collect();
        let mut shelf = Self::default();
        for entry in numbers?.chunks(4) {
            let [x, y, index, flips] = *entry else {
                return None;
            };
            // Places are not to be negated before it is known that they can be.
            let near = |at: i32| (-MAX_SHELF..=MAX_SHELF).contains(&at);
            if !near(x) || !near(y) {
                continue;
            }
            let [low, high] = u16::try_from(index).ok()?.to_le_bytes();
            let tile = Tile::from_pixel([low, high, u8::try_from(flips).ok()?, 255]);
            if tile.index != 0 {
                shelf.set((x, y), tile);
            }
        }
        Some(shelf)
    }
}

impl Tileset {
    pub fn shelf(&self) -> &Shelf {
        &self.shelf
    }

    fn is_square(&self) -> bool {
        self.tile_width == self.tile_height
    }

    /// Takes the shelf out of them again. What is not one stays.
    pub(crate) fn find_shelf(&mut self) {
        let found = self.user_data.extensions.get(OWNER).iter().find(|(name, _)| name == PROPERTY);
        if let Some(shelf) = found.and_then(|(_, value)| Shelf::from_value(value)) {
            self.shelf = shelf;
            self.shelf.settle(self.tiles.len(), self.is_square());
            self.user_data.extensions = with_property(&self.user_data.extensions, None);
        }
    }
}

/// The same with another shelf, or none.
fn with_property(data: &ExtensionData, value: Option<Value>) -> ExtensionData {
    let mut own: Properties = data.get(OWNER).to_vec();
    own.retain(|(name, _)| name != PROPERTY);
    own.extend(value.map(|value| (PROPERTY.to_owned(), value)));
    data.with(OWNER, own)
}

impl Sprite {
    /// Whether any tileset has something on its shelf.
    pub(crate) fn has_shelves(&self) -> bool {
        self.tilesets.iter().any(|set| !set.shelf.is_empty())
    }

    /// For files, which have the shelves among the properties of the tilesets.
    pub(crate) fn with_shelves_as_data(&self) -> Self {
        let mut sprite = self.clone();
        for set in sprite.tilesets.iter_mut().filter(|set| !set.shelf.is_empty()) {
            set.user_data.extensions = with_property(&set.user_data.extensions, Some(set.shelf.to_value()));
        }
        sprite
    }
}

impl Document {
    /// Lays the tiles out in another way.
    pub fn set_shelf(&mut self, tileset: usize, mut shelf: Shelf) {
        let set = &self.sprite().tilesets[tileset];
        shelf.settle(set.tiles.len(), set.is_square());
        if shelf != set.shelf {
            self.named(t!("undo.arrange_shelf")).edit(None, |state| state.sprite.tilesets[tileset].shelf = shelf);
        }
    }

    /// The cells of the active tilemap that an area has any part of.
    pub(crate) fn cells_in(&self, area: &Selection) -> Vec<(i32, i32)> {
        let Some(set) = self.active_tileset().map(|tileset| &self.sprite().tilesets[tileset]) else {
            return Vec::new();
        };
        let (width, height) = (set.tile_width as i32, set.tile_height as i32);
        let cells: BTreeSet<_> = area.pixels().map(|(x, y)| (y.div_euclid(height), x.div_euclid(width))).collect();
        cells.into_iter().map(|(y, x)| (x, y)).collect()
    }

    /// The tiles in an area of the active tilemap, to draw with them.
    pub fn take_stamp(&self, area: &Selection) -> Option<BrushImage> {
        let cel = self.active_cel();
        let tiles = self.cells_in(area).into_iter().filter_map(|(x, y)| Some(((x, y), Tile::from_pixel(cel.get(x, y)?))));
        BrushImage::of_tiles(tiles)
    }

    /// Tiles as something to paste, on a tilemap or anywhere else.
    pub fn copy_stamp(&self, tileset: usize, stamp: &BrushImage) -> Option<Clip> {
        let sprite = self.sprite();
        let set = &sprite.tilesets[tileset];
        let size = (set.tile_width as i32, set.tile_height as i32);
        let (width, height) = stamp.size();
        let bounds = Bounds { x: 0, y: 0, width: width * size.0, height: height * size.1 };
        let pixels = Image::from_fn(bounds, |x, y| {
            let cell = stamp.colors().get(x / size.0, y / size.1).unwrap_or(TRANSPARENT);
            set.pixel(Tile::from_pixel(cell), (x % size.0) as u32, (y % size.1) as u32)
        });
        Clip::of_tiles(sprite, tileset, pixels, stamp)
    }
}

impl BrushImage {
    /// For placing tiles. Empty ones belong to it if there are others around them,
    /// but leave what is there.
    pub fn of_tiles(tiles: impl IntoIterator<Item = ((i32, i32), Tile)>) -> Option<Self> {
        let tiles: BTreeMap<(i32, i32), Tile> = tiles.into_iter().filter(|(_, tile)| tile.index != 0).collect();
        let mut ends: Option<Bounds> = None;
        for (x, y) in tiles.keys().copied() {
            let end = ends.unwrap_or(Bounds { x, y, width: 1, height: 1 });
            let low = (end.x.min(x), end.y.min(y));
            ends = Some(Bounds::around(low, ((end.x + end.width - 1).max(x), (end.y + end.height - 1).max(y))));
        }
        let bounds = ends?;
        let cells = Image::from_fn(bounds, |x, y| tiles.get(&(x, y)).map_or(TRANSPARENT, |tile| tile.to_pixel()));
        let shape = Selection::from_fn(Bounds { x: 0, y: 0, ..bounds }, |x, y| tiles.contains_key(&(x + bounds.x, y + bounds.y)))?;
        Some(Self::with_tiles(cells, shape, (bounds.x, bounds.y)))
    }

    /// The tiles it has, if it is for placing some.
    pub fn tiles(&self) -> impl Iterator<Item = ((i32, i32), Tile)> {
        let cells = self.shape().pixels().filter(|_| self.is_of_tiles());
        cells.filter_map(|(x, y)| Some(((x, y), Tile::from_pixel(self.colors().get(x, y)?))))
    }

    /// The same with other tiles. `None` if none is left.
    pub fn with_other_tiles(&self, new: impl Fn(Tile) -> Tile) -> Option<Self> {
        let (x, y) = self.source();
        Self::of_tiles(self.tiles().map(|(at, tile)| ((at.0 + x, at.1 + y), new(tile))))
    }

    /// Every tile in its place with its rows and columns swapped, and the places too.
    pub fn with_swapped_axes(&self) -> Self {
        // That is the same as flipping it after a quarter turn.
        self.transformed(Transform::Clockwise).transformed(Transform::FlipX)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Ink, Pattern, ImageBrush, Symmetry, TilesetMode, decode_aseprite, encode_aseprite};

    fn tile(index: u16) -> Tile {
        Tile { index, ..Tile::EMPTY }
    }

    /// A tilemap of 8×8 cells, with four tiles in its first row.
    fn sample() -> Document {
        let mut doc = Document::new(16, 16);
        doc.add_tilemap(None, 2, 2);
        for x in 0..4 {
            doc.stamp(2 * x, 0, 1, [50 * x as u8, 9, 9, 255]);
        }
        doc.commit();
        doc.set_tile_mode(true);
        doc
    }

    fn cells(doc: &Document, y: i32) -> Vec<u16> {
        (0..8).map(|x| Tile::from_pixel(doc.active_cel().get(x, y).unwrap()).index).collect()
    }

    fn brush(image: BrushImage, own_colors: bool, pattern: Pattern) -> Option<ImageBrush> {
        Some(ImageBrush { image: Arc::new(image), pattern, own_colors })
    }

    fn block() -> BrushImage {
        BrushImage::of_tiles([((5, 5), tile(1)), ((6, 5), tile(2)), ((5, 6), tile(3))]).unwrap()
    }

    fn shelved(doc: &Document) -> Vec<((i32, i32), u16)> {
        doc.sprite().tilesets()[0].shelf().iter().map(|(at, tile)| (at, tile.index)).collect()
    }

    #[test]
    fn several_tiles_are_placed_at_once() {
        let mut doc = sample();
        doc.set_image_brush(brush(block(), true, Pattern::Plain));
        // The middle of it is at the pointer. Its empty corner leaves what is there.
        doc.stamp(1, 1, 1, tile(4).to_pixel());
        doc.commit();
        assert_eq!((cells(&doc, 0), cells(&doc, 1)), (vec![1, 2, 3, 4, 0, 0, 0, 0], vec![3, 0, 0, 0, 0, 0, 0, 0]));
        doc.stamp(5, 5, 1, tile(4).to_pixel());
        doc.commit();
        assert_eq!((&cells(&doc, 4)[3..7], &cells(&doc, 5)[3..7]), (&[0, 1, 2, 0][..], &[0, 3, 0, 0][..]));
        // The other button takes the same cells away.
        doc.set_image_brush(brush(block(), false, Pattern::Plain));
        doc.stamp(5, 5, 1, TRANSPARENT);
        doc.commit();
        assert_eq!((cells(&doc, 4), cells(&doc, 5)), (vec![0; 8], vec![0; 8]));
        // It is not for pixels.
        doc.set_tile_mode(false);
        assert!(doc.picture().is_none());
    }

    #[test]
    fn strokes_repeat_a_stamp_without_seams() {
        let mut doc = sample();
        let pair = BrushImage::of_tiles([((0, 0), tile(1)), ((1, 0), tile(2))]).unwrap();
        doc.set_image_brush(brush(pair, true, Pattern::FromStart));
        doc.line((1, 4), (6, 4), 1, TRANSPARENT);
        doc.commit();
        assert_eq!(cells(&doc, 4), [1, 2, 1, 2, 1, 2, 1, 0]);
        doc.undo();
        assert_eq!(cells(&doc, 4), [0; 8]);
    }

    #[test]
    fn mirror_images_of_a_stamp_are_flipped() {
        let mut doc = sample();
        doc.set_ink(Ink::Copy);
        doc.set_symmetry(Symmetry { left_right: true, ..Symmetry::default() });
        doc.set_image_brush(brush(block(), true, Pattern::Plain));
        doc.stamp(1, 5, 1, TRANSPARENT);
        doc.commit();
        assert_eq!((cells(&doc, 4), cells(&doc, 5)), (vec![1, 2, 0, 0, 0, 0, 2, 1], vec![3, 0, 0, 0, 0, 0, 0, 3]));
        let last = Tile::from_pixel(doc.active_cel().get(7, 4).unwrap());
        assert_eq!(last, Tile { flip_x: true, ..tile(1) });
    }

    #[test]
    fn stamps_from_the_canvas_turn_with_their_tiles() {
        let doc = sample();
        let area = Selection::rect(Bounds { x: 2, y: 0, width: 4, height: 4 }).unwrap();
        let stamp = doc.take_stamp(&area).unwrap();
        // Only as large as what is there.
        assert_eq!((stamp.size(), stamp.source()), ((2, 1), (1, 0)));
        assert_eq!(stamp.tiles().map(|(at, tile)| (at, tile.index)).collect::<Vec<_>>(), [((0, 0), 2), ((1, 0), 3)]);
        let flipped = stamp.transformed(Transform::FlipX);
        let first = flipped.tiles().next().unwrap();
        assert_eq!(first, ((0, 0), Tile { flip_x: true, ..tile(3) }));
        let swapped = stamp.with_swapped_axes();
        assert_eq!(swapped.size(), (1, 2));
        assert_eq!(swapped.tiles().next().unwrap(), ((0, 0), Tile { swap_axes: true, ..tile(2) }));
        assert_eq!(swapped.with_swapped_axes(), stamp);
        let empty = Selection::rect(Bounds { x: 0, y: 8, width: 4, height: 4 }).unwrap();
        assert!(doc.take_stamp(&empty).is_none());
    }

    #[test]
    fn a_copied_stamp_is_pasted_as_tiles() {
        let mut doc = sample();
        let clip = doc.copy_stamp(0, &block()).unwrap();
        assert_eq!((clip.image().width(), clip.image().height()), (4, 4));
        assert_eq!(clip.stamp_for(doc.sprite(), 0), Some(BrushImage::of_tiles(block().tiles()).unwrap()));
        doc.paste(&clip, Bounds { x: 0, y: 8, width: 4, height: 4 });
        assert!(doc.places_tiles());
        assert_eq!((&cells(&doc, 4)[..3], &cells(&doc, 5)[..3]), (&[1, 2, 0][..], &[3, 0, 0][..]));
        // Tiles that look different are no longer the ones that were copied, so only the
        // others are found, by what they look like.
        doc.set_tile_image(0, 1, &Image::new(2, 2));
        let left = clip.stamp_for(doc.sprite(), 0).unwrap();
        assert_eq!(left.tiles().map(|(_, tile)| tile.index).collect::<Vec<_>>(), [2, 3]);
        for index in [2, 3] {
            doc.set_tile_image(0, index, &Image::new(2, 2));
        }
        assert!(clip.stamp_for(doc.sprite(), 0).is_none());
    }

    #[test]
    fn the_shelf_follows_its_tiles_and_is_saved() {
        let mut doc = sample();
        let mut shelf = Shelf::default();
        shelf.put(&block(), (-3, 2));
        shelf.set((4, 4), Tile { flip_x: true, swap_axes: true, ..tile(4) });
        // Too far away, and a tile that there is not.
        shelf.set((MAX_SHELF + 1, 0), tile(1));
        shelf.set((9, 9), tile(77));
        doc.set_shelf(0, shelf);
        let all = [((-3, 2), 1), ((-2, 2), 2), ((-3, 3), 3), ((4, 4), 4)];
        assert_eq!(shelved(&doc), all);
        let saved = |doc: &Document| {
            let loaded = decode_aseprite(&encode_aseprite(doc.sprite())).unwrap();
            assert!(loaded.unsupported.is_empty());
            assert_eq!(&loaded.sprite, doc.sprite());
        };
        saved(&doc);
        assert!(doc.is_modified());

        doc.move_tiles(0, &[4], 1);
        assert_eq!(shelved(&doc), [((-3, 2), 2), ((-2, 2), 3), ((-3, 3), 4), ((4, 4), 1)]);
        doc.undo();
        doc.remove_tiles(0, &[2]);
        assert_eq!(shelved(&doc), [((-3, 2), 1), ((-3, 3), 2), ((4, 4), 3)]);
        saved(&doc);
        doc.undo();
        assert_eq!(shelved(&doc), all);
        doc.undo();
        assert_eq!(shelved(&doc), []);
    }

    #[test]
    fn automatic_tiles_stay_while_the_shelf_has_them() {
        let mut doc = sample();
        let mut shelf = Shelf::default();
        shelf.set((0, 0), tile(1));
        doc.set_shelf(0, shelf);
        doc.set_tileset_mode(TilesetMode::Automatic);
        doc.set_tile_mode(false);
        let picture = doc.sprite().tilesets()[0].tiles()[1].clone();
        // The first two are only in one place each, but one is on the shelf too.
        doc.stamp(0, 0, 1, [1, 2, 3, 255]);
        doc.commit();
        doc.stamp(2, 0, 1, TRANSPARENT);
        doc.commit();
        let set = &doc.sprite().tilesets()[0];
        assert_eq!((set.tiles().len(), &set.tiles()[1]), (5, &picture));
        assert_eq!(shelved(&doc), [((0, 0), 1)]);
    }

    #[test]
    fn turning_the_sprite_turns_tiles_on_the_shelf_that_are_not_square() {
        let mut doc = Document::new(8, 4);
        doc.add_tilemap(None, 4, 2);
        doc.stamp(0, 0, 1, [9, 9, 9, 255]);
        doc.commit();
        let mut shelf = Shelf::default();
        shelf.set((0, 0), Tile { flip_x: true, swap_axes: true, ..tile(1) });
        doc.set_shelf(0, shelf);
        // That would leave holes.
        assert_eq!(doc.sprite().tilesets()[0].shelf().get(0, 0), Some(Tile { flip_x: true, ..tile(1) }));
        doc.transform_sprite(Transform::Clockwise).unwrap();
        assert_eq!(doc.sprite().tilesets()[0].shelf().get(0, 0), Some(Tile { flip_y: true, ..tile(1) }));
    }

    #[test]
    fn damaged_shelves_do_no_harm() {
        let whole = |numbers: &[i128]| Value::List(numbers.iter().map(|number| Value::Whole(*number)).collect());
        for bad in [Value::Bool(true), whole(&[1, 2, 3]), whole(&[0, 0, 1 << 20, 0]), whole(&[0, 0, 1, 999]), whole(&[i128::MAX, 0, 1, 0])] {
            assert_eq!(Shelf::from_value(&bad), None, "{bad:?}");
        }
        let far = Shelf::from_value(&whole(&[i32::MIN.into(), 0, 1, 0, 2, 0, 1, 0, 3, 0, 0, 0])).unwrap();
        assert_eq!(far.iter().collect::<Vec<_>>(), [((2, 0), tile(1))]);
    }
}
