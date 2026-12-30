//! Showing the frames around the active one.

use eframe::egui::{self, Align2, Id, Popup, PopupCloseBehavior, Sense, Ui, Vec2, vec2};
use egui_phosphor::regular as icon;
use serde::{Deserialize, Serialize};
use sprite_core::{
    Color, Direction, OnionSkin,
    onion::{AFTER, Around, BEFORE},
};

use super::{App, Command, theme};
use crate::widgets::{
    color32, divider, icon_button, slider, stepper, switch_row, toggle_button,
};

pub(super) const MAX_FRAMES: usize = 8;

/// The settings, in a form that is kept between runs.
#[derive(Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(super) struct Onion {
    pub(super) on: bool,
    pub(super) before: usize,
    pub(super) after: usize,
    pub(super) percent: u8,
    /// How much fainter each frame further away is, in percent.
    fade: u8,
    pub(super) tint: bool,
    pub(super) only_layer: bool,
    pub(super) in_front: bool,
    /// Whether the frames at the other end of a loop show at its ends.
    pub(super) looped: bool,
}

impl Default for Onion {
    fn default() -> Self {
        Self {
            on: false,
            before: 1,
            after: 1,
            percent: 50,
            fade: 50,
            tint: true,
            only_layer: false,
            in_front: false,
            looped: true,
        }
    }
}

/// What the picture of the frames around was made for: the settings, the active
/// frame, the layer if it is only about that, and what the frame loops in.
pub(super) type OnionKey = (Onion, usize, Option<usize>, Option<Around>);

impl App {
    /// Brings the picture up to date. Returns whether it is another one.
    pub(super) fn redraw_onion(&mut self, ctx: &egui::Context, frames_changed: bool) -> bool {
        let (doc, onion) = (&self.project.doc, self.onion);
        // It would only flicker during playback.
        let shown = onion.on && self.project.playback.is_none();
        let key = shown.then(|| {
            let layer = onion.only_layer.then_some(doc.active_layer());
            (onion, doc.active_frame(), layer, onion.looped.then(|| self.loop_around()).flatten())
        });
        if key == self.project.onion && !(frames_changed && shown) {
            return false;
        }
        self.project.onion = key;
        let image = key.and_then(|(onion, frame, layer, within)| {
            let skin = OnionSkin {
                before: onion.before,
                after: onion.after,
                opacity: (f32::from(onion.percent) * 2.55).round() as u8,
                fade: onion.fade,
                tint: onion.tint,
                within,
            };
            let sprite = self.project.canvas.dimmed(doc.sprite());
            match layer {
                Some(layer) => sprite.only_layer(layer).onion_skin(frame, &skin),
                None => sprite.onion_skin(frame, &skin),
            }
        });
        let shown = (doc.sprite(), doc.active_frame());
        self.project.canvas.set_onion(ctx, image, onion.in_front, shown);
        true
    }

    /// What the active frame loops in: the frames set for now, or a tag.
    fn loop_around(&self) -> Option<Around> {
        let sprite = self.project.doc.sprite();
        if let Some(frames) = self.looped_section() {
            return Some(Around { frames, turns: false });
        }
        let tag = &sprite.tags()[sprite.looped_tag(self.project.doc.active_frame(), true)?];
        let turns = matches!(tag.direction, Direction::PingPong | Direction::PingPongReverse);
        Some(Around { frames: (tag.from, tag.to), turns })
    }

    /// Added right to left.
    pub(super) fn onion_buttons(&mut self, ui: &mut Ui) {
        let label = t!("onion.onion_skin_settings");
        let settings = icon_button(ui, icon::CARET_DOWN, label, "", true);
        Popup::from_toggle_button_response(&settings)
            .frame(theme::floating(12, 12))
            .close_behavior(PopupCloseBehavior::CloseOnClickOutside)
            .show(|ui| self.onion_settings(ui));
        let hint = self.hint(ui.ctx(), Command::ToggleOnionSkin);
        let on = self.onion.on;
        if toggle_button(ui, icon::CARDS, t!("onion.onion_skin"), &hint, on, true).clicked() {
            self.onion.on = !on;
        }
    }

    fn onion_settings(&mut self, ui: &mut Ui) {
        let onion = &mut self.onion;
        ui.set_width(236.0);
        ui.spacing_mut().item_spacing.y = 6.0;
        let (rect, _) = ui.allocate_exact_size(vec2(236.0, 24.0), Sense::hover());
        let (font, color) = (theme::semibold(13.0), theme::colors().text);
        let left = rect.left_center();
        ui.painter().text(left, Align2::LEFT_CENTER, t!("onion.onion_skin_2"), font, color);

        let before = *onion;
        let row = |ui: &mut Ui, label: &str, dot: Option<Color>, field: &mut dyn FnMut(&mut Ui, Id)| {
            ui.horizontal(|ui| {
                let label = ui.colored_label(theme::colors().muted, label).id;
                if let Some(dot) = dot {
                    let (rect, _) = ui.allocate_exact_size(Vec2::splat(8.0), Sense::hover());
                    ui.painter().circle_filled(rect.center(), 4.0, color32(dot));
                }
                let layout = egui::Layout::right_to_left(egui::Align::Center);
                ui.with_layout(layout, |ui| field(ui, label));
            });
        };
        // Which color is which, as long as there are any.
        let dot = |color| before.tint.then_some(color);
        row(ui, t!("onion.frames_before"), dot(BEFORE), &mut |ui, label| {
            stepper(ui, &mut onion.before, 0..=MAX_FRAMES, label, t!("onion.frames_before_2"));
        });
        row(ui, t!("onion.frames_after"), dot(AFTER), &mut |ui, label| {
            stepper(ui, &mut onion.after, 0..=MAX_FRAMES, label, t!("onion.frames_after_2"));
        });
        // Fading says how much fainter each one further away is.
        for (label, percent, range) in
            [(t!("onion.opacity"), &mut onion.percent, 5..=100), (t!("onion.fade_per_frame"), &mut onion.fade, 0..=95)]
        {
            row(ui, label, None, &mut |ui, label| {
                let field = egui::DragValue::new(percent).range(range.clone()).suffix("%");
                ui.add_sized([48.0, 28.0], field).labelled_by(label);
                ui.spacing_mut().slider_width = 80.0;
                slider(ui, egui::Slider::new(percent, range.clone()).show_value(false)).labelled_by(label);
            });
        }
        divider(ui);
        ui.add_space(-6.0);
        switch_row(ui, &mut onion.tint, t!("onion.tint_red_and_blue"));
        switch_row(ui, &mut onion.only_layer, t!("onion.only_the_current_layer"));
        switch_row(ui, &mut onion.in_front, t!("onion.in_front_of_the_artwork"));
        switch_row(ui, &mut onion.looped, t!("onion.go_around_in_loops"));
        // Whoever changes something wants to see it.
        onion.on |= *onion != before;
    }
}
