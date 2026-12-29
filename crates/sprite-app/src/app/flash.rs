//! Showing for a moment which layer has been selected.

use eframe::egui::{Color32, Painter, Rect, TextureHandle, TextureOptions, pos2};
use sprite_core::{Color, Image, Sprite, TRANSPARENT};

use super::App;
use crate::picture::to_texture;

/// In seconds.
const TIME: f64 = 0.4;
/// The most pixels in each direction. Larger pictures are made smaller, as they
/// take a while otherwise.
const MOST: u32 = 1024;

/// The artwork of a layer while it flashes.
pub(super) struct Flash {
    texture: TextureHandle,
    /// When it began, once it shows.
    start: Option<f64>,
}

/// Black where something is light and white where it is dark, so that it stands
/// out from itself.
fn contrast([r, g, b, a]: Color) -> Color {
    let light = u32::from(r) * 3 + u32::from(g) * 6 + u32::from(b);
    if a == 0 {
        TRANSPARENT
    } else if light > 1280 {
        [0, 0, 0, a]
    } else {
        [255, 255, 255, a]
    }
}

/// What a layer has on a frame, whether it is visible or not. For a group that is
/// all that shows of its contents.
fn picture(sprite: &Sprite, layer: usize, frame: usize) -> Option<Image> {
    if !sprite.layers()[layer].is_group() {
        return sprite.cel_picture(layer, frame, (MOST, MOST), false);
    }
    let within = sprite.with_only(&sprite.with_contents(&[layer]));
    let scale = (f64::from(MOST) / f64::from(sprite.width().max(sprite.height()))).min(1.0);
    let places = |size: u32| -> Vec<u32> {
        let count = ((f64::from(size) * scale) as u32).max(1);
        (0..count).map(|at| (u64::from(at) * u64::from(size) / u64::from(count)) as u32).collect()
    };
    let image = within.sample(frame, &places(sprite.width()), &places(sprite.height()));
    (!image.is_blank()).then_some(image)
}

impl App {
    /// Has the active layer flash, for when the user has just gone to it.
    pub(super) fn flash_layer(&mut self) {
        self.project.flash = None;
        if !self.display.flash || self.project.playback.is_some() {
            return;
        }
        let doc = &self.project.doc;
        if let Some(image) = picture(doc.sprite(), doc.active_layer(), doc.active_frame()) {
            let pixels = image.pixels().iter().map(|color| contrast(*color)).collect();
            let image = to_texture(&Image::from_pixels(image.width(), image.height(), pixels));
            let texture = self.ctx.load_texture("flash", image, TextureOptions::NEAREST);
            self.project.flash = Some(Flash { texture, start: None });
            self.ctx.request_repaint();
        }
    }

    pub(super) fn paint_flash(&mut self, painter: &Painter) {
        let now = painter.ctx().input(|i| i.time);
        let Some(flash) = &mut self.project.flash else {
            return;
        };
        let passed = now - *flash.start.get_or_insert(now);
        if passed >= TIME {
            self.project.flash = None;
            return;
        }
        let rect = self.project.canvas.sprite_rect(self.canvas_rect);
        let unit = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
        let color = Color32::WHITE.gamma_multiply((1.0 - passed / TIME) as f32);
        painter.image(flash.texture.id(), rect, unit, color);
        painter.ctx().request_repaint();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sprite_core::Document;

    #[test]
    fn it_stands_out() {
        assert_eq!(contrast([250, 240, 230, 255]), [0, 0, 0, 255]);
        assert_eq!(contrast([10, 20, 200, 90]), [255, 255, 255, 90]);
        assert_eq!(contrast([9, 9, 9, 0]), TRANSPARENT);
    }

    #[test]
    fn groups_flash_with_what_is_in_them() {
        let mut doc = Document::new(3000, 2);
        doc.stamp(0, 0, 4, [255, 0, 0, 255]);
        doc.add_layer();
        doc.group_layers(&[0]);
        doc.toggle_layer_visible(1);
        let picture = |layer| picture(doc.sprite(), layer, 0);
        // Those that are hidden show as well, but not within a group.
        assert_eq!(picture(0).map(|image| image.width()), Some(1024));
        assert!(picture(1).is_none() && picture(2).is_none());
        doc.toggle_layer_visible(1);
        let image = super::picture(doc.sprite(), 1, 0).unwrap();
        assert_eq!((image.width(), image.get(0, 0), image.get(5, 0)), (1024, Some([255, 0, 0, 255]), Some(TRANSPARENT)));
    }
}
