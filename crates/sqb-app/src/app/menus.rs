//! Context menus. Right-clicking something selects it, so that most entries are
//! the same commands that the menu bar has.

use std::path::Path;

use eframe::egui::{Event, Id, Key, Modifiers, Popup, Pos2, Response, Ui};
use egui_phosphor::regular as icon;
use sqb_core::{Color, ColorMode, Tile, Reshape, Transform};

use super::{
    App, Command, Section, Tool,
    commands::TRANSFORMS,
    effects::EffectKind,
    extensions::Place,
    files::FileAction,
    handles::Reshaping,
    menu::Menu,
    projects::TabAction,
    timeline_clipboard::Part,
    symmetry::Axis,
    system_menu::Choice,
};
use crate::widgets::drop_down_button;
#[cfg(target_os = "macos")]
use super::system_menu::SystemMenu;

/// Drop-down lists that are higher are scrolled.
const LONGEST_LIST: f32 = 436.0;

/// Longer names are cut off in menus.
const NAME_LENGTH: usize = 24;

/// A menu of the system on its way to the screen.
pub(super) enum Opening {
    Commands(Menu),
    /// For the tab of a sprite.
    Tab(Menu<TabAction>),
    /// For something in the Files section.
    File(Menu<FileAction>),
    /// The choices of the drop-down list with that id.
    List(Id, Menu<usize>),
}

impl App {
    /// Uses the menus of the system instead of our own, where it has them.
    #[cfg(target_os = "macos")]
    pub fn use_system_menus(&mut self) {
        let titles = self.bar_menus().into_iter().map(|(title, _)| title);
        self.system_menu = SystemMenu::new(&self.ctx, &titles.collect::<Vec<_>>());
        self.slim = self.has_system_menus();
    }

    /// Has the system say how hard pens are pressed.
    #[cfg(target_os = "macos")]
    pub fn use_pens(&self) {
        super::pen::watch();
    }

    pub(super) fn has_system_menus(&self) -> bool {
        self.system_menu.is_some()
    }

    /// The menus of the bar with their titles.
    pub(super) fn bar_menus(&self) -> Vec<(&'static str, Menu)> {
        let menu = |build: &dyn Fn(&mut Menu)| {
            let mut menu = Menu::default();
            build(&mut menu);
            menu
        };
        vec![
            (t!("menus.file"), menu(&|menu| self.file_menu(menu))),
            (t!("menus.edit"), menu(&|menu| self.edit_menu(menu))),
            (t!("menus.sprite"), menu(&|menu| self.sprite_menu(menu))),
            (t!("menus.palette"), menu(&|menu| self.palette_menu(menu))),
            (t!("menus.layer"), menu(&|menu| self.layer_menu(menu))),
            (t!("menus.frame"), menu(&|menu| self.frame_menu(menu))),
            (t!("menus.effects"), menu(&|menu| {
                for kind in EffectKind::ALL {
                    if kind == EffectKind::Outline {
                        menu.separator();
                    }
                    self.item(menu, Command::Effect(kind));
                }
                self.added_items(menu, Place::Effects);
            })),
            (t!("menus.view"), menu(&|menu| self.view_menu(menu))),
            (t!("menus.help"), menu(&|menu| {
                self.item(menu, Command::RunByName);
                self.item(menu, Command::Shortcuts);
                self.added_items(menu, Place::Help);
                menu.separator();
                self.item(menu, Command::UserGuide);
                self.item(menu, Command::ReleaseNotes);
                // macOS has it in the menu of the app.
                if !self.has_system_menus() {
                    menu.separator();
                    self.item(menu, Command::About);
                }
            })),
        ]
    }

    fn file_menu(&self, menu: &mut Menu) {
        self.item(menu, Command::New);
        self.item(menu, Command::Open);
        self.item(menu, Command::OpenFolder);
        menu.submenu(icon::CLOCK_COUNTER_CLOCKWISE, t!("menus.open_recent"), self.recent_menu());
        self.item(menu, Command::ReopenTab);
        self.recovery_item(menu);
        self.item(menu, Command::ImportSheet);
        menu.separator();
        self.item(menu, Command::Save);
        self.item(menu, Command::SaveAs);
        if self.can_run(Command::SaveWithClippingApplied) {
            self.item(menu, Command::SaveWithClippingApplied);
        }
        menu.separator();
        // The menu with the other sections is as long as small windows allow.
        self.history_item(menu);
        let mut export = Menu::default();
        self.item(&mut export, Command::ExportFrame);
        self.item(&mut export, Command::ExportFrames);
        self.item(&mut export, Command::ExportGif);
        self.item(&mut export, Command::ExportSheet);
        self.item(&mut export, Command::ExportTileset);
        export.separator();
        self.item(&mut export, Command::RepeatExport);
        self.added_items(&mut export, Place::Export);
        menu.submenu(icon::EXPORT, t!("menus.export"), export);
        self.screenshot_menu(menu);
        menu.submenu(icon::ARROW_SQUARE_OUT, t!(super::open_with::TITLE), self.open_with_commands());
        menu.submenu(icon::SCROLL, t!("menus.scripts"), self.scripts_menu());
        menu.separator();
        self.item(menu, Command::CloseTab);
        self.item(menu, Command::CloseAllTabs);
        self.item(menu, Command::CloseFolder);
        // macOS has these in the menu of the app.
        if !self.has_system_menus() {
            menu.separator();
            self.item(menu, Command::Settings);
            self.item(menu, Command::Quit);
        }
    }

    fn edit_menu(&self, menu: &mut Menu) {
        self.item(menu, Command::Undo);
        self.item(menu, Command::Redo);
        menu.separator();
        for command in [Command::Cut, Command::Copy, Command::CopyMerged, Command::Paste] {
            self.item_as(menu, self.copy_label(command), command);
        }
        let mut special = Menu::default();
        self.item(&mut special, Command::PasteAsSprite);
        self.item(&mut special, Command::PasteAsLayer);
        self.item(&mut special, Command::PasteAsReference);
        self.item(&mut special, Command::InsertText);
        self.added_items(&mut special, Place::PasteSpecial);
        menu.submenu(icon::CLIPBOARD, t!("menus.paste_special"), special);
        self.item(menu, Command::Clear);
        self.item(menu, Command::FillSelection);
        self.item(menu, Command::StrokeSelection);
        menu.separator();
        for command in [
            Command::SelectAll,
            Command::Deselect,
            Command::Reselect,
            Command::InvertSelection,
            Command::SelectColorRange,
        ] {
            self.item(menu, command);
        }
        let mut modify = Menu::default();
        for reshape in Reshape::ALL {
            self.item(&mut modify, Command::ReshapeSelection(reshape));
        }
        modify.separator();
        self.item(&mut modify, Command::LoadSelection);
        self.item(&mut modify, Command::SaveSelection);
        self.added_items(&mut modify, Place::Select);
        menu.submenu(icon::SELECTION, t!("menus.modify_selection"), modify);
        menu.separator();
        self.item(menu, Command::NewBrush);
        menu.separator();
        // Turning has a menu of its own, or this one would be too long for small windows.
        let mut rotate = Menu::default();
        for transform in TRANSFORMS {
            let flips = matches!(transform, Transform::FlipX | Transform::FlipY);
            self.item(if flips { &mut *menu } else { &mut rotate }, Command::Transform(transform));
        }
        self.added_items(&mut rotate, Place::Transform);
        menu.submenu(icon::ARROW_CLOCKWISE, t!("menus.rotate"), rotate);
        let mut shift = Menu::default();
        for (x, y) in [(-1, 0), (1, 0), (0, -1), (0, 1)] {
            self.item(&mut shift, Command::ShiftAround { x, y });
        }
        menu.submenu(icon::ARROWS_OUT_CARDINAL, t!("menus.shift_around"), shift);
        for reshaping in [Reshaping::Distort, Reshaping::Warp] {
            self.check_item(menu, self.turning.reshaping == reshaping, Command::ToggleReshaping(reshaping));
        }
        menu.separator();
        self.check_item(menu, self.right_click_menus, Command::ToggleRightClickMenus);
    }

    fn sprite_menu(&self, menu: &mut Menu) {
        for merged in [false, true] {
            self.item(menu, Command::DuplicateSprite { merged });
        }
        self.item(menu, Command::SpriteFromSelection);
        menu.separator();
        for command in [Command::ResizeSprite, Command::ResizeCanvas] {
            self.item(menu, command);
        }
        menu.separator();
        self.item(menu, Command::CropToSelection);
        self.item(menu, Command::Trim);
        self.item(menu, Command::TrimToGrid);
        menu.separator();
        for transform in TRANSFORMS {
            self.item(menu, Command::TransformSprite(transform));
        }
        menu.separator();
        let mode = self.project.doc.sprite().color_mode();
        if mode != ColorMode::Rgb {
            self.item(menu, Command::ConvertToRgb);
        }
        if mode != ColorMode::Gray {
            self.item(menu, Command::ConvertToGray);
        }
        if !matches!(mode, ColorMode::Indexed { .. }) {
            self.item(menu, Command::ConvertToIndexed);
        }
        menu.submenu(icon::PALETTE, t!("menus.closest_colors"), self.matching_menu());
        self.check_item(menu, self.project.doc.sprite().has_layer_ids(), Command::ToggleLayerIds);
        menu.separator();
        self.item(menu, Command::Tilesets);
        self.item(menu, Command::SpriteProperties);
        self.added_items(menu, Place::Sprite);
    }

    fn grid_menu(&self) -> Menu {
        let mut menu = Menu::default();
        self.check_item(&mut menu, self.grid_view.grid.on, Command::ToggleGrid);
        self.check_item(&mut menu, self.grid_view.pixels.on, Command::TogglePixelGrid);
        self.check_item(&mut menu, self.grid_view.snap, Command::ToggleSnap);
        menu.separator();
        self.item(&mut menu, Command::SelectionAsGrid);
        menu
    }

    fn view_menu(&self, menu: &mut Menu) {
        self.zoom_items(menu);
        self.screen_menu(menu);
        for group in Section::MENU {
            menu.separator();
            for section in group.iter().filter(|section| **section != Section::History) {
                let command = match section {
                    Section::Timeline => Command::ToggleTimeline,
                    _ => Command::ToggleSection(*section),
                };
                self.check_item(menu, self.layout.is_open(*section), command);
            }
        }
        menu.separator();
        let symmetry = self.project.doc.symmetry();
        for axis in Axis::ALL {
            self.check_item(menu, axis.is_on(symmetry), Command::ToggleMirror(axis));
        }
        menu.separator();
        let tiled = self.project.doc.tiled();
        self.check_item(menu, tiled.x, Command::ToggleTiled { across: true });
        self.check_item(menu, tiled.y, Command::ToggleTiled { across: false });
        menu.submenu(icon::HASH_STRAIGHT, t!("menus.grid_and_snapping"), self.grid_menu());
        self.show_menu_items(menu);
        menu.separator();
        self.check_item(menu, self.dimming.on, Command::ToggleDimming);
        self.check_item(menu, self.onion.on, Command::ToggleOnionSkin);
        self.look_menu(menu);
        menu.submenu(icon::LAYOUT, t!("menus.layouts"), self.layout_menu());
    }

    /// Opens the system menu that was asked for, and returns what was chosen
    /// from any of them.
    pub(super) fn system_choice(&mut self) -> Option<Command> {
        // Only now, as the last frame has to be on screen before this waits.
        let opening = self.opening.take();
        let system = self.system_menu.as_ref()?;
        if let Some((opening, at)) = &opening {
            let at = at.map(|at| at * self.ctx.zoom_factor());
            match opening {
                Opening::Commands(menu) => system.open(menu, at),
                Opening::Tab(menu) => system.open(menu, at),
                Opening::File(menu) => system.open(menu, at),
                Opening::List(_, menu) => system.open(menu, at),
            }
        }
        for choice in system.choices() {
            let command = match choice {
                Choice::Command(command) => command,
                Choice::Context(index) => match opening.as_ref().map(|(opening, _)| opening) {
                    Some(Opening::Commands(menu)) => action(menu, index)?,
                    Some(Opening::Tab(menu)) => {
                        let action = action(menu, index)?;
                        return self.run_on_tab(action);
                    }
                    Some(Opening::File(menu)) => {
                        let action = action(menu, index)?;
                        self.run_on_file(action);
                        return None;
                    }
                    Some(Opening::List(id, menu)) => {
                        self.picked = Some((*id, action(menu, index)?));
                        return None;
                    }
                    None => continue,
                },
            };
            // Dialogs come first.
            if self.dialog.is_some() {
                return None;
            }
            if self.ctx.text_edit_focused() && self.edit_text(command) {
                return None;
            }
            return self.can_run(command).then_some(command);
        }
        None
    }

    /// While something is being typed, the system's Edit menu is about that.
    /// Returns whether the command was for it.
    fn edit_text(&self, command: Command) -> bool {
        let key = |key, modifiers| Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers,
        };
        let command_key = Modifiers::MAC_CMD | Modifiers::COMMAND;
        let event = match command {
            Command::Cut => Event::Cut,
            Command::Copy => Event::Copy,
            Command::Undo => key(Key::Z, command_key),
            Command::Redo => key(Key::Z, command_key | Modifiers::SHIFT),
            Command::SelectAll => key(Key::A, command_key),
            Command::Paste => {
                self.request_paste();
                return true;
            }
            _ => return false,
        };
        self.ctx.input_mut(|i| i.events.push(event));
        true
    }

    /// Brings the system's menu bar up to date.
    pub(super) fn update_system_menu(&mut self) {
        if !self.has_system_menus() {
            return;
        }
        let mut menus: Vec<_> = self.bar_menus().into_iter().map(|(_, menu)| menu).collect();
        let (blocked, typing) = (self.dialog.is_some(), self.ctx.text_edit_focused());
        for entry in menus.iter_mut().flat_map(Menu::entries_mut) {
            let for_text = matches!(
                entry.action,
                Command::Cut
                    | Command::Copy
                    | Command::Paste
                    | Command::SelectAll
                    | Command::Undo
                    | Command::Redo
            );
            entry.enabled = !blocked && (entry.enabled || (typing && for_text));
        }
        // The system takes this key before the window gets it.
        let waits = self.waits_for_shortcut();
        let key = |command| self.keymap.keys(command).first().copied().filter(|_| !waits);
        let (quit, settings) = (key(Command::Quit), key(Command::Settings));
        if let Some(system) = &mut self.system_menu {
            system.set_own_keys(quit, settings);
            system.update(menus);
        }
    }

    /// Asks for a menu of the system. Without a position it is at the pointer.
    pub(super) fn open_system_menu(&mut self, menu: Opening, at: Option<Pos2>) {
        self.opening = Some((menu, at));
        self.ctx.request_repaint();
    }

    /// A list to choose one from. Returns what was chosen, which is one of the
    /// actions of the menu.
    pub(super) fn drop_down(
        &mut self,
        ui: &mut Ui,
        name: &str,
        width: f32,
        label: Id,
        menu: Menu<usize>,
    ) -> Option<usize> {
        let id = ui.scope_id().with(name);
        let entries = menu.entries();
        let chosen = entries.iter().find(|entry| entry.checked == Some(true));
        let chosen = chosen.map_or("", |entry| entry.label.as_str());
        let button = drop_down_button(ui, id, width, chosen).labelled_by(label);
        if self.has_system_menus() {
            if button.clicked() {
                self.open_system_menu(Opening::List(id, menu), Some(button.rect.left_top()));
            }
            let (_, picked) = self.picked.take_if(|(list, _)| *list == id)?;
            return Some(picked);
        }
        let popup = Popup::menu(&button).width(width).show(|ui| {
            menu.show_as_list(ui, LONGEST_LIST)
        });
        popup?.inner
    }

    /// Shows a menu when something is right-clicked.
    pub(super) fn context_menu(
        &mut self,
        response: &Response,
        build: impl FnOnce(&Self, &mut Menu),
    ) {
        self.show_menu(Popup::context_menu(response), response.secondary_clicked(), build);
    }

    /// Shows a menu when a button is clicked.
    pub(super) fn button_menu(
        &mut self,
        button: &Response,
        build: impl FnOnce(&Self, &mut Menu),
    ) {
        self.show_menu(Popup::menu(button), button.clicked(), build);
    }

    /// `opens` is whether it was asked for just now.
    fn show_menu(&mut self, popup: Popup<'_>, opens: bool, build: impl FnOnce(&Self, &mut Menu)) {
        let mut menu = Menu::default();
        if self.has_system_menus() {
            if opens {
                build(self, &mut menu);
                self.open_system_menu(Opening::Commands(menu), None);
            }
            return;
        }
        let chosen = popup.show(|ui| {
            build(self, &mut menu);
            menu.show(ui)
        });
        self.command = chosen.and_then(|chosen| chosen.inner).or(self.command);
    }

    // The canvas.

    /// Whether a right-click there is for the menu, not for the tool.
    pub(super) fn opens_menu(&self, pos: Pos2) -> bool {
        // Moving, slices and selections have no use for a second color, nor does what is
        // around the sprite.
        let colorless = matches!(self.tool, Tool::Move | Tool::Slice | Tool::Text | Tool::Hand) || self.tool.selects();
        if self.tool == Tool::Zoom {
            return false;
        }
        let at = self.project.canvas.pixel_at(pos, self.canvas_rect);
        let (x, y) = self.project.doc.wrap_pixel(at);
        self.right_click_menus || colorless || !self.project.doc.sprite().contains(x, y)
    }

    pub(super) fn canvas_context_menu(&mut self, response: &Response, tool_wanted: bool) {
        let mut popup = Popup::context_menu(response);
        let mut opens = false;
        if response.secondary_clicked() {
            let pos = response.interact_pointer_pos();
            match pos.filter(|pos| !tool_wanted && self.opens_menu(*pos)) {
                Some(pos) => {
                    opens = true;
                    // The menu is about the frame that was clicked.
                    self.project.playback = None;
                    self.menu_at = self.exact_position(pos);
                    if self.tool == Tool::Slice {
                        self.select_slice_at(pos);
                    }
                }
                None => popup = popup.open_memory(None),
            }
        }
        self.show_menu(popup, opens, |app, menu| {
            if app.tool == Tool::Slice && app.selected_slice().is_some() {
                app.slice_menu(menu);
            } else {
                app.canvas_menu(menu);
            }
            if app.shows_only_canvas() {
                menu.separator();
                app.item_as(menu, t!("menus.show_everything"), Command::ToggleOnlyCanvas);
            }
        });
    }

    fn canvas_menu(&self, menu: &mut Menu) {
        let doc = &self.project.doc;
        let sprite = doc.sprite();
        let (layer, frame) = (doc.active_layer(), doc.active_frame());
        let at = (self.menu_at.0.floor() as i32, self.menu_at.1.floor() as i32);
        if sprite.contains(at.0, at.1) {
            let pick = |secondary| Command::Pick { secondary };
            if doc.places_tiles() {
                let tile = sprite.tile_at(layer, frame, at.0, at.1);
                if tile.is_some_and(|tile| tile != Tile::EMPTY) {
                    self.item_with(menu, icon::EYEDROPPER, t!("menus.pick_tile"), pick(false));
                }
            } else if sprite.find_color(self.pick_source, layer, frame, self.menu_at).is_some_and(|(c, _)| c[3] != 0) {
                self.item(menu, pick(false));
                self.item(menu, pick(true));
            }
            if let Some(found) = sprite.layer_at(frame, at.0, at.1).filter(|i| *i != layer) {
                let label = t!("menus.go_to_linked", shorten = shorten(&sprite.layers()[found].name));
                self.item_as(menu, &label, Command::SelectLayer(found));
            }
            // Says why drawing does not work, and helps with it.
            if !self.layers_are(|layer| layer.visible) {
                self.item_as(menu, t!("menus.show_layer"), Command::ToggleLayerVisible);
            }
            if self.layers_are(|layer| layer.locked) {
                let icon = icon::LOCK_SIMPLE_OPEN;
                self.item_with(menu, icon, t!("menus.unlock_layer"), Command::ToggleLayerLocked);
            }
        }
        menu.separator();
        self.item(menu, Command::Undo);
        self.item(menu, Command::Redo);
        menu.separator();
        for command in [Command::Cut, Command::Copy, Command::Paste, Command::Clear] {
            self.item(menu, command);
        }
        if doc.selection().is_some() {
            self.item(menu, Command::Deselect);
            self.item(menu, Command::CropToSelection);
            self.item(menu, Command::FillSelection);
            self.item(menu, Command::StrokeSelection);
            menu.separator();
            for transform in [Transform::FlipX, Transform::FlipY, Transform::Clockwise] {
                self.item(menu, Command::Transform(transform));
            }
        }
        menu.separator();
        self.zoom_items(menu);
        menu.separator();
        self.item(menu, Command::ExportFrame);
        menu.separator();
        let label = if self.right_click_menus {
            self.right_button.instead_of_menu()
        } else {
            t!("menus.open_with_right_click")
        };
        self.item_as(menu, label, Command::ToggleRightClickMenus);
    }

    pub(super) fn zoom_items(&self, menu: &mut Menu) {
        for command in [Command::ZoomIn, Command::ZoomOut, Command::Fit] {
            self.item(menu, command);
        }
    }

    // Layers.

    pub(super) fn layer_menu(&self, menu: &mut Menu) {
        let doc = &self.project.doc;
        let layer = &doc.sprite().layers()[doc.active_layer()];
        let layers = self.selected_layers();
        let several = layers.len() > 1;
        let or = |plural: &'static str, one: &'static str| if several { plural } else { one };
        self.new_layer_items(menu);
        self.item(menu, Command::LayerFromSelection { cut: false });
        self.item(menu, Command::LayerFromSelection { cut: true });
        self.item(menu, Command::SelectArtwork);
        menu.separator();
        self.item(menu, Command::RenameLayer);
        self.item(menu, Command::LayerProperties);
        self.item_as(menu, or(t!("menus.duplicate_layers"), t!("menus.duplicate_layer")), Command::DuplicateLayer);
        self.part_items(menu, &[Part::Layers]);
        let (icon, label) = if self.layers_are(|layer| layer.visible) {
            (icon::EYE_CLOSED, or(t!("menus.hide_layers"), t!("menus.hide_layer")))
        } else {
            (icon::EYE, or(t!("menus.show_layers"), t!("menus.show_layer")))
        };
        self.item_with(menu, icon, label, Command::ToggleLayerVisible);
        let label = if doc.is_solo(&layers) {
            t!("menus.show_other_layers")
        } else {
            or(t!("menus.show_only_these_layers"), Command::SoloLayer.label())
        };
        self.item_as(menu, label, Command::SoloLayer);
        let (icon, label) = if self.layers_are(|layer| layer.locked) {
            (icon::LOCK_SIMPLE_OPEN, or(t!("menus.unlock_layers"), t!("menus.unlock_layer")))
        } else {
            (icon::LOCK_SIMPLE, or(t!("menus.lock_layers"), t!("menus.lock_layer")))
        };
        self.item_with(menu, icon, label, Command::ToggleLayerLocked);
        if self.layers_are(|layer| !layer.is_group()) {
            let continuous = self.layers_are(|layer| layer.continuous);
            self.check_item(menu, continuous, Command::ToggleLayerContinuous);
        }
        if self.can_run(Command::ToggleLayerClipped) {
            self.check_item(menu, self.layers_are(|layer| layer.is_clipped()), Command::ToggleLayerClipped);
        }
        menu.separator();
        self.item_as(menu, or(t!("menus.group_layers"), t!("menus.group_layer")), Command::Group);
        if layer.is_group() && !several {
            self.item(menu, Command::Ungroup);
            let (icon, label) = if layer.collapsed {
                (icon::ARROWS_OUT_LINE_VERTICAL, t!("menus.expand_group"))
            } else {
                (icon::ARROWS_IN_LINE_VERTICAL, t!("menus.collapse_group"))
            };
            self.item_with(menu, icon, label, Command::ToggleGroupCollapsed);
        }
        if !several && layer.is_reference() {
            self.item(menu, Command::FitReference);
        } else if !several && !layer.is_group() {
            if !doc.sprite().has_background() {
                self.item(menu, Command::MakeBackground);
            }
            if layer.tileset().is_none() {
                self.item(menu, Command::MakeTilemap);
            } else {
                let mut tileset = Menu::default();
                self.tileset_menu(&mut tileset);
                menu.submenu(icon::GRID_FOUR, t!("menus.tileset"), tileset);
            }
            if layer.tileset().is_some() || doc.sprite().is_background(doc.active_layer()) {
                self.item(menu, Command::MakePlain);
            }
        }
        menu.separator();
        let single = if layer.is_group() { t!("menus.merge_group") } else { t!("menus.merge_down") };
        self.item_as(menu, or(t!("menus.merge_layers"), single), Command::MergeLayers);
        let label = if doc.has_hidden_layers() {
            self.item(menu, Command::FlattenLayers { visible_only: true });
            t!("menus.flatten_and_drop_hidden")
        } else {
            t!("menus.flatten_layers")
        };
        self.item_as(menu, label, Command::FlattenLayers { visible_only: false });
        menu.separator();
        if several && doc.selection().is_none() {
            self.item_as(menu, t!("menus.clear_artwork"), Command::ClearCels);
        } else if !layer.is_group() {
            self.item(menu, Command::Clear);
        }
        self.item_as(menu, or(t!("menus.delete_layers"), t!("menus.delete_layer")), Command::DeleteLayer);
        self.added_items(menu, Place::Layer);
    }

    /// For the space below the layers.
    pub(super) fn new_layer_items(&self, menu: &mut Menu) {
        self.item(menu, Command::NewLayer);
        self.item(menu, Command::NewTilemap);
        self.item(menu, Command::NewReference);
    }

    // The timeline.

    pub(super) fn frame_menu(&self, menu: &mut Menu) {
        let doc = &self.project.doc;
        self.new_frame_items(menu);
        self.part_items(menu, &[Part::Frames, Part::Cels]);
        menu.separator();
        let mut playback = Menu::default();
        self.playback_menu(&mut playback);
        menu.submenu(icon::PLAY, t!("menus.playback"), playback);
        let duration = doc.sprite().frames()[doc.active_frame()].duration_ms;
        let label = t!("menus.use_duration_for_all", duration = duration);
        self.item_as(menu, &label, Command::UseDurationForAll);
        self.item(menu, Command::AskForFrame);
        self.item(menu, Command::ExportFrame);
        menu.separator();
        self.cel_menu(menu);
        menu.separator();
        let several = self.selected_frames().len() > 1;
        self.item_as(menu, if several { t!("menus.delete_frames") } else { t!("menus.delete_frame") }, Command::DeleteFrame);
        self.added_items(menu, Place::Frame);
    }

    pub(super) fn cel_menu(&self, menu: &mut Menu) {
        let several = !self.selected_cels().is_single();
        let item = |menu: &mut Menu, command: Command, plural: &str| {
            self.item_as(menu, if several { plural } else { command.label() }, command);
        };
        let copy = |linked| Command::DuplicateCels { linked };
        item(menu, copy(false), t!("menus.duplicate_cels_to_next_frames"));
        item(menu, copy(true), t!("menus.duplicate_as_linked_cels"));
        menu.separator();
        self.item(menu, Command::LinkCels);
        item(menu, Command::UnlinkCels, t!("menus.unlink_cels"));
        item(menu, Command::ClearCels, t!("menus.clear_cels"));
        menu.separator();
        item(menu, Command::CelForward, t!("menus.bring_cels_forward"));
        item(menu, Command::CelBackward, t!("menus.send_cels_backward"));
        self.item(menu, Command::ResetCelOrder);
        menu.separator();
        self.item(menu, Command::ReverseFrames);
        self.item(menu, Command::ReverseCels);
        menu.separator();
        self.item(menu, Command::CelProperties);
        self.added_items(menu, Place::Cel);
    }

    /// For the space next to the frames, too.
    pub(super) fn new_frame_items(&self, menu: &mut Menu) {
        let label = if self.has_several_frames() { t!("menus.duplicate_frames") } else { Command::NewFrame.label() };
        self.item_as(menu, label, Command::NewFrame);
        self.item(menu, Command::NewEmptyFrame);
        self.item(menu, Command::NewTag);
    }

    pub(super) fn play_item(&self, menu: &mut Menu) {
        let (icon, label) = if self.is_playing() {
            (icon::PAUSE, t!("menus.pause"))
        } else {
            (icon::PLAY, t!("menus.play"))
        };
        self.item_with(menu, icon, label, Command::Play);
    }

    pub(super) fn tag_menu(&self, menu: &mut Menu, index: usize) {
        let Some(tag) = self.project.doc.sprite().tags().get(index) else {
            return;
        };
        self.item(menu, Command::EditTag(index));
        menu.separator();
        for (icon, label, frame) in [
            (icon::SKIP_BACK, t!("menus.go_to_first_frame"), tag.from),
            (icon::SKIP_FORWARD, t!("menus.go_to_last_frame"), tag.to),
        ] {
            self.item_with(menu, icon, label, Command::GoToFrame(frame));
        }
        menu.separator();
        self.item(menu, Command::DeleteTag(index));
        self.added_items(menu, Place::Tag);
    }

    pub(super) fn preview_menu(&self, menu: &mut Menu) {
        self.play_preview_item(menu);
        let mut playback = Menu::default();
        self.preview_playback_menu(&mut playback);
        menu.submenu(icon::SLIDERS_HORIZONTAL, t!("menus.playback"), playback);
        self.item(menu, Command::ToggleOnlyPreview);
        menu.separator();
        for command in [
            Command::ZoomPreview { closer: true },
            Command::ZoomPreview { closer: false },
            Command::FitPreview,
        ] {
            self.item(menu, command);
        }
        menu.separator();
        self.item(menu, Command::ExportFrame);
        self.item(menu, Command::ExportGif);
        self.item(menu, Command::ExportSheet);
    }

    // Slices and tiles.

    pub(super) fn slice_menu(&self, menu: &mut Menu) {
        let key = self.slice_key();
        self.item(menu, Command::RenameSlice);
        self.item_as(menu, &self.slices_label(key!("menus.duplicate_slices.one"), key!("menus.duplicate_slices.many")), Command::DuplicateSlice);
        self.item(menu, Command::SliceProperties);
        menu.separator();
        let nine = key.is_some_and(|key| key.center.is_some());
        let label = if nine { t!("menus.remove_9_slice") } else { t!("menus.add_9_slice") };
        self.item_as(menu, label, Command::ToggleNineSlice);
        let pivot = key.is_some_and(|key| key.pivot.is_some());
        let label = if pivot { t!("menus.remove_pivot") } else { t!("menus.add_pivot") };
        self.item_as(menu, label, Command::TogglePivot);
        if self.project.doc.sprite().frames().len() > 1 {
            self.item(menu, Command::ChangeSliceFromHere);
        }
        menu.separator();
        self.item(menu, Command::ExportSlice);
        menu.separator();
        self.item(menu, Command::SelectSlices);
        self.item_as(menu, &self.slices_label(key!("menus.delete_slices.one"), key!("menus.delete_slices.many")), Command::DeleteSlice);
        self.added_items(menu, Place::Slice);
    }

    pub(super) fn tile_menu(&self, menu: &mut Menu) {
        self.item(menu, Command::FlipTileX);
        self.item(menu, Command::FlipTileY);
        self.item(menu, Command::SwapTileAxes);
        menu.separator();
        self.item(menu, Command::TilesetProperties);
        self.item(menu, Command::ExportTileset);
        menu.separator();
        self.tiles_menu(menu);
    }

    // Colors.

    /// For one of the two drawing colors.
    pub(super) fn color_menu(&self, menu: &mut Menu, color: Color) {
        self.item(menu, Command::CopyHex(color));
        self.item(menu, Command::AddToPalette(color));
        menu.separator();
        self.item(menu, Command::SwapColors);
    }

    /// For a color that goes with the one in use.
    pub(super) fn harmony_menu(&self, menu: &mut Menu, color: Color) {
        for secondary in [false, true] {
            self.item(menu, Command::UseColor { color, secondary });
        }
        menu.separator();
        self.item(menu, Command::CopyHex(color));
        self.item(menu, Command::AddToPalette(color));
    }

    pub(super) fn swatch_menu(
        &self,
        menu: &mut Menu,
        index: usize,
        color: Color,
    ) {
        for secondary in [false, true] {
            self.item(menu, Command::UsePaletteColor { index, secondary });
        }
        menu.separator();
        self.item(menu, Command::EditPaletteColor(index));
        self.item(menu, Command::NameColor(Some(index)));
        self.item(menu, Command::CopyHex(color));
        self.item(menu, Command::PasteColors { after: Some(index) });
        menu.separator();
        self.item(menu, Command::DeletePaletteColor(index));
    }
}

fn action<A: Clone>(menu: &Menu<A>, index: usize) -> Option<A> {
    Some(menu.entries().get(index)?.action.clone())
}

fn shorten(name: &str) -> String {
    if name.chars().count() <= NAME_LENGTH {
        return name.to_owned();
    }
    let start: String = name.chars().take(NAME_LENGTH - 1).collect();
    format!("{}…", start.trim_end())
}

#[cfg(target_arch = "wasm32")]
pub(super) fn reveal(_: &Path) -> std::io::Result<()> {
    Err(std::io::ErrorKind::Unsupported.into())
}

/// What the system calls showing a file in its folder.
pub(super) const REVEAL: &str = if cfg!(target_os = "macos") {
    key!("menus.show_in_finder")
} else if cfg!(target_os = "windows") {
    key!("menus.show_in_explorer")
} else {
    key!("menus.open_containing_folder")
};

#[cfg(not(target_arch = "wasm32"))]
pub(super) fn reveal(path: &Path) -> std::io::Result<()> {
    use std::process::Command;

    #[cfg(target_os = "macos")]
    let command = {
        let mut command = Command::new("open");
        command.arg("-R").arg(path);
        command
    };
    #[cfg(target_os = "windows")]
    let command = {
        use std::os::windows::process::CommandExt as _;
        let mut command = Command::new("explorer");
        // Explorer wants quotes around the path only.
        command.raw_arg(format!("/select,\"{}\"", path.display()));
        command
    };
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    let command = {
        let mut command = Command::new("xdg-open");
        command.arg(path.parent().unwrap_or(path));
        command
    };

    super::open_with::start(command)
}
