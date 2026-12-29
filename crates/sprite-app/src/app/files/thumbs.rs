//! Small pictures of files, made in the background.

use std::{
    collections::{HashMap, HashSet},
    path::{Path, PathBuf},
    sync::mpsc::{Receiver, Sender, channel},
};

use eframe::egui::{
    ColorImage, Context, TextureFilter, TextureHandle, TextureOptions, TextureWrapMode,
};
use sprite_core::{Color, Image, PixelShape};

use super::listing::{Item, Kind, Stamp};
use crate::{app::{images, palettes::read_palette}, shown};

/// Larger pictures are made smaller than this, in pixels.
const SIZE: u32 = 64;
/// Larger files are not worth the wait.
const MOST_BYTES: u64 = 1 << 28;
/// How many to keep if they are not on screen.
const KEPT: usize = 1000;
/// How many colors of a palette fit.
const COLORS: usize = 16;

pub(super) enum Thumb {
    Picture(TextureHandle),
    Palette(Vec<Color>),
}

enum Made {
    Picture(ColorImage),
    Palette(Vec<Color>),
}

struct Job {
    path: PathBuf,
    kind: Kind,
    stamp: Stamp,
}

type Done = (PathBuf, Stamp, Option<Made>);

#[derive(Default)]
pub(super) struct Thumbs {
    /// With the version of the file that was asked for. An older picture stays
    /// until the new one is there.
    thumbs: HashMap<PathBuf, (Stamp, Option<Thumb>)>,
    worker: Option<(Sender<Job>, Receiver<Done>)>,
}

impl Thumbs {
    /// The picture of a file. If there is none yet, it comes later.
    pub(super) fn get(&mut self, ctx: &Context, item: &Item) -> Option<&Thumb> {
        let known = self.thumbs.get(&item.path).is_some_and(|(stamp, _)| *stamp == item.stamp);
        if !known {
            let entry = self.thumbs.entry(item.path.clone()).or_default();
            entry.0 = item.stamp;
            if item.stamp.length <= MOST_BYTES {
                let (jobs, _) = self.worker.get_or_insert_with(|| start(ctx.clone()));
                let (path, kind, stamp) = (item.path.clone(), item.kind, item.stamp);
                // Without the worker there are no pictures, which is all right.
                let _ = jobs.send(Job { path, kind, stamp });
            }
        }
        self.thumbs.get(&item.path)?.1.as_ref()
    }

    /// Takes what has been made since the last time.
    pub(super) fn update(&mut self, ctx: &Context) {
        let Some((_, done)) = &self.worker else {
            return;
        };
        for (path, stamp, made) in done.try_iter() {
            let Some(entry) = self.thumbs.get_mut(&path).filter(|entry| entry.0 == stamp) else {
                continue;
            };
            entry.1 = made.map(|made| match made {
                Made::Palette(colors) => Thumb::Palette(colors),
                Made::Picture(image) => {
                    let options = TextureOptions {
                        magnification: TextureFilter::Nearest,
                        minification: TextureFilter::Linear,
                        wrap_mode: TextureWrapMode::ClampToEdge,
                        mipmap_mode: None,
                    };
                    Thumb::Picture(ctx.load_texture("file", shown::srgb_picture(image), options))
                }
            });
        }
    }

    /// Has all pictures made again.
    pub(super) fn forget(&mut self) {
        self.thumbs.clear();
    }

    /// Forgets those that are not on screen once there are many.
    pub(super) fn tidy(&mut self, on_screen: &HashSet<&Path>) {
        if self.thumbs.len() > KEPT + on_screen.len() {
            self.thumbs.retain(|path, _| on_screen.contains(path.as_path()));
        }
    }
}

fn start(ctx: Context) -> (Sender<Job>, Receiver<Done>) {
    let (jobs, todo) = channel::<Job>();
    let (results, done) = channel();
    std::thread::spawn(move || {
        for job in todo {
            let made = make(&job.path, job.kind);
            if results.send((job.path, job.stamp, made)).is_err() {
                return;
            }
            ctx.request_repaint();
        }
    });
    (jobs, done)
}

fn make(path: &Path, kind: Kind) -> Option<Made> {
    if kind == Kind::Palette {
        let (mut colors, _) = read_palette(path).ok()?;
        colors.truncate(COLORS);
        return Some(Made::Palette(colors));
    }
    let (image, shape) = images::read_picture(path).ok()?;
    Some(Made::Picture(shrink(&image, shape)))
}

/// Small enough for a list. Each pixel is the average of those it stands for.
fn shrink(image: &Image, shape: PixelShape) -> ColorImage {
    let (width, height) = (image.width(), image.height());
    // As it is shown, where pixels may not be square.
    let shown = (width * shape.size().0, height * shape.size().1);
    let longest = shown.0.max(shown.1).max(1);
    let target = longest.min(SIZE);
    let scaled = |length: u32| (length * target / longest).max(1);
    let size = (scaled(shown.0), scaled(shown.1));
    let pixels = image.pixels();
    let mut bytes = Vec::with_capacity((size.0 * size.1 * 4) as usize);
    for y in 0..size.1 {
        for x in 0..size.0 {
            let span = |at: u32, count: u32, length: u32| {
                let start = at * length / count;
                start..((at + 1) * length / count).max(start + 1)
            };
            let (mut color, mut alpha, mut count) = ([0_u64; 3], 0_u64, 0_u64);
            for row in span(y, size.1, height) {
                for column in span(x, size.0, width) {
                    let [r, g, b, a] = pixels[(row * width + column) as usize];
                    for (sum, channel) in color.iter_mut().zip([r, g, b]) {
                        *sum += u64::from(channel) * u64::from(a);
                    }
                    alpha += u64::from(a);
                    count += 1;
                }
            }
            bytes.extend(color.map(|sum| (sum / alpha.max(1)) as u8));
            bytes.push((alpha / count.max(1)) as u8);
        }
    }
    ColorImage::from_rgba_unmultiplied([size.0 as usize, size.1 as usize], &bytes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::Color32;
    use sprite_core::Sprite;

    #[test]
    fn pictures_shrink_and_keep_their_proportions() {
        let small = shrink(&Sprite::new(20, 10).flatten(0), PixelShape::Square);
        assert_eq!(small.resolution(), [20, 10]);
        let large = shrink(&Sprite::new(4096, 1000).flatten(0), PixelShape::Square);
        assert_eq!(large.resolution(), [64, 15]);
        assert_eq!(shrink(&Sprite::new(4096, 1).flatten(0), PixelShape::Square).resolution(), [64, 1]);
        let wide = shrink(&Sprite::new(20, 10).flatten(0), PixelShape::Wide);
        assert_eq!(wide.resolution(), [40, 10]);
        assert_eq!(shrink(&Sprite::new(4096, 4096).flatten(0), PixelShape::High).resolution(), [32, 64]);
        assert_eq!(shrink(&Sprite::new(4096, 4096).flatten(0), PixelShape::of(255, 1)).resolution(), [64, 1]);
        assert!(large.pixels().iter().all(|pixel| *pixel == Color32::TRANSPARENT));
    }
}
