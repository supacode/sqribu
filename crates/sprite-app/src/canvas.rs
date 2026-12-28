//! The canvas viewport: panning, zooming and drawing the sprite.

use eframe::egui::{
    self, Color32, ColorImage, Pos2, Rect, Stroke, StrokeKind, TextureHandle, TextureOptions, Vec2,
    pos2, vec2,
};
use sprite_core::{Bounds, Image, Region, Sprite};

use crate::theme;

const LEVELS: [f32; 15] = [
    0.125, 0.25, 0.5, 1.0, 2.0, 3.0, 4.0, 6.0, 8.0, 12.0, 16.0, 24.0, 32.0, 48.0, 64.0,
];
const GRID_FROM_ZOOM: f32 = 12.0;
/// Smallest tile, in points, that still gets grid lines.
const TILE_GRID_FROM: f32 = 6.0;
const CHECKER_CELL: f32 = 8.0;

pub struct Canvas {
    /// Screen points per sprite pixel.
    zoom: f32,
    /// Offset of the sprite's centre from the viewport's centre, in points.
    pan: Vec2,
    fit_next_frame: bool,
    /// Whether the view is still as [`Self::fit`] left it.
    fitted: bool,
    /// Whether it is on its way to fitting a space that has changed.
    gliding: bool,
    /// Sizes of the viewport and its clear part when last shown.
    space: [Vec2; 2],
    /// Sprite size in pixels.
    size: Vec2,
    sprite: TextureHandle,
    /// The frames around, and whether they go in front.
    onion: Option<(TextureHandle, bool)>,
    checker: TextureHandle,
}

impl Canvas {
    pub fn new(ctx: &egui::Context, sprite: &Sprite) -> Self {
        // Every other cell, to be tinted and laid over the colour of the rest.
        let (a, b) = (Color32::TRANSPARENT, Color32::WHITE);
        let checker = ColorImage::new([2, 2], vec![a, b, b, a]);
        Self {
            zoom: 1.0,
            pan: Vec2::ZERO,
            fit_next_frame: true,
            fitted: true,
            gliding: false,
            space: [Vec2::ZERO; 2],
            size: size_of(sprite),
            sprite: ctx.load_texture(
                "sprite",
                to_texture(&sprite.flatten(0)),
                TextureOptions::NEAREST,
            ),
            onion: None,
            checker: ctx.load_texture("checker", checker, TextureOptions::NEAREST_REPEAT),
        }
    }

    /// Redraws part of a frame, or all of it if the sprite changed size.
    pub fn upload(&mut self, sprite: &Sprite, frame: usize, region: Region) {
        if self.size != size_of(sprite) || region == sprite.full_region() {
            // The view was about what is no longer there.
            self.fit_next_frame |= self.size != size_of(sprite);
            self.size = size_of(sprite);
            let image = to_texture(&sprite.flatten(frame));
            self.sprite.set(image, TextureOptions::NEAREST);
        } else {
            let image = to_texture(&sprite.flatten_region(frame, region));
            let pos = [region.x as usize, region.y as usize];
            self.sprite.set_partial(pos, image, TextureOptions::NEAREST);
        }
    }

    /// Has a picture of the frames around shown with the sprite, or none.
    pub fn set_onion(&mut self, ctx: &egui::Context, image: Option<&Image>, in_front: bool) {
        self.onion = image.map(|image| {
            let texture = ctx.load_texture("onion", to_texture(image), TextureOptions::NEAREST);
            (texture, in_front)
        });
    }

    pub fn zoom(&self) -> f32 {
        self.zoom
    }

    /// Centre the sprite at the largest zoom that shows all of it.
    pub fn fit(&mut self) {
        self.fit_next_frame = true;
    }

    /// Fits the sprite if asked to, or if the space for it has changed since
    /// and the user did not choose their own view. In that case it waits until
    /// things have `settled` and then glides there. Returns whether it still
    /// moves. `clear` is the part of the viewport not covered by the tools.
    pub fn apply_fit(&mut self, viewport: Rect, clear: Rect, settled: bool, dt: f32) -> bool {
        let space = [viewport.size(), clear.size()];
        let changed = std::mem::replace(&mut self.space, space) != space;
        self.gliding |= changed;
        self.gliding &= self.fitted;
        let jump = std::mem::take(&mut self.fit_next_frame);
        if !jump && !(self.gliding && settled) {
            return false;
        }
        let room = clear.size() * 0.92 / self.size;
        let max = room.x.min(room.y);
        let fitting = LEVELS.iter().rev().find(|level| **level <= max);
        let zoom = *fitting.unwrap_or(&LEVELS[0]);
        let pan = clear.center() - viewport.center();

        let step = 1.0 - (-18.0 * dt.min(0.05)).exp();
        let near = (self.zoom / zoom - 1.0).abs() < 0.005 && (self.pan - pan).length() < 0.5;
        self.gliding = !jump && !near;
        if self.gliding {
            self.zoom += (zoom - self.zoom) * step;
            self.pan += (pan - self.pan) * step;
        } else {
            self.zoom = zoom;
            self.pan = pan;
        }
        self.fitted = true;
        self.gliding
    }

    pub fn pan_by(&mut self, delta: Vec2) {
        self.pan += delta;
        self.fitted = false;
    }

    /// Moves to the next zoom level in or out, keeping `anchor` still.
    pub fn zoom_step(&mut self, zoom_in: bool, viewport: Rect, anchor: Pos2) {
        let next = if zoom_in {
            LEVELS.iter().find(|level| **level > self.zoom)
        } else {
            LEVELS.iter().rev().find(|level| **level < self.zoom)
        };
        if let Some(next) = next {
            self.zoom_by(next / self.zoom, viewport, anchor);
        }
    }

    pub fn zoom_by(&mut self, factor: f32, viewport: Rect, anchor: Pos2) {
        let zoom = (self.zoom * factor).clamp(LEVELS[0], LEVELS[LEVELS.len() - 1]);
        let from_center = anchor - viewport.center();
        self.pan = from_center - (from_center - self.pan) * (zoom / self.zoom);
        self.zoom = zoom;
        self.fitted = false;
    }

    pub fn sprite_rect(&self, viewport: Rect) -> Rect {
        let size = self.size * self.zoom;
        // Whole points keep the pixel edges crisp.
        let min = viewport.center() + self.pan - size / 2.0;
        Rect::from_min_size(min.round(), size)
    }

    /// The sprite pixel under a screen position; may lie outside the sprite.
    pub fn pixel_at(&self, pos: Pos2, viewport: Rect) -> (i32, i32) {
        let p = (pos - self.sprite_rect(viewport).min) / self.zoom;
        (p.x.floor() as i32, p.y.floor() as i32)
    }

    /// Where part of the sprite is on screen.
    pub fn screen_rect(&self, bounds: Bounds, viewport: Rect) -> Rect {
        let min = vec2(bounds.x as f32, bounds.y as f32) * self.zoom;
        let size = vec2(bounds.width as f32, bounds.height as f32) * self.zoom;
        Rect::from_min_size(self.sprite_rect(viewport).min + min, size)
    }

    /// The sprite on its own, scaled to fit inside `rect`.
    pub fn paint_preview(&self, painter: &egui::Painter, rect: Rect) {
        let size = self.size;
        let scale = (rect.width() / size.x).min(rect.height() / size.y);
        // Enlarge only by whole steps so every pixel stays the same size.
        let scale = if scale > 1.0 { scale.floor() } else { scale };
        let target = Rect::from_center_size(rect.center(), size * scale);
        self.paint_sprite(painter, Rect::from_min_size(target.min.round(), target.size()));
    }

    /// The sprite on its own, stretched to `rect`.
    pub fn paint_sprite(&self, painter: &egui::Painter, rect: Rect) {
        let unit = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
        painter.image(self.sprite.id(), rect, unit, Color32::WHITE);
    }

    /// `tile` is the tile size to draw a second grid for, if any.
    pub fn paint(&self, painter: &egui::Painter, viewport: Rect, tile: Option<(u32, u32)>) {
        let rect = self.sprite_rect(viewport);
        let unit = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
        let checker_uv = Rect::from_min_size(Pos2::ZERO, rect.size() / (2.0 * CHECKER_CELL));
        let [even, odd] = theme::colors().canvas_checker;
        painter.rect_filled(rect, 0.0, even);
        painter.image(self.checker.id(), rect, checker_uv, odd);
        let onion = |front: bool| {
            if let Some((texture, _)) = self.onion.as_ref().filter(|onion| onion.1 == front) {
                painter.image(texture.id(), rect, unit, Color32::WHITE);
            }
        };
        onion(false);
        painter.image(self.sprite.id(), rect, unit, Color32::WHITE);
        onion(true);

        if self.zoom >= GRID_FROM_ZOOM {
            let line = Stroke::new(1.0, Color32::from_black_alpha(48));
            paint_grid(painter, rect, viewport, Vec2::splat(self.zoom), line);
        }
        if let Some((width, height)) = tile {
            let step = vec2(width as f32, height as f32) * self.zoom;
            if step.min_elem() >= TILE_GRID_FROM {
                let line = Stroke::new(1.0, theme::colors().tile_grid);
                paint_grid(painter, rect, viewport, step, line);
            }
        }
        let border = Stroke::new(1.0, Color32::BLACK);
        painter.rect_stroke(rect, 0.0, border, StrokeKind::Outside);
    }

    /// Outlines the cells a `size`-wide brush at `cell` would touch. A cell is
    /// `unit` pixels large.
    pub fn paint_brush(
        &self,
        painter: &egui::Painter,
        viewport: Rect,
        cell: (i32, i32),
        size: i32,
        unit: (i32, i32),
    ) {
        let bounds = Bounds {
            x: (cell.0 - size / 2) * unit.0,
            y: (cell.1 - size / 2) * unit.1,
            width: size * unit.0,
            height: size * unit.1,
        };
        let rect = self.screen_rect(bounds, viewport);
        painter.rect_stroke(
            rect,
            0.0,
            Stroke::new(1.0, Color32::WHITE),
            StrokeKind::Inside,
        );
        painter.rect_stroke(
            rect,
            0.0,
            Stroke::new(1.0, Color32::BLACK),
            StrokeKind::Outside,
        );
    }
}

/// Lines every `step` points from the corner of `rect`, where it is visible.
fn paint_grid(painter: &egui::Painter, rect: Rect, viewport: Rect, step: Vec2, line: Stroke) {
    let visible = rect.intersect(viewport);
    let first = ((visible.min - rect.min) / step).ceil();
    let last = ((visible.max - rect.min) / step).floor();
    for x in first.x as i32..=last.x as i32 {
        painter.vline(rect.min.x + x as f32 * step.x, visible.y_range(), line);
    }
    for y in first.y as i32..=last.y as i32 {
        painter.hline(visible.x_range(), rect.min.y + y as f32 * step.y, line);
    }
}

fn size_of(sprite: &Sprite) -> Vec2 {
    vec2(sprite.width() as f32, sprite.height() as f32)
}

pub fn to_texture(image: &Image) -> ColorImage {
    let size = [image.width() as usize, image.height() as usize];
    ColorImage::from_rgba_unmultiplied(size, image.pixels().as_flattened())
}
