use crate::{Bounds, Selection, shape};

/// Largest width of a brush.
pub const MAX_BRUSH: i32 = 64;

/// What a brush looks like, at any size.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Brush {
    #[default]
    Square,
    Round,
}

impl Brush {
    /// What a brush of that `size` covers at a position, in as few parts as
    /// that takes.
    pub(crate) fn parts(self, (x, y): (i32, i32), size: i32) -> Vec<Bounds> {
        let square = Bounds {
            x: x - size / 2,
            y: y - size / 2,
            width: size,
            height: size,
        };
        // There is nothing to round off on the smallest ones.
        if self == Self::Square || size < 3 {
            return vec![square];
        }
        filled_ellipse(square)
    }

    /// The same as a selection.
    pub(crate) fn shape(self, at: (i32, i32), size: i32) -> Option<Selection> {
        let parts = self.parts(at, size);
        let bounds = Bounds::around(
            (at.0 - size / 2, at.1 - size / 2),
            (at.0 - size / 2 + size - 1, at.1 - size / 2 + size - 1),
        );
        Selection::from_fn(bounds, |x, y| parts.iter().any(|part| part.contains(x, y)))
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
