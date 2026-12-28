//! Context menus. Right-clicking something selects it, so that most entries are
//! the same commands that the menu bar has.

use std::path::Path;

use eframe::egui::{Popup, Pos2, Response, Ui};
use sprite_core::{Color, Tile, Transform};

use super::{App, Command, Tool, menu_style};

/// Longer names are cut off in menus.
const NAME_LENGTH: usize = 24;

type Chosen = Option<Command>;

impl App {
    /// Shows a menu when something is right-clicked.
    pub(super) fn context_menu(
        &mut self,
        response: &Response,
        menu: impl FnOnce(&Self, &mut Ui, &mut Chosen),
    ) {
        self.show_menu(Popup::context_menu(response), menu);
    }

    fn show_menu(&mut self, popup: Popup<'_>, menu: impl FnOnce(&Self, &mut Ui, &mut Chosen)) {
        let mut chosen = None;
        popup.show(|ui| {
            menu_style(ui);
            menu(self, ui, &mut chosen);
        });
        self.command = chosen.or(self.command);
    }

    // The canvas.

    /// Whether a right-click there is for the menu, not for the tool.
    pub(super) fn opens_menu(&self, pos: Pos2) -> bool {
        // Slices and selections have no use for a second color, nor does what is
        // around the sprite.
        let colorless = self.tool == Tool::Slice || self.tool.selects();
        self.right_click_menus || colorless || !self.sprite_rect().contains(pos)
    }

    pub(super) fn canvas_context_menu(&mut self, response: &Response, tool_wanted: bool) {
        let mut popup = Popup::context_menu(response);
        if response.secondary_clicked() {
            let pos = response.interact_pointer_pos();
            match pos.filter(|pos| !tool_wanted && self.opens_menu(*pos)) {
                Some(pos) => {
                    // The menu is about the frame that was clicked.
                    self.project.playback = None;
                    self.menu_at = self.project.canvas.pixel_at(pos, self.canvas_rect);
                    if self.tool == Tool::Slice {
                        self.select_slice_at(pos);
                    }
                }
                None => popup = popup.open_memory(None),
            }
        }
        self.show_menu(popup, |app, ui, chosen| {
            if app.tool == Tool::Slice && app.selected_slice().is_some() {
                app.slice_menu(ui, chosen);
            } else {
                app.canvas_menu(ui, chosen);
            }
        });
    }

    fn canvas_menu(&self, ui: &mut Ui, chosen: &mut Chosen) {
        let doc = &self.project.doc;
        let sprite = doc.sprite();
        let (layer, frame) = (doc.active_layer(), doc.active_frame());
        let at = self.menu_at;
        let top = ui.cursor().top();
        if sprite.contains(at.0, at.1) {
            let pick = |secondary| Command::Pick { at, secondary };
            if doc.places_tiles() {
                let tile = sprite.tile_at(layer, frame, at.0, at.1);
                if tile.is_some_and(|tile| tile != Tile::EMPTY) {
                    self.item_as(ui, chosen, "Pick Tile", pick(false));
                }
            } else if sprite.color_at(frame, at.0, at.1).is_some_and(|c| c[3] != 0) {
                self.item(ui, chosen, pick(false));
                self.item(ui, chosen, pick(true));
            }
            if let Some(found) = sprite.layer_at(frame, at.0, at.1).filter(|i| *i != layer) {
                let label = format!("Go to “{}”", shorten(&sprite.layers()[found].name));
                self.item_as(ui, chosen, &label, Command::SelectLayer(found));
            }
            // Says why drawing does not work, and helps with it.
            let active = &sprite.layers()[layer];
            if !active.visible {
                self.item_as(ui, chosen, "Show Layer", Command::ToggleLayerVisible);
            }
            if active.locked {
                self.item_as(ui, chosen, "Unlock Layer", Command::ToggleLayerLocked);
            }
        }
        if ui.cursor().top() > top {
            ui.separator();
        }
        self.item(ui, chosen, Command::Undo);
        self.item(ui, chosen, Command::Redo);
        ui.separator();
        for command in [Command::Cut, Command::Copy, Command::Paste, Command::Clear] {
            self.item(ui, chosen, command);
        }
        if doc.selection().is_some() {
            self.item(ui, chosen, Command::Deselect);
            ui.separator();
            for transform in [Transform::FlipX, Transform::FlipY, Transform::Clockwise] {
                self.item(ui, chosen, Command::Transform(transform));
            }
        }
        ui.separator();
        self.zoom_items(ui, chosen);
        ui.separator();
        self.item(ui, chosen, Command::ExportFrame);
        ui.separator();
        let label = if self.right_click_menus {
            "Paint with Right-Click Instead"
        } else {
            "Open Menus with Right-Click"
        };
        self.item_as(ui, chosen, label, Command::ToggleRightClickMenus);
    }

    pub(super) fn zoom_items(&self, ui: &mut Ui, chosen: &mut Chosen) {
        for command in [Command::ZoomIn, Command::ZoomOut, Command::Fit] {
            self.item(ui, chosen, command);
        }
    }

    // Layers.

    pub(super) fn layer_menu(&self, ui: &mut Ui, chosen: &mut Chosen) {
        let doc = &self.project.doc;
        let layer = &doc.sprite().layers()[doc.active_layer()];
        self.new_layer_items(ui, chosen);
        ui.separator();
        self.item(ui, chosen, Command::RenameLayer);
        self.item(ui, chosen, Command::DuplicateLayer);
        let label = if layer.visible { "Hide Layer" } else { "Show Layer" };
        self.item_as(ui, chosen, label, Command::ToggleLayerVisible);
        let label = if layer.locked { "Unlock Layer" } else { "Lock Layer" };
        self.item_as(ui, chosen, label, Command::ToggleLayerLocked);
        ui.separator();
        self.item(ui, chosen, Command::Group);
        if layer.is_group() {
            self.item(ui, chosen, Command::Ungroup);
            let label = if layer.collapsed { "Expand Group" } else { "Collapse Group" };
            self.item_as(ui, chosen, label, Command::ToggleGroupCollapsed);
        }
        ui.separator();
        if !layer.is_group() {
            self.item(ui, chosen, Command::Clear);
        }
        self.item(ui, chosen, Command::DeleteLayer);
    }

    /// For the space below the layers.
    pub(super) fn new_layer_items(&self, ui: &mut Ui, chosen: &mut Chosen) {
        self.item(ui, chosen, Command::NewLayer);
        self.item(ui, chosen, Command::NewTilemap);
    }

    // The timeline.

    pub(super) fn frame_menu(&self, ui: &mut Ui, chosen: &mut Chosen) {
        let doc = &self.project.doc;
        self.new_frame_items(ui, chosen);
        ui.separator();
        self.play_item(ui, chosen);
        let duration = doc.sprite().frames()[doc.active_frame()].duration_ms;
        let label = format!("Use {duration} ms for All Frames");
        self.item_as(ui, chosen, &label, Command::UseDurationForAll);
        self.item(ui, chosen, Command::ExportFrame);
        ui.separator();
        self.item(ui, chosen, Command::DeleteFrame);
    }

    /// For the space next to the frames, too.
    pub(super) fn new_frame_items(&self, ui: &mut Ui, chosen: &mut Chosen) {
        self.item(ui, chosen, Command::NewFrame);
        self.item(ui, chosen, Command::NewEmptyFrame);
        self.item(ui, chosen, Command::NewTag);
    }

    fn play_item(&self, ui: &mut Ui, chosen: &mut Chosen) {
        let label = if self.is_playing() { "Pause" } else { "Play" };
        self.item_as(ui, chosen, label, Command::Play);
    }

    pub(super) fn tag_menu(&self, ui: &mut Ui, chosen: &mut Chosen, index: usize) {
        let Some(tag) = self.project.doc.sprite().tags().get(index) else {
            return;
        };
        self.item(ui, chosen, Command::EditTag(index));
        ui.separator();
        self.item_as(ui, chosen, "Go to First Frame", Command::GoToFrame(tag.from));
        self.item_as(ui, chosen, "Go to Last Frame", Command::GoToFrame(tag.to));
        ui.separator();
        self.item(ui, chosen, Command::DeleteTag(index));
    }

    pub(super) fn preview_menu(&self, ui: &mut Ui, chosen: &mut Chosen) {
        self.play_item(ui, chosen);
        ui.separator();
        self.item(ui, chosen, Command::ExportFrame);
        self.item(ui, chosen, Command::ExportSheet);
    }

    // Slices and tiles.

    pub(super) fn slice_menu(&self, ui: &mut Ui, chosen: &mut Chosen) {
        let key = self.slice_key();
        self.item(ui, chosen, Command::RenameSlice);
        self.item(ui, chosen, Command::DuplicateSlice);
        ui.separator();
        let nine = key.is_some_and(|key| key.center.is_some());
        let label = if nine { "Remove 9-Slice" } else { "Add 9-Slice" };
        self.item_as(ui, chosen, label, Command::ToggleNineSlice);
        let pivot = key.is_some_and(|key| key.pivot.is_some());
        let label = if pivot { "Remove Pivot" } else { "Add Pivot" };
        self.item_as(ui, chosen, label, Command::TogglePivot);
        if self.project.doc.sprite().frames().len() > 1 {
            self.item(ui, chosen, Command::ChangeSliceFromHere);
        }
        ui.separator();
        self.item(ui, chosen, Command::ExportSlice);
        ui.separator();
        self.item(ui, chosen, Command::DeleteSlice);
    }

    pub(super) fn tile_menu(&self, ui: &mut Ui, chosen: &mut Chosen) {
        self.item(ui, chosen, Command::FlipTileX);
        self.item(ui, chosen, Command::FlipTileY);
        self.item(ui, chosen, Command::SwapTileAxes);
        ui.separator();
        self.item(ui, chosen, Command::DeleteTile);
    }

    // Colors.

    /// For one of the two drawing colors.
    pub(super) fn color_menu(&self, ui: &mut Ui, chosen: &mut Chosen, color: Color) {
        self.item(ui, chosen, Command::CopyHex(color));
        self.item(ui, chosen, Command::AddToPalette(color));
        ui.separator();
        self.item(ui, chosen, Command::SwapColors);
    }

    pub(super) fn swatch_menu(
        &self,
        ui: &mut Ui,
        chosen: &mut Chosen,
        index: usize,
        color: Color,
    ) {
        for secondary in [false, true] {
            self.item(ui, chosen, Command::UsePaletteColor { index, secondary });
        }
        ui.separator();
        self.item(ui, chosen, Command::EditPaletteColor(index));
        self.item(ui, chosen, Command::CopyHex(color));
        ui.separator();
        self.item(ui, chosen, Command::DeletePaletteColor(index));
    }
}

fn shorten(name: &str) -> String {
    if name.chars().count() <= NAME_LENGTH {
        return name.to_owned();
    }
    let start: String = name.chars().take(NAME_LENGTH - 1).collect();
    format!("{}…", start.trim_end())
}

/// What the system calls showing a file in its folder.
pub(super) const REVEAL: &str = if cfg!(target_os = "macos") {
    "Show in Finder"
} else if cfg!(target_os = "windows") {
    "Show in Explorer"
} else {
    "Open Containing Folder"
};

pub(super) fn reveal(path: &Path) -> std::io::Result<()> {
    use std::process::Command;

    #[cfg(target_os = "macos")]
    let mut command = {
        let mut command = Command::new("open");
        command.arg("-R").arg(path);
        command
    };
    #[cfg(target_os = "windows")]
    let mut command = {
        use std::os::windows::process::CommandExt as _;
        let mut command = Command::new("explorer");
        // Explorer wants quotes around the path only.
        command.raw_arg(format!("/select,\"{}\"", path.display()));
        command
    };
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    let mut command = {
        let mut command = Command::new("xdg-open");
        command.arg(path.parent().unwrap_or(path));
        command
    };

    let mut child = command.spawn()?;
    // Someone has to wait for it to end, but not the interface.
    std::thread::spawn(move || child.wait());
    Ok(())
}
