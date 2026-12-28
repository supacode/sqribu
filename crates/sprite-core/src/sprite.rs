use std::sync::Arc;

use crate::{Color, Image, Region, TRANSPARENT, palette};

pub const MAX_FRAMES: usize = u16::MAX as usize;
pub const MAX_LAYERS: usize = u16::MAX as usize;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Frame {
    pub duration_ms: u16,
}

impl Default for Frame {
    fn default() -> Self {
        Self { duration_ms: 100 }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Layer {
    pub name: String,
    pub visible: bool,
    pub locked: bool,
    pub opacity: u8,
    /// One sprite-sized image per frame. Shared until drawn on, so copying a
    /// frame or a whole sprite costs next to nothing.
    pub(crate) cels: Vec<Arc<Image>>,
}

impl Layer {
    pub fn cel(&self, frame: usize) -> &Image {
        &self.cels[frame]
    }
}

/// Layers × frames. Always has at least one of each.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Sprite {
    pub(crate) width: u32,
    pub(crate) height: u32,
    /// Bottom to top.
    pub(crate) layers: Vec<Layer>,
    pub(crate) frames: Vec<Frame>,
    pub(crate) palette: Arc<[Color]>,
}

impl Sprite {
    pub fn new(width: u32, height: u32) -> Self {
        Self::from_image(Image::new(width, height))
    }

    pub fn from_image(image: Image) -> Self {
        Self {
            width: image.width(),
            height: image.height(),
            layers: vec![Layer {
                name: "Layer 1".into(),
                visible: true,
                locked: false,
                opacity: 255,
                cels: vec![Arc::new(image)],
            }],
            frames: vec![Frame::default()],
            palette: palette::DEFAULT.into(),
        }
    }

    pub fn width(&self) -> u32 {
        self.width
    }

    pub fn height(&self) -> u32 {
        self.height
    }

    pub fn layers(&self) -> &[Layer] {
        &self.layers
    }

    pub fn frames(&self) -> &[Frame] {
        &self.frames
    }

    pub fn palette(&self) -> &[Color] {
        &self.palette
    }

    /// Whether a plain image can hold everything in this sprite.
    pub fn is_flat(&self) -> bool {
        let [layer] = &self.layers[..] else {
            return false;
        };
        self.frames.len() == 1 && layer.visible && layer.opacity == 255
    }

    pub fn contains(&self, x: i32, y: i32) -> bool {
        (0..self.width as i32).contains(&x) && (0..self.height as i32).contains(&y)
    }

    /// The visible colour of one pixel.
    pub fn color_at(&self, frame: usize, x: i32, y: i32) -> Option<Color> {
        let mut color = self.contains(x, y).then_some(TRANSPARENT)?;
        for layer in self.layers.iter().filter(|l| l.visible) {
            if let Some(source) = layer.cels[frame].get(x, y) {
                color = blend(color, source, layer.opacity);
            }
        }
        Some(color)
    }

    pub fn full_region(&self) -> Region {
        Region {
            x: 0,
            y: 0,
            width: self.width,
            height: self.height,
        }
    }

    /// All visible layers of one frame, merged.
    pub fn flatten(&self, frame: usize) -> Image {
        self.flatten_region(frame, self.full_region())
    }

    /// Like [`Self::flatten`], for a region that lies within the sprite.
    pub fn flatten_region(&self, frame: usize, region: Region) -> Image {
        let width = region.width as usize;
        let mut out = vec![TRANSPARENT; width * region.height as usize];
        for layer in self.layers.iter().filter(|l| l.visible) {
            let cel = &layer.cels[frame];
            if cel.is_blank() {
                continue;
            }
            for (row, target) in out.chunks_exact_mut(width).enumerate() {
                let start = (region.y as usize + row) * self.width as usize + region.x as usize;
                let source = &cel.pixels()[start..start + width];
                for (target, source) in target.iter_mut().zip(source) {
                    *target = blend(*target, *source, layer.opacity);
                }
            }
        }
        Image::from_pixels(region.width, region.height, out)
    }

    /// Every frame side by side, wrapping into rows when that gets too wide.
    /// `None` if the result would be unreasonably large.
    pub fn sheet(&self) -> Option<Image> {
        const MAX_SIDE: u32 = 16_384;
        const MAX_PIXELS: usize = 1 << 28;
        let count = self.frames.len() as u32;
        let columns = (MAX_SIDE / 2 / self.width).clamp(1, count);
        let rows = count.div_ceil(columns);
        let (width, height) = (columns * self.width, rows.checked_mul(self.height)?);
        let pixels = width as usize * height as usize;
        if height > MAX_SIDE || pixels > MAX_PIXELS {
            return None;
        }

        let mut out = vec![TRANSPARENT; pixels];
        for frame in 0..count {
            let image = self.flatten(frame as usize);
            let left = (frame % columns * self.width) as usize;
            let top = (frame / columns * self.height) as usize;
            for (y, row) in image.pixels().chunks_exact(self.width as usize).enumerate() {
                let start = (top + y) * width as usize + left;
                out[start..start + row.len()].copy_from_slice(row);
            }
        }
        Some(Image::from_pixels(width, height, out))
    }
}

pub(crate) fn scale_u8(a: u8, b: u8) -> u8 {
    ((u32::from(a) * u32::from(b) + 127) / 255) as u8
}

/// Draws `source`, faded by `opacity`, over `under`.
fn blend(under: Color, source: Color, opacity: u8) -> Color {
    let alpha = scale_u8(source[3], opacity);
    if alpha == 0 {
        return under;
    }
    if alpha == 255 || under[3] == 0 {
        return [source[0], source[1], source[2], alpha];
    }
    let out = i32::from(alpha) + i32::from(under[3]) - i32::from(scale_u8(alpha, under[3]));
    let mix = |below: u8, above: u8| {
        let (below, above) = (i32::from(below), i32::from(above));
        (below + (above - below) * i32::from(alpha) / out) as u8
    };
    [
        mix(under[0], source[0]),
        mix(under[1], source[1]),
        mix(under[2], source[2]),
        out as u8,
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blending() {
        let red = [255, 0, 0, 255];
        let blue = [0, 0, 255, 255];
        assert_eq!(blend(red, blue, 255), blue);
        assert_eq!(blend(red, blue, 0), red);
        assert_eq!(blend(TRANSPARENT, blue, 128), [0, 0, 255, 128]);
        assert_eq!(blend(red, blue, 128), [127, 0, 128, 255]);
        assert_eq!(blend(red, TRANSPARENT, 255), red);
    }
}
