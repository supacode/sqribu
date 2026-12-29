//! Curves that say what each value of a channel turns into.

/// Points with a line through them, by their value before and after. There are
/// always at least two.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Curve {
    /// In order, no two with the same value before.
    points: Vec<(u8, u8)>,
    /// Whether the line is bent, rather than straight between the points.
    pub smooth: bool,
}

impl Default for Curve {
    fn default() -> Self {
        Self {
            points: vec![(0, 0), (255, 255)],
            smooth: false,
        }
    }
}

impl Curve {
    /// A straight one through at least one point.
    pub fn through(points: &[(u8, u8)]) -> Self {
        let mut curve = Self { points: Vec::new(), smooth: false };
        for point in points {
            curve.add(*point);
        }
        // A line has two ends.
        if let [(x, y)] = curve.points[..] {
            curve.add((if x == 255 { 0 } else { 255 }, y));
        }
        if curve.points.is_empty() { Self::default() } else { curve }
    }

    pub fn points(&self) -> &[(u8, u8)] {
        &self.points
    }

    /// Returns which one it is. Replaces one that is in the same place.
    pub fn add(&mut self, point: (u8, u8)) -> usize {
        let index = self.points.partition_point(|other| other.0 < point.0);
        if self.points.get(index).is_some_and(|other| other.0 == point.0) {
            self.points[index] = point;
        } else {
            self.points.insert(index, point);
        }
        index
    }

    /// Moves a point, which cannot get past its neighbours.
    pub fn move_point(&mut self, index: usize, (x, y): (u8, u8)) {
        let lowest = index.checked_sub(1).map_or(0, |before| self.points[before].0 + 1);
        let highest = self.points.get(index + 1).map_or(255, |after| after.0 - 1);
        self.points[index] = (x.clamp(lowest, highest), y);
    }

    pub fn can_remove(&self) -> bool {
        self.points.len() > 2
    }

    pub fn remove(&mut self, index: usize) {
        if self.can_remove() {
            self.points.remove(index);
        }
    }

    /// What every value turns into. Before the first point and after the last
    /// one it stays level.
    pub fn values(&self) -> [u8; 256] {
        let points: Vec<_> = self.points.iter().map(|(x, y)| (f64::from(*x), f64::from(*y))).collect();
        let slopes = if self.smooth { slopes(&points) } else { Vec::new() };
        std::array::from_fn(|value| {
            let value = value as f64;
            let after = points.partition_point(|point| point.0 <= value);
            if after == 0 || after == points.len() {
                return points[after.saturating_sub(1)].1 as u8;
            }
            let (from, to) = (points[after - 1], points[after]);
            let width = to.0 - from.0;
            let t = (value - from.0) / width;
            let result = if self.smooth {
                let (start, end) = (slopes[after - 1] * width, slopes[after] * width);
                let bend = |a: f64, b: f64| a * (1.0 - t) - b * t;
                let line = from.1 + (to.1 - from.1) * t * t * (3.0 - 2.0 * t);
                line + t * (1.0 - t) * bend(start, end)
            } else {
                from.1 + (to.1 - from.1) * t
            };
            result.round().clamp(0.0, 255.0) as u8
        })
    }
}

/// How steep a bent line is at each point, so that it never goes further up or
/// down than the points do (the method of Fritsch and Carlson).
fn slopes(points: &[(f64, f64)]) -> Vec<f64> {
    let steps: Vec<f64> = points.windows(2).map(|p| (p[1].1 - p[0].1) / (p[1].0 - p[0].0)).collect();
    let last = steps.len();
    let mut slopes: Vec<f64> = (0..=last)
        .map(|i| match i {
            0 => steps[0],
            i if i == last => steps[last - 1],
            i if steps[i - 1] * steps[i] <= 0.0 => 0.0,
            i => (steps[i - 1] + steps[i]) / 2.0,
        })
        .collect();
    for (i, step) in steps.iter().enumerate() {
        if *step == 0.0 {
            (slopes[i], slopes[i + 1]) = (0.0, 0.0);
            continue;
        }
        let (a, b) = (slopes[i] / step, slopes[i + 1] / step);
        let length = a.hypot(b);
        if length > 3.0 {
            slopes[i] = 3.0 * a / length * step;
            slopes[i + 1] = 3.0 * b / length * step;
        }
    }
    slopes
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn curves_through_points() {
        let curve = Curve::through(&[(255, 0), (0, 255), (255, 1)]);
        assert_eq!(curve.points(), [(0, 255), (255, 1)]);
        assert!(Curve::through(&[(9, 7)]).values().iter().all(|value| *value == 7));
        assert_eq!(Curve::through(&[]), Curve::default());
    }

    #[test]
    fn lines_go_through_their_points() {
        for smooth in [false, true] {
            let mut curve = Curve { smooth, ..Curve::default() };
            assert!(curve.values().iter().enumerate().all(|(i, value)| i == usize::from(*value)));
            assert_eq!(curve.add((100, 200)), 1);
            assert_eq!(curve.add((150, 200)), 2);
            assert_eq!(curve.add((150, 180)), 2);
            let values = curve.values();
            for (x, y) in curve.points() {
                assert_eq!(values[usize::from(*x)], *y);
            }
            assert!(values[..=100].is_sorted() && values[150..].is_sorted());
            assert!(values[100..=150].is_sorted_by(|a, b| a >= b));
        }
    }

    #[test]
    fn points_stay_in_order() {
        let mut curve = Curve::default();
        curve.move_point(0, (20, 40));
        curve.move_point(1, (3, 90));
        assert_eq!(curve.points(), [(20, 40), (21, 90)]);
        assert_eq!((curve.values()[0], curve.values()[255]), (40, 90));
        curve.remove(0);
        assert_eq!(curve.points().len(), 2);
        curve.add((10, 0));
        curve.remove(0);
        assert_eq!(curve.points(), [(20, 40), (21, 90)]);
    }
}
