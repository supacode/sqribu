//! Palettes that only some frames have.

use eframe::egui::Ui;
use egui_phosphor::regular as icon;

use super::{App, Command, menu::Menu, theme};

impl App {
    /// Only for animations.
    pub(super) fn frame_palettes_item(&self, menu: &mut Menu) {
        if self.project.doc.sprite().frames().len() == 1 {
            return;
        }
        let several = self.selected_frames().len() > 1;
        let or = |plural: &'static str, one: Command| if several { plural } else { one.label() };
        let mut inner = Menu::default();
        let own = or(t!("frame_palettes.own_palette_for_these_frames"), Command::SeparatePalette);
        self.item_as(&mut inner, own, Command::SeparatePalette);
        self.item(&mut inner, Command::JoinPalette);
        menu.submenu(icon::FILM_STRIP, t!("frame_palettes.palettes_of_frames"), inner);
    }

    /// Says which frames the palette is for, if there are others.
    pub(super) fn frames_of_palette(&self, ui: &mut Ui) {
        let (sprite, active) = (self.project.doc.sprite(), self.project.doc.active_frame());
        if !sprite.has_several_palettes() {
            return;
        }
        let shares = |frame: &usize| sprite.share_palette(*frame, active);
        let first = (0..active).rev().take_while(shares).last().unwrap_or(active);
        let last = (active..sprite.frames().len()).take_while(shares).last().unwrap_or(active);
        let number = |frame| self.frame_number(frame);
        let text = match last - first {
            0 => t!("frame_palettes.palette_of_frame_number", number = number(first)),
            _ => t!("frame_palettes.palette_of_frames_first_to_last", first = number(first), last = number(last)),
        };
        ui.colored_label(theme::colors().muted, text);
    }

    pub(super) fn change_frame_palettes(&mut self, command: Command) {
        let frames = self.selected_frames();
        if command == Command::SeparatePalette {
            self.project.doc.separate_palette(&frames);
        } else {
            self.project.doc.join_palette(&frames);
            self.palette_moved();
        }
    }
}
