//! Changing several tiles of a tileset at once. The first one is empty and
//! always stays where it is.

use std::sync::Arc;

use crate::{
    Bounds, Clip, Document, Image, MAX_TILES, Rearranged, Region, Sprite, TRANSPARENT, UserData,
};

/// Most tiles next to each other in the picture of copied ones.
const COLUMNS: usize = 32;

/// A tile, and its index if it was there before.
type Entry = (Arc<Image>, Option<usize>);

/// What a picture of copied tiles consists of. They are next to each other, in
/// rows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CopiedTiles {
    size: (u32, u32),
    /// The color, text and properties of each.
    notes: Vec<UserData>,
}

impl Sprite {
    fn tile_entries(&self, tileset: usize) -> Vec<Entry> {
        let tiles = self.tilesets[tileset].tiles.iter().enumerate();
        tiles.map(|(index, tile)| (Arc::clone(tile), Some(index))).collect()
    }

    /// Uses other tiles, given with the index they had before. Cells follow
    /// theirs, or become empty if it is gone.
    fn rebuild_tileset(&mut self, tileset: usize, entries: Vec<Entry>) -> Rearranged {
        let mut places = vec![None; self.tilesets[tileset].tiles.len()];
        for (new, (_, before)) in entries.iter().enumerate() {
            if let Some(before) = before {
                places[*before] = Some(new);
            }
        }
        let added = (0..entries.len()).filter(|new| entries[*new].1.is_none()).collect();
        self.tilesets[tileset].tiles = entries.into_iter().map(|(tile, _)| tile).collect();
        self.tilesets[tileset].move_tile_user_data(|tile| places[tile]);
        self.map_tiles(tileset, |tile| places[tile].unwrap_or(0));
        Rearranged { places, added }
    }

    /// Cuts something copied into tiles, from left to right and top to bottom.
    /// Unless those are what was `copied`, empty ones are left out.
    fn tiles_of(&self, tileset: usize, clip: &Clip, copied: Option<&CopiedTiles>) -> Vec<(Arc<Image>, UserData)> {
        let set = &self.tilesets[tileset];
        let (width, height) = (set.tile_width, set.tile_height);
        let pixels = clip.pixels_for(self, None);
        let grid = set.grid_size(pixels.width(), pixels.height());
        let cells = (0..grid.1).flat_map(|row| (0..grid.0).map(move |column| (column, row)));
        let tiles = cells.map(|(column, row)| {
            let bounds = Region { x: column * width, y: row * height, width, height };
            Arc::new(Image::from_fn(Bounds::from(bounds), |x, y| {
                pixels.get(x, y).filter(|pixel| pixel[3] != 0).unwrap_or(TRANSPARENT)
            }))
        });
        match copied.filter(|copied| copied.size == (width, height)) {
            Some(copied) => tiles.zip(copied.notes.iter().cloned()).collect(),
            None => tiles.filter(|tile| !tile.is_blank()).map(|tile| (tile, UserData::default())).collect(),
        }
    }
}

impl Document {
    /// `notes` are the color, text and properties of the new tiles.
    fn rearrange_tiles(&mut self, name: &'static str, tileset: usize, entries: Vec<Entry>, notes: Vec<UserData>) -> Rearranged {
        let same = entries.len() == self.sprite().tilesets()[tileset].tiles().len()
            && entries.iter().enumerate().all(|(index, (_, before))| *before == Some(index));
        if same {
            return Rearranged { places: (0..entries.len()).map(Some).collect(), added: Vec::new() };
        }
        let mut rearranged = Rearranged::default();
        self.named(name).edit(None, |state| {
            rearranged = state.sprite.rebuild_tileset(tileset, entries);
            for (index, data) in std::iter::zip(&rearranged.added, notes) {
                state.sprite.tilesets[tileset].set_tile_user_data(*index, data);
            }
        });
        rearranged
    }

    /// Adds an empty tile before the one at an index, or at the end. Cells go on
    /// showing the same tiles. Does nothing if there are as many as there can be.
    pub fn add_empty_tile(&mut self, tileset: usize, before: usize) {
        let mut entries = self.sprite().tile_entries(tileset);
        if entries.len() < MAX_TILES {
            let empty = Arc::clone(&entries[0].0);
            entries.insert(before.clamp(1, entries.len()), (empty, None));
            self.rearrange_tiles(t!("core.arranging.new_tile"), tileset, entries, Vec::new());
        }
    }

    /// Removes tiles. Cells that used them become empty.
    pub fn remove_tiles(&mut self, tileset: usize, which: &[usize]) -> Rearranged {
        let mut entries = self.sprite().tile_entries(tileset);
        let mut gone = vec![false; entries.len()];
        which.iter().filter(|index| **index < entries.len()).for_each(|index| gone[*index] = true);
        entries.retain(|(_, index)| index.is_none_or(|index| index == 0 || !gone[index]));
        self.rearrange_tiles(t!("core.arranging.delete_tiles"), tileset, entries, Vec::new())
    }

    /// The tiles that are anywhere on the layers with a tileset, on any frame, by
    /// index. The empty one does not count.
    pub fn used_tiles(&self, tileset: usize) -> Vec<usize> {
        let uses = self.sprite().tile_uses(tileset);
        (1..uses.len()).filter(|index| uses[*index] > 0).collect()
    }

    /// Moves tiles next to each other, to before the one at an index. The artwork
    /// looks the same.
    pub fn move_tiles(&mut self, tileset: usize, which: &[usize], before: usize) -> Rearranged {
        let mut start = self.sprite().tile_entries(tileset);
        let mut is_moved = vec![false; start.len()];
        which.iter().filter(|index| (1..start.len()).contains(index)).for_each(|index| is_moved[*index] = true);
        let is_moved = |(_, index): &Entry| index.is_some_and(|index| is_moved[index]);
        let end = start.split_off(before.clamp(1, start.len()));
        let (moved, mut entries): (Vec<_>, Vec<_>) = start.into_iter().partition(is_moved);
        let (more, end): (Vec<_>, Vec<_>) = end.into_iter().partition(is_moved);
        entries.extend(moved.into_iter().chain(more).chain(end));
        self.rearrange_tiles(t!("core.arranging.move_tiles"), tileset, entries, Vec::new())
    }

    /// Tiles as something to paste, into a tileset or anywhere else.
    pub fn copy_tiles(&self, tileset: usize, which: &[usize]) -> Option<(Clip, CopiedTiles)> {
        let sprite = self.sprite();
        let set = &sprite.tilesets()[tileset];
        let which: Vec<usize> = which.iter().copied().filter(|index| *index < set.tiles().len()).collect();
        let (count, columns) = (which.len(), which.len().min(COLUMNS));
        if count == 0 {
            return None;
        }
        let (width, height) = (set.tile_width(), set.tile_height());
        let bounds = Region {
            x: 0,
            y: 0,
            width: columns as u32 * width,
            height: count.div_ceil(columns) as u32 * height,
        };
        let pixels = Image::from_fn(Bounds::from(bounds), |x, y| {
            let (x, y) = (x as u32, y as u32);
            let place = (y / height) as usize * columns + (x / width) as usize;
            let tile = which.get(place).map(|index| &set.tiles()[*index]);
            tile.and_then(|tile| tile.get((x % width) as i32, (y % height) as i32)).unwrap_or(TRANSPARENT)
        });
        let notes = which.iter().map(|index| set.tile_user_data(*index).clone()).collect();
        Some((Clip::from_pixels(sprite, pixels), CopiedTiles { size: (width, height), notes }))
    }

    /// Adds as many tiles as there is room for, before the one at an index.
    /// Also returns how many there were. Unless it is what was `copied`, with tiles
    /// as large as those of the tileset, the picture is cut into tiles.
    pub fn paste_tiles(
        &mut self,
        tileset: usize,
        clip: &Clip,
        copied: Option<&CopiedTiles>,
        before: usize,
    ) -> (Rearranged, usize) {
        let tiles = self.sprite().tiles_of(tileset, clip, copied);
        let wanted = tiles.len();
        let mut entries = self.sprite().tile_entries(tileset);
        let room = MAX_TILES - entries.len().min(MAX_TILES);
        let end = entries.split_off(before.clamp(1, entries.len()));
        let (tiles, notes): (Vec<_>, Vec<_>) = tiles.into_iter().take(room).unzip();
        entries.extend(tiles.into_iter().map(|tile| (tile, None)));
        entries.extend(end);
        (self.rearrange_tiles(t!("core.arranging.paste_tiles"), tileset, entries, notes), wanted)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{CelRange, Color, Tile, decode_aseprite, encode_aseprite};

    const COLORS: [Color; 4] = [[255, 0, 0, 255], [0, 255, 0, 255], [0, 0, 255, 255], [9, 9, 9, 100]];

    /// Two layers with the same four tiles, on three frames of which two are
    /// linked. Some are flipped.
    pub(super) fn sample() -> Document {
        let mut doc = Document::new(8, 4);
        doc.add_tilemap(None, 2, 2);
        for (x, color) in COLORS.into_iter().enumerate() {
            doc.stamp(2 * x as i32, 0, 1, color);
        }
        doc.add_frame(true);
        doc.add_frame(true);
        doc.link_cels(&CelRange::between((1, 0), (1, 1)));
        doc.add_tilemap(Some(0), 0, 0);
        doc.set_tile_mode(true);
        for x in 0..4 {
            let tile = Tile { index: 4 - x as u16, flip_x: x == 1, flip_y: x > 1, swap_axes: x == 3 };
            doc.stamp(x, 1, 1, tile.to_pixel());
        }
        doc.set_tile_mode(false);
        doc.commit();
        assert_eq!(doc.sprite().tilesets()[0].tiles().len(), 5);
        doc
    }

    pub(super) fn pictures(doc: &Document) -> Vec<Image> {
        (0..doc.sprite().frames().len()).map(|frame| doc.sprite().flatten(frame)).collect()
    }

    fn first_pixels(doc: &Document) -> Vec<Color> {
        let tiles = doc.sprite().tilesets()[0].tiles();
        tiles.iter().map(|tile| doc.sprite().resolve(tile.pixels()[0])).collect()
    }

    #[test]
    fn empty_tiles_can_be_added_anywhere() {
        let mut doc = sample();
        let (look, count) = (doc.sprite().flatten(0), doc.sprite().tilesets()[0].tiles().len());
        doc.add_empty_tile(0, 2);
        doc.add_empty_tile(0, 100);
        doc.add_empty_tile(0, 0);
        let tiles = doc.sprite().tilesets()[0].tiles();
        let blank: Vec<usize> = (0..tiles.len()).filter(|index| tiles[*index].is_blank()).collect();
        assert_eq!(blank, [0, 1, 3, count + 2]);
        assert_eq!(doc.sprite().flatten(0), look);
        doc.undo();
        assert_eq!(doc.sprite().tilesets()[0].tiles().len(), count + 2);
    }

    #[test]
    fn removed_tiles_leave_the_others_in_place() {
        let mut doc = sample();
        let (before, shown) = (doc.sprite().clone(), pictures(&doc));
        let moved = doc.remove_tiles(0, &[2, 3, 0, 99]);
        assert_eq!(moved.places, [Some(0), Some(1), None, None, Some(2)]);
        for (new, old) in pictures(&doc).iter().zip(&shown) {
            for (new, old) in new.pixels().iter().zip(old.pixels()) {
                let gone = COLORS[1..3].contains(old);
                assert_eq!(*new, if gone { TRANSPARENT } else { *old });
            }
        }
        assert!(doc.sprite().layers()[1].are_linked(0, 1));
        let loaded = decode_aseprite(&encode_aseprite(doc.sprite())).unwrap();
        assert_eq!(&loaded.sprite, doc.sprite());
        doc.undo();
        assert_eq!(doc.sprite(), &before);
        // The empty one always stays.
        doc.remove_tiles(0, &[0]);
        assert_eq!(doc.sprite(), &before);
    }

    #[test]
    fn moved_tiles_look_the_same_on_the_canvas() {
        let mut doc = sample();
        let (before, shown, first) = (doc.sprite().clone(), pictures(&doc), first_pixels(&doc));
        for (which, to, order) in [
            (&[4, 2][..], 0, [0, 2, 4, 1, 3]),
            (&[1, 3], 5, [0, 2, 4, 1, 3]),
            (&[1, 4], 3, [0, 2, 1, 4, 3]),
            (&[0, 3], 1, [0, 3, 1, 2, 4]),
        ] {
            let moved = doc.move_tiles(0, which, to);
            assert_eq!(first_pixels(&doc), order.map(|index: usize| first[index]));
            assert!(order.iter().enumerate().all(|(new, old)| moved.places[*old] == Some(new)));
            assert_eq!(pictures(&doc), shown);
            // Flipped as they were.
            let tile = doc.sprite().tile_at(2, 2, 6, 2).unwrap();
            assert_eq!((moved.places[1], tile.flip_x, tile.flip_y, tile.swap_axes), (Some(tile.index.into()), false, true, true));
            assert!(doc.sprite().layers()[1].are_linked(0, 1));
            let loaded = decode_aseprite(&encode_aseprite(doc.sprite())).unwrap();
            assert_eq!(&loaded.sprite, doc.sprite());
            doc.undo();
            assert_eq!(doc.sprite(), &before);
        }
        // Nothing to undo if they are there already.
        doc.move_tiles(0, &[2, 3], 3);
        doc.undo();
        assert_ne!(doc.sprite(), &before);
    }

    #[test]
    fn tiles_of_every_layer_and_frame_are_used() {
        let mut doc = sample();
        doc.set_tile_mode(true);
        assert_eq!(doc.used_tiles(0), [1, 2, 3, 4]);
        // The first layer still has them all.
        doc.select_layer(1);
        doc.clear();
        assert_eq!(doc.used_tiles(0), [1, 2, 3, 4]);
        doc.select_layer(2);
        doc.remove_layer();
        for frame in [0, 1] {
            doc.select_frame(frame);
            assert_eq!(doc.used_tiles(0), [1, 2, 3, 4]);
            doc.clear();
        }
        assert_eq!(doc.used_tiles(0), []);
        doc.stamp(2, 0, 1, Tile { index: 3, flip_y: true, ..Tile::EMPTY }.to_pixel());
        assert_eq!(doc.used_tiles(0), [3]);
    }

    #[test]
    fn pasted_tiles_push_the_others_on() {
        for indexed in [false, true] {
            let mut doc = sample();
            if indexed {
                doc.convert_to_indexed();
            }
            let (before, shown) = (doc.sprite().clone(), pictures(&doc));
            let (clip, copied) = doc.copy_tiles(0, &[2, 4]).unwrap();
            assert_eq!((clip.image().width(), clip.image().height()), (4, 2));
            let (moved, wanted) = doc.paste_tiles(0, &clip, Some(&copied), 0);
            assert_eq!((moved.added, wanted), (vec![1, 2], 2));
            assert_eq!(pictures(&doc), shown);
            let first = first_pixels(&doc);
            assert_eq!([first[1], first[2], first[3]], [first[4], first[6], first[3]]);
            doc.undo();
            assert_eq!(doc.sprite(), &before);
        }
    }

    #[test]
    fn tiles_go_to_other_sprites_and_sizes() {
        let doc = sample();
        let (clip, copied) = doc.copy_tiles(0, &[0, 1, 2, 3]).unwrap();
        let mut other = Document::new(8, 8);
        other.add_tilemap(None, 2, 2);
        other.add_palette_color(COLORS[1]);
        other.convert_to_indexed();
        // Even an empty one.
        assert_eq!(other.paste_tiles(0, &clip, Some(&copied), 9).0.added, [1, 2, 3, 4]);
        assert_eq!(first_pixels(&other)[3], COLORS[1]);

        // As a picture, it is cut into tiles of the size there.
        let mut other = Document::new(8, 8);
        other.add_tilemap(None, 3, 3);
        let (moved, wanted) = other.paste_tiles(0, &clip, Some(&copied), 1);
        assert_eq!((moved.added, wanted), (vec![1, 2, 3], 3));
        assert_eq!(other.sprite().tilesets()[0].tiles()[2].get(1, 0), Some(COLORS[1]));
        assert!(doc.copy_tiles(0, &[9]).is_none());
    }
}
