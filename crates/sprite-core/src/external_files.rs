//! Files and extensions that an `.aseprite` file refers to by numbers. They are only
//! names here: nothing opens them, as a file may come from anyone.

use std::{collections::BTreeMap, sync::Arc};

use crate::{Sprite, Tileset};

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ExternalFile {
    /// What it is for, as in the file.
    pub kind: u8,
    pub name: String,
}

/// The tileset of another file that one goes back to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ExternalTileset {
    /// As it is written in the file. That may be anything.
    pub file: String,
    /// Its number there.
    pub id: u32,
}

impl Tileset {
    /// The name of the file that has the original of this tileset, if it is a link.
    pub fn external_file(&self) -> Option<&str> {
        self.external.as_ref().map(|external| external.file.as_str())
    }

    /// Whether its tiles are only in that other file, as far as anyone can tell.
    pub(crate) fn lacks_tiles(&self) -> bool {
        self.external.is_some() && self.tiles.iter().all(|tile| tile.is_blank())
    }
}

impl Sprite {
    /// The names of the files that have the tiles which this sprite lacks.
    pub fn files_with_tiles(&self) -> Vec<&str> {
        let lacking = self.tilesets.iter().filter(|set| set.lacks_tiles());
        let mut files: Vec<&str> = lacking.filter_map(Tileset::external_file).collect();
        files.sort_unstable();
        files.dedup();
        files
    }
}

/// By their numbers. Copies of a sprite share them, as nothing changes them.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct ExternalFiles(Option<Arc<BTreeMap<u32, ExternalFile>>>);

impl ExternalFiles {
    pub(crate) fn new(files: BTreeMap<u32, ExternalFile>) -> Self {
        Self((!files.is_empty()).then(|| Arc::new(files)))
    }

    pub(crate) fn iter(&self) -> impl Iterator<Item = (u32, &ExternalFile)> {
        self.0.iter().flat_map(|files| files.iter()).map(|(id, file)| (*id, file))
    }

    /// Counts them for the undo steps.
    pub(crate) fn count(&self, parts: &mut crate::memory::Parts) {
        let bytes = self.iter().map(|(_, file)| size_of::<(u32, ExternalFile)>() + file.name.len()).sum();
        self.0.iter().for_each(|files| parts.share(files, bytes));
    }
}
