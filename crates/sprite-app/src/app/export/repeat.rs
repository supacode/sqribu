//! Writing exports, and doing the last one of a sprite again without a dialog.

use std::{
    collections::HashSet,
    path::{Path, PathBuf},
};

use eframe::egui::Ui;
use sprite_core::{Color, StillFrames, encode_png};

use super::{App, Dialog, GifSettings, SheetSettings, stills::StillSettings, theme};
use crate::{app::{outside::Known, slices::on_canvas}, widgets::primary_button};

/// What to export, with all that was chosen for it.
#[derive(Clone)]
pub(in crate::app) enum Export {
    Gif(GifSettings, Option<Color>),
    /// Also of tiles.
    Sheet(SheetSettings),
    Frame(StillSettings, usize),
    Frames(StillSettings),
    Slice { slice: usize, frame: usize },
}

/// What was exported last, to do it again.
pub(in crate::app) struct LastExport {
    export: Export,
    /// A file, or a folder for several frames.
    place: PathBuf,
    /// What it is about can be somewhere else by now.
    names: Names,
    files: Vec<(PathBuf, Known)>,
}

/// Those of what an export is about, as far as it has them.
#[derive(Default)]
struct Names {
    layer: Option<String>,
    tag: Option<String>,
    tileset: Option<String>,
    slice: Option<String>,
}

/// Files that would be replaced, and what to go on with.
pub(in crate::app) struct Replacing {
    pub(super) export: Export,
    pub(super) place: PathBuf,
    /// All that are there already.
    pub(super) there: HashSet<PathBuf>,
    /// How many of them to ask about.
    pub(super) asked: usize,
    /// Of so many files.
    pub(super) count: usize,
    pub(super) again: bool,
}

/// Where a file goes, and what will be in it.
pub(super) type NewFile = (PathBuf, Vec<u8>);
/// A file that could not be written, and why.
pub(super) type Failure = (PathBuf, String);

impl Export {
    fn layer(&mut self) -> Option<&mut usize> {
        match self {
            Self::Gif(settings, _) => settings.layer.as_mut(),
            Self::Sheet(settings) => settings.options.layer.as_mut(),
            Self::Frame(settings, _) | Self::Frames(settings) => settings.layer.as_mut(),
            Self::Slice { .. } => None,
        }
    }

    fn tag(&mut self) -> Option<&mut usize> {
        match self {
            Self::Gif(settings, _) => settings.tag.as_mut(),
            Self::Sheet(settings) => settings.options.tag.as_mut(),
            Self::Frames(StillSettings { frames: StillFrames::Tag(tag), .. }) => Some(tag),
            _ => None,
        }
    }

    fn tileset(&mut self) -> Option<&mut usize> {
        if let Self::Sheet(settings) = self { settings.tileset.as_mut() } else { None }
    }

    fn slice(&mut self) -> Option<&mut usize> {
        match self {
            Self::Slice { slice, .. } => Some(slice),
            Self::Gif(settings, _) => settings.part.slice(),
            Self::Sheet(settings) => settings.part.slice(),
            Self::Frame(settings, _) | Self::Frames(settings) => settings.part.slice(),
        }
    }

    /// The last frame that it needs, if it is about certain ones.
    fn last_frame(&self) -> usize {
        match self {
            Self::Frame(_, frame) | Self::Slice { frame, .. } => *frame,
            Self::Frames(StillSettings { frames: StillFrames::Range { to, .. }, .. }) => *to,
            _ => 0,
        }
    }
}

/// Where something is now that had this place and name.
fn found(names: &[&str], place: usize, name: &str) -> Option<usize> {
    if names.get(place) == Some(&name) { Some(place) } else { names.iter().position(|known| *known == name) }
}

impl App {
    /// Exports, and remembers it for the next time. Returns whether it worked.
    pub(in crate::app) fn export_to(&mut self, export: Export, place: &Path, there: &HashSet<PathBuf>, again: bool) -> bool {
        let written = match &export {
            Export::Frames(settings) => self.write_series(settings, place, there, again),
            _ => self.contents(&export, place, again).and_then(|files| {
                let write = |(path, bytes): NewFile| match std::fs::write(&path, &bytes) {
                    Ok(()) => Ok((path, Known::new(&bytes))),
                    Err(e) => Err((path, e.to_string())),
                };
                files.into_iter().map(write).collect()
            }),
        };
        match written {
            Ok(files) => {
                if let Some((path, _)) = files.first() {
                    self.wrote(path);
                }
                let mut export = export;
                let names = self.names_in(&mut export);
                self.project.last_export = Some(LastExport { export, place: place.to_owned(), names, files });
                true
            }
            Err((path, error)) => {
                self.fail("export", &path, &error);
                false
            }
        }
    }

    /// The files of everything but a series, which could be too much at once.
    fn contents(&self, export: &Export, place: &Path, again: bool) -> Result<Vec<NewFile>, Failure> {
        let sprite = self.project.doc.sprite();
        let bytes = match export {
            Export::Sheet(settings) => return self.sheet_files(place, settings, again),
            Export::Gif(settings, background) => self.gif_file(settings, *background),
            Export::Frame(settings, frame) => self.stills(settings).and_then(|stills| {
                let file = stills.file(*frame, settings.scale, settings.format).map_err(|e| e.to_string())?;
                Ok(file.bytes)
            }),
            Export::Slice { slice, frame } => {
                let key = sprite.slices()[*slice].key(*frame);
                match key.and_then(|key| on_canvas(key.bounds, sprite)) {
                    Some(region) => encode_png(&sprite.flatten_region(*frame, region)).map_err(|e| e.to_string()),
                    None => Err("Nothing of the slice is on the canvas.".into()),
                }
            }
            Export::Frames(_) => Ok(Vec::new()),
        };
        let bytes = bytes.map_err(|e| (place.to_owned(), e))?;
        let mut files = vec![(place.to_owned(), bytes)];
        if let Export::Frame(settings, _) = export {
            files.extend(settings.page(place));
        }
        Ok(files)
    }

    fn names_in(&self, export: &mut Export) -> Names {
        let sprite = self.project.doc.sprite();
        Names {
            layer: export.layer().map(|layer| sprite.layers()[*layer].name.clone()),
            tag: export.tag().map(|tag| sprite.tags()[*tag].name.clone()),
            tileset: export.tileset().map(|tileset| sprite.tilesets()[*tileset].name.clone()),
            slice: export.slice().map(|slice| sprite.slices()[*slice].name.clone()),
        }
    }

    /// Finds what the last export was about, or says what is missing.
    fn export_again(&self, last: &LastExport) -> Result<Export, String> {
        let sprite = self.project.doc.sprite();
        let mut export = last.export.clone();
        let layers: Vec<&str> = sprite.layers().iter().map(|layer| layer.name.as_str()).collect();
        let tags: Vec<&str> = sprite.tags().iter().map(|tag| tag.name.as_str()).collect();
        let tilesets: Vec<&str> = sprite.tilesets().iter().map(|set| set.name.as_str()).collect();
        let slices: Vec<&str> = sprite.slices().iter().map(|slice| slice.name.as_str()).collect();
        let update = |place: Option<&mut usize>, name: &Option<String>, all: &[&str], what: &str| {
            if let (Some(place), Some(name)) = (place, name) {
                *place = found(all, *place, name).ok_or_else(|| {
                    format!("The {what} “{name}” of the last export is no longer there. Export it from the menu again.")
                })?;
            }
            Ok::<_, String>(())
        };
        update(export.layer(), &last.names.layer, &layers, "layer")?;
        update(export.tag(), &last.names.tag, &tags, "tag")?;
        update(export.tileset(), &last.names.tileset, &tilesets, "tileset")?;
        update(export.slice(), &last.names.slice, &slices, "slice")?;
        if export.last_frame() >= sprite.frames().len() {
            return Err("The frames of the last export are no longer all there. Export them from the menu again.".into());
        }
        Ok(export)
    }

    fn places_of(&self, export: &Export, place: &Path) -> Result<Vec<PathBuf>, String> {
        Ok(match export {
            Export::Frames(settings) => {
                settings.with_pages(self.still_names(settings)?.into_iter().map(|name| place.join(name)).collect())
            }
            Export::Frame(settings, _) => settings.with_pages(vec![place.to_owned()]),
            Export::Sheet(settings) if settings.data.is_some() => {
                vec![place.to_owned(), place.with_extension(super::JSON)]
            }
            _ => vec![place.to_owned()],
        })
    }

    /// Exports to the same files as last time. Those that something else has
    /// changed since then are only replaced after asking.
    pub(in crate::app) fn repeat_export(&mut self) {
        let Some(last) = &self.project.last_export else {
            return;
        };
        let place = last.place.clone();
        let known = |path: &Path| last.files.iter().any(|(file, known)| file == path && known.is_in(path));
        let checked = self.export_again(last).and_then(|export| {
            let paths = self.places_of(&export, &place)?;
            Ok((export, paths))
        });
        match checked {
            Ok((export, paths)) => match self.already_there(&paths) {
                Ok(there) => {
                    let asked = there.iter().filter(|path| !known(path)).count();
                    let about = Replacing { export, place, there, asked, count: paths.len(), again: true };
                    self.replace_or_ask(about);
                }
                Err((path, error)) => self.fail("export", &path, &error),
            },
            Err(error) => self.message(error),
        }
    }

    /// Which of the files are there. Folders and open files can't be replaced.
    pub(super) fn already_there(&self, paths: &[PathBuf]) -> Result<HashSet<PathBuf>, Failure> {
        let mut there = HashSet::new();
        // A link counts even if it leads nowhere.
        for path in paths.iter().filter(|path| path.symlink_metadata().is_ok()) {
            if path.is_dir() {
                return Err((path.clone(), "There is a folder with this name.".into()));
            }
            if self.tab_of(path).is_some() {
                return Err((path.clone(), "This file is open. Close it first, or choose another name.".into()));
            }
            there.insert(path.clone());
        }
        Ok(there)
    }

    pub(super) fn replace_or_ask(&mut self, about: Replacing) {
        if about.asked == 0 {
            self.export_to(about.export, &about.place, &about.there, about.again);
        } else {
            self.dialog = Some(Dialog::Replace(Box::new(about)));
        }
    }

    pub(in crate::app) fn replace_dialog(&mut self, ui: &mut Ui, about: &Replacing) -> bool {
        let Replacing { asked, count, .. } = *about;
        ui.heading(if asked == 1 { "Replace a file?" } else { "Replace files?" });
        ui.add_space(8.0);
        ui.label(if about.again {
            let were = if asked == 1 { "was" } else { "were" };
            let files = if count == 1 { "file" } else { "files" };
            format!("{asked} of {count} {files} {were} changed or put there by something else since the last export:")
        } else {
            let are = if asked == 1 { "is" } else { "are" };
            let images = if count == 1 { "image" } else { "images" };
            format!("{asked} of {count} {images} {are} already in this folder:")
        });
        ui.colored_label(theme::colors().muted, about.place.display().to_string());
        ui.add_space(12.0);
        ui.horizontal(|ui| {
            if primary_button(ui, "Replace").clicked() {
                self.export_to(about.export.clone(), &about.place, &about.there, about.again);
                return true;
            }
            ui.button("Cancel").clicked()
        })
        .inner
    }
}
