//! What was opened last, for the File menu and the Files section.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use super::{App, Command, files, menu::Entry, menu::Menu};
use crate::disk;

/// How many files, and how many folders, that can be kept.
pub(super) const MOST: usize = 50;

#[derive(Clone, Serialize, Deserialize)]
pub(super) struct Recent {
    /// The last one comes first.
    files: Vec<PathBuf>,
    folders: Vec<PathBuf>,
    /// How many of each.
    #[serde(default = "usual_most")]
    most: usize,
}

fn usual_most() -> usize {
    10
}

impl Default for Recent {
    fn default() -> Self {
        Self { files: Vec::new(), folders: Vec::new(), most: usual_most() }
    }
}

impl Recent {
    pub(super) fn add_file(&mut self, path: &Path) {
        put_first(&mut self.files, path, self.most);
    }

    pub(super) fn add_folder(&mut self, path: &Path) {
        put_first(&mut self.folders, path, self.most);
    }

    pub(super) fn most(&self) -> usize {
        self.most
    }

    /// With fewer than before, the oldest ones go.
    pub(super) fn keep(&mut self, most: usize) {
        self.most = most.min(MOST);
        self.files.truncate(self.most);
        self.folders.truncate(self.most);
    }

    pub(super) fn is_empty(&self) -> bool {
        self.files.is_empty() && self.folders.is_empty()
    }

    pub(super) fn clear(&mut self) {
        self.files.clear();
        self.folders.clear();
    }

    pub(super) fn files(&self) -> &[PathBuf] {
        &self.files
    }

    pub(super) fn folders(&self) -> &[PathBuf] {
        &self.folders
    }

    /// Leaves out what is gone, along with everything inside.
    pub(super) fn forget(&mut self, path: &Path) {
        for list in [&mut self.files, &mut self.folders] {
            list.retain(|other| !other.starts_with(path));
        }
    }

    /// Leaves out what the browser does not know any more.
    #[cfg(target_arch = "wasm32")]
    pub(super) fn keep_reachable(&mut self) {
        for list in [&mut self.files, &mut self.folders] {
            list.retain(|path| disk::exists(path) || disk::is_sleeping(path));
        }
    }

    /// Follows something that has moved, along with everything inside.
    pub(super) fn follow(&mut self, from: &Path, to: &Path) {
        for path in self.files.iter_mut().chain(&mut self.folders) {
            if let Ok(rest) = path.strip_prefix(from) {
                *path = files::join(to, rest);
            }
        }
    }
}

fn put_first(list: &mut Vec<PathBuf>, path: &Path, most: usize) {
    let path = disk::absolute(path);
    // The settings are text, and one name that is not would lose all of them.
    if path.to_str().is_none() {
        return;
    }
    list.retain(|other| *other != path);
    list.insert(0, path);
    list.truncate(most);
}

/// Their names. Where several have the same one, also the folder that they are in.
pub(super) fn names(paths: &[PathBuf]) -> Vec<String> {
    let name = |path: &Path| files::name(path);
    let names = paths.iter().map(|path| {
        let own = name(path);
        let shared = paths.iter().filter(|other| name(other) == own).count() > 1;
        match path.parent() {
            Some(parent) if shared => format!("{own} — {}", name(parent)),
            _ => own,
        }
    });
    names.collect()
}

impl App {
    pub(super) fn recent_menu(&self) -> Menu {
        let mut menu = Menu::default();
        for (place, name) in names(&self.recent.files).iter().enumerate() {
            let command = Command::OpenRecent(place);
            menu.add(Entry::new(command.icon(), name, true, command));
        }
        menu.separator();
        for (place, name) in names(&self.recent.folders).iter().enumerate() {
            let command = Command::OpenRecentFolder(place);
            menu.add(Entry::new(command.icon(), name, true, command));
        }
        menu.separator();
        if !menu.items().is_empty() {
            self.item(&mut menu, Command::ClearRecent);
        }
        menu
    }

    pub(super) fn open_recent(&mut self, place: usize) {
        if let Some(path) = self.recent.files.get(place).cloned() {
            self.with_places(&[path.clone()], |app| app.open_later(path, false));
        }
    }

    pub(super) fn open_recent_folder(&mut self, place: usize) {
        if let Some(path) = self.recent.folders.get(place).cloned() {
            self.with_places(&[path.clone()], |app| app.open_folder(path));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_last_one_comes_first_and_only_once() {
        let mut recent = Recent::default();
        for n in 0..12 {
            recent.add_file(Path::new(&format!("/art/{n}.png")));
        }
        assert_eq!(recent.files.len(), 10);
        recent.add_file(Path::new("/art/5.png"));
        assert_eq!(recent.files[..2], ["/art/5.png", "/art/11.png"].map(PathBuf::from));
        assert_eq!(recent.files.len(), 10);

        recent.follow(Path::new("/art"), Path::new("/pictures"));
        assert_eq!(recent.files[0], Path::new("/pictures/5.png"));
        recent.follow(Path::new("/pictures/5.png"), Path::new("/pictures/five.png"));
        assert_eq!(recent.files[0], Path::new("/pictures/five.png"));
        recent.forget(Path::new("/pictures/five.png"));
        assert_eq!(recent.files[0], Path::new("/pictures/11.png"));

        recent.keep(2);
        recent.add_file(Path::new("/art/new.png"));
        assert_eq!(recent.files, ["/art/new.png", "/pictures/11.png"].map(PathBuf::from));
        recent.clear();
        assert!(recent.is_empty() && recent.most() == 2);
    }

    #[test]
    fn the_same_names_say_where_they_are() {
        let paths = ["/a/hero.png", "/b/hero.png", "/b/tree.png"].map(PathBuf::from);
        assert_eq!(names(&paths), ["hero.png — a", "hero.png — b", "tree.png"]);
    }
}
