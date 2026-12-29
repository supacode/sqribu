//! Options that change the open sprites.

use sprite_core::{MAX_SIZE, Scaling};

use super::{Failure, job::{Done, Job, Opened, failure}};

impl Job<'_> {
    pub(super) fn scale(&mut self, value: &str) -> Done {
        let factor = value.parse::<f64>().ok().filter(|factor| *factor > 0.0 && factor.is_finite());
        let factor = factor.ok_or_else(|| Failure::Usage(format!("--scale needs a number above 0, not “{value}”.")))?;
        self.all("scale")?.iter_mut().try_for_each(|open| open.resize(factor))
    }
}

impl Opened {
    /// What went wrong with this file.
    pub(super) fn failed(&self, error: &dyn ToString) -> Failure {
        failure(format!("{}: {}", self.path.display(), error.to_string()))
    }

    fn resize(&mut self, factor: f64) -> Done {
        let sprite = self.doc.sprite();
        let side = |side: u32| (f64::from(side) * factor).max(1.0);
        let (width, height) = (side(sprite.width()), side(sprite.height()));
        if width.max(height) > f64::from(MAX_SIZE) {
            return Err(self.failed(&format!("Sprites can't be larger than {MAX_SIZE} × {MAX_SIZE} pixels.")));
        }
        self.doc.resize_sprite(width as u32, height as u32, Scaling::Nearest).map_err(|e| self.failed(&e))
    }
}
