//! Loading and saving selections.

use std::path::{Path, PathBuf};

use sprite_core::{Bounds, Combine, Selection, decode_mask, encode_mask};

use super::App;
use crate::disk::{self, FileDialog, Wanted};

const EXTENSION: &str = "msk";
const KIND: &str = key!("masks.selections");

impl App {
    /// All that can be selected.
    fn whole_sprite(&self) -> Option<Selection> {
        let sprite = self.project.doc.sprite();
        let (width, height) = (sprite.width() as i32, sprite.height() as i32);
        Selection::rect(Bounds { x: 0, y: 0, width, height })
    }

    /// The part of the selection that is inside of the sprite.
    fn selection_to_save(&self) -> Option<Selection> {
        Selection::combine(self.project.doc.selection().map(AsRef::as_ref), self.whole_sprite(), Combine::Intersect)
    }

    pub(super) fn ask_for_selection(&mut self) {
        let dialog = FileDialog::new().set_title(t!("masks.load_selection")).add_filter(t!(KIND), &[EXTENSION]);
        self.ask_for_file(dialog, Wanted::File, |app, path| app.load_selection(&path));
    }

    /// Selects what a file says, instead of what is selected now.
    pub fn load_selection(&mut self, path: &Path) {
        let read = disk::fs::read(path).map_err(|e| e.to_string());
        let loaded = read.and_then(|file| decode_mask(&file).map_err(|e| e.to_string())).and_then(|new| {
            let inside = Selection::combine(Some(&new), self.whole_sprite(), Combine::Intersect);
            inside.ok_or_else(|| t!("masks.all_of_it_is_outside_of_this").into())
        });
        match loaded {
            Ok(selection) => {
                self.project.corners = None;
                self.project.doc.select(Some(selection));
                self.project.doc.commit();
            }
            Err(e) => self.fail(key!("could_not.load"), path, &e),
        }
    }

    pub(super) fn ask_where_to_save_selection(&mut self) {
        let name = super::stem(Path::new(&self.project.file_name()));
        let dialog = FileDialog::new()
            .set_title(t!("masks.save_selection"))
            .set_file_name(format!("{name}.{EXTENSION}"))
            .add_filter(t!(KIND), &[EXTENSION]);
        self.ask_for_file(dialog, Wanted::Save, Self::save_selection);
    }

    pub fn save_selection(&mut self, path: PathBuf) {
        let Some(selection) = self.selection_to_save() else {
            return self.message(t!("masks.there_is_nothing_selected_inside_of_the").into());
        };
        match disk::fs::write(&path, encode_mask(&selection)) {
            Ok(()) => self.wrote(&path),
            Err(e) => self.fail(key!("could_not.save"), &path, &e.to_string()),
        }
    }
}
