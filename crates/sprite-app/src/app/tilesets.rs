//! What there is to do with whole tilesets, and how drawing changes them.

use eframe::egui::{DragValue, TextEdit, Ui, vec2};
use egui_phosphor::regular as icon;
use sprite_core::{TileFlips, TilesetMode, TilesetProperties};

use super::{App, Command, Dialog, dialog_buttons, enter_pressed, menu::Menu, theme};
use crate::widgets::{check_box, icon_button};

pub(super) struct TilesetDialog {
    tileset: usize,
    properties: TilesetProperties,
}

/// What a mode is kept as between runs.
pub(super) fn mode_number(mode: TilesetMode) -> usize {
    TilesetMode::ALL.iter().position(|other| *other == mode).unwrap_or_default()
}

pub(super) fn mode_name(mode: TilesetMode) -> &'static str {
    match mode {
        TilesetMode::Edit => "Only Edit Tiles",
        TilesetMode::EditAndAdd => "Edit and Add Tiles",
        TilesetMode::Automatic => "Automatic Tiles",
        TilesetMode::Add => "Always Add Tiles",
    }
}

pub(super) fn mode_icon(mode: TilesetMode) -> &'static str {
    match mode {
        TilesetMode::Edit => icon::PENCIL_SIMPLE,
        TilesetMode::EditAndAdd => icon::GRID_FOUR,
        TilesetMode::Automatic => icon::ARROWS_CLOCKWISE,
        TilesetMode::Add => icon::STACK_PLUS,
    }
}

impl App {
    /// Next to the switch for pixels and tiles.
    pub(super) fn tileset_mode_button(&mut self, ui: &mut Ui) {
        let pixels = !self.project.doc.places_tiles();
        let button = icon_button(ui, icon::CARET_DOWN, "What drawing does to the tiles", "", pixels);
        self.button_menu(&button, Self::tileset_mode_menu);
    }

    fn tileset_mode_menu(&self, menu: &mut Menu) {
        for mode in TilesetMode::ALL {
            self.check_item(menu, self.tileset_mode == mode, Command::TilesetMode(mode));
        }
    }

    /// About the tileset of the active layer.
    pub(super) fn tileset_menu(&self, menu: &mut Menu) {
        self.tileset_mode_menu(menu);
        menu.separator();
        self.add_selected_tiles_menu(menu);
        self.item(menu, Command::TilesetProperties);
        self.item(menu, Command::ExportTileset);
    }

    pub(super) fn edit_tileset(&mut self) {
        if let Some(tileset) = self.project.doc.active_tileset() {
            self.project.playback = None;
            let properties = self.project.doc.sprite().tilesets()[tileset].properties();
            self.dialog = Some(Dialog::Tileset(Box::new(TilesetDialog { tileset, properties })));
        }
    }

    pub(super) fn tileset_dialog(&mut self, ui: &mut Ui, dialog: &mut TilesetDialog) -> bool {
        let enter = enter_pressed(ui.ctx());
        ui.heading("Tileset properties");
        ui.add_space(8.0);
        let properties = &mut dialog.properties;
        let label = ui.colored_label(theme::colors().muted, "Name").id;
        let name = TextEdit::singleline(&mut properties.name).char_limit(200).desired_width(f32::INFINITY);
        ui.add(name).labelled_by(label);
        ui.add_space(4.0);
        let label = ui.colored_label(theme::colors().muted, "Number of the first tile").id;
        let field = DragValue::new(&mut properties.first_number).speed(0.1);
        ui.add_sized(vec2(120.0, 32.0), field).labelled_by(label);
        ui.add_space(4.0);
        let set = &self.project.doc.sprite().tilesets()[dialog.tileset];
        flip_boxes(ui, &mut properties.flips, set.tile_width() == set.tile_height());
        ui.add_space(12.0);
        let (confirm, cancel) = dialog_buttons(ui, "Apply", enter);
        if confirm {
            self.project.doc.set_tileset_properties(dialog.tileset, properties.clone());
        }
        confirm || cancel
    }
}

/// Which flipped tiles count as the same one.
pub(super) fn flip_boxes(ui: &mut Ui, flips: &mut TileFlips, square: bool) {
    let hint = "Drawing and converting use a flipped tile instead of adding one that is its mirror image";
    ui.colored_label(theme::colors().muted, "Reuse tiles flipped").on_hover_text(hint);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 14.0;
        check_box(ui, &mut flips.x, "Left / right");
        check_box(ui, &mut flips.y, "Up / down");
        ui.add_enabled_ui(square, |ui| {
            check_box(ui, &mut flips.diagonal, "Diagonally").on_disabled_hover_text("Only for square tiles");
        });
    });
}
