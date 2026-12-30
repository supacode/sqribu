//! Moving the artwork of whole layers, with the move tool or by holding a key
//! with any other.

use eframe::egui::{Align, CursorIcon, Layout, Modifiers, Pos2, Ui, vec2};
use sprite_core::{Bounds, Grid, Shift};

use serde::{Deserialize, Serialize};

use super::{App, Drag, GAP, Tool, tool_hint};
use crate::widgets::choices;

/// What the move tool goes for.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(super) enum MoveTarget {
    #[default]
    ActiveLayer,
    /// The one whose artwork is clicked.
    ClickedLayer,
    /// Connected artwork, whatever layer it is on.
    Element,
}

impl MoveTarget {
    const ALL: [Self; 3] = [Self::ActiveLayer, Self::ClickedLayer, Self::Element];

    fn name(self) -> &'static str {
        match self {
            Self::ActiveLayer => "Active layer",
            Self::ClickedLayer => "Clicked layer",
            Self::Element => "Element",
        }
    }
}

/// Artwork being moved.
pub(super) struct ShiftDrag {
    shift: Shift,
    from: (i32, i32),
    /// How far the pointer has gone.
    wanted: (i32, i32),
    /// How far it is by now.
    pub(super) by: (i32, i32),
    /// The layer that was pressed on, if it matters which one that is.
    layer: Option<usize>,
}

impl ShiftDrag {
    /// Where the artwork is by now, if that is somewhere else.
    pub(super) fn moved_bounds(&self) -> Option<Bounds> {
        (self.by != (0, 0)).then(|| self.shift.bounds(self.by))
    }
}

/// Keeps to the longer one of two directions.
pub(super) fn straight((x, y): (i32, i32)) -> (i32, i32) {
    if x.abs() < y.abs() { (0, y) } else { (x, 0) }
}

impl App {
    /// Whether dragging from a position moves artwork. With a selection tool,
    /// what is selected comes first.
    fn moves_artwork(&self, pos: Pos2, modifiers: Modifiers) -> bool {
        if modifiers.alt || self.brushes.taking || self.project.corners.is_some() || self.project.typing.is_some() {
            return false;
        }
        if self.tool == Tool::Move && !self.picks_elements() {
            return true;
        }
        let selected = self.uses_selection() && (self.would_move(pos, modifiers) || self.handle_cursor(pos).is_some());
        modifiers.command && !modifiers.shift && !selected
    }

    /// The layer whose artwork is at a position, if clicking there selects it.
    fn layer_to_select(&self, pos: Pos2, modifiers: Modifiers) -> Option<usize> {
        let active = self.move_target != MoveTarget::ClickedLayer;
        if self.tool == Tool::Move && active && !modifiers.command && self.borrowed.is_none() {
            return None;
        }
        let doc = &self.project.doc;
        let (x, y) = doc.wrap_pixel(self.project.canvas.pixel_at(pos, self.canvas_rect));
        doc.sprite().layer_at(doc.active_frame(), x, y)
    }

    /// The layer to go to before moving it. Several selected ones are moved by any
    /// of them.
    fn layer_to_move(&self, pos: Pos2, modifiers: Modifiers) -> Option<usize> {
        let found = self.layer_to_select(pos, modifiers)?;
        (!self.selected_cels().layers().contains(&found)).then_some(found)
    }

    /// If nothing was moved in the end, that was a click. It selects only the one
    /// layer.
    pub(super) fn finish_moving(&mut self) {
        if let Some(Drag::Artwork(ShiftDrag { wanted: (0, 0), layer: Some(layer), .. })) = self.drag
            && self.selected_layers().len() > 1
        {
            self.select_layers(vec![layer], layer, layer);
        }
    }

    /// Begins moving artwork, if that is what a button does at a position.
    pub(super) fn start_moving(&mut self, pos: Pos2, modifiers: Modifiers) -> bool {
        if !self.moves_artwork(pos, modifiers) {
            return false;
        }
        self.project.playback = None;
        let clicked = self.layer_to_select(pos, modifiers);
        if let Some(layer) = self.layer_to_move(pos, modifiers) {
            self.go_to_layer(layer);
        }
        let from = self.project.canvas.pixel_at(pos, self.canvas_rect);
        let range = self.selected_cels();
        let shift = self.project.doc.grab(&range);
        self.drag = shift.map(|shift| Drag::Artwork(ShiftDrag { shift, from, wanted: (0, 0), by: (0, 0), layer: clicked }));
        true
    }

    pub(super) fn drag_artwork(&mut self, drag: &mut ShiftDrag, to: (i32, i32), even: bool) {
        let by = (to.0 - drag.from.0, to.1 - drag.from.1);
        let by = if even { straight(by) } else { by };
        // By whole cells, as what is moved need not have a corner on the grid.
        let whole = |grid: Grid| Grid { x: 0, y: 0, ..grid }.closest(by);
        let by = self.snap_grid().map_or(by, whole);
        if by != drag.wanted {
            drag.wanted = by;
            drag.by = self.project.doc.shift(&drag.shift, by);
        }
    }

    /// Moves artwork by a number of pixels, or at least by one tile, as one step.
    pub(super) fn nudge_artwork(&mut self, by: (i32, i32)) {
        let range = self.selected_cels();
        if let Some(shift) = self.project.doc.grab(&range) {
            self.project.doc.shift(&shift, shift.at_least_a_step(by));
            self.project.doc.commit();
        }
    }

    /// The pointer over the canvas while it can move artwork.
    pub(super) fn move_cursor(&self, pos: Pos2, modifiers: Modifiers) -> Option<CursorIcon> {
        match &self.drag {
            Some(Drag::Artwork(_)) => return Some(CursorIcon::Move),
            Some(_) => return None,
            None => {}
        }
        if !self.moves_artwork(pos, modifiers) {
            return None;
        }
        let doc = &self.project.doc;
        let goes = match self.layer_to_move(pos, modifiers) {
            Some(layer) => !doc.sprite().is_locked(layer) && !doc.sprite().is_background(layer),
            None => doc.can_shift(&self.selected_cels()),
        };
        Some(if goes { CursorIcon::Move } else { CursorIcon::NotAllowed })
    }

    pub(super) fn move_options(&mut self, ui: &mut Ui) {
        ui.allocate_ui_with_layout(vec2(306.0, 30.0), Layout::left_to_right(Align::Center), |ui| {
            ui.set_width(306.0);
            let selected = MoveTarget::ALL.iter().position(|target| *target == self.move_target);
            if let Some(chosen) = choices(ui, &MoveTarget::ALL.map(MoveTarget::name), selected, 6.0) {
                self.move_target = MoveTarget::ALL[chosen];
            }
        });
        ui.add_space(GAP);
        let key = if cfg!(target_os = "macos") { "Cmd" } else { "Ctrl" };
        if self.project.doc.reference_area().is_some() {
            tool_hint(ui, "Drag the picture to move it, and its corners to scale it. Shift stretches, Alt keeps the middle");
            return;
        }
        if self.picks_elements() {
            if self.has_selection_numbers() {
                return self.selection_numbers_in_bar(ui);
            }
            tool_hint(ui, "Click a stroke or shape, or drag it right away. Shift-click for several, double-click for one color");
            return;
        }
        tool_hint(ui, &format!("Drag artwork, with Shift in a straight line. {key} click selects its layer with any tool"));
    }
}
