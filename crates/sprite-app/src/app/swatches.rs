//! The Palette section: the colors of the sprite, to draw with and to change.

use std::collections::BTreeSet;

use eframe::egui::{self, Sense, Vec2, WidgetInfo, accesskit::Role};
use egui_phosphor::regular as icon;
use sprite_core::{Color, Rearranged, TRANSPARENT, colors_from_text, colors_to_text};

use super::{App, Command, Ink, Section, menu::Menu, picks::{CarriedNames, Grid, Picks}, theme};
use crate::widgets::{hex_code, icon_button, labelled_swatch, toggle_button, trash_button};

const CARRIED: CarriedNames = CarriedNames {
    copying: (key!("swatches.copy_color"), key!("swatches.copy_colors")),
    moving: (key!("swatches.move_color"), key!("swatches.move_colors")),
};

/// How large the swatches are. They always fill the width.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub(super) enum SwatchSize {
    Small,
    #[default]
    Medium,
    Large,
}

impl SwatchSize {
    const ALL: [Self; 3] = [Self::Small, Self::Medium, Self::Large];

    /// How many go next to each other, and the room between them.
    fn columns(self, width: f32) -> (usize, f32) {
        let (each, fewest, gap) = match self {
            Self::Small => (17.0, 14, 2.0),
            Self::Medium => (32.0, 8, 4.0),
            Self::Large => (46.0, 5, 4.0),
        };
        (((width / each) as usize).max(fewest), gap)
    }
}

impl Swatches {
    /// When something else gets them without a click.
    pub(super) fn drop_keys(&mut self) {
        self.picks.has_keys = false;
    }
}

impl App {
    pub(super) fn palette_section(&mut self, ui: &mut egui::Ui) {
        let ink = *self.edited_ink();
        let indexed = self.project.doc.sprite().is_indexed();
        let palette = self.project.doc.sprite().palette().to_vec();
        ui.scope(|ui| {
            // Swatches fill the width; there are more to a row if there is room.
            let width = ui.available_width();
            let (columns, gap) = self.swatch_size.columns(width);
            ui.spacing_mut().item_spacing = Vec2::splat(gap);
            let size = (width - (columns - 1) as f32 * gap) / columns as f32;
            // Rows are as tall as the swatches, not as a button.
            ui.spacing_mut().interact_size.y = size;
            self.palette_grid(ui, &palette, (columns, gap), size);
        });
        if indexed && ink.color[3] != 0 && !palette.contains(&ink.color) {
            ui.colored_label(theme::colors().muted, t!("swatches.draws_in_the_closest_palette_color"));
        }
        self.frames_of_palette(ui);
        // At hand for those who move colors without the artwork.
        if !self.keeps_artwork && self.can_run(Command::RemapArtwork) {
            let hint = t!("swatches.the_artwork_gets_the_colors_it_had");
            if ui.button(t!("swatches.remap_artwork")).on_hover_text(hint).clicked() {
                self.command = Some(Command::RemapArtwork);
            }
        }
    }

    pub(super) fn palette_buttons(&mut self, ui: &mut egui::Ui) {
        let ink = *self.edited_ink();
        let there = self.project.doc.sprite().palette().contains(&ink.color);
        let hint = if there { t!("swatches.it_is_there_already_to_get_more") } else { "" };
        let can = self.can_run(Command::AddToPalette(ink.color));
        if icon_button(ui, icon::PLUS, t!("swatches.add_color_to_palette"), hint, can).clicked() {
            self.edited_ink().index = self.add_to_palette(ink.color);
        }
        let label = t!("swatches.edit_palette_colors_the_picker_changes_the");
        let on = self.editing_palette;
        if toggle_button(ui, icon::PENCIL_SIMPLE, label, "", on, true).clicked() {
            self.editing_palette = !on;
        }
        let menu = icon_button(ui, icon::SWATCHES, t!("swatches.presets_files_and_sorting"), "", true);
        self.button_menu(&menu, Self::palette_menu);
        let several = self.swatches.picks.selected.len() > 1;
        let label = if several { t!("swatches.delete_selected_colors") } else { t!("swatches.delete_palette_color") };
        if trash_button(ui, label, self.can_run(Command::DeleteColors)) {
            self.delete_colors();
        }
    }

    /// Puts it at the end, selected and in view.
    pub(super) fn add_to_palette(&mut self, color: Color) -> Option<usize> {
        let place = self.project.doc.add_palette_color(color)?;
        self.only_select(place);
        self.swatches.shown = Some(place);
        Some(place)
    }

    /// As a click does. The keys are for it then.
    fn only_select(&mut self, place: usize) {
        self.select_swatches([place]);
        self.swatches.picks.anchor = Some(place);
        self.swatches.picks.has_keys = true;
        self.swatches.clicked = true;
    }

    pub(super) fn remove_palette_color(&mut self, index: usize) {
        let moved = self.project.doc.remove_palette_colors(&[index]);
        self.follow_colors(&moved);
    }

    /// Draws with a palette entry from now on.
    pub(super) fn use_palette_color(&mut self, index: usize, secondary: bool) {
        let sprite = self.project.doc.sprite();
        let Some(color) = sprite.palette().get(index).copied() else {
            return;
        };
        let transparent = sprite.is_transparent_index(index);
        self.editing_secondary = secondary;
        *self.edited_ink() = Ink {
            color: if transparent { TRANSPARENT } else { color },
            index: Some(index),
        };
    }

    fn palette_grid(
        &mut self,
        ui: &mut egui::Ui,
        palette: &[Color],
        (columns, gap): (usize, f32),
        size: f32,
    ) {
        let current = *self.edited_ink();
        // One of several equal colours can be meant, but does not have to be.
        let index = current.index.filter(|i| palette.get(*i) == Some(&current.color));
        let grid = Grid { corner: ui.cursor().min, columns, size, gap, count: palette.len() };
        self.swatches.picks.begin(ui, &grid);
        let mut clicked = None;
        for (row, colors) in palette.chunks(columns).enumerate() {
            ui.horizontal(|ui| {
                for (column, color) in colors.iter().enumerate() {
                    let position = row * columns + column;
                    let selected = index.map_or(*color == current.color, |i| i == position);
                    let transparent = self.project.doc.sprite().is_transparent_index(position);
                    let color = if transparent { TRANSPARENT } else { *color };
                    let label = match self.project.doc.sprite().color_names().get(position) {
                        Some(name) => format!("{name}, {}", hex_code(color)),
                        None => hex_code(color),
                    };
                    let response = labelled_swatch(ui, color, size, selected, Sense::click_and_drag(), &label);
                    let chosen = self.swatches.picks.selected.contains(&position);
                    response.widget_info(|| WidgetInfo::selected(Role::Button, true, selected || chosen, &label));
                    if response.clicked() {
                        clicked = Some(position);
                    }
                    if self.swatches.shown == Some(position) {
                        response.scroll_to_me(None);
                        self.swatches.shown = None;
                    }
                    self.swatches.picks.follow_drag(ui, &response, position, selected);
                    if self.right_click_menus {
                        self.context_menu(&response, |app, menu| {
                            if chosen && app.swatches.picks.selected.len() > 1 {
                                app.swatches_menu(menu);
                            } else {
                                app.swatch_menu(menu, position, color);
                            }
                        });
                    } else if response.secondary_clicked() {
                        self.use_palette_color(position, true);
                    }
                }
            });
        }
        if let Some(position) = clicked {
            let ring = index.or_else(|| palette.iter().position(|color| *color == current.color));
            self.click_swatch(position, ring, ui.input(|i| i.modifiers));
        }
        self.swatches.picks.follow_free_space(ui, &grid, "next to the colors");
        if let Some(position) = self.swatches.picks.follow_sweep(ui, &grid) {
            self.click_swatch(position, None, egui::Modifiers::NONE);
        }
        let room = self.project.doc.can_add_palette_color();
        if let Some((before, copy)) = self.swatches.picks.follow_carried(ui, &grid, &CARRIED, room) {
            self.place_colors(before, copy);
        }
        let sizes = self.project.doc.palette_sizes();
        if let Some(count) = self.swatches.picks.follow_handle(ui, &grid, sizes) {
            self.resize_palette(count);
        }
    }

    // Selecting several.

    /// The selected palette entries, in order.
    pub fn selected_colors(&self) -> Vec<usize> {
        self.swatches.picks.selected.iter().copied().collect()
    }

    pub(super) fn select_swatches(&mut self, places: impl IntoIterator<Item = usize>) {
        let palette = self.project.doc.sprite().palette();
        self.swatches.picks.selected = places.into_iter().filter(|place| *place < palette.len()).collect();
        self.swatches.known = palette.to_vec();
        self.swatches.clicked = false;
    }

    pub(super) fn deselect_swatches(&mut self) {
        self.select_swatches([]);
        self.swatches.picks.deselect();
    }

    /// Without other keys, a click is for the color to draw with, and selects only
    /// that. `ring` is the one it was before.
    fn click_swatch(&mut self, place: usize, ring: Option<usize>, modifiers: egui::Modifiers) {
        self.swatches.clicked = false;
        if self.swatches.picks.click(place, ring, modifiers) {
            self.use_palette_color(place, false);
            self.only_select(place);
        }
    }

    /// Puts what is selected before the color at a place.
    pub(super) fn place_colors(&mut self, before: usize, copy: bool) {
        if copy {
            let sprite = self.project.doc.sprite();
            let places = self.selected_colors().into_iter().filter(|place| !sprite.is_transparent_index(*place));
            let colors: Vec<Color> = places.map(|place| sprite.palette()[place]).collect();
            return self.insert_colors(&colors, before);
        }
        let which = self.selected_colors();
        let moved = self.project.doc.move_palette_colors(&which, before, self.keeps_artwork);
        self.follow_colors(&moved);
        self.swatches.picks.anchor = None;
        self.select_swatches(which.iter().filter_map(|place| moved.places[*place]));
    }

    /// Selects them, too.
    fn insert_colors(&mut self, colors: &[Color], before: usize) {
        let moved = self.project.doc.insert_palette_colors(colors, before, self.keeps_artwork);
        self.follow_colors(&moved);
        self.swatches.picks.anchor = None;
        let (added, wanted) = (moved.added.len(), colors.len());
        self.select_swatches(moved.added);
        self.swatches.picks.has_keys = true;
        if added < wanted && !self.project.doc.can_add_palette_color() {
            self.message(t!("swatches.there_was_only_room_for_added_of", added = added, wanted = wanted));
        }
    }

    // The clipboard has them as text, for other sprites and programs alike.

    pub(super) fn copy_colors(&mut self) {
        let sprite = self.project.doc.sprite();
        let color = |place: usize| match sprite.is_transparent_index(place) {
            true => TRANSPARENT,
            false => sprite.palette()[place],
        };
        let colors: Vec<Color> = self.chosen_colors().into_iter().map(color).collect();
        self.ctx.copy_text(colors_to_text(&colors));
        self.files.forget_copied();
        self.pasting = None;
    }

    pub(super) fn cut_colors(&mut self) {
        self.copy_colors();
        self.delete_colors();
    }

    /// Adds the colors on the clipboard, if that is what was asked for. Returns
    /// whether it was.
    pub(super) fn paste_colors(&mut self, text: Option<&str>) -> bool {
        let asked = matches!(self.pasting, Some((Command::PasteColors { .. }, _)));
        if !asked && !self.swatches.picks.has_keys {
            return false;
        }
        let colors = text.map(colors_from_text).unwrap_or_default();
        if !asked && self.swatches.clicked && colors.is_empty() {
            // One is only chosen to draw with, so this is for the artwork.
            return false;
        }
        let after = match self.paste_command() {
            Command::PasteColors { after } => after,
            _ if self.swatches.picks.has_keys => None,
            _ => return false,
        };
        if colors.is_empty() {
            self.message(t!("swatches.there_are_no_colors_on_the_clipboard").into());
        } else if self.can_run(Command::PasteColors { after }) {
            let after = after.or(self.swatches.picks.selected.last().copied());
            let count = self.project.doc.sprite().palette().len();
            self.insert_colors(&colors, after.map_or(count, |place| place + 1));
        }
        self.ctx.request_repaint();
        true
    }

    /// The keys are for the selected colors until something else is clicked.
    pub(super) fn follow_swatch_keys(&mut self, ctx: &egui::Context, popup_open: bool) {
        let (known, palette) = (&self.swatches.known, self.project.doc.sprite().palette());
        if known != palette {
            // Only one is different while it is being edited. Otherwise other colors
            // may be at the selected places now, as after undoing something.
            if known.len() != palette.len() || std::iter::zip(known, palette).filter(|(a, b)| a != b).count() > 1 {
                self.swatches.picks.selected.clear();
                self.swatches.picks.anchor = None;
            }
            self.swatches.known = palette.to_vec();
        }
        self.swatches.picks.follow_keys(ctx, popup_open || self.dialog.is_some());
        if self.swatches.clicked && !self.swatches.picks.has_keys {
            // The ring shows what is drawn with.
            self.select_swatches([]);
        }
    }

    /// Whether a command would do anything for the selected colors, if it is for
    /// them.
    pub(super) fn can_run_on_swatches(&self, command: Command) -> Option<bool> {
        if !self.swatches.picks.has_keys {
            return None;
        }
        if self.swatches.clicked && matches!(command, Command::Paste | Command::SelectAll | Command::Deselect) {
            return None;
        }
        Some(match command {
            Command::Clear => self.can_run(Command::DeleteColors),
            Command::Copy => self.can_run(Command::CopyColors),
            Command::Cut => self.can_run(Command::CutColors),
            Command::Paste => self.can_run(Command::PasteColors { after: None }),
            Command::SelectAll => true,
            Command::Deselect => !self.swatches.picks.selected.is_empty(),
            _ => return None,
        })
    }

    /// Runs a command for the selected colors if they have the keys.
    pub(super) fn run_for_swatches(&mut self, command: Command) -> bool {
        match self.can_run_on_swatches(command) {
            Some(true) => {}
            Some(false) => return true,
            None => {
                // Any other one is about the sprite, and so is what comes after it.
                // Only what is on the clipboard tells what pasting is about.
                self.swatches.picks.has_keys &= matches!(command, Command::Undo | Command::Redo | Command::Paste);
                return false;
            }
        }
        match command {
            Command::Clear => self.delete_colors(),
            Command::Copy => self.copy_colors(),
            Command::Cut => self.cut_colors(),
            Command::Paste => self.request_paste_for(Command::PasteColors { after: None }),
            Command::SelectAll => self.select_swatches(0..self.project.doc.sprite().palette().len()),
            // The keys stay with the colors, as this is often done before selecting others.
            _ => self.select_swatches([]),
        }
        self.ctx.request_repaint();
        true
    }

    /// What is selected, or else the color to draw with.
    pub(super) fn chosen_colors(&self) -> Vec<usize> {
        if self.swatches.picks.selected.is_empty() {
            let ink = if self.editing_secondary { self.secondary } else { self.primary };
            // Once some were deleted, more of that takes selecting them.
            return ink.index.filter(|_| !self.swatches.picks.has_keys).into_iter().collect();
        }
        self.selected_colors()
    }

    pub(super) fn delete_colors(&mut self) {
        let moved = self.project.doc.remove_palette_colors(&self.chosen_colors());
        self.follow_colors(&moved);
        self.swatches.picks.anchor = None;
        self.select_swatches([]);
    }

    pub(super) fn make_gradient(&mut self, by_hue: bool) {
        let selected = self.selected_colors();
        self.project.doc.make_gradient(&selected, by_hue);
        self.select_swatches(selected);
    }

    pub(super) fn resize_palette(&mut self, count: usize) {
        let moved = self.project.doc.resize_palette(count);
        self.follow_colors(&moved);
        self.deselect_swatches();
    }

    /// Has the drawing colors refer to the same entries as before. If one is gone,
    /// the next one takes its place, or the last one.
    fn follow_colors(&mut self, moved: &Rearranged) {
        let sprite = self.project.doc.sprite();
        for ink in [&mut self.primary, &mut self.secondary] {
            let Some((index, place)) = ink.index.and_then(|index| Some((index, *moved.places.get(index)?))) else {
                ink.index = None;
                continue;
            };
            ink.index = place;
            // It may have become another color since it was chosen.
            if place.is_none() && self.swatches.known.get(index) == Some(&ink.color) {
                let (before, after) = moved.places.split_at(index);
                let next = after.iter().flatten().next().or(before.iter().flatten().next_back()).copied();
                if let Some((next, color)) = next.and_then(|next| Some((next, *sprite.palette().get(next)?))) {
                    let color = if sprite.is_transparent_index(next) { TRANSPARENT } else { color };
                    *ink = Ink { color, index: Some(next) };
                }
            }
        }
    }

    /// Selects the colors that the artwork has, or all others.
    pub(super) fn select_used_colors(&mut self, used: bool) {
        let doc = &self.project.doc;
        let found: BTreeSet<usize> = doc.used_palette_colors().into_iter().collect();
        let count = doc.sprite().palette().len();
        self.select_swatches((0..count).filter(|place| found.contains(place) == used));
        self.swatches.picks.anchor = None;
        self.swatches.picks.has_keys = true;
        self.tile_picks.picks.has_keys = false;
        self.layout.set_open(Section::Palette, true);
        if self.swatches.picks.selected.is_empty() {
            let text = if used { t!("swatches.the_sprite_uses_none_of_the_colors") } else { t!("swatches.the_sprite_uses_all_of_the_colors") };
            self.message(text.to_owned());
        }
    }

    /// Choosing colors by what they are, and what can be done with them.
    pub(super) fn selected_colors_menu(&self) -> Menu {
        let mut menu = Menu::default();
        self.item(&mut menu, Command::SelectColors { used: true });
        self.item(&mut menu, Command::SelectColors { used: false });
        menu.separator();
        self.swatches_menu(&mut menu);
        menu
    }

    pub(super) fn swatch_size_menu(&self) -> Menu {
        let mut menu = Menu::default();
        for size in SwatchSize::ALL {
            self.check_item(&mut menu, self.swatch_size == size, Command::SwatchSize(size));
        }
        menu
    }

    /// For the selected colors.
    fn swatches_menu(&self, menu: &mut Menu) {
        let count = self.swatches.picks.selected.len();
        self.item(menu, Command::CutColors);
        self.item(menu, Command::CopyColors);
        self.item(menu, Command::PasteColors { after: None });
        menu.separator();
        for by_hue in [false, true] {
            self.item(menu, Command::ColorGradient { by_hue });
        }
        self.item(menu, Command::NameColor(None));
        menu.separator();
        let label = if count > 1 { t!("swatches.delete_count_colors", count = count) } else { t!("swatches.delete_color").to_owned() };
        self.item_as(menu, &label, Command::DeleteColors);
    }
}

/// Which colors are selected, to do something with all of them.
#[derive(Default)]
pub(super) struct Swatches {
    picks: Picks,
    /// The palette that they were selected in.
    known: Vec<Color>,
    /// Whether the only one was clicked to draw with, not to select several.
    clicked: bool,
    /// One to scroll to.
    shown: Option<usize>,
}
