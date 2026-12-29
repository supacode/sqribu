//! Extensions: folders with a package.json, which bring along scripts, palettes and
//! more. They come as zip files.

mod installing;
mod package;
mod window;

use std::{
    collections::BTreeSet,
    fs,
    path::{Path, PathBuf},
};

use super::{App, Dialog, has_extension};
use installing::Offer;
use package::Package;
pub(super) use window::ExtensionsDialog;

const PACKAGE: &str = "package.json";
/// The list of what an installation has put into the folder.
const INFO: &str = "__info.json";
/// What the scripts of an extension want to remember.
const PREFERENCES: &str = "__pref.lua";

/// What the files of extensions end in.
pub(super) const ENDING: &str = "aseprite-extension";

pub(super) struct Extension {
    folder: PathBuf,
    pub(super) package: Package,
    pub(super) on: bool,
}

#[derive(Default)]
pub(super) struct Extensions {
    /// Where they are. Without it there are none.
    folder: Option<PathBuf>,
    /// In alphabetical order.
    list: Vec<Extension>,
    /// The names of folders with something wrong in them, and what it is.
    broken: Vec<(String, String)>,
    /// The names of those that are turned off. They can be gone for a while.
    pub(super) off: BTreeSet<String>,
}

impl Extensions {
    /// Names that only differ in case are the same, as they are for many disks.
    fn place(&self, name: &str) -> Option<usize> {
        let name = name.to_lowercase();
        self.list.iter().position(|extension| extension.package.name.to_lowercase() == name)
    }

    fn get(&self, name: &str) -> Option<&Extension> {
        self.place(name).map(|place| &self.list[place])
    }

    fn look(&mut self) {
        self.list.clear();
        self.broken.clear();
        let entries = self.folder.iter().flat_map(fs::read_dir).flatten().flatten();
        let mut names: Vec<_> = entries.filter_map(|entry| entry.file_name().into_string().ok()).collect();
        names.retain(|name| !name.starts_with('.'));
        names.sort_by_cached_key(|name| (name.to_lowercase(), name.clone()));
        for name in names {
            let folder = self.folder.as_deref().unwrap_or(Path::new("")).join(&name);
            if !folder.join(PACKAGE).is_file() {
                continue;
            }
            match Package::read(&folder) {
                Ok(package) if self.place(&package.name).is_some() => {
                    self.broken.push((name, format!("There is another one with the name {}.", package.name)));
                }
                Ok(package) => {
                    let on = !self.off.contains(&package.name);
                    self.list.push(Extension { folder, package, on });
                }
                Err(problem) => self.broken.push((name, problem)),
            }
        }
    }
}

impl App {
    /// Has extensions in a folder. They are only there after this.
    pub fn use_extensions(&mut self, folder: PathBuf) {
        installing::finish_all(&folder);
        self.extensions.folder = Some(folder);
        self.extensions.look();
    }

    pub(super) fn has_extensions(&self) -> bool {
        self.extensions.folder.is_some()
    }

    pub(super) fn turn_extension(&mut self, name: &str, on: bool) {
        let Some(place) = self.extensions.place(name) else {
            return;
        };
        let extension = &mut self.extensions.list[place];
        extension.on = on;
        let name = extension.package.name.clone();
        if on {
            self.extensions.off.remove(&name);
        } else {
            self.extensions.off.insert(name);
        }
    }

    /// Installs what was offered, in place of the version that is there. It is turned
    /// on, as that is what someone wants who installs it.
    fn install_extension(&mut self, offer: &Offer) -> Result<(), String> {
        let folder = self.extensions.folder.clone().ok_or("There is no folder for extensions.")?;
        let name = &offer.package.name;
        let there = self.extensions.get(name).map(|extension| extension.folder.clone());
        let done = offer.install(&there.unwrap_or_else(|| folder.join(name)));
        if done.is_ok() {
            self.extensions.off.remove(name);
        }
        self.extensions.look();
        done
    }

    fn remove_extension(&mut self, name: &str) -> Result<(), String> {
        let Some(folder) = self.extensions.get(name).map(|extension| extension.folder.clone()) else {
            return Ok(());
        };
        let done = installing::remove(&folder);
        if done.is_ok() {
            self.extensions.off.remove(name);
        }
        self.extensions.look();
        done
    }

    /// Asks whether to install extensions from files, one after the other.
    pub(super) fn offer_extensions(&mut self, paths: Vec<PathBuf>) {
        if paths.is_empty() || !self.has_extensions() {
            return;
        }
        match &mut self.dialog {
            Some(Dialog::Extensions(dialog)) => dialog.offer(paths),
            other => {
                let mut dialog = ExtensionsDialog::default();
                dialog.offer(paths);
                // It may be about other files that were dropped too.
                if let Some(Dialog::Message(text)) = other.take() {
                    dialog.say(text);
                }
                self.dialog = Some(Dialog::Extensions(Box::new(dialog)));
            }
        }
    }
}

/// Whether it is the file of an extension, going by its name.
pub(super) fn is_extension(path: &Path) -> bool {
    has_extension(path, &[ENDING])
}
