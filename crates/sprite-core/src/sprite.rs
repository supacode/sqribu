use std::{ops::Range, sync::Arc};

use crate::{
    BlendMode, Color, ColorMode, Image, Pixel, Region, Slice, TRANSPARENT, Tag, Tile, Tileset,
    blend::blend, palette,
};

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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LayerKind {
    Image,
    Group,
    Tilemap {
        /// Position in [`Sprite::tilesets`].
        tileset: usize,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Layer {
    pub name: String,
    pub kind: LayerKind,
    /// How many groups the layer is in.
    pub level: u16,
    /// The layer's own switch. See also [`Sprite::is_visible`].
    pub visible: bool,
    /// The layer's own switch. See also [`Sprite::is_locked`].
    pub locked: bool,
    pub opacity: u8,
    pub blend: BlendMode,
    /// Whether the layer list hides this group's contents.
    pub collapsed: bool,
    /// One image per frame: sprite-sized for image layers, a grid of tiles for
    /// tilemaps, and an unused blank for groups. Shared until drawn on, so
    /// copying a frame or a whole sprite costs next to nothing.
    pub(crate) cels: Vec<Arc<Image>>,
}

impl Layer {
    pub fn cel(&self, frame: usize) -> &Image {
        &self.cels[frame]
    }

    pub fn is_group(&self) -> bool {
        self.kind == LayerKind::Group
    }

    pub fn tileset(&self) -> Option<usize> {
        match self.kind {
            LayerKind::Tilemap { tileset } => Some(tileset),
            _ => None,
        }
    }
}

/// Layers × frames. Always has at least one of each.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Sprite {
    pub(crate) width: u32,
    pub(crate) height: u32,
    /// Bottom to top. A group sits right above its contents, which are the
    /// layers below it with a higher level.
    pub(crate) layers: Vec<Layer>,
    pub(crate) frames: Vec<Frame>,
    pub(crate) palette: Arc<[Color]>,
    pub(crate) color_mode: ColorMode,
    pub(crate) tilesets: Vec<Tileset>,
    pub(crate) tags: Vec<Tag>,
    pub(crate) slices: Vec<Slice>,
    /// Whether each group is merged on its own before it goes onto what is
    /// below, which gives it an opacity and blend mode. Otherwise groups only
    /// organize layers. A setting of the whole file in Aseprite.
    pub(crate) blend_groups: bool,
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
                kind: LayerKind::Image,
                level: 0,
                visible: true,
                locked: false,
                opacity: 255,
                blend: BlendMode::Normal,
                collapsed: false,
                cels: vec![Arc::new(image)],
            }],
            frames: vec![Frame::default()],
            palette: palette::DEFAULT.into(),
            color_mode: ColorMode::Rgb,
            tilesets: Vec::new(),
            tags: Vec::new(),
            slices: Vec::new(),
            blend_groups: false,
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

    pub fn tilesets(&self) -> &[Tileset] {
        &self.tilesets
    }

    pub fn tags(&self) -> &[Tag] {
        &self.tags
    }

    pub fn slices(&self) -> &[Slice] {
        &self.slices
    }

    /// Whether a plain image can hold everything in this sprite.
    pub fn is_flat(&self) -> bool {
        let [layer] = &self.layers[..] else {
            return false;
        };
        self.frames.len() == 1
            && layer.kind == LayerKind::Image
            && layer.visible
            && layer.opacity == 255
            && layer.blend == BlendMode::Normal
            && !self.is_indexed()
            && self.tags.is_empty()
            && self.slices.is_empty()
    }

    // The layer tree.

    /// The layers inside a group, at any depth. Empty for other layers.
    pub fn contents(&self, layer: usize) -> Range<usize> {
        let level = self.layers[layer].level;
        let inside = self.layers[..layer].iter().rev();
        layer - inside.take_while(|l| l.level > level).count()..layer
    }

    /// The groups a layer is in, innermost first.
    pub fn parents(&self, layer: usize) -> impl Iterator<Item = usize> {
        let mut level = self.layers[layer].level;
        (layer + 1..self.layers.len()).filter(move |i| {
            let outer = self.layers[*i].level < level;
            if outer {
                level = self.layers[*i].level;
            }
            outer
        })
    }

    /// Whether neither the layer nor a group around it is hidden.
    pub fn is_visible(&self, layer: usize) -> bool {
        self.layers[layer].visible && self.parents(layer).all(|i| self.layers[i].visible)
    }

    /// Whether the layer or a group around it is locked.
    pub fn is_locked(&self, layer: usize) -> bool {
        self.layers[layer].locked || self.parents(layer).any(|i| self.layers[i].locked)
    }

    /// [`Self::is_visible`] for every layer at once.
    fn visibility(&self) -> Vec<bool> {
        let mut hidden_level = None;
        let mut visible = vec![false; self.layers.len()];
        for (layer, visible) in self.layers.iter().zip(&mut visible).rev() {
            if hidden_level.is_some_and(|hidden| layer.level > hidden) {
                continue;
            }
            hidden_level = (!layer.visible).then_some(layer.level);
            *visible = layer.visible;
        }
        visible
    }

    // Looking at the picture.

    pub fn contains(&self, x: i32, y: i32) -> bool {
        (0..self.width as i32).contains(&x) && (0..self.height as i32).contains(&y)
    }

    /// The tile of a tilemap layer covering a sprite pixel.
    pub fn tile_at(&self, layer: usize, frame: usize, x: i32, y: i32) -> Option<Tile> {
        let layer = &self.layers[layer];
        let tileset = &self.tilesets[layer.tileset()?];
        let cell = (
            x.div_euclid(tileset.tile_width as i32),
            y.div_euclid(tileset.tile_height as i32),
        );
        layer.cels[frame].get(cell.0, cell.1).map(Tile::from_pixel)
    }

    /// One pixel of one layer, looking through tiles.
    pub(crate) fn pixel_at(&self, layer: usize, frame: usize, x: i32, y: i32) -> Option<Pixel> {
        if !self.contains(x, y) {
            return None;
        }
        let Some(tileset) = self.layers[layer].tileset() else {
            return self.layers[layer].cels[frame].get(x, y);
        };
        let tile = self.tile_at(layer, frame, x, y)?;
        let tileset = &self.tilesets[tileset];
        let (x, y) = (x as u32 % tileset.tile_width, y as u32 % tileset.tile_height);
        Some(tileset.pixel(tile, x, y))
    }

    /// The visible colour of one pixel.
    pub fn color_at(&self, frame: usize, x: i32, y: i32) -> Option<Color> {
        self.contains(x, y)
            .then(|| self.sample(frame, &[x as u32], &[y as u32]).pixels()[0])
    }

    /// The palette entry a layer has at a pixel, in an indexed sprite.
    pub fn index_at(&self, layer: usize, frame: usize, x: i32, y: i32) -> Option<usize> {
        let pixel = self.pixel_at(layer, frame, x, y)?;
        (self.is_indexed() && pixel[3] != 0).then_some(pixel[0].into())
    }

    /// The topmost visible layer that has something at a pixel.
    pub fn layer_at(&self, frame: usize, x: i32, y: i32) -> Option<usize> {
        let visible = self.visibility();
        (0..self.layers.len()).rev().find(|layer| {
            let drawn = visible[*layer] && !self.layers[*layer].is_group();
            drawn && self.pixel_at(*layer, frame, x, y).is_some_and(|pixel| pixel[3] != 0)
        })
    }

    /// A tile's picture in plain colours.
    pub fn tile_image(&self, tileset: usize, tile: usize) -> Image {
        self.tilesets[tileset].tiles[tile].map(|pixel| self.resolve(pixel))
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
        let xs: Vec<u32> = (region.x..region.x + region.width).collect();
        let ys: Vec<u32> = (region.y..region.y + region.height).collect();
        self.sample(frame, &xs, &ys)
    }

    /// Like [`Self::flatten`], for the pixels where the given columns and rows
    /// meet. They must lie within the sprite.
    pub fn sample(&self, frame: usize, xs: &[u32], ys: &[u32]) -> Image {
        // The picture so far, then one for each group being put together.
        // They stay `None` until something gets drawn.
        let mut pictures: Vec<Option<Vec<Color>>> = vec![None];
        let empty = || vec![TRANSPARENT; xs.len() * ys.len()];

        for (layer, visible) in self.layers.iter().zip(self.visibility()) {
            let level = if self.blend_groups {
                usize::from(layer.level)
            } else {
                0
            };
            if layer.is_group() {
                // Its contents came just before it.
                if pictures.len() == level + 2
                    && let Some(content) = pictures.pop().flatten()
                {
                    let target = pictures[level].get_or_insert_with(empty);
                    for (target, source) in target.iter_mut().zip(content) {
                        *target = blend(*target, source, layer.opacity, layer.blend);
                    }
                }
                continue;
            }
            let cel = &layer.cels[frame];
            if !visible || cel.is_blank() {
                continue;
            }
            if pictures.len() <= level {
                pictures.resize_with(level + 1, || None);
            }
            let target = pictures[level].get_or_insert_with(empty);
            let draw = |target: &mut Color, pixel: Pixel| {
                if pixel[3] != 0 {
                    *target = blend(*target, self.resolve(pixel), layer.opacity, layer.blend);
                }
            };
            for (y, target) in ys.iter().zip(target.chunks_exact_mut(xs.len())) {
                if let Some(tileset) = layer.tileset() {
                    let tileset = &self.tilesets[tileset];
                    let (width, height) = (tileset.tile_width, tileset.tile_height);
                    let start = (y / height * cel.width()) as usize;
                    let row = &cel.pixels()[start..start + cel.width() as usize];
                    for (x, target) in xs.iter().zip(target) {
                        let tile = Tile::from_pixel(row[(x / width) as usize]);
                        draw(target, tileset.pixel(tile, x % width, y % height));
                    }
                } else {
                    let start = *y as usize * self.width as usize;
                    let row = &cel.pixels()[start..start + self.width as usize];
                    for (x, target) in xs.iter().zip(target) {
                        draw(target, row[*x as usize]);
                    }
                }
            }
        }
        let pixels = pictures.swap_remove(0).unwrap_or_else(empty);
        Image::from_pixels(xs.len() as u32, ys.len() as u32, pixels)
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
