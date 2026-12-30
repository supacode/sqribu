//! What becomes a selection, a layer or a sprite of its own.

use std::sync::Arc;

use sprite_core::{Combine, Selection, Sprite, name_of_copy};

use super::{App, Command, stem};

/// How long the system may take to say what is on the clipboard, in seconds.
const PASTE_WAIT: f64 = 5.0;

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

    /// Opens a sprite that has no file yet. Closing it asks first.
    pub(super) fn add_unsaved(&mut self, sprite: Sprite, name: Option<String>) {
        self.add_project(sprite, None, name);
        self.project.doc.mark_unsaved();
    }

    pub(super) fn sprite_from_selection(&mut self) {
        let Some(sprite) = self.project.doc.sprite_from_selection() else {
            return;
        };
        let name = self.free_name(&t!("copies.stem_selection", stem = stem(self.project.file_name().as_ref())));
        self.add_unsaved(sprite, Some(name));
    }

    /// A file name for a new sprite that no open one has.
    pub(super) fn free_name(&self, title: &str) -> String {
        let numbered = (2..).map(|n| format!("{title} {n}.aseprite"));
        let mut names = std::iter::once(format!("{title}.aseprite")).chain(numbered);
        names.find(|name| !self.is_name_taken(name)).unwrap_or_default()
    }

    /// Opens a copy of the sprite, with one layer if it is `merged`.
    pub(super) fn duplicate_sprite(&mut self, merged: bool) {
        let doc = &self.project.doc;
        let (layer, frame) = (doc.active_layer(), doc.active_frame());
        let sprite = if merged { doc.flattened_sprite() } else { doc.sprite().clone() };
        let taken = |name: &str| self.is_name_taken(&format!("{name}.aseprite"));
        let name = name_of_copy(&stem(self.project.file_name().as_ref()), taken);
        self.add_unsaved(sprite, Some(format!("{name}.aseprite")));
        let doc = &mut self.project.doc;
        if !merged {
            doc.select_layer(layer);
        }
        doc.select_frame(frame);
    }

    /// Asks for the clipboard, for one of the commands that paste.
    pub(super) fn request_paste_for(&mut self, command: Command) {
        self.pasting = Some((command, self.ctx.input(|i| i.time)));
        self.request_paste();
    }

    /// Whether something was asked of the clipboard, which has not come yet.
    pub(super) fn asked_to_paste(&self) -> bool {
        self.pasting.is_some_and(|(_, time)| self.ctx.input(|i| i.time) - time < PASTE_WAIT)
    }

    /// The command that something pasted now is for. Nothing comes back from an
    /// empty clipboard, so what was asked for a while ago does not count.
    pub(super) fn paste_command(&mut self) -> Command {
        let now = self.ctx.input(|i| i.time);
        let asked = self.pasting.take().filter(|(_, time)| now - time < PASTE_WAIT);
        asked.map_or(Command::Paste, |(command, _)| command)
    }
}
