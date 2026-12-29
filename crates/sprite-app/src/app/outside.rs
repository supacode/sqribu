//! Notices when an open sprite's file is changed by something else.

use std::{
    hash::{DefaultHasher, Hash as _, Hasher as _},
    path::Path,
    time::SystemTime,
};

use eframe::egui::Ui;
use sprite_core::Loaded;

use super::{App, Dialog, Pending, copy_name, images};
use crate::widgets::primary_button;

/// What a file held when it was last read or written here.
pub(super) struct Known {
    contents: u64,
    /// When it was last changed, and its size, the last time it held that.
    /// Saves reading it again as long as these are the same.
    stamp: Option<(SystemTime, u64)>,
}

impl Known {
    pub(super) fn new(bytes: &[u8]) -> Self {
        let mut hasher = DefaultHasher::new();
        bytes.hash(&mut hasher);
        Self { contents: hasher.finish(), stamp: None }
    }

    /// The same from what [`Self::contents`] was.
    pub(super) fn with_contents(contents: u64) -> Self {
        Self { contents, stamp: None }
    }

    /// Stands for all that is in it.
    pub(super) fn contents(&self) -> u64 {
        self.contents
    }

    /// Whether the file still holds that.
    pub(super) fn is_in(&self, path: &Path) -> bool {
        std::fs::read(path).is_ok_and(|bytes| Self::new(&bytes).contents == self.contents)
    }

    /// What the file holds now, if that is something else. A file that is gone
    /// or can't be read has nothing to offer instead.
    fn newer(&mut self, path: &Path) -> Option<Self> {
        let about = std::fs::metadata(path).ok()?;
        let stamp = about.modified().ok().map(|time| (time, about.len()));
        if stamp.is_some() && stamp == self.stamp {
            return None;
        }
        let now = Self { stamp, ..Self::new(&std::fs::read(path).ok()?) };
        if now.contents == self.contents {
            self.stamp = stamp;
            return None;
        }
        Some(now)
    }
}

/// What to ask about a file that something else has changed.
#[derive(Clone, Copy)]
pub(super) enum Outside {
    Noticed { unsaved: bool },
    /// It is about to be saved over, and what to do after that.
    Saving(Option<Pending>),
}

impl App {
    /// Looks at the showing sprite's file, once each time that it or the window
    /// comes to the front.
    pub(super) fn look_outside(&mut self, busy: bool) {
        let id = self.project.id();
        if busy || self.dialog.is_some() || self.looked_outside == Some(id) {
            return;
        }
        self.looked_outside = Some(id);
        if let Some(now) = self.changed_outside() {
            let unsaved = self.project.doc.is_modified();
            // However the question goes away, it is not asked again, and what
            // is here is no longer what is in the file.
            self.project.known = Some(now);
            self.project.doc.mark_unsaved();
            self.dialog = Some(Dialog::Outside(Outside::Noticed { unsaved }));
        }
    }

    fn changed_outside(&mut self) -> Option<Known> {
        self.project.known.as_mut()?.newer(self.project.path.as_deref()?)
    }

    /// Saves the sprite to its own file, unless something else has changed that:
    /// then it asks first. Returns whether it was saved.
    pub(super) fn save_own(&mut self, pending: Option<Pending>) -> bool {
        let path = self.project.path.clone();
        // Others ask for a new place.
        let fits = |path: &Path| images::fits(self.project.doc.sprite(), path);
        if path.as_deref().is_some_and(fits) && self.changed_outside().is_some() {
            self.dialog = Some(Dialog::Outside(Outside::Saving(pending)));
            return false;
        }
        self.save(path)
    }

    /// Takes in what the file holds now. Undoing brings back what was here.
    fn reload(&mut self) {
        let Some(path) = self.project.path.clone() else {
            return;
        };
        let read = std::fs::read(&path).map_err(|e| e.to_string());
        let (bytes, Loaded { mut sprite, unsupported, has_profile }) =
            match read.and_then(|bytes| images::read(&path, &bytes).map(|loaded| (bytes, loaded))) {
                Ok(loaded) => loaded,
                Err(e) => return self.fail("reload", &path, &e),
            };
        let (_, problem) = self.colors.settle(&mut sprite, has_profile);
        self.leave_project();
        self.project.forget_places();
        self.project.doc.replace_sprite(sprite);
        self.project.known = Some(Known::new(&bytes));
        if let Some(problem) = problem {
            self.message(problem);
        }
        if !unsupported.is_empty() {
            self.project.name = copy_name(&path);
            self.project.path = None;
            self.explain_copy(&path, &unsupported);
        }
        self.explain_missing_tiles();
    }

    pub(super) fn outside_dialog(&mut self, ui: &mut Ui, about: Outside) -> bool {
        let name = self.project.file_name();
        let (heading, text) = match about {
            Outside::Noticed { unsaved: false } => (
                "Reload sprite?",
                format!("{name} was changed outside this tab."),
            ),
            Outside::Noticed { unsaved: true } => (
                "Reload sprite?",
                format!(
                    "{name} was changed outside this tab, and has unsaved changes here. \
                     Reloading replaces them, but Undo brings them back."
                ),
            ),
            Outside::Saving(_) => (
                "Replace the file?",
                format!(
                    "{name} was changed outside this tab. Saving replaces those changes for good."
                ),
            ),
        };
        ui.heading(heading);
        ui.add_space(8.0);
        ui.label(text);
        ui.add_space(12.0);
        ui.horizontal(|ui| match about {
            Outside::Noticed { .. } => {
                let reload = primary_button(ui, "Reload").clicked();
                if reload {
                    self.reload();
                }
                reload || ui.button("Keep This Version").clicked()
            }
            Outside::Saving(pending) => {
                if primary_button(ui, "Replace").clicked() {
                    if self.save(self.project.path.clone())
                        && let Some(pending) = pending
                    {
                        self.proceed(pending, ui.ctx());
                    }
                    return true;
                }
                if ui.button("Reload").clicked() {
                    self.reload();
                    return true;
                }
                ui.button("Cancel").clicked()
            }
        })
        .inner
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::Context;
    use sprite_core::{Bounds, CelRange, Selection, Sprite, decode_aseprite, encode_aseprite, encode_png};
    use std::path::PathBuf;

    fn write(path: &Path, size: u32) {
        std::fs::write(path, encode_aseprite(&Sprite::new(size, size))).unwrap();
    }

    fn opened(test: &str) -> (App, PathBuf) {
        let name = format!("sprite-outside-{test}-{}.aseprite", std::process::id());
        let path = std::env::temp_dir().join(name);
        write(&path, 8);
        let mut app = App::new(&Context::default());
        app.open(path.clone());
        look(&mut app);
        assert!(app.dialog.is_none());
        (app, path)
    }

    /// As if coming back to the window.
    fn look(app: &mut App) {
        app.looked_outside = None;
        app.look_outside(false);
    }

    fn width(app: &App) -> u32 {
        app.project.doc.sprite().width()
    }

    #[test]
    fn only_other_contents_count() {
        let (mut app, path) = opened("contents");
        // Written again, or by this app.
        write(&path, 8);
        look(&mut app);
        assert!(app.dialog.is_none());
        app.project.doc.add_layer();
        assert!(app.save_own(None));
        look(&mut app);
        assert!(app.dialog.is_none() && !app.project.doc.is_modified());
        // Gone, for example while another program replaces it.
        std::fs::remove_file(&path).unwrap();
        look(&mut app);
        assert!(app.dialog.is_none());
        assert!(app.save_own(None) && path.is_file());

        write(&path, 9);
        app.looked_outside = None;
        app.look_outside(true);
        assert!(app.dialog.is_none());
        app.look_outside(false);
        assert!(matches!(app.dialog.take(), Some(Dialog::Outside(Outside::Noticed { unsaved: false }))));
        // Asked once, and what is here is in no file now.
        assert!(app.project.doc.is_modified());
        look(&mut app);
        assert!(app.dialog.is_none());
        std::fs::remove_file(&path).unwrap();
    }

    #[test]
    fn reloading_can_be_undone() {
        let (mut app, path) = opened("reload");
        app.project.doc.add_layer();
        app.project.doc.add_frame(false);
        write(&path, 9);
        look(&mut app);
        assert!(matches!(app.dialog.take(), Some(Dialog::Outside(Outside::Noticed { unsaved: true }))));
        app.reload();
        assert!(width(&app) == 9 && !app.project.doc.is_modified());
        assert_eq!(app.project.doc.sprite().frames().len(), 1);
        look(&mut app);
        assert!(app.dialog.is_none());
        app.project.doc.undo();
        assert!(width(&app) == 8 && app.project.doc.is_modified());
        assert_eq!(app.project.doc.sprite().frames().len(), 2);
        app.project.doc.redo();
        assert!(width(&app) == 9 && !app.project.doc.is_modified());

        // Nothing is lost if it can't be read.
        std::fs::write(&path, "half").unwrap();
        app.reload();
        assert!(matches!(app.dialog.take(), Some(Dialog::Message(_))));
        assert_eq!(width(&app), 9);
        std::fs::remove_file(&path).unwrap();
    }

    #[test]
    fn saving_asks_before_replacing() {
        let (mut app, path) = opened("saving");
        app.project.doc.add_layer();
        write(&path, 9);
        let theirs = std::fs::read(&path).unwrap();
        assert!(!app.save_own(Some(Pending::Close)));
        assert!(matches!(app.dialog.take(), Some(Dialog::Outside(Outside::Saving(Some(Pending::Close))))));
        assert_eq!(std::fs::read(&path).unwrap(), theirs);
        // Still so after cancelling.
        assert!(!app.save_own(None));
        app.dialog = None;
        assert!(app.save(app.project.path.clone()));
        assert!(app.save_own(None));
        std::fs::remove_file(&path).unwrap();

        // A PNG file is compared too.
        let png = path.with_extension("png");
        std::fs::write(&png, encode_png(&Sprite::new(4, 4).flatten(0)).unwrap()).unwrap();
        app.open(png.clone());
        std::fs::write(&png, encode_png(&Sprite::new(5, 5).flatten(0)).unwrap()).unwrap();
        assert!(!app.save_own(None));
        std::fs::remove_file(&png).unwrap();
    }

    #[test]
    fn saving_has_what_is_still_being_moved() {
        let (mut app, path) = opened("saving-moved");
        let doc = &mut app.project.doc;
        doc.line((1, 1), (1, 1), 1, [255, 0, 0, 255]);
        doc.add_frame(true);
        doc.set_chosen_cels(CelRange::between((0, 0), (0, 1)));
        doc.select(Selection::rect(Bounds { x: 0, y: 0, width: 3, height: 3 }));
        doc.commit();
        doc.move_selected((4, 4));
        assert!(app.save(app.project.path.clone()));
        assert!(!app.project.doc.is_modified());
        let saved = decode_aseprite(&std::fs::read(&path).unwrap()).unwrap().sprite;
        for frame in 0..2 {
            assert_eq!(saved.flatten(frame).get(5, 5), Some([255, 0, 0, 255]), "{frame}");
        }
        std::fs::remove_file(&path).unwrap();
    }
}
