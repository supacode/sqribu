//! Selecting several things of a grid, such as colors or tiles, and dragging them.

use std::{collections::BTreeSet, ops::RangeInclusive};

use eframe::egui::{
    self, Align2, CursorIcon, FontId, Id, Key, LayerId, Order, PointerButton, Pos2, Rect, Response, Sense, Ui, Vec2, pos2,
    vec2,
};

use egui_phosphor::regular as icon;

use super::theme;
use crate::widgets::paint_icon;

/// The keys of what is said about carrying one thing, and several.
pub(super) struct CarriedNames {
    pub(super) copying: (&'static str, &'static str),
    pub(super) moving: (&'static str, &'static str),
}

/// Which ones are selected, to do something with all of them. The one to draw with
/// has nothing to do with that.
pub(super) struct Picks {
    pub(super) selected: BTreeSet<usize>,
    /// Where selecting a range starts.
    pub(super) anchor: Option<usize>,
    /// Whether keys such as those to delete and copy are for them.
    pub(super) has_keys: bool,
    /// Where the section is.
    area: Rect,
    pub(super) drag: Option<Drag>,
}

impl Default for Picks {
    fn default() -> Self {
        Self { selected: BTreeSet::new(), anchor: None, has_keys: false, area: Rect::NOTHING, drag: None }
    }
}

impl Picks {
    /// Before the things themselves, for what is around them.
    pub(super) fn begin(&mut self, ui: &Ui, grid: &Grid) {
        // With the buttons above.
        self.area = ui.clip_rect();
        self.area.min.y -= 40.0;
        // A band around what is selected, which connects what is next to each other.
        let color = if self.has_keys { theme::colors().accent } else { theme::colors().muted };
        for place in self.selected.iter().filter(|place| **place < grid.count) {
            ui.painter().rect_filled(grid.rect(*place).expand(grid.gap / 2.0), 0.0, color);
        }
    }

    pub(super) fn deselect(&mut self) {
        self.selected.clear();
        self.anchor = None;
        self.has_keys = false;
    }

    /// Only these, and what comes next is for them.
    pub(super) fn select(&mut self, places: impl IntoIterator<Item = usize>) {
        self.selected = places.into_iter().collect();
        self.anchor = None;
        self.has_keys = true;
    }

    /// Without other keys, a click is for the one to draw with, and returns that it
    /// is. `ring` is the one it was before.
    pub(super) fn click(&mut self, place: usize, ring: Option<usize>, modifiers: egui::Modifiers) -> bool {
        // The one that was just clicked to draw with is the first of several.
        let first = self.anchor.filter(|anchor| Some(*anchor) == ring);
        let anchor = self.anchor.or(ring).unwrap_or(place);
        if modifiers.shift {
            if !modifiers.command {
                self.selected.clear();
            }
            self.selected.extend(range(anchor, place));
            // The next range starts at the same place.
            self.anchor = Some(anchor);
        } else if modifiers.command {
            if self.selected.is_empty() && !self.has_keys {
                self.selected.extend(first);
            }
            if !self.selected.remove(&place) {
                self.selected.insert(place);
            }
            self.anchor = Some(place);
        } else {
            self.deselect();
            self.anchor = Some(place);
            return true;
        }
        self.has_keys = true;
        false
    }

    /// Dragging one that is selected takes all of them along. `ring` is whether
    /// this one is to draw with.
    pub(super) fn follow_drag(&mut self, ui: &Ui, response: &Response, place: usize, ring: bool) {
        if !response.drag_started_by(PointerButton::Primary) {
            return;
        }
        let alone = self.selected.is_empty() && self.anchor == Some(place);
        if self.selected.contains(&place) || (alone && ring) {
            // The one that was clicked before can be moved on its own.
            self.selected.insert(place);
            self.has_keys = true;
            self.drag = Some(Drag::Carry);
        } else {
            self.start_sweep(ui, place, false);
        }
    }

    /// Dragging over them selects them, from one of them or from the free space.
    fn start_sweep(&mut self, ui: &Ui, from: usize, free: bool) {
        let modifiers = ui.input(|i| i.modifiers);
        let before = if modifiers.command || modifiers.shift { self.selected.clone() } else { BTreeSet::new() };
        self.drag = Some(Drag::Sweep { from, free, before });
    }

    /// The space next to the last one, and below. `name` tells sections apart.
    pub(super) fn follow_free_space(&mut self, ui: &Ui, grid: &Grid, name: &str) {
        let last = grid.rect(grid.count - 1);
        let clip = ui.clip_rect();
        let rest = Rect::from_min_max(last.right_top() + vec2(grid.gap, 0.0), pos2(clip.right(), last.bottom()));
        let below = Rect::from_min_max(pos2(clip.left(), last.bottom() + grid.gap), clip.max);
        for (place, area) in [rest, below].into_iter().enumerate() {
            if !area.is_positive() {
                continue;
            }
            let free = ui.interact(area, Id::unique((name, place)), Sense::click_and_drag());
            if free.clicked() {
                self.deselect();
            }
            if free.drag_started_by(PointerButton::Primary) {
                self.start_sweep(ui, grid.count - 1, true);
            }
        }
    }

    /// Returns one that was clicked after all.
    pub(super) fn follow_sweep(&mut self, ui: &Ui, grid: &Grid) -> Option<usize> {
        let Some(Drag::Sweep { from, free, before }) = &self.drag else {
            return None;
        };
        let pos = ui.input(|i| i.pointer.interact_pos())?;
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
            self.drag = None;
            if click {
                return Some(from);
            }
        }
        if click {
            selected.clear();
        }
        self.selected = selected;
        self.has_keys = true;
        self.anchor = Some(from);
        None
    }

    /// Shows where dragged ones would go. Returns the place to put them before when
    /// they are let go, and whether to copy them. That takes `room`. `name` is what
    /// one of them is.
    pub(super) fn follow_carried(&mut self, ui: &Ui, grid: &Grid, names: &CarriedNames, room: bool) -> Option<(usize, bool)> {
        if !matches!(self.drag, Some(Drag::Carry)) {
            return None;
        }
        let pos = ui.input(|i| i.pointer.interact_pos())?;
        scroll_at_ends(ui, grid, pos);
        let modifiers = ui.input(|i| i.modifiers);
        let copy = modifiers.alt || modifiers.command || modifiers.ctrl;
        let target = ui.clip_rect().contains(pos).then(|| grid.gap_at(pos)).filter(|_| room || !copy);
        if let Some((_, line)) = target {
            ui.painter().rect_filled(line.expand(1.0), 2.0, theme::colors().panel);
            ui.painter().rect_filled(line, 1.0, theme::colors().accent);
        }
        ui.set_cursor_icon(match target {
            None => CursorIcon::NotAllowed,
            Some(_) if copy => CursorIcon::Copy,
            Some(_) => CursorIcon::Grabbing,
        });
        let count = self.selected.len();
        let (one, many) = if copy { names.copying } else { names.moving };
        let text = if count == 1 { t!(one).to_owned() } else { t!(many, count = count) };
        label_at_pointer(ui, pos, text);

        if ui.input(|i| i.pointer.any_released()) {
            self.drag = None;
            return target.map(|(before, _)| (before, copy));
        }
        None
    }

    /// The handle after the last color. Dragging it changes how many there are, and
    /// shows them until it is let go. Returns the new number then.
    pub(super) fn follow_handle(&mut self, ui: &mut Ui, grid: &Grid, sizes: RangeInclusive<usize>) -> Option<usize> {
        let resizes = matches!(self.drag, Some(Drag::Resize));
        let pos = ui.input(|i| i.pointer.interact_pos()).filter(|_| resizes);
        let count = pos.map_or(grid.count, |pos| grid.place_at(pos).clamp(*sizes.start(), *sizes.end()));
        // Also if it is in a row of its own.
        ui.expand_to_include_rect(grid.rect(count.max(grid.count)));
        let colors = theme::colors();
        for place in count..grid.count {
            ui.painter().rect_filled(grid.rect(place).expand(grid.gap / 2.0), 0.0, colors.panel);
        }
        for place in grid.count..count {
            ui.painter().rect_filled(grid.rect(place), 4.0, egui::Color32::BLACK);
        }

        // It is still the same one while it is somewhere else.
        let handle = ui.interact(grid.rect(count), Id::unique("palette handle"), Sense::drag());
        let label = t!("picks.drag.hint");
        handle.widget_info(|| egui::WidgetInfo::labeled(egui::accesskit::Role::Button, true, label));
        let hot = resizes || handle.hovered();
        let color = if hot { colors.text } else { colors.muted };
        paint_icon(ui.painter(), grid.rect(count), icon::ARROWS_HORIZONTAL, (grid.size * 0.7).min(18.0), color);
        if handle.drag_started_by(PointerButton::Primary) {
            self.drag = Some(Drag::Resize);
        }
        if hot {
            ui.set_cursor_icon(CursorIcon::ResizeHorizontal);
        }
        let Some(pos) = pos else {
            handle.on_hover_text(label);
            return None;
        };
        scroll_at_ends(ui, grid, pos);
        label_at_pointer(ui, pos, if count == 1 { t!("picks.colors.one").to_owned() } else { t!("picks.colors.many", count = count) });
        if ui.input(|i| i.pointer.any_released()) {
            self.drag = None;
            return Some(count).filter(|count| *count != grid.count);
        }
        None
    }

    /// The keys are for what is selected until something else is clicked. `busy`
    /// is while a menu or dialog has them.
    pub(super) fn follow_keys(&mut self, ctx: &egui::Context, busy: bool) {
        if !ctx.input(|i| i.pointer.any_down() || i.pointer.any_released()) {
            self.drag = None;
        }
        if matches!(self.drag, Some(Drag::Carry | Drag::Resize))
            && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Escape))
        {
            self.drag = None;
        }
        if !self.has_keys || busy {
            return;
        }
        let pressed = ctx.input(|i| i.pointer.any_pressed().then(|| i.pointer.interact_pos()).flatten());
        // The bar at the top has the menus, and buttons to undo.
        if pressed.is_some_and(|pos| pos.y > theme::BAR_HEIGHT && !self.area.contains(pos)) {
            self.has_keys = false;
        }
    }
}

/// Says what letting go would do.
fn label_at_pointer(ui: &Ui, pos: Pos2, text: String) {
    let painter = ui.ctx().layer_painter(LayerId::new(Order::Tooltip, Id::unique("dragged")));
    let text = painter.layout_no_wrap(text, FontId::proportional(13.0), theme::colors().on_accent);
    let label = Align2::LEFT_CENTER.anchor_size(pos + vec2(14.0, 14.0), text.size() + vec2(16.0, 10.0));
    painter.rect_filled(label, theme::RADIUS, theme::colors().accent);
    painter.galley(label.min + vec2(8.0, 5.0), text, theme::colors().on_accent);
}

/// Goes on to what is not in view while something is dragged to them.
fn scroll_at_ends(ui: &egui::Ui, grid: &Grid, pos: Pos2) {
    const END: f32 = 16.0;
    /// Ends are not at whole points, which is no reason to scroll on forever.
    const ROUNDING: f32 = 0.5;
    let clip = ui.clip_rect();
    let near = |edge: f32| clip.x_range().contains(pos.x) && (pos.y - edge).abs() < END;
    let above = near(clip.top()) && grid.corner.y < clip.top() - ROUNDING;
    let below = near(clip.bottom()) && grid.rect(grid.count - 1).bottom() > clip.bottom() + ROUNDING;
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

/// Where everything is. There is at least one thing.
pub(super) struct Grid {
    pub(super) corner: Pos2,
    pub(super) columns: usize,
    pub(super) size: f32,
    /// Between them.
    pub(super) gap: f32,
    pub(super) count: usize,
}

impl Grid {
    fn rect(&self, place: usize) -> Rect {
        let at = vec2((place % self.columns) as f32, (place / self.columns) as f32);
        Rect::from_min_size(self.corner + at * (self.size + self.gap), Vec2::splat(self.size))
    }

    /// The closest place to a position. It may be one after the last.
    fn place_at(&self, pos: Pos2) -> usize {
        let at = (pos - self.corner + Vec2::splat(self.gap / 2.0)) / (self.size + self.gap);
        (at.y.max(0.0) as usize) * self.columns + (at.x.max(0.0) as usize).min(self.columns - 1)
    }

    /// The place that something at a position would go in front of, which may be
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

/// What the held mouse button is doing with them.
pub(super) enum Drag {
    /// Selecting all from one to another.
    Sweep {
        from: usize,
        /// Whether it started next to them, rather than on one.
        free: bool,
        /// What was selected already.
        before: BTreeSet<usize>,
    },
    /// Taking what is selected to another place.
    Carry,
    /// Changing how many there are.
    Resize,
}
