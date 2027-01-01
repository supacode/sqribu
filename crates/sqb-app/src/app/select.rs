//! The selection tools, and the clipboard.

use std::{sync::Arc, time::Duration};

use eframe::egui::{
    self, Color32, ColorImage, CursorIcon, Key, Modifiers, Painter, PointerButton, Pos2, Stroke, Ui, ViewportCommand,
    pos2, vec2,
};
use egui_phosphor::regular as icon;
use sqb_core::{Bounds, CelRange, Clip, Color, Combine, Image, MAX_RESHAPE, MAX_SIZE, Reshape, Selection, Shape};

use super::{App, Command, Dialog, Drag, Tool, corners::CORNERS_HINT, dialog_buttons, enter_pressed, moving::straight, theme};
use crate::widgets::{choices, color32, toggle_button, tolerance_field};

/// Length of the dashes around the selection, in points.
const DASH: f32 = 4.0;
/// How close to them the pointer has to be to move only the edges.
const EDGE: f32 = 3.0;
/// How large the selection has to be on screen for that.
const LEAST_EDGES: f32 = 24.0;
/// Outlines with more lines than this are too busy to be of use.
const MAX_LINES: usize = 20_000;

/// A selection being made.
pub(super) struct SelectDrag {
    /// Stays the same even if a key changes the tool on the way.
    tool: Tool,
    /// The cells it went through with the lasso, otherwise only the first and
    /// the last one.
    path: Vec<(i32, i32)>,
    /// Shift makes squares and circles, but not while it is still held for
    /// adding to the selection.
    shift_was_up: bool,
    /// Until the pointer moves it is a click, which selects nothing.
    moved: bool,
    before: Option<Arc<Selection>>,
    how: Combine,
}

/// How to move the edge of a selection.
pub(super) struct EdgeSettings {
    by: u32,
    round: bool,
}

impl Default for EdgeSettings {
    fn default() -> Self {
        Self { by: 1, round: true }
    }
}

/// What is selected being moved.
pub(super) struct MoveDrag {
    from: (i32, i32),
    /// Where the selection was.
    corner: (i32, i32),
    /// The layers and frames it is about.
    cels: CelRange,
    /// Where it was grabbed on screen.
    start: Pos2,
    /// Whether it is only about the edges.
    edges: bool,
    moved: bool,
    /// Whether a copy is to be moved, until there is one.
    copies: bool,
}

impl MoveDrag {
    /// How far it is from where it was, with its corner at a position.
    pub(super) fn moved_by(&self, corner: (i32, i32)) -> (i32, i32) {
        (corner.0 - self.corner.0, corner.1 - self.corner.1)
    }

    pub(super) fn has_moved(&self) -> bool {
        self.moved
    }

    pub(super) fn start(&self) -> Pos2 {
        self.start
    }
}

/// The lines around a selection, kept until there is another one.
#[derive(Default)]
pub(super) struct Outline {
    selection: Option<Arc<Selection>>,
    lines: Vec<[(i32, i32); 2]>,
}

impl App {
    /// Whether what is selected stays where it is when its edges move. The move tool
    /// is for the artwork.
    pub(super) fn moves_only_edges(&self) -> bool {
        self.selection_settings.only_edges && !self.picks_elements()
    }

    /// How a selection made now goes together with the one there is.
    fn combine(&self, modifiers: Modifiers) -> Combine {
        match (modifiers.shift, modifiers.alt) {
            (false, false) => self.combine,
            (true, false) => Combine::Add,
            (false, true) => Combine::Subtract,
            (true, true) => Combine::Intersect,
        }
    }

    /// Whether dragging from a position would move what is selected.
    pub(super) fn would_move(&self, pos: Pos2, modifiers: Modifiers) -> bool {
        if self.picks_elements() {
            return !modifiers.shift && !modifiers.alt && self.is_on_selected(pos);
        }
        let doc = &self.project.doc;
        let (x, y) = self.project.canvas.pixel_at(pos, self.canvas_rect);
        self.combine(modifiers) == Combine::Replace
            && self.project.corners.is_none()
            && (doc.can_draw() || self.selection_settings.only_edges)
            && doc.selection().is_some_and(|selection| selection.contains(x, y))
    }

    /// Whether that would only move the edges.
    fn would_move_edges(&self, pos: Pos2, modifiers: Modifiers) -> bool {
        if self.selection_settings.only_edges {
            return self.would_move(pos, modifiers);
        }
        self.selection_settings.drag_edges
            && self.combine(modifiers) == Combine::Replace
            && self.project.corners.is_none()
            && self.is_on_edge(pos)
    }

    /// Whether a position is on the dashes around the selection. Small ones are
    /// all edge, so that does not count.
    fn is_on_edge(&self, pos: Pos2) -> bool {
        let outline = &self.project.outline;
        let selection = self.project.doc.selection();
        let Some(selection) = selection.filter(|_| !self.hides_selection() && outline.lines.len() <= MAX_LINES) else {
            return false;
        };
        let all = self.project.canvas.screen_rect(selection.bounds(), self.canvas_rect);
        if all.width().min(all.height()) < LEAST_EDGES || !all.expand(EDGE).contains(pos) {
            return false;
        }
        let known = outline.selection.as_ref().is_some_and(|known| Arc::ptr_eq(known, selection));
        let place = |(x, y): (i32, i32)| {
            self.project.canvas.screen_position((x.into(), y.into()), self.canvas_rect)
        };
        let near = |line: &[(i32, i32); 2]| {
            egui::Rect::from_two_pos(place(line[0]), place(line[1])).expand(EDGE).contains(pos)
        };
        known && outline.lines.iter().any(near)
    }

    pub(super) fn select_cursor(&self, pos: Pos2, modifiers: Modifiers) -> CursorIcon {
        if let Some(cursor) = self.handle_cursor(pos) {
            return cursor;
        }
        match &self.drag {
            Some(Drag::Move(MoveDrag { edges: true, .. })) => return CursorIcon::Grabbing,
            None if self.would_move_edges(pos, modifiers) => return CursorIcon::Grab,
            _ => {}
        }
        let moving = match &self.drag {
            Some(drag) => matches!(drag, Drag::Move(_)),
            None => self.would_move(pos, modifiers),
        };
        match moving {
            true if modifiers.command && self.drag.is_none() => CursorIcon::Copy,
            true => CursorIcon::Move,
            false => CursorIcon::Crosshair,
        }
    }

    /// Begins what a selection tool does at a screen position.
    pub(super) fn start_selecting(&mut self, pos: Pos2, modifiers: Modifiers) -> Option<Drag> {
        // They are not in sight before a tool is borrowed.
        if self.borrowed.is_none()
            && let Some(drag) = self.grab_handle(pos)
        {
            return Some(drag);
        }
        let from = self.cell_at(pos);
        let doc = &self.project.doc;
        let edges = self.would_move_edges(pos, modifiers);
        if (edges || self.would_move(pos, modifiers))
            && let Some(drag) = self.move_drag(pos, modifiers.command && !edges, edges)
        {
            return Some(drag);
        }
        let how = self.combine(modifiers);
        if self.tool == Tool::Wand {
            self.select_similar(from, how);
            return None;
        }
        if self.tool == Tool::PolygonLasso {
            return self.click_corner(pos, from, how, modifiers.shift, false);
        }
        let mut drag = SelectDrag {
            tool: self.tool,
            path: vec![from],
            shift_was_up: !modifiers.shift,
            moved: false,
            before: doc.selection().cloned(),
            how,
        };
        if how != Combine::Replace {
            self.update_selection(&mut drag);
        }
        Some(Drag::Select(drag))
    }

    /// Moving what is selected from a position on.
    pub(super) fn move_drag(&self, pos: Pos2, copies: bool, edges: bool) -> Option<Drag> {
        Some(Drag::Move(MoveDrag {
            from: self.cell_at(pos),
            corner: self.project.doc.selected_corner()?,
            cels: self.selected_cels(),
            start: pos,
            edges,
            moved: false,
            copies,
        }))
    }

    /// Selects something in the way that is set in the bar.
    pub(super) fn add_selection(&mut self, new: Option<Selection>) {
        let doc = &mut self.project.doc;
        doc.select(Selection::combine(doc.selection().map(Arc::as_ref), new, self.combine));
        doc.commit();
    }

    fn select_similar(&mut self, cell: (i32, i32), how: Combine) {
        let doc = &mut self.project.doc;
        let new = doc.similar(cell, self.tolerance, self.connected);
        doc.select(Selection::combine(doc.selection().map(Arc::as_ref), new, how));
        doc.commit();
    }

    fn update_selection(&mut self, drag: &mut SelectDrag) {
        drag.moved = true;
        let grid = self.snap_grid();
        let doc = &mut self.project.doc;
        let (from, to) = (drag.path[0], drag.path[drag.path.len() - 1]);
        let (from, to) = grid.map_or((from, to), |grid| grid.snap_box(from, to));
        let new = match drag.tool {
            Tool::Lasso => doc.polygon(&drag.path),
            Tool::EllipseMarquee => doc.ellipse(from, to),
            _ => doc.rectangle(from, to),
        };
        doc.select(Selection::combine(drag.before.as_deref(), new, drag.how));
    }

    pub(super) fn drag_selection(&mut self, drag: &mut SelectDrag, cell: (i32, i32), shift: bool) {
        drag.shift_was_up |= !shift;
        let even = shift && drag.shift_was_up && drag.tool != Tool::Lasso;
        let to = if even { Shape::Rectangle.constrain(drag.path[0], cell) } else { cell };
        if drag.path.last() == Some(&to) {
            return;
        }
        if drag.tool != Tool::Lasso {
            drag.path.truncate(1);
        }
        drag.path.push(to);
        self.update_selection(drag);
    }

    pub(super) fn reshape_dialog(&mut self, ui: &mut Ui, reshape: Reshape) -> bool {
        let enter = enter_pressed(ui.ctx());
        let (title, amount, action) = match reshape {
            Reshape::Expand => (t!("select.expand.title"), t!("select.expand.amount"), t!("select.expand.button")),
            Reshape::Contract => (t!("select.contract.title"), t!("select.contract.amount"), t!("select.contract.button")),
            Reshape::Border => (t!("select.border.title"), t!("select.border.width"), t!("select.border.button")),
        };
        ui.heading(title);
        ui.add_space(8.0);
        let label = ui.colored_label(theme::colors().muted, amount).id;
        let tiles = self.project.doc.places_tiles();
        let unit = match (tiles, self.edge.by) {
            (false, _) => " px",
            (true, 1) => t!("select.tile"),
            (true, _) => t!("select.tiles"),
        };
        let field = egui::DragValue::new(&mut self.edge.by).range(1..=MAX_RESHAPE).speed(0.1);
        ui.add_sized(vec2(ui.available_width(), 32.0), field.suffix(unit)).labelled_by(label);
        ui.add_space(8.0);
        ui.colored_label(theme::colors().muted, t!("select.corners"));
        let selected = usize::from(!self.edge.round);
        if let Some(choice) = choices(ui, &[t!("select.round"), t!("select.square")], Some(selected), 6.0) {
            self.edge.round = choice == 0;
        }
        ui.add_space(12.0);
        let (go, cancel) = dialog_buttons(ui, action, enter);
        if go {
            self.project.doc.reshape_selection(reshape, self.edge.by, self.edge.round);
        }
        go || cancel
    }

    pub(super) fn drag_selected(&mut self, drag: &mut MoveDrag, cell: (i32, i32), even: bool) {
        // A key may have gone to another frame meanwhile.
        if drag.cels != self.selected_cels() {
            return;
        }
        let grid = self.snap_grid();
        let doc = &mut self.project.doc;
        drag.moved |= cell != drag.from;
        if drag.moved {
            let by = (cell.0 - drag.from.0, cell.1 - drag.from.1);
            let by = if even { straight(by) } else { by };
            let corner = (drag.corner.0 + by.0, drag.corner.1 + by.1);
            let corner = grid.map_or(corner, |grid| grid.closest_start(corner));
            if drag.edges {
                doc.move_edges(corner);
            } else if drag.copies {
                drag.copies = !doc.move_copy(corner);
            } else {
                doc.move_selected(corner);
            }
        }
    }

    /// Escape puts back what is being moved, scaled or turned.
    pub(super) fn cancel_moving(&mut self, ctx: &egui::Context) {
        let moving = matches!(self.drag, Some(Drag::Move(_) | Drag::Handle(_)));
        if moving && ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
            self.project.doc.cancel_move();
            self.drag = None;
        }
    }

    /// Does what a click is for, if the button was let go without moving.
    pub(super) fn finish_selecting(&mut self, ui: &Ui, pos: Pos2) {
        if let Some(Drag::Corner) = &self.drag {
            self.release_corner();
        }
        match &self.drag {
            Some(Drag::Move(drag)) if !drag.moved && self.tool == Tool::Wand => {
                self.select_similar(drag.from, Combine::Replace);
            }
            Some(Drag::Move(MoveDrag { moved: false, .. }))
            | Some(Drag::Select(SelectDrag { moved: false, .. })) => {
                self.project.doc.select(None);
                // One more click in a row should not take it back.
                let double = ui.input(|i| {
                    let button = PointerButton::Primary;
                    i.pointer.button_double_clicked(button) || i.pointer.button_triple_clicked(button)
                });
                let shapes = matches!(self.tool, Tool::Marquee | Tool::EllipseMarquee | Tool::Lasso);
                if double && shapes && self.options.double_click_selects {
                    self.select_cell(pos);
                }
            }
            _ => {}
        }
    }

    pub(super) fn selection_options(&mut self, ui: &mut Ui) {
        ui.spacing_mut().item_spacing.x = 2.0;
        for (how, icon, label, hint) in [
            (Combine::Replace, icon::SELECTION, t!("select.new_selection"), ""),
            (Combine::Add, icon::UNITE, t!("select.add_to_selection"), t!("select.add_to_selection.keys")),
            (Combine::Subtract, icon::SUBTRACT, t!("select.subtract_from_selection"), t!("select.subtract_from_selection.keys")),
            (
                Combine::Intersect,
                icon::INTERSECT,
                t!("select.intersect_with_selection"),
                t!("select.intersect_with_selection.keys"),
            ),
        ] {
            if toggle_button(ui, icon, label, hint, self.combine == how, true).clicked() {
                self.combine = how;
            }
        }
        // In front of what comes and goes with these settings.
        self.selection_settings_button(ui);
        ui.add_space(12.0);
        ui.spacing_mut().item_spacing.x = 8.0;
        let only_edges = self.selection_settings.only_edges;
        if self.tool != Tool::Wand && self.has_selection_numbers() {
            self.selection_numbers_in_bar(ui);
            if self.handled_box().is_some() {
                return;
            }
        }
        if self.tool != Tool::Wand {
            let hint = match self.tool {
                Tool::Lasso if only_edges => t!("select.lasso.move_edges.hint"),
                Tool::Lasso => t!("select.lasso.hint"),
                Tool::PolygonLasso if self.project.corners.is_some() => t!(CORNERS_HINT),
                Tool::PolygonLasso => t!("select.polygon_lasso.hint"),
                _ if only_edges => t!("select.marquee.move_edges.hint"),
                _ => t!("select.marquee.hint"),
            };
            super::tool_hint(ui, hint);
            return;
        }
        // Tiles are either the same or not.
        if !self.project.doc.places_tiles() {
            tolerance_field(ui, &mut self.tolerance);
        }
        crate::widgets::check_box(ui, &mut self.connected, t!("select.connected"))
            .on_hover_text(t!("select.connected.hint"));
    }

    /// Dashes that move along the edges of what is selected.
    pub(super) fn paint_selection(&mut self, ui: &Ui, painter: &Painter) {
        let hides = self.hides_selection();
        let trying = match &self.dialog {
            Some(Dialog::ColorRange(dialog)) => dialog.preview(),
            _ => None,
        };
        let selection = trying.unwrap_or_else(|| self.project.doc.selection());
        let outline = &mut self.project.outline;
        let same = match (&outline.selection, selection) {
            (Some(a), Some(b)) => Arc::ptr_eq(a, b),
            (None, None) => true,
            _ => false,
        };
        if !same {
            outline.selection = selection.cloned();
            outline.lines = selection.map_or_else(Vec::new, |selection| selection.outline());
        }
        let Some(selection) = selection.filter(|_| !hides) else {
            return;
        };

        let corner = |(x, y): (i32, i32)| {
            let bounds = Bounds {
                x,
                y,
                ..Bounds::default()
            };
            self.project.canvas.screen_rect(bounds, self.canvas_rect).min
        };
        let area = self.canvas_rect.expand(1.0);
        let lines = |lines: &[[(i32, i32); 2]]| -> Vec<[Pos2; 2]> {
            let lines = lines.iter().map(|line| line.map(corner));
            let visible = lines.filter(|[a, b]| egui::Rect::from_two_pos(*a, *b).intersects(area));
            visible.map(|line| line.map(|pos| area.clamp(pos))).collect()
        };
        let mut visible = lines(&outline.lines);
        if visible.len() > MAX_LINES {
            visible = Selection::rect(selection.bounds())
                .map_or_else(Vec::new, |rect| lines(&rect.outline()));
        }

        let focused = ui.input(|i| i.focused);
        let phase = if focused {
            ui.ctx().request_repaint_after(Duration::from_millis(100));
            (ui.input(|i| i.time) * 10.0) % f64::from(2.0 * DASH)
        } else {
            0.0
        };
        for [a, b] in visible {
            painter.line_segment([a, b], Stroke::new(1.0, Color32::BLACK));
            // Counted from the corner of the window, so lines continue each
            // other around corners.
            let flat = a.y == b.y;
            let (start, end, other) = if flat { (a.x, b.x, a.y) } else { (a.y, b.y, a.x) };
            let shift = other - phase as f32;
            let mut dash = ((start + shift) / (2.0 * DASH)).floor() * 2.0 * DASH - shift;
            while dash < end {
                let (from, to) = (dash.max(start), (dash + DASH).min(end));
                if from < to {
                    let ends = [from, to].map(|at| if flat { pos2(at, other) } else { pos2(other, at) });
                    painter.line_segment(ends, Stroke::new(1.0, Color32::WHITE));
                }
                dash += 2.0 * DASH;
            }
        }
    }

    // The clipboard.

    pub(super) fn copy(&mut self) {
        if let Some(clip) = self.project.doc.copy() {
            self.keep_clip(clip);
        }
    }

    /// Copies what is visible, whatever layer it is on.
    pub(super) fn copy_merged(&mut self) {
        match self.project.doc.copy_merged() {
            Some(clip) => self.keep_clip(clip),
            None => self.message(t!("select.nothing_visible").into()),
        }
    }

    /// Puts something copied on the clipboard.
    pub(super) fn keep_clip(&mut self, clip: Clip) {
        let image = clip.image_in_srgb();
        let size = [image.width() as usize, image.height() as usize];
        let pixels = image.pixels().as_flattened();
        self.ctx.copy_image(ColorImage::from_rgba_unmultiplied(size, pixels));
        self.clip = Some(clip);
        self.tile_picks.copied = None;
        self.files.forget_copied();
        self.timeline_clipboard.forget_copied();
        self.scripts.forget_copied();
        self.pasting = None;
    }

    pub(super) fn cut(&mut self) {
        if let Some(clip) = self.project.doc.cut() {
            self.keep_clip(clip);
        }
    }

    /// Asks the system for what is on the clipboard. [`Self::paste`] comes
    /// once it has answered.
    pub(super) fn request_paste(&self) {
        self.ctx.send_viewport_cmd(ViewportCommand::RequestPaste);
    }

    /// Everything that is on screen, even past the edges of the sprite.
    pub(super) fn pixels_in_view(&self) -> Bounds {
        let pixel_at = |pos| self.project.canvas.pixel_at(pos, self.canvas_rect);
        Bounds::around(pixel_at(self.canvas_rect.min), pixel_at(self.canvas_rect.max))
    }

    /// Pastes the image on the clipboard, or what was copied here last if that
    /// has something else.
    pub(super) fn paste(&mut self, image: Option<&ColorImage>) {
        let command = self.paste_command();
        self.end_drag();
        self.project.corners = None;
        self.rename = None;
        let known = image.is_none_or(|image| self.clip.as_ref().is_some_and(|clip| is_same(&clip.image_in_srgb(), image)));
        if !known {
            self.timeline_clipboard.forget_copied();
        }
        let for_tiles = self.tile_picks.picks.has_keys;
        let for_shelf = self.can_run_on_shelf(Command::Paste) == Some(true);
        if !self.can_run(command) || command == Command::Paste && !for_tiles && !for_shelf && self.paste_part() {
            return;
        }
        if let Some(image) = image.filter(|_| !known) {
            let [width, height] = image.resolution();
            if width == 0 || height == 0 {
                return;
            }
            if width.max(height) > MAX_SIZE as usize {
                return self.message(t!("select.copy_too_large", width = width, height = height, max_size = MAX_SIZE));
            }
            let pixels = image.pixels().iter().map(|pixel| pixel.to_srgba_unmultiplied());
            let image = Image::from_pixels(width as u32, height as u32, pixels.collect());
            self.clip = Some(Clip::from_image(image));
            self.tile_picks.copied = None;
        }
        let Some(clip) = &self.clip else {
            return;
        };
        if command == Command::PasteAsSprite {
            let sprite = clip.to_sprite();
            return self.add_unsaved(sprite, None);
        }
        if command == Command::PasteTiles || (command == Command::Paste && for_tiles) {
            return self.paste_tiles();
        }
        if command == Command::Paste && self.can_run_on_shelf(command) == Some(true) {
            let clip = clip.clone();
            return self.paste_on_shelf(&clip);
        }
        self.project.playback = None;
        if command == Command::PasteAsReference {
            let picture = clip.image_for(self.project.doc.sprite()).into_owned();
            self.project.doc.add_reference("", &picture);
            // The one that puts it into place.
            self.tool = Tool::Move;
            return self.ctx.request_repaint();
        }
        let view = self.pixels_in_view();
        if command == Command::PasteAsLayer {
            self.project.doc.paste_as_layer(clip, view);
        } else {
            self.project.doc.paste(clip, view);
        }
        // Ready for moving it into place.
        if !self.uses_selection() {
            self.tool = Tool::Marquee;
        }
        self.ctx.request_repaint();
    }
}

/// Whether an image from the clipboard is the one we put there. Systems may
/// round its colors.
pub(super) fn is_same(ours: &Image, theirs: &ColorImage) -> bool {
    let size = [ours.width() as usize, ours.height() as usize];
    let close = |ours: &Color, theirs: &Color32| {
        let (ours, theirs) = (color32(*ours).to_array(), theirs.to_array());
        ours.iter().zip(theirs).all(|(a, b)| a.abs_diff(b) <= 3)
    };
    theirs.resolution() == size && ours.pixels().iter().zip(theirs.pixels()).all(|(a, b)| close(a, b))
}
