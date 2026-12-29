//! The Palette section: the colors of the sprite, to draw with and to change.

use std::{collections::BTreeSet, ops::RangeInclusive};

use eframe::egui::{
    self, Align2, CursorIcon, FontId, Id, Key, LayerId, Order, PointerButton, Pos2, Rect, Sense, Vec2, WidgetInfo,
    accesskit::Role, pos2, vec2,
};
use egui_phosphor::regular as icon;
use sprite_core::{Color, Rearranged, TRANSPARENT, colors_from_text, colors_to_text};

use super::{App, Command, Ink, Section, menu::Menu, theme};
use crate::widgets::{hex_code, icon_button, swatch, toggle_button, trash_button};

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
            ui.colored_label(theme::colors().muted, "Draws in the closest palette color.");
        }
        // At hand for those who move colors without the artwork.
        if !self.keeps_artwork && self.can_run(Command::RemapArtwork) {
            let hint = "The artwork gets the colors it had before the palette was changed, or the closest ones";
            if ui.button("Remap Artwork").on_hover_text(hint).clicked() {
                self.command = Some(Command::RemapArtwork);
            }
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
        (columns, gap): (usize, f32),
        size: f32,
    ) {
        let current = *self.edited_ink();
        // One of several equal colours can be meant, but does not have to be.
        let index = current.index.filter(|i| palette.get(*i) == Some(&current.color));
        let grid = Grid { corner: ui.cursor().min, columns, size, gap, count: palette.len() };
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
                        let alone = self.swatches.selected.is_empty() && self.swatches.anchor == Some(position);
                        if chosen || (alone && selected) {
                            // The one that was clicked before can be moved on its own.
                            self.swatches.selected.insert(position);
                            self.swatches.has_keys = true;
                            self.swatches.drag = Some(Drag::Carry);
                        } else {
                            self.start_sweep(ui, position, false);
                        }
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
        let rest = Rect::from_min_max(last.right_top() + vec2(gap, 0.0), pos2(clip.right(), last.bottom()));
        let below = Rect::from_min_max(pos2(clip.left(), last.bottom() + gap), clip.max);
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
        self.follow_carried(ui, &grid);
    }

    /// A band around what is selected, which connects colors next to each other.
    fn paint_selected(&self, ui: &egui::Ui, grid: &Grid) {
        let color = if self.swatches.has_keys { theme::ACCENT } else { theme::colors().muted };
        for place in &self.swatches.selected {
            ui.painter().rect_filled(grid.rect(*place).expand(grid.gap / 2.0), 0.0, color);
        }
    }

    // Selecting several.

    /// The selected palette entries, in order.
    pub fn selected_colors(&self) -> Vec<usize> {
        self.swatches.selected.iter().copied().collect()
    }

    pub(super) fn select_swatches(&mut self, places: impl IntoIterator<Item = usize>) {
        let palette = self.project.doc.sprite().palette();
        self.swatches.selected = places.into_iter().filter(|place| *place < palette.len()).collect();
        self.swatches.known = palette.to_vec();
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
        self.swatches.drag = Some(Drag::Sweep { from, free, before });
    }

    fn follow_sweep(&mut self, ui: &egui::Ui, grid: &Grid) {
        let Some(Drag::Sweep { from, free, before }) = &self.swatches.drag else {
            return;
        };
        let Some(pos) = ui.input(|i| i.pointer.interact_pos()) else {
            return;
        };
        scroll_at_ends(ui, grid, pos);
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
            self.swatches.drag = None;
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

    /// Shows where dragged colors would go, and puts them there when they are let
    /// go.
    fn follow_carried(&mut self, ui: &egui::Ui, grid: &Grid) {
        if !matches!(self.swatches.drag, Some(Drag::Carry)) {
            return;
        }
        let Some(pos) = ui.input(|i| i.pointer.interact_pos()) else {
            return;
        };
        scroll_at_ends(ui, grid, pos);
        let modifiers = ui.input(|i| i.modifiers);
        let copy = modifiers.alt || modifiers.command || modifiers.ctrl;
        let room = !copy || self.project.doc.can_add_palette_color();
        let target = ui.clip_rect().contains(pos).then(|| grid.gap_at(pos)).filter(|_| room);
        if let Some((_, line)) = target {
            ui.painter().rect_filled(line.expand(1.0), 2.0, theme::colors().panel);
            ui.painter().rect_filled(line, 1.0, theme::ACCENT);
        }
        ui.set_cursor_icon(match target {
            None => CursorIcon::NotAllowed,
            Some(_) if copy => CursorIcon::Copy,
            Some(_) => CursorIcon::Grabbing,
        });
        let count = self.swatches.selected.len();
        let what = if copy { "Copy" } else { "Move" };
        let text = if count == 1 { format!("{what} color") } else { format!("{what} {count} colors") };
        let painter = ui.ctx().layer_painter(LayerId::new(Order::Tooltip, Id::unique("dragged colors")));
        let text = painter.layout_no_wrap(text, FontId::proportional(13.0), theme::ON_ACCENT);
        let label = Align2::LEFT_CENTER.anchor_size(pos + vec2(14.0, 14.0), text.size() + vec2(16.0, 10.0));
        painter.rect_filled(label, theme::RADIUS, theme::ACCENT);
        painter.galley(label.min + vec2(8.0, 5.0), text, theme::ON_ACCENT);

        if ui.input(|i| i.pointer.any_released()) {
            self.swatches.drag = None;
            if let Some((before, _)) = target {
                self.place_colors(before, copy);
            }
        }
    }

    /// Puts what is selected before the color at a place.
    fn place_colors(&mut self, before: usize, copy: bool) {
        if copy {
            let sprite = self.project.doc.sprite();
            let places = self.selected_colors().into_iter().filter(|place| !sprite.is_transparent_index(*place));
            let colors: Vec<Color> = places.map(|place| sprite.palette()[place]).collect();
            return self.insert_colors(&colors, before);
        }
        let which = self.selected_colors();
        let moved = self.project.doc.move_palette_colors(&which, before, self.keeps_artwork);
        self.follow_colors(&moved);
        self.swatches.anchor = None;
        self.select_swatches(which.iter().filter_map(|place| moved.places[*place]));
    }

    /// Selects them, too.
    fn insert_colors(&mut self, colors: &[Color], before: usize) {
        let moved = self.project.doc.insert_palette_colors(colors, before, self.keeps_artwork);
        self.follow_colors(&moved);
        self.swatches.anchor = None;
        let (added, wanted) = (moved.added.len(), colors.len());
        self.select_swatches(moved.added);
        self.swatches.has_keys = true;
        if added < wanted && !self.project.doc.can_add_palette_color() {
            self.message(format!("There was only room for {added} of the {wanted} colors."));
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
        if !asked && !self.swatches.has_keys {
            return false;
        }
        let after = match self.paste_command() {
            Command::PasteColors { after } => after,
            _ if self.swatches.has_keys => None,
            _ => return false,
        };
        let colors = text.map(colors_from_text).unwrap_or_default();
        if colors.is_empty() {
            self.message("There are no colors on the clipboard. They can be copied as hex codes, such as #FF8040.".into());
        } else if self.can_run(Command::PasteColors { after }) {
            let after = after.or(self.swatches.selected.last().copied());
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
                self.swatches.selected.clear();
                self.swatches.anchor = None;
            }
            self.swatches.known = palette.to_vec();
        }
        if !ctx.input(|i| i.pointer.any_down() || i.pointer.any_released()) {
            self.swatches.drag = None;
        }
        if matches!(self.swatches.drag, Some(Drag::Carry))
            && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Escape))
        {
            self.swatches.drag = None;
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
            Command::Copy => self.can_run(Command::CopyColors),
            Command::Cut => self.can_run(Command::CutColors),
            Command::Paste => self.can_run(Command::PasteColors { after: None }),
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
        if self.swatches.selected.is_empty() {
            let ink = if self.editing_secondary { self.secondary } else { self.primary };
            // Once some were deleted, more of that takes selecting them.
            return ink.index.filter(|_| !self.swatches.has_keys).into_iter().collect();
        }
        self.selected_colors()
    }

    pub(super) fn delete_colors(&mut self) {
        let moved = self.project.doc.remove_palette_colors(&self.chosen_colors());
        self.follow_colors(&moved);
        self.swatches.anchor = None;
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

    pub(super) fn swatch_size_menu(&self) -> Menu {
        let mut menu = Menu::default();
        for size in SwatchSize::ALL {
            self.check_item(&mut menu, self.swatch_size == size, Command::SwatchSize(size));
        }
        menu
    }

    /// For the selected colors.
    fn swatches_menu(&self, menu: &mut Menu) {
        let count = self.swatches.selected.len();
        self.item(menu, Command::CutColors);
        self.item(menu, Command::CopyColors);
        self.item(menu, Command::PasteColors { after: None });
        menu.separator();
        for by_hue in [false, true] {
            self.item(menu, Command::ColorGradient { by_hue });
        }
        menu.separator();
        let label = if count > 1 { format!("Delete {count} Colors") } else { "Delete Color".to_owned() };
        self.item_as(menu, &label, Command::DeleteColors);
    }
}

/// Goes on to colors that are not in view while something is dragged to them.
fn scroll_at_ends(ui: &egui::Ui, grid: &Grid, pos: Pos2) {
    const END: f32 = 16.0;
    let clip = ui.clip_rect();
    let near = |edge: f32| clip.x_range().contains(pos.x) && (pos.y - edge).abs() < END;
    let above = near(clip.top()) && grid.corner.y < clip.top();
    let below = near(clip.bottom()) && grid.rect(grid.count - 1).bottom() > clip.bottom();
    let scroll = f32::from(above) - f32::from(below);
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
    /// Between the swatches.
    gap: f32,
    count: usize,
}

impl Grid {
    fn rect(&self, place: usize) -> Rect {
        let at = vec2((place % self.columns) as f32, (place / self.columns) as f32);
        Rect::from_min_size(self.corner + at * (self.size + self.gap), Vec2::splat(self.size))
    }

    /// The closest place to a position. It may be one after the last color.
    fn place_at(&self, pos: Pos2) -> usize {
        let at = (pos - self.corner + Vec2::splat(self.gap / 2.0)) / (self.size + self.gap);
        (at.y.max(0.0) as usize) * self.columns + (at.x.max(0.0) as usize).min(self.columns - 1)
    }

    /// The color that something at a position would go in front of, which may be
    /// one after the last, and the line to show there.
    fn gap_at(&self, pos: Pos2) -> (usize, Rect) {
        let at = (pos - self.corner + Vec2::splat(self.gap / 2.0)) / (self.size + self.gap);
        let row = (at.y.max(0.0) as usize).min((self.count - 1) / self.columns);
        let across = (at.x.round().max(0.0) as usize).min(self.columns);
        let place = (row * self.columns + across).min(self.count);
        let left = self.corner + vec2((place - row * self.columns) as f32, row as f32) * (self.size + self.gap);
        let line = Rect::from_min_size(left - vec2(self.gap / 2.0 + 1.0, 1.0), vec2(2.0, self.size + 2.0));
        (place, line)
    }
}

/// What the held mouse button is doing with the colors.
enum Drag {
    /// Selecting all from one color to another.
    Sweep {
        from: usize,
        /// Whether it started next to the colors, rather than on one.
        free: bool,
        /// What was selected already.
        before: BTreeSet<usize>,
    },
    /// Taking what is selected to another place.
    Carry,
}

/// Which colors are selected, to do something with all of them. The one to draw
/// with has nothing to do with that.
pub(super) struct Swatches {
    selected: BTreeSet<usize>,
    /// Where selecting a range starts.
    anchor: Option<usize>,
    /// The palette that they were selected in.
    known: Vec<Color>,
    /// Whether keys such as those to delete and copy are for them.
    has_keys: bool,
    /// Where the section is.
    area: Rect,
    drag: Option<Drag>,
}

impl Default for Swatches {
    fn default() -> Self {
        Self {
            selected: BTreeSet::new(),
            anchor: None,
            known: Vec::new(),
            has_keys: false,
            area: Rect::NOTHING,
            drag: None,
        }
    }
}
