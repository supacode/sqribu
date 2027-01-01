//! Boxes whose sides are not parallel any more, for distorting and warping what
//! is selected.

use crate::{Bounds, MAX_SIZE, Placement};

/// A position within a box, as fractions of its size from the middle.
type Position = (f64, f64);

/// The corners of a box, clockwise from the one at the top left.
const CORNERS: [Position; 4] = [(-0.5, -0.5), (0.5, -0.5), (0.5, 0.5), (-0.5, 0.5)];

/// Least size of each corner of a distorted box, in pixels, as twice the area of
/// the triangle that it makes with those next to it.
const LEAST: f64 = 0.25;

/// What becomes of a box before it is scaled and turned.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Bend {
    #[default]
    None,
    /// Where the corners are. In between it is as if seen at an angle, and straight
    /// lines stay straight.
    Corners([Position; 4]),
    /// Where three rows of three points are. In between it is smooth.
    Points([Position; 9]),
}

/// Where the points are without any bending, row by row.
fn at_rest(index: usize) -> Position {
    ((index % 3) as f64 / 2.0 - 0.5, (index / 3) as f64 / 2.0 - 0.5)
}

/// How much each of three points at -½, 0 and ½ counts in between.
fn shares(at: f64) -> [f64; 3] {
    [2.0 * at * (at - 0.5), 1.0 - 4.0 * at * at, 2.0 * at * (at + 0.5)]
}

/// Goes from numbers for a position to those for another, and then divides the
/// first two by the last.
type Matrix = [[f64; 3]; 3];

fn through(matrix: &Matrix, (x, y): Position) -> Option<Position> {
    let [across, down, depth] = matrix.map(|row| row[0] * x + row[1] * y + row[2]);
    // Behind whoever looks at it.
    (depth > 1e-9).then(|| (across / depth, down / depth))
}

/// What takes the corners of a box to others, as if seen at an angle.
fn perspective([a, b, c, d]: &[Position; 4]) -> Matrix {
    let (right, left) = ((b.0 - c.0, b.1 - c.1), (d.0 - c.0, d.1 - c.1));
    let rest = (a.0 - b.0 + c.0 - d.0, a.1 - b.1 + c.1 - d.1);
    let area = right.0 * left.1 - left.0 * right.1;
    let g = (rest.0 * left.1 - left.0 * rest.1) / area;
    let h = (right.0 * rest.1 - rest.0 * right.1) / area;
    let rows = [
        [b.0 - a.0 + g * b.0, d.0 - a.0 + h * d.0, a.0],
        [b.1 - a.1 + g * b.1, d.1 - a.1 + h * d.1, a.1],
        [g, h, 1.0],
    ];
    // Those are for positions from 0 to 1.
    rows.map(|[x, y, one]| [x, y, one + (x + y) / 2.0])
}

/// The other way around, with the depth still positive where it was.
fn inverse(m: &Matrix) -> Matrix {
    let minor = |row: usize, column: usize| {
        let (r, s, c, d) = ((row + 1) % 3, (row + 2) % 3, (column + 1) % 3, (column + 2) % 3);
        m[r][c] * m[s][d] - m[r][d] * m[s][c]
    };
    let size: f64 = (0..3).map(|column| m[0][column] * minor(0, column)).sum();
    std::array::from_fn(|row| std::array::from_fn(|column| minor(column, row) / size))
}

/// Twice the area of a triangle, negative if it goes the other way around.
fn area(a: Position, b: Position, c: Position) -> f64 {
    (b.0 - a.0) * (c.1 - a.1) - (c.0 - a.0) * (b.1 - a.1)
}

impl Bend {
    /// Where a position within the box ends up.
    pub(crate) fn bent(&self, at: Position) -> Position {
        match self {
            Self::None => at,
            Self::Corners(corners) => through(&perspective(corners), at).unwrap_or(at),
            Self::Points(points) => {
                let (across, down) = (shares(at.0), shares(at.1));
                points.iter().enumerate().fold((0.0, 0.0), |sum, (index, point)| {
                    let share = across[index % 3] * down[index / 3];
                    (sum.0 + point.0 * share, sum.1 + point.1 * share)
                })
            }
        }
    }

    pub(crate) fn numbers(&self) -> [f64; 18] {
        let points = self.points();
        std::array::from_fn(|index| {
            let (x, y) = points[index / 2];
            if index % 2 == 0 { x } else { y }
        })
    }

    fn points(&self) -> [Position; 9] {
        std::array::from_fn(|index| self.bent(at_rest(index)))
    }

    /// The same with every position changed, or none if that leaves it straight.
    fn map(&self, change: impl Fn(Position) -> Position) -> Self {
        let near = |a: Position, b: Position| (a.0 - b.0).abs() < 1e-9 && (a.1 - b.1).abs() < 1e-9;
        match self {
            Self::None => Self::None,
            Self::Corners(corners) => {
                let corners = corners.map(change);
                if std::iter::zip(corners, CORNERS).all(|(a, b)| near(a, b)) { Self::None } else { Self::Corners(corners) }
            }
            Self::Points(points) => {
                let points = points.map(change);
                if (0..9).all(|index| near(points[index], at_rest(index))) { Self::None } else { Self::Points(points) }
            }
        }
    }
}

/// Where each pixel of some area comes from, if it does from within a box.
pub(crate) struct Origins {
    area: Bounds,
    found: Vec<Option<Position>>,
}

impl Origins {
    pub(crate) fn of(placement: &Placement, area: Bounds) -> Self {
        let mut origins = Self { area, found: Vec::new() };
        origins.found.resize(area.width as usize * area.height as usize, None);
        match &placement.bend {
            Bend::Corners(corners) => {
                let back = inverse(&perspective(corners));
                for (place, found) in (0..).zip(&mut origins.found) {
                    let (x, y) = (area.x + place % area.width, area.y + place / area.width);
                    *found = through(&back, placement.within((f64::from(x) + 0.5, f64::from(y) + 0.5)));
                }
            }
            _ => origins.cover(placement),
        }
        origins
    }

    /// Divides the box into small triangles, and finds the pixels in each.
    fn cover(&mut self, placement: &Placement) {
        let count = steps(placement);
        let at = |index: usize| index as f64 / count as f64 - 0.5;
        let row = |down: usize| (0..=count).map(|across| placement.shape_point((at(across), at(down)))).collect::<Vec<_>>();
        let mut above = row(0);
        for down in 0..count {
            let below = row(down + 1);
            for across in 0..count {
                let corner = |x: usize, y: usize| ((at(across + x), at(down + y)), if y == 0 { above[across + x] } else { below[across + x] });
                let [a, b, c, d] = [corner(0, 0), corner(1, 0), corner(1, 1), corner(0, 1)];
                self.fill([a, b, c]);
                self.fill([a, c, d]);
            }
            above = below;
        }
    }

    /// The corners come with where they are in the box and in the sprite.
    fn fill(&mut self, [a, b, c]: [(Position, Position); 3]) {
        let whole = area(a.1, b.1, c.1);
        if whole.abs() < 1e-12 {
            return;
        }
        let range = |values: [f64; 3], start: i32, length: i32| {
            let least = values.into_iter().fold(f64::MAX, f64::min) - f64::from(start) - 0.5;
            let most = values.into_iter().fold(f64::MIN, f64::max) - f64::from(start) - 0.5;
            (least - 1e-6).ceil().max(0.0) as i32..((most + 1e-6).floor() as i32 + 1).min(length)
        };
        let Bounds { x: left, y: top, width, height } = self.area;
        for y in range([a.1.1, b.1.1, c.1.1], top, height) {
            for x in range([a.1.0, b.1.0, c.1.0], left, width) {
                let at = (f64::from(left + x) + 0.5, f64::from(top + y) + 0.5);
                let shares = [area(at, b.1, c.1), area(a.1, at, c.1), area(a.1, b.1, at)].map(|part| part / whole);
                // Those next to each other share their edges, so that no pixel is missed.
                if shares.iter().all(|share| *share >= -1e-6) {
                    let sum = |of: fn(Position) -> f64| of(a.0) * shares[0] + of(b.0) * shares[1] + of(c.0) * shares[2];
                    self.found[(y * width + x) as usize] = Some((sum(|at| at.0), sum(|at| at.1)));
                }
            }
        }
    }

    pub(crate) fn get(&self, x: i32, y: i32) -> Option<Position> {
        self.found[((y - self.area.y) * self.area.width + x - self.area.x) as usize]
    }
}

/// Into how many parts a box is divided in each direction, so that nobody can tell
/// that they are straight.
fn steps(placement: &Placement) -> usize {
    let size = placement.width.abs().max(placement.height.abs());
    (size / 4.0).clamp(8.0, 64.0) as usize
}

impl Placement {
    /// Whether it was distorted or warped.
    pub fn is_bent(&self) -> bool {
        self.bend != Bend::None
    }

    /// Where a position within the box ends up in the sprite, with the bending.
    pub fn shape_point(&self, at: Position) -> Position {
        self.point(self.bend.bent(at))
    }

    /// Everything that the bent box reaches, as the least and the most of both
    /// directions.
    pub(crate) fn extent(&self) -> (Position, Position) {
        let count = if matches!(self.bend, Bend::Points(_)) { steps(self) } else { 1 };
        let at = |index: usize| index as f64 / count as f64 - 0.5;
        let all = (0..(count + 1) * (count + 1)).map(|index| self.shape_point((at(index % (count + 1)), at(index / (count + 1)))));
        all.fold(((f64::MAX, f64::MAX), (f64::MIN, f64::MIN)), |(least, most), (x, y)| {
            ((least.0.min(x), least.1.min(y)), (most.0.max(x), most.1.max(y)))
        })
    }

    /// With positions in the sprite changed, and the box around where they end up.
    fn reshaped(&self, bend: Bend, change: impl Fn(Position) -> Position) -> Option<Self> {
        let moved = bend.map(|at| self.within(change(self.point(at))));
        let within: &[Position] = match &moved {
            Bend::None => return Some(Self { bend: moved, ..*self }),
            Bend::Corners(corners) => corners,
            Bend::Points(points) => points,
        };
        let range = |of: fn(&Position) -> f64, size: f64| {
            let (least, most) = (within.iter().map(of).fold(f64::MAX, f64::min), within.iter().map(of).fold(f64::MIN, f64::max));
            // There has to be something left to get hold of.
            ((least + most) / 2.0, (most - least).max(1.0 / size.abs()))
        };
        let (across, down) = (range(|at| at.0, self.width), range(|at| at.1, self.height));
        let bend = moved.map(|at| ((at.0 - across.0) / across.1, (at.1 - down.0) / down.1));
        let new = Self {
            center: self.point((across.0, down.0)),
            width: self.width * across.1,
            height: self.height * down.1,
            bend,
            ..*self
        };
        let fits = |size: f64| size.abs() <= f64::from(MAX_SIZE);
        (fits(new.width) && fits(new.height)).then_some(new)
    }

    /// Whether every corner still points outwards.
    fn is_convex(&self) -> bool {
        let Bend::Corners(corners) = &self.bend else {
            return true;
        };
        let size = (self.width * self.height).abs();
        (0..4).all(|index| area(corners[index], corners[(index + 1) % 4], corners[(index + 2) % 4]) * size >= LEAST)
    }

    /// After dragging a corner, or both corners of a side, by some way in the
    /// sprite. `handle` is -1, 0 or 1 in both directions. With `evenly`, the corner
    /// next to it goes the other way, as for something seen from the front. It ends
    /// where a corner would point inwards.
    pub fn distorted(&self, handle: (i8, i8), by: (f64, f64), evenly: bool) -> Self {
        let by = (by.0.round(), by.1.round());
        // How far a position in the box goes along.
        let way = |at: Position, part: f64| {
            let near = |at: f64, handle: i8| if handle == 0 { 1.0 } else { 0.5 + at * f64::from(handle) };
            let own = near(at.0, handle.0) * near(at.1, handle.1);
            if !evenly || handle.0 == 0 || handle.1 == 0 {
                return (by.0 * own * part, by.1 * own * part);
            }
            // Along the side that the pointer went along most.
            let box_ = self.within((self.center.0 + by.0, self.center.1 + by.1));
            let sideways = (box_.0 * self.width).abs() >= (box_.1 * self.height).abs();
            let other = match sideways {
                true => near(at.0, -handle.0) * near(at.1, handle.1),
                false => near(at.0, handle.0) * near(at.1, -handle.1),
            };
            let along = if sideways { (box_.0, 0.0) } else { (0.0, box_.1) };
            let (start, end) = (self.point((0.0, 0.0)), self.point(along));
            let share = (own - other) * part;
            ((end.0 - start.0) * share, (end.1 - start.1) * share)
        };
        let to = |part: f64| {
            let moved = |old: Position, rest: Position| {
                let (x, y) = self.point(old);
                let by = way(rest, part);
                self.within((x + by.0, y + by.1))
            };
            let bend = match &self.bend {
                Bend::Points(points) => Bend::Points(std::array::from_fn(|index| moved(points[index], at_rest(index)))),
                Bend::Corners(corners) => Bend::Corners(std::array::from_fn(|index| moved(corners[index], CORNERS[index]))),
                Bend::None => Bend::Corners(CORNERS.map(|corner| moved(corner, corner))),
            };
            self.reshaped(bend, |at| at).filter(Self::is_convex)
        };
        to(1.0).unwrap_or_else(|| {
            let (mut least, mut most) = (0.0, 1.0);
            for _ in 0..30 {
                let middle = (least + most) / 2.0;
                if to(middle).is_some() { least = middle } else { most = middle }
            }
            to(least).unwrap_or(*self)
        })
    }

    /// After dragging one of nine points by some way in the sprite: the corners, the
    /// middles of the sides, and the middle of it all at (0, 0).
    pub fn warped(&self, handle: (i8, i8), by: (f64, f64)) -> Self {
        let mut points = self.bend.points();
        let index = (handle.0 + 1) as usize + (handle.1 + 1) as usize * 3;
        let (x, y) = self.point(points[index]);
        points[index] = self.within((x + by.0.round(), y + by.1.round()));
        self.reshaped(Bend::Points(points), |at| at).unwrap_or(*self)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Color, Document, Scaling};

    const SIDE: i32 = 8;

    fn color(x: i32, y: i32) -> Color {
        [x as u8 * 30, y as u8 * 30, 9, 255]
    }

    /// A square in the middle with a color of its own for every pixel, selected.
    fn square() -> Document {
        let mut doc = Document::new(32, 32);
        for (x, y) in (0..SIDE * SIDE).map(|i| (i % SIDE, i / SIDE)) {
            doc.stamp(12 + x, 12 + y, 1, color(x, y));
        }
        doc.commit();
        doc.select(doc.rectangle((12, 12), (19, 19)));
        doc.commit();
        doc
    }

    fn close(a: Position, b: Position) -> bool {
        (a.0 - b.0).abs() < 1e-6 && (a.1 - b.1).abs() < 1e-6
    }

    fn corners(placement: &Placement) -> [Position; 4] {
        CORNERS.map(|corner| placement.shape_point(corner))
    }

    #[test]
    fn corners_go_where_they_are_dragged() {
        let start = square().placement().unwrap();
        for start in [start, start.turned((12.0, 9.0), 0.6), start.resized((-8.0, 12.0), (0.0, 0.0)), start.leaning(0.4, (0.0, 0.0))] {
            let before = corners(&start);
            let once = start.distorted((1, 1), (5.2, 3.0), false);
            let after = corners(&once);
            assert!((0..4).all(|index| index == 2 || close(after[index], before[index])), "{after:?}");
            assert!(close(after[2], (before[2].0 + 5.0, before[2].1 + 3.0)));
            // The handles go around all of it.
            assert!(corners(&once).iter().all(|corner| {
                let (x, y) = once.within(*corner);
                x.abs() < 0.5 + 1e-9 && y.abs() < 0.5 + 1e-9
            }));
            // Both corners of a side.
            let twice = corners(&once.distorted((0, -1), (2.0, -1.0), false));
            assert!((0..4).all(|index| {
                let by = if index < 2 { (2.0, -1.0) } else { (0.0, 0.0) };
                close(twice[index], (after[index].0 + by.0, after[index].1 + by.1))
            }));
            // And back.
            let back = once.distorted((1, 1), (-5.0, -3.0), false);
            assert!(!back.is_bent() && close(back.center, start.center) && close((back.width, back.height), (start.width, start.height)));
        }
    }

    #[test]
    fn both_corners_evenly() {
        let start = square().placement().unwrap();
        let after = corners(&start.distorted((1, -1), (-3.0, 1.0), true));
        assert!(std::iter::zip(after, [(15.0, 12.0), (17.0, 12.0), (20.0, 20.0), (12.0, 20.0)]).all(|(a, b)| close(a, b)), "{after:?}");
        let after = corners(&start.distorted((1, -1), (1.0, -4.0), true));
        assert!(std::iter::zip(after, [(12.0, 12.0), (20.0, 8.0), (20.0, 24.0), (12.0, 20.0)]).all(|(a, b)| close(a, b)), "{after:?}");
    }

    #[test]
    fn corners_never_point_inwards() {
        let start = square().placement().unwrap();
        let shapes = [start, start.distorted((1, 1), (4.0, 6.0), false), start.resized((-8.0, 8.0), (0.0, 0.0))];
        for start in shapes {
            for handle in [(-1, -1), (1, -1), (1, 1), (-1, 1), (0, 1), (-1, 0)] {
                for by in [(90.0, 90.0), (-90.0, 90.0), (90.0, -90.0), (-90.0, -90.0), (9000.0, 0.0)] {
                    for evenly in [false, true] {
                        let new = start.distorted(handle, by, evenly);
                        assert!(new.is_convex() && new.width.abs() <= f64::from(MAX_SIZE));
                        assert!(corners(&new).iter().all(|(x, y)| x.is_finite() && y.is_finite()));
                    }
                }
            }
        }
    }

    #[test]
    fn perspective_and_back() {
        let corners = [(-0.5, -0.4), (0.2, -0.5), (0.5, 0.5), (-0.3, 0.1)];
        let there = perspective(&corners);
        for (from, to) in CORNERS.iter().zip(&corners) {
            assert!(close(through(&there, *from).unwrap(), *to));
        }
        let back = inverse(&there);
        for at in [(0.1, 0.3), (-0.5, 0.2), (0.0, 0.0)] {
            assert!(close(through(&back, through(&there, at).unwrap()).unwrap(), at));
        }
    }

    #[test]
    fn what_a_distorted_picture_looks_like() {
        let mut doc = square();
        let before = doc.sprite().clone();
        let start = doc.placement().unwrap();
        // The top gets half as wide, and what is there seems further away.
        doc.set_placement(start.distorted((1, -1), (-2.0, 0.0), true), Scaling::Nearest);
        let row = |doc: &Document, y: i32| -> Vec<u8> {
            (0..32).filter_map(|x| doc.active_cel().get(x, y).filter(|color| color[3] != 0)).map(|color| color[1] / 30).collect()
        };
        assert_eq!((row(&doc, 12).len(), row(&doc, 19).len()), (4, 8));
        let rows: Vec<u8> = (12..20).map(|y| row(&doc, y)[0]).collect();
        assert!(rows.is_sorted() && rows[3] > 3, "{rows:?}");
        // Going on from there starts with the same pixels, also after a while.
        doc.commit();
        let bent = doc.placement().unwrap();
        assert!(bent.is_bent());
        doc.set_placement(bent.turned(bent.center, 0.5), Scaling::RotSprite);
        doc.set_placement(start, Scaling::Nearest);
        doc.commit();
        assert_eq!(doc.sprite(), &before);
        doc.undo();
        doc.undo();
        assert_eq!(doc.sprite(), &before);
    }

    #[test]
    fn warping() {
        let mut doc = square();
        let start = doc.placement().unwrap();
        // Nothing happens to the others.
        let bulge = start.warped((1, 0), (4.0, 0.0));
        let point = |placement: &Placement, index: usize| placement.shape_point(at_rest(index));
        for index in 0..9 {
            let (x, y) = point(&start, index);
            assert!(close(point(&bulge, index), if index == 5 { (x + 4.0, y) } else { (x, y) }));
        }
        doc.set_placement(bulge, Scaling::Nearest);
        let width = |y: i32| (0..32).filter(|x| doc.active_cel().get(*x, y).is_some_and(|color| color[3] != 0)).count();
        let widths: Vec<usize> = (12..20).map(width).collect();
        assert!(widths[3] == 12 && widths[4] == 12 && widths[0] <= 10 && widths[0] == widths[7], "{widths:?}");
        // No holes, even where it folds over.
        let folded = start.warped((0, 0), (9.0, 2.0)).warped((1, 1), (-3.0, 7.0));
        let origins = Origins::of(&start.warped((0, 0), (1.0, 1.0)), Bounds { x: 12, y: 12, width: 8, height: 8 });
        assert!((0..64).all(|i| origins.get(12 + i % 8, 12 + i / 8).is_some()));
        doc.set_placement(folded, Scaling::RotSprite);
        assert!(doc.placement().unwrap().is_bent());
        let back = bulge.warped((1, 0), (-4.0, 0.0));
        assert!(!back.is_bent());
        // Distorting takes the points along.
        let both = bulge.distorted((-1, -1), (-2.0, -2.0), false);
        assert!(close(point(&both, 0), (10.0, 10.0)) && close(point(&both, 4), (15.5, 15.5)) && close(point(&both, 5), (24.0, 16.0)));
        // And the other way around the corners stay.
        let far = start.distorted((1, 1), (6.0, 6.0), false);
        let both = far.warped((0, 0), (1.0, 0.0));
        assert!(std::iter::zip(corners(&far), corners(&both)).all(|(a, b)| close(a, b)));
    }
}
