//! Settings that are not about a tool or a part of the interface.

use eframe::egui::{Align, Layout, Ui};

use super::{App, enter_pressed, theme};
use crate::widgets::{primary_button, stepper, switch_row};

/// A number with a unit behind a label.
fn number_row(ui: &mut Ui, label: &str, value: &mut usize, range: std::ops::RangeInclusive<usize>, unit: &str) {
    ui.horizontal(|ui| {
        let text = ui.label(label).id;
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            // As wide as the longest unit, so that the numbers line up.
            ui.allocate_ui_with_layout(eframe::egui::vec2(52.0, 28.0), Layout::left_to_right(Align::Center), |ui| {
                ui.set_min_width(52.0);
                ui.colored_label(theme::colors().muted, unit);
            });
            stepper(ui, value, range, text, &label.to_lowercase());
        });
    });
}

impl App {
    /// Every change counts right away.
    pub(super) fn settings_dialog(&mut self, ui: &mut Ui) -> bool {
        let enter = enter_pressed(ui.ctx());
        ui.heading("Settings");
        ui.add_space(8.0);
        let backups = &mut self.backups.settings;
        switch_row(ui, &mut backups.on, "Back up unsaved changes")
            .on_hover_text("After a crash, the next start offers to open them");
        if backups.on {
            number_row(ui, "Back up every", &mut backups.minutes, 1..=60, "minutes");
        }
        ui.add_space(12.0);
        ui.with_layout(Layout::right_to_left(Align::Min), |ui| primary_button(ui, "Done").clicked()).inner || enter
    }
}
