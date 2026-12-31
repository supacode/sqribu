use std::{cmp::Reverse, ops::Range, sync::Arc};

use crate::{
    BlendMode, Color, ColorMode, ColorNames, ColorProfile, Grid, Image, Key, Pixel, PixelShape, Region, Slice, TRANSPARENT, Tag, Tile, Tileset, Trial, UserData, Uuid,
    blend::{blend, scale_u8}, cels::Cels, external_files::ExternalFiles, frame_palettes::FramePalettes, palette,
};

pub const MAX_FRAMES: usize = u16::MAX as usize;
pub const MAX_LAYERS: usize = u16::MAX as usize;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Frame {
    pub duration_ms: u16,
    /// The number of its palette, see [`Sprite::palette_of`].
    pub(crate) palette: usize,
}

impl Default for Frame {
    fn default() -> Self {
        Self { duration_ms: 100, palette: 0 }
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
    /// A picture to go by, of any size. It is not part of the artwork.
    Reference,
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
    /// tilemaps, a picture with a size of its own for references, and an unused blank for groups. Shared until drawn on, so
    /// copying a frame or a whole sprite costs next to nothing.
    pub(crate) cels: Cels,
    /// Whether new frames get links to its cels, instead of copies.
    pub continuous: bool,
    /// See [`Sprite::is_background`].
    pub(crate) background: bool,
    /// See [`Self::is_clipped`].
    pub(crate) clipped: bool,
    /// Whether it is only there for the shape of those that are clipped to it. Never
    /// in a document, only in sprites that something is drawn from.
    pub(crate) only_shape: bool,
    pub user_data: UserData,
    /// See [`Sprite::has_layer_ids`].
    pub(crate) id: Option<Uuid>,
    pub(crate) key: Key,
}

impl Layer {
    pub fn cel(&self, frame: usize) -> &Image {
        &self.cels[frame]
    }

    /// Multiplied with that of the layer.
    pub fn cel_opacity(&self, frame: usize) -> u8 {
        self.cels.opacity(frame)
    }

    /// How many layers further in front the cel is drawn, or behind if that is
    /// negative. See [`Sprite::drawing_order`].
    pub fn z_index(&self, frame: usize) -> i16 {
        self.cels.z_index(frame)
    }

    /// The color, text and properties of a cel. Linked ones share them.
    pub fn cel_user_data(&self, frame: usize) -> &UserData {
        self.cels.user_data(frame)
    }

    /// Whether another frame has the same cel.
    pub fn is_linked(&self, frame: usize) -> bool {
        self.cels.is_linked(frame)
    }

    pub fn are_linked(&self, a: usize, b: usize) -> bool {
        self.cels.are_linked(a, b)
    }

    /// The frames that have the same cel, with the given one.
    pub fn links(&self, frame: usize) -> impl Iterator<Item = usize> {
        self.cels.links(frame)
    }

    /// What tells the layer apart from all others, if this sprite has that.
    pub fn id(&self) -> Option<Uuid> {
        self.id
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
#[derive(Clone, Debug)]
pub struct Sprite {
    pub(crate) width: u32,
    pub(crate) height: u32,
    /// Bottom to top. A group sits right above its contents, which are the
    /// layers below it with a higher level.
    pub(crate) layers: Vec<Layer>,
    pub(crate) frames: Vec<Frame>,
    /// The one in use, which is that of the active frame.
    pub(crate) palette: Arc<[Color]>,
    /// What pixels of an indexed sprite looked like when they were drawn, by
    /// palette entry, if the palette has changed under them since. It is not
    /// saved. See [`crate::Document::remap_artwork`].
    pub(crate) former_colors: Option<Arc<[Color]>>,
    /// Of the palette in use.
    pub(crate) color_names: ColorNames,
    /// Those of other frames, if they differ.
    pub(crate) palettes: FramePalettes,
    pub(crate) color_mode: ColorMode,
    /// What the numbers of all colors stand for.
    pub(crate) color_profile: ColorProfile,
    pub(crate) tilesets: Vec<Tileset>,
    pub(crate) tags: Vec<Tag>,
    pub(crate) slices: Vec<Slice>,
    /// Whether each group is merged on its own before it goes onto what is
    /// below, which gives it an opacity and blend mode. Otherwise groups only
    /// organize layers. A setting of the whole file in Aseprite.
    pub(crate) blend_groups: bool,
    /// See [`Self::has_layer_ids`]. Also a setting of the file.
    pub(crate) layer_ids: bool,
    pub(crate) grid: Grid,
    /// See [`crate::SpriteProperties`]. In a box, as few sprites have any.
    pub(crate) user_data: Box<UserData>,
    pub(crate) external_files: ExternalFiles,
    pub(crate) pixel_shape: PixelShape,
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
                name: t!("names.first_layer").into(),
                kind: LayerKind::Image,
                level: 0,
                visible: true,
                locked: false,
                opacity: 255,
                blend: BlendMode::Normal,
                collapsed: false,
                cels: Cels::new(Arc::new(image), 1),
                continuous: false,
                background: false,
                clipped: false,
                only_shape: false,
                user_data: UserData::default(),
                id: None,
                key: Key::new(),
            }],
            frames: vec![Frame::default()],
            palette: palette::DEFAULT.into(),
            former_colors: None,
            color_names: ColorNames::default(),
            palettes: FramePalettes::default(),
            color_mode: ColorMode::Rgb,
            color_profile: ColorProfile::default(),
            tilesets: Vec::new(),
            tags: Vec::new(),
            slices: Vec::new(),
            blend_groups: false,
            layer_ids: false,
            grid: Grid::default(),
            user_data: Box::default(),
            external_files: ExternalFiles::default(),
            pixel_shape: PixelShape::default(),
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

    /// The one of the active frame. See also [`Self::palette_of`].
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

    /// Whether a plain image can hold everything in this sprite, as far as it
    /// can hold a palette. See also [`crate::ImageFormat::can_hold`].
    pub fn is_flat(&self) -> bool {
        let [layer] = &self.layers[..] else {
            return false;
        };
        self.frames.len() == 1
            && layer.kind == LayerKind::Image
            && !layer.background
            && !layer.clipped
            && layer.user_data.is_empty()
            && layer.visible
            && layer.opacity == 255
            && layer.cel_opacity(0) == 255
            && layer.z_index(0) == 0
            && layer.cel_user_data(0).is_empty()
            && layer.blend == BlendMode::Normal
            && !self.layer_ids
            && self.tilesets.is_empty()
            && self.tags.is_empty()
            && self.slices.is_empty()
            && self.user_data.is_empty()
            && self.pixel_shape == PixelShape::Square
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

    /// Whether neither the layer nor a group around it is hidden, or what one of them
    /// is clipped to.
    pub fn is_visible(&self, layer: usize) -> bool {
        let shows = |layer: usize| self.layers[layer].visible && self.base_of(layer).is_none_or(|base| self.layers[base].visible);
        shows(layer) && self.parents(layer).all(shows)
    }

    /// Whether the layer or a group around it is locked.
    pub fn is_locked(&self, layer: usize) -> bool {
        self.layers[layer].locked || self.parents(layer).any(|i| self.layers[i].locked)
    }

    /// [`Self::is_visible`] for every layer at once.
    fn visibility(&self) -> Vec<bool> {
        let mut hidden_level = None;
        let mut visible = vec![false; self.layers.len()];
        for (index, (layer, visible)) in self.layers.iter().zip(&mut visible).enumerate().rev() {
            if hidden_level.is_some_and(|hidden| layer.level > hidden) {
                continue;
            }
            *visible = layer.visible && self.base_of(index).is_none_or(|base| self.layers[base].visible);
            hidden_level = (!*visible).then_some(layer.level);
        }
        visible
    }

    /// Every layer from bottom to top, like our own order, but with groups before
    /// their contents. This is how Aseprite counts them.
    pub(crate) fn groups_first(&self) -> Vec<usize> {
        let mut order: Vec<usize> = (0..self.layers.len()).collect();
        order.sort_by_cached_key(|i| (self.contents(*i).start, Reverse(*i)));
        order
    }

    /// Every layer in the order they are drawn in on a frame. That is the order
    /// of the layers, except for cels with a z-index. It is added to the
    /// position of the layer among all of them, groups included. Where that
    /// gives the same, the higher z-index is in front. Groups that are merged on
    /// their own keep their contents together, and so do stacks of clipped layers.
    pub fn drawing_order(&self, frame: usize) -> Vec<usize> {
        if !self.has_clipping() && self.layers.iter().all(|layer| layer.z_index(frame) == 0) {
            return (0..self.layers.len()).collect();
        }
        let mut order = Vec::with_capacity(self.layers.len());
        self.drawing_tree(frame).iter().for_each(|node| node.list(&mut order));
        order
    }

    /// The same with what belongs together. Groups without anything inside are
    /// empty, or have their contents next to them.
    pub(crate) fn drawing_tree(&self, frame: usize) -> Vec<Node> {
        if self.blend_groups {
            return self.siblings(frame, 0..self.layers.len());
        }
        let clipping = self.has_clipping();
        if !clipping && self.layers.iter().all(|layer| layer.z_index(frame) == 0) {
            return (0..self.layers.len()).map(Node::new).collect();
        }
        // In or part of a stack, other than as its base.
        let is_base: Vec<bool> = (0..self.layers.len()).map(|layer| clipping && !self.clipped_to(layer).is_empty()).collect();
        let within = |layer: usize| {
            clipping && (self.base_of(layer).is_some() || self.parents(layer).any(|i| is_base[i] || self.base_of(i).is_some()))
        };
        let all = self.groups_first().into_iter().enumerate();
        let order = self.by_z_index(frame, all.filter(|(_, layer)| !within(*layer)).collect());
        order.into_iter().map(|layer| if is_base[layer] { self.node(frame, layer) } else { Node::new(layer) }).collect()
    }

    /// Sorts layers by their positions with the z-index added.
    fn by_z_index(&self, frame: usize, layers: Vec<(usize, usize)>) -> Vec<usize> {
        let mut keys: Vec<_> = layers
            .into_iter()
            .map(|(position, layer)| {
                let z_index = i64::from(self.layers[layer].z_index(frame));
                (position as i64 + z_index, z_index, layer)
            })
            .collect();
        keys.sort_unstable();
        keys.into_iter().map(|(_, _, layer)| layer).collect()
    }

    /// The layers right in a range, each with all that belongs to it.
    fn siblings(&self, frame: usize, range: Range<usize>) -> Vec<Node> {
        let mut siblings = Vec::new();
        let mut end = range.end;
        while end > range.start {
            siblings.push(end - 1);
            end = self.contents(end - 1).start;
        }
        siblings.reverse();
        let on_their_own = siblings.into_iter().enumerate().filter(|(_, layer)| self.base_of(*layer).is_none());
        self.by_z_index(frame, on_their_own.collect()).into_iter().map(|layer| self.node(frame, layer)).collect()
    }

    fn node(&self, frame: usize, layer: usize) -> Node {
        let inside = |layer: usize| self.siblings(frame, self.contents(layer));
        let clipped = self.by_z_index(frame, self.clipped_to(layer).into_iter().enumerate().collect());
        let clipped = clipped.into_iter().map(|layer| Node { layer, inside: inside(layer), clipped: Vec::new() });
        Node { layer, inside: inside(layer), clipped: clipped.collect() }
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
        if !self.contains(x, y) || self.layers[layer].is_reference() {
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

    /// The topmost visible layer that has something at a pixel, unless it is clipped away.
    pub fn layer_at(&self, frame: usize, x: i32, y: i32) -> Option<usize> {
        let visible = self.visibility();
        self.drawing_order(frame).into_iter().rev().find(|layer| {
            let drawn = visible[*layer] && self.layers[*layer].is_artwork();
            drawn && self.has_artwork_at(*layer, frame, x, y) && !self.is_clipped_away(*layer, frame, x, y)
        })
    }

    /// Whether a layer has something at a pixel, even if it can't be seen.
    pub fn has_artwork_at(&self, layer: usize, frame: usize, x: i32, y: i32) -> bool {
        self.pixel_at(layer, frame, x, y).is_some_and(|pixel| pixel[3] != 0)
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
        self.sample_with(frame, xs, ys, None, None)
    }

    /// Like [`Self::flatten_region`], with a picture as large as the sprite right
    /// above the background.
    pub fn flatten_region_with(&self, frame: usize, region: Region, picture: &Image) -> Image {
        let xs: Vec<u32> = (region.x..region.x + region.width).collect();
        let ys: Vec<u32> = (region.y..region.y + region.height).collect();
        self.sample_with(frame, &xs, &ys, Some(picture), None)
    }

    pub(crate) fn sample_with(
        &self,
        frame: usize,
        xs: &[u32],
        ys: &[u32],
        above_background: Option<&Image>,
        trial: Option<&Trial>,
    ) -> Image {
        let canvas = Sampling { sprite: self, frame, xs, ys, above_background, trial, visible: self.visibility(), palette: self.palette_of(frame) };
        // It stays `None` until something gets drawn.
        let mut picture = None;
        for node in self.drawing_tree(frame) {
            canvas.draw(&node, &mut picture);
        }
        let pixels = picture.unwrap_or_else(|| canvas.empty());
        Image::from_pixels(xs.len() as u32, ys.len() as u32, pixels)
    }
}

/// A layer with what is drawn together with it.
pub(crate) struct Node {
    layer: usize,
    /// Of a group that is put together on its own.
    inside: Vec<Node>,
    /// To this layer, from bottom to top.
    clipped: Vec<Node>,
}

impl Node {
    fn new(layer: usize) -> Self {
        Self { layer, inside: Vec::new(), clipped: Vec::new() }
    }

    fn list(&self, order: &mut Vec<usize>) {
        self.inside.iter().for_each(|node| node.list(order));
        order.push(self.layer);
        self.clipped.iter().for_each(|node| node.list(order));
    }
}

/// What the pixels are for, where the given columns and rows meet.
struct Sampling<'a> {
    sprite: &'a Sprite,
    frame: usize,
    xs: &'a [u32],
    ys: &'a [u32],
    above_background: Option<&'a Image>,
    trial: Option<&'a Trial>,
    visible: Vec<bool>,
    palette: &'a [Color],
}

impl Sampling<'_> {
    fn empty(&self) -> Vec<Color> {
        vec![TRANSPARENT; self.xs.len() * self.ys.len()]
    }

    /// Draws a layer with all that belongs to it onto a picture.
    fn draw(&self, node: &Node, picture: &mut Option<Vec<Color>>) {
        let layer = &self.sprite.layers[node.layer];
        let (opacity, mode) = if !layer.is_group() {
            (scale_u8(layer.opacity, layer.cels.opacity(self.frame)), self.sprite.blend_of(node.layer))
        } else if self.sprite.blend_groups {
            (layer.opacity, self.sprite.blend_of(node.layer))
        } else {
            (255, BlendMode::Normal)
        };
        if node.clipped.is_empty() && !layer.only_shape {
            return self.draw_alone(node, picture, opacity, mode);
        }
        if !self.visible[node.layer] {
            return;
        }
        let mut stack = None;
        self.draw_alone(node, &mut stack, 255, BlendMode::Normal);
        let Some(mut pixels) = stack else {
            return;
        };
        // As if the base had no holes, until all is on it.
        let shape: Vec<u8> = pixels.iter().map(|pixel| pixel[3]).collect();
        for pixel in &mut pixels {
            *pixel = if layer.only_shape || pixel[3] == 0 { TRANSPARENT } else { [pixel[0], pixel[1], pixel[2], 255] };
        }
        let mut stack = Some(pixels);
        node.clipped.iter().for_each(|node| self.draw(node, &mut stack));
        let target = picture.get_or_insert_with(|| self.empty());
        for (target, (source, alpha)) in target.iter_mut().zip(stack.into_iter().flatten().zip(shape)) {
            *target = blend(*target, [source[0], source[1], source[2], scale_u8(source[3], alpha)], opacity, mode);
        }
    }

    /// The same without what is clipped to it.
    fn draw_alone(&self, node: &Node, picture: &mut Option<Vec<Color>>, opacity: u8, mode: BlendMode) {
        let Self { sprite, frame, xs, ys, .. } = *self;
        let layer = &sprite.layers[node.layer];
        if layer.is_group() {
            let mut content = None;
            node.inside.iter().for_each(|node| self.draw(node, &mut content));
            if let Some(content) = content {
                let target = picture.get_or_insert_with(|| self.empty());
                for (target, source) in target.iter_mut().zip(content) {
                    *target = blend(*target, source, opacity, mode);
                }
            }
            return;
        }
        let cel = &layer.cels[frame];
        let trial = self.trial.filter(|trial| trial.is_on(node.layer));
        if !self.visible[node.layer] || (cel.is_blank() && trial.is_none()) || layer.is_reference() {
            return;
        }
        let target = picture.get_or_insert_with(|| self.empty());
        let draw = |target: &mut Color, pixel: Pixel| {
            if pixel[3] != 0 {
                *target = blend(*target, sprite.resolve_in(self.palette, pixel), opacity, mode);
            }
        };
        for (y, target) in ys.iter().zip(target.chunks_exact_mut(xs.len())) {
            if let Some(trial) = trial {
                for (x, target) in xs.iter().zip(target) {
                    draw(target, trial.pixel(sprite, frame, *x as i32, *y as i32));
                }
            } else if let Some(tileset) = layer.tileset() {
                let tileset = &sprite.tilesets[tileset];
                let (width, height) = (tileset.tile_width, tileset.tile_height);
                let start = (y / height * cel.width()) as usize;
                let row = &cel.pixels()[start..start + cel.width() as usize];
                for (x, target) in xs.iter().zip(target) {
                    let tile = Tile::from_pixel(row[(x / width) as usize]);
                    draw(target, tileset.pixel(tile, x % width, y % height));
                }
            } else {
                let start = *y as usize * sprite.width as usize;
                let row = &cel.pixels()[start..start + sprite.width as usize];
                for (x, target) in xs.iter().zip(target) {
                    draw(target, row[*x as usize]);
                }
            }
        }
        if let Some(picture) = self.above_background.filter(|_| layer.background) {
            let pixels = ys.iter().flat_map(|y| xs.iter().map(move |x| (*x as i32, *y as i32)));
            for (target, (x, y)) in target.iter_mut().zip(pixels) {
                let color = picture.get(x, y).unwrap_or(TRANSPARENT);
                *target = blend(*target, color, 255, BlendMode::Normal);
            }
        }
    }
}
