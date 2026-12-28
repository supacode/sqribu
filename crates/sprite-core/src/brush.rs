//! The brushes that need nothing but a size, and an angle for some.

use std::collections::HashSet;

use crate::{Bounds, Selection, shape};

/// Largest width of a brush.
pub const MAX_BRUSH: i32 = 64;

/// What a brush looks like, at any size.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Brush {
    #[default]
    Square,
    Round,
    /// One pixel thin, and as long as the size says.
    Line,
}

/// A brush, turned counterclockwise by an angle in degrees.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Turned {
    pub(crate) brush: Brush,
    pub(crate) angle: i32,
}

impl Turned {
    /// Whether it is as wide everywhere, and covers whole rows and columns.
    pub(crate) fn is_upright_square(self) -> bool {
        self.brush == Brush::Square && self.angle.rem_euclid(90) == 0
    }

    /// What a brush of that `size` covers at a position, in as few parts as
    /// that takes.
    pub(crate) fn parts(self, (x, y): (i32, i32), size: i32) -> Vec<Bounds> {
        let square = Bounds {
            x: x - size / 2,
            y: y - size / 2,
            width: size,
            height: size,
        };
        match self.brush {
            // There is nothing to round off on the smallest ones.
            _ if size < 2 => vec![square],
            Brush::Round if size > 2 => filled_ellipse(square),
            Brush::Line => self.thin_line((x, y), size),
            Brush::Square if !self.is_upright_square() => self.turned_square((x, y), size),
            _ => vec![square],
        }
    }

    /// The sides of a line go this far to the right and down. A negative one
    /// goes up.
    fn reach(self, size: i32) -> (i32, i32) {
        let angle = f64::from(self.angle.rem_euclid(180)).to_radians();
        let length = f64::from(size - 1);
        let (right, up) = ((length * angle.cos()).round() as i32, (length * angle.sin()).round() as i32);
        // From left to right.
        if right < 0 { (-right, up) } else { (right, -up) }
    }

    fn thin_line(self, (x, y): (i32, i32), size: i32) -> Vec<Bounds> {
        let (right, down) = self.reach(size);
        // Like squares of an even size, one more to the left and to the top.
        let left = x - (right + 1) / 2;
        let top = y - (down.abs() + 1) / 2;
        let start = if down < 0 { top - down } else { top };
        let mut rows: Vec<Bounds> = Vec::new();
        for (x, y) in shape::line((left, start), (left + right, start + down)) {
            match rows.last_mut().filter(|row| row.y == y) {
                // It never goes back to the left.
                Some(row) => row.width = x - row.x + 1,
                None => rows.push(Bounds { x, y, width: 1, height: 1 }),
            }
        }
        rows
    }

    /// Has the pixels whose middle is inside.
    fn turned_square(self, (x, y): (i32, i32), size: i32) -> Vec<Bounds> {
        let (sin, cos) = f64::from(self.angle).to_radians().sin_cos();
        let half = f64::from(size) / 2.0 + 1e-6;
        // The middle of an even one is between pixels.
        let shift = if size % 2 == 0 { 0.5 } else { 0.0 };
        let inside = |across: i32, down: i32| {
            let (across, down) = (f64::from(across) + shift, f64::from(down) + shift);
            (across * cos - down * sin).abs() <= half && (across * sin + down * cos).abs() <= half
        };
        let reach = -size..=size;
        let rows = reach.clone().filter_map(|down| {
            let first = reach.clone().find(|across| inside(*across, down))?;
            let last = reach.clone().rfind(|across| inside(*across, down))?;
            Some(Bounds { x: x + first, y: y + down, width: last - first + 1, height: 1 })
        });
        rows.collect()
    }

    /// The same as a selection.
    pub(crate) fn shape(self, at: (i32, i32), size: i32) -> Option<Selection> {
        let parts = self.parts(at, size);
        let start = parts.iter().map(|part| (part.x, part.y));
        let end = parts.iter().map(|part| (part.x + part.width - 1, part.y + part.height - 1));
        let start = start.reduce(|a, b| (a.0.min(b.0), a.1.min(b.1)))?;
        let end = end.reduce(|a, b| (a.0.max(b.0), a.1.max(b.1)))?;
        Selection::from_fn(Bounds::around(start, end), |x, y| {
            parts.iter().any(|part| part.contains(x, y))
        })
    }

    /// Where to stop between two positions so that there are no holes. A thin
    /// line that goes up would leave some on its way down, and the other way
    /// around, as pixels that only touch at their corners do.
    pub(crate) fn between(self, from: (i32, i32), to: (i32, i32), size: i32) -> Option<(i32, i32)> {
        if self.brush != Brush::Line {
            return None;
        }
        let (dx, dy) = (to.0 - from.0, to.1 - from.1);
        let (right, down) = self.reach(size);
        let crosses = dx * dy * right * down < 0;
        (dx.abs() == 1 && dy.abs() == 1 && crosses).then_some((to.0, from.1))
    }

    /// A path with all of those.
    pub(crate) fn along(self, path: Vec<(i32, i32)>, size: i32) -> Vec<(i32, i32)> {
        if self.brush != Brush::Line {
            return path;
        }
        let mut all = Vec::with_capacity(2 * path.len());
        for at in path {
            all.extend(all.last().and_then(|last| self.between(*last, at, size)));
            all.push(at);
        }
        all
    }

    /// The same for positions in any order.
    pub(crate) fn around(self, path: Vec<(i32, i32)>, size: i32) -> Vec<(i32, i32)> {
        if self.brush != Brush::Line {
            return path;
        }
        let known: HashSet<_> = path.iter().copied().collect();
        let next = known.iter().flat_map(|(x, y)| {
            let below = [(x - 1, y + 1), (x + 1, y + 1)].into_iter();
            below.filter(|to| known.contains(to)).map(|to| ((*x, *y), to))
        });
        let mut all: Vec<_> = next.filter_map(|(from, to)| self.between(from, to, size)).collect();
        all.extend(path);
        all
    }
}

/// The rows of the largest ellipse within `bounds`.
pub(crate) fn filled_ellipse(bounds: Bounds) -> Vec<Bounds> {
    let mut rows = vec![(i32::MAX, i32::MIN); bounds.height as usize];
    for (x, y) in shape::ellipse(bounds) {
        let (start, end) = &mut rows[(y - bounds.y) as usize];
        (*start, *end) = ((*start).min(x), (*end).max(x));
    }
    let rows = (bounds.y..).zip(rows);
    rows.map(|(y, (start, end))| Bounds::around((start, y), (end, y))).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn drawing(brush: Turned, path: &[(i32, i32)], size: i32) -> Vec<String> {
        let mut rows = vec![vec!['.'; 120]; 120];
        for part in path.iter().flat_map(|at| brush.parts(*at, size)) {
            for y in part.y..part.y + part.height {
                let start = (part.x + 60) as usize;
                rows[(y + 60) as usize][start..start + part.width as usize].fill('#');
            }
        }
        rows.into_iter().map(|row| row.into_iter().collect()).collect()
    }

    /// Without what is empty around it.
    fn trimmed(brush: Turned, size: i32) -> Vec<String> {
        let rows = drawing(brush, &[(0, 0)], size);
        let left = rows.iter().filter_map(|row| row.find('#')).min().unwrap();
        let right = rows.iter().filter_map(|row| row.rfind('#')).max().unwrap();
        let rows = rows.iter().filter(|row| row.contains('#'));
        rows.map(|row| row[left..=right].to_owned()).collect()
    }

    fn line(angle: i32) -> Turned {
        Turned { brush: Brush::Line, angle }
    }

    fn square(angle: i32) -> Turned {
        Turned { brush: Brush::Square, angle }
    }

    #[test]
    fn lines_at_different_angles() {
        assert_eq!(trimmed(line(0), 5), ["#####"]);
        assert_eq!(trimmed(line(90), 3), ["#"; 3]);
        // As long as the others, rather than with as many pixels.
        assert_eq!(trimmed(line(45), 4), ["..#", ".#.", "#.."]);
        assert_eq!(trimmed(line(-45), 4), ["#..", ".#.", "..#"]);
        assert_eq!(trimmed(line(20), 1), ["#"]);
        // Around the same middle as squares.
        for size in 1..9 {
            let square = square(0).parts((0, 0), size)[0];
            assert_eq!(line(0).parts((0, 0), size), [Bounds { y: 0, height: 1, ..square }]);
            // From the bottom to the top.
            assert_eq!(line(90).parts((0, 0), size).last().unwrap().y, square.y);
        }
        for angle in -180..180 {
            assert_eq!(line(angle).parts((3, 4), 20), line(angle + 180).parts((3, 4), 20));
        }
    }

    #[test]
    fn turned_squares() {
        assert_eq!(trimmed(square(45), 3), ["..#..", ".###.", "#####", ".###.", "..#.."]);
        for size in 1..20 {
            assert_eq!(trimmed(square(90), size), trimmed(square(0), size));
            for angle in 0..90 {
                assert_eq!(trimmed(square(angle), size), trimmed(square(angle - 90), size));
                let area: usize = trimmed(square(angle), size).iter().map(|row| row.matches('#').count()).sum();
                let right = (size * size) as usize;
                assert!(area.abs_diff(right) <= 2 + 2 * size as usize, "{size} {angle}: {area}");
            }
        }
    }

    #[test]
    fn strokes_with_a_thin_line_have_no_holes() {
        let ends = [(20, 0), (20, 7), (20, 20), (9, 20), (0, 20), (-9, 20), (-20, 20), (-20, 7)];
        for angle in (-90..90).step_by(5) {
            for size in [2, 3, 8, 15] {
                for end in ends {
                    let brush = line(angle);
                    let path = brush.along(shape::line((0, 0), end), size);
                    let rows = drawing(brush, &path, size);
                    let holes = rows.iter().any(|row| row.trim_matches('.').contains('.'));
                    assert!(!holes, "{angle} {size} {end:?}\n{}", rows.join("\n"));
                }
            }
        }
    }
}
