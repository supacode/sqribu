//! Pictures of cels in the timeline.

use std::{
    collections::HashMap,
    sync::{Arc, Weak},
};

use eframe::egui::{self, Color32, Context, Rect, TextureHandle, TextureId, TextureOptions, Ui, Vec2, pos2, vec2};
use egui::{WidgetInfo, accesskit::Role};
use sprite_core::{Area, Color, ColorMode, Image, Sprite};

use super::{App, theme};
use crate::{
    canvas::{Checkerboard, pixel_size},
    picture::to_texture,
};

/// How many are made at a time. The others come right after that, so that the
/// timeline never has to wait for a lot of them.
const AT_ONCE: usize = 48;
/// How many are kept, besides those that show.
const KEPT: usize = 1024;

/// What a picture is of, and how large it may get in pixels of the screen.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct Key {
    image: *const Image,
    /// The position in [`Base::palettes`].
    palette: usize,
    /// Which tileset, and which state of it.
    tiles: Option<(usize, u64)>,
    most: (u32, u32),
    cropped: bool,
}

struct Shown {
    /// Without holding on to it. As long as this is here, there is no other image
    /// at the same place, and drawing on this one puts it somewhere else.
    _image: Weak<Image>,
    area: Area,
    texture: Option<TextureHandle>,
    /// When it was needed last.
    pass: u64,
}

/// What all pictures depend on.
#[derive(PartialEq)]
struct Base {
    size: (u32, u32),
    /// Of all frames, if the sprite is indexed.
    palettes: Vec<Vec<Color>>,
    mode: ColorMode,
}

/// The pictures that were needed lately. Linked cels share theirs.
#[derive(Default)]
pub(super) struct CelPictures {
    base: Option<Base>,
    /// Which palette each frame has.
    palettes: Vec<usize>,
    /// The tiles as they were, and how often they have changed.
    tilesets: Vec<(Vec<Weak<Image>>, u64)>,
    shown: HashMap<Key, Shown>,
    pass: u64,
    made: usize,
}

impl CelPictures {
    /// Finds out what has changed since the last time.
    fn begin(&mut self, sprite: &Sprite) {
        self.pass += 1;
        self.made = 0;
        let mut palettes: Vec<Vec<Color>> = Vec::new();
        self.palettes.clear();
        if sprite.is_indexed() {
            for frame in 0..sprite.frames().len() {
                if frame == 0 || !sprite.share_palette(frame - 1, frame) {
                    palettes.push(sprite.palette_of(frame).to_vec());
                }
                self.palettes.push(palettes.len() - 1);
            }
        }
        let base = Base { size: (sprite.width(), sprite.height()), palettes, mode: sprite.color_mode() };
        if self.base.as_ref() != Some(&base) {
            self.shown.clear();
            self.base = Some(base);
        }
        self.tilesets.resize_with(sprite.tilesets().len(), Default::default);
        for ((known, version), set) in self.tilesets.iter_mut().zip(sprite.tilesets()) {
            let is_same = |(known, tile): (&Weak<Image>, &Arc<Image>)| known.as_ptr() == Arc::as_ptr(tile);
            if known.len() != set.tiles().len() || !known.iter().zip(set.tiles()).all(is_same) {
                *known = set.tiles().iter().map(Arc::downgrade).collect();
                *version += 1;
            }
        }
        if self.shown.len() > KEPT {
            let pass = self.pass;
            self.shown.retain(|_, shown| shown.pass + 1 >= pass);
        }
    }

    /// None if there is nothing on the cel, or while many others are being made.
    fn get(
        &mut self,
        ctx: &Context,
        sprite: &Sprite,
        (layer, frame): (usize, usize),
        most: (u32, u32),
        cropped: bool,
    ) -> Option<(TextureId, Vec2)> {
        let index = layer;
        let layer = &sprite.layers()[index];
        let image = layer.shared_cel(frame);
        let key = Key {
            image: Arc::as_ptr(&image),
            palette: self.palettes.get(frame).copied().unwrap_or(0),
            tiles: layer.tileset().map(|index| (index, self.tilesets.get(index).map_or(0, |set| set.1))),
            most,
            cropped,
        };
        let area = layer.area(frame);
        let known = self.shown.get_mut(&key).filter(|shown| shown.area == area);
        let shown = match known {
            Some(known) => known,
            None if self.made >= AT_ONCE => {
                ctx.request_repaint();
                return None;
            }
            None => {
                self.made += 1;
                let picture = sprite.cel_picture(index, frame, most, cropped);
                let options = TextureOptions::NEAREST;
                let texture = picture.map(|picture| ctx.load_texture("cel", to_texture(&picture), options));
                let new = Shown { _image: Arc::downgrade(&image), area, texture, pass: 0 };
                self.shown.insert(key, new);
                self.shown.get_mut(&key)?
            }
        };
        shown.pass = self.pass;
        shown.texture.as_ref().map(|texture| (texture.id(), texture.resolution_vec2()))
    }
}

/// So many pixels of the screen, for a texture that is not blurred by the last bit
/// of scaling.
fn pixels(ctx: &Context, size: Vec2, shape: Vec2) -> (u32, u32) {
    let size = size * ctx.pixels_per_point() / shape;
    (size.x.round().max(1.0) as u32, size.y.round().max(1.0) as u32)
}

/// How large a picture shows within some space.
fn fitted(size: Vec2, space: Vec2) -> Vec2 {
    size * (space / size).min_elem()
}

impl App {
    /// Has to come before the cels are shown.
    pub(super) fn begin_cel_pictures(&mut self) {
        self.project.cel_pictures.begin(self.project.doc.sprite());
    }

    /// How much space the picture of a cel takes in each direction, if they show.
    pub(super) fn cel_picture_size(&self) -> Option<f32> {
        let settings = &self.timeline_settings;
        settings.pictures.then(|| f32::from(settings.picture_size))
    }

    /// Paints what is on a cel into the middle of some space. Returns where, unless
    /// there is nothing to show yet.
    pub(super) fn paint_cel(&mut self, ui: &Ui, space: Rect, cel: (usize, usize), opacity: f32) -> Option<Rect> {
        let sprite = self.project.doc.sprite();
        let shape = pixel_size(sprite);
        let most = pixels(ui.ctx(), space.size(), shape);
        let cropped = self.timeline_settings.cropped;
        let (texture, size) = self.project.cel_pictures.get(ui.ctx(), sprite, cel, most, cropped)?;
        let rect = Rect::from_center_size(space.center(), fitted(size * shape, space.size()));
        let colors = theme::colors().checker;
        let board = Checkerboard { cell: Vec2::splat(4.0), zooms: false, colors };
        self.project.canvas.paint_board(ui.painter(), rect, rect.min, board);
        let unit = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
        ui.painter().image(texture, rect, unit, Color32::WHITE.gamma_multiply(opacity));
        Some(rect)
    }

    /// A larger picture of the cel under the pointer, for its tooltip.
    pub(super) fn enlarged_cel(&mut self, ui: &mut Ui, cel: (usize, usize)) {
        let side = f32::from(self.timeline_settings.enlarged_size);
        let sprite = self.project.doc.sprite();
        let shape = pixel_size(sprite);
        let whole = vec2(sprite.width() as f32, sprite.height() as f32) * shape;
        let space = fitted(whole, Vec2::splat(side)).max(Vec2::splat(8.0));
        let label = t!("cel_pictures.artwork_of_name_frame_frame_number", name = sprite.layers()[cel.0].name, frame_number = self.frame_number(cel.1));
        let (rect, response) = ui.allocate_exact_size(space, egui::Sense::hover());
        response.widget_info(|| WidgetInfo::labeled(Role::Image, true, &label));
        self.paint_cel(ui, rect, cel, 1.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sprite_core::Document;

    #[test]
    fn only_what_changes_is_made_again() {
        let ctx = Context::default();
        let mut doc = Document::new(8, 8);
        doc.stamp(1, 1, 1, [255, 0, 0, 255]);
        doc.add_frame(true);
        doc.add_tilemap(None, 4, 4);
        doc.stamp(1, 1, 1, [255, 0, 0, 255]);
        doc.commit();
        let mut pictures = CelPictures::default();
        // How many had to be made for all cels.
        let mut look = |doc: &Document| {
            pictures.begin(doc.sprite());
            for cel in [(0, 0), (0, 1), (1, 0), (1, 1)] {
                let shown = pictures.get(&ctx, doc.sprite(), cel, (32, 32), false);
                assert_eq!(shown.is_some(), cel != (1, 0), "{cel:?}");
            }
            pictures.made
        };
        // Copies share theirs. The empty one is remembered, too.
        assert_eq!((look(&doc), look(&doc)), (3, 0));
        // Without a new undo step, and within a tile.
        doc.stamp(2, 1, 1, [255, 0, 0, 255]);
        assert_eq!(look(&doc), 2);
        doc.commit();
        doc.select_layer(0);
        doc.stamp(2, 1, 1, [255, 0, 0, 255]);
        assert_eq!((look(&doc), look(&doc)), (1, 0));
        doc.stamp(3, 1, 1, [255, 0, 0, 255]);
        assert_eq!(look(&doc), 1);
        doc.commit();
        // Moving frames around changes none of them.
        doc.move_frames(&[0], 2);
        doc.move_frames(&[0], 2);
        assert_eq!(look(&doc), 0);
        doc.convert_to_indexed();
        assert_eq!(look(&doc), 4);
    }

    #[test]
    fn many_are_made_bit_by_bit_and_forgotten() {
        let ctx = Context::default();
        let mut doc = Document::new(2, 2);
        for frame in 0..100 {
            if frame > 0 {
                doc.add_frame(false);
            }
            doc.stamp(0, 0, 1, [frame, 0, 0, 255]);
        }
        doc.commit();
        let mut pictures = CelPictures::default();
        let mut passes = 0;
        for size in 0..20 {
            loop {
                pictures.begin(doc.sprite());
                passes += 1;
                let shown = |frame| pictures.get(&ctx, doc.sprite(), (0, frame), (32 + size, 32), false).is_some();
                if (0..100).map(shown).filter(|shown| *shown).count() == 100 {
                    break;
                }
            }
        }
        assert_eq!(passes, 60);
        assert!(pictures.shown.len() <= KEPT + 100);
    }
}
