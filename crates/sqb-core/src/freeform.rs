//! Drawing curves and shapes with any number of corners, and spraying.

use crate::{Bounds, Document, Pixel, document::is_corner, selecting::polygon, shape};

/// The finest that curves are followed, in steps.
const MAX_STEPS: i32 = 10_000;

impl Document {
    /// Draws lines from each point to the next and back to the first, as wide
    /// as a brush of that `size` makes them. If it is `filled`, it has what is
    /// inside instead, with lines of one pixel around it.
    pub fn draw_polygon(&mut self, corners: &[(i32, i32)], size: i32, filled: bool, pixel: Pixel) {
        if !filled {
            return self.outline(corners, size, pixel);
        }
        if let Some(first) = corners.first() {
            self.start_pattern(*first);
        }
        for part in self.polygon_parts(corners, size, filled) {
            self.fill(part, pixel);
        }
    }

    /// What [`Self::draw_polygon`] would cover, in pixels or tiles.
    pub fn polygon_preview(&self, corners: &[(i32, i32)], size: i32, filled: bool) -> Vec<Bounds> {
        self.covered(self.polygon_parts(corners, size, filled))
    }

    fn polygon_parts(&self, corners: &[(i32, i32)], size: i32, filled: bool) -> Vec<Bounds> {
        let Some(first) = corners.first() else {
            return Vec::new();
        };
        if filled {
            // Not only as far as it is on the sprite, as its mirror images may
            // be there.
            let (mut start, mut end) = (*first, *first);
            for (x, y) in corners {
                start = (start.0.min(*x), start.1.min(*y));
                end = (end.0.max(*x), end.1.max(*y));
            }
            return polygon(corners, Bounds::around(start, end));
        }
        self.stamps(around(corners), size)
    }

    /// Draws a curve between the first two points, bent towards the others, of
    /// which there may be up to two.
    pub fn draw_curve(&mut self, points: &[(i32, i32)], size: i32, pixel: Pixel) {
        for (x, y) in self.path(curve(points), size) {
            self.stamp(x, y, size, pixel);
        }
    }

    /// What [`Self::draw_curve`] would cover, in pixels or tiles.
    pub fn curve_preview(&self, points: &[(i32, i32)], size: i32) -> Vec<Bounds> {
        self.covered(self.stamps(curve(points), size))
    }

    fn stamps(&self, path: Vec<(i32, i32)>, size: i32) -> Vec<Bounds> {
        let path = self.path(path, size).into_iter();
        path.flat_map(|at| self.brush_parts(at, size)).collect()
    }

    /// Goes around a shape with the brush.
    pub(crate) fn outline(&mut self, corners: &[(i32, i32)], size: i32, pixel: Pixel) {
        for (x, y) in self.path(around(corners), size) {
            self.stamp(x, y, size, pixel);
        }
    }
}

/// The pixels from each corner to the next and back to the first. Those at the
/// corners come only once, as faint brushes would show.
pub(crate) fn around(corners: &[(i32, i32)]) -> Vec<(i32, i32)> {
    let next = corners.iter().cycle().skip(1);
    let lines = corners.iter().zip(next).flat_map(|(from, to)| shape::line(*from, *to));
    let mut pixels: Vec<_> = lines.collect();
    pixels.dedup();
    if pixels.len() > 1 && pixels.first() == pixels.last() {
        pixels.pop();
    }
    pixels
}

/// The pixels from each point to the next, without the corners of steps.
pub fn perfect_path(points: &[(i32, i32)]) -> Vec<(i32, i32)> {
    let mut path: Vec<(i32, i32)> = points.first().copied().into_iter().collect();
    for pair in points.windows(2) {
        for at in shape::line(pair[0], pair[1]).into_iter().skip(1) {
            if let [.., before, last] = path[..]
                && is_corner(before, last, at)
            {
                path.pop();
            }
            path.push(at);
        }
    }
    path
}

/// The pixels along a Bézier curve, one pixel thin everywhere. The ends come
/// first, then what it bends towards.
fn curve(points: &[(i32, i32)]) -> Vec<(i32, i32)> {
    let (start, end, first, second) = match *points {
        [] => return Vec::new(),
        [only] => return vec![only],
        [start, end] => return shape::line(start, end),
        // A single one bends both ends.
        [start, end, both] => (start, end, both, both),
        [start, end, first, second, ..] => (start, end, first, second),
    };
    let distance = |a: (i32, i32), b: (i32, i32)| (a.0 - b.0).abs().max((a.1 - b.1).abs());
    let length = distance(start, first) + distance(first, second) + distance(second, end);
    let steps = (2 * length).clamp(1, MAX_STEPS);
    let along = |t: f64, side: fn((i32, i32)) -> i32| {
        let [a, b, c, d] = [start, first, second, end].map(|point| f64::from(side(point)));
        let u = 1.0 - t;
        (u * u * u * a + 3.0 * u * u * t * b + 3.0 * u * t * t * c + t * t * t * d).round() as i32
    };
    let mut path = vec![start];
    for step in 1..=steps {
        let t = f64::from(step) / f64::from(steps);
        let to = (along(t, |point| point.0), along(t, |point| point.1));
        for at in shape::line(path[path.len() - 1], to).into_iter().skip(1) {
            if let [.., before, last] = path[..]
                && is_corner(before, last, at)
            {
                path.pop();
            }
            path.push(at);
        }
    }
    path
}

/// Scatters drops around a position, more of them close to it.
#[derive(Clone, Debug)]
pub struct Spray {
    /// For the next random number. Never 0.
    random: u64,
    /// Part of a drop that is still to come.
    rest: f32,
}

impl Default for Spray {
    fn default() -> Self {
        Self {
            random: 0x9E37_79B9_7F4A_7C15,
            rest: 0.0,
        }
    }
}

impl Spray {
    /// Begins with a drop, even if it is let go at once.
    pub fn start(&mut self) {
        self.rest = 1.0;
    }

    /// Where drops land on the way between two positions, on average `amount`
    /// of them.
    pub fn drops(&mut self, from: (i32, i32), to: (i32, i32), radius: i32, amount: f32) -> Vec<(i32, i32)> {
        self.rest += amount.max(0.0);
        let count = self.rest.floor();
        self.rest -= count;
        let drop = |_| {
            let (way, angle) = (self.next(), self.next() * std::f64::consts::TAU);
            let out = self.next() * f64::from(radius);
            let along = |from: i32, to: i32| f64::from(from) + f64::from(to - from) * way;
            let (x, y) = (along(from.0, to.0), along(from.1, to.1));
            ((x + out * angle.cos()).round() as i32, (y + out * angle.sin()).round() as i32)
        };
        (0..count as usize).map(drop).collect()
    }

    /// A number from 0 up to 1, by George Marsaglia's xorshift.
    fn next(&mut self) -> f64 {
        self.random ^= self.random << 13;
        self.random ^= self.random >> 7;
        self.random ^= self.random << 17;
        (self.random >> 11) as f64 / (1_u64 << 53) as f64
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Brush, Symmetry, Tiled};

    const RED: Pixel = [255, 0, 0, 255];

    fn painted(doc: &Document) -> Vec<(i32, i32)> {
        let (width, height) = (doc.sprite().width() as i32, doc.sprite().height() as i32);
        let all = (0..height).flat_map(|y| (0..width).map(move |x| (x, y)));
        all.filter(|(x, y)| doc.active_cel().get(*x, *y) == Some(RED)).collect()
    }

    #[test]
    fn paths_leave_out_corners() {
        assert_eq!(perfect_path(&[(1, 1), (2, 1), (2, 2)]), [(1, 1), (2, 2)]);
        assert_eq!(perfect_path(&[(1, 1), (1, 1)]), [(1, 1)]);
        assert_eq!(perfect_path(&[(0, 0), (2, 0), (2, 2)]), [(0, 0), (1, 0), (2, 1), (2, 2)]);
        assert!(perfect_path(&[]).is_empty());
    }

    #[test]
    fn curves_are_thin_and_reach_their_ends() {
        let all = [
            vec![(0, 0), (30, 0), (15, 30)],
            vec![(0, 0), (30, 5), (0, 30), (30, -20)],
            vec![(3, 3), (3, 3), (20, 9), (-4, 30)],
            vec![(9, 2), (1, 40), (60, 60), (-60, 0)],
        ];
        for points in all {
            let path = curve(&points);
            assert_eq!((path[0], path[path.len() - 1]), (points[0], points[1]));
            for pair in path.windows(2) {
                let step = ((pair[0].0 - pair[1].0).abs(), (pair[0].1 - pair[1].1).abs());
                assert!(step.0.max(step.1) == 1, "{pair:?}");
            }
            assert!(path.windows(3).all(|p| !is_corner(p[0], p[1], p[2])));
        }
        // Halfway it is at three quarters of what bends it.
        assert!(curve(&[(0, 0), (40, 0), (20, 20)]).contains(&(20, 15)));
    }

    #[test]
    fn curves_with_fewer_points() {
        assert_eq!(curve(&[]), []);
        assert_eq!(curve(&[(2, 3)]), [(2, 3)]);
        assert_eq!(curve(&[(0, 0), (3, 0)]), [(0, 0), (1, 0), (2, 0), (3, 0)]);
        // Bent towards its own end, it stays straight.
        assert_eq!(curve(&[(0, 0), (3, 0), (3, 0)]), [(0, 0), (1, 0), (2, 0), (3, 0)]);
        assert_eq!(curve(&[(5, 5), (5, 5), (5, 5), (5, 5)]), [(5, 5)]);
    }

    #[test]
    fn polygons_are_filled_or_outlined() {
        let square = [(1, 1), (6, 1), (6, 6), (1, 6)];
        let mut doc = Document::new(8, 8);
        doc.draw_polygon(&square, 5, true, RED);
        doc.commit();
        assert_eq!(painted(&doc).len(), 36);
        doc.undo();
        doc.draw_polygon(&square, 1, false, RED);
        assert_eq!(painted(&doc).len(), 20);
        doc.cancel_stroke();
        doc.draw_polygon(&[(3, 3)], 1, false, RED);
        assert_eq!(painted(&doc), [(3, 3)]);
    }

    #[test]
    fn previews_show_what_will_be_drawn() {
        let corners = [(1, 1), (9, 3), (4, 9), (-3, 5)];
        let mirrored = Symmetry { left_right: true, center: Some((5, 8)), ..Default::default() };
        let tiled = Tiled { x: true, y: true };
        for (symmetry, tiled) in [
            (Symmetry::default(), Tiled::default()),
            (mirrored, Tiled::default()),
            (Symmetry::default(), tiled),
        ] {
            for (size, filled, curved) in [(1, true, false), (3, false, false), (1, false, true), (4, false, true)] {
                let mut doc = Document::new(8, 8);
                doc.set_brush(Brush::Round);
                doc.set_symmetry(symmetry);
                doc.set_tiled(tiled);
                doc.select(doc.rectangle((0, 1), (6, 6)));
                let parts = if curved {
                    doc.curve_preview(&corners, size)
                } else {
                    doc.polygon_preview(&corners, size, filled)
                };
                if curved {
                    doc.draw_curve(&corners, size, RED);
                } else {
                    doc.draw_polygon(&corners, size, filled, RED);
                }
                let mut shown: Vec<_> = parts
                    .iter()
                    .flat_map(|part| (part.x..part.x + part.width).map(|x| (x, part.y)))
                    .collect();
                shown.sort_by_key(|(x, y)| (*y, *x));
                assert_eq!(shown, painted(&doc));
                assert!(!shown.is_empty());
            }
        }
    }

    #[test]
    fn drops_stay_within_the_radius() {
        let mut spray = Spray::default();
        spray.start();
        assert_eq!(spray.drops((4, 4), (4, 4), 0, 0.0), [(4, 4)]);
        // Parts of drops add up.
        let count: usize = (0..100).map(|_| spray.drops((0, 0), (0, 0), 5, 0.25).len()).sum();
        assert_eq!(count, 25);

        let drops = spray.drops((0, 0), (0, 0), 10, 4000.0);
        let near = |radius: i32| drops.iter().filter(|(x, y)| x * x + y * y <= radius * radius).count();
        assert_eq!(near(11), 4000);
        // As many in the inner half as outside of it.
        assert!((1700..2300).contains(&near(5)), "{}", near(5));
        let sides = drops.iter().filter(|(x, _)| *x > 0).count();
        assert!((1600..2100).contains(&sides), "{sides}");
        // All along the way.
        let along = spray.drops((0, 0), (100, 0), 1, 1000.0);
        assert!(along.iter().any(|(x, _)| *x < 10) && along.iter().any(|(x, _)| *x > 90));
    }
}
