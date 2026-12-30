//! Handing a file over to the browser, which can't start other programs.

use std::path::Path;

use egui_phosphor::regular as icon;

use super::{App, Command, images, menu::{Entry, Menu}};
use crate::web;

/// What the menu is called, and what is in it.
pub(super) const TITLE: &str = key!("open_with_web.get_a_copy");
pub(super) const DEFAULT: &str = key!("open_with_web.show_in_new_browser_tab");
pub(super) const OTHER: &str = key!("open_with_web.download");

/// Where to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum With {
    /// A tab of its own.
    Default,
    /// The folder for downloads.
    Other,
}

/// There are none.
#[derive(Default)]
pub(super) struct OtherApps;

impl OtherApps {
    pub(super) fn forget(&mut self) {}
}

impl App {
    /// What to do with a file. What is chosen becomes an action.
    pub(super) fn open_with_menu<A: Clone>(&self, file: Option<&Path>, action: impl Fn(With) -> A) -> Menu<A> {
        let mut menu = Menu::default();
        let enabled = file.is_some_and(images::is_sprite_or_palette);
        let shows = enabled && file.is_some_and(web::can_show);
        menu.add(Entry::new(icon::ARROW_SQUARE_OUT, t!(DEFAULT), shows, action(With::Default)));
        menu.add(Entry::new(icon::DOWNLOAD_SIMPLE, t!(OTHER), enabled, action(With::Other)));
        menu
    }

    /// The same for the file of the showing sprite.
    pub(super) fn open_with_commands(&self) -> Menu {
        self.open_with_menu(self.project.path.as_deref(), Command::OpenWith)
    }

    pub(super) fn can_open_with(&self, with: With) -> bool {
        self.project.path.as_deref().is_some_and(|path| images::is_sprite_or_palette(path) && (with == With::Other || web::can_show(path)))
    }

    /// Hands over a file as it was last saved.
    pub(super) fn open_with(&mut self, file: &Path, with: With) {
        if let Err(e) = web::hand(file, with == With::Default) {
            self.fail(key!("could_not.open"), file, &e.to_string());
        }
    }
}
