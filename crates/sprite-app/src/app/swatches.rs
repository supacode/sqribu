//! The Palette section: the colors of the sprite, to draw with and to change.

use std::{collections::BTreeSet, ops::RangeInclusive};

use eframe::egui::{self, Id, PointerButton, Pos2, Rect, Sense, Vec2, WidgetInfo, accesskit::Role, pos2, vec2};
use egui_phosphor::regular as icon;
use sprite_core::{Color, Rearranged, TRANSPARENT};

use super::{App, Command, Ink, Section, menu::Menu, theme};
use crate::widgets::{hex_code, icon_button, swatch, toggle_button, trash_button};

/// Between the swatches.
const GAP: f32 = 4.0;

impl App {
    pub(super) fn palette_section(&mut self, ui: &mut egui::Ui) {
        let ink = *self.edited_ink();
        let indexed = self.project.doc.sprite().is_indexed();
        let palette = self.project.doc.sprite().palette().to_vec();
        ui.scope(|ui| {
            ui.spacing_mut().item_spacing = Vec2::splat(GAP);
            // Swatches fill the width; there are more to a row if there is room.
            let width = ui.available_width();
            let columns = ((width / 32.0) as usize).max(8);
            let size = (width - (columns - 1) as f32 * GAP) / columns as f32;
            // Rows are as tall as the swatches, not as a button.
            ui.spacing_mut().interact_size.y = size;
            self.palette_grid(ui, &palette, columns, size);
        });
        if indexed && ink.color[3] != 0 && !palette.contains(&ink.color) {
            ui.colored_label(theme::colors().muted, "Draws in the closest palette color.");
        }
    }

    pub(super) fn palette_buttons(&mut self, ui: &mut egui::Ui) {
        let ink = *self.edited_ink();
        let free = self.project.doc.can_add_palette_color();
        if icon_button(ui, icon::PLUS, "Add color to palette", "", free).clicked() {
            self.edited_ink().index = self.project.doc.add_palette_color(ink.color);
        }
        let label = "Edit palette colors: the picker changes the selected one";
        let on = self.editing_palette;
        if toggle_button(ui, icon::PENCIL_SIMPLE, label, "", on, true).clicked() {
            self.editing_palette = !on;
        }
        let menu = icon_button(ui, icon::SWATCHES, "Presets, files and sorting", "", true);
        self.button_menu(&menu, Self::palette_menu);
        let several = self.swatches.selected.len() > 1;
        let label = if several { "Delete selected colors" } else { "Delete palette color" };
        if trash_button(ui, label, self.can_run(Command::DeleteColors)) {
            self.delete_colors();
        }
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
        columns: usize,
        size: f32,
    ) {
        let current = *self.edited_ink();
        // One of several equal colours can be meant, but does not have to be.
        let index = current.index.filter(|i| palette.get(*i) == Some(&current.color));
        let grid = Grid { corner: ui.cursor().min, columns, size, count: palette.len() };
        // With the buttons above.
        self.swatches.area = ui.clip_rect();
        self.swatches.area.min.y -= 40.0;
        self.paint_selected(ui, &grid);
        let mut clicked = None;
        for (row, colors) in palette.chunks(columns).enumerate() {
            ui.horizontal(|ui| {
                for (column, color) in colors.iter().enumerate() {
                    let position = row * columns + column;
                    let selected = index.map_or(*color == current.color, |i| i == position);
                    let transparent = self.project.doc.sprite().is_transparent_index(position);
                    let color = if transparent { TRANSPARENT } else { *color };
                    let response = swatch(ui, color, size, selected, Sense::click_and_drag());
                    let chosen = self.swatches.selected.contains(&position);
                    let label = hex_code(color);
                    response.widget_info(|| WidgetInfo::selected(Role::Button, true, selected || chosen, &label));
                    if response.clicked() {
                        clicked = Some(position);
                    }
                    if response.drag_started_by(PointerButton::Primary) {
                        self.start_sweep(ui, position, false);
                    }
                    if self.right_click_menus {
                        self.context_menu(&response, |app, menu| {
                            if chosen && app.swatches.selected.len() > 1 {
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
        // Next to the last one, and below.
        let last = grid.rect(grid.count - 1);
        let clip = ui.clip_rect();
        let rest = Rect::from_min_max(last.right_top() + vec2(GAP, 0.0), pos2(clip.right(), last.bottom()));
        let below = Rect::from_min_max(pos2(clip.left(), last.bottom() + GAP), clip.max);
        for (place, area) in [rest, below].into_iter().enumerate() {
            if !area.is_positive() {
                continue;
            }
            let free = ui.interact(area, Id::unique(("next to the colors", place)), Sense::click_and_drag());
            if free.clicked() {
                self.deselect_swatches();
            }
            if free.drag_started_by(PointerButton::Primary) {
                self.start_sweep(ui, grid.count - 1, true);
            }
        }
        self.follow_sweep(ui, &grid);
    }

    /// A band around what is selected, which connects colors next to each other.
    fn paint_selected(&self, ui: &egui::Ui, grid: &Grid) {
        let color = if self.swatches.has_keys { theme::ACCENT } else { theme::colors().muted };
        for place in &self.swatches.selected {
            ui.painter().rect_filled(grid.rect(*place).expand(GAP / 2.0), 0.0, color);
        }
    }

    // Selecting several.

    /// The selected palette entries, in order.
    pub fn selected_colors(&self) -> Vec<usize> {
        self.swatches.selected.iter().copied().collect()
    }

    pub(super) fn select_swatches(&mut self, places: impl IntoIterator<Item = usize>) {
        let count = self.project.doc.sprite().palette().len();
        self.swatches.selected = places.into_iter().filter(|place| *place < count).collect();
        self.swatches.count = count;
    }

    pub(super) fn deselect_swatches(&mut self) {
        self.select_swatches([]);
        self.swatches.anchor = None;
        self.swatches.has_keys = false;
    }

    /// Without other keys, a click is for the color to draw with. `ring` is the
    /// one it was before.
    fn click_swatch(&mut self, place: usize, ring: Option<usize>, modifiers: egui::Modifiers) {
        // The one that was just clicked to draw with is the first of several.
        let first = self.swatches.anchor.filter(|anchor| Some(*anchor) == ring);
        let anchor = self.swatches.anchor.or(ring).unwrap_or(place);
        let mut selected = self.swatches.selected.clone();
        if modifiers.shift {
            if !modifiers.command {
                selected.clear();
            }
            selected.extend(range(anchor, place));
            // The next range starts at the same place.
            self.swatches.anchor = Some(anchor);
        } else if modifiers.command {
            if selected.is_empty() && !self.swatches.has_keys {
                selected.extend(first);
            }
            if !selected.remove(&place) {
                selected.insert(place);
            }
            self.swatches.anchor = Some(place);
        } else {
            self.deselect_swatches();
            self.swatches.anchor = Some(place);
            return self.use_palette_color(place, false);
        }
        self.select_swatches(selected);
        self.swatches.has_keys = true;
    }

    /// Dragging over colors selects them, from a color or from the free space.
    fn start_sweep(&mut self, ui: &egui::Ui, from: usize, free: bool) {
        let modifiers = ui.input(|i| i.modifiers);
        let before = if modifiers.command || modifiers.shift { self.swatches.selected.clone() } else { BTreeSet::new() };
        self.swatches.sweep = Some(Sweep { from, free, before });
    }

    fn follow_sweep(&mut self, ui: &egui::Ui, grid: &Grid) {
        let Some(Sweep { from, free, before }) = &self.swatches.sweep else {
            return;
        };
        let Some(pos) = ui.input(|i| i.pointer.interact_pos()) else {
            return;
        };
        scroll_at_ends(ui, pos);
        let (from, place) = (*from, grid.place_at(pos));
        let mut selected = before.clone();
        if place < grid.count {
            selected.extend(range(from, place));
        } else if !free {
            selected.extend(from..grid.count);
        }
        // Not moving to another one is only a click that took long.
        let click = before.is_empty() && !free && selected.len() == 1;
        if ui.input(|i| i.pointer.any_released()) {
            self.swatches.sweep = None;
            if click {
                return self.click_swatch(from, None, egui::Modifiers::NONE);
            }
        }
        if click {
            selected.clear();
        }
        self.select_swatches(selected);
        self.swatches.has_keys = true;
        self.swatches.anchor = Some(from);
    }

    /// The keys are for the selected colors until something else is clicked.
    pub(super) fn follow_swatch_keys(&mut self, ctx: &egui::Context, popup_open: bool) {
        if self.project.doc.sprite().palette().len() != self.swatches.count {
            // These are other colors now.
            self.swatches.selected.clear();
            self.swatches.anchor = None;
            self.swatches.count = self.project.doc.sprite().palette().len();
        }
        if !ctx.input(|i| i.pointer.any_down() || i.pointer.any_released()) {
            self.swatches.sweep = None;
        }
        if !self.swatches.has_keys || popup_open || self.dialog.is_some() {
            return;
        }
        let pressed = ctx.input(|i| i.pointer.any_pressed().then(|| i.pointer.interact_pos()).flatten());
        // The bar at the top has the menus, and buttons to undo.
        if pressed.is_some_and(|pos| pos.y > theme::BAR_HEIGHT && !self.swatches.area.contains(pos)) {
            self.swatches.has_keys = false;
        }
    }

    /// Whether a command would do anything for the selected colors, if it is for
    /// them.
    pub(super) fn can_run_on_swatches(&self, command: Command) -> Option<bool> {
        if !self.swatches.has_keys {
            return None;
        }
        Some(match command {
            Command::Clear => self.can_run(Command::DeleteColors),
            Command::SelectAll => true,
            Command::Deselect => !self.swatches.selected.is_empty(),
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
                self.swatches.has_keys &= matches!(command, Command::Undo | Command::Redo);
                return false;
            }
        }
        match command {
            Command::Clear => self.delete_colors(),
            Command::SelectAll => self.select_swatches(0..self.project.doc.sprite().palette().len()),
            // The keys stay with the colors, as this is often done before selecting others.
            _ => self.select_swatches([]),
        }
        self.ctx.request_repaint();
        true
    }

    /// What is selected, or else the color to draw with.
    pub(super) fn colors_to_delete(&self) -> Vec<usize> {
        if self.swatches.selected.is_empty() {
            let ink = if self.editing_secondary { self.secondary } else { self.primary };
            // Once some were deleted, more of that takes selecting them.
            return ink.index.filter(|_| !self.swatches.has_keys).into_iter().collect();
        }
        self.selected_colors()
    }

    pub(super) fn delete_colors(&mut self) {
        let moved = self.project.doc.remove_palette_colors(&self.colors_to_delete());
        self.follow_colors(&moved);
        self.swatches.anchor = None;
        self.select_swatches([]);
    }

    /// Has the drawing colors refer to the same entries as before.
    fn follow_colors(&mut self, moved: &Rearranged) {
        for ink in [&mut self.primary, &mut self.secondary] {
            ink.index = ink.index.and_then(|index| *moved.places.get(index)?);
        }
    }

    /// Selects the colors that the artwork has, or all others.
    pub(super) fn select_used_colors(&mut self, used: bool) {
        let doc = &self.project.doc;
        let found: BTreeSet<usize> = doc.used_palette_colors().into_iter().collect();
        let count = doc.sprite().palette().len();
        self.select_swatches((0..count).filter(|place| found.contains(place) == used));
        self.swatches.anchor = None;
        self.swatches.has_keys = true;
        self.layout.set_open(Section::Palette, true);
        if self.swatches.selected.is_empty() {
            let which = if used { "uses none" } else { "uses all" };
            self.message(format!("The sprite {which} of the colors in the palette."));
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

    /// For the selected colors.
    fn swatches_menu(&self, menu: &mut Menu) {
        let count = self.swatches.selected.len();
        let label = if count > 1 { format!("Delete {count} Colors") } else { "Delete Color".to_owned() };
        self.item_as(menu, &label, Command::DeleteColors);
    }
}

/// Goes on to colors that are not in view while something is dragged to them.
fn scroll_at_ends(ui: &egui::Ui, pos: Pos2) {
    const END: f32 = 16.0;
    let clip = ui.clip_rect();
    let near = |edge: f32| clip.x_range().contains(pos.x) && (pos.y - edge).abs() < END;
    let scroll = f32::from(near(clip.top())) - f32::from(near(clip.bottom()));
    if scroll != 0.0 {
        let speed = 400.0 * ui.input(|i| i.stable_dt.min(0.1));
        ui.scroll_with_delta(vec2(0.0, scroll * speed));
        ui.ctx().request_repaint();
    }
}

/// Both included, in any order.
fn range(a: usize, b: usize) -> RangeInclusive<usize> {
    a.min(b)..=a.max(b)
}

/// Where the swatches are.
struct Grid {
    corner: Pos2,
    columns: usize,
    size: f32,
    count: usize,
}

impl Grid {
    fn rect(&self, place: usize) -> Rect {
        let at = vec2((place % self.columns) as f32, (place / self.columns) as f32);
        Rect::from_min_size(self.corner + at * (self.size + GAP), Vec2::splat(self.size))
    }

    /// The closest place to a position. It may be one after the last color.
    fn place_at(&self, pos: Pos2) -> usize {
        let at = (pos - self.corner + Vec2::splat(GAP / 2.0)) / (self.size + GAP);
        (at.y.max(0.0) as usize) * self.columns + (at.x.max(0.0) as usize).min(self.columns - 1)
    }
}

/// Selecting by dragging over the colors.
struct Sweep {
    from: usize,
    /// Whether it started next to the colors, rather than on one.
    free: bool,
    /// What was selected already.
    before: BTreeSet<usize>,
}

/// Which colors are selected, to do something with all of them. The one to draw
/// with has nothing to do with that.
pub(super) struct Swatches {
    selected: BTreeSet<usize>,
    /// Where selecting a range starts.
    anchor: Option<usize>,
    /// How many colors there were when they were selected.
    count: usize,
    /// Whether keys such as those to delete and copy are for them.
    has_keys: bool,
    /// Where the section is.
    area: Rect,
    sweep: Option<Sweep>,
}

impl Default for Swatches {
    fn default() -> Self {
        Self {
            selected: BTreeSet::new(),
            anchor: None,
            count: 0,
            has_keys: false,
            area: Rect::NOTHING,
            sweep: None,
        }
    }
}
