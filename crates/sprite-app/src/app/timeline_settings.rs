//! How the timeline shows the frames.

use std::ops::RangeInclusive;

use eframe::egui::{self, Align2, Popup, PopupCloseBehavior, Sense, Ui, vec2};
use egui_phosphor::regular as icon;
use serde::{Deserialize, Serialize};

use super::{App, theme};
use crate::widgets::{icon_button, slider, switch_row};

const WIDTH: f32 = 236.0;
const MAX_FIRST: usize = 9999;

/// The settings, in a form that is kept between runs.
#[derive(Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(super) struct TimelineSettings {
    /// The number of the first frame.
    pub(super) first: usize,
    /// Whether cels show what is on them.
    pub(super) pictures: bool,
    /// In points.
    pub(super) picture_size: u8,
    /// Whether they leave out the empty space around the artwork.
    pub(super) cropped: bool,
    /// Whether pointing at a cel shows it larger.
    pub(super) enlarged: bool,
    pub(super) enlarged_size: u16,
}

impl Default for TimelineSettings {
    fn default() -> Self {
        Self {
            first: 1,
            pictures: false,
            picture_size: 32,
            cropped: false,
            enlarged: false,
            enlarged_size: 160,
        }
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
    pub(super) fn frame_of_all(&self) -> String {
        let doc = &self.project.doc;
        let last = doc.sprite().frames().len() - 1;
        format!("{} / {}", self.frame_number(doc.active_frame()), self.frame_number(last))
    }

    pub(super) fn timeline_settings_button(&mut self, ui: &mut Ui) {
        let settings = icon_button(ui, icon::GEAR_SIX, t!("timeline_settings.timeline_settings"), "", true);
        Popup::from_toggle_button_response(&settings)
            .frame(theme::floating(12, 12))
            .close_behavior(PopupCloseBehavior::CloseOnClickOutside)
            .show(|ui| self.show_timeline_settings(ui));
    }

    fn show_timeline_settings(&mut self, ui: &mut Ui) {
        ui.set_width(WIDTH);
        ui.spacing_mut().item_spacing.y = 6.0;
        let (rect, _) = ui.allocate_exact_size(vec2(WIDTH, 24.0), Sense::hover());
        let (font, color) = (theme::semibold(13.0), theme::colors().text);
        ui.painter().text(rect.left_center(), Align2::LEFT_CENTER, t!("timeline_settings.timeline"), font, color);
        self.timeline_rows(ui);
    }

    pub(super) fn timeline_rows(&mut self, ui: &mut Ui) {
        let settings = &mut self.timeline_settings;
        ui.horizontal(|ui| {
            let label = ui.colored_label(theme::colors().muted, t!("timeline_settings.number_of_the_first_frame")).id;
            let layout = egui::Layout::right_to_left(egui::Align::Center);
            ui.with_layout(layout, |ui| {
                let field = egui::DragValue::new(&mut settings.first).range(0..=MAX_FIRST).speed(0.05);
                ui.add_sized([54.0, 28.0], field).labelled_by(label);
            });
        });

        switch_row(ui, &mut settings.pictures, t!("timeline_settings.show_the_artwork_of_cels"));
        if settings.pictures {
            size_row(ui, t!("timeline_settings.picture_size"), &mut settings.picture_size, 16..=96);
        }
        switch_row(ui, &mut settings.enlarged, t!("timeline_settings.enlarge_the_one_pointed_at"));
        if settings.enlarged {
            size_row(ui, t!("timeline_settings.enlarged_size"), &mut settings.enlarged_size, 64..=320);
        }
        if settings.pictures || settings.enlarged {
            switch_row(ui, &mut settings.cropped, t!("timeline_settings.crop_to_the_artwork"));
        }
    }
}

fn size_row<T: egui::emath::Numeric>(ui: &mut Ui, label: &str, size: &mut T, range: RangeInclusive<T>) {
    ui.horizontal(|ui| {
        let label = ui.colored_label(theme::colors().muted, label).id;
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let field = egui::DragValue::new(size).range(range.clone()).suffix(" px");
            ui.add_sized([54.0, 28.0], field).labelled_by(label);
            ui.spacing_mut().slider_width = 80.0;
            slider(ui, egui::Slider::new(size, range).show_value(false)).labelled_by(label);
        });
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_start_anywhere() {
        let settings = TimelineSettings { first: 0, ..Default::default() };
        assert_eq!((settings.number(3), settings.frame(3)), (3, 3));
        let settings = TimelineSettings { first: 100, ..Default::default() };
        assert_eq!((settings.number(3), settings.frame(103), settings.frame(7)), (103, 3, 0));
    }
}
