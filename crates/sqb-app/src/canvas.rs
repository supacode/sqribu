//! The canvas viewport: panning, zooming and drawing the sprite.

use eframe::egui::{
    self, Color32, ColorImage, Pos2, Rect, Stroke, StrokeKind, TextureFilter, TextureHandle, TextureId, TextureOptions, Vec2,
    pos2, vec2,
};
use std::{borrow::Cow, sync::Arc};

use sqb_core::{Area, Bounds, Color, Grid, Image, Piece, PixelShape, Region, Sprite, Tiled, Trial};

pub use crate::picture::to_texture;
use crate::picture::{Picture, Quality};

const LEVELS: [f32; 15] = [
    0.125, 0.25, 0.5, 1.0, 2.0, 3.0, 4.0, 6.0, 8.0, 12.0, 16.0, 24.0, 32.0, 48.0, 64.0,
];
pub const MIN_ZOOM: f32 = LEVELS[0];
pub const MAX_ZOOM: f32 = LEVELS[LEVELS.len() - 1];
/// Lines between pixels would cover too much of them below that.
const GRID_FROM_ZOOM: f32 = 12.0;
/// Smallest cell, in points, that still gets lines.
const CELL_FROM: f32 = 6.0;
/// Textures that can go on beyond their edges, for repeating the sprite.
const SHARP: TextureOptions = TextureOptions::NEAREST_REPEAT;

/// The pixels of a texture are smaller than those on screen at times, and then
/// some of them would be missing without mixing them.
const PICTURE: TextureOptions = TextureOptions { minification: TextureFilter::Linear, ..TextureOptions::NEAREST };

/// Lines between the cells of a grid.
#[derive(Clone, Copy)]
pub struct GridLines {
    pub grid: Grid,
    pub color: Color32,
}

/// What is behind the sprite.
#[derive(Clone, Copy)]
pub struct Checkerboard {
    /// The size of a cell, in points.
    pub cell: Vec2,
    /// Whether that goes by the zoom.
    pub zooms: bool,
    pub colors: [Color32; 2],
}

enum Shown {
    Artwork {
        picture: Picture,
        /// Only these layers.
        layers: Vec<bool>,
        /// Whether the frames around are part of it.
        with_onion: bool,
    },
    Reference {
        texture: TextureHandle,
        area: Area,
        opacity: u8,
    },
    Onion,
}

/// A picture that has been uploaded.
struct Reference {
    image: Arc<Image>,
    /// If it goes by that.
    palette: Option<Vec<Color>>,
    texture: TextureHandle,
}

/// Showing some layers fainter than they are.
#[derive(Clone, PartialEq)]
pub struct Dim {
    /// For every layer, whether it stays as it is.
    pub lit: Vec<bool>,
    /// Of the others.
    pub opacity: u8,
}

pub struct Canvas {
    /// Screen points per sprite pixel, along its shorter side.
    zoom: f32,
    /// The size of a pixel in relation to that.
    pixel: Vec2,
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
    /// The real picture, which is also for the preview.
    sprite: Picture,
    quality: Quality,
    /// When something was last shown that small, in passes of the interface.
    small_at: u64,
    dim: Option<Dim>,
    /// The frames around, and whether they go in front.
    onion: Option<(Picture, bool)>,
    /// The same picture if it goes right above the background, as it would not be
    /// seen behind all of the sprite.
    above_background: Option<Image>,
    /// What to show instead of the sprite if some layers are dimmed or there is
    /// anything in between them, from bottom to top.
    pieces: Vec<Shown>,
    /// The pictures of the references among them.
    references: Vec<Reference>,
    /// What a tool would change, see [`Self::set_trial`].
    patches: Vec<Patch>,
    checker: TextureHandle,
}

/// A part of the sprite that is shown differently.
struct Patch {
    region: Region,
    /// One for each picture of artwork that the sprite is shown with.
    pictures: Vec<TextureHandle>,
}

/// Where a view of the sprite is. The pictures are the same for all views.
#[derive(Clone, Copy, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Look {
    zoom: f32,
    pan: Vec2,
    fit_next_frame: bool,
    fitted: bool,
    #[serde(skip)]
    gliding: bool,
    #[serde(skip)]
    space: [Vec2; 2],
    /// How large the sprite was at a zoom of one, if that is known.
    shape: Option<Vec2>,
}

/// One that shows all of the sprite.
impl Default for Look {
    fn default() -> Self {
        Self {
            zoom: 1.0,
            pan: Vec2::ZERO,
            fit_next_frame: true,
            fitted: true,
            gliding: false,
            space: [Vec2::ZERO; 2],
            shape: None,
        }
    }
}

impl Look {
    /// Whether it can be true, for one that was read from somewhere.
    pub fn is_valid(&self) -> bool {
        self.zoom.is_finite() && self.zoom > 0.0 && self.pan.is_finite()
    }
}

impl Canvas {
    pub fn new(ctx: &egui::Context, sprite: &Sprite) -> Self {
        // Every other cell, to be tinted and laid over the colour of the rest.
        let (a, b) = (Color32::TRANSPARENT, Color32::WHITE);
        let checker = ColorImage::new([2, 2], vec![a, b, b, a]);
        Self {
            zoom: 1.0,
            pixel: pixel_size(sprite),
            pan: Vec2::ZERO,
            fit_next_frame: true,
            fitted: true,
            gliding: false,
            space: [Vec2::ZERO; 2],
            size: size_of(sprite),
            sprite: Picture::new(ctx, &sprite.flatten(0), Quality::default()),
            quality: Quality::default(),
            small_at: 0,
            dim: None,
            onion: None,
            above_background: None,
            pieces: Vec::new(),
            references: Vec::new(),
            patches: Vec::new(),
            checker: ctx.load_texture("checker", checker, SHARP),
        }
    }

    /// Redraws part of a frame, or all of it if the sprite changed size.
    pub fn upload(&mut self, ctx: &egui::Context, sprite: &Sprite, frame: usize, region: Region) {
        // The view was about another shape.
        self.fit_next_frame |= self.pixel != pixel_size(sprite);
        self.pixel = pixel_size(sprite);
        let whole = self.size != size_of(sprite) || region == sprite.full_region();
        if self.size != size_of(sprite) || region == sprite.full_region() {
            // The view was about what is no longer there.
            self.fit_next_frame |= self.size != size_of(sprite);
            self.size = size_of(sprite);
            // They cost a little, so not without a need.
            self.quality.smaller &= ctx.cumulative_pass_nr() <= self.small_at + 2;
            self.sprite.set(ctx, &sprite.flatten(frame), self.quality);
        } else {
            self.sprite.set_part(region, &sprite.flatten_region(frame, self.sprite.reach(region)));
        }
        if whole {
            return self.take_apart(ctx, sprite, frame);
        }
        if self.pieces.is_empty() {
            return;
        }
        let sprite = &dimmed(&self.dim, sprite);
        let reach = self.sprite.reach(region);
        for piece in &mut self.pieces {
            if let Shown::Artwork { picture, layers, with_onion } = piece {
                let onion = self.above_background.as_ref().filter(|_| *with_onion);
                picture.set_part(region, &flatten_piece(&sprite.with_only(layers), frame, reach, onion));
            }
        }
    }

    /// Prepares what has to be painted one by one, if anything.
    fn take_apart(&mut self, ctx: &egui::Context, sprite: &Sprite, frame: usize) {
        self.pieces.clear();
        let known = std::mem::take(&mut self.references);
        let pieces = sprite.pieces(frame);
        let plain = pieces.len() == 1 && matches!(pieces[0], Piece::Artwork(_));
        if plain && self.above_background.is_none() && self.dim.is_none() {
            return;
        }
        let sprite = &dimmed(&self.dim, sprite);
        // Behind the artwork, but not behind what that is drawn on.
        let mut onion = self.onion.as_ref().is_some_and(|(_, in_front)| !in_front);
        for piece in pieces {
            match piece {
                Piece::Artwork(layers) => {
                    let has_background = layers[0] && sprite.has_background();
                    let more = layers.iter().skip(1).any(|shown| *shown);
                    let with_onion = has_background && more && self.above_background.is_some();
                    if onion && !has_background {
                        self.pieces.push(Shown::Onion);
                    }
                    onion &= has_background && !with_onion;
                    let picture = self.above_background.as_ref().filter(|_| with_onion);
                    let only = sprite.with_only(&layers);
                    let image = flatten_piece(&only, frame, sprite.full_region(), picture);
                    let picture = Picture::new(ctx, &image, self.quality);
                    self.pieces.push(Shown::Artwork { picture, layers, with_onion });
                }
                Piece::Reference(index) => {
                    let layer = &sprite.layers()[index];
                    let image = layer.shared_cel(frame);
                    let palette = sprite.is_indexed().then(|| sprite.palette_of(frame).to_vec());
                    let same = |other: &&Reference| Arc::ptr_eq(&other.image, &image) && other.palette == palette;
                    let texture = known.iter().chain(&self.references).find(same).map(|other| other.texture.clone());
                    let texture = texture.unwrap_or_else(|| {
                        let colors = image.map(|pixel| sprite.resolve_in(sprite.palette_of(frame), pixel));
                        ctx.load_texture("reference", to_texture(&colors), PICTURE)
                    });
                    let opacity = u32::from(layer.opacity) * u32::from(layer.cel_opacity(frame)) / 255;
                    self.references.push(Reference { image, palette, texture: texture.clone() });
                    self.pieces.push(Shown::Reference { texture, area: layer.area(frame), opacity: opacity as u8 });
                }
            }
        }
        if onion {
            self.pieces.push(Shown::Onion);
        }
    }

    /// Has all pictures made again from the next [`Self::upload`] on, which has to be
    /// all of the sprite.
    pub fn forget_colors(&mut self) {
        self.references.clear();
    }

    /// Has some layers shown fainter from the next [`Self::upload`] on, which has to
    /// be all of the sprite. Returns whether that is anything new.
    pub fn set_dim(&mut self, dim: Option<Dim>) -> bool {
        let changed = self.dim != dim;
        self.dim = dim;
        changed
    }

    /// Whether pixels are mixed when zoomed out, from the next [`Self::upload`]
    /// on. Returns whether that is anything new, like [`Self::set_dim`].
    pub fn set_smooth(&mut self, smooth: bool) -> bool {
        std::mem::replace(&mut self.quality.smooth, smooth) != smooth
    }

    /// Gets everything ready to be shown at a size, in pixels of the screen to one
    /// of the sprite.
    pub fn prepare(&mut self, ctx: &egui::Context, sprite: &Sprite, frame: usize, scale: f32) {
        if !self.quality.smooth || scale >= 0.501 {
            return;
        }
        self.small_at = ctx.cumulative_pass_nr();
        if !std::mem::replace(&mut self.quality.smaller, true) {
            self.upload(ctx, sprite, frame, sprite.full_region());
        }
    }

    /// Shows something that a tool would do as if it was done, or no longer. That is
    /// only for the canvas.
    pub fn set_trial(&mut self, ctx: &egui::Context, sprite: &Sprite, frame: usize, trial: Option<&Trial>) {
        let mut known = std::mem::take(&mut self.patches).into_iter().flat_map(|patch| patch.pictures);
        let Some(trial) = trial else {
            return;
        };
        let sprite = &dimmed(&self.dim, sprite);
        let mut patches = Vec::new();
        for region in trial.regions() {
            let mut show = |image: Image| match known.next() {
                Some(mut texture) => {
                    texture.set(to_texture(&image), PICTURE);
                    texture
                }
                None => ctx.load_texture("trial", to_texture(&image), PICTURE),
            };
            let pictures = if self.pieces.is_empty() {
                vec![show(sprite.flatten_trial(frame, region, trial, None))]
            } else {
                let artwork = self.pieces.iter().filter_map(|piece| match piece {
                    Shown::Artwork { layers, with_onion, .. } => Some((layers, *with_onion)),
                    _ => None,
                });
                artwork
                    .map(|(layers, with_onion)| {
                        let onion = self.above_background.as_ref().filter(|_| with_onion);
                        show(sprite.with_only(layers).flatten_trial(frame, region, trial, onion))
                    })
                    .collect()
            };
            patches.push(Patch { region, pictures });
        }
        self.patches = patches;
    }

    /// The sprite the way it is shown.
    pub fn dimmed<'a>(&self, sprite: &'a Sprite) -> Cow<'a, Sprite> {
        dimmed(&self.dim, sprite)
    }

    /// Has a picture of the frames around shown with the sprite, or none.
    pub fn set_onion(
        &mut self,
        ctx: &egui::Context,
        image: Option<Image>,
        in_front: bool,
        (sprite, frame): (&Sprite, usize),
    ) {
        self.onion = image.as_ref().map(|image| {
            // It is made anew only when the frames change, so it is always ready.
            let quality = Quality { smaller: true, ..self.quality };
            (Picture::new(ctx, image, quality), in_front)
        });
        let above = !in_front && sprite.has_background() && sprite.is_visible(0);
        self.above_background = image.filter(|_| above);
        self.take_apart(ctx, sprite, frame);
    }

    pub fn zoom(&self) -> f32 {
        self.zoom
    }

    /// Screen points per sprite pixel in both directions.
    pub fn scale(&self) -> Vec2 {
        self.pixel * self.zoom
    }

    /// Where the sprite is right now.
    pub fn look(&self) -> Look {
        Look {
            zoom: self.zoom,
            pan: self.pan,
            fit_next_frame: self.fit_next_frame,
            fitted: self.fitted,
            gliding: self.gliding,
            space: self.space,
            shape: Some(self.size * self.pixel),
        }
    }

    /// Goes on with another view of the sprite, and keeps this one in its place.
    pub fn swap_look(&mut self, look: &mut Look) {
        let shape = self.size * self.pixel;
        // That view was about another size.
        look.fit_next_frame |= look.shape != Some(shape);
        look.shape = Some(shape);
        std::mem::swap(&mut self.zoom, &mut look.zoom);
        std::mem::swap(&mut self.pan, &mut look.pan);
        std::mem::swap(&mut self.fit_next_frame, &mut look.fit_next_frame);
        std::mem::swap(&mut self.fitted, &mut look.fitted);
        std::mem::swap(&mut self.gliding, &mut look.gliding);
        std::mem::swap(&mut self.space, &mut look.space);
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
        let room = clear.size() * 0.92 / (self.size * self.pixel);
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
        if let Some(next) = next_zoom(self.zoom, zoom_in) {
            self.zoom_by(next / self.zoom, viewport, anchor);
        }
    }

    pub fn zoom_by(&mut self, factor: f32, viewport: Rect, anchor: Pos2) {
        let zoom = (self.zoom * factor).clamp(MIN_ZOOM, MAX_ZOOM);
        let from_center = anchor - viewport.center();
        self.pan = from_center - (from_center - self.pan) * (zoom / self.zoom);
        self.zoom = zoom;
        self.fitted = false;
    }

    pub fn sprite_rect(&self, viewport: Rect) -> Rect {
        let size = self.size * self.scale();
        // Whole points keep the pixel edges crisp.
        let min = viewport.center() + self.pan - size / 2.0;
        Rect::from_min_size(min.round(), size)
    }

    /// The sprite pixel under a screen position; may lie outside the sprite.
    pub fn pixel_at(&self, pos: Pos2, viewport: Rect) -> (i32, i32) {
        let p = (pos - self.sprite_rect(viewport).min) / self.scale();
        (p.x.floor() as i32, p.y.floor() as i32)
    }

    /// The same, but with fractions of a pixel.
    pub fn position_at(&self, pos: Pos2, viewport: Rect) -> (f64, f64) {
        let p = (pos - self.sprite_rect(viewport).min) / self.scale();
        (p.x.into(), p.y.into())
    }

    /// The other way around.
    pub fn screen_position(&self, (x, y): (f64, f64), viewport: Rect) -> Pos2 {
        self.sprite_rect(viewport).min + vec2(x as f32, y as f32) * self.scale()
    }

    /// Where part of the sprite is on screen.
    pub fn screen_rect(&self, bounds: Bounds, viewport: Rect) -> Rect {
        let min = vec2(bounds.x as f32, bounds.y as f32) * self.scale();
        let size = vec2(bounds.width as f32, bounds.height as f32) * self.scale();
        Rect::from_min_size(self.sprite_rect(viewport).min + min, size)
    }

    /// Where the sprite is when it is scaled to fit inside `rect`.
    pub fn preview_rect(&self, rect: Rect) -> Rect {
        let size = self.size * self.pixel;
        let scale = (rect.width() / size.x).min(rect.height() / size.y);
        // Enlarge only by whole steps so every pixel stays the same size.
        let scale = if scale > 1.0 { scale.floor() } else { scale };
        let target = Rect::from_center_size(rect.center(), size * scale);
        Rect::from_min_size(target.min.round(), target.size())
    }

    /// The sprite on its own, stretched to `rect`.
    pub fn paint_sprite(&self, painter: &egui::Painter, rect: Rect) {
        let unit = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
        let scale = painter.pixels_per_point() * (rect.size() / self.size).min_elem();
        painter.image(self.sprite.at(scale), rect, unit, Color32::WHITE);
    }

    /// The same as a picture, for showing it at some scale.
    pub fn picture(&self, scale: f32) -> TextureId {
        self.sprite.at(scale)
    }

    /// Fills an area with a checkerboard. A cell starts at `corner`.
    pub fn paint_board(&self, painter: &egui::Painter, area: Rect, corner: Pos2, board: Checkerboard) {
        let [even, odd] = board.colors;
        painter.rect_filled(area, 0.0, even);
        let position = |pos: Pos2| ((pos - corner) / (board.cell * 2.0)).to_pos2();
        let part = Rect::from_min_max(position(area.min), position(area.max));
        painter.image(self.checker.id(), area, part, odd);
    }

    /// `pixels` is the color of lines between pixels, and `lines` are drawn on top
    /// of those. `tiled` says in which directions the sprite is repeated.
    pub fn paint(
        &self,
        painter: &egui::Painter,
        viewport: Rect,
        board: Checkerboard,
        pixels: Option<Color32>,
        lines: Option<GridLines>,
        tiled: Tiled,
    ) {
        let rect = self.sprite_rect(viewport);
        // Repeats as far as anyone can see.
        let mut area = rect;
        if tiled.x {
            (area.min.x, area.max.x) = (viewport.min.x, viewport.max.x);
        }
        if tiled.y {
            (area.min.y, area.max.y) = (viewport.min.y, viewport.max.y);
        }
        self.paint_picture(painter, viewport, area, board, None);
        for patch in &self.patches {
            let Region { x, y, width, height } = patch.region;
            let bounds = Bounds { x: x as i32, y: y as i32, width: width as i32, height: height as i32 };
            let place = self.screen_rect(bounds, viewport);
            // On every repetition that can be seen.
            let shifts = |on: bool, from: f32, to: f32, start: f32, end: f32, size: f32| match on {
                true => ((from - end) / size).ceil() as i32..=((to - start) / size).floor() as i32,
                false => 0..=0,
            };
            // Too many would take long, and nobody could see them.
            let tiled = if rect.size().min_elem() < 32.0 { Tiled::default() } else { tiled };
            let down = shifts(tiled.y, viewport.top(), viewport.bottom(), place.top(), place.bottom(), rect.height());
            for down in down {
                let across = shifts(tiled.x, viewport.left(), viewport.right(), place.left(), place.right(), rect.width());
                for across in across {
                    let place = place.translate(vec2(across as f32, down as f32) * rect.size());
                    let painter = painter.with_clip_rect(place.intersect(painter.clip_rect()));
                    self.paint_picture(&painter, viewport, area, board, Some((patch, place)));
                }
            }
        }

        if let Some(color) = pixels.filter(|_| self.zoom >= GRID_FROM_ZOOM) {
            let line = Stroke::new(1.0, color);
            paint_grid(painter, rect.min, area, viewport, self.scale(), line);
        }
        if let Some(GridLines { grid, color }) = lines {
            let step = vec2(grid.width as f32, grid.height as f32) * self.scale();
            if step.min_elem() >= CELL_FROM {
                let corner = rect.min + vec2(grid.x as f32, grid.y as f32) * self.scale();
                let line = Stroke::new(1.0, color);
                if grid.isometric {
                    paint_diamonds(painter, corner, rect, viewport, step, line);
                } else {
                    paint_grid(painter, corner, rect, viewport, step, line);
                }
            }
        }
        let border = Stroke::new(1.0, Color32::BLACK);
        painter.rect_stroke(rect, 0.0, border, StrokeKind::Outside);
    }

    /// Everything that the sprite is shown with, in an area that it may repeat in.
    /// With a patch, that takes the place of the artwork.
    fn paint_picture(
        &self,
        painter: &egui::Painter,
        viewport: Rect,
        area: Rect,
        board: Checkerboard,
        patch: Option<(&Patch, Rect)>,
    ) {
        let rect = self.sprite_rect(viewport);
        let position = |pos: Pos2| ((pos - rect.min) / rect.size()).to_pos2();
        let unit = Rect::from_min_max(position(area.min), position(area.max));
        let whole = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
        self.paint_board(painter, area, rect.min, board);
        let scale = painter.pixels_per_point() * self.zoom;
        let onion = |front: bool| {
            if let Some((picture, _)) = self.onion.as_ref().filter(|onion| onion.1 == front) {
                painter.image(picture.at(scale), area, unit, Color32::WHITE);
            }
        };
        let mut patches = patch.iter().flat_map(|(patch, place)| patch.pictures.iter().map(move |picture| (picture, *place)));
        let mut artwork = |picture: &Picture| match patches.next() {
            Some((texture, place)) => painter.image(texture.id(), place, whole, Color32::WHITE),
            None => painter.image(picture.at(scale), area, unit, Color32::WHITE),
        };
        if self.pieces.is_empty() {
            onion(false);
            artwork(&self.sprite);
        }
        for piece in &self.pieces {
            match piece {
                Shown::Onion => onion(false),
                Shown::Artwork { picture, .. } => {
                    artwork(picture);
                }
                Shown::Reference { texture, area, opacity } => {
                    let place = |x: f64, y: f64| self.screen_position((x, y), viewport);
                    let target = Rect::from_two_pos(
                        place(area.x, area.y),
                        place(area.x + area.width, area.y + area.height),
                    );
                    let painter = painter.with_clip_rect(rect.intersect(painter.clip_rect()));
                    painter.image(texture.id(), target, whole, Color32::from_white_alpha(*opacity));
                }
            }
        }
        onion(true);
    }

    /// Draws the lines around what the brush would touch, given as corners of
    /// pixels. They are black and white if there is no other color for them.
    pub fn paint_brush(
        &self,
        painter: &egui::Painter,
        viewport: Rect,
        lines: &[[(i32, i32); 2]],
        color: Option<Color32>,
    ) {
        let corner = self.sprite_rect(viewport).min;
        let on_screen = |(x, y): (i32, i32)| corner + vec2(x as f32, y as f32) * self.scale();
        let around = color.is_none().then_some((3.0, Color32::BLACK));
        for (width, color) in around.into_iter().chain([(1.0, color.unwrap_or(Color32::WHITE))]) {
            for line in lines {
                let [a, b] = line.map(on_screen);
                // Fills the corners too.
                let rect = Rect::from_two_pos(a, b).expand(width / 2.0);
                painter.rect_filled(rect, 0.0, color);
            }
        }
    }
}

/// The next zoom level in or out.
pub fn next_zoom(zoom: f32, zoom_in: bool) -> Option<f32> {
    let mut levels = LEVELS.iter().copied();
    if zoom_in { levels.find(|level| *level > zoom) } else { levels.rfind(|level| *level < zoom) }
}

/// Lines every `step` points from `corner`, within `area` where it is visible.
fn paint_grid(
    painter: &egui::Painter,
    corner: Pos2,
    area: Rect,
    viewport: Rect,
    step: Vec2,
    line: Stroke,
) {
    let visible = area.intersect(viewport);
    let first = ((visible.min - corner) / step).ceil();
    let last = ((visible.max - corner) / step).floor();
    for x in first.x as i32..=last.x as i32 {
        painter.vline(corner.x + x as f32 * step.x, visible.y_range(), line);
    }
    for y in first.y as i32..=last.y as i32 {
        painter.hline(visible.x_range(), corner.y + y as f32 * step.y, line);
    }
}

/// The same for cells that are diamonds in boxes as large as `step`.
fn paint_diamonds(
    painter: &egui::Painter,
    corner: Pos2,
    area: Rect,
    viewport: Rect,
    step: Vec2,
    line: Stroke,
) {
    let visible = area.intersect(viewport);
    if !visible.is_positive() {
        return;
    }
    let painter = painter.with_clip_rect(visible.intersect(painter.clip_rect()));
    // All of them go through the middle of the upper side of some box.
    let start = corner.x + step.x / 2.0;
    for direction in [1.0, -1.0] {
        let shift = |y: f32| direction * (y - corner.y) / step.y * step.x;
        let (top, bottom) = (shift(visible.top()), shift(visible.bottom()));
        let first = ((visible.left() - start - top.max(bottom)) / step.x).ceil();
        let last = ((visible.right() - start - top.min(bottom)) / step.x).floor();
        for index in first as i32..=last as i32 {
            let x = start + index as f32 * step.x;
            painter.line_segment([pos2(x + top, visible.top()), pos2(x + bottom, visible.bottom())], line);
        }
    }
}

fn dimmed<'a>(dim: &Option<Dim>, sprite: &'a Sprite) -> Cow<'a, Sprite> {
    match dim {
        Some(dim) => Cow::Owned(sprite.faded(&dim.lit, dim.opacity)),
        None => Cow::Borrowed(sprite),
    }
}

fn flatten_piece(sprite: &Sprite, frame: usize, region: Region, onion: Option<&Image>) -> Image {
    match onion {
        Some(onion) => sprite.flatten_region_with(frame, region, onion),
        None => sprite.flatten_region(frame, region),
    }
}

fn size_of(sprite: &Sprite) -> Vec2 {
    vec2(sprite.width() as f32, sprite.height() as f32)
}

/// How large the pixels of a sprite are shown, in relation to their shorter side.
pub fn pixel_size(sprite: &Sprite) -> Vec2 {
    shape_size(sprite.pixel_shape())
}

/// The same for a shape.
pub fn shape_size(shape: PixelShape) -> Vec2 {
    let (width, height) = shape.size();
    vec2(width as f32, height as f32) / width.min(height) as f32
}
