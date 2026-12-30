//! What there is to do with whole tilesets, and how drawing changes them.

use eframe::egui::{Button, DragValue, Label, RichText, ScrollArea, TextEdit, Ui, vec2};
use egui_phosphor::regular as icon;
use sprite_core::{TileFlips, TilesetMode, TilesetProperties};

use super::{App, Command, Dialog, dialog_buttons, enter_pressed, menu::Menu, theme, user_data::{Notes, Subject}};
use crate::widgets::{check_box, icon_button};

/// How tall the list of tilesets gets before it scrolls.
const LIST_HEIGHT: f32 = 360.0;
/// The same for the custom properties of one.
const PROPERTIES_HEIGHT: f32 = 148.0;

pub(super) struct TilesetDialog {
    tileset: usize,
    properties: TilesetProperties,
    notes: Notes,
}

/// What a mode is kept as between runs.
pub(super) fn mode_number(mode: TilesetMode) -> usize {
    TilesetMode::ALL.iter().position(|other| *other == mode).unwrap_or_default()
}

pub(super) fn mode_name(mode: TilesetMode) -> &'static str {
    match mode {
        TilesetMode::Edit => t!("tilesets.only_edit_tiles"),
        TilesetMode::EditAndAdd => t!("tilesets.edit_and_add_tiles"),
        TilesetMode::Automatic => t!("tilesets.automatic_tiles"),
        TilesetMode::Add => t!("tilesets.always_add_tiles"),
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
        let button = icon_button(ui, icon::CARET_DOWN, t!("tilesets.what_drawing_does_to_the_tiles"), "", pixels);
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
        menu.separator();
        self.item(menu, Command::DuplicateTileset);
        self.item(menu, Command::DeleteTileset);
        self.item(menu, Command::Tilesets);
    }

    /// Does something with the tileset of the active layer.
    pub(super) fn run_on_tileset(&mut self, command: Command) {
        let doc = &mut self.project.doc;
        let Some(tileset) = doc.active_tileset() else {
            return;
        };
        match command {
            Command::DuplicateTileset => doc.duplicate_tileset(tileset, Some(doc.active_layer())),
            Command::DeleteTileset => self.delete_tileset(tileset),
            _ => self.edit_tileset(tileset),
        }
    }

    fn delete_tileset(&mut self, tileset: usize) {
        if let Err(error) = self.project.doc.remove_tileset(tileset) {
            self.message(error.to_string());
        }
    }

    fn edit_tileset(&mut self, tileset: usize) {
        self.project.playback = None;
        let properties = self.project.doc.sprite().tilesets()[tileset].properties();
        let notes = Notes::new(properties.user_data.clone());
        self.dialog = Some(Dialog::Tileset(Box::new(TilesetDialog { tileset, properties, notes })));
    }

    /// All there are, with the layers that use them.
    pub(super) fn tilesets_dialog(&mut self, ui: &mut Ui) -> bool {
        let enter = enter_pressed(ui.ctx());
        ui.heading(t!("tilesets.tilesets"));
        ui.add_space(8.0);
        let mut wanted = None;
        let list = ScrollArea::vertical().auto_shrink([false, true]).max_height(LIST_HEIGHT);
        list.show(ui, |ui| {
            let doc = &self.project.doc;
            let sprite = doc.sprite();
            for (index, set) in sprite.tilesets().iter().enumerate() {
                let layers = doc.layers_with(index);
                let names: Vec<&str> = layers.iter().map(|layer| sprite.layers()[*layer].name.as_str()).collect();
                let used = if names.is_empty() { t!("tilesets.not_used").to_owned() } else { t!("tilesets.for_names", names = names.join(", ")) };
                let count = match set.tiles().len() - 1 {
                    1 => t!("tilesets.1_tile").to_owned(),
                    count => t!("tilesets.count_tiles", count = count),
                };
                let facts = format!("{} × {} px, {count}", set.tile_width(), set.tile_height());
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 2.0;
                    let width = ui.available_width() - 3.0 * 32.0;
                    ui.vertical(|ui| {
                        ui.set_width(width);
                        ui.spacing_mut().item_spacing.y = 1.0;
                        ui.add(Label::new(&set.name).truncate());
                        for text in [facts, used] {
                            ui.add(Label::new(RichText::new(text).color(theme::colors().muted)).truncate());
                        }
                    });
                    let name = &set.name;
                    let free = doc.can_remove_tileset(index);
                    for (icon, label, enabled) in [
                        (icon::SLIDERS_HORIZONTAL, t!("tilesets.properties_of_name", name = name), true),
                        (icon::COPY_SIMPLE, t!("tilesets.duplicate_name", name = name), true),
                        (icon::TRASH, t!("tilesets.delete_name", name = name), free),
                    ] {
                        let hint = match (icon == icon::TRASH, free) {
                            (true, true) if !layers.is_empty() => t!("tilesets.its_layers_become_normal_ones_that_look"),
                            (true, false) => t!("tilesets.a_layer_with_it_is_locked"),
                            _ => "",
                        };
                        if icon_button(ui, icon, &label, hint, enabled).clicked() {
                            wanted = Some((index, icon));
                        }
                    }
                });
                ui.add_space(8.0);
            }
        });
        match wanted {
            Some((index, icon::TRASH)) => self.delete_tileset(index),
            Some((index, icon::COPY_SIMPLE)) => self.project.doc.duplicate_tileset(index, None),
            Some((index, _)) => self.edit_tileset(index),
            None => {}
        }
        ui.add_space(4.0);
        ui.add_sized(vec2(ui.available_width(), 34.0), Button::new(t!("common.done"))).clicked() || enter
    }

    pub(super) fn tileset_dialog(&mut self, ui: &mut Ui, dialog: &mut TilesetDialog) -> bool {
        let enter = enter_pressed(ui.ctx());
        ui.heading(t!("tilesets.tileset_properties"));
        ui.add_space(8.0);
        let properties = &mut dialog.properties;
        let label = ui.colored_label(theme::colors().muted, t!("tilesets.name")).id;
        let name = TextEdit::singleline(&mut properties.name).char_limit(200).desired_width(f32::INFINITY);
        ui.add(name).labelled_by(label);
        ui.add_space(4.0);
        let label = ui.colored_label(theme::colors().muted, t!("tilesets.number_of_the_first_tile")).id;
        let field = DragValue::new(&mut properties.first_number).speed(0.1);
        ui.add_sized(vec2(120.0, 32.0), field).labelled_by(label);
        ui.add_space(4.0);
        let set = &self.project.doc.sprite().tilesets()[dialog.tileset];
        flip_boxes(ui, &mut properties.flips, set.tile_width() == set.tile_height());
        if let Some(file) = set.external_file() {
            ui.add_space(4.0);
            ui.colored_label(theme::colors().muted, t!("tilesets.linked_to"));
            ui.add(Label::new(shown_link(file)).truncate()).on_hover_text(t!("tilesets.the_file_that_this_tileset_is_from"));
        }
        ui.add_space(8.0);
        let enter = self.notes_fields(ui, &mut dialog.notes, Subject::Tileset, PROPERTIES_HEIGHT) && enter;
        let (confirm, cancel) = dialog_buttons(ui, t!("common.apply"), enter);
        if confirm
            && let Some(user_data) = dialog.notes.data()
        {
            let new = TilesetProperties { user_data, ..dialog.properties.clone() };
            self.project.doc.set_tileset_properties(dialog.tileset, new);
            return true;
        }
        cancel
    }
}

/// The name of a file as another one has it, which may be long or have line breaks.
pub(super) fn shown_link(file: &str) -> String {
    let mut shown: String = file.chars().filter(|letter| !letter.is_control()).take(200).collect();
    if shown.len() < file.len() {
        shown.push('…');
    }
    shown
}

/// Which flipped tiles count as the same one.
pub(super) fn flip_boxes(ui: &mut Ui, flips: &mut TileFlips, square: bool) {
    let hint = t!("tilesets.drawing_and_converting_use_a_flipped_tile");
    ui.colored_label(theme::colors().muted, t!("tilesets.reuse_tiles_flipped")).on_hover_text(hint);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 14.0;
        check_box(ui, &mut flips.x, t!("tilesets.left_right"));
        check_box(ui, &mut flips.y, t!("tilesets.up_down"));
        ui.add_enabled_ui(square, |ui| {
            check_box(ui, &mut flips.diagonal, t!("tilesets.diagonally")).on_disabled_hover_text(t!("tilesets.only_for_square_tiles"));
        });
    });
}
