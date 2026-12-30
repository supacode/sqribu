//! Arrangements of the sections that the user has kept under a name.

use eframe::egui::{self, Ui};
use egui_tiles::{Container, LinearDir, Tile};
use egui_phosphor::regular as icon;
use serde::{Deserialize, Serialize};

use super::{Layout, Section};
use crate::app::{App, Command, Dialog, dialog_buttons, enter_pressed, menu::{Entry, Menu}, theme};

#[derive(Clone, Serialize, Deserialize)]
struct Named {
    name: String,
    layout: Layout,
}

#[derive(Clone, Default, Serialize, Deserialize)]
pub(in crate::app) struct Layouts {
    saved: Vec<Named>,
    /// The name of the one that was chosen or saved last.
    current: Option<String>,
}

impl Layouts {
    /// Without those that can't be used, and with what has changed since.
    pub(in crate::app) fn updated(mut self) -> Self {
        for named in &mut self.saved {
            named.layout = std::mem::take(&mut named.layout).updated();
        }
        self.saved.retain(|named| named.layout.is_complete());
        self
    }

    fn current(&self) -> Option<usize> {
        let name = self.current.as_ref()?;
        self.saved.iter().position(|named| named.name == *name)
    }
}

impl Layout {
    /// What is on the left goes to the right.
    fn mirror(&mut self) {
        for (_, tile) in self.tree.tiles.iter_mut() {
            if let Tile::Container(Container::Linear(linear)) = tile
                && linear.dir == LinearDir::Horizontal
            {
                linear.children.reverse();
            }
        }
    }
}

impl App {
    pub(in crate::app) fn layout_menu(&self) -> Menu {
        let mut menu = Menu::default();
        let current = self.layouts.current();
        for (place, named) in self.layouts.saved.iter().enumerate() {
            let checked = Some(current == Some(place));
            menu.add(Entry { checked, ..Entry::new(icon::LAYOUT, &named.name, true, Command::UseLayout(place)) });
        }
        menu.separator();
        self.item(&mut menu, Command::SaveLayout);
        self.item(&mut menu, Command::DeleteLayout);
        menu.separator();
        self.item(&mut menu, Command::MirrorLayout);
        self.item(&mut menu, Command::ResetLayout);
        menu
    }

    pub(in crate::app) fn has_named_layout(&self) -> bool {
        self.layouts.current().is_some()
    }

    pub(in crate::app) fn change_layout(&mut self, command: Command) {
        match command {
            Command::UseLayout(place) => {
                if let Some(named) = self.layouts.saved.get(place) {
                    self.layout = named.layout.clone();
                    self.layouts.current = Some(named.name.clone());
                    self.covered = None;
                }
            }
            Command::MirrorLayout => self.layout.mirror(),
            Command::ResetLayout => {
                self.layout = Layout::default();
                self.layouts.current = None;
                // It is hidden there, as there may be nothing to show.
                self.layout.set_open(Section::Files, self.files.folder().is_some());
            }
            Command::SaveLayout => {
                let name = self.layouts.current.clone().unwrap_or_default();
                self.dialog = Some(Dialog::SaveLayout(name));
            }
            Command::DeleteLayout if self.has_named_layout() => self.dialog = Some(Dialog::DeleteLayout),
            _ => {}
        }
    }

    pub(in crate::app) fn save_layout_dialog(&mut self, ui: &mut Ui, name: &mut String) -> bool {
        let enter = enter_pressed(ui.ctx());
        ui.heading(t!("layout.named.save_layout"));
        ui.add_space(8.0);
        let label = ui.colored_label(theme::colors().muted, t!("layout.named.name")).id;
        let field = egui::TextEdit::singleline(name).char_limit(60).desired_width(f32::INFINITY);
        ui.add(field).labelled_by(label);
        let trimmed = name.trim();
        let existing = self.layouts.saved.iter().position(|named| named.name == trimmed);
        if existing.is_some() {
            ui.add_space(4.0);
            ui.colored_label(theme::colors().muted, t!("layout.named.replaces_your_layout_with_that_name"));
        }
        ui.add_space(12.0);
        let (save, cancel) = dialog_buttons(ui, t!("layout.named.save"), enter);
        let save = save && !trimmed.is_empty();
        if save {
            let named = Named { name: trimmed.to_owned(), layout: self.layout.clone() };
            self.layouts.current = Some(named.name.clone());
            match existing {
                Some(place) => self.layouts.saved[place] = named,
                None => self.layouts.saved.push(named),
            }
        }
        save || cancel
    }

    pub(in crate::app) fn delete_layout_dialog(&mut self, ui: &mut Ui) -> bool {
        let Some(place) = self.layouts.current() else {
            return true;
        };
        let enter = enter_pressed(ui.ctx());
        ui.heading(t!("layout.named.delete_layout"));
        ui.add_space(8.0);
        ui.label(t!("layout.named.name_will_be_gone_the_sections_stay", name = self.layouts.saved[place].name));
        ui.add_space(12.0);
        let (delete, cancel) = dialog_buttons(ui, t!("layout.named.delete"), enter);
        if delete {
            self.layouts.saved.remove(place);
            self.layouts.current = None;
        }
        delete || cancel
    }
}
