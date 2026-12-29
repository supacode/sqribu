//! The chunk with the names of other files and of extensions. Everything else
//! refers to them by their numbers.

use std::collections::{BTreeMap, HashMap, hash_map::Entry};

use super::{EXTERNAL_FILES, Reader, Result, chunk, put_string, put32};
use crate::{Sprite, UserData, external_files::ExternalFile};

/// What an entry is for. There are others, which only have to be kept.
const TILESET_FILE: u8 = 1;
const EXTENSION: u8 = 2;

pub(super) type Entries = BTreeMap<u32, ExternalFile>;

/// Adds what a chunk has to the entries so far.
pub(super) fn read(data: &mut Reader<'_>, entries: &mut Entries) -> Result<()> {
    let count = data.u32()?;
    data.bytes(8)?;
    for _ in 0..count {
        let id = data.u32()?;
        let kind = data.u8()?;
        data.bytes(7)?;
        entries.insert(id, ExternalFile { kind, name: data.string()? });
    }
    Ok(())
}

/// The name of the extension with a number.
pub(super) fn extension_name(entries: &Entries, id: u32) -> String {
    // Aseprite calls those without a name the same.
    entries.get(&id).map_or_else(|| format!("__missed__{id}"), |file| file.name.clone())
}

/// The numbers to write for names.
#[derive(Default)]
pub(super) struct Links<'a> {
    entries: BTreeMap<u32, (u8, &'a str)>,
    ids: HashMap<(u8, &'a str), u32>,
    next: u32,
}

impl<'a> Links<'a> {
    /// What a sprite came with keeps its numbers, even if nothing refers to it any more.
    pub(super) fn of(sprite: &'a Sprite) -> Self {
        let mut links = Self { next: 1, ..Self::default() };
        for (id, file) in sprite.external_files.iter() {
            links.entries.insert(id, (file.kind, &file.name));
            // The user's own properties have the number 0.
            if id != 0 || file.kind != EXTENSION {
                links.ids.entry((file.kind, &file.name)).or_insert(id);
            }
        }
        for tileset in &sprite.tilesets {
            tileset.external_file().into_iter().for_each(|file| links.add(TILESET_FILE, file));
            links.add_extensions(&tileset.user_data);
            tileset.notes.values().for_each(|data| links.add_extensions(data));
        }
        links.add_extensions(&sprite.user_data);
        for layer in &sprite.layers {
            links.add_extensions(&layer.user_data);
            layer.cels.all_user_data().for_each(|data| links.add_extensions(data));
        }
        let extensions = sprite.tags.iter().map(|tag| &tag.extensions);
        for data in extensions.chain(sprite.slices.iter().map(|slice| &slice.extensions)) {
            data.iter().for_each(|(name, _)| links.add(EXTENSION, name));
        }
        links
    }

    fn add_extensions(&mut self, data: &'a UserData) {
        data.extensions.iter().for_each(|(name, _)| self.add(EXTENSION, name));
    }

    fn add(&mut self, kind: u8, name: &'a str) {
        if let Entry::Vacant(entry) = self.ids.entry((kind, name)) {
            while self.entries.contains_key(&self.next) {
                self.next += 1;
            }
            entry.insert(self.next);
            self.entries.insert(self.next, (kind, name));
        }
    }

    pub(super) fn tileset_file(&self, name: &str) -> u32 {
        self.ids[&(TILESET_FILE, name)]
    }

    pub(super) fn extension(&self, name: &str) -> u32 {
        self.ids[&(EXTENSION, name)]
    }

    /// Whether these are the entries.
    pub(super) fn are(&self, entries: &Entries) -> bool {
        let own = self.entries.iter().map(|(id, (kind, name))| (*id, *kind, *name));
        own.eq(entries.iter().map(|(id, file)| (*id, file.kind, file.name.as_str())))
    }

    /// Nothing if there are no entries.
    pub(super) fn write(&self) -> Option<Vec<u8>> {
        if self.entries.is_empty() {
            return None;
        }
        let mut body = Vec::new();
        put32(&mut body, self.entries.len() as u32);
        body.extend([0; 8]);
        for (id, (kind, name)) in &self.entries {
            put32(&mut body, *id);
            body.push(*kind);
            body.extend([0; 7]);
            put_string(&mut body, name);
        }
        Some(chunk(EXTERNAL_FILES, &body))
    }
}
