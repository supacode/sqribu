//! The lines over the canvas, and keeping to them.

use eframe::egui::{
    self, Align2, Color32, DragValue, Popup, PopupCloseBehavior, Pos2, Sense, Ui, vec2,
};
use egui_phosphor::regular as icon;
use serde::{Deserialize, Serialize};
use sqb_core::{Color, FillOptions, Grid, LABEL_COLORS, MAX_SIZE};

use super::{App, Command, Tool, theme};
use crate::{canvas::GridLines, shown};
use crate::widgets::{color32, divider, numbers, slider, swatch, switch_row, toggle_button};

const WIDTH: f32 = 236.0;
const SWATCH: f32 = 22.0;

/// How lines look.
#[derive(Clone, Copy, Serialize, Deserialize)]
pub(super) struct Lines {
    pub(super) on: bool,
    pub(super) color: Color,
    pub(super) percent: u8,
}

impl Lines {
    fn color(self) -> Color32 {
        color32(self.color).gamma_multiply(f32::from(self.percent) / 100.0)
    }
}

/// What is the same for all sprites. Each has a grid of its own.
#[derive(Clone, Copy, Serialize, Deserialize)]
pub(super) struct GridView {
    pub(super) grid: Lines,
    pub(super) pixels: Lines,
    pub(super) snap: bool,
}

impl Default for GridView {
    fn default() -> Self {
        Self {
            grid: Lines { on: false, color: [90, 150, 255, 255], percent: 70 },
            pixels: Lines { on: true, color: [0, 0, 0, 255], percent: 19 },
            snap: false,
        }
    }
}

impl App {
    /// The lines to draw between cells. Those between tiles always show.
    pub(super) fn grid_lines(&self) -> Option<GridLines> {
        let tiles = self.project.doc.active_tileset().is_some();
        let lines = self.grid_view.grid;
        let color = match (lines.on, tiles) {
            (true, _) => lines.color(),
            (false, true) => theme::colors().tile_grid,
            (false, false) => return None,
        };
        Some(GridLines { grid: self.project.doc.layer_grid(), color })
    }

    pub(super) fn pixel_lines(&self) -> Option<Color32> {
        self.grid_view.pixels.on.then(|| self.grid_view.pixels.color())
    }

    /// What drawing and selecting keeps to, if anything. Tiles do so anyway.
    pub(super) fn snap_grid(&self) -> Option<Grid> {
        let doc = &self.project.doc;
        (self.grid_view.snap && !doc.places_tiles()).then(|| doc.layer_grid())
    }

    /// The grid only stops what is filled while it can be seen.
    pub(super) fn stopping(&self, fill: &FillOptions) -> FillOptions {
        FillOptions { stop_at_grid: fill.stop_at_grid && self.grid_lines().is_some(), ..*fill }
    }

    /// What a brush step at a screen position covers: a pixel, or a tile. Tools that
    /// draw from point to point go to the closest place on the grid, with the
    /// corner of the brush on it.
    pub(super) fn cell_at(&self, pos: Pos2) -> (i32, i32) {
        let doc = &self.project.doc;
        let pixel = self.project.canvas.pixel_at(pos, self.canvas_rect);
        let to_points = matches!(
            self.tool,
            Tool::Pencil
                | Tool::Eraser
                | Tool::Blur
                | Tool::Jumble
                | Tool::Line
                | Tool::Curve
                | Tool::Contour
                | Tool::Polygon
                | Tool::Gradient
                | Tool::Text
                | Tool::PolygonLasso
        );
        let Some(grid) = self.snap_grid().filter(|_| to_points) else {
            return doc.cell_at(pixel);
        };
        let brush = match self.custom_brush() {
            _ if !self.uses_brush() => (1, 1),
            Some(custom) => custom.size(),
            None => (self.brush_size, self.brush_size),
        };
        let corner = grid.closest((pixel.0 - brush.0 / 2, pixel.1 - brush.1 / 2));
        // The line along the edge is already outside.
        let inside = |corner: i32, at: i32, brush: i32, size: u32| {
            let size = size as i32;
            let within = (0..size).contains(&at) && brush <= size;
            if within { corner.clamp(0, size - brush) } else { corner }
        };
        let sprite = doc.sprite();
        (
            inside(corner.0, pixel.0, brush.0, sprite.width()) + brush.0 / 2,
            inside(corner.1, pixel.1, brush.1, sprite.height()) + brush.1 / 2,
        )
    }

    /// Selects the cell of the grid, or the tile, at a screen position.
    pub(super) fn select_cell(&mut self, pos: Pos2) {
        let doc = &self.project.doc;
        let at = doc.wrap_pixel(self.project.canvas.pixel_at(pos, self.canvas_rect));
        let new = if doc.places_tiles() {
            let cell = doc.cell_at(at);
            doc.rectangle(cell, cell)
        } else {
            doc.grid_cell(at)
        };
        self.add_selection(new);
    }

    /// Makes the grid as large as what is selected, and shows it.
    pub(super) fn use_selection_as_grid(&mut self) {
        if let Some(bounds) = self.project.doc.selection().map(|selection| selection.bounds()) {
            let sqb_core::Bounds { x, y, width, height } = bounds;
            let Grid { isometric, .. } = self.project.doc.sprite().grid();
            self.project.doc.set_grid(Grid { x, y, width, height, isometric });
            self.project.doc.commit();
            self.grid_view.grid.on = true;
        }
    }

    pub(super) fn grid_button(&mut self, ui: &mut Ui) {
        let on = self.grid_view.grid.on || self.grid_view.snap;
        let button = toggle_button(ui, icon::HASH_STRAIGHT, t!("grid.title"), "", on, true);
        Popup::from_toggle_button_response(&button)
            .frame(theme::floating(12, 12))
            .close_behavior(PopupCloseBehavior::CloseOnClickOutside)
            .show(|ui| {
                ui.set_width(WIDTH);
                ui.spacing_mut().item_spacing.y = 6.0;
                self.grid_settings(ui);
            });
    }

    fn grid_settings(&mut self, ui: &mut Ui) {
        let (rect, _) = ui.allocate_exact_size(vec2(WIDTH, 24.0), Sense::hover());
        let (font, color) = (theme::semibold(13.0), theme::colors().text);
        ui.painter().text(rect.left_center(), Align2::LEFT_CENTER, t!("grid.title"), font, color);
        self.grid_rows(ui);
    }

    pub(super) fn grid_rows(&mut self, ui: &mut Ui) {
        let hint = self.hint(ui.ctx(), Command::ToggleGrid);
        switch_row(ui, &mut self.grid_view.grid.on, t!("grid.show")).on_hover_text(hint);
        let hint = self.hint(ui.ctx(), Command::ToggleSnap);
        switch_row(ui, &mut self.grid_view.snap, t!("grid.snap")).on_hover_text(hint);
        // Each sprite has its own.
        if !self.shows_start_page() {
            self.grid_size_rows(ui);
        }
        let drawing = self.primary();
        line_settings(ui, &mut self.grid_view.grid, drawing, t!("grid.title"));

        divider(ui);
        ui.add_space(-6.0);
        let hint = self.hint(ui.ctx(), Command::TogglePixelGrid);
        switch_row(ui, &mut self.grid_view.pixels.on, t!("grid.pixel_grid.label")).on_hover_text(hint);
        line_settings(ui, &mut self.grid_view.pixels, drawing, t!("grid.pixel_grid"));
    }

    fn grid_size_rows(&mut self, ui: &mut Ui) {
        let before = self.project.doc.sprite().grid();
        let mut grid = before;
        let (most, sizes) = (MAX_SIZE as i32, 1..=MAX_SIZE as i32);
        numbers(ui, &mut [
            ("X", &mut grid.x, -most..=most),
            ("Y", &mut grid.y, -most..=most),
            (t!("grid.width"), &mut grid.width, sizes.clone()),
            (t!("grid.height"), &mut grid.height, sizes),
        ]);
        switch_row(ui, &mut grid.isometric, t!("grid.isometric")).on_hover_text(t!("grid.isometric.hint"));
        if grid.isometric && !before.isometric && grid.width == grid.height {
            grid.width = (2 * grid.width).min(most);
        }
        if grid != before {
            self.project.doc.set_grid(grid);
            // Whoever changes it wants to see it.
            self.grid_view.grid.on = true;
        }
        let selected = self.project.doc.selection().is_some();
        let button = egui::Button::new(t!("grid.use_selection"));
        if ui.add_enabled_ui(selected, |ui| ui.add_sized(vec2(ui.available_width(), 30.0), button)).inner.clicked() {
            self.use_selection_as_grid();
        }
        if self.project.doc.active_tileset().is_some() {
            ui.colored_label(theme::colors().muted, t!("grid.tile_size.hint"));
        }
    }
}

/// The color and opacity of lines. `drawing` is one more color to choose.
fn line_settings(ui: &mut Ui, lines: &mut Lines, drawing: Color, name: &str) {
    let mut colors = vec![[0, 0, 0, 255], [255, 255, 255, 255]];
    colors.extend(LABEL_COLORS.iter().take(5));
    for other in [lines.color, [drawing[0], drawing[1], drawing[2], 255]] {
        if !colors.contains(&other) {
            colors.push(other);
        }
    }
    ui.push_id(name, |ui| {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            for color in colors {
                if shown::as_interface(|| swatch(ui, color, SWATCH, color == lines.color, Sense::click())).clicked() {
                    lines.color = color;
                    lines.on = true;
                }
            }
        });
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            let label = ui.colored_label(theme::colors().muted, t!("grid.opacity", name = name)).id;
            let layout = egui::Layout::right_to_left(egui::Align::Center);
            ui.with_layout(layout, |ui| {
                let field = DragValue::new(&mut lines.percent).range(5..=100).suffix("%");
                ui.add_sized([48.0, 28.0], field).labelled_by(label);
                ui.spacing_mut().slider_width = ui.available_width();
                slider(ui, egui::Slider::new(&mut lines.percent, 5..=100).show_value(false)).labelled_by(label);
            });
        });
    });
}
