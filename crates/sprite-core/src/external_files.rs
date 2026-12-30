//! Files and extensions that an `.aseprite` file refers to by numbers. They are only
//! names here: nothing opens them, as a file may come from anyone.

use std::{collections::BTreeMap, sync::Arc};

use crate::{Document, Sprite, Tileset};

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

/// The kind of entry for the extension that takes care of the tiles.
const TILE_PLUGIN: u8 = 3;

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

impl Sprite {
    /// The name of the extension that takes care of the tiles, if there is one.
    pub fn tile_plugin(&self) -> Option<&str> {
        self.external_files.iter().find(|(_, file)| file.kind == TILE_PLUGIN).map(|(_, file)| file.name.as_str())
    }
}

impl Document {
    /// An empty name is for none.
    pub fn set_tile_plugin(&mut self, name: &str) {
        if self.sprite().tile_plugin().unwrap_or_default() == name {
            return;
        }
        let files = self.sprite().external_files.iter().filter(|(_, file)| file.kind != TILE_PLUGIN);
        let mut files: BTreeMap<u32, ExternalFile> = files.map(|(id, file)| (id, file.clone())).collect();
        if let Some(id) = (1..).find(|id| !files.contains_key(id)).filter(|_| !name.is_empty()) {
            files.insert(id, ExternalFile { kind: TILE_PLUGIN, name: name.to_owned() });
        }
        self.named(t!("core.external_files.sprite_properties")).edit(None, |state| state.sprite.external_files = ExternalFiles::new(files));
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

#[cfg(test)]
mod tests {
    use crate::Document;

    #[test]
    fn the_extension_for_the_tiles_is_kept_in_files() {
        let mut doc = Document::new(1, 1);
        doc.set_tile_plugin("someone/tiles");
        doc.set_tile_plugin("someone/others");
        let again = crate::decode_aseprite(&crate::encode_aseprite(doc.sprite())).unwrap().sprite;
        assert_eq!(again.tile_plugin(), Some("someone/others"));
        doc.set_tile_plugin("");
        assert_eq!(doc.sprite().tile_plugin(), None);
        doc.undo();
        doc.undo();
        assert_eq!(doc.sprite().tile_plugin(), Some("someone/tiles"));
    }
}
