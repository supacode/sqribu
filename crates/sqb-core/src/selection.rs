use crate::{Bounds, Transform};

/// How a new selection goes together with the one that is there.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Combine {
    #[default]
    Replace,
    Add,
    Subtract,
    Intersect,
}

/// The pixels that are selected. Never empty; no selection is `None`. Parts of
/// it may lie outside the sprite, after moving it there.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Selection {
    /// As small as possible.
    bounds: Bounds,
    /// Rows from top to bottom.
    mask: Vec<bool>,
}

impl Selection {
    /// How much memory the mask takes.
    pub(crate) fn bytes(&self) -> usize {
        self.mask.len()
    }

    pub fn rect(bounds: Bounds) -> Option<Self> {
        Self::from_fn(bounds, |_, _| true)
    }

    /// The pixels within `bounds` that `selected` returns true for.
    pub fn from_fn(bounds: Bounds, selected: impl Fn(i32, i32) -> bool) -> Option<Self> {
        if bounds.is_empty() {
            return None;
        }
        let rows = bounds.y..bounds.y + bounds.height;
        let mask = rows.flat_map(|y| (bounds.x..bounds.x + bounds.width).map(move |x| (x, y)));
        let mask = mask.map(|(x, y)| selected(x, y)).collect();
        Self { bounds, mask }.trimmed()
    }

    /// The pixels within `bounds` that are part of any of the `rows`, which are
    /// one pixel high.
    pub(crate) fn from_rows(bounds: Bounds, rows: Vec<Bounds>) -> Option<Self> {
        if bounds.is_empty() {
            return None;
        }
        let mut mask = vec![false; bounds.width as usize * bounds.height as usize];
        for row in rows {
            let row = row.intersection(bounds);
            if !row.is_empty() {
                let start = (row.y - bounds.y) as usize * bounds.width as usize;
                let start = start + (row.x - bounds.x) as usize;
                mask[start..start + row.width as usize].fill(true);
            }
        }
        Self { bounds, mask }.trimmed()
    }

    /// The part within `bounds` of a mask with rows of `width`, that starts at 0, 0.
    pub(crate) fn from_grid(bounds: Bounds, mask: &[bool], width: i32) -> Option<Self> {
        if bounds.is_empty() {
            return None;
        }
        let rows = mask.chunks(width as usize).skip(bounds.y as usize).take(bounds.height as usize);
        let columns = bounds.x as usize..(bounds.x + bounds.width) as usize;
        let mask = rows.flat_map(|row| &row[columns.clone()]).copied().collect();
        Self { bounds, mask }.trimmed()
    }

    fn trimmed(self) -> Option<Self> {
        let width = self.bounds.width as usize;
        let rows = || self.mask.chunks(width);
        let top = rows().position(|row| row.contains(&true))?;
        let bottom = rows().rposition(|row| row.contains(&true))?;
        let left = rows().filter_map(|row| row.iter().position(|on| *on)).min()?;
        let right = rows().filter_map(|row| row.iter().rposition(|on| *on)).max()?;
        let bounds = Bounds {
            x: self.bounds.x + left as i32,
            y: self.bounds.y + top as i32,
            width: (right - left + 1) as i32,
            height: (bottom - top + 1) as i32,
        };
        if bounds == self.bounds {
            return Some(self);
        }
        let rows = rows().skip(top).take(bottom - top + 1);
        let mask = rows.flat_map(|row| &row[left..=right]).copied().collect();
        Some(Self { bounds, mask })
    }

    pub fn bounds(&self) -> Bounds {
        self.bounds
    }

    pub fn contains(&self, x: i32, y: i32) -> bool {
        self.bounds.contains(x, y) && {
            let (x, y) = (x - self.bounds.x, y - self.bounds.y);
            self.mask[y as usize * self.bounds.width as usize + x as usize]
        }
    }

    /// Every selected pixel, in rows from top to bottom.
    pub fn pixels(&self) -> impl Iterator<Item = (i32, i32)> {
        let Bounds { x, y, width, .. } = self.bounds;
        let selected = self.mask.iter().enumerate().filter(|(_, on)| **on);
        selected.map(move |(i, _)| (x + i as i32 % width, y + i as i32 / width))
    }

    /// The same shape with its top left corner somewhere else.
    pub fn at(&self, (x, y): (i32, i32)) -> Self {
        Self {
            bounds: Bounds { x, y, ..self.bounds },
            mask: self.mask.clone(),
        }
    }

    /// Flipped or turned around its middle.
    pub(crate) fn transformed(&self, transform: Transform) -> Option<Self> {
        let old = self.bounds;
        let new = transform.bounds(old);
        Self::from_fn(new, |x, y| {
            let at = (x - new.x, y - new.y);
            let (x, y) = transform.source(at, (old.width, old.height));
            self.contains(old.x + x, old.y + y)
        })
    }

    /// With `width`×`height` pixels for each of its own.
    pub(crate) fn scaled(&self, (width, height): (i32, i32)) -> Self {
        if (width, height) == (1, 1) {
            return self.clone();
        }
        let bounds = Bounds {
            x: self.bounds.x * width,
            y: self.bounds.y * height,
            width: self.bounds.width * width,
            height: self.bounds.height * height,
        };
        let rows = self.mask.chunks(self.bounds.width as usize);
        let rows = rows.flat_map(|row| std::iter::repeat_n(row, height as usize));
        let mask = rows.flat_map(|row| {
            row.iter().flat_map(|on| std::iter::repeat_n(*on, width as usize))
        });
        Self {
            bounds,
            mask: mask.collect(),
        }
    }

    /// What is selected after making the selection `new` while there was `old`.
    pub fn combine(old: Option<&Self>, new: Option<Self>, how: Combine) -> Option<Self> {
        let (Some(old), Some(new)) = (old, &new) else {
            return match how {
                Combine::Replace => new,
                Combine::Add => new.or_else(|| old.cloned()),
                Combine::Subtract => old.cloned(),
                Combine::Intersect => None,
            };
        };
        match how {
            Combine::Replace => Some(new.clone()),
            Combine::Add => {
                let (a, b) = (old.bounds, new.bounds);
                let last = |b: Bounds| (b.x + b.width - 1, b.y + b.height - 1);
                let (a_end, b_end) = (last(a), last(b));
                let start = (a.x.min(b.x), a.y.min(b.y));
                let end = (a_end.0.max(b_end.0), a_end.1.max(b_end.1));
                Self::from_fn(Bounds::around(start, end), |x, y| {
                    old.contains(x, y) || new.contains(x, y)
                })
            }
            Combine::Subtract => {
                Self::from_fn(old.bounds, |x, y| old.contains(x, y) && !new.contains(x, y))
            }
            Combine::Intersect => {
                Self::from_fn(old.bounds, |x, y| old.contains(x, y) && new.contains(x, y))
            }
        }
    }

    /// The lines around it, each as long as possible, as pairs of corners of
    /// pixels.
    pub fn outline(&self) -> Vec<[(i32, i32); 2]> {
        let Bounds {
            x: left,
            y: top,
            width,
            ..
        } = self.bounds;
        let mut lines = Vec::new();
        let empty = vec![false; width as usize];
        let rows = || self.mask.chunks(width as usize).chain([&empty[..]]);
        // Which way it changes matters: touching corners must not join up.
        let change = |on: bool, before: bool| i32::from(on) - i32::from(before);
        // For each column, which way it changes there and since which row.
        let mut upright = vec![(0, top); width as usize + 1];
        let mut above = &empty[..];
        for (y, row) in (top..).zip(rows()) {
            // Large areas have many rows that are the same.
            if row == above {
                continue;
            }
            let mut across = (0, left);
            for (i, x) in (0..=width as usize).zip(left..) {
                let on = |row: &[bool], i: usize| row.get(i).copied().unwrap_or(false);
                let new = change(on(row, i), on(above, i));
                if new != across.0 {
                    if across.0 != 0 {
                        lines.push([(across.1, y), (x, y)]);
                    }
                    across = (new, x);
                }
                let new = change(on(row, i), i > 0 && on(row, i - 1));
                let (old, since) = upright[i];
                if new != old {
                    if old != 0 {
                        lines.push([(x, since), (x, y)]);
                    }
                    upright[i] = (new, y);
                }
            }
            above = row;
        }
        lines
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rect(a: (i32, i32), b: (i32, i32)) -> Option<Selection> {
        Selection::rect(Bounds::around(a, b))
    }

    #[test]
    fn combining() {
        let (old, new) = (rect((0, 0), (3, 3)), rect((2, 2), (5, 5)));
        let count = |how| {
            let both = Selection::combine(old.as_ref(), new.clone(), how);
            both.map(|s| (s.pixels().count(), s.bounds()))
        };
        assert_eq!(count(Combine::Replace), Some((16, Bounds::around((2, 2), (5, 5)))));
        assert_eq!(count(Combine::Add), Some((28, Bounds::around((0, 0), (5, 5)))));
        assert_eq!(count(Combine::Subtract), Some((12, Bounds::around((0, 0), (3, 3)))));
        assert_eq!(count(Combine::Intersect), Some((4, Bounds::around((2, 2), (3, 3)))));

        let with_nothing = |how| Selection::combine(old.as_ref(), None, how);
        assert_eq!(with_nothing(Combine::Replace), None);
        assert_eq!(with_nothing(Combine::Add), old);
        assert_eq!(with_nothing(Combine::Subtract), old);
        assert_eq!(with_nothing(Combine::Intersect), None);
        assert_eq!(Selection::combine(None, new.clone(), Combine::Add), new);
        assert_eq!(Selection::combine(None, new.clone(), Combine::Subtract), None);
        assert_eq!(Selection::combine(old.as_ref(), old.clone(), Combine::Subtract), None);
    }

    #[test]
    fn bounds_are_tight() {
        let one = Selection::from_fn(Bounds::around((-5, -5), (9, 9)), |x, y| (x, y) == (2, -3));
        let one = one.unwrap();
        assert_eq!(one.bounds(), Bounds::around((2, -3), (2, -3)));
        assert_eq!(one.at((7, 7)).pixels().collect::<Vec<_>>(), [(7, 7)]);
    }

    #[test]
    fn outlines() {
        assert_eq!(rect((1, 1), (4, 2)).unwrap().outline().len(), 4);
        let diagonal = Selection::from_fn(Bounds::around((0, 0), (1, 1)), |x, y| x == y);
        assert_eq!(diagonal.unwrap().outline().len(), 8);
        let ring = Selection::from_fn(Bounds::around((0, 0), (2, 2)), |x, y| (x, y) != (1, 1));
        assert_eq!(ring.unwrap().outline().len(), 8);
    }

    #[test]
    fn outlines_are_where_it_changes() {
        // As good as random.
        let shape = Selection::from_fn(Bounds::around((3, 2), (19, 14)), |x, y| (x * x * 7 + y * 13 + x * y * 5) % 11 < 6);
        let shape = shape.unwrap();
        let mut sides = std::collections::BTreeSet::new();
        for [a, b] in shape.outline() {
            let step = ((b.0 - a.0).signum(), (b.1 - a.1).signum());
            for i in 0..(b.0 - a.0).max(b.1 - a.1) {
                assert!(sides.insert(((a.0 + step.0 * i, a.1 + step.1 * i), step.0 == 1)));
            }
        }
        for (x, y) in (0..25).flat_map(|x| (0..20).map(move |y| (x, y))) {
            let differs = |other: (i32, i32)| shape.contains(x, y) != shape.contains(other.0, other.1);
            assert_eq!(sides.contains(&((x, y), true)), differs((x, y - 1)), "{x} {y}");
            assert_eq!(sides.contains(&((x, y), false)), differs((x - 1, y)), "{x} {y}");
        }
    }
}
