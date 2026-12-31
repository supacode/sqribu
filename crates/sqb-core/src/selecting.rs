//! Making selections of other shapes than rectangles, and changing the edges
//! of the one there is.

use crate::{Bounds, Color, Document, Selection, brush::filled_ellipse, clip::close, shape};

/// What to do with the edge of a selection.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reshape {
    Expand,
    Contract,
    /// Keeps only the edge itself, on the inside.
    Border,
}

impl Reshape {
    pub const ALL: [Self; 3] = [Self::Expand, Self::Contract, Self::Border];
}

/// The furthest that an edge can be moved at once.
pub const MAX_RESHAPE: u32 = 100;

impl Document {
    /// The largest ellipse between two cells, as far as it is inside the sprite.
    pub fn ellipse(&self, from: (i32, i32), to: (i32, i32)) -> Option<Selection> {
        let rows = filled_ellipse(Bounds::around(from, to));
        Some(Selection::from_rows(self.grid(), rows)?.scaled(self.cell_size()))
    }

    /// The cells inside of the lines from each cell to the next and back to the
    /// first, and those on the lines. What the lines go around twice is outside
    /// again.
    pub fn polygon(&self, corners: &[(i32, i32)]) -> Option<Selection> {
        let rows = polygon(corners, self.grid());
        Some(Selection::from_rows(self.grid(), rows)?.scaled(self.cell_size()))
    }

    /// Moves the edge of the selection by a number of cells, or keeps only as
    /// much of it. New corners become `round` or square. The edge of the sprite
    /// counts as one of the selection.
    pub fn reshape_selection(&mut self, reshape: Reshape, by: u32, round: bool) {
        let Some(cells) = self.selected_cells() else {
            return;
        };
        let by = by.clamp(1, MAX_RESHAPE) as i32;
        let new = reshaped(&cells, reshape, by, round, self.grid());
        self.select(new.map(|new| new.scaled(self.cell_size())));
        self.commit();
    }

    /// The last selection that there was, as far as it is inside the sprite.
    fn previous_selection(&self) -> Option<Selection> {
        let last = self.last_selection.as_ref()?;
        let bounds = last.bounds().intersection(self.sprite().whole());
        Selection::from_fn(bounds, |x, y| last.contains(x, y))
    }

    pub fn can_reselect(&self) -> bool {
        let inside = |last: &Selection| {
            !last.bounds().intersection(self.sprite().whole()).is_empty()
        };
        self.selection().is_none() && self.last_selection.as_deref().is_some_and(inside)
    }

    /// Selects again what was selected last.
    pub fn reselect(&mut self) {
        if self.can_reselect() {
            self.select(self.previous_selection());
            self.commit();
        }
    }

    /// The cells that have a pixel which is `wanted`.
    fn cells_with(&self, wanted: impl Fn(i32, i32) -> bool) -> Option<Selection> {
        let size = self.cell_size();
        let cells = Selection::from_fn(self.grid(), |x, y| {
            let (left, top) = (x * size.0, y * size.1);
            (top..top + size.1).any(|y| (left..left + size.0).any(|x| wanted(x, y)))
        });
        Some(cells?.scaled(size))
    }

    /// Everything of a color on the active layer, or in what is visible, with up
    /// to `tolerance` difference in each channel. All that is transparent counts
    /// as the same. While placing tiles, these are the tiles that have the color
    /// anywhere.
    pub fn color_range(&self, color: Color, tolerance: u8, all_layers: bool) -> Option<Selection> {
        let (sprite, layer, frame) = (self.sprite(), self.active_layer(), self.active_frame());
        if all_layers {
            let image = sprite.flatten(frame);
            return self.cells_with(|x, y| image.get(x, y).is_some_and(|other| close(color, other, tolerance)));
        }
        if !sprite.layers()[layer].is_artwork() {
            return None;
        }
        self.cells_with(|x, y| {
            let pixel = sprite.pixel_at(layer, frame, x, y);
            pixel.is_some_and(|pixel| close(color, sprite.resolve(pixel), tolerance))
        })
    }

    /// The layers that [`Self::artwork_of`] looks at. In groups, hidden ones are
    /// left out.
    fn layers_with_artwork(&self, layers: &[usize]) -> Vec<usize> {
        let sprite = self.sprite();
        let tops = sprite.outermost(layers);
        let shown = |layer: usize, top: usize| {
            let mut around = std::iter::once(layer).chain(sprite.parents(layer));
            around.by_ref().take_while(|other| *other != top).all(|other| sprite.layers()[other].visible)
        };
        let all = tops.into_iter().flat_map(|top| (sprite.contents(top).start..=top).map(move |layer| (layer, top)));
        let all = all.filter(|(layer, top)| {
            let layer_of = &sprite.layers()[*layer];
            layer_of.is_artwork() && layer_of.cel(self.active_frame()).has_inside() && shown(*layer, *top)
        });
        all.map(|(layer, _)| layer).collect()
    }

    pub fn has_artwork_on(&self, layers: &[usize]) -> bool {
        !self.layers_with_artwork(layers).is_empty()
    }

    /// Everything that is not transparent on some layers, on the active frame.
    /// While placing tiles, these are whole tiles.
    pub fn artwork_of(&self, layers: &[usize]) -> Option<Selection> {
        let (sprite, frame) = (self.sprite(), self.active_frame());
        let layers = self.layers_with_artwork(layers);
        self.cells_with(|x, y| {
            let mut pixels = layers.iter().map(|layer| sprite.pixel_at(*layer, frame, x, y));
            pixels.any(|pixel| pixel.is_some_and(|pixel| pixel[3] != 0))
        })
    }
}

/// The rows that a polygon covers within `area`. Some overlap.
pub(crate) fn polygon(corners: &[(i32, i32)], area: Bounds) -> Vec<Bounds> {
    let row = |start: i32, end: i32, y: i32| Bounds {
        x: start,
        y,
        width: end - start + 1,
        height: 1,
    };
    let mut rows = Vec::new();
    // Where lines cross the middle of each row.
    let mut crossings = vec![Vec::new(); area.height.max(0) as usize];
    let next = corners.iter().cycle().skip(1);
    for (&from, &to) in corners.iter().zip(next) {
        rows.extend(shape::line(from, to).into_iter().map(|(x, y)| row(x, x, y)));
        let (top, bottom) = if from.1 < to.1 { (from, to) } else { (to, from) };
        let slope = f64::from(bottom.0 - top.0) / f64::from(bottom.1 - top.1);
        // Without the last one, as that belongs to the next line.
        for y in top.1.max(area.y)..bottom.1.min(area.y + area.height) {
            let x = f64::from(top.0) + f64::from(y - top.1) * slope;
            crossings[(y - area.y) as usize].push(x);
        }
    }
    for (y, crossings) in (area.y..).zip(&mut crossings) {
        crossings.sort_by(f64::total_cmp);
        for pair in crossings.chunks_exact(2) {
            let (start, end) = (pair[0].ceil() as i32, pair[1].floor() as i32);
            if start <= end {
                rows.push(row(start, end, y));
            }
        }
    }
    rows
}

pub(crate) fn reshaped(old: &Selection, reshape: Reshape, by: i32, round: bool, grid: Bounds) -> Option<Selection> {
    // How far to go sideways in each row, from `by` above to `by` below.
    let reach: Vec<i32> = if round {
        let side = 2 * by + 1;
        let circle = Bounds { x: -by, y: -by, width: side, height: side };
        filled_ellipse(circle).iter().map(|row| row.width / 2).collect()
    } else {
        vec![by; 2 * by as usize + 1]
    };
    if reshape == Reshape::Expand {
        let around = old.bounds();
        let around = Bounds {
            x: around.x - by,
            y: around.y - by,
            width: around.width + 2 * by,
            height: around.height + 2 * by,
        };
        let area = around.intersection(grid);
        let near = near(old.bounds(), |x, y| old.contains(x, y), &reach, area);
        return Selection::from_fn(area, near);
    }
    let area = old.bounds();
    // What is further outside is never closer than what is right next to it.
    let around = Bounds {
        x: area.x - 1,
        y: area.y - 1,
        width: area.width + 2,
        height: area.height + 2,
    };
    let near_edge = near(around, |x, y| !old.contains(x, y), &reach, area);
    let border = reshape == Reshape::Border;
    Selection::from_fn(area, |x, y| old.contains(x, y) && near_edge(x, y) == border)
}

/// Tells which cells of `area` are within reach of one that `is` holds for, out
/// of those in `bounds`.
///
/// It goes by unbroken rows of cells, of which there are few in most selections,
/// so a long reach is fast too.
fn near(
    bounds: Bounds,
    is: impl Fn(i32, i32) -> bool,
    reach: &[i32],
    area: Bounds,
) -> impl Fn(i32, i32) -> bool {
    let width = area.width.max(0) as usize + 1;
    let index = move |x: i32, y: i32| (y - area.y) as usize * width + (x - area.x) as usize;
    // How many more rows reach a cell than the one before it.
    let mut counts = vec![0_i32; width * area.height.max(0) as usize];
    let by = reach.len() as i32 / 2;
    let mut spread = |start: i32, end: i32, y: i32| {
        for (y, reach) in (y - by..).zip(reach) {
            if y < area.y || y >= area.y + area.height {
                continue;
            }
            let start = (start - reach).max(area.x);
            let end = (end + reach).min(area.x + area.width);
            if start < end {
                counts[index(start, y)] += 1;
                counts[index(end, y)] -= 1;
            }
        }
    };
    let right = bounds.x + bounds.width;
    for y in bounds.y..bounds.y + bounds.height {
        let mut start = None;
        for x in bounds.x..=right {
            if x < right && is(x, y) {
                start.get_or_insert(x);
            } else if let Some(start) = start.take() {
                spread(start, x, y);
            }
        }
    }
    for row in counts.chunks_mut(width) {
        let mut count = 0;
        for cell in row {
            count += *cell;
            *cell = count;
        }
    }
    move |x, y| counts[index(x, y)] > 0
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Combine;

    fn picture(selection: Option<&Selection>, size: i32) -> Vec<String> {
        let on = |x, y| selection.is_some_and(|selection| selection.contains(x, y));
        let row = |y| (0..size).map(|x| if on(x, y) { '#' } else { '.' }).collect();
        (0..size).map(row).collect()
    }

    fn document(size: u32) -> Document {
        Document::new(size, size)
    }

    #[test]
    fn ellipses_are_filled_and_stay_inside_the_sprite() {
        let doc = document(6);
        let round = doc.ellipse((0, 0), (4, 4));
        assert_eq!(
            picture(round.as_ref(), 6),
            [".###..", "#####.", "#####.", "#####.", ".###..", "......"]
        );
        let cut = doc.ellipse((3, 3), (7, 7)).unwrap();
        assert_eq!(cut.bounds(), Bounds::around((3, 3), (5, 5)));
        assert_eq!(doc.ellipse((8, 8), (12, 12)), None);
    }

    #[test]
    fn polygons_include_their_lines() {
        let doc = document(6);
        let triangle = doc.polygon(&[(0, 0), (4, 0), (0, 4)]);
        assert_eq!(
            picture(triangle.as_ref(), 6),
            ["#####.", "####..", "###...", "##....", "#.....", "......"]
        );
        // In either direction, and starting anywhere.
        assert_eq!(doc.polygon(&[(0, 4), (4, 0), (0, 0)]), triangle);
        let count = |corners: &[_]| doc.polygon(corners).map(|all| all.pixels().count());
        assert_eq!(count(&[(2, 2)]), Some(1));
        assert_eq!(count(&[(1, 1), (4, 4)]), Some(4));
        assert_eq!(count(&[]), None);
        // As far as it is inside the sprite.
        assert_eq!(count(&[(-9, -9), (20, -9), (20, 20), (-9, 20)]), Some(36));
        assert_eq!(count(&[(-9, 0), (-5, 0), (-5, 9)]), None);
    }

    #[test]
    fn what_lines_go_around_twice_is_outside() {
        let doc = document(9);
        let (small, large) = ([(2, 2), (6, 2), (6, 6), (2, 6)], [(0, 0), (8, 0), (8, 8), (0, 8)]);
        let mut corners = large.to_vec();
        corners.push((0, 0));
        corners.extend(small);
        corners.push((2, 2));
        let ring = doc.polygon(&corners).unwrap();
        assert!(!ring.contains(4, 5));
        assert!(ring.contains(6, 5) && ring.contains(8, 5) && ring.contains(7, 5));
    }

    /// Goes through every pair of pixels, like Aseprite.
    fn slowly(old: &Selection, reshape: Reshape, by: i32, round: bool, grid: Bounds) -> Option<Selection> {
        let side = 2 * by + 1;
        let square = Bounds { x: -by, y: -by, width: side, height: side };
        let circle = || Selection::from_rows(square, filled_ellipse(square));
        let kernel = if round { circle() } else { Selection::rect(square) }.unwrap();
        Selection::from_fn(grid, |x, y| {
            let mut near = kernel.pixels().map(|(dx, dy)| old.contains(x + dx, y + dy));
            match reshape {
                Reshape::Expand => near.any(|on| on),
                Reshape::Contract => near.all(|on| on),
                Reshape::Border => old.contains(x, y) && !near.all(|on| on),
            }
        })
    }

    #[test]
    fn reshaping_goes_by_every_pixel_within_reach() {
        let grid = Bounds::around((0, 0), (23, 19));
        // Something irregular, with holes, that touches the edge of the sprite.
        let old = Selection::from_fn(grid, |x, y| {
            let (dx, dy) = (x - 6, y - 8);
            (dx * dx + dy * dy < 60 && (x * 7 + y * 5) % 23 != 0) || (x > 15 && y > 12)
        });
        let old = old.unwrap();
        for by in 1..=6 {
            for (reshape, round) in Reshape::ALL.into_iter().flat_map(|r| [(r, true), (r, false)]) {
                let fast = reshaped(&old, reshape, by, round, grid);
                assert_eq!(fast, slowly(&old, reshape, by, round, grid), "{reshape:?} {by} {round}");
            }
        }
    }

    #[test]
    fn reshaping_a_square() {
        let mut doc = document(9);
        let mut reshape = |reshape, by, round| {
            let square = doc.rectangle((3, 3), (5, 5));
            doc.select(square);
            doc.commit();
            doc.reshape_selection(reshape, by, round);
            doc.selection().map_or(0, |new| new.pixels().count())
        };
        assert_eq!(reshape(Reshape::Expand, 1, false), 25);
        assert_eq!(reshape(Reshape::Expand, 1, true), 21);
        assert_eq!(reshape(Reshape::Expand, 100, true), 81);
        assert_eq!(reshape(Reshape::Border, 1, true), 8);
        assert_eq!(reshape(Reshape::Contract, 1, true), 1);
        assert_eq!(reshape(Reshape::Contract, 2, true), 0);
        assert!(!doc.is_modified());
        // One step each.
        doc.undo();
        assert_eq!(doc.selection().unwrap().pixels().count(), 9);
    }

    #[test]
    fn tiles_are_reshaped_as_a_whole() {
        let mut doc = document(32);
        doc.add_tilemap(None, 8, 8);
        doc.set_tile_mode(true);
        let tile = doc.rectangle((1, 1), (1, 1));
        doc.select(tile);
        doc.reshape_selection(Reshape::Expand, 1, false);
        let bounds = |doc: &Document| doc.selection().unwrap().bounds();
        assert_eq!(bounds(&doc), Bounds::around((0, 0), (23, 23)));
        let round = doc.ellipse((0, 0), (3, 3)).unwrap();
        assert!(!round.contains(7, 7) && round.contains(8, 7));
        assert_eq!(doc.polygon(&[(1, 1), (2, 1)]).unwrap().bounds(), Bounds::around((8, 8), (23, 15)));
    }

    #[test]
    fn selecting_a_color() {
        let mut doc = document(8);
        doc.line((0, 0), (3, 0), 1, [200, 0, 0, 255]);
        doc.stamp(6, 6, 1, [204, 0, 0, 255]);
        doc.add_layer();
        doc.line((3, 0), (4, 0), 1, [200, 0, 0, 255]);
        doc.commit();
        let count = |doc: &Document, color, tolerance, all| {
            doc.color_range(color, tolerance, all).map_or(0, |found| found.pixels().count())
        };
        let red = [200, 0, 0, 255];
        assert_eq!((count(&doc, red, 0, false), count(&doc, red, 0, true)), (2, 5));
        assert_eq!((count(&doc, red, 3, true), count(&doc, red, 4, true)), (5, 6));
        assert_eq!((count(&doc, [9, 9, 9, 0], 0, false), count(&doc, [9; 4], 0, true)), (62, 0));
        // By the colors, not by the entries of the palette.
        doc.convert_to_indexed();
        assert_eq!((count(&doc, red, 0, true), count(&doc, red, 4, true)), (5, 6));
        doc.group_layers(&[0]);
        doc.select_layer(1);
        assert_eq!((count(&doc, red, 0, false), count(&doc, red, 0, true)), (0, 5));
    }

    #[test]
    fn selecting_the_artwork_of_layers() {
        let mut doc = document(16);
        doc.stamp(1, 1, 1, [255; 4]);
        doc.add_layer();
        doc.stamp(3, 3, 1, [255, 0, 0, 9]);
        doc.add_tilemap(None, 4, 4);
        doc.stamp(9, 9, 1, [255; 4]);
        doc.commit();
        let found = |doc: &Document, layers: &[usize]| -> Vec<_> {
            doc.artwork_of(layers).map_or_else(Vec::new, |all| all.pixels().collect())
        };
        assert_eq!(found(&doc, &[0, 1]), [(1, 1), (3, 3)]);
        assert_eq!(found(&doc, &[2]), [(9, 9)]);
        doc.set_tile_mode(true);
        assert_eq!(doc.artwork_of(&[2]).unwrap().bounds(), Bounds::around((8, 8), (11, 11)));
        assert_eq!(found(&doc, &[2]).len(), 16);
        assert_eq!(doc.color_range([255; 4], 0, false), doc.artwork_of(&[2]));
        doc.set_tile_mode(false);

        // Hidden layers of a group are left out, but not one that is asked for.
        doc.group_layers(&[0, 1]);
        doc.set_layers_visible(&[1], false);
        assert_eq!(found(&doc, &[2]), [(1, 1)]);
        assert_eq!(found(&doc, &[1]), [(3, 3)]);
        doc.set_layers_visible(&[2], false);
        assert_eq!(found(&doc, &[2]), [(1, 1)]);
        doc.add_layer();
        let empty = doc.active_layer();
        assert!(!doc.has_artwork_on(&[empty]) && found(&doc, &[empty]).is_empty());
    }

    #[test]
    fn reselecting() {
        let mut doc = document(16);
        assert!(!doc.can_reselect());
        for corner in [(3, 3), (6, 6)] {
            doc.select(doc.rectangle((1, 1), corner));
            doc.commit();
        }
        let last = doc.selection().cloned();
        assert!(!doc.can_reselect());
        doc.select(None);
        doc.commit();
        assert!(doc.can_reselect());
        doc.reselect();
        assert_eq!(doc.selection(), last.as_ref());
        doc.undo();
        assert_eq!(doc.selection(), None);

        // Only what is still there.
        doc.set_canvas(Bounds::around((0, 0), (3, 3))).unwrap();
        doc.reselect();
        assert_eq!(doc.selection().unwrap().bounds(), Bounds::around((1, 1), (3, 3)));
    }

    #[test]
    fn new_shapes_combine_with_others() {
        let doc = document(9);
        let square = doc.rectangle((0, 0), (8, 8));
        let corners = Selection::combine(square.as_ref(), doc.ellipse((0, 0), (8, 8)), Combine::Subtract);
        let corners = corners.unwrap();
        assert!(corners.contains(0, 0) && corners.contains(8, 8) && !corners.contains(4, 0));
    }
}
