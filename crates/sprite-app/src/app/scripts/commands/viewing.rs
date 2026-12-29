//! Commands about the view, the tools and the colors to draw with.

use eframe::egui::vec2;
use sprite_core::{Symmetry, Tiled, TilesetMode, Transform};

use super::{App, Command, Params, Section};
use crate::{
    app::{freehand::Freehand, inks::Kind, swatches::SwatchSize},
    color_picker::Selector,
};

impl App {
    /// How far the commands that move something go.
    pub(super) fn distance(&self, params: &Params) -> (i32, i32) {
        let grid = self.project.doc.sprite().grid();
        let view = self.pixels_in_view();
        let zoom = f64::from(self.project.canvas.zoom());
        let zoomed = |pixels: i32| (f64::from(pixels) * zoom) as i32;
        let unit = match params.text("units").as_deref() {
            Some("tile-width") => grid.width,
            Some("tile-height") => grid.height,
            Some("zoomed-pixel") => zoomed(1),
            Some("zoomed-tile-width") => zoomed(grid.width),
            Some("zoomed-tile-height") => zoomed(grid.height),
            Some("viewport-width") => view.width,
            Some("viewport-height") => view.height,
            _ => 1,
        };
        let by = params.whole("quantity").unwrap_or(0).max(0).saturating_mul(unit.max(1)).min(1 << 20);
        match params.text("direction").as_deref() {
            Some("right") => (by, 0),
            Some("up") => (0, -by),
            Some("down") => (0, by),
            _ => (-by, 0),
        }
    }

    /// Has the middle of the view show a place of the sprite.
    pub(in crate::app::scripts) fn center_view(&mut self, at: (f64, f64)) {
        let canvas = &mut self.project.canvas;
        let there = canvas.screen_position(at, self.canvas_rect);
        canvas.pan_by(self.canvas_rect.center() - there);
    }

    /// Zooms without moving what is at a place of the screen.
    pub(in crate::app::scripts) fn zoom_to(&mut self, zoom: f32, at: eframe::egui::Pos2) {
        if zoom.is_finite() && zoom > 0.0 {
            let canvas = &mut self.project.canvas;
            canvas.zoom_by(zoom / canvas.zoom(), self.canvas_rect, at);
        }
    }
}

/// Whether only the edges of the selection are to move.
pub(super) fn is_boundary(params: &Params) -> bool {
    params.text("target").as_deref() != Some("content")
}

pub(super) fn change_brush(app: &mut App, params: &Params) -> bool {
    let command = match params.text("change").as_deref() {
        Some("increment-size") => Command::LargerBrush,
        Some("decrement-size") => Command::SmallerBrush,
        Some("increment-angle") => Command::TurnBrush { clockwise: false },
        Some("decrement-angle") => Command::TurnBrush { clockwise: true },
        Some("flip-x") => Command::TransformBrush(Transform::FlipX),
        Some("flip-y") => Command::TransformBrush(Transform::FlipY),
        Some("flip-d") => {
            let flipped = app.try_command(Command::TransformBrush(Transform::Clockwise));
            return flipped && app.try_command(Command::TransformBrush(Transform::FlipX));
        }
        Some("rotate-90cw") => Command::TransformBrush(Transform::Clockwise),
        // They count from 1.
        Some("custom") => Command::UseBrush(params.whole("slot").unwrap_or(1).max(1) as usize - 1),
        _ => return false,
    };
    app.try_command(command)
}

pub(super) fn discard_brush(app: &mut App, _: &Params) -> bool {
    let brush = app.brush;
    app.use_brush(brush);
    true
}

pub(super) fn contiguous(app: &mut App, _: &Params) -> bool {
    let connected = !app.fill.connected;
    (app.fill.connected, app.connected) = (connected, connected);
    true
}

pub(super) fn pixel_perfect(app: &mut App, _: &Params) -> bool {
    app.freehand = if app.freehand == Freehand::PixelPerfect { Freehand::Connected } else { Freehand::PixelPerfect };
    true
}

pub(super) fn eyedropper(app: &mut App, params: &Params) -> bool {
    let Some((x, y)) = app.hover else {
        return false;
    };
    app.pick((f64::from(x) + 0.5, f64::from(y) + 0.5), params.text("target").as_deref() == Some("background"));
    true
}

pub(super) fn refresh(app: &mut App, _: &Params) -> bool {
    app.ctx.request_repaint();
    true
}

pub(super) fn scroll(app: &mut App, params: &Params) -> bool {
    let (x, y) = app.distance(params);
    // The view moves, and so the sprite goes the other way.
    let scale = app.project.canvas.scale();
    app.project.canvas.pan_by(-vec2(x as f32, y as f32) * scale);
    true
}

pub(super) fn center(app: &mut App, _: &Params) -> bool {
    let sprite = app.project.doc.sprite();
    let middle = (f64::from(sprite.width()) / 2.0, f64::from(sprite.height()) / 2.0);
    app.center_view(middle);
    true
}

pub(super) fn zoom(app: &mut App, params: &Params) -> bool {
    let center = app.canvas_rect.center();
    let mouse = app.ctx.input(|input| input.pointer.latest_pos()).filter(|pos| app.canvas_rect.contains(*pos));
    // Where the pointer is, unless a script wants something else.
    let at = if params.text("focus").as_deref() == Some("center") { center } else { mouse.unwrap_or(center) };
    match params.text("action").as_deref() {
        Some("in") => app.project.canvas.zoom_step(true, app.canvas_rect, at),
        Some("out") => app.project.canvas.zoom_step(false, app.canvas_rect, at),
        _ => match params.number("percentage") {
            Some(percent) if percent > 0.0 => app.zoom_to((percent / 100.0) as f32, at),
            _ => return false,
        },
    }
    true
}

pub(super) fn color_selector(app: &mut App, params: &Params) -> bool {
    let selector = match params.text("type").as_deref() {
        Some("spectrum") => Selector::Spectrum,
        Some("wheel" | "rgb-wheel") => Selector::Wheel { paint: false },
        Some("ryb-wheel") => Selector::Wheel { paint: true },
        Some("normal-map-wheel") => Selector::Normals,
        Some("tint-shade-tone") => Selector::Square,
        _ => return false,
    };
    app.picker.view.select(selector);
    true
}

pub(super) fn ink(app: &mut App, params: &Params) -> bool {
    const NAMES: [&str; 5] = ["simple", "alpha-compositing", "copy-color", "lock-alpha", "shading"];
    let kinds = [Kind::Simple, Kind::Compose, Kind::Copy, Kind::LockAlpha, Kind::Shade];
    app.ink.kind = kinds[params.choice("type", &NAMES).unwrap_or(0)];
    true
}

pub(super) fn swatch_size(app: &mut App, params: &Params) -> bool {
    app.swatch_size = match params.whole("size") {
        Some(..10) => SwatchSize::Small,
        Some(20..) => SwatchSize::Large,
        _ => SwatchSize::Medium,
    };
    true
}

pub(super) fn playback_speed(app: &mut App, params: &Params) -> bool {
    let factor = params.number("multiplier").unwrap_or(1.0);
    app.playback.speed = (factor * 100.0).clamp(1.0, 1000.0) as u16;
    true
}

pub(super) fn swap_checkerboard(app: &mut App, _: &Params) -> bool {
    app.swap_checkerboard();
    true
}

pub(super) fn symmetry(app: &mut App, params: &Params) -> bool {
    let doc = &mut app.project.doc;
    let mut symmetry = doc.symmetry();
    let on = match params.text("orientation").as_deref() {
        Some("vertical") => &mut symmetry.top_bottom,
        Some("horizontal") => &mut symmetry.left_right,
        Some("right_diagonal") => &mut symmetry.rising,
        Some("left_diagonal") => &mut symmetry.falling,
        _ => {
            // All together, back to the usual one if there was none.
            let on = !symmetry.is_on();
            symmetry = Symmetry { left_right: on, center: symmetry.center, ..Symmetry::default() };
            doc.set_symmetry(symmetry);
            return true;
        }
    };
    *on = !*on;
    doc.set_symmetry(symmetry);
    true
}

pub(super) fn tiled(app: &mut App, params: &Params) -> bool {
    let axis = params.text("axis");
    let has = |name| axis.as_deref().is_some_and(|axis| axis == name || axis == "both");
    app.project.doc.set_tiled(Tiled { x: has("x"), y: has("y") });
    true
}

pub(super) fn tileset_mode(app: &mut App, params: &Params) -> bool {
    app.tileset_mode = match params.text("mode").as_deref() {
        Some("manual") => TilesetMode::Edit,
        Some("stack") => TilesetMode::Add,
        _ => TilesetMode::Automatic,
    };
    true
}

pub(super) fn tiles_mode(app: &mut App, _: &Params) -> bool {
    let doc = &mut app.project.doc;
    let has_tiles = doc.active_tileset().is_some();
    if has_tiles {
        doc.set_tile_mode(!doc.places_tiles());
    }
    has_tiles
}

pub(super) fn timeline(app: &mut App, params: &Params) -> bool {
    let is_open = app.layout.is_open(Section::Timeline);
    let open = if params.is_on("switch") { !is_open } else { params.is_on("open") || is_open && !params.is_on("close") };
    app.show_timeline(open);
    true
}
