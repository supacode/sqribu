//! Shapes that can have rounded corners, and that can be turned.

use std::f64::consts::{FRAC_PI_2, TAU};

use crate::{
    Bounds, Document, Pixel, Shape,
    document::is_corner,
    freeform::around,
    shape,
};

/// The finest that a turned ellipse is followed, in steps.
const MAX_STEPS: f64 = 10_000.0;

/// A shape between two points, both included, and what has been done to it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Figure {
    pub shape: Shape,
    pub from: (i32, i32),
    pub to: (i32, i32),
    /// How round the corners of a rectangle are, in pixels. If there is not
    /// enough room, they are as round as they can be.
    pub radius: i32,
    /// In degrees, counterclockwise around the middle. Lines are never turned.
    pub angle: f64,
}

impl Figure {
    pub fn new(shape: Shape, from: (i32, i32), to: (i32, i32)) -> Self {
        Self { shape, from, to, radius: 0, angle: 0.0 }
    }

    /// Before it is turned.
    pub fn bounds(&self) -> Bounds {
        Bounds::around(self.from, self.to)
    }

    /// More than that makes no difference to its corners.
    pub fn max_radius(&self) -> i32 {
        let bounds = self.bounds();
        bounds.width.min(bounds.height) / 2
    }

    pub fn middle(&self) -> (f64, f64) {
        let half = |a: i32, b: i32| (f64::from(a) + f64::from(b)) / 2.0;
        (half(self.from.0, self.to.0), half(self.from.1, self.to.1))
    }

    /// Where its second point is, once it has been turned.
    pub fn corner(&self) -> (f64, f64) {
        let middle = self.middle();
        let (x, y) = turned((f64::from(self.to.0) - middle.0, f64::from(self.to.1) - middle.1), self.angle);
        (middle.0 + x, middle.1 + y)
    }

    /// Something measured on the canvas, as it is before turning.
    pub fn turned_back(&self, by: (f64, f64)) -> (f64, f64) {
        turned(by, -self.angle)
    }

    /// Changes the size so that [`Self::corner`] gets there and the middle stays.
    /// `even` makes both sides as long as the longer one.
    pub fn pull_corner(&mut self, to: (f64, f64), even: bool) {
        let middle = self.middle();
        let (x, y) = self.turned_back((to.0 - middle.0, to.1 - middle.1));
        let sums = (self.from.0 + self.to.0, self.from.1 + self.to.1);
        let mut sides = (2 * round(middle.0 + x) - sums.0, 2 * round(middle.1 + y) - sums.1);
        if even {
            let long = sides.0.abs().max(sides.1.abs());
            let side = |side: i32| if side < 0 { -long } else { long };
            sides = (side(sides.0), side(sides.1));
        }
        // An even and an odd side cannot have the same middle, so it may have to
        // move by half a pixel, once.
        self.from = ((sums.0 - sides.0).div_euclid(2), (sums.1 - sides.1).div_euclid(2));
        self.to = (self.from.0 + sides.0, self.from.1 + sides.1);
    }

    fn is_turned(&self) -> bool {
        self.shape != Shape::Line && self.angle.rem_euclid(180.0) != 0.0
    }

    /// The width of the circles that its corners are part of. Below 2, there is
    /// nothing to round off.
    fn rounding(&self) -> i32 {
        if self.shape != Shape::Rectangle || self.radius <= 0 {
            return 1;
        }
        let bounds = self.bounds();
        // Those have a pixel in their middle, unless they are the whole width.
        self.radius.saturating_mul(2).saturating_add(1).min(bounds.width).min(bounds.height)
    }

    /// The pixels along the edge of an upright rectangle with round corners.
    fn rounded(&self) -> Vec<(i32, i32)> {
        let Bounds { x, y, width, height } = self.bounds();
        let (right, bottom) = (x + width - 1, y + height - 1);
        let size = self.rounding();
        let half = size / 2;
        // The circle is pulled apart, and lines go between its parts.
        let apart = |at: i32, start: i32, end: i32| if 2 * at < size { start + at } else { end - (size - 1 - at) };
        let circle = shape::ellipse(Bounds { x: 0, y: 0, width: size, height: size });
        let mut points: Vec<_> =
            circle.into_iter().map(|at| (apart(at.0, x, right), apart(at.1, y, bottom))).collect();
        points.extend((x + half..=right - half).flat_map(|x| [(x, y), (x, bottom)]));
        points.extend((y + half..=bottom - half).flat_map(|y| [(x, y), (right, y)]));
        points.sort_unstable_by_key(|(x, y)| (*y, *x));
        points.dedup();
        points
    }

    /// The pixels along the edge of a turned shape, one after the other.
    fn turned_edge(&self) -> Vec<(i32, i32)> {
        let bounds = self.bounds();
        let (across, down) = (f64::from(bounds.width - 1) / 2.0, f64::from(bounds.height - 1) / 2.0);
        // Part of an ellipse around some point, from one angle to another.
        let arc = |middle: (f64, f64), reach: (f64, f64), start: f64, length: f64| {
            let steps = ((reach.0 + reach.1) * 2.0 * length).ceil().clamp(1.0, MAX_STEPS) as i32;
            (0..=steps).map(move |step| {
                let (sin, cos) = (start + length * f64::from(step) / f64::from(steps)).sin_cos();
                (middle.0 + reach.0 * cos, middle.1 + reach.1 * sin)
            })
        };
        let size = self.rounding();
        let is_round = self.shape == Shape::Ellipse || size > 1;
        let edge: Vec<(f64, f64)> = if self.shape == Shape::Ellipse {
            arc((0.0, 0.0), (across, down), 0.0, TAU).collect()
        } else {
            let radius = f64::from(size - 1) / 2.0;
            let (x, y) = (across - radius, down - radius);
            let corners = [(x, y), (-x, y), (-x, -y), (x, -y)];
            let quarters = (0..).map(|quarter| f64::from(quarter) * FRAC_PI_2);
            let arcs = corners.into_iter().zip(quarters);
            arcs.flat_map(|(corner, start)| arc(corner, (radius, radius), start, FRAC_PI_2)).collect()
        };
        let middle = self.middle();
        let mut points: Vec<_> = edge
            .into_iter()
            .map(|at| turned(at, self.angle))
            .map(|(x, y)| (round(middle.0 + x), round(middle.1 + y)))
            .collect();
        points.dedup();
        let path = around(&points);
        // The corners of a plain rectangle are meant to be there.
        if is_round { without_steps(path) } else { path }
    }
}

/// Turns something around (0, 0), counterclockwise on a canvas where y goes down.
fn turned((x, y): (f64, f64), degrees: f64) -> (f64, f64) {
    let (sin, cos) = degrees.to_radians().sin_cos();
    (x * cos + y * sin, y * cos - x * sin)
}

/// Halves always go the same way, so that both sides of a shape match. Turning
/// may leave them a tiny bit off.
fn round(at: f64) -> i32 {
    (at + 0.5 + 1e-6).floor() as i32
}

/// A closed path without the corners of steps, one pixel thin. It goes around
/// the middle from the right to the bottom.
fn without_steps(path: Vec<(i32, i32)>) -> Vec<(i32, i32)> {
    // Steps have a corner on either side. Without the inner one, the shape stays
    // as large as it is.
    let inner = |before: (i32, i32), at: (i32, i32), after: (i32, i32)| {
        (at.0 - before.0) * (after.1 - at.1) < (at.1 - before.1) * (after.0 - at.0)
    };
    let path = without(path, |before, at, after| is_corner(before, at, after) && inner(before, at, after));
    without(path, is_corner)
}

/// Leaves out some of the pixels of a closed path, going by the ones before and
/// after them.
fn without(
    path: Vec<(i32, i32)>,
    leaves: impl Fn((i32, i32), (i32, i32), (i32, i32)) -> bool,
) -> Vec<(i32, i32)> {
    let mut left: Vec<(i32, i32)> = Vec::with_capacity(path.len());
    for at in path {
        if let [.., before, last] = left[..]
            && leaves(before, last, at)
        {
            left.pop();
        }
        left.push(at);
    }
    // Where it closes.
    if let [first, second, .., before, last] = left[..] {
        if leaves(before, last, first) {
            left.pop();
        } else if leaves(last, first, second) {
            left.remove(0);
        }
    }
    left
}

/// What is inside of an edge that has two sides in each row at most.
pub(crate) fn rows(edge: impl IntoIterator<Item = (i32, i32)>) -> Vec<Bounds> {
    let mut rows = std::collections::BTreeMap::new();
    for (x, y) in edge {
        let (start, end) = rows.entry(y).or_insert((x, x));
        (*start, *end) = ((*start).min(x), (*end).max(x));
    }
    rows.into_iter().map(|(y, (start, end))| Bounds::around((start, y), (end, y))).collect()
}

impl Document {
    /// The same as [`Self::draw_shape`] for one that may be turned or have round
    /// corners.
    pub fn draw_figure(&mut self, figure: &Figure, size: i32, filled: bool, pixel: Pixel) {
        let turned = figure.is_turned();
        if !turned && figure.rounding() < 2 {
            return self.draw_shape(figure.shape, figure.from, figure.to, size, filled, pixel);
        }
        let edge = if turned { figure.turned_edge() } else { figure.rounded() };
        if filled {
            self.start_pattern(figure.from);
            for row in rows(edge) {
                self.fill(row, pixel);
            }
            return;
        }
        let path = if turned { self.path(edge, size) } else { self.path_around(edge, size) };
        for (x, y) in path {
            self.stamp(x, y, size, pixel);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    const RED: Pixel = [255, 0, 0, 255];

    fn drawing(figure: &Figure, filled: bool) -> Vec<String> {
        let mut doc = Document::new(9, 9);
        doc.draw_figure(figure, 1, filled, RED);
        let cel = doc.active_cel();
        let dot = |x, y| if cel.get(x, y) == Some(RED) { '#' } else { '.' };
        (0..9).map(|y| (0..9).map(|x| dot(x, y)).collect()).collect()
    }

    fn rectangle(from: (i32, i32), to: (i32, i32)) -> Figure {
        Figure::new(Shape::Rectangle, from, to)
    }

    #[test]
    fn rounded_corners() {
        let figure = |radius| Figure { radius, ..rectangle((7, 6), (1, 1)) };
        let empty = ".........";
        assert_eq!(
            drawing(&figure(1), false),
            [empty, "..#####..", ".#.....#.", ".#.....#.", ".#.....#.", ".#.....#.", "..#####..", empty, empty]
        );
        assert_eq!(
            drawing(&figure(2), true),
            [empty, "..#####..", ".#######.", ".#######.", ".#######.", ".#######.", "..#####..", empty, empty]
        );
        // As round as it gets.
        for size in 3..9 {
            let to = (size - 1, size - 1);
            let circle = drawing(&Figure::new(Shape::Ellipse, (0, 0), to), false);
            assert_eq!(drawing(&Figure { radius: 99, ..rectangle((0, 0), to) }, false), circle);
        }
        for figure in [rectangle((1, 1), (2, 7)), rectangle((3, 3), (3, 3))] {
            assert_eq!(drawing(&Figure { radius: 4, ..figure }, false), drawing(&figure, false));
        }
    }

    #[test]
    fn quarter_turns_swap_the_sides() {
        for radius in [0, 1, 3] {
            // The middle is on a pixel, or on a corner between four of them.
            for (from, to, other) in [((1, 2), (7, 6), ((2, 1), (6, 7))), ((1, 2), (6, 5), ((2, 1), (5, 6)))] {
                let upright = Figure { radius, ..rectangle(from, to) };
                let expected = Figure { radius, ..rectangle(other.0, other.1) };
                for angle in [90.0, -90.0, 270.0] {
                    assert_eq!(drawing(&Figure { angle, ..upright }, true), drawing(&expected, true));
                    assert_eq!(drawing(&Figure { angle, ..upright }, false), drawing(&expected, false));
                }
                assert_eq!(drawing(&Figure { angle: 180.0, ..upright }, false), drawing(&upright, false));
            }
        }
    }

    #[test]
    fn turning_goes_counterclockwise() {
        let flat = Figure { angle: 45.0, ..rectangle((1, 4), (7, 4)) };
        let rows = drawing(&flat, false);
        assert_eq!((rows[2].find('#'), rows[6].find('#')), (Some(6), Some(2)));
    }

    #[test]
    fn turned_edges_are_closed() {
        for shape in [Shape::Rectangle, Shape::Ellipse] {
            for (width, height) in [(0, 0), (1, 5), (9, 0), (12, 5), (13, 13), (30, 8)] {
                for (angle, radius) in (0..36).flat_map(|i| [(i, 0), (i, 3)]) {
                    let figure =
                        Figure { angle: f64::from(angle * 10 + 1), radius, ..Figure::new(shape, (-3, 4), (width - 3, height + 4)) };
                    let edge = figure.turned_edge();
                    let pairs = edge.iter().zip(edge.iter().cycle().skip(1));
                    for (a, b) in pairs {
                        assert!((a.0 - b.0).abs() <= 1 && (a.1 - b.1).abs() <= 1, "{figure:?}");
                    }
                    // What is filled has no holes, and its edge is the outline.
                    let inside: HashSet<_> = rows(edge.iter().copied())
                        .iter()
                        .flat_map(|row| (row.x..row.x + row.width).map(|x| (x, row.y)))
                        .collect();
                    assert!(edge.iter().all(|at| inside.contains(at)));
                }
            }
        }
    }

    #[test]
    fn pulling_the_corner_of_a_turned_one() {
        let start = Figure { angle: 33.0, ..rectangle((2, 3), (11, 8)) };
        let mut figure = start;
        figure.pull_corner(start.corner(), false);
        assert_eq!(figure, start);
        figure.pull_corner((start.corner().0 + 4.0, start.corner().1 - 3.0), false);
        assert_eq!(figure.middle(), start.middle());
        assert_ne!(figure, start);
        // Keeping it even does not have it wander off.
        for _ in 0..5 {
            figure.pull_corner((14.0, 6.0), true);
            assert_eq!(figure.bounds().width, figure.bounds().height);
            let (middle, before) = (figure.middle(), start.middle());
            assert!((middle.0 - before.0).abs() <= 0.5 && (middle.1 - before.1).abs() <= 0.5);
        }
    }
}
