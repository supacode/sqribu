//! Choosing the ink: how what is drawn goes together with what is there.

use std::sync::Arc;

use eframe::egui::{
    self, Popup, PopupCloseBehavior, Rect, Role, Sense, Ui, WidgetInfo, vec2,
};
use egui_phosphor::regular as icon;
use serde::{Deserialize, Serialize};
use sprite_core::{Color, Ink};

use super::{App, Tool, theme};
use crate::{shown::sprite_color, widgets::{checker, choices, icon_button, slider, swatch, toggle_button}};

const WIDTH: f32 = 276.0;
const SWATCH: f32 = 22.0;
/// More of them would not be told apart in the list.
const MAX_SHADE: usize = 32;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(super) enum Kind {
    #[default]
    Simple,
    Compose,
    Copy,
    LockAlpha,
    Shade,
}

impl Kind {
    const ALL: [Self; 5] =
        [Self::Simple, Self::Compose, Self::Copy, Self::LockAlpha, Self::Shade];

    pub(super) fn name(self) -> &'static str {
        match self {
            Self::Simple => t!("inks.simple"),
            Self::Compose => t!("inks.alpha_compositing"),
            Self::Copy => t!("inks.copy_alpha_and_color"),
            Self::LockAlpha => t!("inks.lock_alpha"),
            Self::Shade => t!("inks.shading"),
        }
    }

    fn icon(self) -> &'static str {
        match self {
            Self::Simple => icon::DROP_SIMPLE,
            Self::Compose => icon::DROP_HALF,
            Self::Copy => icon::STAMP,
            Self::LockAlpha => icon::LOCK_SIMPLE,
            Self::Shade => icon::STAIRS,
        }
    }

    fn explanation(self) -> &'static str {
        match self {
            Self::Simple => t!("inks.see_through_colors_blend_with_what_is"),
            Self::Compose => t!("inks.blends_with_what_is_there_as_strongly"),
            Self::Copy => t!("inks.replaces_what_is_there_along_with_how"),
            Self::LockAlpha => t!("inks.only_changes_colors_what_is_transparent_stays"),
            Self::Shade => {
                t!("inks.each_stroke_moves_colors_one_step_along")
            }
        }
    }
}

/// The ink that all tools draw with.
pub(super) struct InkSettings {
    pub(super) kind: Kind,
    /// In percent.
    pub(super) opacity: u8,
    /// What shading goes through. With less than two, that is the palette.
    pub(super) shade: Vec<Color>,
    /// Those that the user has kept.
    pub(super) saved: Vec<Vec<Color>>,
}

impl Default for InkSettings {
    fn default() -> Self {
        Self {
            kind: Kind::default(),
            opacity: 100,
            shade: Vec::new(),
            saved: Vec::new(),
        }
    }
}

impl App {
    /// Whether the ink makes a difference to the current tool.
    fn uses_ink(&self) -> bool {
        let paints = !self.tool.selects()
            && !self.tool.views()
            && !self.tool.mixes()
            && !matches!(self.tool, Tool::Eraser | Tool::Text | Tool::Eyedropper | Tool::Slice | Tool::Move);
        paints && !self.project.doc.places_tiles()
    }

    pub(super) fn ink_kind(&self) -> Kind {
        match self.ink.kind {
            // Its colors would not matter.
            Kind::Shade if self.tool == Tool::Gradient => Kind::Simple,
            kind if self.uses_ink() => kind,
            _ => Kind::Copy,
        }
    }

    /// Whether a button turns the left color into the right one, wherever the
    /// eraser finds it.
    pub(super) fn replaces_color(&self, secondary: bool) -> bool {
        self.tool == Tool::Eraser && secondary && !self.project.doc.places_tiles()
    }

    /// Goes to the next ink of the list, if there is one and the tool has any.
    pub(super) fn step_ink(&mut self, down: bool) {
        let at = Kind::ALL.iter().position(|kind| *kind == self.ink.kind).unwrap_or(0);
        let next = if down { Some(at + 1) } else { at.checked_sub(1) };
        if let Some(kind) = next.and_then(|next| Kind::ALL.get(next)).filter(|_| self.uses_ink()) {
            self.ink.kind = *kind;
        }
    }

    /// Changes how strong the ink is, in percent.
    pub(super) fn change_ink_opacity(&mut self, by: i32) {
        if self.uses_ink() {
            self.ink.opacity = (i32::from(self.ink.opacity) + by).clamp(1, 100) as u8;
        }
    }

    /// What drawing with a button does.
    pub(super) fn ink_for(&self, secondary: bool) -> Ink {
        let part = |percent: u8| (u32::from(percent) * 255 / 100) as u8;
        let opacity = part(self.ink.opacity);
        match self.ink_kind() {
            _ if self.replaces_color(secondary) => {
                Ink::Replace { color: self.project.doc.sprite().resolve(self.pixel(false)) }
            }
            _ if self.tool == Tool::Blur => Ink::Blur { strength: part(self.strengths.blur) },
            _ if self.tool == Tool::Jumble => Ink::Jumble { strength: part(self.strengths.jumble) },
            Kind::Simple => Ink::Simple,
            Kind::Compose => Ink::Compose { opacity },
            Kind::Copy => Ink::Copy,
            Kind::LockAlpha => Ink::LockAlpha { opacity },
            Kind::Shade => Ink::Shade {
                colors: self.shading_colors(),
                back: !secondary,
            },
        }
    }

    /// Prepares drawing with a button.
    pub(super) fn dip_ink(&mut self, secondary: bool) {
        self.project.doc.set_ink(self.ink_for(secondary));
        self.prepare_brush(Some(secondary));
    }

    fn shading_colors(&self) -> Arc<[Color]> {
        if self.ink.shade.len() > 1 {
            return Arc::from(&self.ink.shade[..]);
        }
        let sprite = self.project.doc.sprite();
        let colors = sprite.palette().iter().enumerate();
        colors.filter(|(i, _)| !sprite.is_transparent_index(*i)).map(|(_, color)| *color).collect()
    }

    /// How a color looks before it is drawn. `None` if it does not matter.
    pub(super) fn inked_preview(&self, color: Color) -> Option<egui::Color32> {
        let shown = sprite_color(color);
        match self.ink_kind() {
            Kind::Shade => None,
            Kind::Compose | Kind::LockAlpha => {
                Some(shown.gamma_multiply(f32::from(self.ink.opacity) / 100.0))
            }
            _ => Some(shown),
        }
    }

    /// The button for choosing it, if the tool has any use for that.
    pub(super) fn ink_button(&mut self, ui: &mut Ui) {
        if !self.uses_ink() {
            return;
        }
        let kind = self.ink_kind();
        let changed = kind != Kind::Simple;
        let button = toggle_button(ui, kind.icon(), t!("inks.ink"), kind.name(), changed, true);
        Popup::from_toggle_button_response(&button)
            .frame(theme::floating(12, 12))
            .close_behavior(PopupCloseBehavior::CloseOnClickOutside)
            .show(|ui| {
                ui.set_width(WIDTH);
                ui.spacing_mut().item_spacing.y = 4.0;
                self.ink_settings(ui);
            });
    }

    fn ink_settings(&mut self, ui: &mut Ui) {
        for kind in Kind::ALL {
            let selected = (self.ink.kind == kind).then_some(0);
            if choices(ui, &[kind.name()], selected, 0.0).is_some() {
                self.ink.kind = kind;
            }
        }
        ui.add_space(4.0);
        let muted = theme::colors().muted;
        ui.colored_label(muted, self.ink.kind.explanation());
        match self.ink.kind {
            Kind::Compose | Kind::LockAlpha => {
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    let label = ui.colored_label(muted, t!("inks.ink_opacity")).id;
                    ui.spacing_mut().slider_width = ui.available_width() - 62.0;
                    slider(ui, egui::Slider::new(&mut self.ink.opacity, 1..=100).show_value(false)).labelled_by(label);
                    let value = egui::DragValue::new(&mut self.ink.opacity).range(1..=100).suffix("%");
                    ui.add_sized(vec2(54.0, 28.0), value).labelled_by(label);
                });
            }
            Kind::Shade => {
                if self.tool == Tool::Gradient {
                    ui.colored_label(muted, t!("inks.gradients_use_the_simple_ink_instead"));
                }
                ui.add_space(4.0);
                self.shade_settings(ui);
            }
            _ => {}
        }
    }

    fn shade_settings(&mut self, ui: &mut Ui) {
        let muted = theme::colors().muted;
        let ink = &mut self.ink;
        ui.horizontal(|ui| {
            ui.colored_label(muted, t!("inks.shades"));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                let any = !ink.shade.is_empty();
                if icon_button(ui, icon::TRASH, t!("inks.clear_shades"), "", any).clicked() {
                    ink.shade.clear();
                }
                let several = ink.shade.len() > 1;
                let known = ink.saved.contains(&ink.shade);
                if icon_button(ui, icon::BOOKMARK_SIMPLE, t!("inks.save_shades"), "", several && !known).clicked() {
                    ink.saved.push(ink.shade.clone());
                }
                if icon_button(ui, icon::ARROWS_LEFT_RIGHT, t!("inks.reverse_shades"), "", several).clicked() {
                    ink.shade.reverse();
                }
            });
        });
        if ink.shade.len() < 2 {
            ui.colored_label(muted, t!("inks.uses_the_whole_palette_until_you_click"));
        }
        if !ink.shade.is_empty() {
            let strip = shade_strip(ui, &ink.shade, t!("inks.current_shades"), WIDTH, Sense::hover());
            strip.on_hover_text(t!("inks.from_left_to_right"));
        }

        ui.add_space(4.0);
        ui.colored_label(muted, t!("inks.click_colors_in_order_click_again_to"));
        let sprite = self.project.doc.sprite();
        egui::ScrollArea::vertical().id_salt("shade colors").max_height(104.0).show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(4.0, 4.0);
                for (index, color) in sprite.palette().iter().enumerate() {
                    if sprite.is_transparent_index(index) {
                        continue;
                    }
                    let at = ink.shade.iter().position(|shade| shade == color);
                    if swatch(ui, *color, SWATCH, at.is_some(), Sense::click()).clicked() {
                        match at {
                            Some(at) => drop(ink.shade.remove(at)),
                            None if ink.shade.len() < MAX_SHADE => ink.shade.push(*color),
                            None => {}
                        }
                    }
                }
            });
        });

        if ink.saved.is_empty() {
            return;
        }
        ui.add_space(4.0);
        ui.colored_label(muted, t!("inks.saved_shades"));
        let mut removed = None;
        egui::ScrollArea::vertical().id_salt("saved shades").max_height(112.0).show(ui, |ui| {
            for (index, shade) in ink.saved.iter().enumerate() {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;
                    let label = t!("inks.shades_index", index = index + 1);
                    let strip = shade_strip(ui, shade, &label, WIDTH - 48.0, Sense::click());
                    if strip.on_hover_text(t!("inks.click_to_use_these")).clicked() {
                        ink.shade.clone_from(shade);
                    }
                    let label = t!("inks.delete_shades_index", index = index + 1);
                    if icon_button(ui, icon::TRASH, &label, "", true).clicked() {
                        removed = Some(index);
                    }
                });
            }
        });
        if let Some(index) = removed {
            ink.saved.remove(index);
        }
    }
}

/// Colors next to each other, as wide as there is room.
fn shade_strip(ui: &mut Ui, colors: &[Color], label: &str, width: f32, sense: Sense) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(vec2(width, 26.0), sense);
    let painter = ui.painter();
    if colors.iter().any(|color| color[3] != 255) {
        checker(painter, rect, 6.0);
    }
    let step = rect.width() / colors.len() as f32;
    for (index, color) in colors.iter().enumerate() {
        let left = rect.left() + index as f32 * step;
        let part = Rect::from_x_y_ranges(left..=left + step, rect.y_range());
        painter.rect_filled(part, 0.0, sprite_color(*color));
    }
    if response.hovered() && sense.senses_click() {
        let line = egui::Stroke::new(1.5, theme::colors().text);
        painter.rect_stroke(rect, 0.0, line, egui::StrokeKind::Inside);
    }
    let role = if sense.senses_click() { Role::Button } else { Role::Image };
    response.widget_info(|| WidgetInfo::labeled(role, true, label));
    response
}
