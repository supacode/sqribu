//! Going back to what everything was like at first, for the parts that are chosen.

use eframe::egui::{Button, Ui};
use sqb_core::{Brush, Combine};

use super::Options;
use crate::{
    app::{App, Command, dialog_buttons, inks::InkSettings, recent::Recent},
    theme,
    widgets::check_box,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Part {
    Settings,
    Tools,
    Shortcuts,
    Layout,
    Recent,
    Brushes,
    Palettes,
    Extensions,
}

impl Part {
    const ALL: [(Self, &'static str, &'static str); 8] = [
        (Self::Settings, key!("settings.reset.all_settings"), key!("settings.reset.all_settings.hint")),
        (Self::Tools, key!("settings.reset.tools"), key!("settings.reset.tools.hint")),
        (Self::Shortcuts, key!("settings.reset.shortcuts"), key!("settings.reset.shortcuts.hint")),
        (Self::Layout, key!("settings.reset.layout"), key!("settings.reset.layout.hint")),
        (Self::Recent, key!("settings.reset.recent"), key!("settings.reset.recent.hint")),
        (Self::Brushes, key!("settings.reset.saved_brushes"), key!("settings.reset.saved_brushes.hint")),
        (Self::Palettes, key!("settings.reset.saved_palettes"), key!("settings.reset.saved_palettes.hint")),
        (Self::Extensions, key!("settings.reset.extensions"), key!("settings.reset.extensions.hint")),
    ];
}

pub(super) struct Resetting {
    chosen: [bool; Part::ALL.len()],
    /// Whether to make sure.
    pub(super) asks: bool,
    note: String,
}

impl Default for Resetting {
    fn default() -> Self {
        Self { chosen: Part::ALL.map(|(part, ..)| part == Part::Settings), asks: false, note: String::new() }
    }
}

impl App {
    pub(super) fn reset_page(&mut self, ui: &mut Ui, about: &mut Resetting) {
        if about.asks {
            let chosen: Vec<_> = Part::ALL.into_iter().zip(about.chosen).filter(|(_, on)| *on).map(|(part, _)| part).collect();
            ui.label(t!("settings.reset.confirm"));
            ui.add_space(4.0);
            for (_, name, _) in &chosen {
                ui.label(format!("•  {}", t!(*name)));
            }
            ui.add_space(8.0);
            let (reset, cancel) = dialog_buttons(ui, t!("settings.reset.reset"), false);
            if reset {
                let problems: Vec<String> = chosen.iter().flat_map(|(part, ..)| self.reset(*part)).collect();
                *about = Resetting::default();
                about.note = if problems.is_empty() { t!("settings.reset.done").to_owned() } else { problems.join("\n") };
            }
            about.asks &= !(reset || cancel);
            return;
        }
        ui.label(t!("settings.reset.choose.hint"));
        ui.add_space(4.0);
        for ((_, name, hint), on) in Part::ALL.into_iter().zip(&mut about.chosen) {
            check_box(ui, on, t!(name)).on_hover_text(t!(hint));
        }
        ui.add_space(8.0);
        if ui.add_enabled(about.chosen.contains(&true), Button::new(t!("settings.reset.reset.menu"))).clicked() {
            about.asks = true;
            about.note.clear();
        }
        if !about.note.is_empty() {
            ui.colored_label(theme::colors().muted, about.note.as_str());
        }
    }

    /// Returns what did not work.
    fn reset(&mut self, part: Part) -> Vec<String> {
        match part {
            Part::Settings => self.reset_settings(),
            Part::Tools => self.reset_tools(),
            Part::Shortcuts => self.reset_shortcuts(None),
            Part::Layout => self.change_layout(Command::ResetLayout),
            Part::Recent => self.recent.clear(),
            Part::Brushes => {
                self.brushes.saved.clear();
                self.brushes.forget_chosen();
            }
            Part::Palettes => {
                self.presets.clear();
                self.default_palette = sqb_core::palette::DEFAULT.to_vec();
                self.start_with_default_palette();
            }
            Part::Extensions => return self.remove_extensions(),
        }
        Vec::new()
    }

    fn reset_settings(&mut self) {
        self.options = Options::default();
        self.scale = Default::default();
        self.interface_font = Default::default();
        self.start_page.on = true;
        self.recent.keep(Recent::default().most());
        self.moves_without_asking = false;
        self.backups.settings = Default::default();
        self.undo_settings = Default::default();
        self.use_color_settings(Default::default());
        self.files.forget_pictures();
        self.reset_matching();
        self.display = Default::default();
        self.dimming = Default::default();
        self.grid_view = Default::default();
        self.selection_settings = Default::default();
        self.timeline_settings = Default::default();
        self.playback = Default::default();
        self.right_click_menus = true;
        self.right_button = Default::default();
        self.wheel = Default::default();
        self.value_drags = Default::default();
        self.scripts.access.trusted = Default::default();
        self.use_usual_look();
    }

    fn reset_tools(&mut self) {
        self.brushes.put_away();
        self.brush = Brush::Square;
        (self.square_angle, self.line_angle, self.brush_size) = (0, 45, 1);
        self.freehand = Default::default();
        self.corner_radius = 0;
        self.boxes = Default::default();
        self.dynamics = Default::default();
        self.stabilizer = Default::default();
        self.used_effects.clear();
        (self.move_slice_art, self.fill_polygons) = (false, true);
        self.move_target = Default::default();
        // The shades were made by the user.
        self.ink = InkSettings { saved: std::mem::take(&mut self.ink.saved), ..Default::default() };
        self.spray = Default::default();
        self.strengths = Default::default();
        self.text.settings = Default::default();
        self.combine = Combine::Replace;
        self.edge = Default::default();
        self.color_range = Default::default();
        (self.tolerance, self.connected) = (0, true);
        self.turning = Default::default();
        self.fill = Default::default();
        self.gradient = Default::default();
        self.picking = Default::default();
        self.pick_source = Default::default();
        self.tileset_mode = Default::default();
        self.shows_shelf = false;
        self.stamp_pattern = super::super::stamps::USUAL_PATTERN;
    }
}
