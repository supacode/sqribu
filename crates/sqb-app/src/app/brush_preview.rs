//! What the canvas shows of a brush before it is used.

use eframe::egui::{Modifiers, Pos2, Ui};
use serde::{Deserialize, Serialize};
use sqb_core::{Pixel, TRANSPARENT, Trial};

use super::{App, Levels, Tool, menu::Menu};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(super) enum BrushPreview {
    Nothing,
    Edges,
    /// What a click would leave behind. That would only be confusing for tools
    /// that take something away, so they have edges.
    Result,
    #[default]
    Both,
}

impl BrushPreview {
    const ALL: [Self; 4] = [Self::Nothing, Self::Edges, Self::Result, Self::Both];

    fn name(self) -> &'static str {
        match self {
            Self::Nothing => t!("brush_preview.nothing"),
            Self::Edges => t!("brush_preview.edges"),
            Self::Result => t!("brush_preview.result"),
            Self::Both => t!("brush_preview.both"),
        }
    }
}

impl App {
    /// Whether a click fills one place, instead of using the brush. `None` if it
    /// does something else.
    fn click_fills(&self) -> Option<bool> {
        match self.tool {
            Tool::Pencil | Tool::Eraser | Tool::Line | Tool::Curve | Tool::Rectangle | Tool::Ellipse => Some(false),
            Tool::Blur | Tool::Jumble => (!self.project.doc.places_tiles()).then_some(false),
            Tool::Contour | Tool::Polygon => Some(self.fill_polygons),
            Tool::IsometricBox => Some(self.boxes.filled),
            Tool::Fill | Tool::FilledRectangle | Tool::FilledEllipse => Some(true),
            _ => None,
        }
    }

    fn clicked_pixel(&self) -> Pixel {
        if self.tool == Tool::Eraser { TRANSPARENT } else { self.pixel(false) }
    }

    /// Whether it takes something away, or only changes what is there.
    fn takes_away(&self) -> bool {
        self.tool.mixes() || (self.clicked_pixel()[3] == 0 && !self.has_own_colors(false))
    }

    /// What a click at a screen position would do, if that is to be shown.
    pub(super) fn brush_trial(&self, pos: Pos2, modifiers: Modifiers) -> Option<Trial> {
        match self.display.brush_preview {
            BrushPreview::Nothing | BrushPreview::Edges => return None,
            BrushPreview::Result if self.takes_away() => return None,
            _ => {}
        }
        let fills = self.click_fills()?;
        let project = &self.project;
        let busy = self.drag.is_some()
            || self.brushes.taking
            || project.playback.is_some()
            || project.corners.is_some()
            || project.typing.is_some()
            || self.axis_at(pos).is_some()
            || self.reference_cursor(pos).is_some()
            || self.move_cursor(pos, modifiers).is_some();
        if busy || !project.doc.can_draw() {
            return None;
        }
        let cell = self.cell_at(pos);
        let level = if self.line_to(cell, modifiers).is_some() { Levels::USUAL } else { Levels::STILL };
        let paint = self.paint(self.clicked_pixel(), false);
        Some(project.doc.try_brush(self.ink_for(false), self.dab(cell, level), &paint, fills))
    }

    /// Whether to draw lines around what the brush covers.
    pub(super) fn shows_brush_edges(&self, tried: bool) -> bool {
        match self.display.brush_preview {
            BrushPreview::Nothing => false,
            BrushPreview::Edges | BrushPreview::Both => true,
            BrushPreview::Result => {
                let waiting = self.drag.is_none() && !tried;
                waiting || self.takes_away() || self.click_fills().is_none()
            }
        }
    }

    pub(super) fn brush_preview_row(&mut self, ui: &mut Ui) {
        let mut menu = Menu::default();
        for (place, choice) in BrushPreview::ALL.iter().enumerate() {
            menu.choice(choice.name(), *choice == self.display.brush_preview, place);
        }
        if let Some(place) = self.choice_row(ui, t!("brush_preview.title"), menu) {
            self.display.brush_preview = BrushPreview::ALL[place];
        }
    }
}
