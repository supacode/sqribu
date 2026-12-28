//! The canvas viewport: panning, zooming and drawing the sprite.

use eframe::egui::{
    self, Color32, ColorImage, Pos2, Rect, Stroke, StrokeKind, TextureHandle, TextureOptions, Vec2,
    pos2, vec2,
};
use sprite_core::{Image, Region, Sprite};

const LEVELS: [f32; 15] = [
    0.125, 0.25, 0.5, 1.0, 2.0, 3.0, 4.0, 6.0, 8.0, 12.0, 16.0, 24.0, 32.0, 48.0, 64.0,
];
const GRID_FROM_ZOOM: f32 = 12.0;
const CHECKER_CELL: f32 = 8.0;

pub struct Canvas {
    /// Screen points per sprite pixel.
    zoom: f32,
    /// Offset of the sprite's centre from the viewport's centre, in points.
    pan: Vec2,
    fit_next_frame: bool,
    /// Whether the view is still as [`Self::fit`] left it.
    fitted: bool,
    /// Sprite size in pixels.
    size: Vec2,
    sprite: TextureHandle,
    checker: TextureHandle,
}

impl Canvas {
    pub fn new(ctx: &egui::Context, sprite: &Sprite) -> Self {
        let (a, b) = (Color32::from_gray(52), Color32::from_gray(64));
        let checker = ColorImage::new([2, 2], vec![a, b, b, a]);
        Self {
            zoom: 1.0,
            pan: Vec2::ZERO,
            fit_next_frame: true,
            fitted: true,
            size: size_of(sprite),
            sprite: ctx.load_texture(
                "sprite",
                to_texture(&sprite.flatten(0)),
                TextureOptions::NEAREST,
            ),
            checker: ctx.load_texture("checker", checker, TextureOptions::NEAREST_REPEAT),
        }
    }

    /// Redraws part of a frame, or all of it if the sprite changed size.
    pub fn upload(&mut self, sprite: &Sprite, frame: usize, region: Region) {
        if self.size != size_of(sprite) || region == sprite.full_region() {
            self.size = size_of(sprite);
            let image = to_texture(&sprite.flatten(frame));
            self.sprite.set(image, TextureOptions::NEAREST);
        } else {
            let image = to_texture(&sprite.flatten_region(frame, region));
            let pos = [region.x as usize, region.y as usize];
            self.sprite.set_partial(pos, image, TextureOptions::NEAREST);
        }
    }

    pub fn zoom(&self) -> f32 {
        self.zoom
    }

    /// Centre the sprite at the largest zoom that shows all of it.
    pub fn fit(&mut self) {
        self.fit_next_frame = true;
    }

    /// Panels opened or closed: fit again, unless the user chose their own view.
    pub fn space_changed(&mut self) {
        self.fit_next_frame |= self.fitted;
    }

    /// `clear` is the part of the viewport not covered by floating panels.
    pub fn apply_pending_fit(&mut self, viewport: Rect, clear: Rect) {
        if std::mem::take(&mut self.fit_next_frame) {
            let room = clear.size() * 0.92 / self.size;
            let max = room.x.min(room.y);
            let fitting = LEVELS.iter().rev().find(|level| **level <= max);
            self.zoom = *fitting.unwrap_or(&LEVELS[0]);
            self.pan = clear.center() - viewport.center();
            self.fitted = true;
        }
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

    /// The sprite on its own, scaled to fit inside `rect`.
    pub fn paint_preview(&self, painter: &egui::Painter, rect: Rect) {
        let size = self.size;
        let scale = (rect.width() / size.x).min(rect.height() / size.y);
        // Enlarge only by whole steps so every pixel stays the same size.
        let scale = if scale > 1.0 { scale.floor() } else { scale };
        let target = Rect::from_center_size(rect.center(), size * scale);
        let target = Rect::from_min_size(target.min.round(), target.size());
        let unit = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
        painter.image(self.sprite.id(), target, unit, Color32::WHITE);
    }

    pub fn paint(&self, painter: &egui::Painter, viewport: Rect) {
        let rect = self.sprite_rect(viewport);
        let unit = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
        let checker_uv = Rect::from_min_size(Pos2::ZERO, rect.size() / (2.0 * CHECKER_CELL));
        painter.image(self.checker.id(), rect, checker_uv, Color32::WHITE);
        painter.image(self.sprite.id(), rect, unit, Color32::WHITE);

        if self.zoom >= GRID_FROM_ZOOM {
            let line = Stroke::new(1.0, Color32::from_black_alpha(48));
            let visible = rect.intersect(viewport);
            let first = ((visible.min - rect.min) / self.zoom).ceil();
            let last = ((visible.max - rect.min) / self.zoom).floor();
            for x in first.x as i32..=last.x as i32 {
                painter.vline(rect.min.x + x as f32 * self.zoom, visible.y_range(), line);
            }
            for y in first.y as i32..=last.y as i32 {
                painter.hline(visible.x_range(), rect.min.y + y as f32 * self.zoom, line);
            }
        }
        let border = Stroke::new(1.0, Color32::BLACK);
        painter.rect_stroke(rect, 0.0, border, StrokeKind::Outside);
    }

    /// Outlines the pixels a `size`-wide brush at `pixel` would touch.
    pub fn paint_brush(
        &self,
        painter: &egui::Painter,
        viewport: Rect,
        pixel: (i32, i32),
        size: i32,
    ) {
        let left_top = vec2((pixel.0 - size / 2) as f32, (pixel.1 - size / 2) as f32);
        let rect = Rect::from_min_size(
            self.sprite_rect(viewport).min + left_top * self.zoom,
            Vec2::splat(size as f32 * self.zoom),
        );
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

fn size_of(sprite: &Sprite) -> Vec2 {
    vec2(sprite.width() as f32, sprite.height() as f32)
}

fn to_texture(image: &Image) -> ColorImage {
    let size = [image.width() as usize, image.height() as usize];
    ColorImage::from_rgba_unmultiplied(size, image.pixels().as_flattened())
}
