//! What the canvas shows besides the sprite.

use eframe::egui::{Align, Color32, FontId, Painter, Rect, Stroke, StrokeKind, text::LayoutJob, vec2};
use egui_phosphor::regular as icon;
use serde::{Deserialize, Serialize};
use sprite_core::{Area, Tile};

use super::{App, Command, Dialog, Drag, brush_preview::BrushPreview, checkerboard::Board, cursor::Cursor, extensions::Place, menu::Menu, second_view::ViewSide, theme};

/// The font size of the numbers on tiles.
const NUMBER_SIZE: f32 = 11.0;

/// The settings, in a form that is kept between runs.
#[derive(Clone, Copy, Serialize, Deserialize)]
#[serde(default)]
pub(super) struct Display {
    /// Whether slices show with every tool, instead of only with their own.
    pub(super) slices: bool,
    /// Whether the tiles of the active layer have their numbers on them.
    pub(super) tile_numbers: bool,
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
    pub(super) brush_preview: BrushPreview,
    pub(super) cursor: Cursor,
    /// Whether there are distances and other lines while something is moved.
    pub(super) guides: bool,
    pub(super) scroll_bars: bool,
    /// Whether the view moves when something is dragged past an edge.
    pub(super) edge_scroll: bool,
}

impl Default for Display {
    fn default() -> Self {
        Self {
            slices: false,
            tile_numbers: false,
            artwork: false,
            selection: true,
            flash: false,
            smooth: true,
            canvas: Board::CANVAS,
            preview: Board::PREVIEW,
            brush_preview: BrushPreview::default(),
            cursor: Cursor::default(),
            guides: true,
            scroll_bars: true,
            edge_scroll: true,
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
        self.check_item(&mut show, self.display.guides, Command::ToggleGuides);
        self.check_item(&mut show, self.display.flash, Command::ToggleFlash);
        self.check_item(&mut show, self.display.tile_numbers, Command::ToggleTileNumbers);
        show.separator();
        self.check_item(&mut show, self.display.smooth, Command::ToggleSmooth);
        self.item(&mut show, Command::Checkerboard);
        show.separator();
        for side in [ViewSide::Beside, ViewSide::Below] {
            self.check_item(&mut show, self.has_second_view(side), Command::ToggleSecondView(side));
        }
        self.item(&mut show, Command::DuplicateView);
        self.added_items(&mut show, Place::Canvas);
        menu.submenu(icon::EYE, t!("display.show_on_canvas"), show);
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
            painter.rect_stroke(rect, 0.0, Stroke::new(1.0, theme::colors().accent), StrokeKind::Outside);
        }
        self.project.edges = Some(edges);
    }

    /// Writes on the tiles of the active layer which ones they are, and below that
    /// how they are flipped, as far as there is room.
    pub(super) fn paint_tile_numbers(&self, painter: &Painter) {
        let doc = &self.project.doc;
        let (sprite, layer) = (doc.sprite(), doc.active_layer());
        let Some(tileset) = doc.active_tileset().filter(|_| self.display.tile_numbers && sprite.is_visible(layer)) else {
            return;
        };
        let set = &sprite.tilesets()[tileset];
        let (width, height) = (set.tile_width() as i32, set.tile_height() as i32);
        let place = |x: i32, y: i32| self.project.canvas.screen_position(((x * width).into(), (y * height).into()), self.canvas_rect);
        let cell = place(1, 1) - place(0, 0);
        if cell.y < NUMBER_SIZE + 4.0 {
            return;
        }
        // Only what can be seen.
        let first = self.project.canvas.pixel_at(self.canvas_rect.min, self.canvas_rect);
        let last = self.project.canvas.pixel_at(self.canvas_rect.max, self.canvas_rect);
        let cel = doc.active_cel();
        let columns = (first.0.div_euclid(width)).max(0)..(last.0.div_euclid(width) + 1).min(cel.width() as i32);
        for row in (first.1.div_euclid(height)).max(0)..(last.1.div_euclid(height) + 1).min(cel.height() as i32) {
            for column in columns.clone() {
                let tile = cel.get(column, row).map_or(Tile::EMPTY, Tile::from_pixel);
                if tile == Tile::EMPTY {
                    continue;
                }
                let mut text = set.number(tile.index.into()).to_string();
                let flips = [(tile.flip_x, 'X'), (tile.flip_y, 'Y'), (tile.swap_axes, 'D')];
                let flips: String = flips.iter().filter(|(on, _)| *on).map(|(_, name)| name).collect();
                if !flips.is_empty() && cell.y >= 2.0 * NUMBER_SIZE + 6.0 {
                    text = format!("{text}\n{flips}");
                }
                let job = LayoutJob { halign: Align::Center, ..LayoutJob::simple(text, FontId::proportional(NUMBER_SIZE), Color32::WHITE, f32::INFINITY) };
                let text = painter.layout_job(job);
                let area = Rect::from_center_size(place(column, row) + cell / 2.0, text.size() + vec2(6.0, 2.0));
                if area.width() <= cell.x {
                    painter.rect_filled(area, 3.0, Color32::from_black_alpha(170));
                    painter.galley(area.center_top() + vec2(0.0, 1.0), text, Color32::WHITE);
                }
            }
        }
    }
}
