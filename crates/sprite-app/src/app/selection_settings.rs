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
    pub(super) opaque: bool,
    /// The same for the color of the background, on that.
    opaque_background: bool,
    /// Whether dragging the dashes themselves leaves the artwork alone.
    pub(super) drag_edges: bool,
    /// Whether to leave it alone in any case. That is over with the next start, as
    /// it would be a surprise then.
    #[serde(skip)]
    pub(super) only_edges: bool,
}

impl Default for SelectionSettings {
    fn default() -> Self {
        let Opaque { layers, background } = Opaque::default();
        Self {
            opaque: layers,
            opaque_background: background,
            drag_edges: true,
            only_edges: false,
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
                self.selection_numbers_in_popup(ui);
                self.selection_settings(ui);
            });
    }

    /// Those that are kept, for sprites of any kind.
    pub(super) fn selection_rows(&mut self, ui: &mut Ui) {
        let settings = &mut self.selection_settings;
        switch_row(ui, &mut settings.drag_edges, "Drag the edges on their own")
            .on_hover_text("Dragging the dashes around the selection moves them, but not what is in it");
        let empty = switch_row(ui, &mut settings.opaque, "Cover with empty pixels")
            .on_hover_text("What you move covers what is below also where it is empty");
        let background = switch_row(ui, &mut settings.opaque_background, "Cover with the background color")
            .on_hover_text("The same on the background, where it has the right color");
        if empty.changed() || background.changed() {
            let doc = &mut self.project.doc;
            doc.set_opaque(settings.opaque());
            doc.cover_again();
        }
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
        ui.add_space(4.0);
        let hint = "Move the selection with the pointer or the arrow keys, but not what is in it";
        switch_row(ui, &mut settings.only_edges, "Move only the edges").on_hover_text(hint);
        let hint = "Dragging the dashes around the selection moves them, but not what is in it";
        switch_row(ui, &mut settings.drag_edges, "Drag the edges on their own").on_hover_text(hint);
    }
}
