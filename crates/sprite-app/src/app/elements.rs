//! Picking up connected artwork with the move tool, without a layer of its own.

use eframe::egui::{CursorIcon, Modifiers, Painter, PointerButton, Pos2, Ui};
use sprite_core::{Combine, Selection, Tiled};

use super::{App, Drag, Tool, moving::MoveTarget, theme};
use crate::canvas::Canvas;

/// Outlines with more lines than this are too busy to be of use.
const MAX_LINES: usize = 20_000;

/// A button held down before it is clear what it is for.
pub(super) struct ElementDrag {
    pos: Pos2,
    from: (i32, i32),
    /// Whether a click adds what is there, or takes it away. Dragging moves it.
    adds: bool,
}

/// What was under the pointer last. Finding it again takes a while for large ones.
pub(super) struct Pointed {
    place: Place,
    at: (i32, i32),
    element: Option<Selection>,
    lines: Vec<[(i32, i32); 2]>,
}

/// All that makes a difference to what is found at a pixel.
#[derive(PartialEq)]
struct Place {
    revision: u64,
    layer: usize,
    frame: usize,
    tiles: bool,
    tiled: Tiled,
}

impl App {
    /// Whether the tool goes for connected artwork. Reference pictures are moved
    /// as a whole, and so are layers with a borrowed tool.
    pub(super) fn picks_elements(&self) -> bool {
        self.tool == Tool::Move
            && self.move_target == MoveTarget::Element
            && self.borrowed.is_none()
            && self.project.doc.reference_area().is_none()
    }

    /// Whether the tool has a use for what is selected.
    pub(super) fn uses_selection(&self) -> bool {
        self.tool.selects() || self.picks_elements()
    }

    fn pointed_pixel(&self, pos: Pos2) -> (i32, i32) {
        self.project.doc.wrap_pixel(self.project.canvas.pixel_at(pos, self.canvas_rect))
    }

    /// Whether dragging from a position moves what is selected already.
    pub(super) fn is_on_selected(&self, pos: Pos2) -> bool {
        let (x, y) = self.pointed_pixel(pos);
        let doc = &self.project.doc;
        doc.can_draw() && doc.selection().is_some_and(|selection| selection.contains(x, y))
    }

    /// The layer to look for an element on. All that are selected together are on
    /// the same one.
    fn element_layer(&self, pos: Pos2, adds: bool) -> Option<usize> {
        let doc = &self.project.doc;
        if adds && doc.can_draw() && doc.selection().is_some() {
            return Some(doc.active_layer());
        }
        let (x, y) = self.pointed_pixel(pos);
        doc.sprite().layer_at(doc.active_frame(), x, y)
    }

    /// Whether the active layer has something at a position that is not selected.
    /// Picking that up comes before turning what is.
    pub(super) fn is_on_neighbor(&self, pos: Pos2) -> bool {
        let (x, y) = self.pointed_pixel(pos);
        let doc = &self.project.doc;
        let layer = doc.active_layer();
        self.picks_elements()
            && !self.is_on_selected(pos)
            && !doc.sprite().is_background(layer)
            && doc.sprite().has_artwork_at(layer, doc.active_frame(), x, y)
    }

    /// Selects an element and goes to its layer. Locked ones are left alone.
    fn select_element(&mut self, pos: Pos2, one_color: bool, adds: bool) {
        let layer = self.element_layer(pos, adds);
        if layer.is_some_and(|layer| self.project.doc.sprite().is_locked(layer)) {
            return;
        }
        let at = self.pointed_pixel(pos);
        let found = layer.and_then(|layer| Some((layer, self.project.doc.element(layer, at, one_color)?)));
        if adds && found.is_none() {
            return;
        }
        let how = match adds {
            true if self.is_on_selected(pos) => Combine::Subtract,
            true => Combine::Add,
            false => Combine::Replace,
        };
        if let Some((layer, _)) = &found
            && !self.selected_cels().layers().contains(layer)
        {
            self.go_to_layer(*layer);
        }
        let before = self.project.doc.selection().filter(|_| adds).cloned();
        let selection = Selection::combine(before.as_deref(), found.map(|(_, element)| element), how);
        self.project.doc.commit();
        self.project.doc.set_step_name(t!("elements.select"));
        self.project.doc.select(selection);
        self.project.doc.commit();
        self.name_steps_after_drag();
        let cels = self.selected_cels();
        self.project.doc.set_chosen_cels(cels);
    }

    /// Picks up what is at a position, unless it is selected already.
    fn pick_up(&mut self, pos: Pos2, modifiers: Modifiers) -> Drag {
        if !self.is_on_selected(pos) {
            self.select_element(pos, false, false);
        }
        let moving = if self.is_on_selected(pos) { self.move_drag(pos, modifiers.command, false) } else { None };
        moving.unwrap_or_else(|| self.wait_with(pos, false))
    }

    fn wait_with(&self, pos: Pos2, adds: bool) -> Drag {
        Drag::Element(ElementDrag { pos, from: self.cell_at(pos), adds })
    }

    /// Begins what the button does at a position. The handles come first.
    pub(super) fn start_element(&mut self, pos: Pos2, modifiers: Modifiers) -> Drag {
        self.project.playback = None;
        if let Some(drag) = self.grab_handle(pos) {
            return drag;
        }
        if modifiers.shift { self.wait_with(pos, true) } else { self.pick_up(pos, modifiers) }
    }

    /// Once the pointer has moved, Shift is for a straight line.
    pub(super) fn drag_element(&mut self, pos: Pos2) {
        if let Some(Drag::Element(ElementDrag { pos: start, from, adds: true })) = self.drag
            && self.cell_at(pos) != from
        {
            self.drag = Some(self.pick_up(start, Modifiers::NONE));
        }
    }

    /// Does what a click is for, if it was one. Returns whether that is settled.
    pub(super) fn finish_element(&mut self, ui: &Ui) -> bool {
        let double = ui.input(|i| i.pointer.button_double_clicked(PointerButton::Primary));
        match &self.drag {
            Some(Drag::Element(ElementDrag { pos, adds: true, .. })) => self.select_element(*pos, false, true),
            Some(Drag::Element(ElementDrag { pos, .. })) if double => self.select_element(*pos, true, false),
            Some(Drag::Move(drag)) if self.picks_elements() && !drag.has_moved() => {
                let start = drag.start();
                if double {
                    self.select_element(start, true, false);
                }
            }
            Some(Drag::Element(_)) => {}
            _ => return false,
        }
        true
    }

    pub(super) fn element_cursor(&self, pos: Pos2, modifiers: Modifiers) -> CursorIcon {
        if let Some(cursor) = self.handle_cursor(pos) {
            return cursor;
        }
        match &self.drag {
            Some(Drag::Move(_)) => return CursorIcon::Move,
            Some(_) => return CursorIcon::Default,
            None => {}
        }
        if self.is_on_selected(pos) && !modifiers.shift {
            return if modifiers.command { CursorIcon::Copy } else { CursorIcon::Move };
        }
        let doc = &self.project.doc;
        let (x, y) = self.pointed_pixel(pos);
        let painted = |layer: &usize| doc.sprite().has_artwork_at(*layer, doc.active_frame(), x, y);
        match self.element_layer(pos, modifiers.shift).filter(painted) {
            Some(layer) if doc.sprite().is_background(layer) => CursorIcon::Default,
            Some(layer) if doc.sprite().is_locked(layer) => CursorIcon::NotAllowed,
            Some(_) => CursorIcon::Move,
            None => CursorIcon::Default,
        }
    }

    /// Draws a line around what a click would select.
    pub(super) fn paint_element(&mut self, painter: &Painter, pos: Pos2, modifiers: Modifiers) {
        let busy = self.drag.is_some() || self.project.playback.is_some() || self.handle_cursor(pos).is_some();
        if busy || self.is_on_selected(pos) {
            return;
        }
        let doc = &self.project.doc;
        let layer = self.element_layer(pos, modifiers.shift).filter(|layer| !doc.sprite().is_locked(*layer));
        let Some(layer) = layer else {
            return;
        };
        let at = self.pointed_pixel(pos);
        let place = Place {
            revision: doc.revision(),
            layer,
            frame: doc.active_frame(),
            tiles: doc.tile_mode(),
            tiled: doc.tiled(),
        };
        let known = self.project.pointed.take().filter(|known| {
            let inside = known.element.as_ref().is_some_and(|element| element.contains(at.0, at.1));
            known.place == place && (inside || known.at == at)
        });
        let pointed = known.unwrap_or_else(|| {
            let element = doc.element(layer, at, false);
            let mut lines = element.as_ref().map_or_else(Vec::new, Selection::outline);
            if lines.len() > MAX_LINES {
                let around = element.as_ref().and_then(|element| Selection::rect(element.bounds()));
                lines = around.map_or_else(Vec::new, |around| around.outline());
            }
            Pointed { place, at, element, lines }
        });
        // It may be a repetition that the pointer is on.
        let on_canvas = self.project.canvas.pixel_at(pos, self.canvas_rect);
        let (x, y) = (on_canvas.0 - at.0, on_canvas.1 - at.1);
        let lines: Vec<_> = pointed.lines.iter().map(|line| line.map(|(a, b)| (a + x, b + y))).collect();
        let canvas: &Canvas = &self.project.canvas;
        canvas.paint_brush(painter, self.canvas_rect, &lines, Some(theme::colors().accent));
        self.project.pointed = Some(pointed);
    }
}
