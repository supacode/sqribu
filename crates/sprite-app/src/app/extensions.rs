//! Extensions: folders with a package.json, which bring along scripts, palettes and
//! more. They come as zip files.

mod installing;
mod keys;
mod package;
mod places;
pub(super) mod running;
mod themes;
mod window;

use std::{
    collections::BTreeSet,
    path::{Path, PathBuf},
};

use sprite_core::{Color, ColorNames, DitherMatrix};

use super::{
    App, Dialog,
    dither_patterns::{OwnPattern, read_pattern},
    has_extension,
    keymap::ExtraKey,
    palettes::read_palette,
};
use crate::disk::fs;
use installing::Offer;
use keys::OwnKey;
use package::{Kind, Package, Part};
pub(super) use places::Place;
use running::Scripted;
pub(super) use themes::Look;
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
    /// What of it can't be used, and why.
    problems: Vec<String>,
}

/// A palette of an extension.
pub(super) struct GivenPalette {
    pub(super) id: String,
    /// The name of the extension.
    pub(super) from: String,
    pub(super) colors: Vec<Color>,
    pub(super) names: ColorNames,
}

/// A pattern of an extension to mix colors by.
struct GivenMatrix {
    id: String,
    name: String,
    matrix: DitherMatrix,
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
    palettes: Vec<GivenPalette>,
    matrices: Vec<GivenMatrix>,
    themes: Vec<themes::GivenTheme>,
    /// For commands of the app, and for those that extensions add.
    shortcuts: Vec<ExtraKey>,
    own_shortcuts: Vec<OwnKey>,
    /// Those with scripts.
    pub(super) scripted: Scripted,
    /// The key of the one that was chosen. It can be gone for a while.
    pub(super) theme: Option<String>,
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
                    self.broken.push((name, t!("extensions.there_is_another_one_with_the_name", name = package.name)));
                }
                Ok(package) => {
                    let on = !self.off.contains(&package.name);
                    self.list.push(Extension { folder, package, on, problems: Vec::new() });
                }
                Err(problem) => self.broken.push((name, problem)),
            }
        }
    }

    /// Reads the palettes, patterns and so on of those that are on.
    fn read_parts(&mut self) {
        self.palettes.clear();
        self.matrices.clear();
        self.themes.clear();
        self.shortcuts.clear();
        self.own_shortcuts.clear();
        for extension in &mut self.list {
            let Extension { folder, package, on, problems } = extension;
            problems.clear();
            let mut say = |part: &Part, problem: String| problems.push(format!("{}: {problem}", part.name));
            if !*on {
                continue;
            }
            for part in package.parts(Kind::Palettes) {
                match small(&folder.join(&part.path)).and_then(|path| read_palette(&path)) {
                    Ok((colors, names)) => {
                        self.palettes.push(GivenPalette { id: part.id.clone(), from: package.title.clone(), colors, names });
                    }
                    Err(problem) => say(part, problem),
                }
            }
            for part in package.parts(Kind::Matrices) {
                match small(&folder.join(&part.path)).and_then(|path| read_pattern(&path)) {
                    Ok(matrix) => self.matrices.push(GivenMatrix { id: part.id.clone(), name: part.name.clone(), matrix }),
                    Err(problem) => say(part, problem),
                }
            }
            for part in package.parts(Kind::Themes) {
                let text = small(&folder.join(&part.path).join("theme.xml")).and_then(|path| fs::read_to_string(path).map_err(|e| e.to_string()));
                match text.and_then(|text| themes::read_theme(&text)) {
                    Ok(colors) => self.themes.push(themes::GivenTheme { key: format!("{}/{}", package.name, part.id), name: part.name.clone(), colors }),
                    Err(problem) => say(part, problem),
                }
            }
            for part in package.parts(Kind::Keys) {
                let text = small(&folder.join(&part.path)).and_then(|path| fs::read_to_string(path).map_err(|e| e.to_string()));
                match text.and_then(|text| keys::read_keys(&text)) {
                    Ok((found, own)) => {
                        self.shortcuts.extend(found);
                        self.own_shortcuts.extend(own);
                    }
                    Err(problem) => say(part, problem),
                }
            }
        }
    }

    pub(super) fn palettes(&self) -> &[GivenPalette] {
        &self.palettes
    }

    pub(super) fn matrix(&self, id: &str) -> Option<&DitherMatrix> {
        self.matrices.iter().find(|given| given.id == id).map(|given| &given.matrix)
    }

    /// The patterns by their names.
    pub(super) fn patterns(&self) -> Vec<OwnPattern> {
        self.matrices.iter().map(|given| OwnPattern::new(&given.name, given.matrix.clone())).collect()
    }
}

/// Files that are read at every start may not be too large for that.
fn small(path: &Path) -> Result<PathBuf, String> {
    const MOST: u64 = 4 << 20;
    match fs::metadata(path).map_err(|e| e.to_string())?.len() {
        0..=MOST => Ok(path.to_owned()),
        _ => Err(t!("extensions.it_is_larger_than_value_mb", value = MOST >> 20)),
    }
}

impl App {
    /// Has extensions in a folder. They are only there after this.
    pub fn use_extensions(&mut self, folder: PathBuf) {
        installing::finish_all(&folder);
        self.extensions.folder = Some(folder);
        self.extensions.look();
        self.use_extension_parts();
    }

    /// Has the app use what the extensions bring along that are on.
    fn use_extension_parts(&mut self) {
        self.extensions.read_parts();
        self.use_shortcuts_of_extensions();
        self.follow_theme();
        self.start_extensions();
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
            self.stop_extension(&name);
            self.extensions.off.insert(name);
        }
        self.use_extension_parts();
    }

    /// Installs what was offered, in place of the version that is there. It is turned
    /// on, as that is what someone wants who installs it.
    fn install_extension(&mut self, offer: &Offer) -> Result<(), String> {
        let folder = self.extensions.folder.clone().ok_or(t!("extensions.there_is_no_folder_for_extensions"))?;
        let name = &offer.package.name;
        let there = self.extensions.get(name).map(|extension| extension.folder.clone());
        // It writes down what it wants to remember, which the new version finds.
        self.stop_extension(name);
        let done = offer.install(&there.unwrap_or_else(|| folder.join(name)));
        if done.is_ok() {
            self.extensions.off.remove(name);
        }
        self.extensions.look();
        self.use_extension_parts();
        done
    }

    fn remove_extension(&mut self, name: &str) -> Result<(), String> {
        let Some(folder) = self.extensions.get(name).map(|extension| extension.folder.clone()) else {
            return Ok(());
        };
        self.stop_extension(name);
        let done = installing::remove(&folder);
        if done.is_ok() {
            self.extensions.off.remove(name);
            self.extensions.theme.take_if(|key| key.split('/').next() == Some(name));
        }
        self.extensions.look();
        self.use_extension_parts();
        done
    }

    /// Removes all that were installed. Returns what did not work.
    pub(super) fn remove_extensions(&mut self) -> Vec<String> {
        let installed = self.extensions.list.iter().filter(|extension| installing::can_remove(&extension.folder));
        let names: Vec<String> = installed.map(|extension| extension.package.name.clone()).collect();
        let removed = names.iter().map(|name| self.remove_extension(name).map_err(|e| t!("extensions.could_not_remove_name_error", name = name, error = e)));
        removed.filter_map(Result::err).collect()
    }

    /// The folder of the app, which has the settings and everything else it keeps.
    pub(super) fn settings_folder(&self) -> Option<PathBuf> {
        Some(self.extensions.folder.as_ref()?.parent()?.to_owned())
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
