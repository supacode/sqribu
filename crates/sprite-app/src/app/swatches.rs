//! The Palette section: the colors of the sprite, to draw with and to change.

use eframe::egui::{self, Vec2};
use egui_phosphor::regular as icon;
use sprite_core::{Color, TRANSPARENT};

use super::{App, Ink, theme};
use crate::widgets::{icon_button, swatch, toggle_button, trash_button};

impl App {
    pub(super) fn palette_section(&mut self, ui: &mut egui::Ui) {
        let ink = *self.edited_ink();
        let indexed = self.project.doc.sprite().is_indexed();
        let palette = self.project.doc.sprite().palette().to_vec();
        ui.scope(|ui| {
            ui.spacing_mut().item_spacing = Vec2::splat(4.0);
            // Swatches fill the width; there are more to a row if there is room.
            let width = ui.available_width();
            let columns = ((width / 32.0) as usize).max(8);
            let size = (width - (columns - 1) as f32 * 4.0) / columns as f32;
            // Rows are as tall as the swatches, not as a button.
            ui.spacing_mut().interact_size.y = size;
            self.palette_grid(ui, &palette, columns, size);
        });
        if indexed && ink.color[3] != 0 && !palette.contains(&ink.color) {
            ui.colored_label(theme::colors().muted, "Draws in the closest palette color.");
        }
    }

    pub(super) fn palette_buttons(&mut self, ui: &mut egui::Ui) {
        let ink = *self.edited_ink();
        let free = self.project.doc.can_add_palette_color();
        if icon_button(ui, icon::PLUS, "Add color to palette", "", free).clicked() {
            self.edited_ink().index = self.project.doc.add_palette_color(ink.color);
        }
        let label = "Edit palette colors: the picker changes the selected one";
        let on = self.editing_palette;
        if toggle_button(ui, icon::PENCIL_SIMPLE, label, "", on, true).clicked() {
            self.editing_palette = !on;
        }
        let menu = icon_button(ui, icon::SWATCHES, "Presets, files and sorting", "", true);
        self.button_menu(&menu, Self::palette_menu);
        let removable = ink
            .index
            .filter(|i| self.project.doc.can_remove_palette_color(*i));
        let label = "Delete palette color";
        if trash_button(ui, label, removable.is_some())
            && let Some(index) = removable
        {
            self.remove_palette_color(index);
        }
    }

    pub(super) fn remove_palette_color(&mut self, index: usize) {
        self.project.doc.remove_palette_color(index);
        self.palette_moved();
    }

    /// Draws with a palette entry from now on.
    pub(super) fn use_palette_color(&mut self, index: usize, secondary: bool) {
        let sprite = self.project.doc.sprite();
        let Some(color) = sprite.palette().get(index).copied() else {
            return;
        };
        let transparent = sprite.is_transparent_index(index);
        self.editing_secondary = secondary;
        *self.edited_ink() = Ink {
            color: if transparent { TRANSPARENT } else { color },
            index: Some(index),
        };
    }

    fn palette_grid(
        &mut self,
        ui: &mut egui::Ui,
        palette: &[Color],
        columns: usize,
        size: f32,
    ) {
        let current = *self.edited_ink();
        // One of several equal colours can be meant, but does not have to be.
        let index = current.index.filter(|i| palette.get(*i) == Some(&current.color));
        for (row, colors) in palette.chunks(columns).enumerate() {
            ui.horizontal(|ui| {
                for (column, color) in colors.iter().enumerate() {
                    let position = row * columns + column;
                    let selected = index.map_or(*color == current.color, |i| i == position);
                    let transparent = self.project.doc.sprite().is_transparent_index(position);
                    let color = if transparent { TRANSPARENT } else { *color };
                    let response = swatch(ui, color, size, selected);
                    if response.clicked() {
                        self.use_palette_color(position, false);
                    }
                    if self.right_click_menus {
                        self.context_menu(&response, |app, menu| {
                            app.swatch_menu(menu, position, color);
                        });
                    } else if response.secondary_clicked() {
                        self.use_palette_color(position, true);
                    }
                }
            });
        }
    }
}
