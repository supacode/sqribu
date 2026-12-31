//! The disk of the computer.

use std::{
    io,
    path::{Path, PathBuf},
};

use sprite_core::brand::APP_SLUG;

use super::{FileDialog, Wanted};

pub use std::fs;

pub fn exists(path: impl AsRef<Path>) -> bool {
    path.as_ref().exists()
}

pub fn is_file(path: impl AsRef<Path>) -> bool {
    path.as_ref().is_file()
}

pub fn is_dir(path: impl AsRef<Path>) -> bool {
    path.as_ref().is_dir()
}

/// The whole path, whether something is there or not.
pub fn absolute(path: impl AsRef<Path>) -> PathBuf {
    let path = path.as_ref();
    std::path::absolute(path).unwrap_or_else(|_| path.to_owned())
}

/// Tells this run from others that go on at the same time.
pub fn run_number() -> u32 {
    std::process::id()
}

/// Where the app keeps what belongs to it.
pub fn storage_folder() -> Option<PathBuf> {
    eframe::storage_dir(APP_SLUG)
}

/// What the app was called before, as in `APP_SLUG`.
const EARLIER_SLUG: &str = "sprite";

/// Brings along what the app kept under its earlier name. Has to come before anything
/// is read or written there.
pub fn move_earlier_storage() -> io::Result<()> {
    match (eframe::storage_dir(EARLIER_SLUG), storage_folder()) {
        (Some(from), Some(to)) => move_storage(&from, &to),
        _ => Ok(()),
    }
}

/// Leaves everything as it is if there is something in the new place already.
fn move_storage(from: &Path, to: &Path) -> io::Result<()> {
    if to.exists() || !from.is_dir() {
        return Ok(());
    }
    if let Some(parent) = to.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::rename(from, to)
}

pub fn temp_folder() -> PathBuf {
    std::env::temp_dir()
}

/// Waits for the user. There is nothing if that was cancelled.
pub fn choose(dialog: FileDialog, wanted: Wanted) -> Vec<PathBuf> {
    let mut window = rfd::FileDialog::new();
    if !dialog.title.is_empty() {
        window = window.set_title(dialog.title);
    }
    if !dialog.name.is_empty() {
        window = window.set_file_name(dialog.name);
    }
    if let Some(folder) = dialog.folder {
        window = window.set_directory(folder);
    }
    for (name, extensions) in dialog.filters {
        window = window.add_filter(name, &extensions);
    }
    let one = |path: Option<PathBuf>| path.into_iter().collect();
    match wanted {
        Wanted::File => one(window.pick_file()),
        Wanted::Files => window.pick_files().unwrap_or_default(),
        Wanted::Folder => one(window.pick_folder()),
        Wanted::Save => one(window.save_file()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn storage_moves_once_and_replaces_nothing() {
        let folder = std::env::temp_dir().join(format!("sqribu-storage-{}", std::process::id()));
        let _ = fs::remove_dir_all(&folder);
        let (from, to) = (folder.join("old"), folder.join("new/data"));
        move_storage(&from, &to).unwrap();
        assert!(!to.exists());

        fs::create_dir_all(from.join("backups")).unwrap();
        fs::write(from.join("app.ron"), "first").unwrap();
        move_storage(&from, &to).unwrap();
        assert!(!from.exists() && to.join("backups").is_dir());

        fs::create_dir_all(&from).unwrap();
        fs::write(from.join("app.ron"), "second").unwrap();
        move_storage(&from, &to).unwrap();
        assert_eq!(fs::read_to_string(to.join("app.ron")).unwrap(), "first");
        assert!(from.exists());
        fs::remove_dir_all(&folder).unwrap();
    }
}
