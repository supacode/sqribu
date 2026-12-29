//! What there is to do with whole tilesets, and how drawing changes them.

use eframe::egui::Ui;
use egui_phosphor::regular as icon;
use sprite_core::TilesetMode;

use super::{App, Command, menu::Menu};
use crate::widgets::icon_button;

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
        self.item(menu, Command::ExportTileset);
    }
}
