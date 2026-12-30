//! The dialogs for exporting frames as images: the current one, or a series.

use std::{
    collections::HashSet,
    path::{Path, PathBuf},
};

use eframe::egui::{DragValue, TextureHandle, TextureOptions, Ui};
use sprite_core::{Image, ImageFormat, StillFrames, StillScale, Stills, WriteOptions, css_page};

use super::{
    App, DIALOG_GAP, Dialog, MARKS, dialog_buttons, enter_pressed, explain, number_field, paint_picture, pattern_field,
    picture_box, reduced, shape_box, shape_of, stem, theme,
};
use super::choices::{Behind, Part};
use super::repeat::{Export, NewFile, Replacing};
use crate::disk::{self, FileDialog, Wanted};
use crate::widgets::check_box;

/// Those that can be written.
fn formats() -> impl Iterator<Item = ImageFormat> {
    ImageFormat::ALL.into_iter().filter(|format| format.can_export())
}

/// Reduced to one of so many pixels.
const PARTS: [u32; 5] = [8, 6, 4, 3, 2];
/// Most times that an image can be enlarged.
const MAX_TIMES: u32 = 20;

/// How frames were exported as images last time.
#[derive(Clone, PartialEq)]
pub(in crate::app) struct StillSettings {
    /// Instead of everything visible.
    pub(super) layer: Option<usize>,
    pub(super) part: Part,
    pub(super) format: ImageFormat,
    pub(super) scale: StillScale,
    /// Whether double-wide and double-high pixels stay that.
    shape: bool,
    /// Those of a series.
    pub(super) frames: StillFrames,
    /// What the images of a series are called. Empty for the usual.
    pattern: String,
    /// The background there is that of `behind`.
    pub(super) options: WriteOptions,
    behind: Behind,
    /// Whether CSS comes with an HTML file that shows it.
    page: bool,
}

impl Default for StillSettings {
    fn default() -> Self {
        Self {
            layer: None,
            part: Part::default(),
            format: ImageFormat::Png,
            scale: StillScale::default(),
            shape: false,
            frames: StillFrames::All,
            pattern: String::new(),
            options: WriteOptions::default(),
            behind: Behind::default(),
            page: false,
        }
    }
}

impl StillSettings {
    /// The HTML file that goes with an image.
    pub(super) fn page(&self, image: &Path) -> Option<NewFile> {
        let name = image.file_name()?.to_string_lossy();
        (self.page && self.format == ImageFormat::Css).then(|| (image.with_extension("html"), css_page(&name)))
    }

    /// How many times as large the images are.
    pub(super) fn times(&self) -> u32 {
        if let StillScale::Times(times) = self.scale { times } else { 1 }
    }

    /// All files that there will be for these images.
    pub(super) fn with_pages(&self, mut images: Vec<PathBuf>) -> Vec<PathBuf> {
        let pages: Vec<PathBuf> = images.iter().filter_map(|image| self.page(image)).map(|(path, _)| path).collect();
        images.extend(pages);
        images
    }

    /// How large an image looks, in pixels of the screen.
    fn shown_size(&self, image: &Image) -> (u32, u32) {
        let times = if matches!(self.format, ImageFormat::Svg | ImageFormat::Css) { self.options.pixel_size } else { 1 };
        (image.width() * times, image.height() * times)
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

impl App {
    pub(super) fn stills(&self, settings: &StillSettings) -> Result<Stills, String> {
        let sprite = self.sprite_part(settings.part)?;
        Ok(Stills::new(&sprite, settings.layer, shape_of(&sprite, settings.shape)).with(settings.options))
    }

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
        self.project.stills.part = self.known_part(self.project.stills.part);
        self.dialog = Some(Dialog::Still(StillPreview { series, ..StillPreview::default() }));
    }

    pub(in crate::app) fn still_dialog(&mut self, ui: &mut Ui, preview: &mut StillPreview) -> bool {
        let enter = enter_pressed(ui.ctx());
        ui.heading(if preview.series { t!("export.stills.export_frames_as_images") } else { t!("export.stills.export_frame") });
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
            ui.colored_label(theme::colors().muted, t!("export.stills.first_to_last", first = first, last = last));
        }
        palette_note(ui, preview, settings.format);
        ui.add_space(12.0);

        self.project.stills = settings;
        let (export, cancel) = dialog_buttons(ui, t!("export.stills.export"), enter);
        if export && !matches!(preview.result, Some(Err(_))) {
            if preview.series {
                let dialog = FileDialog::new().set_title(t!("export.stills.choose_a_folder_for_the_images"));
                let id = self.project.id();
                self.ask_from_dialog(dialog, Wanted::Folder, move |app, paths| {
                    if app.project.id() == id {
                        app.dialog = None;
                        app.write_frames(&paths[0]);
                    }
                });
                return cancel;
            }
            let format = self.project.stills.format;
            self.ask_where("", &t!("export.stills.name_image", name = format.name()), format.extensions(), Self::write_frame);
        }
        cancel
    }

    /// Which frames there are in a series, and their names.
    fn series_fields(&mut self, ui: &mut Ui, settings: &mut StillSettings) {
        let sprite = self.project.doc.sprite();
        let (from, to) = settings.frames.range(sprite);
        let count = sprite.frames().len();
        let mut names = vec![t!("export.stills.all").to_owned(), t!("export.stills.range").to_owned()];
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
            if let Some(chosen) = self.list_field(ui, width, t!("export.stills.frames"), &names, chosen) {
                settings.frames = match chosen {
                    0 => StillFrames::All,
                    1 => StillFrames::Range { from, to },
                    tag => StillFrames::Tag(tag - 2),
                };
            } else if range {
                // They are counted from 1.
                let (mut first, mut last) = (from + 1, to + 1);
                number_field(ui, third, t!("export.stills.from_frame"), DragValue::new(&mut first).range(1..=last).speed(0.1));
                number_field(ui, third, t!("export.stills.to_frame"), DragValue::new(&mut last).range(first..=count).speed(0.1));
                settings.frames = StillFrames::Range { from: first - 1, to: last - 1 };
            }
        });
        ui.add_space(4.0);
        let usual = settings.frames.usual_names(self.project.doc.sprite());
        pattern_field(ui, whole, t!("export.stills.names"), &mut settings.pattern, &usual).on_hover_text(t!(MARKS));
    }

    pub(super) fn still_names(&self, settings: &StillSettings) -> Result<Vec<String>, String> {
        let sprite = self.project.doc.sprite();
        let usual = settings.frames.usual_names(sprite);
        let pattern = if settings.pattern.trim().is_empty() { &usual } else { &settings.pattern };
        let title = stem(Path::new(&self.project.file_name()));
        let names = settings.frames.names(sprite, settings.layer, pattern, &title, settings.format);
        names.map_err(|e| e.to_string())
    }

    fn still_fields(&mut self, ui: &mut Ui, settings: &mut StillSettings) {
        let column = (ui.available_width() - DIALOG_GAP) / 2.0;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = DIALOG_GAP;
            self.layers_field(ui, column, &mut settings.layer);
            self.part_field(ui, column, &mut settings.part);
        });
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = DIALOG_GAP;
            let formats: Vec<ImageFormat> = formats().collect();
            let names: Vec<&str> = formats.iter().map(|format| format.name()).collect();
            let chosen = formats.iter().position(|format| *format == settings.format).unwrap_or(0);
            if let Some(chosen) = self.list_field(ui, column, t!("export.stills.format"), &names, chosen) {
                settings.format = formats[chosen];
            }
            let parts = PARTS.into_iter().map(StillScale::Part);
            let scales: Vec<StillScale> = parts.chain((1..=MAX_TIMES).map(StillScale::Times)).collect();
            let names: Vec<String> = scales.iter().map(StillScale::to_string).collect();
            let names: Vec<&str> = names.iter().map(String::as_str).collect();
            let chosen = scales.iter().position(|scale| *scale == settings.scale).unwrap_or(PARTS.len());
            if let Some(chosen) = self.list_field(ui, column, t!("export.stills.size"), &names, chosen) {
                settings.scale = scales[chosen];
            }
        });
        shape_box(ui, self.project.doc.sprite(), &mut settings.shape);
        self.format_fields(ui, settings.format, &mut settings.options, &mut settings.behind);
        if settings.format == ImageFormat::Css {
            check_box(ui, &mut settings.page, t!("export.stills.add_an_html_page")).on_hover_text(t!("export.stills.shows_the_image_in_a_browser_it"));
        }
    }

    /// The settings of the dialog, with the right color of now.
    fn still_settings(&self) -> StillSettings {
        let mut settings = self.project.stills.clone();
        settings.options.background = settings.behind.color(self.secondary.color);
        settings
    }

    fn still_preview(&self, ui: &mut Ui, preview: &mut StillPreview) {
        let settings = &self.project.stills;
        if preview.made_for.as_ref() != Some(settings) {
            let sprite = self.project.doc.sprite();
            let frame = if preview.series { settings.frames.range(sprite).0 } else { self.project.doc.active_frame() };
            let names = if preview.series { self.still_names(settings) } else { Ok(Vec::new()) };
            preview.loses_palette = false;
            let picture = self.stills(settings).and_then(|stills| {
                let picture = stills.look(frame, settings.scale, settings.format).map_err(|e| e.to_string())?;
                preview.loses_palette = stills.loses_palette(frame, settings.scale, settings.format);
                Ok(picture)
            });
            let picture = picture.and_then(|picture| names.map(|names| (picture, names)));
            preview.result = Some(picture.map(|(image, names)| {
                let texture = ui.ctx().load_texture("still", reduced(&image), TextureOptions::NEAREST);
                let (width, height) = settings.shown_size(&image);
                let size = format!("{width} × {height} px");
                let caption = match names.len() {
                    0 => size,
                    1 => t!("export.stills.1_image_size", size = size),
                    count => t!("export.stills.count_images_size", count = count, size = size),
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
        let mut settings = self.still_settings();
        let extension = path.extension().and_then(|extension| extension.to_str()).unwrap_or_default();
        let mut path = path.to_owned();
        if let Some(format) = ImageFormat::from_extension(extension) {
            if !format.can_export() {
                let names: Vec<&str> = formats().map(|format| format.name()).collect();
                let error = t!("export.stills.frames_cant_be_exported_as_name_choose", name = format.name(), names = names.join(", "));
                return self.fail(key!("could_not.export"), &path, &error);
            }
            settings.format = format;
        } else {
            path.as_mut_os_string().push(format!(".{}", settings.format.extensions()[0]));
            // The system has only asked about the name without that.
            if disk::exists(&path) {
                return self.fail(key!("could_not.export"), &path, t!("export.stills.this_file_is_there_already_choose_another"));
            }
        }
        if let Some((page, bytes)) = settings.page(&path)
            && disk::fs::symlink_metadata(&page).is_ok()
            && disk::fs::read(&page).ok().is_none_or(|there| there != bytes)
        {
            // The system has only asked about the CSS.
            return self.fail(key!("could_not.export"), &page, t!("export.stills.this_file_is_there_already_choose_another_2"));
        }
        let frame = self.project.doc.active_frame();
        self.export_to(Export::Frame(settings, frame), &path, &HashSet::new(), false);
    }

    /// Writes a series of images into a folder the way the dialog was set last.
    /// If some of the files are there already, it asks first.
    pub fn write_frames(&mut self, folder: &Path) {
        let settings = self.still_settings();
        let paths: Vec<PathBuf> = match self.still_names(&settings) {
            Ok(names) => settings.with_pages(names.iter().map(|name| folder.join(name)).collect()),
            Err(e) => return self.fail(key!("could_not.export_to"), folder, &e),
        };
        match self.already_there(&paths) {
            Ok(there) => self.replace_or_ask(Replacing {
                export: Export::Frames(settings),
                place: folder.to_owned(),
                asked: there.len(),
                there,
                count: paths.len(),
                again: false,
            }),
            Err((path, error)) => self.fail(key!("could_not.export"), &path, &error),
        }
    }
}

/// Says so if the palette can't be kept.
fn palette_note(ui: &mut Ui, preview: &StillPreview, format: ImageFormat) {
    if preview.loses_palette {
        ui.add_space(4.0);
        let why = match format {
            ImageFormat::Qoi | ImageFormat::Jpeg | ImageFormat::WebP | ImageFormat::Svg => &t!("export.stills.name_files_have_no_palette", name = format.name()),
            ImageFormat::Ico => t!("export.stills.not_all_colors_fit_in_the_palette"),
            ImageFormat::Bmp => t!("export.stills.bmp_files_with_a_palette_cant_be"),
            _ => t!("export.stills.some_colors_are_not_in_the_palette"),
        };
        ui.colored_label(theme::colors().muted, format!("{why} {}", if preview.series { t!("export.stills.such_images_have_just_the_colors") } else { t!("export.stills.the_image_has_just_the_colors") }));
    }
}
