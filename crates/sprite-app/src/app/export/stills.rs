//! The dialogs for exporting frames as images: the current one, or a series.

use std::{
    collections::HashSet,
    io::Write as _,
    path::{Path, PathBuf},
};

use eframe::egui::{DragValue, TextureHandle, TextureOptions, Ui};
use sprite_core::{ImageFormat, StillFrames, StillScale, Stills};

use super::{
    App, DIALOG_GAP, Dialog, MARKS, dialog_buttons, enter_pressed, explain, number_field, paint_picture, pattern_field,
    picture_box, reduced, stem, theme,
};
use crate::widgets::primary_button;

/// Those that can be written.
const FORMATS: [(ImageFormat, &str); 4] = [
    (ImageFormat::Png, "PNG image"),
    (ImageFormat::Bmp, "BMP image"),
    (ImageFormat::Tga, "TGA image"),
    (ImageFormat::Qoi, "QOI image"),
];
/// Reduced to one of so many pixels.
const PARTS: [u32; 5] = [8, 6, 4, 3, 2];
/// Most times that an image can be enlarged.
const MAX_TIMES: u32 = 20;

/// How frames were exported as images last time.
#[derive(Clone, PartialEq)]
pub(in crate::app) struct StillSettings {
    /// Instead of everything visible.
    layer: Option<usize>,
    format: ImageFormat,
    scale: StillScale,
    /// Those of a series.
    frames: StillFrames,
    /// What the images of a series are called. Empty for the usual.
    pattern: String,
}

impl Default for StillSettings {
    fn default() -> Self {
        Self { layer: None, format: ImageFormat::Png, scale: StillScale::default(), frames: StillFrames::All, pattern: String::new() }
    }
}

/// A picture of what gets exported, or why that is not possible.
#[derive(Default)]
pub(in crate::app) struct StillPreview {
    /// Whether it is about several frames, rather than the current one.
    series: bool,
    made_for: Option<StillSettings>,
    result: Option<Result<(TextureHandle, String), String>>,
    /// The names of a series, unless there is a problem.
    names: Vec<String>,
    /// Whether it says that the palette gets lost.
    loses_palette: bool,
}

/// Images that would take the place of other files.
pub(in crate::app) struct Replacing {
    folder: PathBuf,
    there: HashSet<PathBuf>,
    /// Of so many images.
    count: usize,
}

impl App {
    pub(in crate::app) fn ask_about_frame(&mut self) {
        self.ask_about_stills(false);
    }

    pub(in crate::app) fn ask_about_frames(&mut self) {
        self.ask_about_stills(true);
    }

    fn ask_about_stills(&mut self, series: bool) {
        self.project.playback = None;
        let sprite = self.project.doc.sprite();
        let stills = &mut self.project.stills;
        stills.layer = stills.layer.filter(|layer| *layer < sprite.layers().len());
        match stills.frames {
            StillFrames::Tag(tag) if tag >= sprite.tags().len() => stills.frames = StillFrames::All,
            StillFrames::Range { .. } => {
                let (from, to) = stills.frames.range(sprite);
                stills.frames = StillFrames::Range { from, to };
            }
            _ => {}
        }
        self.dialog = Some(Dialog::Still(StillPreview { series, ..StillPreview::default() }));
    }

    pub(in crate::app) fn still_dialog(&mut self, ui: &mut Ui, preview: &mut StillPreview) -> bool {
        let enter = enter_pressed(ui.ctx());
        ui.heading(if preview.series { "Export frames as images" } else { "Export frame" });
        ui.add_space(4.0);
        self.still_preview(ui, preview);
        ui.add_space(4.0);
        let mut settings = self.project.stills.clone();
        if preview.series {
            self.series_fields(ui, &mut settings);
            ui.add_space(4.0);
        }
        self.still_fields(ui, &mut settings);
        if let [first, .., last] = &preview.names[..] {
            ui.add_space(4.0);
            ui.colored_label(theme::colors().muted, format!("{first} to {last}"));
        }
        palette_note(ui, preview, settings.format);
        ui.add_space(12.0);

        self.project.stills = settings;
        let (export, cancel) = dialog_buttons(ui, "Export…", enter);
        if export && !matches!(preview.result, Some(Err(_))) {
            if preview.series {
                let picked = rfd::FileDialog::new().set_title("Choose a Folder for the Images").pick_folder();
                if let Some(folder) = picked {
                    self.write_frames(&folder);
                    return true;
                }
                return cancel;
            }
            let format = self.project.stills.format;
            // The others are there too, as the name decides.
            let (_, kind) = FORMATS.into_iter().find(|(known, _)| *known == format).unwrap_or(FORMATS[0]);
            if let Some(path) = self.ask_where("", kind, format.extensions()) {
                self.write_frame(&path);
                return true;
            }
        }
        cancel
    }

    /// Which frames there are in a series, and their names.
    fn series_fields(&mut self, ui: &mut Ui, settings: &mut StillSettings) {
        let sprite = self.project.doc.sprite();
        let (from, to) = settings.frames.range(sprite);
        let count = sprite.frames().len();
        let mut names = vec!["All".to_owned(), "Range".to_owned()];
        names.extend(sprite.tags().iter().map(|tag| tag.name.clone()));
        let names: Vec<&str> = names.iter().map(String::as_str).collect();
        let chosen = match settings.frames {
            StillFrames::All => 0,
            StillFrames::Range { .. } => 1,
            StillFrames::Tag(tag) => tag + 2,
        };
        let whole = ui.available_width();
        let third = (whole - 2.0 * DIALOG_GAP) / 3.0;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = DIALOG_GAP;
            let range = matches!(settings.frames, StillFrames::Range { .. });
            let width = if range { third } else { whole };
            if let Some(chosen) = self.list_field(ui, width, "Frames", &names, chosen) {
                settings.frames = match chosen {
                    0 => StillFrames::All,
                    1 => StillFrames::Range { from, to },
                    tag => StillFrames::Tag(tag - 2),
                };
            } else if range {
                // They are counted from 1.
                let (mut first, mut last) = (from + 1, to + 1);
                number_field(ui, third, "From frame", DragValue::new(&mut first).range(1..=last).speed(0.1));
                number_field(ui, third, "To frame", DragValue::new(&mut last).range(first..=count).speed(0.1));
                settings.frames = StillFrames::Range { from: first - 1, to: last - 1 };
            }
        });
        ui.add_space(4.0);
        let usual = settings.frames.usual_names(self.project.doc.sprite());
        pattern_field(ui, whole, "Names", &mut settings.pattern, &usual).on_hover_text(MARKS);
    }

    fn still_names(&self, settings: &StillSettings) -> Result<Vec<String>, String> {
        let sprite = self.project.doc.sprite();
        let usual = settings.frames.usual_names(sprite);
        let pattern = if settings.pattern.trim().is_empty() { &usual } else { &settings.pattern };
        let title = stem(Path::new(&self.project.file_name()));
        let names = settings.frames.names(sprite, settings.layer, pattern, &title, settings.format);
        names.map_err(|e| e.to_string())
    }

    fn still_fields(&mut self, ui: &mut Ui, settings: &mut StillSettings) {
        let column = (ui.available_width() - DIALOG_GAP) / 2.0;
        self.layers_field(ui, ui.available_width(), &mut settings.layer);
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = DIALOG_GAP;
            let names = FORMATS.map(|(format, _)| format.name());
            let chosen = FORMATS.iter().position(|(format, _)| *format == settings.format).unwrap_or(0);
            if let Some(chosen) = self.list_field(ui, column, "Format", &names, chosen) {
                settings.format = FORMATS[chosen].0;
            }
            let parts = PARTS.into_iter().map(StillScale::Part);
            let scales: Vec<StillScale> = parts.chain((1..=MAX_TIMES).map(StillScale::Times)).collect();
            let names: Vec<String> = scales.iter().map(StillScale::to_string).collect();
            let names: Vec<&str> = names.iter().map(String::as_str).collect();
            let chosen = scales.iter().position(|scale| *scale == settings.scale).unwrap_or(PARTS.len());
            if let Some(chosen) = self.list_field(ui, column, "Size", &names, chosen) {
                settings.scale = scales[chosen];
            }
        });
    }

    fn still_preview(&self, ui: &mut Ui, preview: &mut StillPreview) {
        let settings = &self.project.stills;
        if preview.made_for.as_ref() != Some(settings) {
            let sprite = self.project.doc.sprite();
            let frame = if preview.series { settings.frames.range(sprite).0 } else { self.project.doc.active_frame() };
            let names = if preview.series { self.still_names(settings) } else { Ok(Vec::new()) };
            let stills = Stills::new(sprite, settings.layer);
            let picture = stills.picture(frame, settings.scale).map_err(|e| e.to_string());
            let picture = picture.and_then(|picture| names.map(|names| (picture, names)));
            preview.loses_palette =
                picture.is_ok() && stills.loses_palette(frame, settings.scale, settings.format);
            preview.result = Some(picture.map(|(image, names)| {
                let texture = ui.ctx().load_texture("still", reduced(&image), TextureOptions::NEAREST);
                let size = format!("{} × {} px", image.width(), image.height());
                let caption = match names.len() {
                    0 => size,
                    1 => format!("1 image, {size}"),
                    count => format!("{count} images, {size}"),
                };
                preview.names = names;
                (texture, caption)
            }));
            if matches!(preview.result, Some(Err(_))) {
                preview.names.clear();
            }
            preview.made_for = Some(settings.clone());
        }
        match &preview.result {
            Some(Ok((texture, caption))) => {
                let room = picture_box(ui, 156.0, caption);
                paint_picture(ui, room, texture);
            }
            Some(Err(error)) => {
                let room = picture_box(ui, 156.0, "");
                explain(ui, room, error);
            }
            None => {}
        }
    }

    /// Writes the current frame the way the dialog was set last. The extension
    /// decides about the format.
    pub fn write_frame(&mut self, path: &Path) {
        match self.try_write_frame(path) {
            Ok((path, lost_palette)) => {
                self.wrote(&path);
                if lost_palette {
                    self.message(format!("{} was exported without the palette, which did not fit in that format.", path.display()));
                }
            }
            Err((path, error)) => self.fail("export", &path, &error),
        }
    }

    /// Returns where it is, and whether to tell that the palette is missing.
    fn try_write_frame(&self, path: &Path) -> Result<(PathBuf, bool), (PathBuf, String)> {
        let StillSettings { layer, format, scale, .. } = self.project.stills;
        let extension = path.extension().and_then(|extension| extension.to_str()).unwrap_or_default();
        let (path, chosen) = match ImageFormat::from_extension(extension) {
            Some(chosen) => (path.to_owned(), chosen),
            None => {
                let mut name = path.as_os_str().to_owned();
                name.push(format!(".{}", format.extensions()[0]));
                let path = PathBuf::from(name);
                // The system has only asked about the name without that.
                if path.exists() {
                    return Err((path, "This file is there already. Choose another name.".into()));
                }
                (path, format)
            }
        };
        if !chosen.can_write() {
            let error = format!("Frames can't be exported as {}. Choose PNG, BMP, TGA or QOI.", chosen.name());
            return Err((path, error));
        }
        let stills = Stills::new(self.project.doc.sprite(), layer);
        let written = stills
            .file(self.project.doc.active_frame(), scale, chosen)
            .map_err(|e| e.to_string())
            .and_then(|file| std::fs::write(&path, file.bytes).map(|()| file.lost_palette).map_err(|e| e.to_string()));
        match written {
            // The dialog has told about the format that was chosen there.
            Ok(lost) => Ok((path, lost && chosen != format)),
            Err(error) => Err((path, error)),
        }
    }

    /// Writes a series of images into a folder the way the dialog was set last.
    /// If some of the files are there already, it asks first.
    pub fn write_frames(&mut self, folder: &Path) {
        let names = match self.still_names(&self.project.stills) {
            Ok(names) => names,
            Err(e) => return self.fail("export to", folder, &e),
        };
        let mut there = HashSet::new();
        for path in names.iter().map(|name| folder.join(name)) {
            // A link counts even if it leads nowhere.
            if path.symlink_metadata().is_err() {
                continue;
            }
            if path.is_dir() {
                return self.fail("export", &path, "There is a folder with this name.");
            }
            if self.tab_of(&path).is_some() {
                return self.fail("export", &path, "This file is open. Close it first, or choose another name.");
            }
            there.insert(path);
        }
        if there.is_empty() {
            self.save_frames(folder, &there);
        } else {
            let replacing = Replacing { folder: folder.to_owned(), there, count: names.len() };
            self.dialog = Some(Dialog::Replace(replacing));
        }
    }

    pub(in crate::app) fn replace_dialog(&mut self, ui: &mut Ui, about: &Replacing) -> bool {
        let there = about.there.len();
        ui.heading(if there == 1 { "Replace a file?" } else { "Replace files?" });
        ui.add_space(8.0);
        let are = if there == 1 { "is" } else { "are" };
        let images = if about.count == 1 { "image" } else { "images" };
        ui.label(format!("{there} of {} {images} {are} already in this folder:", about.count));
        ui.colored_label(theme::colors().muted, about.folder.display().to_string());
        ui.add_space(12.0);
        ui.horizontal(|ui| {
            if primary_button(ui, "Replace").clicked() {
                self.save_frames(&about.folder, &about.there);
                return true;
            }
            ui.button("Cancel").clicked()
        })
        .inner
    }

    /// Replaces only the files that are known to be `there`.
    fn save_frames(&mut self, folder: &Path, there: &HashSet<PathBuf>) {
        let settings = self.project.stills.clone();
        let names = match self.still_names(&settings) {
            Ok(names) => names,
            Err(e) => return self.fail("export to", folder, &e),
        };
        let sprite = self.project.doc.sprite();
        let stills = Stills::new(sprite, settings.layer);
        let first = settings.frames.range(sprite).0;
        let (mut plain, mut noted, mut failed) = (0, false, None);
        // One after the other, as all of them together can be large.
        for (index, name) in names.iter().enumerate() {
            let path = folder.join(name);
            let written = stills.file(first + index, settings.scale, settings.format).map_err(|e| e.to_string());
            let written = written.and_then(|file| {
                write_file(&path, &file.bytes, there.contains(&path)).map_err(|e| e.to_string())?;
                Ok(file.lost_palette)
            });
            match written {
                Ok(lost) => {
                    plain += usize::from(lost);
                    // The dialog has shown the first one, and told about it.
                    noted |= index == 0 && lost;
                }
                Err(e) => {
                    failed = Some((path, format!("{e}\n\n{index} of {} images were exported before that.", names.len())));
                    break;
                }
            }
        }
        self.wrote(&folder.join(&names[0]));
        if let Some((path, error)) = failed {
            self.fail("export", &path, &error);
        } else if plain > 0 && !noted {
            self.message(format!(
                "{plain} of {} images were exported without the palette, which did not fit in that format or has not all of their colors.",
                names.len(),
            ));
        }
    }
}

/// Files that nobody has agreed to replace stay as they are.
fn write_file(path: &Path, bytes: &[u8], replace: bool) -> std::io::Result<()> {
    if replace {
        return std::fs::write(path, bytes);
    }
    std::fs::OpenOptions::new().write(true).create_new(true).open(path)?.write_all(bytes)
}

/// Says so if the palette can't be kept.
fn palette_note(ui: &mut Ui, preview: &StillPreview, format: ImageFormat) {
    if preview.loses_palette {
        ui.add_space(4.0);
        let why = match format {
            ImageFormat::Qoi => "QOI files have no palette.",
            ImageFormat::Bmp => "BMP files with a palette can't be transparent.",
            _ => "Some colors are not in the palette.",
        };
        ui.colored_label(theme::colors().muted, format!("{why} {}", if preview.series { "Such images have just the colors." } else { "The image has just the colors." }));
    }
}
