//! The dialog for exporting frames as images.

use std::path::{Path, PathBuf};

use eframe::egui::{TextureHandle, TextureOptions, Ui};
use sprite_core::{ImageFormat, StillScale, Stills};

use super::{App, DIALOG_GAP, Dialog, dialog_buttons, enter_pressed, explain, paint_picture, picture_box, reduced, theme};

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
}

impl Default for StillSettings {
    fn default() -> Self {
        Self { layer: None, format: ImageFormat::Png, scale: StillScale::default() }
    }
}

/// A picture of what gets exported, or why that is not possible.
#[derive(Default)]
pub(in crate::app) struct StillPreview {
    made_for: Option<StillSettings>,
    result: Option<Result<(TextureHandle, String), String>>,
    /// Whether it says that the palette gets lost.
    loses_palette: bool,
}

impl App {
    pub(in crate::app) fn ask_about_frame(&mut self) {
        self.project.playback = None;
        let count = self.project.doc.sprite().layers().len();
        let stills = &mut self.project.stills;
        stills.layer = stills.layer.filter(|layer| *layer < count);
        self.dialog = Some(Dialog::Still(StillPreview::default()));
    }

    pub(in crate::app) fn still_dialog(&mut self, ui: &mut Ui, preview: &mut StillPreview) -> bool {
        let enter = enter_pressed(ui.ctx());
        ui.heading("Export frame");
        ui.add_space(4.0);
        self.still_preview(ui, preview);
        ui.add_space(4.0);
        let mut settings = self.project.stills.clone();
        self.still_fields(ui, &mut settings);
        palette_note(ui, preview, settings.format);
        ui.add_space(12.0);

        self.project.stills = settings;
        let (export, cancel) = dialog_buttons(ui, "Export…", enter);
        if export && !matches!(preview.result, Some(Err(_))) {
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
            let frame = self.project.doc.active_frame();
            let stills = Stills::new(self.project.doc.sprite(), settings.layer);
            let picture = stills.picture(frame, settings.scale);
            preview.loses_palette =
                picture.is_ok() && stills.loses_palette(frame, settings.scale, settings.format);
            preview.result = Some(picture.map_err(|e| e.to_string()).map(|image| {
                let texture = ui.ctx().load_texture("still", reduced(&image), TextureOptions::NEAREST);
                (texture, format!("{} × {} px", image.width(), image.height()))
            }));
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
        let StillSettings { layer, format, scale } = self.project.stills;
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
        ui.colored_label(theme::colors().muted, format!("{why} The image has just the colors."));
    }
}
