//! What becomes a selection, a layer or a sprite of its own.

use std::sync::Arc;

use sprite_core::{Combine, Selection};

use super::App;

impl App {
    /// Selects everything that is not transparent on some layers.
    pub(super) fn select_artwork(&mut self, layers: &[usize], add: bool) {
        self.project.playback = None;
        let doc = &mut self.project.doc;
        let how = if add { Combine::Add } else { Combine::Replace };
        let new = doc.artwork_of(layers);
        doc.select(Selection::combine(doc.selection().map(Arc::as_ref), new, how));
        doc.commit();
    }
}
