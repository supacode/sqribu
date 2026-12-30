//! Moving everything on a layer.

use std::sync::Arc;

use crate::{Area, Bounds, CelRange, Document, Image, Selection, document::Merge};

/// The artwork of one cel being moved.
struct Moving {
    layer: usize,
    frame: usize,
    /// All of it, even outside of the sprite.
    content: Image,
    /// Where that is, in pixels or tiles.
    corner: (i32, i32),
    /// The size of what is moved, in pixels.
    unit: (i32, i32),
    /// Of a reference picture, which stays as it is otherwise.
    area: Option<Area>,
    /// What the cel covered.
    bounds: Option<Bounds>,
}

/// Artwork about to be moved, for [`Document::shift`].
pub struct Shift {
    cels: Vec<Moving>,
    pub(crate) painted: Bounds,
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

fn multiple(a: i32, b: i32) -> i32 {
    let (mut x, mut y) = (a, b);
    while y != 0 {
        (x, y) = (y, x % y);
    }
    a / x * b
}

impl Document {
    /// The cels of a range that can be moved, each only once if linked. Groups
    /// stand for everything in them. The background stays.
    fn cels_to_shift(&self, range: &CelRange) -> Vec<(usize, usize)> {
        let sprite = self.sprite();
        if !range.fits(sprite) {
            return Vec::new();
        }
        let chosen = |layer: usize| {
            range.layers().contains(&layer) || sprite.parents(layer).any(|group| range.layers().contains(&group))
        };
        let layers = (0..sprite.layers.len()).filter(|layer| {
            let moves = !sprite.layers[*layer].is_group() && !sprite.is_background(*layer);
            chosen(*layer) && moves && !sprite.is_locked(*layer)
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

    pub fn can_shift(&self, range: &CelRange) -> bool {
        let layers = &self.sprite().layers;
        self.cels_to_shift(range).into_iter().any(|(layer, frame)| !layers[layer].cels[frame].is_blank())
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
            let Some((place, content)) = layers[layer].cels[frame].whole() else {
                continue;
            };
            let area = layers[layer].is_reference().then(|| layers[layer].area(frame));
            let place = area.map_or(place, Area::bounds);
            let unit = layers[layer].tileset().map_or((1, 1), |tileset| {
                let tileset = &self.sprite().tilesets[tileset];
                (tileset.tile_width() as i32, tileset.tile_height() as i32)
            });
            let painted = Bounds {
                x: place.x * unit.0,
                y: place.y * unit.1,
                width: place.width * unit.0,
                height: place.height * unit.1,
            };
            around = Some(around.map_or(painted, |other| other.union(painted)));
            step = (multiple(step.0, unit.0), multiple(step.1, unit.1));
            cels.push(Moving { layer, frame, content, corner: (place.x, place.y), unit, area, bounds: layers[layer].cels.bounds(frame) });
        }
        let selection = self.selection().cloned();
        Some(Shift { cels, painted: around?, step, selection })
    }

    /// Moves artwork by a number of pixels from where it was grabbed, along with
    /// the selection. Some of it stays inside the sprite, and what does not is
    /// still there past the edges. Repeated calls are one undo step until the
    /// next commit. Returns how far it went.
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
        self.or_named(t!("core.shift.move")).edit(Some(Merge::Shift), |state| {
            for cel in &shift.cels {
                let cels = &mut state.sprite.layers[cel.layer].cels;
                if let Some(area) = cel.area {
                    cels.set_area(cel.frame, area.moved(by));
                    continue;
                }
                let size = (cels[cel.frame].width(), cels[cel.frame].height());
                let corner = (cel.corner.0 + by.0 / cel.unit.0, cel.corner.1 + by.1 / cel.unit.1);
                cels[cel.frame] = Arc::new(Image::placed(size, corner, &cel.content));
                let bounds = cel.bounds.map(|old| Bounds { x: old.x + by.0 / cel.unit.0, y: old.y + by.1 / cel.unit.1, ..old });
                cels.set_bounds(cel.frame, bounds);
            }
            state.selection = shift.selection.as_ref().map(|selection| {
                let bounds = selection.bounds();
                Arc::new(selection.at((bounds.x + by.0, bounds.y + by.1)))
            });
        });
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

        // Not even drawing changes that.
        doc.stamp(0, 0, 1, RED);
        doc.commit();
        let shift = doc.grab(&at(0, 0)).unwrap();
        doc.shift(&shift, (-5, 0));
        assert_eq!(painted_at(&doc, 0, 0), (2..8).map(|x| (x, 3)).collect::<Vec<_>>());
        doc.shift(&shift, (0, 0));
        assert_eq!(painted_at(&doc, 0, 0), [(0, 0), (7, 3)]);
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
