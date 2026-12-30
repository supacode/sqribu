//! Repeating the sprite, for seamless patterns.

use eframe::egui::{Align2, Popup, PopupCloseBehavior, Sense, Ui, vec2};
use egui_phosphor::regular as icon;

use super::{App, theme};
use crate::widgets::{switch_row, toggle_button};

impl App {
    pub(super) fn toggle_tiled(&mut self, across: bool) {
        let mut tiled = self.project.doc.tiled();
        let on = if across { &mut tiled.x } else { &mut tiled.y };
        *on = !*on;
        self.project.doc.set_tiled(tiled);
    }

    pub(super) fn tiled_button(&mut self, ui: &mut Ui) {
        let before = self.project.doc.tiled();
        let on = before.x || before.y;
        let button = toggle_button(ui, icon::DOTS_NINE, t!("tiled.tiled_mode"), "", on, true);
        Popup::from_toggle_button_response(&button)
            .frame(theme::floating(12, 12))
            .close_behavior(PopupCloseBehavior::CloseOnClickOutside)
            .show(|ui| {
                ui.set_width(236.0);
                let (rect, _) = ui.allocate_exact_size(vec2(236.0, 24.0), Sense::hover());
                let (font, color) = (theme::semibold(13.0), theme::colors().text);
                let left = rect.left_center();
                ui.painter().text(left, Align2::LEFT_CENTER, t!("tiled.tiled_mode_2"), font, color);
                let mut tiled = before;
                switch_row(ui, &mut tiled.x, t!("tiled.repeat_left_and_right"));
                switch_row(ui, &mut tiled.y, t!("tiled.repeat_up_and_down"));
                if tiled != before {
                    self.project.doc.set_tiled(tiled);
                }
            });
    }
}
