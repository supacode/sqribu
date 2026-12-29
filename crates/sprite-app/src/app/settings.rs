//! Settings that are not about a tool or a part of the interface.

use eframe::egui::{Align, Button, Color32, DragValue, Layout, Popup, TextStyle, Ui, vec2};
use serde::{Deserialize, Serialize};

use super::{App, enter_pressed, menu::Menu, theme, value_drag::DragSettings, wheel::WheelSettings};
use crate::widgets::{choices, primary_button, stepper, switch_row};

/// How much memory the undo steps of a sprite may take, and which of them stay.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub(super) struct UndoSettings {
    pub(super) limited: bool,
    pub(super) megabytes: usize,
    /// Whether steps that were undone stay when something new is done.
    pub(super) branches: bool,
}

impl Default for UndoSettings {
    fn default() -> Self {
        Self { limited: false, megabytes: 200, branches: false }
    }
}

impl UndoSettings {
    pub(super) fn limit(self) -> Option<usize> {
        self.limited.then(|| self.megabytes.max(1).saturating_mul(1 << 20))
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum SettingsPage {
    General,
    Canvas,
    Colors,
    Mouse,
    Dragging,
}

/// A number with a unit behind a label. The buttons are for small numbers.
fn number_row(ui: &mut Ui, label: &str, value: &mut usize, range: std::ops::RangeInclusive<usize>, unit: &str) {
    ui.horizontal(|ui| {
        let text = ui.label(label).id;
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            // As wide as the longest unit in any font, so that the numbers line up.
            let font = TextStyle::Body.resolve(ui.style());
            let longest = ui.painter().layout_no_wrap("minutes".to_owned(), font, Color32::PLACEHOLDER).size().x;
            let width = longest.ceil().max(52.0);
            ui.allocate_ui_with_layout(vec2(width, 28.0), Layout::left_to_right(Align::Center), |ui| {
                ui.set_min_width(width);
                ui.colored_label(theme::colors().muted, unit);
            });
            if *range.end() > 100 {
                ui.add_sized(vec2(92.0, 28.0), DragValue::new(value).range(range)).labelled_by(text);
            } else {
                stepper(ui, value, range, text, &label.to_lowercase());
            }
        });
    });
}

impl App {
    /// Changes count right away, except for the limit, see [`Self::limit_undo`].
    pub(super) fn settings_dialog(&mut self, ui: &mut Ui, page: &mut SettingsPage) -> bool {
        // The list of fonts has a use for Enter itself.
        let enter = enter_pressed(ui.ctx()) && !Popup::is_any_open(ui.ctx());
        ui.heading("Settings");
        ui.add_space(8.0);
        let pages = [SettingsPage::General, SettingsPage::Canvas, SettingsPage::Colors, SettingsPage::Mouse, SettingsPage::Dragging];
        let current = pages.iter().position(|other| other == page);
        if let Some(chosen) = choices(ui, &["General", "Canvas", "Colors", "Mouse", "Dragging"], current, 6.0) {
            *page = pages[chosen];
        }
        ui.add_space(8.0);
        match page {
            SettingsPage::General => self.general_settings(ui),
            SettingsPage::Canvas => self.canvas_settings(ui),
            SettingsPage::Colors => self.color_settings(ui),
            SettingsPage::Mouse => self.mouse_settings(ui),
            SettingsPage::Dragging => {
                ui.spacing_mut().item_spacing.y = 4.0;
                self.value_drag_rows(ui);
            }
        }
        ui.add_space(12.0);
        ui.horizontal(|ui| {
            if *page == SettingsPage::General {
                self.reset_font_button(ui);
            }
            if *page == SettingsPage::Mouse {
                let changed = self.wheel != WheelSettings::default();
                if ui.add_enabled(changed, Button::new("Reset Wheel")).clicked() {
                    self.wheel = WheelSettings::default();
                }
            }
            if *page == SettingsPage::Dragging {
                let changed = self.value_drags != DragSettings::default();
                if ui.add_enabled(changed, Button::new("Reset Dragging")).clicked() {
                    self.value_drags = DragSettings::default();
                }
            }
            ui.with_layout(Layout::right_to_left(Align::Min), |ui| primary_button(ui, "Done").clicked()).inner
        })
        .inner
            || enter
    }

    /// A list to choose from behind a label.
    pub(super) fn choice_row(&mut self, ui: &mut Ui, label: &str, menu: Menu<usize>) -> Option<usize> {
        ui.horizontal(|ui| {
            let text = ui.label(label).id;
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| self.drop_down(ui, label, 160.0, text, menu)).inner
        })
        .inner
    }

    fn canvas_settings(&mut self, ui: &mut Ui) {
        ui.spacing_mut().item_spacing.y = 4.0;
        let display = &mut self.display;
        switch_row(ui, &mut display.scroll_bars, "Scroll bars")
            .on_hover_text("Only while the sprite is larger than what can be seen of it");
        switch_row(ui, &mut display.edge_scroll, "Scroll at the edges")
            .on_hover_text("While something is drawn, selected or moved past an edge of the canvas");
        self.brush_preview_row(ui);
        self.cursor_rows(ui);
    }

    fn mouse_settings(&mut self, ui: &mut Ui) {
        ui.spacing_mut().item_spacing.y = 4.0;
        self.right_button_rows(ui);
        ui.add_space(8.0);
        self.wheel_rows(ui);
    }

    fn general_settings(&mut self, ui: &mut Ui) {
        self.scale_row(ui);
        self.font_rows(ui);
        switch_row(ui, &mut self.start_page.on, "Start page")
            .on_hover_text("While nothing is open. Without it there is an empty sprite to draw on");
        let backups = &mut self.backups.settings;
        switch_row(ui, &mut backups.on, "Back up unsaved changes")
            .on_hover_text("After a crash, the next start offers to open them");
        if backups.on {
            number_row(ui, "Back up every", &mut backups.minutes, 1..=60, "minutes");
        }
        let undo = &mut self.undo_settings;
        switch_row(ui, &mut undo.branches, "Keep steps that were undone")
            .on_hover_text("Also when something new is done. The undo history goes back to them");
        switch_row(ui, &mut undo.limited, "Limit the memory for undo")
            .on_hover_text("For each sprite. The oldest steps go first");
        if undo.limited {
            number_row(ui, "Use at most", &mut undo.megabytes, 1..=100_000, "MB");
        }
        self.trusted_scripts_row(ui);
    }
}
