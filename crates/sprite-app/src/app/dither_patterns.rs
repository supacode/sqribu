//! Patterns from images, for converting to indexed color.

use std::path::Path;

use eframe::egui::{self, Id, Ui};
use serde::{Deserialize, Serialize};
use sprite_core::{DitherMatrix, MAX_DITHER};

use super::{App, asking::{answer_for, ask_for_field}, converting::{ConversionDialog, ConversionSettings}, images, stem, theme};
use crate::disk::{self, FileDialog, Wanted};

/// The one that was loaded last.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(try_from = "Stored", into = "Stored")]
pub(super) struct OwnPattern {
    name: String,
    pub(super) matrix: DitherMatrix,
}

/// How settings have it.
#[derive(Serialize, Deserialize)]
struct Stored {
    name: String,
    width: u32,
    height: u32,
    ranks: Vec<u32>,
}

impl From<OwnPattern> for Stored {
    fn from(OwnPattern { name, matrix }: OwnPattern) -> Self {
        Self { name, width: matrix.width(), height: matrix.height(), ranks: matrix.ranks().to_vec() }
    }
}

impl TryFrom<Stored> for OwnPattern {
    type Error = &'static str;

    fn try_from(Stored { name, width, height, ranks }: Stored) -> Result<Self, Self::Error> {
        let matrix = DitherMatrix::from_values(width, height, &ranks).ok_or("no pattern")?;
        Ok(Self { name, matrix })
    }
}

/// The pattern that an image stands for.
pub(crate) fn read_pattern(path: &Path) -> Result<DitherMatrix, String> {
    let bytes = disk::fs::read(path).map_err(|e| e.to_string())?;
    let (sprite, _) = images::decode(path, &bytes)?;
    if sprite.width().max(sprite.height()) > MAX_DITHER {
        return Err(t!("dither_patterns.a_pattern_can_be_up_to_max", max_dither = MAX_DITHER));
    }
    DitherMatrix::from_sprite(&sprite).ok_or_else(|| t!("dither_patterns.all_pixels_of_the_image_are_the").into())
}

impl OwnPattern {
    pub(super) fn new(name: &str, matrix: DitherMatrix) -> Self {
        Self { name: name.to_owned(), matrix }
    }

    pub(super) fn name(&self) -> &str {
        &self.name
    }
}

impl App {
    /// Uses an image as the pattern for mixing colors.
    pub fn load_dither_pattern(&mut self, path: &Path) -> Result<(), String> {
        self.conversion.load_pattern(path)
    }
}

impl ConversionSettings {
    fn load_pattern(&mut self, path: &Path) -> Result<(), String> {
        let matrix = read_pattern(path)?;
        self.own_pattern = Some(OwnPattern { name: stem(path), matrix });
        Ok(())
    }

    pub(super) fn own_pattern_settings(&mut self, ui: &mut Ui, dialog: &mut ConversionDialog) {
        let muted = theme::colors().muted;
        let field = Id::unique("pattern from an image");
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            if ui.add(egui::Button::new(t!("dither_patterns.choose_image"))).clicked() {
                let window = FileDialog::new().set_title(t!("dither_patterns.choose_a_pattern")).add_filter(t!("dither_patterns.sprites_and_images"), &images::extensions());
                ask_for_field(ui.ctx(), field, window, Wanted::File);
            }
            if let Some(path) = answer_for(ui.ctx(), field) {
                dialog.problem = self.load_pattern(&path).err();
            }
            if let Some(OwnPattern { name, matrix }) = &self.own_pattern {
                let size = format!("{} × {}", matrix.width(), matrix.height());
                ui.add(egui::Label::new(format!("{name}, {size}")).truncate());
            }
        });
        let note = t!("dither_patterns.its_pixels_change_to_the_second_color");
        ui.colored_label(muted, dialog.problem.as_deref().unwrap_or(note));
    }
}
