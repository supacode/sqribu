//! The frames of a sprite as pictures on their own, for playing them.

use eframe::egui::{Context, TextureHandle, TextureId};
use sprite_core::{Shrinking, Sprite};

use crate::picture::{Quality, SMALLER, to_texture};

/// Of all frames together, as they are kept. More would take too much memory.
const MOST_PIXELS: u64 = 1 << 24;
/// Sprites from here on take a while to put together.
const LARGE: u32 = 1 << 20;

struct Shown {
    texture: TextureHandle,
    /// Whether the frame has changed since.
    old: bool,
}

/// What the pictures were made for.
#[derive(Clone, Copy, Default, PartialEq)]
struct Kind {
    size: (u32, u32),
    /// How often the size is halved.
    halves: u32,
    smooth: bool,
}

/// The frames that have been shown, for as long as they stay the same.
#[derive(Default)]
pub struct Film {
    kind: Kind,
    frames: Vec<Option<Shown>>,
}

impl Film {
    pub fn forget(&mut self) {
        self.frames.clear();
    }

    pub fn has_changed(&mut self, frame: usize) {
        if let Some(Some(shown)) = self.frames.get_mut(frame) {
            shown.old = true;
        }
    }

    /// The picture of a frame, for showing it with so many pixels of the screen to
    /// one of its own. While the user is `busy`, that of a large sprite may be a
    /// little behind.
    pub fn frame(&mut self, ctx: &Context, sprite: &Sprite, frame: usize, scale: f32, smooth: bool, busy: bool) -> TextureId {
        let size = (sprite.width(), sprite.height());
        // The screen can do the last bit of shrinking.
        let halves = ((1.0 / scale).log2() + 0.001).clamp(0.0, SMALLER as f32) as u32;
        let kind = Kind { size, halves: if smooth { halves } else { 0 }, smooth };
        let count = sprite.frames().len();
        if kind != self.kind || self.frames.len() != count {
            self.kind = kind;
            self.frames.clear();
            self.frames.resize_with(count, || None);
        }
        let pixels = u64::from(size.0) * u64::from(size.1);
        if let Some(shown) = &self.frames[frame]
            && (!shown.old || busy && pixels > u64::from(LARGE))
        {
            return shown.texture.id();
        }
        if (pixels >> (2 * kind.halves)) * count as u64 > MOST_PIXELS {
            self.frames.fill_with(|| None);
        }
        let mut image = sprite.flatten(frame);
        let smaller = Shrinking::new(size, kind.halves as usize);
        if let Some((_, last)) = smaller.shrink(sprite.full_region(), &image).pop() {
            image = last;
        }
        let options = Quality { smooth, smaller: false }.options();
        let texture = ctx.load_texture("frame", to_texture(&image), options);
        let id = texture.id();
        self.frames[frame] = Some(Shown { texture, old: false });
        id
    }
}
