//! Boxes as seen from above one of their edges, without any perspective.

use crate::{Bounds, Document, Grid, MAX_SIZE, Pixel};

/// A box that stands on a diamond between two corners across from each other.
/// Corners are where pixels meet: that of a pixel at its top left.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct IsometricBox {
    pub from: (i32, i32),
    pub to: (i32, i32),
    pub height: i32,
    /// How many pixels the edges go across and down in one step.
    pub slope: (i32, i32),
}

/// What the three sides that can be seen are filled with.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Sides {
    pub top: Pixel,
    pub left: Pixel,
    pub right: Pixel,
}

/// The pixels of one column: of the diamond on the ground, from the first to the
/// last, both included.
#[derive(Clone, Copy)]
struct Column {
    x: i32,
    first: i32,
    last: i32,
}

/// Two pixels across for each one down, as most artists draw it.
pub const USUAL_SLOPE: (i32, i32) = (2, 1);

/// The largest number for lines that are only about the same.
const MOST: i32 = 8;

impl Grid {
    /// How the lines of an isometric grid go, in the smallest whole numbers. If those
    /// do not go from corner to corner, it is about the same in small ones.
    pub fn slope(self) -> (i32, i32) {
        let (mut a, mut b) = (self.width, self.height);
        while b != 0 {
            (a, b) = (b, a % b);
        }
        let exact = (self.width / a, self.height / a);
        if a % 2 == 0 || exact.0.max(exact.1) <= MOST {
            return exact;
        }
        let wanted = (f64::from(self.width) / f64::from(self.height)).ln();
        let off = |(across, down): &(i32, i32)| ((f64::from(*across) / f64::from(*down)).ln() - wanted).abs();
        let all = (1..=MOST).flat_map(|down| (1..=MOST).map(move |across| (across, down)));
        // The first of several that are the same has the smallest numbers.
        all.min_by(|a, b| off(a).total_cmp(&off(b))).unwrap_or(USUAL_SLOPE)
    }
}

impl IsometricBox {
    /// How many steps the edges on the ground have: that to the right going down,
    /// and that to the left. Negative ones go up. Never 0.
    fn steps(&self) -> (i32, i32) {
        let across = f64::from(self.to.0 - self.from.0) / f64::from(self.slope.0);
        let down = f64::from(self.to.1 - self.from.1) / f64::from(self.slope.1);
        let whole = |steps: f64| {
            let rounded = steps.round() as i32;
            if rounded != 0 { rounded } else if steps < 0.0 { -1 } else { 1 }
        };
        (whole((down + across) / 2.0), whole((down - across) / 2.0))
    }

    /// Ending where its edges do.
    #[must_use]
    pub fn whole(&self) -> Self {
        self.with_steps(self.steps())
    }

    /// With edges of the same length, as long as the longer one.
    #[must_use]
    pub fn even(&self) -> Self {
        let (right, left) = self.steps();
        let length = right.abs().max(left.abs());
        self.with_steps((length * right.signum(), length * left.signum()))
    }

    fn with_steps(&self, (right, left): (i32, i32)) -> Self {
        let to = (self.from.0 + (right - left) * self.slope.0, self.from.1 + (right + left) * self.slope.1);
        Self { to, ..*self }
    }

    /// The corners on the ground: where it starts, and then around.
    fn corners(&self) -> [(i32, i32); 4] {
        let (right, left) = self.steps();
        let at = |right: i32, left: i32| self.with_steps((right, left)).to;
        [self.from, at(right, 0), at(right, left), at(0, left)]
    }

    /// Everything that it covers.
    pub fn bounds(&self) -> Bounds {
        let corners = self.corners();
        let range = |of: fn(&(i32, i32)) -> i32| {
            (corners.iter().map(of).min().unwrap_or(0), corners.iter().map(of).max().unwrap_or(0))
        };
        let ((left, right), (top, bottom)) = (range(|at| at.0), range(|at| at.1));
        Bounds { x: left, y: top - self.height, width: right - left, height: bottom - top + self.height }
    }

    /// The lengths of the edges on the ground, in pixels across.
    pub fn lengths(&self) -> (i32, i32) {
        let (right, left) = self.steps();
        (right.abs() * self.slope.0, left.abs() * self.slope.0)
    }

    /// The diamond on the ground, by columns. Pixels belong to it by their middle, so
    /// that several next to each other have neither gaps nor pixels in common.
    fn columns(&self) -> Vec<Column> {
        let (right, left) = self.steps();
        let (across, down) = (i64::from(self.slope.0), i64::from(self.slope.1));
        let unit = 4 * across * down;
        let range = |steps: i32| (i64::from(steps.min(0)) * unit, i64::from(steps.max(0)) * unit);
        let (right, left) = (range(right), range(left));
        let bounds = self.bounds();
        // The first row whose middle is not above a position.
        let row = |at: i64| -((across - at).div_euclid(2 * across));
        let columns = (bounds.x..bounds.x + bounds.width).filter_map(|x| {
            let side = (2 * i64::from(x - self.from.0) + 1) * down;
            let first = row((right.0 - side).max(left.0 + side));
            let end = row((right.1 - side).min(left.1 + side));
            let y = |row: i64| self.from.1 + row as i32;
            (first < end).then(|| Column { x, first: y(first), last: y(end - 1) })
        });
        columns.collect()
    }

    /// Where the edge at the front is: the first column to the right of it.
    fn front(&self) -> i32 {
        self.corners().into_iter().max_by_key(|corner| corner.1).unwrap_or(self.from).0
    }

    /// The pixels along all edges that can be seen.
    fn edges(&self) -> Vec<(i32, i32)> {
        let ground = self.columns();
        let raised = |column: &Column, last: i32| Column { first: column.first - self.height, last, ..*column };
        let top: Vec<Column> = ground.iter().map(|column| raised(column, column.last - self.height)).collect();
        let all: Vec<Column> = ground.iter().map(|column| raised(column, column.last)).collect();
        let mut points = outline(&top);
        points.extend(outline(&all));
        let front = self.front() - 1;
        if let (Some(top), Some(all)) = (top.iter().find(|column| column.x == front), all.iter().find(|column| column.x == front)) {
            points.extend((top.last..=all.last).map(|y| (front, y)));
        }
        points.sort_unstable_by_key(|(x, y)| (*y, *x));
        points.dedup();
        points
    }
}

/// The pixels next to something else, for columns next to each other.
fn outline(columns: &[Column]) -> Vec<(i32, i32)> {
    let mut points = Vec::new();
    for (index, column) in columns.iter().enumerate() {
        points.extend([(column.x, column.first), (column.x, column.last)]);
        for other in [index.checked_sub(1), Some(index + 1)] {
            let other = other.and_then(|other| columns.get(other));
            let (first, last) = other.map_or((column.last + 1, column.last), |other| (other.first, other.last));
            points.extend((column.first..first.min(column.last + 1)).map(|y| (column.x, y)));
            points.extend((last.max(column.first - 1) + 1..=column.last).map(|y| (column.x, y)));
        }
    }
    points
}

impl Document {
    /// Draws the edges of a box, as wide as a brush of that `size` makes them.
    pub fn draw_isometric(&mut self, shape: &IsometricBox, size: i32, pixel: Pixel) {
        for (x, y) in self.path_around(shape.checked().edges(), size) {
            self.stamp(x, y, size, pixel);
        }
    }

    /// Fills the sides of a box that can be seen. Without any height there is only the
    /// one at the top.
    pub fn fill_isometric(&mut self, shape: &IsometricBox, sides: &Sides) {
        let shape = shape.checked();
        self.start_pattern((shape.bounds().x, shape.bounds().y));
        let front = shape.front();
        for Column { x, first, last } in shape.columns() {
            let height = last - first + 1;
            self.fill(Bounds { x, y: first - shape.height, width: 1, height }, sides.top);
            if shape.height > 0 {
                let side = if x < front { sides.left } else { sides.right };
                self.fill(Bounds { x, y: last - shape.height + 1, width: 1, height: shape.height }, side);
            }
        }
    }
}

impl IsometricBox {
    /// Not larger than any sprite, as drawing it would take long.
    fn checked(&self) -> Self {
        let most = MAX_SIZE as i32;
        let near = |to: i32, from: i32| from + (to - from).clamp(-2 * most, 2 * most);
        Self {
            to: (near(self.to.0, self.from.0), near(self.to.1, self.from.1)),
            height: self.height.clamp(0, most),
            slope: (self.slope.0.max(1), self.slope.1.max(1)),
            ..*self
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RED: Pixel = [255, 0, 0, 255];
    const SIDES: Sides = Sides { top: [1, 0, 0, 255], left: [2, 0, 0, 255], right: [3, 0, 0, 255] };

    fn shape(from: (i32, i32), to: (i32, i32), height: i32) -> IsometricBox {
        IsometricBox { from, to, height, slope: USUAL_SLOPE }
    }

    fn rows(doc: &Document) -> Vec<String> {
        let dot = |x, y| match doc.active_cel().get(x, y) {
            Some([255, ..]) => '#',
            Some([1, ..]) => 't',
            Some([2, ..]) => 'l',
            Some([3, ..]) => 'r',
            _ => '.',
        };
        (0..doc.sprite().height() as i32).map(|y| (0..doc.sprite().width() as i32).map(|x| dot(x, y)).collect()).collect()
    }

    fn filled(shape: &IsometricBox) -> Vec<String> {
        let mut doc = Document::new(12, 9);
        doc.fill_isometric(shape, &SIDES);
        rows(&doc)
    }

    fn outlined(shape: &IsometricBox) -> Vec<String> {
        let mut doc = Document::new(12, 9);
        doc.draw_isometric(shape, 1, RED);
        rows(&doc)
    }

    #[test]
    fn edges() {
        let expected = [
            ".....##.....",
            "...##..##...",
            ".##......##.",
            ".##......##.",
            ".#.##..##.#.",
            ".#...##...#.",
            ".##..#...##.",
            "...###.##...",
            ".....##.....",
        ];
        assert_eq!(outlined(&shape((0, 6), (12, 6), 3)), expected);
        // It does not matter which corners it is drawn between.
        for (from, to) in [((12, 6), (0, 6)), ((6, 3), (6, 9)), ((6, 9), (6, 3))] {
            assert_eq!(outlined(&shape(from, to, 3)), expected);
        }
    }

    #[test]
    fn sides() {
        let expected = [
            ".....tt.....",
            "...tttttt...",
            ".tttttttttt.",
            ".tttttttttt.",
            ".llttttttrr.",
            ".llllttrrrr.",
            ".lllllrrrrr.",
            "...lllrrr...",
            ".....lr.....",
        ];
        assert_eq!(filled(&shape((0, 6), (12, 6), 3)), expected);
        // Without any height it is flat.
        let flat = filled(&shape((6, 0), (6, 6), 0)).concat();
        assert!(!flat.contains(['l', 'r']) && flat.matches('t').count() == 36);
    }

    #[test]
    fn the_edges_are_those_of_what_is_filled() {
        for slope in [USUAL_SLOPE, (1, 1), (7, 4), (1, 3)] {
            for (to, height) in [((20, 4), 5), ((-3, 30), 0), ((0, 0), 2), ((-31, -2), 9)] {
                let shape = IsometricBox { from: (50, 50), to: (50 + to.0, 50 + to.1), height, slope };
                let mut both = [Document::new(100, 100), Document::new(100, 100)];
                both[0].fill_isometric(&shape, &SIDES);
                both[1].fill_isometric(&shape, &SIDES);
                both[1].draw_isometric(&shape, 1, RED);
                let covered = |doc: &Document| rows(doc).concat().replace(['t', 'l', 'r'], "#");
                assert_eq!(covered(&both[0]), covered(&both[1]), "{shape:?}");
                let Bounds { x, y, width, height } = shape.bounds();
                let outside = |x: i32, y: i32| both[0].active_cel().get(x, y) .is_none_or(|pixel| pixel == [0; 4]);
                assert!((0..100).all(|at| outside(x - 1, at) && outside(x + width, at) && outside(at, y - 1) && outside(at, y + height)));
            }
        }
    }

    #[test]
    fn even_ones_keep_their_direction() {
        let even = shape((10, 10), (14, 30), 4).even();
        assert_eq!((even.from, even.lengths()), ((10, 10), (22, 22)));
        assert_eq!(shape((10, 10), (10, 10), 0).lengths(), (2, 2));
        let up = shape((10, 10), (10, 2), 0).even();
        assert_eq!((up.to, up.lengths()), ((10, 2), (8, 8)));
    }

    #[test]
    fn slopes_of_grids() {
        let slope = |width, height| Grid { width, height, isometric: true, ..Grid::default() }.slope();
        assert_eq!([slope(32, 16), slope(30, 16), slope(33, 16), slope(300, 1)], [(2, 1), (15, 8), (2, 1), (8, 1)]);
        assert_eq!([slope(1, 1), slope(7, 4), slope(31, 31)], [(1, 1), (7, 4), (1, 1)]);
    }

    #[test]
    fn huge_ones_are_drawn_quickly() {
        let mut doc = Document::new(8, 8);
        doc.fill_isometric(&shape((-1_000_000_000, 0), (1_000_000_000, 5), i32::MAX), &SIDES);
        doc.draw_isometric(&shape((-1_000_000_000, 0), (1_000_000_000, 5), i32::MAX), 3, RED);
    }
}
