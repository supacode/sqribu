//! How to move what is selected, behind a button in the bar of the selection
//! tools.

use eframe::egui::{Popup, PopupCloseBehavior, Ui};
use egui_phosphor::regular as icon;
use serde::{Deserialize, Serialize};
use sprite_core::Opaque;

use super::{App, theme};
use crate::widgets::{icon_button, switch_row};

/// For all sprites, and kept between runs.
#[derive(Serialize, Deserialize)]
#[serde(default)]
pub(super) struct SelectionSettings {
    /// Whether what is empty covers what is below, too.
    opaque: bool,
    /// The same for the color of the background, on that.
    opaque_background: bool,
}

impl Default for SelectionSettings {
    fn default() -> Self {
        let Opaque { layers, background } = Opaque::default();
        Self {
            opaque: layers,
            opaque_background: background,
        }
    }
}

impl SelectionSettings {
    pub(super) fn opaque(&self) -> Opaque {
        Opaque {
            layers: self.opaque,
            background: self.opaque_background,
        }
    }
}

impl App {
    pub(super) fn selection_settings_button(&mut self, ui: &mut Ui) {
        let button = icon_button(ui, icon::SLIDERS_HORIZONTAL, "More selection settings", "", true);
        Popup::from_toggle_button_response(&button)
            .frame(theme::floating(12, 12))
            .close_behavior(PopupCloseBehavior::CloseOnClickOutside)
            .show(|ui| {
                ui.set_width(270.0);
                self.selection_settings(ui);
            });
    }

    fn selection_settings(&mut self, ui: &mut Ui) {
        let doc = &mut self.project.doc;
        let settings = &mut self.selection_settings;
        let (covers, label, hint) = if doc.sprite().is_background(doc.active_layer()) {
            let hint = "What you move covers what is below also where it has the background color, \
                        the right one";
            (&mut settings.opaque_background, "Cover with the background color", hint)
        } else {
            let hint = "What you move covers what is below also where it is empty";
            let label = if doc.places_tiles() { "Cover with empty tiles" } else { "Cover with empty pixels" };
            (&mut settings.opaque, label, hint)
        };
        if switch_row(ui, covers, label).on_hover_text(hint).changed() {
            doc.set_opaque(settings.opaque());
            doc.cover_again();
        }
    }
}
