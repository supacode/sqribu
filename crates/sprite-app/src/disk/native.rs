//! The disk of the computer.

use std::path::{Path, PathBuf};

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
