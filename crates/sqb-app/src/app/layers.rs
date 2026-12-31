//! The layer list.

use eframe::egui::{
    self, Align, Align2, FontId, Id, Key, Layout, PointerButton, Rect, Sense, Ui, UiBuilder, Vec2, WidgetInfo,
    accesskit::Role, pos2, vec2,
};
use egui_phosphor::regular as icon;

use sqb_core::{BlendMode, LayerKind, TileFlips};

use super::{App, Command, Dialog, Reorder, Section, menu::Menu, theme, user_data::paint_label};
use crate::widgets::{icon_button, paint_icon, slider, small_icon, trash_button};

const ROW: f32 = 32.0;
/// With less than this, everything scrolls instead of only the list.
pub(super) const MIN_HEIGHT: f32 = 76.0 + BELOW;
/// The height of what is below the list.
const BELOW: f32 = 110.0;
/// How much further in each group moves its contents.
const INDENT: f32 = 12.0;
/// Deeper layers stop moving further in.
const MAX_INDENT: u16 = 6;
/// How much further in clipped layers are, with an arrow in front of them.
const CLIPPED: f32 = 16.0;

/// A layer name being edited.
pub(super) struct Rename {
    layer: usize,
    text: String,
    focused: bool,
}

/// The blend modes by what they do: none, darken, lighten, add contrast, compare
/// and take over parts of the color.
const BLEND_GROUPS: &[&[BlendMode]] = &[
    &[BlendMode::Normal],
    &[BlendMode::Darken, BlendMode::Multiply, BlendMode::ColorBurn],
    &[
        BlendMode::Lighten,
        BlendMode::Screen,
        BlendMode::ColorDodge,
        BlendMode::Addition,
    ],
    &[BlendMode::Overlay, BlendMode::SoftLight, BlendMode::HardLight],
    &[
        BlendMode::Difference,
        BlendMode::Exclusion,
        BlendMode::Subtract,
        BlendMode::Divide,
    ],
    &[
        BlendMode::Hue,
        BlendMode::Saturation,
        BlendMode::Color,
        BlendMode::Luminosity,
    ],
];

impl App {
    pub(super) fn layers_buttons(&mut self, ui: &mut Ui) {
        let hint = self.hint(ui.ctx(), Command::NewLayer);
        if icon_button(ui, icon::PLUS, t!("layers.new_layer"), &hint, true).clicked() {
            self.project.doc.add_layer();
        }
        let hint = self.hint(ui.ctx(), Command::NewTilemap);
        if icon_button(ui, icon::GRID_FOUR, t!("layers.new_tilemap_layer"), &hint, true).clicked() {
            self.tilemap_settings(false);
        }
        let hint = self.hint(ui.ctx(), Command::Group);
        let groups = self.project.doc.can_group_layers(&self.selected_layers());
        if icon_button(ui, icon::FOLDER_PLUS, t!("layers.group_layer"), &hint, groups).clicked() {
            self.project.doc.group_layers(&self.selected_layers());
        }
        self.dimming_buttons(ui);
        let layers = self.selected_layers();
        let removable = self.project.doc.can_remove_layers(&layers);
        if trash_button(ui, t!("layers.delete_layer"), removable) {
            self.project.doc.remove_layers(&layers);
        }
    }

    pub(super) fn layers_section(&mut self, ui: &mut Ui) {
        // What is below the list needs this much.
        let scrolls = ui.available_height() > MIN_HEIGHT;
        let max_height = if scrolls {
            ui.available_height() - BELOW
        } else {
            f32::INFINITY
        };

        egui::ScrollArea::vertical()
            .id_salt("layers")
            .max_height(max_height)
            .auto_shrink([false, !scrolls])
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 2.0;
                if scrolls {
                    // Behind the rows, so this is for the space below them.
                    let id = ui.scope_id().with("below layers");
                    let rest = ui.interact(ui.clip_rect(), id, Sense::CLICK);
                    self.context_menu(&rest, Self::new_layer_items);
                }
                let top = ui.cursor().top();
                for layer in self.layer_rows() {
                    self.layer_row(ui, layer);
                }
                self.drag_layer(ui, top);
            });

        let layer = self.project.doc.active_layer();
        // The background has nothing to blend with, and references do not.
        let layers = self.project.doc.sprite().without_background(&self.selected_layers());
        let fades = !layers.is_empty();
        let blends = layers.iter().any(|layer| !self.project.doc.sprite().layers()[*layer].is_reference());
        ui.add_enabled_ui(blends, |ui| {
            ui.horizontal(|ui| {
                let label = label_column(ui, t!("layers.blend"));
                let current = self.project.doc.sprite().layers()[layer].blend;
                let mut menu = Menu::default();
                for group in BLEND_GROUPS {
                    menu.separator();
                    for mode in *group {
                        menu.choice(mode.name(), *mode == current, *mode as usize);
                    }
                }
                let width = ui.available_width();
                if let Some(mode) = self.drop_down(ui, t!("layers.blend_mode"), width, label, menu) {
                    self.project.doc.set_layers_blend(&self.selected_layers(), BlendMode::ALL[mode]);
                }
            });
        });
        let opacity = self.project.doc.sprite().layers()[layer].opacity;
        if let Some(opacity) = opacity_row(ui, t!("layers.opacity"), opacity, fades) {
            self.project.doc.set_layers_opacity(&self.selected_layers(), opacity);
        }
        let cels = self.selected_cels();
        let frame = self.project.doc.active_frame();
        let opacity = self.project.doc.sprite().layers()[layer].cel_opacity(frame);
        let enabled = self.project.doc.can_arrange_cels(&cels);
        if let Some(opacity) = opacity_row(ui, t!("layers.cel"), opacity, enabled) {
            self.project.doc.set_cel_opacity(&cels, opacity);
        }
    }

    /// The layers in the list from top to bottom, without folded away ones.
    pub(super) fn layer_rows(&self) -> Vec<usize> {
        let sprite = self.project.doc.sprite();
        let mut rows = Vec::new();
        let mut next = sprite.layers().len();
        while next > 0 {
            next -= 1;
            rows.push(next);
            if sprite.layers()[next].collapsed {
                next = sprite.contents(next).start;
            }
        }
        rows
    }

    /// Selects the next layer up or down the list.
    pub(super) fn step_layer(&mut self, up: bool) {
        let active = self.project.doc.active_layer();
        let mut rows = self.layer_rows().into_iter();
        // The active one may be folded away.
        let next = if up {
            rows.rfind(|row| *row > active)
        } else {
            rows.find(|row| *row < active)
        };
        if let Some(next) = next {
            self.go_to_layer(next);
        }
    }

    /// Asks for the tiles of a new layer, or of what the active one becomes.
    pub(super) fn tilemap_settings(&mut self, convert: bool) {
        self.dialog = Some(Dialog::Tilemap {
            convert,
            tileset: None,
            width: 16.min(self.project.doc.sprite().width()),
            height: 16.min(self.project.doc.sprite().height()),
            flips: TileFlips::default(),
        });
    }

    /// Lets the name of the active layer be typed.
    pub(super) fn rename_layer(&mut self) {
        let layer = self.project.doc.active_layer();
        self.layout.set_open(Section::Layers, true);
        // It may be folded away.
        let parents: Vec<usize> = self.project.doc.sprite().parents(layer).collect();
        for group in parents {
            if self.project.doc.sprite().layers()[group].collapsed {
                self.project.doc.toggle_group_collapsed(group);
            }
        }
        self.rename = Some(Rename {
            layer,
            text: self.project.doc.sprite().layers()[layer].name.clone(),
            focused: false,
        });
    }

    fn layer_row(&mut self, ui: &mut Ui, index: usize) {
        let layer = &self.project.doc.sprite().layers()[index];
        let (name, visible, locked) = (layer.name.clone(), layer.visible, layer.locked);
        let (kind, collapsed, level) = (layer.kind, layer.collapsed, layer.level);
        let showing = self.project.doc.sprite().is_visible(index);
        let is_background = self.project.doc.sprite().is_background(index);
        let clipped = self.project.doc.sprite().base_of(index).is_some();
        let (own_color, note) = (layer.user_data.color, layer.user_data.text.clone());
        let label_color = self.project.doc.sprite().label_color(index);
        let chosen = self.selected_layers();
        let selected = chosen.contains(&index);

        let size = vec2(ui.available_width(), ROW - 2.0);
        let (rect, row) = ui.allocate_exact_size(size, Sense::click_and_drag());
        row.widget_info(|| WidgetInfo::selected(Role::ListItem, true, selected, &name));
        if selected && chosen.len() > 1 {
            // As in the timeline.
            ui.painter().rect_filled(rect, theme::RADIUS, theme::colors().accent.gamma_multiply(0.3));
            if index == self.project.doc.active_layer() {
                let line = egui::Stroke::new(1.0, theme::colors().accent);
                ui.painter().rect_stroke(rect, theme::RADIUS, line, egui::StrokeKind::Inside);
            }
        } else if selected {
            ui.painter().rect_filled(rect, theme::RADIUS, theme::colors().raised);
        } else if row.hovered() {
            ui.painter().rect_filled(rect, theme::RADIUS, theme::colors().line);
        }
        paint_label(ui, rect, own_color, label_color);
        self.click_layer(ui, &row, index);
        if row.drag_started_by(PointerButton::Primary) {
            let origin = ui.input(|i| i.pointer.press_origin());
            self.reorder = Some(Reorder::Layer {
                start_x: origin.map_or(rect.center().x, |pos| pos.x),
                level,
            });
        }

        let button = |x: f32| Rect::from_center_size(pos2(x, rect.center().y), Vec2::splat(26.0));
        let (icon, label) = if visible {
            (icon::EYE, t!("layers.hide", name = name))
        } else {
            (icon::EYE_CLOSED, t!("layers.show", name = name))
        };
        let id = row.id.with("eye");
        let eye = small_icon(ui, button(rect.left() + 16.0), id, icon, &label, !visible);
        if eye.clicked() && ui.input(|i| i.modifiers.alt) {
            self.project.doc.solo_layers(&[index]);
        } else if eye.clicked() {
            self.project.doc.toggle_layer_visible(index);
        }
        // Right-clicking the buttons on the row is for its menu too.
        let mut anywhere = row.union(eye);
        // The open lock only appears when it is useful.
        if locked || row.contains_pointer() {
            let (icon, label) = if locked {
                (icon::LOCK_SIMPLE, t!("layers.unlock", name = name))
            } else {
                (icon::LOCK_SIMPLE_OPEN, t!("layers.lock", name = name))
            };
            let id = row.id.with("lock");
            let lock = small_icon(ui, button(rect.right() - 16.0), id, icon, &label, locked);
            if lock.clicked() {
                self.project.doc.toggle_layer_locked(index);
            }
            anywhere = anywhere.union(lock);
        }

        let mut text = rect;
        text.min.x += 34.0 + f32::from(level.min(MAX_INDENT)) * INDENT;
        text.max.x -= 34.0;
        let color = if showing { theme::colors().text } else { theme::colors().muted };
        if clipped {
            paint_clipped(ui, &mut text, 13.0);
        }
        match kind {
            LayerKind::Image if is_background => {
                let place = button(text.left() + 7.0);
                paint_icon(ui.painter(), place, icon::SELECTION_BACKGROUND, 15.0, color);
                text.min.x += 20.0;
            }
            LayerKind::Reference => {
                let place = button(text.left() + 7.0);
                paint_icon(ui.painter(), place, icon::IMAGE, 15.0, color);
                text.min.x += 20.0;
            }
            LayerKind::Image => {}
            LayerKind::Group => {
                let (icon, label) = if collapsed {
                    (icon::CARET_RIGHT, t!("layers.expand", name = name))
                } else {
                    (icon::CARET_DOWN, t!("layers.collapse", name = name))
                };
                let id = row.id.with("caret");
                let caret = button(text.left() + 5.0).shrink2(vec2(4.0, 0.0));
                let caret = small_icon(ui, caret, id, icon, &label, false);
                if caret.clicked() {
                    self.project.doc.toggle_group_collapsed(index);
                }
                anywhere = anywhere.union(caret);
                let folder = if collapsed {
                    icon::FOLDER_SIMPLE
                } else {
                    icon::FOLDER_OPEN
                };
                paint_icon(ui.painter(), button(text.left() + 22.0), folder, 15.0, color);
                text.min.x += 36.0;
            }
            LayerKind::Tilemap { .. } => {
                let place = button(text.left() + 7.0);
                paint_icon(ui.painter(), place, icon::GRID_FOUR, 15.0, color);
                text.min.x += 20.0;
            }
        }
        if self.rename.as_ref().is_some_and(|r| r.layer == index) {
            self.rename_field(ui, text);
        } else {
            ui.painter().with_clip_rect(text).text(
                text.left_center(),
                Align2::LEFT_CENTER,
                &name,
                FontId::proportional(13.0),
                color,
            );
            if row.double_clicked() {
                self.rename = Some(Rename {
                    layer: index,
                    text: name,
                    focused: false,
                });
            }
        }
        if anywhere.secondary_clicked() && !selected {
            self.go_to_layer(index);
        }
        self.context_menu(&anywhere, Self::layer_menu);
        if !note.is_empty() && self.reorder.is_none() {
            row.on_hover_text(note);
        }
    }

    fn rename_field(&mut self, ui: &mut Ui, rect: Rect) {
        let Some(rename) = &mut self.rename else {
            return;
        };
        let mut ui = ui.new_child(UiBuilder::new().max_rect(rect.expand2(vec2(6.0, 0.0))));
        let edit = egui::TextEdit::singleline(&mut rename.text)
            .id(Id::unique("rename layer"))
            .char_limit(200)
            .hint_text(t!("layers.name"))
            .desired_width(rect.width());
        let response = ui.add(edit);
        if !rename.focused {
            response.request_focus();
            rename.focused = true;
        } else if response.lost_focus() {
            let cancelled = ui.input(|i| i.key_pressed(Key::Escape));
            let (layer, name) = (rename.layer, rename.text.trim().to_owned());
            if !cancelled && !name.is_empty() {
                self.project.doc.rename_layer(layer, &name);
            }
            self.rename = None;
        }
    }

    /// While a row is being dragged, keeps its layer under the pointer.
    fn drag_layer(&mut self, ui: &Ui, top: f32) {
        let Some(Reorder::Layer { start_x, level }) = self.reorder else {
            return;
        };
        let Some(pos) = ui.input(|i| i.pointer.interact_pos()) else {
            return;
        };
        let sprite = self.project.doc.sprite();
        let several = self.selected_layers().len() > 1;
        let chosen = sprite.outermost(&sprite.without_background(&self.selected_layers()));
        if chosen.is_empty() {
            return;
        }
        // What is clipped to them comes along, above what is under the pointer.
        let layers = self.project.doc.layers_to_move(&chosen);
        let (moving, held) = (sprite.with_contents(&layers), sprite.with_contents(&chosen));
        let mut others = self.layer_rows();
        let along = others.iter().filter(|row| moving[**row] && !held[**row]).count();
        others.retain(|row| !moving[*row]);
        let row = (((pos.y - top) / ROW).max(0.0) as usize).saturating_sub(along).min(others.len());
        let to = others.get(row).map_or(0, |below| {
            let gone = moving[..*below].iter().filter(|moving| **moving).count();
            below + 1 - gone
        });

        let sideways = pos.x - start_x;
        let mut wanted = f32::from(level) + (sideways / INDENT).round();
        let mut deepest = 0;
        if let Some(above) = row.checked_sub(1).map(|row| others[row]) {
            let layer = &sprite.layers()[above];
            let open = layer.is_group() && !layer.collapsed;
            deepest = layer.level + u16::from(open);
            // Dropping something right below an empty group fills it.
            if open && sideways > -INDENT && sprite.contents(above).all(|i| moving[i]) {
                wanted = f32::from(deepest);
            }
        }
        let level = (wanted.max(0.0) as u16).min(deepest);
        let moved = self.project.doc.move_layers(&layers, to, level);
        if several {
            let moved = layers.iter().zip(moved).filter(|(layer, _)| chosen.contains(layer));
            self.keep_layers(moved.map(|(_, place)| place).collect());
        }
    }
}

/// The arrow in front of a layer that is clipped to the one below.
pub(super) fn paint_clipped(ui: &Ui, text: &mut Rect, size: f32) {
    let place = Rect::from_center_size(pos2(text.left() + 6.0, text.center().y), Vec2::splat(size));
    let painter = ui.painter().with_clip_rect(text.intersect(ui.clip_rect()));
    paint_icon(&painter, place, icon::ARROW_ELBOW_LEFT_DOWN, size, theme::colors().muted);
    text.min.x += CLIPPED;
}

/// Returns the opacity if it has been changed.
fn opacity_row(ui: &mut Ui, label: &str, opacity: u8, enabled: bool) -> Option<u8> {
    let before = (f32::from(opacity) / 2.55).round();
    let mut percent = before;
    let row = ui.add_enabled_ui(enabled, |ui| {
        ui.horizontal(|ui| {
            let label = label_column(ui, label);
            // More if letters are larger than usual.
            let font = egui::TextStyle::Button.resolve(ui.style());
            let widest = ui.painter().layout_no_wrap("100%".to_owned(), font, theme::colors().text).size().x;
            let value_width = (widest + 2.0 * ui.spacing().button_padding.x).ceil().max(56.0);
            ui.spacing_mut().slider_width = ui.available_width() - value_width - 8.0;
            slider(ui, egui::Slider::new(&mut percent, 0.0..=100.0).show_value(false))
                .labelled_by(label);
            let value = egui::DragValue::new(&mut percent)
                .range(0.0..=100.0)
                .max_decimals(0)
                .suffix("%");
            ui.add_sized(vec2(value_width, 28.0), value)
                .labelled_by(label);
        });
    });
    if label == t!("layers.cel") {
        row.response.on_hover_text(t!("layers.cel_opacity.hint"));
    }
    (percent != before).then(|| (percent * 2.55).round() as u8)
}

/// A label as wide as the others in its column.
fn label_column(ui: &mut Ui, text: &str) -> Id {
    let layout = Layout::left_to_right(Align::Center);
    ui.allocate_ui_with_layout(vec2(48.0, 28.0), layout, |ui| {
        ui.set_min_width(48.0);
        ui.colored_label(theme::colors().muted, text).id
    })
    .inner
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_list_has_every_blend_mode_once() {
        let mut listed = BLEND_GROUPS.concat();
        listed.sort_by_key(|mode| *mode as usize);
        assert_eq!(listed, BlendMode::ALL);
    }
}
