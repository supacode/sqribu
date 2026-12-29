//! The tools that only change what can be seen of the sprite: zooming and
//! panning.

use eframe::egui::{Button, CursorIcon, Modifiers, Pos2, Ui, vec2};

use super::{App, Drag, GAP, Tool, tool_hint};
use crate::canvas::next_zoom;

/// How far the pointer goes to the side for one level of the zoom.
const STEP: f32 = 16.0;
/// Up to there, it is still a click.
const CLICK: f32 = 6.0;

pub(super) struct ZoomDrag {
    from: Pos2,
    /// What the zoom was at the start.
    zoom: f32,
    /// How many levels away from that it is.
    steps: i32,
    /// Whether a click makes everything smaller.
    out: bool,
    moved: bool,
}

impl App {
    /// Whether Alt picks a color, instead of what the tool needs it for.
    pub(super) fn alt_picks(&self) -> bool {
        !self.tool.selects() && self.tool != Tool::Zoom
    }

    /// Begins to zoom or pan, if that is what the tool is for.
    pub(super) fn start_viewing(&self, pos: Pos2, secondary: bool, modifiers: Modifiers) -> Option<Drag> {
        match self.tool {
            Tool::Zoom => Some(Drag::Zoom(ZoomDrag {
                from: pos,
                zoom: self.project.canvas.zoom(),
                steps: 0,
                out: secondary || modifiers.alt,
                moved: false,
            })),
            Tool::Hand if !modifiers.alt => Some(Drag::Pan),
            _ => None,
        }
    }

    /// Dragging to the right zooms in and to the left zooms out, around where it
    /// started.
    pub(super) fn drag_zoom(&mut self, drag: &mut ZoomDrag, pos: Pos2) {
        drag.moved |= drag.from.distance(pos) > CLICK;
        let steps = ((pos.x - drag.from.x) / STEP) as i32;
        if steps == drag.steps {
            return;
        }
        drag.steps = steps;
        let zoom = (0..steps.abs()).fold(drag.zoom, |zoom, _| next_zoom(zoom, steps > 0).unwrap_or(zoom));
        let canvas = &mut self.project.canvas;
        canvas.zoom_by(zoom / canvas.zoom(), self.canvas_rect, drag.from);
    }

    /// Zooms by one level if it was a click.
    pub(super) fn finish_zooming(&mut self) {
        if let Some(Drag::Zoom(drag)) = &self.drag
            && !drag.moved
        {
            self.project.canvas.zoom_step(!drag.out, self.canvas_rect, drag.from);
        }
    }

    /// The pointer over the canvas with one of these tools, unless it picks a
    /// color.
    pub(super) fn view_cursor(&self, modifiers: Modifiers) -> Option<CursorIcon> {
        let out = match &self.drag {
            Some(Drag::Zoom(drag)) if drag.moved => drag.steps < 0,
            Some(Drag::Zoom(drag)) => drag.out,
            _ => modifiers.alt,
        };
        match self.tool {
            Tool::Zoom if out => Some(CursorIcon::ZoomOut),
            Tool::Zoom => Some(CursorIcon::ZoomIn),
            Tool::Hand if !modifiers.alt => Some(CursorIcon::Grab),
            _ => None,
        }
    }

    pub(super) fn view_options(&mut self, ui: &mut Ui) {
        ui.spacing_mut().item_spacing.x = 4.0;
        let button = |ui: &mut Ui, text: &str, width: f32, hint: &str| {
            ui.add_sized(vec2(width, 28.0), Button::new(text)).on_hover_text(hint).clicked()
        };
        if button(ui, "Actual size", 88.0, "One point of the screen for each pixel") {
            let canvas = &mut self.project.canvas;
            canvas.zoom_by(1.0 / canvas.zoom(), self.canvas_rect, self.canvas_rect.center());
        }
        if button(ui, "Fit", 48.0, "Shows all of the sprite") {
            self.project.canvas.fit();
        }
        ui.add_space(GAP);
        let hint = if self.tool == Tool::Zoom {
            "Click to zoom in, with Alt or the right button to zoom out. Or drag to the sides"
        } else {
            "Drag to move the view. Holding Space does that with any tool"
        };
        tool_hint(ui, hint);
    }
}
