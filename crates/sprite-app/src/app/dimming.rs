//! Showing the layers that are not being worked on fainter.

use eframe::egui::{self, Align, Layout, Popup, PopupCloseBehavior, Ui, vec2};
use egui_phosphor::regular as icon;
use serde::{Deserialize, Serialize};

use super::{App, Command, theme};
use crate::{
    canvas::Dim,
    widgets::{icon_button, slider, toggle_button},
};

/// The settings, in a form that is kept between runs.
#[derive(Clone, Copy, PartialEq, Serialize, Deserialize)]
pub(super) struct Dimming {
    pub(super) on: bool,
    /// The opacity of the other layers.
    pub(super) percent: u8,
}

impl Default for Dimming {
    fn default() -> Self {
        Self { on: false, percent: 30 }
    }
}

impl App {
    /// What the canvas has to dim now, if there is anything: all but the selected
    /// layers and what is in them.
    pub(super) fn dim(&self) -> Option<Dim> {
        if !self.dimming.on {
            return None;
        }
        let lit = self.project.doc.sprite().with_contents(&self.selected_layers());
        let opacity = (f32::from(self.dimming.percent) * 2.55).round() as u8;
        (!lit.iter().all(|lit| *lit)).then_some(Dim { lit, opacity })
    }

    pub(super) fn dimming_buttons(&mut self, ui: &mut Ui) {
        let hint = self.hint(ui.ctx(), Command::ToggleDimming);
        let on = self.dimming.on;
        if toggle_button(ui, icon::FLASHLIGHT, t!("dimming.dim_other_layers"), &hint, on, true).clicked() {
            self.dimming.on = !on;
        }
        let settings = icon_button(ui, icon::CARET_DOWN, t!("dimming.dimming_settings"), "", true);
        Popup::from_toggle_button_response(&settings)
            .frame(theme::floating(12, 12))
            .close_behavior(PopupCloseBehavior::CloseOnClickOutside)
            .show(|ui| {
                let dimming = &mut self.dimming;
                let before = dimming.percent;
                ui.set_width(236.0);
                let label = ui.colored_label(theme::colors().muted, t!("dimming.opacity_of_the_others")).id;
                ui.add_space(4.0);
                ui.allocate_ui_with_layout(vec2(236.0, 28.0), Layout::right_to_left(Align::Center), |ui| {
                    let field = egui::DragValue::new(&mut dimming.percent).range(0..=100).suffix("%");
                    ui.add_sized([54.0, 28.0], field).labelled_by(label);
                    ui.spacing_mut().slider_width = ui.available_width();
                    slider(ui, egui::Slider::new(&mut dimming.percent, 0..=100).show_value(false)).labelled_by(label);
                });
                // Whoever changes it wants to see it.
                dimming.on |= dimming.percent != before;
            });
    }
}
