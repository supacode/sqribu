//! A picture on its way to the screen, at any size.

use eframe::egui::{ColorImage, Context, TextureFilter, TextureHandle, TextureId, TextureOptions};
use sprite_core::{Image, Region, Shrinking};

use crate::shown;

/// How many smaller versions to have at most. The last one is a hundredth of the
/// picture or less, and nothing is ever shown that small.
pub const SMALLER: usize = 7;

/// How to get pictures ready.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Quality {
    /// Whether pixels are mixed when there are too many of them for the screen,
    /// instead of leaving some out.
    pub smooth: bool,
    /// Whether there have to be smaller versions for that. Down to half of its
    /// size, a picture can do without.
    pub smaller: bool,
}

impl Default for Quality {
    fn default() -> Self {
        Self { smooth: true, smaller: false }
    }
}

impl Quality {
    pub fn options(self) -> TextureOptions {
        // Goes on beyond the edges, for repeating the sprite.
        let sharp = TextureOptions::NEAREST_REPEAT;
        if self.smooth { TextureOptions { minification: TextureFilter::Linear, ..sharp } } else { sharp }
    }

    /// Of the smaller versions.
    fn count(self) -> usize {
        if self.smooth && self.smaller { SMALLER } else { 0 }
    }
}

pub struct Picture {
    texture: TextureHandle,
    /// Each with half the size of the one before.
    smaller: Vec<TextureHandle>,
    shrinking: Shrinking,
    quality: Quality,
}

impl Picture {
    pub fn new(ctx: &Context, image: &Image, quality: Quality) -> Self {
        let shrinking = Shrinking::new((image.width(), image.height()), quality.count());
        let load = |image: &Image| ctx.load_texture("picture", to_texture(image), quality.options());
        let region = whole(image);
        let smaller = shrinking.shrink(region, image).iter().map(|(_, image)| load(image)).collect();
        Self { texture: load(image), smaller, shrinking, quality }
    }

    /// Shows another picture, of any size.
    pub fn set(&mut self, ctx: &Context, image: &Image, quality: Quality) {
        let shrinking = Shrinking::new((image.width(), image.height()), quality.count());
        if shrinking != self.shrinking || quality != self.quality {
            *self = Self::new(ctx, image, quality);
            return;
        }
        self.texture.set(to_texture(image), quality.options());
        for (texture, (_, image)) in self.smaller.iter_mut().zip(self.shrinking.shrink(whole(image), image)) {
            texture.set(to_texture(&image), quality.options());
        }
    }

    /// The part to give to [`Self::set_part`] if a region has changed.
    pub fn reach(&self, region: Region) -> Region {
        self.shrinking.reach(region)
    }

    /// Brings part of it up to date.
    pub fn set_part(&mut self, region: Region, image: &Image) {
        let options = self.quality.options();
        let set = |texture: &mut TextureHandle, part: Region, image: &Image| {
            texture.set_partial([part.x as usize, part.y as usize], to_texture(image), options);
        };
        set(&mut self.texture, self.shrinking.reach(region), image);
        for (texture, (part, image)) in self.smaller.iter_mut().zip(self.shrinking.shrink(region, image)) {
            set(texture, part, &image);
        }
    }

    /// The version to draw with so many pixels of the screen to one of its own.
    pub fn at(&self, scale: f32) -> TextureId {
        // What is left to shrink is half at most, which the screen can do.
        let halves = (1.0 / scale).log2() + 0.001;
        let index = (halves.max(0.0) as usize).min(self.smaller.len());
        let smaller = index.checked_sub(1).map(|index| &self.smaller[index]);
        smaller.unwrap_or(&self.texture).id()
    }
}

fn whole(image: &Image) -> Region {
    Region { x: 0, y: 0, width: image.width(), height: image.height() }
}

/// A picture of the sprite, with its colors as the window needs them.
pub fn to_texture(image: &Image) -> ColorImage {
    let image = shown::sprite_image(image);
    let size = [image.width() as usize, image.height() as usize];
    ColorImage::from_rgba_unmultiplied(size, image.pixels().as_flattened())
}
