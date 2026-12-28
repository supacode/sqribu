//! The layer list.

use eframe::egui::{
    self, Align, Align2, FontId, Id, Key, Layout, Rect, Sense, Ui, UiBuilder, Vec2, WidgetInfo,
    accesskit::Role, pos2, vec2,
};
use egui_phosphor::regular as icon;

use super::{App, Reorder, theme};
use crate::widgets::{heading, icon_button, small_icon};

const ROW: f32 = 32.0;

/// A layer name being edited.
pub(super) struct Rename {
    layer: usize,
    text: String,
    focused: bool,
}

impl App {
    pub(super) fn layers_section(&mut self, ui: &mut Ui, max_height: f32) {
        ui.horizontal(|ui| {
            heading(ui, "Layers");
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 0.0;
                if icon_button(ui, icon::PLUS, "New layer", "Shift+N", true).clicked() {
                    self.doc.add_layer();
                }
                let several = self.doc.sprite().layers().len() > 1;
                if icon_button(ui, icon::TRASH, "Delete layer", "", several).clicked() {
                    self.doc.remove_layer();
                }
            });
        });

        egui::ScrollArea::vertical()
            .id_salt("layers")
            .max_height(max_height)
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 2.0;
                let top = ui.cursor().top();
                // The list shows the topmost layer first.
                for layer in (0..self.doc.sprite().layers().len()).rev() {
                    self.layer_row(ui, layer);
                }
                self.drag_layer(ui, top);
            });

        let layer = self.doc.active_layer();
        let mut percent = (f32::from(self.doc.sprite().layers()[layer].opacity) / 2.55).round();
        let before = percent;
        ui.horizontal(|ui| {
            let label = ui.colored_label(theme::MUTED, "Opacity").id;
            let value_width = 56.0;
            ui.spacing_mut().slider_width = ui.available_width() - value_width - 8.0;
            ui.add(egui::Slider::new(&mut percent, 0.0..=100.0).show_value(false))
                .labelled_by(label);
            let value = egui::DragValue::new(&mut percent)
                .range(0.0..=100.0)
                .max_decimals(0)
                .suffix("%");
            ui.add_sized(vec2(value_width, 28.0), value)
                .labelled_by(label);
        });
        if percent != before {
            let opacity = (percent * 2.55).round() as u8;
            self.doc.set_layer_opacity(layer, opacity);
        }
    }

    fn layer_row(&mut self, ui: &mut Ui, index: usize) {
        let layer = &self.doc.sprite().layers()[index];
        let (name, visible, locked) = (layer.name.clone(), layer.visible, layer.locked);
        let selected = index == self.doc.active_layer();

        let size = vec2(ui.available_width(), ROW - 2.0);
        let (rect, row) = ui.allocate_exact_size(size, Sense::click_and_drag());
        row.widget_info(|| WidgetInfo::selected(Role::ListItem, true, selected, &name));
        if selected {
            ui.painter().rect_filled(rect, theme::RADIUS, theme::RAISED);
        } else if row.hovered() {
            ui.painter().rect_filled(rect, theme::RADIUS, theme::LINE);
        }
        if row.is_pointer_button_down_on() && !selected && self.reorder.is_none() {
            self.doc.select_layer(index);
        }
        if row.drag_started() {
            self.reorder = Some(Reorder::Layer);
        }

        let button = |x: f32| Rect::from_center_size(pos2(x, rect.center().y), Vec2::splat(26.0));
        let (icon, label) = if visible {
            (icon::EYE, format!("Hide {name}"))
        } else {
            (icon::EYE_CLOSED, format!("Show {name}"))
        };
        let id = row.id.with("eye");
        let eye = small_icon(ui, button(rect.left() + 16.0), id, icon, &label, !visible);
        if eye.clicked() {
            self.doc.toggle_layer_visible(index);
        }
        // The open lock only appears when it is useful.
        if locked || row.contains_pointer() {
            let (icon, label) = if locked {
                (icon::LOCK_SIMPLE, format!("Unlock {name}"))
            } else {
                (icon::LOCK_SIMPLE_OPEN, format!("Lock {name}"))
            };
            let id = row.id.with("lock");
            let lock = small_icon(ui, button(rect.right() - 16.0), id, icon, &label, locked);
            if lock.clicked() {
                self.doc.toggle_layer_locked(index);
            }
        }

        let mut text = rect;
        text.min.x += 34.0;
        text.max.x -= 34.0;
        if self.rename.as_ref().is_some_and(|r| r.layer == index) {
            self.rename_field(ui, text);
        } else {
            let color = if visible { theme::TEXT } else { theme::MUTED };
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
    }

    fn rename_field(&mut self, ui: &mut Ui, rect: Rect) {
        let Some(rename) = &mut self.rename else {
            return;
        };
        let mut ui = ui.new_child(UiBuilder::new().max_rect(rect.expand2(vec2(6.0, 0.0))));
        let edit = egui::TextEdit::singleline(&mut rename.text)
            .id(Id::unique("rename layer"))
            .char_limit(200)
            .hint_text("Layer name")
            .desired_width(rect.width());
        let response = ui.add(edit);
        if !rename.focused {
            response.request_focus();
            rename.focused = true;
        } else if response.lost_focus() {
            let cancelled = ui.input(|i| i.key_pressed(Key::Escape));
            let (layer, name) = (rename.layer, rename.text.trim().to_owned());
            if !cancelled && !name.is_empty() {
                self.doc.rename_layer(layer, &name);
            }
            self.rename = None;
        }
    }

    /// While a row is being dragged, keeps its layer under the pointer.
    fn drag_layer(&mut self, ui: &Ui, top: f32) {
        if self.reorder != Some(Reorder::Layer) {
            return;
        }
        if let Some(pos) = ui.input(|i| i.pointer.interact_pos()) {
            let last = self.doc.sprite().layers().len() - 1;
            let row = ((pos.y - top) / ROW).max(0.0) as usize;
            self.doc.move_layer(last - row.min(last));
        }
    }
}
