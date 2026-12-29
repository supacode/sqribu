//! How the timeline shows the frames.

use eframe::egui::{self, Align2, Popup, PopupCloseBehavior, Sense, Ui, vec2};
use egui_phosphor::regular as icon;
use serde::{Deserialize, Serialize};

use super::{App, theme};
use crate::widgets::icon_button;

const WIDTH: f32 = 236.0;
const MAX_FIRST: usize = 9999;

/// The settings, in a form that is kept between runs.
#[derive(Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(super) struct TimelineSettings {
    /// The number of the first frame.
    pub(super) first: usize,
}

impl Default for TimelineSettings {
    fn default() -> Self {
        Self { first: 1 }
    }
}

impl TimelineSettings {
    /// The number that a frame is shown with.
    pub(super) fn number(&self, frame: usize) -> usize {
        frame + self.first
    }

    /// The frame that has a number. Those before all frames are the first one.
    pub(super) fn frame(&self, number: usize) -> usize {
        number.saturating_sub(self.first)
    }
}

impl App {
    pub(super) fn frame_number(&self, frame: usize) -> usize {
        self.timeline_settings.number(frame)
    }

    /// The active frame among all, such as "3 / 8". Those are the numbers of it and
    /// of the last one.
    pub(super) fn frame_of_all(&self, between: &str) -> String {
        let doc = &self.project.doc;
        let last = doc.sprite().frames().len() - 1;
        format!("{}{between}{}", self.frame_number(doc.active_frame()), self.frame_number(last))
    }

    pub(super) fn timeline_settings_button(&mut self, ui: &mut Ui) {
        let settings = icon_button(ui, icon::GEAR_SIX, "Timeline settings", "", true);
        Popup::from_toggle_button_response(&settings)
            .frame(theme::floating(12, 12))
            .close_behavior(PopupCloseBehavior::CloseOnClickOutside)
            .show(|ui| self.show_timeline_settings(ui));
    }

    fn show_timeline_settings(&mut self, ui: &mut Ui) {
        let settings = &mut self.timeline_settings;
        ui.set_width(WIDTH);
        ui.spacing_mut().item_spacing.y = 6.0;
        let (rect, _) = ui.allocate_exact_size(vec2(WIDTH, 24.0), Sense::hover());
        let (font, color) = (theme::semibold(13.0), theme::colors().text);
        ui.painter().text(rect.left_center(), Align2::LEFT_CENTER, "Timeline", font, color);

        ui.horizontal(|ui| {
            let label = ui.colored_label(theme::colors().muted, "Number of the first frame").id;
            let layout = egui::Layout::right_to_left(egui::Align::Center);
            ui.with_layout(layout, |ui| {
                let field = egui::DragValue::new(&mut settings.first).range(0..=MAX_FIRST).speed(0.05);
                ui.add_sized([54.0, 28.0], field).labelled_by(label);
            });
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_start_anywhere() {
        let settings = TimelineSettings { first: 0 };
        assert_eq!((settings.number(3), settings.frame(3)), (3, 3));
        let settings = TimelineSettings { first: 100 };
        assert_eq!((settings.number(3), settings.frame(103), settings.frame(7)), (103, 3, 0));
    }
}
