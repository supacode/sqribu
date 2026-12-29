use std::cmp::Ordering;

use crate::Bounds;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shape {
    Line,
    Rectangle,
    Ellipse,
}

impl Shape {
    /// The end closest to `to` that makes a square, a circle, or a line with
    /// even steps: straight, diagonal, or two pixels at a time.
    pub fn constrain(self, from: (i32, i32), to: (i32, i32)) -> (i32, i32) {
        let (dx, dy) = (to.0 - from.0, to.1 - from.1);
        let (long, short) = (dx.abs().max(dy.abs()), dx.abs().min(dy.abs()));
        let (long, short) = if self != Self::Line || 4 * short >= 3 * long {
            (long, long)
        } else if 4 * short < long {
            (long, 0)
        } else {
            (long / 2 * 2 + 1, long / 2)
        };
        let (x, y) = if dx.abs() >= dy.abs() { (long, short) } else { (short, long) };
        let sign = |d: i32| if d < 0 { -1 } else { 1 };
        (from.0 + x * sign(dx), from.1 + y * sign(dy))
    }

    /// The other end of one with `middle` in its middle. For lines from
    /// [`Self::constrain`], `even` keeps the steps like that all the way.
    pub fn opposite(self, middle: (i32, i32), end: (i32, i32), even: bool) -> (i32, i32) {
        let (mut dx, mut dy) = (end.0 - middle.0, end.1 - middle.1);
        if even && self == Self::Line && dx != 0 && dy != 0 {
            // Two pixels at a time, the middle one is already half of a step.
            match dx.abs().cmp(&dy.abs()) {
                Ordering::Greater => dx -= dx.signum(),
                Ordering::Less => dy -= dy.signum(),
                Ordering::Equal => {}
            }
        }
        (middle.0 - dx, middle.1 - dy)
    }
}

/// The pixels between two points, both included.
pub(crate) fn line(from: (i32, i32), to: (i32, i32)) -> Vec<(i32, i32)> {
    let (mut x, mut y) = from;
    let (dx, dy) = ((to.0 - x).abs(), -(to.1 - y).abs());
    let (step_x, step_y) = ((to.0 - x).signum(), (to.1 - y).signum());
    let mut error = dx + dy;
    let mut points = vec![from];
    while (x, y) != to {
        let doubled = 2 * error;
        if doubled >= dy {
            error += dy;
            x += step_x;
        }
        if doubled <= dx {
            error += dx;
            y += step_y;
        }
        points.push((x, y));
    }
    points
}

/// The pixels along the edge of the largest ellipse within `bounds`. Some come
/// up more than once.
///
/// This is `plotEllipseRect` from Alois Zingl's "A Rasterizing Algorithm for
/// Drawing Curves", which also gets even widths and heights right.
pub(crate) fn ellipse(bounds: Bounds) -> Vec<(i32, i32)> {
    let (mut left, mut right) = (bounds.x, bounds.x + bounds.width - 1);
    let (a, b) = (i64::from(bounds.width) - 1, i64::from(bounds.height) - 1);
    let odd = b & 1;
    let mut dx = 4 * (1 - a) * b * b;
    let mut dy = 4 * (odd + 1) * a * a;
    let mut error = dx + dy + odd * a * a;
    let mut below = bounds.y + bounds.height / 2;
    let mut above = below - odd as i32;

    let mut points = Vec::new();
    while left <= right {
        points.extend([(right, below), (left, below), (left, above), (right, above)]);
        let doubled = 2 * error;
        if doubled <= dy {
            below += 1;
            above -= 1;
            dy += 8 * a * a;
            error += dy;
        }
        if doubled >= dx || 2 * error > dy {
            left += 1;
            right -= 1;
            dx += 8 * b * b;
            error += dx;
        }
    }
    // Very narrow ones end too early.
    while below - above < bounds.height {
        points.extend([(left - 1, below), (right + 1, below)]);
        points.extend([(left - 1, above), (right + 1, above)]);
        below += 1;
        above -= 1;
    }
    points.retain(|(x, y)| bounds.contains(*x, *y));
    points
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn ellipses_fill_their_bounds_without_gaps() {
        for width in 1..=24 {
            for height in 1..=24 {
                let bounds = Bounds {
                    x: -3,
                    y: 5,
                    width,
                    height,
                };
                let points: HashSet<_> = ellipse(bounds).into_iter().collect();
                let size = format!("{width}x{height}");
                let (right, bottom) = (bounds.x + width - 1, bounds.y + height - 1);
                assert!(points.iter().any(|p| p.0 == bounds.x), "{size}");
                assert!(points.iter().any(|p| p.1 == bounds.y), "{size}");
                for &(x, y) in &points {
                    let mirrored = (bounds.x + right - x, bounds.y + bottom - y);
                    assert!(points.contains(&(mirrored.0, y)), "{size}");
                    assert!(points.contains(&(x, mirrored.1)), "{size}");
                }
                // Everything can be reached from anywhere.
                let mut left = points.clone();
                let mut stack = vec![*points.iter().next().unwrap()];
                while let Some((x, y)) = stack.pop() {
                    if left.remove(&(x, y)) {
                        let near = (-1..=1).flat_map(|dy| (-1..=1).map(move |dx| (dx, dy)));
                        stack.extend(near.map(|(dx, dy)| (x + dx, y + dy)));
                    }
                }
                assert!(left.is_empty(), "{size}");
            }
        }
    }

    #[test]
    fn small_circle() {
        let points: HashSet<_> = ellipse(Bounds::around((0, 0), (4, 4))).into_iter().collect();
        let rows: Vec<String> = (0..5)
            .map(|y| (0..5).map(|x| if points.contains(&(x, y)) { '#' } else { '.' }).collect())
            .collect();
        assert_eq!(rows, [".###.", "#...#", "#...#", "#...#", ".###."]);
    }

    #[test]
    fn constraining() {
        let to = |shape: Shape, to| shape.constrain((10, 10), to);
        assert_eq!(to(Shape::Rectangle, (15, 8)), (15, 5));
        assert_eq!(to(Shape::Ellipse, (4, 10)), (4, 16));
        assert_eq!(to(Shape::Line, (20, 11)), (20, 10));
        assert_eq!(to(Shape::Line, (11, 1)), (10, 1));
        assert_eq!(to(Shape::Line, (19, 2)), (19, 1));
        assert_eq!(to(Shape::Line, (20, 15)), (21, 15));
        assert_eq!(to(Shape::Line, (10, 10)), (10, 10));
    }

    #[test]
    fn around_a_middle() {
        assert_eq!(Shape::Rectangle.opposite((10, 10), (13, 8), true), (7, 12));
        assert_eq!(Shape::Line.opposite((10, 10), (17, 12), false), (3, 8));
        for end in [(19, 14), (2, 13), (13, 3), (15, 15), (10, 4)] {
            let end = Shape::Line.constrain((10, 10), end);
            let start = Shape::Line.opposite((10, 10), end, true);
            assert_eq!(Shape::Line.constrain(start, end), end);
            assert!(line(start, end).contains(&(10, 10)));
        }
    }
}
