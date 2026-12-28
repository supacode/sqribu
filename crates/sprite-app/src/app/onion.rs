//! Showing the frames around the active one.

use eframe::egui::{self, Popup, PopupCloseBehavior, Ui};
use egui_phosphor::regular as icon;
use serde::{Deserialize, Serialize};
use sprite_core::OnionSkin;

use super::{App, Command, theme};
use crate::widgets::{icon_button, toggle_button};

const MAX_FRAMES: usize = 8;

/// The settings, in a form that is kept between runs.
#[derive(Clone, Copy, PartialEq, Serialize, Deserialize)]
pub(super) struct Onion {
    pub(super) on: bool,
    before: usize,
    after: usize,
    percent: u8,
    tint: bool,
    only_layer: bool,
    in_front: bool,
}

impl Default for Onion {
    fn default() -> Self {
        Self {
            on: false,
            before: 1,
            after: 1,
            percent: 50,
            tint: true,
            only_layer: false,
            in_front: false,
        }
    }
}

/// What the picture of the frames around was made for: the settings, the active
/// frame, and the layer if it is only about that.
pub(super) type OnionKey = (Onion, usize, Option<usize>);

impl App {
    /// Brings the picture up to date. Returns whether it is another one.
    pub(super) fn redraw_onion(&mut self, ctx: &egui::Context, frames_changed: bool) -> bool {
        let (doc, onion) = (&self.project.doc, self.onion);
        // It would only flicker during playback.
        let shown = onion.on && self.project.playback.is_none();
        let key = shown.then(|| {
            let layer = onion.only_layer.then_some(doc.active_layer());
            (onion, doc.active_frame(), layer)
        });
        if key == self.project.onion && !(frames_changed && shown) {
            return false;
        }
        self.project.onion = key;
        let image = key.and_then(|(onion, frame, layer)| {
            let skin = OnionSkin {
                before: onion.before,
                after: onion.after,
                opacity: (f32::from(onion.percent) * 2.55).round() as u8,
                tint: onion.tint,
            };
            match layer {
                Some(layer) => doc.sprite().only_layer(layer).onion_skin(frame, &skin),
                None => doc.sprite().onion_skin(frame, &skin),
            }
        });
        self.project.canvas.set_onion(ctx, image.as_ref(), onion.in_front);
        true
    }

    /// Added right to left.
    pub(super) fn onion_buttons(&mut self, ui: &mut Ui) {
        let label = "Onion skin settings";
        let settings = icon_button(ui, icon::CARET_DOWN, label, "", true);
        Popup::from_toggle_button_response(&settings)
            .frame(theme::floating(12, 12))
            .close_behavior(PopupCloseBehavior::CloseOnClickOutside)
            .show(|ui| self.onion_settings(ui));
        let hint = self.hint(ui.ctx(), Command::ToggleOnionSkin);
        let on = self.onion.on;
        if toggle_button(ui, icon::CARDS, "Onion skin", &hint, on, true).clicked() {
            self.onion.on = !on;
        }
    }

    fn onion_settings(&mut self, ui: &mut Ui) {
        let before = self.onion;
        let onion = &mut self.onion;
        ui.set_width(220.0);
        ui.spacing_mut().item_spacing.y = 6.0;
        let row = |ui: &mut Ui, label: &str, field: egui::DragValue<'_>| {
            ui.horizontal(|ui| {
                let label = ui.colored_label(theme::colors().muted, label).id;
                let layout = egui::Layout::right_to_left(egui::Align::Center);
                ui.with_layout(layout, |ui| {
                    ui.add_sized([64.0, 28.0], field).labelled_by(label);
                });
            });
        };
        let frames = 0..=MAX_FRAMES;
        let field = egui::DragValue::new(&mut onion.before).range(frames.clone()).speed(0.05);
        row(ui, "Frames before", field);
        let field = egui::DragValue::new(&mut onion.after).range(frames).speed(0.05);
        row(ui, "Frames after", field);
        let field = egui::DragValue::new(&mut onion.percent).range(5..=100).suffix("%");
        row(ui, "Opacity", field);
        ui.checkbox(&mut onion.tint, "Red before, blue after");
        ui.checkbox(&mut onion.only_layer, "Only the current layer");
        ui.checkbox(&mut onion.in_front, "In front of the artwork");
        // Whoever changes something wants to see it.
        onion.on |= *onion != before;
    }
}
