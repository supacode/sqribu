//! What the canvas shows besides the sprite.

use egui_phosphor::regular as icon;
use serde::{Deserialize, Serialize};

use super::{App, Command, menu::Menu};

/// The settings, in a form that is kept between runs.
#[derive(Clone, Copy, Default, Serialize, Deserialize)]
#[serde(default)]
pub(super) struct Display {
    /// Whether slices show with every tool, instead of only with their own.
    pub(super) slices: bool,
}

impl App {
    pub(super) fn show_menu_items(&self, menu: &mut Menu) {
        let mut show = Menu::default();
        self.check_item(&mut show, self.display.slices, Command::ToggleSlices);
        menu.submenu(icon::EYE, "Show on Canvas", show);
    }
}
