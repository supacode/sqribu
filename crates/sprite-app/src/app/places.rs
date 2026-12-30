//! The places of browsers that the app works with: files and folders from earlier
//! visits, which may need a permission again, and changes that did not work.

use std::path::{Path, PathBuf};

use super::{App, files::Session};
use crate::disk;

impl App {
    /// Goes on with what earlier visits have left, as far as the browser lets it do
    /// that without asking.
    pub(crate) fn use_places(&mut self) {
        let own = disk::storage_folder().map(|folder| folder.join("scripts"));
        if let Some(folder) = self.scripts_folder.clone().or(own) {
            self.use_scripts(folder);
        }
        self.recent.keep_reachable();
        let mut known = self.recent.files().to_vec();
        known.extend_from_slice(self.recent.folders());
        known.extend(self.scripts_folder.clone());
        if let Some(left) = &self.left {
            known.extend(left.paths());
        }
        disk::keep_only(&known);

        // Folders take longer, so only those that are needed now.
        let mut wanted: Vec<PathBuf> = self.recent.files().iter().filter(|path| path.starts_with("/Files")).cloned().collect();
        wanted.extend(self.scripts_folder.clone());
        disk::wake(&wanted, false, |app| {
            app.look_for_scripts();
            app.files.forget_looked();
        });
        if let Some(left) = &self.left {
            disk::wake(&left.paths(), false, |app| {
                if app.left.as_ref().and_then(Session::folder).is_some_and(|folder| disk::is_dir(folder)) {
                    app.take_up();
                }
            });
        }
    }

    /// The folder of the last visit, as long as it waits to be opened again.
    pub(super) fn left_folder(&self) -> Option<&Path> {
        self.left.as_ref().filter(|_| self.files.folder().is_none())?.folder()
    }

    /// Opens what the last visit has left, after asking the user for it.
    pub(super) fn open_left(&mut self) {
        if let Some(left) = &self.left {
            disk::wake(&left.paths(), true, Self::take_up);
        }
    }

    fn take_up(&mut self) {
        let Some(left) = self.left.take_if(|left| left.folder().is_some_and(|folder| disk::is_dir(folder))) else {
            return;
        };
        if self.files.folder().is_none() {
            // Opening the tabs changes the order.
            let recent = self.recent.clone();
            self.restore_folder(left);
            self.recent = recent;
        }
    }

    /// Opens files that were dropped on the page.
    pub(crate) fn take_dropped(&mut self, paths: Vec<PathBuf>) {
        self.take_in_drops(paths);
        self.ctx.request_repaint();
    }

    pub(crate) fn tell(&mut self, text: String) {
        self.message(text);
    }

    /// Takes in what has happened to the real files since the last time.
    pub(super) fn follow_disk(&mut self) {
        for answer in disk::answers() {
            answer(self);
        }
        for (path, error) in disk::problems() {
            if let Some(tab) = self.tab_of(&path) {
                // It is not in the file after all.
                let id = self.project_at(tab).id();
                if let Some(project) = self.project_with(id) {
                    project.doc.mark_unsaved();
                    project.known = None;
                }
            }
            self.fail(key!("could_not.change"), &path, &error);
        }
        let is_changed = (0..self.project_count()).any(|tab| self.project_at(tab).doc.is_modified());
        disk::set_unsaved(is_changed && !self.quitting || disk::is_busy() || self.works.is_busy());
    }
}
