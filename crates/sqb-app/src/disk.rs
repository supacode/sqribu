//! Files, folders, and asking the user for them. All of the app goes through here, as
//! browsers have no disk that a program could just use: there, it is a copy of what
//! the user has chosen, and changes follow behind.

#[cfg_attr(target_arch = "wasm32", path = "disk/web.rs")]
#[cfg_attr(not(target_arch = "wasm32"), path = "disk/native.rs")]
mod system;

use std::path::{Path, PathBuf};

pub use system::*;

/// What a file is chosen for, and what the window for that starts with.
#[derive(Clone, Default)]
pub struct FileDialog {
    /// Browsers do not show it.
    title: String,
    name: String,
    folder: Option<PathBuf>,
    /// Kinds of files, with their extensions.
    filters: Vec<(String, Vec<String>)>,
}

/// What the user is to choose.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Wanted {
    File,
    Files,
    Folder,
    /// A place for a file, which may be there already.
    Save,
}

impl FileDialog {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn set_title(mut self, title: impl Into<String>) -> Self {
        self.title = title.into();
        self
    }

    pub fn set_file_name(mut self, name: impl Into<String>) -> Self {
        self.name = name.into();
        self
    }

    pub fn set_directory(mut self, folder: impl AsRef<Path>) -> Self {
        self.folder = Some(folder.as_ref().to_owned());
        self
    }

    pub fn add_filter(mut self, name: impl Into<String>, extensions: &[impl ToString]) -> Self {
        self.filters.push((name.into(), extensions.iter().map(ToString::to_string).collect()));
        self
    }
}
