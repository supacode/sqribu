use crate::{Color, Image};

struct Change {
    index: usize,
    before: Color,
    after: Color,
}

/// One undo step: every pixel write, in the order it happened.
type Edit = Vec<Change>;

/// An image plus its undo history.
///
/// Drawing calls accumulate into the current edit until [`Document::commit`],
/// so a whole brush stroke undoes in one step.
pub struct Document {
    image: Image,
    current: Edit,
    undo: Vec<Edit>,
    redo: Vec<Edit>,
    /// Undo depth that matches the file on disk; `None` once unreachable.
    saved_at: Option<usize>,
}

impl Document {
    pub fn new(width: u32, height: u32) -> Self {
        Self::from_image(Image::new(width, height))
    }

    pub fn from_image(image: Image) -> Self {
        Self {
            image,
            current: Vec::new(),
            undo: Vec::new(),
            redo: Vec::new(),
            saved_at: Some(0),
        }
    }

    pub fn image(&self) -> &Image {
        &self.image
    }

    /// Writes a `size`×`size` square centred on (`x`, `y`), clipped to the
    /// image. Replaces pixels; does not alpha-blend.
    pub fn stamp(&mut self, x: i32, y: i32, size: i32, color: Color) {
        let (left, top) = (x - size / 2, y - size / 2);
        for y in top..top + size {
            for x in left..left + size {
                if let Some(index) = self.image.index(x, y) {
                    self.write(index, color);
                }
            }
        }
    }

    /// Stamps along the line between two points, both ends included.
    pub fn line(&mut self, from: (i32, i32), to: (i32, i32), size: i32, color: Color) {
        let (mut x, mut y) = from;
        let (dx, dy) = ((to.0 - x).abs(), -(to.1 - y).abs());
        let (step_x, step_y) = ((to.0 - x).signum(), (to.1 - y).signum());
        let mut error = dx + dy;
        loop {
            self.stamp(x, y, size, color);
            if (x, y) == to {
                break;
            }
            let doubled = 2 * error;
            if doubled >= dy {
                error += dy;
                x += step_x;
            }
            if doubled <= dx {
                error += dx;
                y += step_y;
            }
        }
    }

    /// Replaces the 4-connected area of identical colour around (`x`, `y`).
    pub fn flood_fill(&mut self, x: i32, y: i32, color: Color) {
        let Some(target) = self.image.get(x, y) else {
            return;
        };
        if target == color {
            return;
        }
        let mut stack = vec![(x, y)];
        while let Some((x, y)) = stack.pop() {
            if self.image.get(x, y) != Some(target) {
                continue;
            }
            if let Some(index) = self.image.index(x, y) {
                self.write(index, color);
            }
            stack.extend([(x + 1, y), (x - 1, y), (x, y + 1), (x, y - 1)]);
        }
    }

    /// Closes the current edit, making it one undo step.
    pub fn commit(&mut self) {
        if self.current.is_empty() {
            return;
        }
        if self.saved_at.is_some_and(|saved| saved > self.undo.len()) {
            self.saved_at = None;
        }
        self.redo.clear();
        self.undo.push(std::mem::take(&mut self.current));
    }

    pub fn undo(&mut self) {
        self.commit();
        if let Some(edit) = self.undo.pop() {
            for change in edit.iter().rev() {
                *self.image.pixel_mut(change.index) = change.before;
            }
            self.redo.push(edit);
        }
    }

    pub fn redo(&mut self) {
        self.commit();
        if let Some(edit) = self.redo.pop() {
            for change in &edit {
                *self.image.pixel_mut(change.index) = change.after;
            }
            self.undo.push(edit);
        }
    }

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty() || !self.current.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty() && self.current.is_empty()
    }

    pub fn is_modified(&self) -> bool {
        !self.current.is_empty() || self.saved_at != Some(self.undo.len())
    }

    pub fn mark_saved(&mut self) {
        self.commit();
        self.saved_at = Some(self.undo.len());
    }

    fn write(&mut self, index: usize, after: Color) {
        let pixel = self.image.pixel_mut(index);
        if *pixel != after {
            self.current.push(Change {
                index,
                before: *pixel,
                after,
            });
            *pixel = after;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::TRANSPARENT;

    const RED: Color = [255, 0, 0, 255];
    const BLUE: Color = [0, 0, 255, 255];

    #[test]
    fn a_stroke_is_one_undo_step() {
        let mut doc = Document::new(8, 8);
        doc.line((0, 0), (4, 2), 1, RED);
        doc.line((4, 2), (7, 7), 3, BLUE);
        doc.commit();
        let drawn = doc.image().clone();

        doc.undo();
        assert_eq!(doc.image(), &Image::new(8, 8));
        assert!(!doc.can_undo());
        doc.redo();
        assert_eq!(doc.image(), &drawn);
    }

    #[test]
    fn lines_reach_both_ends_in_every_direction() {
        for to in [(8, 4), (0, 4), (4, 0), (4, 8), (7, 8), (1, 0), (4, 4)] {
            let mut doc = Document::new(9, 9);
            doc.line((4, 4), to, 1, RED);
            assert_eq!(doc.image().get(4, 4), Some(RED));
            assert_eq!(doc.image().get(to.0, to.1), Some(RED));
        }
    }

    #[test]
    fn drawing_off_canvas_is_clipped() {
        let mut doc = Document::new(4, 4);
        doc.line((-10, -10), (20, 20), 2, RED);
        doc.flood_fill(-1, 0, RED);
        assert_eq!(doc.image().get(0, 0), Some(RED));
        assert_eq!(doc.image().get(3, 0), Some(TRANSPARENT));
    }

    #[test]
    fn fill_stops_at_borders() {
        let mut doc = Document::new(5, 5);
        doc.line((2, 0), (2, 4), 1, RED);
        doc.flood_fill(0, 0, BLUE);
        assert_eq!(doc.image().get(1, 4), Some(BLUE));
        assert_eq!(doc.image().get(2, 2), Some(RED));
        assert_eq!(doc.image().get(3, 0), Some(TRANSPARENT));
    }

    #[test]
    fn modified_tracks_the_saved_state() {
        let mut doc = Document::new(4, 4);
        assert!(!doc.is_modified());
        doc.stamp(0, 0, 1, RED);
        assert!(doc.is_modified());
        doc.mark_saved();
        assert!(!doc.is_modified());
        doc.undo();
        assert!(doc.is_modified());
        doc.redo();
        assert!(!doc.is_modified());

        // Branching off below the saved state makes it unreachable.
        doc.undo();
        doc.stamp(1, 1, 1, BLUE);
        doc.commit();
        assert!(doc.is_modified());
    }
}
