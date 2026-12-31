//! How far artwork is from something else, and what it lines up with.

use crate::{Area, Bounds, Shift, Sprite};

/// A distance between two edges.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Distance {
    /// Whether it is from left to right, rather than from top to bottom.
    pub across: bool,
    /// Where it starts and ends in that direction.
    pub from: i32,
    pub to: i32,
    /// Where it is in the other one, in half pixels.
    pub at: i32,
    /// Where the edge that was measured to starts and ends in the other direction.
    pub edge: (i32, i32),
}

impl Distance {
    pub fn length(self) -> i32 {
        (self.to - self.from).abs()
    }
}

/// A line that two things have in common: an edge, or their middle.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Alignment {
    /// Whether the line is from left to right, rather than from top to bottom.
    pub across: bool,
    /// Where it is, in half pixels.
    pub at: i32,
    pub from: i32,
    pub to: i32,
}

/// Where something starts and ends, first from left to right.
fn spans(bounds: Bounds) -> [(i32, i32); 2] {
    [(bounds.x, bounds.x + bounds.width), (bounds.y, bounds.y + bounds.height)]
}

/// Between two things that are apart it is the gap. Where one is above, below or on
/// top of the other, it is from the edges of one to the same edges of the other.
pub fn distances(from: Bounds, to: Bounds) -> Vec<Distance> {
    let (own, others) = (spans(from), spans(to));
    let mut found = Vec::new();
    for direction in 0..2 {
        let ((start, end), (other_start, other_end)) = (own[direction], others[direction]);
        let middle = own[1 - direction];
        let mut add = |from: i32, to: i32| {
            if from != to {
                let (across, at) = (direction == 0, middle.0 + middle.1);
                found.push(Distance { across, from, to, at, edge: others[1 - direction] });
            }
        };
        if end <= other_start {
            add(end, other_start);
        } else if other_end <= start {
            add(start, other_end);
        } else {
            add(start, other_start);
            add(end, other_end);
        }
    }
    found
}

/// The lines that something shares with any of the others. Each reaches over all
/// that are on it.
pub fn alignments(of: Bounds, others: &[Bounds]) -> Vec<Alignment> {
    let lines = |(start, end): (i32, i32)| [2 * start, start + end, 2 * end];
    let own = spans(of);
    let mut found = Vec::new();
    for direction in 0..2 {
        for at in lines(own[direction]) {
            let on_it = others.iter().map(|other| spans(*other)).filter(|other| lines(other[direction]).contains(&at));
            let reach = on_it.map(|other| other[1 - direction]).reduce(|a, b| (a.0.min(b.0), a.1.max(b.1)));
            if let Some((from, to)) = reach {
                let own = own[1 - direction];
                found.push(Alignment { across: direction == 1, at, from: from.min(own.0), to: to.max(own.1) });
            }
        }
    }
    found
}

impl Sprite {
    /// Like [`Self::cel_area`], in whole pixels.
    pub fn artwork_bounds(&self, layer: usize, frame: usize) -> Option<Bounds> {
        self.cel_area(layer, frame).map(Area::bounds)
    }

    /// Where the artwork of each visible layer is, except for the background and
    /// those that are to be left out.
    pub fn visible_artwork(&self, frame: usize, leave_out: impl Fn(usize) -> bool) -> Vec<Bounds> {
        let layers = (0..self.layers().len()).filter(|layer| {
            let artwork = self.layers()[*layer].is_artwork() && !self.is_background(*layer);
            artwork && self.is_visible(*layer) && !leave_out(*layer)
        });
        layers.filter_map(|layer| self.artwork_bounds(layer, frame)).collect()
    }
}

impl Shift {
    /// Around all that is moved, after moving it by so much.
    pub fn bounds(&self, by: (i32, i32)) -> Bounds {
        let painted = self.painted;
        Bounds { x: painted.x + by.0, y: painted.y + by.1, ..painted }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{CelRange, Document};

    fn bounds(x: i32, y: i32, width: i32, height: i32) -> Bounds {
        Bounds { x, y, width, height }
    }

    fn lengths(from: Bounds, to: Bounds) -> Vec<(bool, i32, i32)> {
        distances(from, to).iter().map(|d| (d.across, d.from, d.to)).collect()
    }

    #[test]
    fn gaps_and_edges() {
        let one = bounds(10, 10, 4, 4);
        // To the edges of what is around it.
        assert_eq!(lengths(one, bounds(0, 0, 20, 30)), [(true, 10, 0), (true, 14, 20), (false, 10, 0), (false, 14, 30)]);
        // Diagonally apart, there is one gap in each direction.
        assert_eq!(lengths(one, bounds(20, 0, 4, 4)), [(true, 14, 20), (false, 10, 4)]);
        // On the right at the same height: only the gap.
        assert_eq!(lengths(one, bounds(17, 10, 9, 4)), [(true, 14, 17)]);
        let found = distances(one, bounds(17, 20, 9, 4))[0];
        assert_eq!((found.length(), found.at, found.edge), (3, 24, (20, 24)));
        assert!(distances(one, one).is_empty());
    }

    #[test]
    fn lines_in_common() {
        let one = bounds(10, 10, 4, 4);
        // The same left edge, and the lower one is where the other starts.
        let found = alignments(one, &[bounds(10, 14, 9, 9), bounds(50, 50, 2, 2)]);
        assert_eq!(found, [
            Alignment { across: false, at: 20, from: 10, to: 23 },
            Alignment { across: true, at: 28, from: 10, to: 19 },
        ]);
        // The same middle, also of several.
        let found = alignments(one, &[bounds(11, 0, 2, 2), bounds(0, 30, 24, 1)]);
        assert_eq!(found, [Alignment { across: false, at: 24, from: 0, to: 31 }]);
    }

    #[test]
    fn where_artwork_is() {
        let mut doc = Document::new(20, 20);
        doc.stamp(3, 4, 1, [255; 4]);
        doc.add_layer();
        doc.stamp(9, 9, 3, [255; 4]);
        doc.commit();
        assert_eq!(doc.sprite().visible_artwork(0, |_| false), [bounds(3, 4, 1, 1), bounds(8, 8, 3, 3)]);
        assert_eq!(doc.sprite().visible_artwork(0, |layer| layer == 1), [bounds(3, 4, 1, 1)]);
        let shift = doc.grab(&CelRange::between((1, 0), (1, 0))).unwrap();
        assert_eq!(shift.bounds((2, -1)), bounds(10, 7, 3, 3));
        doc.set_layers_visible(&[0], false);
        assert!(doc.sprite().visible_artwork(0, |layer| layer == 1).is_empty());
    }
}
