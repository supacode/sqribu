//! The dialog for converting to indexed color. The canvas shows what comes out.

use eframe::egui::Ui;
use serde::{Deserialize, Serialize};
use sprite_core::{Conversion, DITHER_SIZES, Dithering, Matching};

use super::{App, Dialog, dialog_buttons, effects::amount, enter_pressed, theme};
use crate::widgets::{check_box, choices};

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
enum Mixing {
    #[default]
    None,
    Pattern,
    Diffusion,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
enum Closest {
    #[default]
    Weighted,
    Rgb,
    Linear,
    Lab,
}

/// What stays the same until the next time.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(super) struct ConversionSettings {
    mixing: Mixing,
    /// How wide the pattern is.
    size: u32,
    /// How much of the difference goes on to other pixels, in percent.
    amount: u8,
    closest: Closest,
    add_colors: bool,
    /// Whether the canvas shows it.
    preview: bool,
}

impl Default for ConversionSettings {
    fn default() -> Self {
        Self {
            mixing: Mixing::None,
            size: 4,
            amount: 100,
            closest: Closest::Weighted,
            add_colors: true,
            preview: true,
        }
    }
}

impl ConversionSettings {
    fn conversion(&self) -> Conversion {
        let dithering = match self.mixing {
            Mixing::None => Dithering::None,
            Mixing::Pattern => Dithering::Ordered(self.size),
            Mixing::Diffusion => Dithering::Diffusion(self.amount),
        };
        let matching = match self.closest {
            Closest::Weighted => Matching::Weighted,
            Closest::Rgb => Matching::Rgb,
            Closest::Linear => Matching::Linear,
            Closest::Lab => Matching::Lab,
        };
        Conversion { dithering, matching, add_colors: self.add_colors }
    }
}

pub(super) struct ConversionDialog {
    /// Whether the palette has room for all colors.
    fits: bool,
    /// What the canvas shows by now.
    shown: Option<Conversion>,
}

impl App {
    pub(super) fn start_conversion(&mut self) {
        self.project.playback = None;
        // It may come from a file that something else has written.
        if !DITHER_SIZES.contains(&self.conversion.size) {
            self.conversion.size = ConversionSettings::default().size;
        }
        let fits = self.project.doc.fits_palette();
        self.dialog = Some(Dialog::Conversion(ConversionDialog { fits, shown: None }));
    }

    pub(super) fn conversion_dialog(&mut self, ui: &mut Ui, dialog: &mut ConversionDialog) -> bool {
        let enter = enter_pressed(ui.ctx());
        ui.heading("Convert to indexed color");
        ui.add_space(8.0);
        self.conversion_settings(ui, dialog.fits);
        ui.add_space(12.0);

        let (convert, cancel) = dialog_buttons(ui, "Convert", enter);
        let how = self.conversion.conversion();
        if convert {
            self.project.doc.convert_to_indexed_with(&how);
        } else if !cancel {
            let wanted = self.conversion.preview.then_some(how);
            if wanted != dialog.shown {
                match &wanted {
                    Some(how) => self.project.doc.preview_indexed(how),
                    None => self.project.doc.end_preview(),
                }
                dialog.shown = wanted;
            }
        }
        convert || cancel
    }

    fn conversion_settings(&mut self, ui: &mut Ui, fits: bool) {
        let muted = theme::colors().muted;
        let settings = &mut self.conversion;
        check_box(ui, &mut settings.add_colors, "Add missing colors to the palette")
            .on_hover_text("Only if there is room for all of them");
        let complete = fits && settings.add_colors;
        let note = match (settings.add_colors, fits) {
            (true, true) => "There is room for all colors, so everything keeps its look.",
            (true, false) => "There are too many colors, so the palette stays as it is.",
            (false, _) => "Pixels take the closest colors that the palette has.",
        };
        ui.colored_label(muted, note);
        ui.add_space(8.0);

        ui.add_enabled_ui(!complete, |ui| {
            ui.colored_label(muted, "Compare colors by");
            let kinds = [Closest::Weighted, Closest::Rgb, Closest::Linear, Closest::Lab];
            let selected = kinds.iter().position(|kind| *kind == settings.closest);
            if let Some(choice) = choices(ui, &["Weighted", "RGB", "Light", "CIELAB"], selected, 6.0) {
                settings.closest = kinds[choice];
            }
            let note = match settings.closest {
                Closest::Weighted => "RGB, with green counting most and red least.",
                Closest::Rgb => "Red, green and blue count the same.",
                Closest::Linear => "RGB as amounts of light. Dark colors are closer together.",
                Closest::Lab => "The way people see differences.",
            };
            ui.colored_label(muted, note);
            ui.add_space(8.0);
            ui.colored_label(muted, "Dithering");
            let kinds = [Mixing::None, Mixing::Pattern, Mixing::Diffusion];
            let selected = kinds.iter().position(|kind| *kind == settings.mixing);
            if let Some(choice) = choices(ui, &["None", "Pattern", "Diffusion"], selected, 6.0) {
                settings.mixing = kinds[choice];
            }
            ui.add_space(4.0);
            match settings.mixing {
                Mixing::None => {}
                Mixing::Pattern => {
                    let selected = DITHER_SIZES.iter().position(|size| *size == settings.size);
                    if let Some(choice) = choices(ui, &["2 × 2", "4 × 4", "8 × 8"], selected, 6.0) {
                        settings.size = DITHER_SIZES[choice];
                    }
                }
                Mixing::Diffusion => {
                    let mut value = settings.amount.into();
                    amount(ui, "Amount", &mut value, 0..=100, " %");
                    settings.amount = value as u8;
                }
            }
        });
        ui.add_space(8.0);
        check_box(ui, &mut settings.preview, "Show on canvas");
    }
}
