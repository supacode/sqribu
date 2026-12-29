//! Files and extensions that an `.aseprite` file refers to by numbers. They are only
//! names here: nothing opens them.

use std::{collections::BTreeMap, sync::Arc};

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ExternalFile {
    /// What it is for, as in the file.
    pub kind: u8,
    pub name: String,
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
