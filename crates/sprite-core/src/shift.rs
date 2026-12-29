//! Moving everything on a layer.

use std::sync::Arc;

use crate::{Bounds, CelRange, Document, Image, Selection, TRANSPARENT, document::Merge};

/// How many moved cels are remembered with what they were before.
const REMEMBERED: usize = 256;

/// The artwork of one cel being moved.
#[derive(Clone)]
struct Moving {
    layer: usize,
    frame: usize,
    original: Arc<Image>,
    /// How far it has been moved before, in pixels or tiles.
    already: (i32, i32),
    /// The size of what is moved, in pixels.
    unit: (i32, i32),
}

/// Artwork about to be moved, for [`Document::shift`].
pub struct Shift {
    cels: Vec<Moving>,
    /// What there is of it, even outside of the sprite.
    painted: Bounds,
    /// It only goes by multiples of that, for tiles.
    step: (i32, i32),
    selection: Option<Arc<Selection>>,
}

impl Shift {
    /// Far enough to make a difference, for going by keys.
    pub fn at_least_a_step(&self, (x, y): (i32, i32)) -> (i32, i32) {
        (x.signum() * x.abs().max(self.step.0), y.signum() * y.abs().max(self.step.1))
    }
}

/// Remembers what artwork was before some of it went over an edge.
pub(crate) struct Shifted {
    original: Arc<Image>,
    result: Arc<Image>,
    by: (i32, i32),
}

/// The smallest rectangle around everything that is painted.
fn painted(image: &Image) -> Option<Bounds> {
    let width = image.width() as usize;
    let (mut left, mut right, mut top, mut bottom) = (width, 0, None, 0);
    for (y, row) in image.pixels().chunks(width).enumerate() {
        let Some(first) = row.iter().position(|pixel| pixel[3] != 0) else {
            continue;
        };
        left = left.min(first);
        right = right.max(row.iter().rposition(|pixel| pixel[3] != 0).unwrap_or(first));
        top.get_or_insert(y);
        bottom = y;
    }
    Some(Bounds::around((left as i32, top? as i32), (right as i32, bottom as i32)))
}

/// What goes over an edge is left out.
fn shifted(image: &Image, (x, y): (i32, i32)) -> Image {
    let (width, height) = (image.width() as i32, image.height() as i32);
    let mut pixels = vec![TRANSPARENT; image.pixels().len()];
    let columns = x.max(0)..width.min(width + x);
    if !columns.is_empty() {
        for row in y.max(0)..height.min(height + y) {
            let index = |x: i32, y: i32| (y * width + x) as usize;
            let from = index(columns.start - x, row - y);
            let to = index(columns.start, row);
            pixels[to..to + columns.len()].copy_from_slice(&image.pixels()[from..from + columns.len()]);
        }
    }
    Image::from_pixels(image.width(), image.height(), pixels)
}

fn multiple(a: i32, b: i32) -> i32 {
    let (mut x, mut y) = (a, b);
    while y != 0 {
        (x, y) = (y, x % y);
    }
    a / x * b
}

impl Document {
    /// The cels of a range that can be moved, each only once if linked. Groups
    /// stand for everything in them.
    fn cels_to_shift(&self, range: &CelRange) -> Vec<(usize, usize)> {
        let sprite = self.sprite();
        if !range.fits(sprite) {
            return Vec::new();
        }
        let chosen = |layer: usize| {
            range.layers().contains(&layer) || sprite.parents(layer).any(|group| range.layers().contains(&group))
        };
        let layers = (0..sprite.layers.len()).filter(|layer| {
            chosen(*layer) && !sprite.layers[*layer].is_group() && !sprite.is_locked(*layer)
        });
        let layers: Vec<_> = layers.collect();
        // Hidden ones only go along with others.
        if !layers.iter().any(|layer| sprite.is_visible(*layer)) {
            return Vec::new();
        }
        let cels = layers.into_iter().flat_map(|layer| {
            let cels = &sprite.layers[layer].cels;
            let first = move |frame: &usize| {
                (*range.frames().start()..*frame).all(|other| !cels.are_linked(*frame, other))
            };
            range.frames().filter(first).map(move |frame| (layer, frame))
        });
        cels.collect()
    }

    /// What a cel was before it was moved, if nothing else happened to it.
    fn before_shift(&self, image: &Arc<Image>) -> Option<&Shifted> {
        self.shifted.iter().find(|shifted| Arc::ptr_eq(&shifted.result, image))
    }

    pub fn can_shift(&self, range: &CelRange) -> bool {
        self.cels_to_shift(range).into_iter().any(|(layer, frame)| {
            let image = &self.sprite().layers[layer].cels[frame];
            !image.is_blank() || self.before_shift(image).is_some()
        })
    }

    /// Gets hold of the artwork of a range of cels. `None` if there is nothing
    /// that can be moved.
    pub fn grab(&mut self, range: &CelRange) -> Option<Shift> {
        self.commit();
        let mut step = (1, 1);
        let mut around: Option<Bounds> = None;
        let mut cels = Vec::new();
        for (layer, frame) in self.cels_to_shift(range) {
            let layers = &self.sprite().layers;
            let image = &layers[layer].cels[frame];
            let (original, already) = match self.before_shift(image) {
                Some(shifted) => (&shifted.original, shifted.by),
                None => (image, (0, 0)),
            };
            let Some(painted) = painted(original) else {
                continue;
            };
            let unit = layers[layer].tileset().map_or((1, 1), |tileset| {
                let tileset = &self.sprite().tilesets[tileset];
                (tileset.tile_width() as i32, tileset.tile_height() as i32)
            });
            let start = ((painted.x + already.0) * unit.0, (painted.y + already.1) * unit.1);
            let end = (start.0 + painted.width * unit.0 - 1, start.1 + painted.height * unit.1 - 1);
            around = Some(around.map_or(Bounds::around(start, end), |other| {
                let last = (other.x + other.width - 1, other.y + other.height - 1);
                Bounds::around(
                    (start.0.min(other.x), start.1.min(other.y)),
                    (end.0.max(last.0), end.1.max(last.1)),
                )
            }));
            step = (multiple(step.0, unit.0), multiple(step.1, unit.1));
            let original = Arc::clone(original);
            cels.push(Moving { layer, frame, original, already, unit });
        }
        let selection = self.selection().cloned();
        Some(Shift { cels, painted: around?, step, selection })
    }

    /// Moves artwork by a number of pixels from where it was grabbed, along with
    /// the selection. Some of it stays inside the sprite, and what does not comes
    /// back when it is moved again, unless it is changed in between. Repeated
    /// calls are one undo step until the next commit. Returns how far it went.
    pub fn shift(&mut self, shift: &Shift, by: (i32, i32)) -> (i32, i32) {
        let limit = |by: i32, step: i32, start: i32, size: i32, all: u32| {
            let by = (by + step / 2).div_euclid(step) * step;
            // Not moving is always fine.
            let by = by.clamp((1 - start - size).min(0), (all as i32 - 1 - start).max(0));
            by - by % step
        };
        let (painted, sprite) = (shift.painted, self.sprite());
        let by = (
            limit(by.0, shift.step.0, painted.x, painted.width, sprite.width()),
            limit(by.1, shift.step.1, painted.y, painted.height, sprite.height()),
        );
        if by == (0, 0) {
            self.cancel_shift();
            return by;
        }
        let results: Vec<_> = shift.cels.iter().map(|cel| {
            let by = (cel.already.0 + by.0 / cel.unit.0, cel.already.1 + by.1 / cel.unit.1);
            // The same one again, so that it is known to be unchanged.
            let result = if by == (0, 0) {
                Arc::clone(&cel.original)
            } else {
                Arc::new(shifted(&cel.original, by))
            };
            Shifted { original: Arc::clone(&cel.original), result, by }
        }).collect();
        if self.merge == Some(Merge::Shift) {
            // Only where it ends up counts.
            self.shifted.truncate(self.shifted.len() - results.len().min(self.shifted.len()));
        }
        self.edit(Some(Merge::Shift), |state| {
            for (cel, shifted) in std::iter::zip(&shift.cels, &results) {
                state.sprite.layers[cel.layer].cels[cel.frame] = Arc::clone(&shifted.result);
            }
            state.selection = shift.selection.as_ref().map(|selection| {
                let bounds = selection.bounds();
                Arc::new(selection.at((bounds.x + by.0, bounds.y + by.1)))
            });
        });
        // Earlier ones may come back by undoing.
        let excess = (self.shifted.len() + results.len()).saturating_sub(REMEMBERED.max(results.len()));
        self.shifted.drain(..excess);
        self.shifted.extend(results);
        by
    }

    /// Puts artwork back to where it was grabbed.
    pub fn cancel_shift(&mut self) {
        if self.merge == Some(Merge::Shift) {
            self.undo_merged();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Color, LayerKind, Tile};

    const RED: Color = [255, 0, 0, 255];

    fn at(layer: usize, frame: usize) -> CelRange {
        CelRange::between((layer, frame), (layer, frame))
    }

    fn painted_at(doc: &Document, layer: usize, frame: usize) -> Vec<(i32, i32)> {
        let image = &doc.sprite().layers()[layer].cels[frame];
        let all = (0..image.height() as i32).flat_map(|y| (0..image.width() as i32).map(move |x| (x, y)));
        all.filter(|(x, y)| image.get(*x, *y).unwrap()[3] != 0).collect()
    }

    #[test]
    fn what_goes_over_an_edge_comes_back() {
        let mut doc = Document::new(8, 8);
        doc.line((1, 1), (6, 1), 1, RED);
        doc.commit();
        let shift = doc.grab(&at(0, 0)).unwrap();
        assert_eq!(doc.shift(&shift, (3, 0)), (3, 0));
        // Some stays inside.
        assert_eq!(doc.shift(&shift, (40, 2)), (6, 2));
        assert_eq!(painted_at(&doc, 0, 0), [(7, 3)]);
        doc.commit();
        let shift = doc.grab(&at(0, 0)).unwrap();
        doc.shift(&shift, (-5, 0));
        doc.commit();
        assert_eq!(painted_at(&doc, 0, 0), (2..8).map(|x| (x, 3)).collect::<Vec<_>>());
        // One step for each move.
        doc.undo();
        assert_eq!(painted_at(&doc, 0, 0), [(7, 3)]);
        doc.undo();
        assert_eq!(painted_at(&doc, 0, 0).len(), 6);
        doc.redo();
        let shift = doc.grab(&at(0, 0)).unwrap();
        doc.shift(&shift, (-6, -2));
        assert_eq!(painted_at(&doc, 0, 0).len(), 6);
        doc.commit();
        doc.undo();

        // Drawing settles it.
        doc.stamp(0, 0, 1, RED);
        doc.commit();
        let shift = doc.grab(&at(0, 0)).unwrap();
        doc.shift(&shift, (-1, 0));
        assert_eq!(painted_at(&doc, 0, 0), [(6, 3)]);
    }

    #[test]
    fn going_back_leaves_no_trace() {
        let mut doc = Document::new(8, 8);
        assert!(!doc.can_shift(&at(0, 0)) && doc.grab(&at(0, 0)).is_none());
        doc.stamp(3, 3, 1, RED);
        doc.commit();
        doc.undo();
        doc.redo();
        let before = doc.sprite().clone();
        doc.select(doc.rectangle((2, 2), (4, 4)));
        doc.commit();
        let shift = doc.grab(&at(0, 0)).unwrap();
        doc.shift(&shift, (2, 1));
        // The selection goes along.
        let bounds = doc.selection().unwrap().bounds();
        assert_eq!((bounds.x, bounds.y, bounds.width), (4, 3, 3));
        doc.cancel_shift();
        doc.commit();
        assert_eq!((doc.sprite(), doc.selection().unwrap().bounds().x), (&before, 2));
        // Only the selection and the pixel are left to undo.
        doc.undo();
        doc.undo();
        assert!(!doc.can_undo());
    }

    #[test]
    fn groups_and_links_move_as_a_whole() {
        let mut doc = Document::new(8, 8);
        doc.stamp(1, 1, 1, RED);
        doc.commit();
        doc.add_frame(false);
        doc.link_cels(&CelRange::between((0, 0), (0, 1)));
        doc.add_layer();
        doc.stamp(2, 2, 1, RED);
        doc.commit();
        doc.group_layer();
        let group = doc.active_layer();
        assert_eq!(doc.sprite().layers()[group].kind, LayerKind::Group);
        let shift = doc.grab(&at(group, 1)).unwrap();
        doc.shift(&shift, (1, 0));
        doc.commit();
        assert_eq!((painted_at(&doc, 0, 0), painted_at(&doc, 1, 1)), (vec![(1, 1)], vec![(3, 2)]));
        // Linked cels move once, and also where they are not selected.
        let shift = doc.grab(&CelRange::between((0, 0), (0, 1))).unwrap();
        doc.shift(&shift, (0, 3));
        doc.commit();
        assert_eq!((painted_at(&doc, 0, 0), painted_at(&doc, 0, 1)), (vec![(1, 4)], vec![(1, 4)]));
        let shift = doc.grab(&at(0, 0)).unwrap();
        doc.shift(&shift, (0, 1));
        assert_eq!(painted_at(&doc, 0, 1), [(1, 5)]);
        doc.commit();
        doc.toggle_layer_locked(0);
        assert!(!doc.can_shift(&at(0, 0)));
        doc.toggle_layer_locked(0);
        doc.toggle_layer_visible(0);
        assert!(!doc.can_shift(&at(0, 0)));
    }

    #[test]
    fn tilemaps_move_by_whole_tiles() {
        let mut doc = Document::new(16, 16);
        doc.add_tilemap(None, 4, 4);
        doc.set_tile_mode(false);
        doc.stamp(5, 5, 1, RED);
        doc.commit();
        let layer = doc.active_layer();
        let shift = doc.grab(&at(layer, 0)).unwrap();
        assert_eq!(doc.shift(&shift, (5, 1)), (4, 0));
        assert_eq!(painted_at(&doc, layer, 0), [(2, 1)]);
        assert_ne!(doc.sprite().tile_at(layer, 0, 9, 5), Some(Tile::EMPTY));
    }
}
