//! What the canvas shows besides the sprite.

use eframe::egui::{Painter, Rect, Stroke, StrokeKind};
use egui_phosphor::regular as icon;
use serde::{Deserialize, Serialize};
use sprite_core::Area;

use super::{App, Command, Dialog, Drag, checkerboard::Board, menu::Menu, theme};

/// The settings, in a form that is kept between runs.
#[derive(Clone, Copy, Serialize, Deserialize)]
#[serde(default)]
pub(super) struct Display {
    /// Whether slices show with every tool, instead of only with their own.
    pub(super) slices: bool,
    /// Whether there is a line around the artwork of the active cel.
    pub(super) artwork: bool,
    /// Whether there is one around what is selected.
    pub(super) selection: bool,
    /// Whether a layer flashes when it gets selected.
    pub(super) flash: bool,
    /// Whether pixels are mixed when there are too many of them for the screen.
    pub(super) smooth: bool,
    /// Behind the sprite, on the canvas and in the preview.
    pub(super) canvas: Board,
    pub(super) preview: Board,
}

impl Default for Display {
    fn default() -> Self {
        Self {
            slices: false,
            artwork: false,
            selection: true,
            flash: false,
            smooth: true,
            canvas: Board::CANVAS,
            preview: Board::PREVIEW,
        }
    }
}

/// Where the artwork of a cel is, kept until something changes.
pub(super) struct ArtworkEdges {
    /// The layer, the frame, and where the picture is in memory.
    cel: (usize, usize, usize),
    area: Option<Area>,
}

impl App {
    pub(super) fn show_menu_items(&self, menu: &mut Menu) {
        let mut show = Menu::default();
        self.check_item(&mut show, self.display.artwork, Command::ToggleArtworkEdges);
        self.check_item(&mut show, self.display.selection, Command::ToggleSelectionEdges);
        self.check_item(&mut show, self.display.slices, Command::ToggleSlices);
        self.check_item(&mut show, self.display.flash, Command::ToggleFlash);
        show.separator();
        self.check_item(&mut show, self.display.smooth, Command::ToggleSmooth);
        self.item(&mut show, Command::Checkerboard);
        menu.submenu(icon::EYE, "Show on Canvas", show);
    }

    /// Whether to leave out the line around what is selected. While something is
    /// being selected it always shows.
    pub(super) fn hides_selection(&self) -> bool {
        let selecting = matches!(self.drag, Some(Drag::Select(_))) || matches!(self.dialog, Some(Dialog::ColorRange(_)));
        !self.display.selection && !selecting
    }

    /// Draws a line around the artwork of the active cel. It would only be in the
    /// way while that is changing.
    pub(super) fn paint_artwork_edges(&mut self, painter: &Painter) {
        let busy = !matches!(self.drag, None | Some(Drag::Pan | Drag::Undecided(_)));
        if !self.display.artwork || busy {
            return;
        }
        let doc = &self.project.doc;
        let (layer, frame) = (doc.active_layer(), doc.active_frame());
        let sprite = doc.sprite();
        let cel = (layer, frame, std::ptr::from_ref(sprite.layers()[layer].cel(frame)).addr());
        let known = self.project.edges.take().filter(|edges| edges.cel == cel);
        let edges = known.unwrap_or_else(|| ArtworkEdges { cel, area: sprite.cel_area(layer, frame) });
        if let Some(Area { x, y, width, height }) = edges.area {
            let place = |x, y| self.project.canvas.screen_position((x, y), self.canvas_rect);
            let rect = Rect::from_min_max(place(x, y), place(x + width, y + height));
            painter.rect_stroke(rect, 0.0, Stroke::new(1.0, theme::ACCENT), StrokeKind::Outside);
        }
        self.project.edges = Some(edges);
    }
}
