//! The settings of the text tool, and the list of fonts.

use std::collections::HashMap;

use eframe::egui::{
    self, Align2, Id, Key, Popup, PopupCloseBehavior, Rect, Role, ScrollArea, Sense, TextureHandle, TextureOptions, Ui, WidgetInfo,
    pos2, vec2,
};
use egui_phosphor::regular as icon;
use sprite_core::Image;

use super::{
    Parts, TextSettings,
    fonts::Fonts,
    typeset::{Look, Typeset},
};
use crate::{
    app::{App, GAP, theme, tool_hint},
    canvas::to_texture,
    widgets::{choices, drop_down_button, toggle_button},
};

/// The largest size of letters, and the widest outline, in pixels.
const MAX_SIZE: i32 = 256;
const MAX_OUTLINE: i32 = 16;
const LIST_WIDTH: f32 = 270.0;
const ROW: f32 = 30.0;
/// How large the names of fonts are, in points.
const NAME: f32 = 16.0;
/// How many fonts to open at most in one frame, as each takes a moment.
const AT_ONCE: usize = 2;

/// The list of fonts.
#[derive(Default)]
pub(super) struct Names {
    /// Empty until it is needed.
    families: Vec<String>,
    filter: String,
    /// Names written in their own font. `None` if it does not have the letters.
    pictures: HashMap<String, Option<TextureHandle>>,
}

impl App {
    pub(in crate::app) fn text_options(&mut self, ui: &mut Ui) {
        if self.project.doc.places_tiles() {
            return tool_hint(ui, t!("text.options.text_is_made_of_pixels_not_tiles"));
        }
        ui.spacing_mut().item_spacing.x = 6.0;
        let mut settings = std::mem::take(&mut self.text.settings);
        self.family_field(ui, "font of the text", 132.0, t!("text.options.font"), &mut settings.family);
        settings.size_field(ui);
        settings.look_fields(ui);
        self.text.settings = settings;
        ui.add_space(GAP);
        tool_hint(ui, match self.project.typing {
            Some(_) => t!("text.options.enter_or_a_click_next_to_it"),
            None => t!("text.options.click_where_to_type"),
        });
    }

    /// The list of all fonts.
    pub(in crate::app) fn family_field(&mut self, ui: &mut Ui, id: &str, width: f32, label: &str, chosen_family: &mut String) {
        let button = drop_down_button(ui, Id::unique(id), width, chosen_family);
        let family = chosen_family.clone();
        button.widget_info(|| {
            let mut info = WidgetInfo::labeled(Role::ComboBox, true, label);
            info.current_text_value = Some(family.clone());
            info
        });
        if button.clicked() {
            self.text.names.filter.clear();
        }
        let chosen = Popup::from_toggle_button_response(&button)
            .frame(theme::floating(12, 8))
            .close_behavior(PopupCloseBehavior::CloseOnClickOutside)
            .show(|ui| {
                ui.set_width(LIST_WIDTH);
                let chosen = self.text.names.show(ui, &mut self.text.fonts, &family, button.clicked());
                if chosen.is_some() {
                    ui.close();
                }
                chosen
            });
        if let Some(chosen) = chosen.and_then(|shown| shown.inner) {
            *chosen_family = chosen;
        }
    }
}

/// The fields that the dialog for text has too.
impl TextSettings {
    pub(super) fn size_field(&mut self, ui: &mut Ui) {
        let size = egui::DragValue::new(&mut self.size).range(1..=MAX_SIZE).speed(0.2).suffix(" px");
        let size = ui.add_sized(vec2(56.0, 28.0), size).on_hover_text(t!("text.options.how_large_the_letters_are"));
        size.widget_info(|| WidgetInfo::labeled(Role::SpinButton, true, t!("text.options.text_size")));
    }

    pub(super) fn look_fields(&mut self, ui: &mut Ui) {
        ui.scope(|ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            for (on, icon, label, hint) in [
                (&mut self.bold, icon::TEXT_B, t!("text.options.bold"), ""),
                (&mut self.italic, icon::TEXT_ITALIC, t!("text.options.italic"), ""),
                (&mut self.smooth, icon::CIRCLE_HALF, t!("text.options.smooth_edges"), t!("text.options.with_colors_in_between")),
            ] {
                if toggle_button(ui, icon, label, hint, *on, true).clicked() {
                    *on = !*on;
                }
            }
        });
        let layout = egui::Layout::left_to_right(egui::Align::Center);
        let kinds = [(Parts::Fill, t!("text.options.fill")), (Parts::Outline, t!("text.options.outline")), (Parts::Both, t!("text.options.both"))];
        ui.allocate_ui_with_layout(vec2(186.0, 30.0), layout, |ui| {
            ui.set_width(186.0);
            let selected = kinds.iter().position(|(parts, _)| *parts == self.parts);
            if let Some(choice) = choices(ui, &kinds.map(|(_, name)| name), selected, 4.0) {
                self.parts = kinds[choice].0;
            }
        });
        if self.parts != Parts::Fill {
            let width = egui::DragValue::new(&mut self.outline).range(1..=MAX_OUTLINE).speed(0.05).suffix(" px");
            let width = ui.add_sized(vec2(48.0, 28.0), width);
            let width = width.on_hover_text(t!("text.options.how_wide_the_outline_is_with_both"));
            width.widget_info(|| WidgetInfo::labeled(Role::SpinButton, true, t!("text.options.outline_width")));
        }
    }
}

impl Names {
    /// The list with a field to look for a name. Returns the one chosen.
    fn show(&mut self, ui: &mut Ui, fonts: &mut Fonts, current: &str, opened: bool) -> Option<String> {
        if self.families.is_empty() {
            self.families = fonts.families();
        }
        let field = egui::TextEdit::singleline(&mut self.filter).id(Id::unique("find a font")).hint_text(t!("text.options.find_a_font"));
        let field = ui.add_sized(vec2(ui.available_width(), 28.0), field);
        field.widget_info(|| WidgetInfo::labeled(Role::TextInput, true, t!("text.options.find_a_font")));
        if opened {
            field.request_focus();
        }
        ui.add_space(4.0);
        let wanted = self.filter.trim().to_lowercase();
        let found: Vec<_> = self.families.iter().filter(|name| name.to_lowercase().contains(&wanted)).cloned().collect();
        if found.is_empty() {
            ui.colored_label(theme::colors().muted, t!("text.options.no_font_has_that_name"));
            return None;
        }
        // The first one is what typing its name was for.
        if field.lost_focus() && !wanted.is_empty() && ui.input(|i| i.key_pressed(Key::Enter)) {
            return found.into_iter().next();
        }
        let mut list = ScrollArea::vertical().max_height(320.0).auto_shrink([false, true]);
        ui.spacing_mut().item_spacing.y = 0.0;
        if let Some(at) = found.iter().position(|name| name == current).filter(|_| opened) {
            list = list.vertical_scroll_offset((at as f32 - 4.0).max(0.0) * ROW);
        }
        let mut left = AT_ONCE;
        let rows = list.show_rows(ui, ROW, found.len(), |ui, rows| {
            let mut chosen = None;
            for name in &found[rows] {
                if self.row(ui, fonts, name, name == current, &mut left) {
                    chosen = Some(name.clone());
                }
            }
            chosen
        });
        rows.inner
    }

    fn row(&mut self, ui: &mut Ui, fonts: &mut Fonts, name: &str, current: bool, left: &mut usize) -> bool {
        let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), ROW), Sense::click());
        response.widget_info(|| WidgetInfo::selected(Role::Button, true, current, name));
        if !self.pictures.contains_key(name) {
            if *left > 0 {
                *left -= 1;
                self.pictures.insert(name.to_owned(), picture(ui, fonts, name));
            }
            ui.ctx().request_repaint();
        }
        let colors = theme::colors();
        let painter = ui.painter().with_clip_rect(rect.intersect(ui.clip_rect()));
        if current || response.hovered() {
            painter.rect_filled(rect, theme::RADIUS, if current { theme::colors().accent } else { colors.hover });
        }
        let color = if current { theme::colors().on_accent } else { colors.text };
        let start = pos2(rect.left() + 8.0, rect.center().y);
        match self.pictures.get(name) {
            Some(Some(texture)) => {
                let size = texture.resolution_vec2() / ui.pixels_per_point();
                let place = Rect::from_min_size(pos2(start.x, start.y - size.y / 2.0), size);
                let whole = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
                painter.image(texture.id(), place, whole, color);
            }
            _ => {
                let font = egui::TextStyle::Button.resolve(ui.style());
                painter.text(start, Align2::LEFT_CENTER, name, font, color);
            }
        }
        response.clicked()
    }
}

/// The name of a font, written with it.
fn picture(ui: &Ui, fonts: &mut Fonts, name: &str) -> Option<TextureHandle> {
    let size = (NAME * ui.pixels_per_point()).round() as i32;
    let look = Look { family: name.to_owned(), size, bold: false, italic: false, smooth: true };
    let face = fonts.face(name, false, false)?;
    if !name.chars().all(|letter| face.has(letter)) {
        return None;
    }
    let cover = Typeset::new(fonts, &look, name)?.cover(&look);
    // Some have letters without outlines, such as those made of pictures.
    if cover.values.iter().all(|value| *value == 0) {
        return None;
    }
    let pixels = cover.values.iter().map(|value| [255, 255, 255, *value]).collect();
    let image = Image::from_pixels(cover.width as u32, cover.height as u32, pixels);
    Some(ui.ctx().load_texture(name, to_texture(&image), TextureOptions::LINEAR))
}
