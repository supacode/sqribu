//! How to choose colours, and the popup to set that.

use std::f32::consts::TAU;

use eframe::egui::{
    Align2, Id, Popup, PopupCloseBehavior, Pos2, Response, Sense, Stroke, StrokeKind, Ui, UiBuilder,
    Vec2, WidgetInfo, accesskit::Role, vec2,
};
use egui_phosphor::regular as icon;
use serde::{Deserialize, Serialize};
use sprite_core::{Harmony, HueWheel};

use crate::{
    theme,
    widgets::{choices, icon_button, switch_row},
};

const WIDTH: f32 = 236.0;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(super) enum Mode {
    /// Saturation and brightness, with the hue below.
    #[default]
    Square,
    /// Hue and lightness, with the saturation below.
    Spectrum,
    /// Hue and saturation, with the brightness below.
    Wheel,
    /// Directions of a surface, as colours.
    Normals,
    Sliders,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(super) enum Channels {
    #[default]
    Rgb,
    Hsv,
    Hsl,
    Gray,
}

/// The settings, in a form that is kept between runs.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct View {
    pub(super) mode: Mode,
    pub(super) channels: Channels,
    /// Whether the hues below the square are as pale and dark as the colour.
    pub(super) matched: bool,
    /// Whether the wheel is that of paint, not of light.
    pub(super) paint: bool,
    /// Whether the wheels have fields instead of all colours.
    pub(super) stepped: bool,
    /// As its place among all of them.
    pub(super) harmony: usize,
}

/// A way to choose colors, for scripts.
pub enum Selector {
    Square,
    Spectrum,
    Wheel { paint: bool },
    Normals,
}

impl View {
    pub fn select(&mut self, selector: Selector) {
        self.mode = match selector {
            Selector::Square => Mode::Square,
            Selector::Spectrum => Mode::Spectrum,
            Selector::Wheel { paint } => {
                self.paint = paint;
                Mode::Wheel
            }
            Selector::Normals => Mode::Normals,
        };
    }

    pub(super) fn wheel(&self) -> HueWheel {
        if self.paint { HueWheel::Ryb } else { HueWheel::Rgb }
    }

    pub(super) fn harmony(&self) -> Harmony {
        Harmony::ALL.get(self.harmony).copied().unwrap_or_default()
    }

    /// The button that opens the settings.
    pub(super) fn button(&mut self, ui: &mut Ui) {
        // With an id of its own, or the popup would close when what is above changes.
        let place = UiBuilder::new().scope_id(Id::unique("how to choose colors"));
        let label = t!("color_picker.view.how_to_choose_colors");
        let button = |ui: &mut Ui| icon_button(ui, icon::SLIDERS_HORIZONTAL, label, "", true);
        let button = ui.scope_builder(place, button).inner;
        Popup::from_toggle_button_response(&button)
            .frame(theme::floating(12, 12))
            .close_behavior(PopupCloseBehavior::CloseOnClickOutside)
            .show(|ui| self.settings(ui));
    }

    fn settings(&mut self, ui: &mut Ui) {
        ui.set_width(WIDTH);
        ui.spacing_mut().item_spacing.y = 6.0;
        let (rect, _) = ui.allocate_exact_size(vec2(WIDTH, 24.0), Sense::hover());
        let (font, color) = (theme::semibold(13.0), theme::colors().text);
        ui.painter().text(rect.left_center(), Align2::LEFT_CENTER, t!("color_picker.view.choose_colors_with"), font, color);

        let rows: [&[_]; 2] = [
            &[(Mode::Square, t!("color_picker.view.square")), (Mode::Spectrum, t!("color_picker.view.spectrum")), (Mode::Wheel, t!("color_picker.view.wheel"))],
            &[(Mode::Normals, t!("color_picker.view.normal_map")), (Mode::Sliders, t!("color_picker.view.sliders"))],
        ];
        for row in rows {
            let names: Vec<_> = row.iter().map(|(_, name)| *name).collect();
            let selected = row.iter().position(|(mode, _)| *mode == self.mode);
            if let Some(choice) = choices(ui, &names, selected, 6.0) {
                self.mode = row[choice].0;
            }
        }
        match self.mode {
            Mode::Wheel => {}
            Mode::Square => {
                switch_row(ui, &mut self.matched, t!("color_picker.view.hues_match_the_color"))
                    .on_hover_text(t!("color_picker.view.the_strip_has_them_as_pale_and"));
                return;
            }
            Mode::Normals => {
                switch_row(ui, &mut self.stepped, t!("color_picker.view.in_steps"))
                    .on_hover_text(t!("color_picker.view.twelve_directions_each_in_five_steps_from"));
                return;
            }
            Mode::Spectrum | Mode::Sliders => return,
        }

        ui.add_space(4.0);
        ui.colored_label(theme::colors().muted, t!("color_picker.view.opposite_colors_as_in"));
        let selected = Some(usize::from(self.paint));
        if let Some(choice) = choices(ui, &[t!("color_picker.view.light_rgb"), t!("color_picker.view.paint_ryb")], selected, 6.0) {
            self.paint = choice == 1;
        }
        switch_row(ui, &mut self.stepped, t!("color_picker.view.in_steps"))
            .on_hover_text(t!("color_picker.view.twelve_hues_each_in_five_steps_to"));

        ui.add_space(4.0);
        let label = t!("color_picker.view.harmony_harmony", harmony = self.harmony().name());
        ui.colored_label(theme::colors().muted, label);
        ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
        for row in 0..2 {
            ui.horizontal(|ui| {
                for place in row * 4..row * 4 + 4 {
                    if harmony_button(ui, Harmony::ALL[place], place == self.harmony).clicked() {
                        self.harmony = place;
                    }
                }
            });
        }
    }
}

/// Shows where the colours are on the wheel.
fn harmony_button(ui: &mut Ui, harmony: Harmony, selected: bool) -> Response {
    let size = vec2((WIDTH - 3.0 * 6.0) / 4.0, 44.0);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    let (colors, painter) = (theme::colors(), ui.painter());
    let hot = selected || response.hovered() || response.has_focus();
    let fill = if hot { colors.hover } else { colors.raised };
    painter.rect_filled(rect, theme::RADIUS, fill);
    if selected {
        let line = Stroke::new(1.5, theme::colors().accent);
        painter.rect_stroke(rect, theme::RADIUS, line, StrokeKind::Inside);
    }
    const RADIUS: f32 = 13.0;
    painter.circle_stroke(rect.center(), RADIUS, Stroke::new(1.0, colors.muted));
    for (turn, share) in harmony.places() {
        let dot = on_circle(rect.center(), RADIUS * *share as f32, 90.0 + *turn as f32);
        painter.circle(dot, 3.0, colors.text, Stroke::new(1.5, fill));
    }
    let name = harmony.name();
    response.widget_info(|| WidgetInfo::selected(Role::RadioButton, true, selected, name));
    response.on_hover_text(name)
}

/// Degrees run counterclockwise from the right.
pub(super) fn on_circle(center: Pos2, radius: f32, degrees: f32) -> Pos2 {
    let (sin, cos) = (degrees / 360.0 * TAU).sin_cos();
    center + Vec2::new(cos, -sin) * radius
}
