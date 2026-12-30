//! Moving, copying, renaming and discarding files, all of which can be undone.
//! Nothing is ever replaced.

use std::{
    cmp::Reverse,
    io,
    path::{Path, PathBuf},
};

use super::{App, FolderColor, check_name, ending, free_path, join, name};
use crate::disk::{self, fs};
use crate::platform::IS_WEB;

/// Most steps that can be undone.
const MOST_STEPS: usize = 100;

/// Something that was done to a file or folder.
#[derive(Debug)]
pub(super) enum Change {
    Moved { from: PathBuf, to: PathBuf },
    MadeFolder(PathBuf),
    /// A copy. While that is undone, it is in the trash.
    Added { path: PathBuf, trashed: Option<PathBuf> },
    /// Where it is in the trash is only known on some systems.
    Discarded { path: PathBuf, trashed: Option<PathBuf>, colors: Vec<(PathBuf, FolderColor)> },
}

/// What is undone together.
#[derive(Debug)]
pub(super) struct Step {
    /// What it was, such as "Move".
    pub(super) label: &'static str,
    changes: Vec<Change>,
}

#[derive(Default)]
pub(super) struct History {
    undo: Vec<Step>,
    redo: Vec<Step>,
}

impl History {
    /// What would be undone.
    pub(super) fn undo_label(&self) -> Option<&'static str> {
        self.undo.last().map(|step| step.label)
    }

    pub(super) fn redo_label(&self) -> Option<&'static str> {
        self.redo.last().map(|step| step.label)
    }

    fn add(&mut self, label: &'static str, changes: Vec<Change>) {
        if changes.is_empty() {
            return;
        }
        self.redo.clear();
        self.undo.push(Step { label, changes });
        if self.undo.len() > MOST_STEPS {
            self.undo.remove(0);
        }
    }
}

fn exists(path: &Path) -> bool {
    disk::fs::symlink_metadata(path).is_ok()
}

/// Whether both are the same file. Where case does not matter, a name that only
/// differs in that finds the file itself.
fn is_same(a: &Path, b: &Path) -> bool {
    a.parent() == b.parent() && matches!((disk::fs::canonicalize(a), disk::fs::canonicalize(b)), (Ok(a), Ok(b)) if a == b)
}

/// Leaves out what is inside of others, which goes along with them.
pub(super) fn outermost(paths: &[PathBuf]) -> Vec<PathBuf> {
    let all: std::collections::HashSet<&Path> = paths.iter().map(PathBuf::as_path).collect();
    let alone = paths.iter().filter(|path| !path.ancestors().skip(1).any(|around| all.contains(around)));
    alone.cloned().collect()
}

/// A place in a folder for something with the name of `path`, with a number if
/// the name is taken.
fn place_in(folder: &Path, path: &Path) -> PathBuf {
    let (mut stem, ending) = (name(path), ending(path));
    stem.truncate(stem.len() - ending.len());
    free_path(folder, &stem, &ending)
}

fn copy_all(from: &Path, to: &Path) -> io::Result<()> {
    let kind = disk::fs::symlink_metadata(from)?.file_type();
    #[cfg(unix)]
    if kind.is_symlink() {
        return std::os::unix::fs::symlink(fs::read_link(from)?, to);
    }
    if !kind.is_dir() {
        return fs::copy(from, to).map(|_| ());
    }
    fs::create_dir(to)?;
    for entry in fs::read_dir(from)? {
        let entry = entry?;
        copy_all(&entry.path(), &to.join(entry.file_name()))?;
    }
    Ok(())
}

/// The name that was typed for several files, which may have their extension.
pub(super) fn without_ending(text: &str, paths: &[PathBuf]) -> String {
    let text = text.trim();
    let cut = paths.iter().map(|path| ending(path)).filter(|ending| !ending.is_empty()).find_map(|ending| {
        let start = text.len().checked_sub(ending.len())?;
        text.get(start..)?.eq_ignore_ascii_case(&ending).then_some(start)
    });
    text[..cut.unwrap_or(text.len())].trim_end().to_owned()
}

/// New names for several files: "name_1", "name_2" and so on, each with its own
/// extension. Numbers that other files have already are left out.
pub(super) fn numbered(paths: &[PathBuf], text: &str) -> Result<Vec<(PathBuf, PathBuf)>, &'static str> {
    let text = without_ending(text, paths);
    if text.is_empty() {
        return Err(t!("files.changes.a_name_is_missing"));
    }
    check_name(&text)?;
    // The names of those being renamed become free.
    let own = |path: &Path| paths.iter().any(|other| other == path || is_same(other, path));
    let mut number = 1;
    let pairs = paths.iter().map(|path| {
        let ending = ending(path);
        loop {
            let target = path.with_file_name(format!("{text}_{number}{ending}"));
            number += 1;
            if !exists(&target) || own(&target) {
                return (path.clone(), target);
            }
        }
    });
    Ok(pairs.collect())
}

impl App {
    /// Moves or renames one thing. Whatever knows it by its path follows.
    fn relocate(&mut self, from: &Path, to: &Path) -> Result<(), String> {
        if exists(to) && !is_same(from, to) {
            return Err(t!("files.changes.there_already_is_something_with_the_name", name = name(to)));
        }
        if to != from && to.starts_with(from) {
            return Err(t!("files.changes.a_folder_cant_be_moved_into_itself").to_owned());
        }
        let tabs = self.tabs_inside(from);
        fs::rename(from, to).map_err(|e| e.to_string())?;
        self.move_tabs(&tabs, to);
        self.move_closed(from, to);
        self.recent.follow(from, to);
        self.folder_colors.follow(from, to);
        let follow = |path: PathBuf| match path.strip_prefix(from) {
            Ok(rest) => join(to, rest),
            Err(_) => path,
        };
        let files = &mut self.files;
        files.expanded = std::mem::take(&mut files.expanded).into_iter().map(follow).collect();
        files.copied = std::mem::take(&mut files.copied).into_iter().map(follow).collect();
        Ok(())
    }

    fn discard(&mut self, path: &Path) -> Result<(Option<PathBuf>, Vec<(PathBuf, FolderColor)>), String> {
        let tabs = self.tabs_inside(path);
        let trashed = (self.files.discard)(path).map_err(|e| e.to_string())?;
        self.drop_tabs(&tabs);
        self.recent.forget(path);
        let colors = self.folder_colors.forget(path);
        self.files.expanded.retain(|folder| !folder.starts_with(path));
        Ok((trashed, colors))
    }

    /// Takes something out of the trash again.
    fn bring_back(&self, trashed: Option<&Path>, to: &Path) -> Result<(), String> {
        let Some(trashed) = trashed else {
            return Err(t!("files.changes.it_is_in_the_trash_of_the").to_owned());
        };
        if exists(to) {
            return Err(t!("files.changes.there_already_is_something_with_the_name", name = name(to)));
        }
        fs::rename(trashed, to).map_err(|e| e.to_string())
    }

    /// Does a change again, or the opposite of it.
    fn apply(&mut self, change: &mut Change, back: bool) -> Result<(), String> {
        match change {
            Change::Moved { from, to } if back => self.relocate(to, from),
            Change::Moved { from, to } => self.relocate(from, to),
            Change::MadeFolder(path) if back => fs::remove_dir(path).map_err(|e| e.to_string()),
            Change::MadeFolder(path) => fs::create_dir(path).map_err(|e| e.to_string()),
            Change::Added { path, trashed } if back => {
                *trashed = self.discard(path)?.0;
                Ok(())
            }
            Change::Added { path, trashed } => self.bring_back(trashed.as_deref(), path),
            Change::Discarded { path, trashed, colors } if back => {
                self.bring_back(trashed.as_deref(), path)?;
                for (folder, color) in colors.drain(..) {
                    self.folder_colors.set(folder, Some(color));
                }
                Ok(())
            }
            Change::Discarded { path, trashed, colors } => {
                (*trashed, *colors) = self.discard(path)?;
                Ok(())
            }
        }
    }

    /// Reads the folder again after a change, and selects what came out of it.
    fn changed_files(&mut self, selected: Vec<PathBuf>) {
        self.files.has_keys = true;
        self.files.arriving = selected;
        self.read_folder();
    }

    /// Moves all of them, or none if one cannot be.
    fn relocate_all(&mut self, moves: Vec<(PathBuf, PathBuf)>, changes: &mut Vec<Change>) -> bool {
        for (from, to) in moves {
            if let Err(e) = self.relocate(&from, &to) {
                self.take_back(changes);
                self.fail(key!("could_not.move"), &from, &e);
                return false;
            }
            changes.push(Change::Moved { from, to });
        }
        true
    }

    /// For when only a part of it worked.
    fn take_back(&mut self, changes: &mut Vec<Change>) {
        while let Some(mut change) = changes.pop() {
            if let Err(e) = self.apply(&mut change, true) {
                self.message(t!("files.changes.not_everything_could_be_put_back_error", error = e));
            }
        }
        self.read_folder();
    }

    /// Gives one file or folder another name, which is without the extension.
    pub(super) fn rename_file(&mut self, path: &Path, text: &str) {
        let text = text.trim();
        let target = path.with_file_name(format!("{text}{}", ending(path)));
        if text.is_empty() || target == path {
            return;
        }
        if let Err(e) = check_name(text) {
            return self.fail(key!("could_not.rename"), path, e);
        }
        if let Err(e) = self.relocate(path, &target) {
            return self.fail(key!("could_not.rename"), path, &e);
        }
        self.files.arriving = vec![target.clone()];
        self.files.history.add(t!("files.changes.rename"), vec![Change::Moved { from: path.to_owned(), to: target }]);
        self.read_folder();
    }

    /// Gives several files and folders the names from [`numbered`].
    pub(super) fn rename_files(&mut self, mut pairs: Vec<(PathBuf, PathBuf)>) {
        pairs.retain(|(from, to)| from != to);
        let selected = pairs.iter().map(|(_, to)| to.clone()).collect();
        // What is inside of others goes first, as long as its path is right.
        let depth = |path: &Path| path.components().count();
        pairs.sort_by_key(|(from, _)| Reverse(depth(from)));
        let mut changes = Vec::new();
        for level in pairs.chunk_by(|(a, _), (b, _)| depth(a) == depth(b)) {
            let (mut aside, mut last) = (Vec::new(), Vec::new());
            for (from, to) in level {
                // They may have each other's names, and then have to make way first.
                if exists(to) && !is_same(from, to) {
                    let unique = format!(".sprite-{}-{}", disk::run_number(), aside.len());
                    let free = free_path(from.parent().unwrap_or(from), &unique, "");
                    aside.push((from.clone(), free.clone()));
                    last.push((free, to.clone()));
                } else {
                    last.push((from.clone(), to.clone()));
                }
            }
            aside.append(&mut last);
            if !self.relocate_all(aside, &mut changes) {
                return;
            }
        }
        self.files.history.add(t!("files.changes.rename"), changes);
        self.changed_files(selected);
    }

    /// What would move into a folder, without what is there already. `None` if
    /// that is nothing, or a folder would go into itself.
    pub(super) fn movable(paths: &[PathBuf], folder: &Path) -> Option<Vec<PathBuf>> {
        if paths.iter().any(|path| folder.starts_with(path)) {
            return None;
        }
        let moving = paths.iter().filter(|path| path.parent() != Some(folder));
        Some(moving.cloned().collect::<Vec<_>>()).filter(|moving| !moving.is_empty())
    }

    pub(super) fn move_files(&mut self, paths: &[PathBuf], folder: &Path) {
        let mut changes = Vec::new();
        if self.move_into(paths, folder, &mut changes) {
            self.files.history.add(t!("files.changes.move"), changes);
        }
    }

    fn move_into(&mut self, paths: &[PathBuf], folder: &Path, changes: &mut Vec<Change>) -> bool {
        let mut places = Vec::new();
        for path in Self::movable(paths, folder).unwrap_or_default() {
            let to = place_in(folder, &path);
            // One at a time, as several can have the same name.
            if !self.relocate_all(vec![(path, to.clone())], changes) {
                return false;
            }
            places.push(to);
        }
        self.reveal_inside(folder);
        self.changed_files(places);
        true
    }

    /// Puts files into a folder made for them, which is then named.
    pub(super) fn move_to_new_folder(&mut self, paths: &[PathBuf]) {
        let Some(parent) = paths.first().and_then(|path| path.parent()) else {
            return;
        };
        let folder = free_path(parent, t!("files.changes.new_folder"), "");
        if let Err(e) = fs::create_dir(&folder) {
            return self.fail(key!("could_not.make"), &folder, &e.to_string());
        }
        let mut changes = vec![Change::MadeFolder(folder.clone())];
        if self.move_into(paths, &folder, &mut changes) {
            self.files.history.add(t!("files.changes.new_folder"), changes);
            self.files.arriving.clear();
            self.name_new(folder);
        }
    }

    /// Copies files into a folder, or each next to itself.
    pub(super) fn copy_files(&mut self, paths: &[PathBuf], folder: Option<&Path>) {
        let (mut changes, mut places) = (Vec::new(), Vec::new());
        for path in paths {
            let Some(target) = folder.or(path.parent()) else {
                continue;
            };
            let to = place_in(target, path);
            let copied = if target.starts_with(path) {
                Err(t!("files.changes.a_folder_cant_be_copied_into_itself").to_owned())
            } else {
                copy_all(path, &to).map_err(|e| e.to_string())
            };
            if copied.is_ok() {
                places.push(to.clone());
            }
            // Even a part of a folder can be taken back.
            if exists(&to) {
                changes.push(Change::Added { path: to, trashed: None });
            }
            if let Err(e) = copied {
                self.fail(key!("could_not.copy"), path, &e);
            }
        }
        if let Some(folder) = folder {
            self.reveal_inside(folder);
        }
        self.files.history.add(t!("files.changes.copy"), changes);
        self.changed_files(places);
    }

    pub(super) fn discard_files(&mut self, paths: &[PathBuf]) {
        let mut changes = Vec::new();
        for path in paths {
            match self.discard(path) {
                Ok((trashed, colors)) => {
                    changes.push(Change::Discarded { path: path.clone(), trashed, colors });
                }
                Err(e) => {
                    self.fail(key!("could_not.discard"), path, &e);
                    break;
                }
            }
        }
        self.files.history.add(if IS_WEB { t!("files.changes.delete") } else { t!("files.changes.move_to_trash") }, changes);
        self.changed_files(Vec::new());
    }

    /// Undoes the last step in the list of files, or does it again.
    pub(super) fn step_files(&mut self, back: bool) {
        let history = &mut self.files.history;
        let step = if back { history.undo.pop() } else { history.redo.pop() };
        let Some(Step { label, mut changes }) = step else {
            return;
        };
        if back {
            changes.reverse();
        }
        let (mut done, mut selected) = (Vec::new(), Vec::new());
        for mut change in changes {
            let result = self.apply(&mut change, back);
            let (path, there) = match &change {
                Change::Moved { from, to } => (if back { from } else { to }, true),
                Change::MadeFolder(path) | Change::Added { path, .. } => (path, !back),
                Change::Discarded { path, .. } => (path, back),
            };
            match result {
                Ok(()) => {
                    if there {
                        selected.push(path.clone());
                    }
                    done.push(change);
                }
                // The others may still work.
                Err(e) => {
                    let path = path.clone();
                    self.fail(if back { key!("could_not.undo") } else { key!("could_not.redo") }, &path, &e);
                }
            }
        }
        if back {
            done.reverse();
        }
        if !done.is_empty() {
            let history = &mut self.files.history;
            let list = if back { &mut history.redo } else { &mut history.undo };
            list.push(Step { label, changes: done });
        }
        self.changed_files(selected);
    }
}

#[cfg(test)]
mod tests {
    use eframe::egui::Context;

    use super::*;

    /// An app with a folder open that has some files, and its own trash.
    fn sample(test: &str) -> (App, PathBuf) {
        let folder = std::env::temp_dir().join(format!("sprite-changes-{test}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&folder);
        fs::create_dir_all(folder.join("enemies/bosses")).unwrap();
        for file in ["a.png", "b.png", "c.gpl", "enemies/a.png", "enemies/bosses/x.png"] {
            fs::write(folder.join(file), file).unwrap();
        }
        let mut app = App::new(&Context::default());
        app.open_folder(folder.clone());
        app.files.discard = |path| {
            let trash = std::env::temp_dir().join(format!("sprite-changes-trash-{}", std::process::id()));
            fs::create_dir_all(&trash)?;
            let place = place_in(&trash, path);
            fs::rename(path, &place)?;
            Ok(Some(place))
        };
        (app, folder)
    }

    /// All files, with what is in them, which is where they were at first.
    fn tree(folder: &Path) -> Vec<(String, String)> {
        let mut found = Vec::new();
        let mut folders = vec![folder.to_owned()];
        while let Some(inner) = folders.pop() {
            for entry in fs::read_dir(inner).unwrap() {
                let path = entry.unwrap().path();
                let place = path.strip_prefix(folder).unwrap().display().to_string().replace('\\', "/");
                if path.is_dir() {
                    folders.push(path);
                    found.push((place, String::new()));
                } else {
                    found.push((place, fs::read_to_string(&path).unwrap()));
                }
            }
        }
        found.sort();
        found
    }

    fn has(folder: &Path, place: &str, content: &str) -> bool {
        tree(folder).contains(&(place.to_owned(), content.to_owned()))
    }

    /// Undoes everything, does it again, and undoes it once more.
    fn check_undo(app: &mut App, folder: &Path, before: &[(String, String)]) {
        let after = tree(folder);
        assert_ne!(after, before);
        for back in [true, false, true] {
            app.step_files(back);
            assert!(app.dialog.is_none());
            assert_eq!(tree(folder), if back { before } else { &after });
        }
    }

    #[test]
    fn several_files_get_numbers() {
        let (mut app, folder) = sample("numbers");
        fs::write(folder.join("new_file_2.png"), "taken").unwrap();
        let before = tree(&folder);
        let paths = ["a.png", "b.png", "c.gpl"].map(|file| folder.join(file));
        let pairs = numbered(&paths, " New_File.PNG ").unwrap();
        assert_eq!(pairs[0].1, folder.join("New_File_1.png"));
        let pairs = numbered(&paths, "new_file.png").unwrap();
        let names: Vec<_> = pairs.iter().map(|(_, to)| name(to)).collect();
        // One of them is taken by a file that is not renamed.
        assert_eq!(names, ["new_file_1.png", "new_file_3.png", "new_file_4.gpl"]);
        app.rename_files(pairs);
        assert!(has(&folder, "new_file_3.png", "b.png") && has(&folder, "new_file_2.png", "taken"));
        check_undo(&mut app, &folder, &before);
        assert!(numbered(&paths, "a/b").is_err() && numbered(&paths, ".png").is_err());
        fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn files_can_take_the_names_of_each_other() {
        let (mut app, folder) = sample("swapping");
        for (file, content) in [("x_1.png", "second"), ("x_2.png", "first")] {
            fs::write(folder.join(file), content).unwrap();
        }
        let before = tree(&folder);
        let paths = ["x_2.png", "x_1.png"].map(|file| folder.join(file));
        app.rename_files(numbered(&paths, "x").unwrap());
        assert!(has(&folder, "x_1.png", "first") && has(&folder, "x_2.png", "second"));
        check_undo(&mut app, &folder, &before);

        // Folders along with what is in them.
        let paths = ["enemies", "enemies/bosses", "enemies/a.png"].map(|file| folder.join(file));
        app.rename_files(numbered(&paths, "e").unwrap());
        assert!(has(&folder, "e_1/e_2/x.png", "enemies/bosses/x.png") && has(&folder, "e_1/e_3.png", "enemies/a.png"));
        check_undo(&mut app, &folder, &before);
        fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn a_failed_rename_leaves_everything_as_it_was() {
        let (mut app, folder) = sample("failing");
        let before = tree(&folder);
        let pair = |from: &str, to: &str| (folder.join(from), folder.join(to));
        // The second one is gone by now.
        app.rename_files(vec![pair("a.png", "z_1.png"), pair("gone.png", "z_2.png")]);
        assert!(app.dialog.take().is_some());
        assert_eq!(tree(&folder), before);
        assert!(app.files.history.undo_label().is_none());
        // Nothing is replaced, whatever was planned.
        assert!(app.relocate(&folder.join("a.png"), &folder.join("b.png")).is_err());
        assert_eq!(tree(&folder), before);
        fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn moving_copying_and_discarding() {
        let (mut app, folder) = sample("moving");
        let before = tree(&folder);
        let enemies = folder.join("enemies");
        let paths = [folder.join("a.png"), folder.join("c.gpl"), enemies.join("a.png")];
        app.folder_colors.set(enemies.join("bosses"), Some(FolderColor::Red));
        app.move_files(&paths, &enemies);
        assert!(has(&folder, "enemies/a 2.png", "a.png") && has(&folder, "enemies/a.png", "enemies/a.png"));
        check_undo(&mut app, &folder, &before);
        assert!(App::movable(std::slice::from_ref(&enemies), &enemies.join("bosses")).is_none());
        assert!(App::movable(&paths[2..], &enemies).is_none());

        app.copy_files(&[folder.join("a.png"), enemies.clone()], None);
        assert!(has(&folder, "a 2.png", "a.png") && has(&folder, "enemies 2/bosses/x.png", "enemies/bosses/x.png"));
        check_undo(&mut app, &folder, &before);
        app.copy_files(std::slice::from_ref(&enemies), Some(&enemies.join("bosses")));
        assert!(app.dialog.take().is_some());
        assert_eq!(tree(&folder), before);

        app.move_to_new_folder(&paths[..2]);
        assert!(has(&folder, "New Folder/c.gpl", "c.gpl"));
        check_undo(&mut app, &folder, &before);

        app.discard_files(&[folder.join("b.png"), enemies.clone()]);
        assert_eq!(tree(&folder).len(), 2);
        assert!(app.folder_colors.of(&enemies.join("bosses"), &folder).is_none());
        check_undo(&mut app, &folder, &before);
        assert!(app.folder_colors.of(&enemies.join("bosses"), &folder).is_some());

        // The real one, as far as it tells where things are.
        if cfg!(target_os = "macos") && std::env::var_os("SPRITE_REAL_TRASH").is_some() {
            app.files.discard = super::super::trash::discard;
            app.discard_files(&[folder.join("b.png")]);
            check_undo(&mut app, &folder, &before);
        }

        // Where the trash does not tell, it has to be put back by hand.
        app.files.discard = |path| fs::remove_file(path).map(|()| None);
        app.discard_files(&[folder.join("b.png")]);
        app.step_files(true);
        assert!(app.dialog.take().is_some());
        assert_eq!(outermost(&[enemies.join("bosses"), enemies.clone(), folder.join("a.png")]).len(), 2);
        fs::remove_dir_all(&folder).unwrap();
        let _ = fs::remove_dir_all(std::env::temp_dir().join(format!("sprite-changes-trash-{}", std::process::id())));
    }
}
