//! Exporting only a part of the canvas.

use std::sync::Arc;

use crate::{Bounds, Grid, Image, Region, SliceKey, Sprite, TRANSPARENT};

/// Which part of the canvas gets exported.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ExportArea {
    #[default]
    Canvas,
    /// This has to lie within the canvas.
    Region(Region),
    /// Wherever a slice is on each frame, as far as that is on the canvas.
    Slice(usize),
}

impl Sprite {
    /// The part of some bounds that is on the canvas, if there is any.
    pub fn region_within(&self, bounds: Bounds) -> Option<Region> {
        let within = |start: i32, length: i32, limit: u32| {
            let end = start.saturating_add(length).clamp(0, limit as i32);
            let start = start.clamp(0, limit as i32);
            (end > start).then_some((start as u32, (end - start) as u32))
        };
        let (x, width) = within(bounds.x, bounds.width, self.width)?;
        let (y, height) = within(bounds.y, bounds.height, self.height)?;
        Some(Region { x, y, width, height })
    }

    /// A sprite with only what is in an area, ready for any kind of export. Its
    /// frames and layers have the same places, but there are no tilemaps. If a
    /// slice has several sizes, it gets the largest, and what is smaller starts
    /// at the upper left. `None` if there is nothing on any frame.
    pub fn area_alone(&self, area: ExportArea) -> Option<Self> {
        let frames = 0..self.frames.len();
        let regions: Vec<Option<Region>> = match area {
            ExportArea::Canvas => return Some(self.clone()),
            ExportArea::Region(region) => vec![Some(region); frames.len()],
            ExportArea::Slice(slice) => {
                let slice = self.slices.get(slice)?;
                frames.clone().map(|frame| self.region_within(slice.key(frame)?.bounds)).collect()
            }
        };
        let side = |side: fn(&Region) -> u32| regions.iter().flatten().map(side).max();
        let (width, height) = (side(|region| region.width)?, side(|region| region.height)?);
        let whole = Bounds { x: 0, y: 0, width: width as i32, height: height as i32 };
        let blank = Arc::new(Image::new(width, height));

        let mut sprite = self.without_tilemaps();
        (sprite.width, sprite.height) = (width, height);
        let moves = regions.iter().any(|region| *region != regions[0]);
        for layer in sprite.layers.iter_mut().filter(|layer| !layer.is_group() && !layer.is_reference()) {
            if moves {
                // Links would show the same everywhere.
                frames.clone().for_each(|frame| layer.cels.unlink(frame));
            }
            for frame in layer.cels.firsts() {
                let cel = Arc::clone(&layer.cels[frame]);
                layer.cels[frame] = match regions[frame] {
                    Some(region) if cel.has_inside() => Arc::new(Image::from_fn(whole, |x, y| {
                        let is_in = (x as u32) < region.width && (y as u32) < region.height;
                        let pixel = cel.get(x + region.x as i32, y + region.y as i32);
                        pixel.filter(|_| is_in).unwrap_or(TRANSPARENT)
                    })),
                    _ => Arc::clone(&blank),
                };
            }
        }

        // Slices move along, and those that are somewhere else are not needed.
        for slice in &mut sprite.slices {
            let mut keys: Vec<SliceKey> = Vec::new();
            for frame in frames.clone() {
                let Some(mut key) = slice.key(frame).copied() else {
                    continue;
                };
                key.frame = frame;
                match regions[frame] {
                    Some(region) => {
                        key.bounds.x -= region.x as i32;
                        key.bounds.y -= region.y as i32;
                    }
                    None => key.bounds = Bounds::default(),
                }
                let before = keys.last().map(|last| SliceKey { frame, ..*last });
                if before != Some(key) {
                    keys.push(key);
                }
            }
            slice.keys = keys;
        }
        sprite.slices.retain(|slice| slice.keys.iter().any(|key| !key.bounds.intersection(whole).is_empty()));
        // Trimming by the grid still finds the same cells.
        if let Some(first) = regions[0] {
            let Grid { x, y, .. } = sprite.grid;
            sprite.grid = Grid { x: x - first.x as i32, y: y - first.y as i32, ..sprite.grid }.checked();
        }
        Some(sprite)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Document, SheetOptions, SheetTrim};

    const RED: [u8; 4] = [255, 0, 0, 255];

    fn at(x: i32, y: i32, width: i32, height: i32) -> Bounds {
        Bounds { x, y, width, height }
    }

    /// Two frames with different pictures, and a tilemap below.
    fn sample() -> Document {
        let mut doc = Document::new(12, 9);
        doc.add_tilemap(None, 4, 4);
        doc.stamp(6, 5, 3, [0, 0, 255, 255]);
        doc.commit();
        doc.add_layer();
        for frame in 0..2 {
            if frame > 0 {
                doc.add_frame(false);
            }
            doc.line((0, 0), (11, 8 - frame * 5), 1, RED);
            doc.commit();
        }
        doc
    }

    #[test]
    fn a_region_looks_the_same_on_its_own() {
        let doc = sample();
        let sprite = doc.sprite();
        let region = Region { x: 3, y: 2, width: 6, height: 5 };
        let part = sprite.area_alone(ExportArea::Region(region)).unwrap();
        assert_eq!((part.width(), part.height(), part.layers().len()), (6, 5, sprite.layers().len()));
        for frame in 0..2 {
            assert_eq!(part.flatten(frame), sprite.flatten_region(frame, region));
        }
        assert_eq!(&sprite.area_alone(ExportArea::Canvas).unwrap(), sprite);
        // The numbers in sheets are about the part, too.
        let options = SheetOptions { trim: SheetTrim::Frames, layer: Some(2), ..SheetOptions::default() };
        let sheet = part.sheet(&options).unwrap();
        assert!(sheet.frames.iter().all(|frame| frame.source.x + frame.source.width <= 6));
    }

    #[test]
    fn slices_can_move_and_change_their_size() {
        let mut sprite = sample().sprite().clone();
        let key = |frame, bounds| SliceKey { frame, bounds, center: None, pivot: Some((1, 1)) };
        let slice = |name: &str, keys: Vec<SliceKey>| crate::Slice {
            name: name.into(),
            color: RED,
            text: String::new(),
            properties: Default::default(),
            extensions: Default::default(),
            key: Default::default(),
            keys,
        };
        sprite.slices = vec![
            slice("moving", vec![key(0, at(1, 1, 4, 2)), key(1, at(9, 1, 9, 5))]),
            slice("inside", vec![key(0, at(2, 1, 1, 1))]),
            slice("elsewhere", vec![key(0, at(0, 8, 1, 1))]),
            slice("late", vec![key(1, at(2, 2, 3, 3))]),
            slice("outside", vec![key(0, at(-9, 0, 3, 3))]),
        ];
        let part = sprite.area_alone(ExportArea::Slice(0)).unwrap();
        // Only what is on the canvas counts.
        assert_eq!((part.width(), part.height()), (4, 5));
        let first = sprite.flatten_region(0, Region { x: 1, y: 1, width: 4, height: 2 });
        assert_eq!(part.flatten(0).pixels()[..8], *first.pixels());
        assert!(part.flatten(0).pixels()[8..].iter().all(|pixel| *pixel == TRANSPARENT));
        let second = sprite.flatten_region(1, Region { x: 9, y: 1, width: 3, height: 5 });
        for (row, expected) in part.flatten(1).pixels().chunks(4).zip(second.pixels().chunks(3)) {
            assert_eq!((&row[..3], row[3]), (expected, TRANSPARENT));
        }
        let names: Vec<&str> = part.slices().iter().map(|slice| slice.name.as_str()).collect();
        assert_eq!(names, ["moving", "inside"]);
        assert_eq!(part.slices()[0].keys(), [key(0, at(0, 0, 4, 2)), key(1, at(0, 0, 9, 5))]);
        assert_eq!(part.slices()[1].keys(), [key(0, at(1, 0, 1, 1)), key(1, at(-7, 0, 1, 1))]);

        // Before its first frame, a slice is nowhere.
        let part = sprite.area_alone(ExportArea::Slice(3)).unwrap();
        assert!(part.flatten(0).is_blank() && part.frames().len() == 2);
        assert!(sprite.area_alone(ExportArea::Slice(4)).is_none());
        assert!(sprite.area_alone(ExportArea::Slice(9)).is_none());
    }

    #[test]
    fn linked_frames_show_their_own_part() {
        let mut doc = sample();
        doc.add_frame(true);
        let mut sprite = doc.sprite().clone();
        let last = sprite.layers.len() - 1;
        sprite.layers[last].cels.link(2, 1);
        let region = Region { x: 0, y: 0, width: 5, height: 5 };
        assert!(sprite.area_alone(ExportArea::Region(region)).unwrap().layers[last].are_linked(1, 2));
        let key = |frame, x| SliceKey { frame, bounds: at(x, 0, 3, 3), center: None, pivot: None };
        sprite.slices = vec![crate::Slice {
            name: String::new(),
            color: RED,
            text: String::new(),
            properties: Default::default(),
            extensions: Default::default(),
            key: Default::default(),
            keys: vec![key(0, 0), key(2, 3)],
        }];
        let part = sprite.area_alone(ExportArea::Slice(0)).unwrap();
        assert_eq!(part.flatten(1), sprite.flatten_region(1, Region { x: 0, y: 0, width: 3, height: 3 }));
        assert_eq!(part.flatten(2), sprite.flatten_region(2, Region { x: 3, y: 0, width: 3, height: 3 }));
    }
}
