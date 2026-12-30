//! Changing the size of the whole sprite, and turning it.
//!
//! Tilemaps always start at the corner of the sprite. Where a change moves them
//! by less than a tile, they are cut into tiles again. That keeps the picture,
//! but adds tiles to the tileset.

use std::{
    borrow::Cow,
    collections::{HashMap, HashSet},
    fmt,
    sync::Arc,
};

use crate::{
    Area, Bounds, Document, Image, Layer, LayerKind, MAX_SIZE, MAX_TILES, Pixel, Scaling, Selection,
    SliceKey, Sprite, TRANSPARENT, Tile, Tileset, Transform, cel_boxes::{in_pixels, in_units}, image::reachable, scaling,
    slice::MAX_EXTENT, tile_matching::TileFinder,
};

/// Most pixels a sprite may grow to, over all layers, frames and tiles.
pub(crate) const MAX_PIXELS: u64 = 1 << 29;

/// Why a sprite cannot be changed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CanvasError {
    TooLarge,
    TooManyTiles,
    TooManyFrames,
    TooManyLayers,
    Locked,
    OtherTileSize,
}

impl fmt::Display for CanvasError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::TooLarge => t!("core.canvas.all_layers_and_frames_together_would_get"),
            Self::TooManyTiles => {
                t!("core.canvas.the_artwork_would_have_to_be_cut")
            }
            Self::TooManyFrames => t!("core.canvas.a_sprite_cannot_have_that_many_frames"),
            Self::TooManyLayers => t!("core.canvas.a_sprite_cannot_have_that_many_layers"),
            Self::Locked => t!("core.canvas.the_layer_that_this_would_go_to"),
            Self::OtherTileSize => t!("core.canvas.the_tiles_of_the_other_tileset_have"),
        })
    }
}

impl std::error::Error for CanvasError {}

type Size = (u32, u32);

/// A tileset on its way into the new sprite.
struct Tiles {
    old: Tileset,
    new: Tileset,
    /// Where to find each picture, once that matters.
    known: Option<TileFinder>,
}

impl Tiles {
    /// Cuts a picture as large as the sprite into tiles.
    fn cut(&mut self, picture: &Image) -> Result<Image, CanvasError> {
        let set = &mut self.new;
        let known = self.known.get_or_insert_with(|| TileFinder::new(set));
        let grid = set.grid_size(picture.width(), picture.height());
        let Some(painted) = picture.painted_bounds() else {
            return Ok(Image::new(grid.0, grid.1));
        };
        let (width, height) = (set.tile_width as i32, set.tile_height as i32);
        let cell = |x: i32, y: i32| (x.div_euclid(width), y.div_euclid(height));
        let area = Bounds::around(
            cell(painted.x, painted.y),
            cell(painted.x + painted.width - 1, painted.y + painted.height - 1),
        );
        let mut cells = Vec::with_capacity(area.width as usize * area.height as usize);
        for row in area.y..area.y + area.height {
            for column in area.x..area.x + area.width {
                let bounds = Bounds {
                    x: column * width,
                    y: row * height,
                    width,
                    height,
                };
                let tile = Image::from_fn(bounds, |x, y| {
                    let pixel = picture.get_anywhere(x, y);
                    pixel.filter(|p| p[3] != 0).unwrap_or(TRANSPARENT)
                });
                if tile.is_blank() {
                    cells.push(TRANSPARENT);
                    continue;
                }
                let found = match known.find(set, &tile) {
                    Some(found) => found,
                    None if set.tiles.len() >= MAX_TILES => return Err(CanvasError::TooManyTiles),
                    None => {
                        let (tile, index) = (Arc::new(tile), set.tiles.len());
                        known.add(&tile, index);
                        set.tiles.push(tile);
                        Tile { index: index as u16, ..Tile::EMPTY }
                    }
                };
                cells.push(found.to_pixel());
            }
        }
        let cells = Image::from_pixels(area.width as u32, area.height as u32, cells);
        Ok(Image::placed(grid, (area.x, area.y), &cells))
    }
}

/// What a tilemap looks like, also where its tiles reach past the sprite.
pub(crate) fn picture_of(set: &Tileset, cel: &Image, size: Size) -> Image {
    picture_at((0, 0), set, cel, size)
}

/// The same with its corner at a pixel of the sprite.
pub(crate) fn picture_at(corner: (i32, i32), set: &Tileset, cel: &Image, size: Size) -> Image {
    let (width, height) = (set.tile_width as i32, set.tile_height as i32);
    let area = cel.painted_bounds().map(|cells| {
        let bounds = Bounds {
            x: cells.x * width + corner.0,
            y: cells.y * height + corner.1,
            width: cells.width * width,
            height: cells.height * height,
        };
        reachable(bounds, size)
    });
    let Some(area) = area.filter(|area| !area.is_empty()) else {
        return Image::new(size.0, size.1);
    };
    let picture = Image::from_fn(area, |x, y| {
        let (x, y) = (x - corner.0, y - corner.1);
        let cell = cel.get_anywhere(x.div_euclid(width), y.div_euclid(height));
        cell.map_or(TRANSPARENT, |cell| {
            let (x, y) = (x.rem_euclid(width), y.rem_euclid(height));
            set.pixel(Tile::from_pixel(cell), x as u32, y as u32)
        })
    });
    Image::placed(size, (area.x, area.y), &picture)
}

fn has_swapped_axes(cel: &Image) -> bool {
    cel.sheets().flatten().any(|pixel| Tile::from_pixel(*pixel).swap_axes)
}

/// Whether `offset` keeps the tiles of a tileset where the grid has them.
fn is_aligned(set: &Tileset, offset: (i32, i32)) -> bool {
    offset.0 % set.tile_width as i32 == 0 && offset.1 % set.tile_height as i32 == 0
}

impl Sprite {
    pub(crate) fn whole(&self) -> Bounds {
        Bounds {
            x: 0,
            y: 0,
            width: self.width as i32,
            height: self.height as i32,
        }
    }

    /// The same sprite with other pictures in it. `tilesets` are the new ones.
    /// Both functions get what there was, never anything blank, and images that
    /// were shared stay shared.
    fn rebuilt(
        &self,
        size: Size,
        tilesets: Vec<Tileset>,
        picture: impl Fn(&Image) -> Image,
        tilemap: impl Fn(&Image, &mut Tiles) -> Result<Image, CanvasError>,
    ) -> Result<Self, CanvasError> {
        let mut tiles: Vec<Tiles> = std::iter::zip(&self.tilesets, tilesets)
            .map(|(old, new)| Tiles {
                old: old.clone(),
                new,
                known: None,
            })
            .collect();
        let mut done: HashMap<(Option<usize>, *const Image), Arc<Image>> = HashMap::new();
        let blank = Arc::new(Image::new(size.0, size.1));
        let mut layers = self.layers.clone();
        for layer in layers.iter_mut().filter(|layer| layer.is_artwork()) {
            let tileset = layer.tileset();
            for cel in layer.cels.iter_mut() {
                // The old sprite keeps the images alive, so this stays unique.
                let key = (tileset, Arc::as_ptr(cel));
                if let Some(new) = done.get(&key) {
                    *cel = Arc::clone(new);
                    continue;
                }
                let new = match tileset {
                    None if cel.is_blank() => Arc::clone(&blank),
                    None => Arc::new(picture(cel)),
                    Some(index) if cel.is_blank() => {
                        let grid = tiles[index].new.grid_size(size.0, size.1);
                        Arc::new(Image::new(grid.0, grid.1))
                    }
                    Some(index) => Arc::new(tilemap(cel, &mut tiles[index])?),
                };
                done.insert(key, Arc::clone(&new));
                *cel = new;
            }
        }
        Ok(Self {
            width: size.0,
            height: size.1,
            layers,
            tilesets: tiles.into_iter().map(|tiles| tiles.new).collect(),
            ..self.clone()
        })
    }

    /// A cel of a layer with the tileset `from`, or none, for one that has `to`.
    /// Gives the latter more tiles if needed.
    pub(crate) fn converted(
        &mut self,
        cel: &Image,
        from: Option<usize>,
        to: Option<usize>,
    ) -> Result<Arc<Image>, CanvasError> {
        let size = (self.width, self.height);
        let picture = match from {
            Some(index) => picture_of(&self.tilesets[index], cel, size),
            None => cel.clone(),
        };
        let Some(to) = to else {
            return Ok(Arc::new(picture));
        };
        let set = &self.tilesets[to];
        let mut tiles = Tiles {
            old: set.clone(),
            new: set.clone(),
            known: None,
        };
        let cut = tiles.cut(&picture)?;
        self.tilesets[to] = tiles.new;
        Ok(Arc::new(cut))
    }

    /// Turns all of a layer's artwork into that of one with the tileset `to`, or
    /// none. Images that were shared stay shared. Fails if the tileset gets too
    /// large, or without one, the artwork.
    pub(crate) fn convert_layer(&mut self, layer: usize, to: Option<usize>) -> Result<(), CanvasError> {
        let size = (self.width, self.height);
        let from = self.layers[layer].tileset();
        // This also keeps the images alive, so that telling them apart works.
        let before = self.layers[layer].cels.clone();
        if to.is_none() {
            let mut seen = HashSet::new();
            let images = before.iter().filter(|cel| !cel.is_blank() && seen.insert(Arc::as_ptr(cel)));
            let more = images.count() as u64 * u64::from(size.0) * u64::from(size.1);
            if self.weight() + more > MAX_PIXELS {
                return Err(CanvasError::TooLarge);
            }
        }
        let mut tiles = to.map(|to| Tiles {
            old: self.tilesets[to].clone(),
            new: self.tilesets[to].clone(),
            known: None,
        });
        let mut done: HashMap<*const Image, Arc<Image>> = HashMap::new();
        let mut cels = before.clone();
        let unit = |tileset: Option<usize>| self.unit_of(tileset);
        let (from_unit, to_unit) = (unit(from), unit(to));
        cels.map_bounds(|old| Some(in_units(in_pixels(old, from_unit), to_unit)));
        for cel in cels.iter_mut() {
            let key = Arc::as_ptr(cel);
            if let Some(new) = done.get(&key) {
                *cel = Arc::clone(new);
                continue;
            }
            let picture = match from {
                Some(from) => Arc::new(picture_of(&self.tilesets[from], cel, size)),
                None => Arc::clone(cel),
            };
            *cel = match &mut tiles {
                Some(tiles) => Arc::new(tiles.cut(&picture)?),
                None => picture,
            };
            done.insert(key, Arc::clone(cel));
        }
        if let (Some(to), Some(tiles)) = (to, tiles) {
            self.tilesets[to] = tiles.new;
        }
        let layer = &mut self.layers[layer];
        layer.cels = cels;
        layer.kind = to.map_or(LayerKind::Image, |tileset| LayerKind::Tilemap { tileset });
        Ok(())
    }

    /// How many pixels the plain layers and tilesets take up in memory.
    pub(crate) fn weight(&self) -> u64 {
        let mut seen = HashSet::new();
        let area = u64::from(self.width) * u64::from(self.height);
        let images = self.layers.iter().filter(|l| l.kind == LayerKind::Image).flat_map(|l| l.cels.iter());
        let images = images.filter(|cel| !cel.is_blank() && seen.insert(Arc::as_ptr(cel)));
        let tiles = self.tilesets.iter().map(|set| {
            set.tiles.len() as u64 * u64::from(set.tile_width) * u64::from(set.tile_height)
        });
        images.map(|image| area + image.outside_size()).sum::<u64>() + tiles.sum::<u64>()
    }

    fn map_slices(&mut self, change: impl Fn(SliceKey) -> SliceKey) {
        for key in self.slices.iter_mut().flat_map(|slice| &mut slice.keys) {
            *key = change(*key);
        }
    }

    /// Whether any artwork reaches past the canvas.
    pub fn has_outside(&self) -> bool {
        let mut layers = self.layers.iter().filter(|layer| layer.is_artwork());
        layers.any(|layer| layer.cels.iter().any(|cel| cel.has_outside()))
    }

    /// Fails if there would be too much to keep in memory, unless it was more
    /// before. `stretched` is how many times as large the artwork gets.
    fn check_size(
        &self,
        size: Size,
        stretched: f64,
        tile_size: impl Fn(&Tileset) -> Size,
    ) -> Result<(), CanvasError> {
        let mut seen = HashSet::new();
        let images = self.layers.iter().filter(|l| l.kind == LayerKind::Image);
        let images = images.flat_map(|layer| layer.cels.iter());
        let area = |size: Size| u64::from(size.0) * u64::from(size.1);
        let mut new = 0;
        for image in images.filter(|cel| !cel.is_blank() && seen.insert(Arc::as_ptr(cel))) {
            new += area(size) + (image.outside_size() as f64 * stretched) as u64;
        }
        for set in &self.tilesets {
            new += set.tiles.len() as u64 * area(tile_size(set));
        }
        if new > MAX_PIXELS && new > self.weight() {
            return Err(CanvasError::TooLarge);
        }
        Ok(())
    }

    /// With other edges. Artwork outside of them is kept, or `cut` off.
    pub(crate) fn with_canvas(&self, bounds: Bounds, cut: bool) -> Result<Self, CanvasError> {
        let size = (bounds.width as u32, bounds.height as u32);
        self.check_size(size, 1.0, |set| (set.tile_width, set.tile_height))?;
        let on = |image: &Image, bounds: Bounds| {
            let image = image.on_canvas(bounds);
            if cut { image.without_outside() } else { image }
        };
        let mut new = self.rebuilt(
            size,
            self.tilesets.clone(),
            |image| on(image, bounds),
            |cel, tiles| {
                let old = &tiles.old;
                if !is_aligned(old, (bounds.x, bounds.y)) {
                    let picture = picture_of(old, cel, (self.width, self.height));
                    return tiles.cut(&on(&picture, bounds));
                }
                let grid = old.grid_size(size.0, size.1);
                let cells = Bounds {
                    x: bounds.x / old.tile_width as i32,
                    y: bounds.y / old.tile_height as i32,
                    width: grid.0 as i32,
                    height: grid.1 as i32,
                };
                Ok(on(cel, cells))
            },
        )?;
        new.map_cel_boxes(self, |old| {
            let place = Bounds { x: old.x - bounds.x, y: old.y - bounds.y, ..old };
            let kept = if cut { place.intersection(Bounds { x: 0, y: 0, ..bounds }) } else { place };
            (!kept.is_empty()).then_some(kept)
        });
        new.map_references(
            |_| None,
            |area| area.moved((bounds.x.saturating_neg(), bounds.y.saturating_neg())),
        );
        new.map_slices(|mut key| {
            let within = |position: i32| position.clamp(-MAX_EXTENT, MAX_EXTENT);
            key.bounds.x = within(key.bounds.x - bounds.x);
            key.bounds.y = within(key.bounds.y - bounds.y);
            key
        });
        Ok(new)
    }

    fn scaled(&self, size: Size, how: Scaling) -> Result<Self, CanvasError> {
        let old = (self.width, self.height);
        let side = |side: u32, old: u32, new: u32| {
            let (side, old, new) = (u64::from(side), u64::from(old), u64::from(new));
            let scaled = ((2 * side * new + old) / (2 * old)).max(1);
            // Whether nothing had to be rounded.
            (scaled as u32, scaled * old == side * new)
        };
        let tile_size = |set: &Tileset| {
            let width = side(set.tile_width, old.0, size.0);
            let height = side(set.tile_height, old.1, size.1);
            ((width.0, height.0), width.1 && height.1)
        };
        if self.tilesets.iter().any(|set| {
            let (width, height) = tile_size(set).0;
            width.max(height) > MAX_SIZE
        }) {
            return Err(CanvasError::TooLarge);
        }
        let ratio = |new: u32, old: u32| f64::from(new) / f64::from(old);
        let stretched = ratio(size.0, old.0) * ratio(size.1, old.1);
        self.check_size(size, stretched, |set| tile_size(set).0)?;

        let frames = if self.has_several_palettes() { self.frames_of_images() } else { HashMap::new() };
        let picture = |image: &Image, (width, height): Size| match how {
            Scaling::Nearest => scaling::nearest(image, width, height),
            Scaling::RotSprite => scaling::rotsprite(image, width, height),
            Scaling::Bilinear if self.is_indexed() => {
                let sprite = match frames.get(&std::ptr::from_ref(image)) {
                    Some(frame) => self.on_frame(*frame),
                    None => Cow::Borrowed(self),
                };
                let colors = image.map(|pixel| sprite.resolve(pixel));
                let colors = scaling::bilinear(&colors, width, height);
                let mut known: HashMap<Pixel, Pixel> = HashMap::new();
                let pixels = colors.pixels().iter().map(|color| {
                    // There are no half transparent pixels.
                    if color[3] < 128 {
                        return TRANSPARENT;
                    }
                    *known
                        .entry(*color)
                        .or_insert_with(|| sprite.pixel_for(*color, None))
                });
                Image::from_pixels(width, height, pixels.collect())
            }
            Scaling::Bilinear => scaling::bilinear(image, width, height),
        };
        // What is outside has to be scaled along with what is inside, or there
        // would be a seam between them.
        let picture_and_outside = |image: &Image| {
            let inside = picture(image, size);
            if !image.has_outside() {
                return inside;
            }
            let Some((place, whole)) = image.whole() else {
                return inside;
            };
            let target = scaled_bounds(place, old, size);
            // Only as much as will be kept.
            let near = reachable(target, size);
            let source = scaled_bounds(near, size, old).intersection(place);
            if near.is_empty() || source.is_empty() {
                return inside;
            }
            let target = scaled_bounds(source, old, size);
            let part = whole.on_canvas(Bounds {
                x: source.x - place.x,
                y: source.y - place.y,
                ..source
            });
            let whole = picture(&part, (target.width as u32, target.height as u32));
            let all = Image::placed(size, (target.x, target.y), &whole);
            inside.with_outside(&all, |bounds, outside| (bounds, outside.clone()))
        };
        let tilesets = self.tilesets.iter().map(|set| {
            let (tile_width, tile_height) = tile_size(set).0;
            let tiles = set.tiles.iter();
            let tiles = tiles.map(|tile| Arc::new(picture(tile, (tile_width, tile_height))));
            Tileset {
                tile_width,
                tile_height,
                tiles: tiles.collect(),
                ..set.clone()
            }
        });
        let mut new = self.rebuilt(
            size,
            tilesets.collect(),
            picture_and_outside,
            |cel, tiles| {
                let Tiles { old: set, new, .. } = &tiles;
                let square = |set: &Tileset| set.tile_width == set.tile_height;
                let turns = square(set) && square(new) || !has_swapped_axes(cel);
                if tile_size(set).1 && turns {
                    return Ok(cel.clone());
                }
                let image = picture_and_outside(&picture_of(set, cel, old));
                tiles.cut(&image)
            },
        )?;
        let (across, down) = (ratio(size.0, old.0), ratio(size.1, old.1));
        new.map_cel_boxes(self, |old| Some(Bounds {
            x: (f64::from(old.x) * across) as i32,
            y: (f64::from(old.y) * down) as i32,
            width: ((f64::from(old.width) * across) as i32).max(1),
            height: ((f64::from(old.height) * down) as i32).max(1),
        }));
        new.map_references(
            |_| None,
            |area| Area::new(area.x * across, area.y * down, area.width * across, area.height * down),
        );
        new.map_slices(|key| scaled_key(key, old, size));
        Ok(new)
    }

    fn transformed(&self, transform: Transform) -> Result<Self, CanvasError> {
        let old_size = (self.width as i32, self.height as i32);
        let new_bounds = transform.place(self.whole(), old_size);
        let size = (new_bounds.width as u32, new_bounds.height as u32);
        // Tiles that are not square have to be turned themselves.
        let turned = |set: &Tileset| {
            transform.swaps_sides() && set.tile_width != set.tile_height
        };
        let tilesets = self.tilesets.iter().map(|set| {
            if !turned(set) {
                return set.clone();
            }
            let tiles = set.tiles.iter().map(|tile| Arc::new(transform.image(tile, false)));
            Tileset {
                tile_width: set.tile_height,
                tile_height: set.tile_width,
                tiles: tiles.collect(),
                ..set.clone()
            }
        });
        let mut new = self.rebuilt(
            size,
            tilesets.collect(),
            |image| transform.image(image, false),
            |cel, tiles| {
                let set = &tiles.old;
                // The last tiles may reach past the sprite. Those cannot be the
                // first ones.
                let from_right = self.width % set.tile_width == 0;
                let from_bottom = self.height % set.tile_height == 0;
                let aligned = match transform {
                    Transform::FlipX | Transform::Counterclockwise => from_right,
                    Transform::FlipY | Transform::Clockwise => from_bottom,
                    Transform::HalfTurn => from_right && from_bottom,
                };
                if aligned && !turned(set) {
                    return Ok(transform.image(cel, true));
                }
                if aligned && !has_swapped_axes(cel) {
                    let cells = transform.image(cel, false);
                    return Ok(cells.map(|cell| {
                        let mut tile = Tile::from_pixel(cell);
                        std::mem::swap(&mut tile.flip_x, &mut tile.flip_y);
                        tile.to_pixel()
                    }));
                }
                let picture = picture_of(set, cel, (self.width, self.height));
                tiles.cut(&transform.image(&picture, false))
            },
        )?;
        new.map_cel_boxes(self, |old| Some(transform.place(old, old_size)));
        new.turn_references(transform, (self.width, self.height));
        new.map_slices(|key| {
            let within = (key.bounds.width, key.bounds.height);
            let pivot = key.pivot.map(|(x, y)| {
                let pixel = Bounds {
                    x,
                    y,
                    width: 1,
                    height: 1,
                };
                let pixel = transform.place(pixel, within);
                (pixel.x, pixel.y)
            });
            SliceKey {
                frame: key.frame,
                bounds: transform.place(key.bounds, old_size),
                center: key.center.map(|center| transform.place(center, within)),
                pivot,
            }
        });
        Ok(new)
    }

    /// The smallest bounds around everything there is inside of the canvas, on all
    /// layers and frames, hidden ones too.
    fn content(&self) -> Option<Bounds> {
        let mut seen = HashSet::new();
        let mut found: Option<crate::Region> = None;
        for layer in self.layers.iter().filter(|layer| layer.is_artwork()) {
            for cel in layer.cels.iter().filter(|cel| !cel.is_blank()) {
                let tileset = layer.tileset();
                if !seen.insert((tileset, Arc::as_ptr(cel))) {
                    continue;
                }
                let region = match tileset {
                    None => cel.painted_region(),
                    Some(index) => {
                        let set = &self.tilesets[index];
                        picture_of(set, cel, (self.width, self.height)).painted_region()
                    }
                };
                found = match (found, region) {
                    (Some(a), Some(b)) => Some(a.union(b)),
                    (a, b) => a.or(b),
                };
            }
        }
        found.map(Bounds::from)
    }
}

/// Where something starts and how long it is, once there are `new` pixels for
/// `old` ones.
fn span(start: i32, length: i32, old: u32, new: u32) -> (i32, i32) {
    let edge = |at: i32| {
        let (at, old, new) = (i64::from(at), i64::from(old), i64::from(new));
        let scaled = (2 * at * new + old).div_euclid(2 * old);
        scaled.clamp((-MAX_EXTENT).into(), MAX_EXTENT.into()) as i32
    };
    let first = edge(start);
    (first, (edge(start + length) - first).max(1))
}

fn scaled_bounds(bounds: Bounds, old: Size, new: Size) -> Bounds {
    let (x, width) = span(bounds.x, bounds.width, old.0, new.0);
    let (y, height) = span(bounds.y, bounds.height, old.1, new.1);
    Bounds { x, y, width, height }
}

fn scaled_key(key: SliceKey, old: Size, new: Size) -> SliceKey {
    if key.bounds.is_empty() {
        return key;
    }
    let bounds = key.bounds;
    let Bounds { x, y, width, height } = scaled_bounds(bounds, old, new);
    let middle = |start: i32, length: i32, outer: (i32, i32), old: u32, new: u32| {
        let (first, length) = span(start, length, old, new);
        let first = (first - outer.0).clamp(0, outer.1 - 1);
        (first, length.min(outer.1 - first))
    };
    let center = key.center.map(|center| {
        let across = middle(bounds.x + center.x, center.width, (x, width), old.0, new.0);
        let down = middle(bounds.y + center.y, center.height, (y, height), old.1, new.1);
        Bounds {
            x: across.0,
            y: down.0,
            width: across.1,
            height: down.1,
        }
    });
    // In the middle of what its pixel becomes.
    let pivot = key.pivot.map(|pivot| {
        (
            scaling::source(bounds.x + pivot.0, new.0, old.0) - x,
            scaling::source(bounds.y + pivot.1, new.1, old.1) - y,
        )
    });
    SliceKey {
        frame: key.frame,
        bounds: Bounds { x, y, width, height },
        center,
        pivot,
    }
}

impl Document {
    /// As one undo step.
    fn reshape(&mut self, sprite: Sprite, selection: Option<Selection>) {
        self.edit(None, |state| {
            state.sprite = sprite;
            state.selection = selection.map(Arc::new);
        });
        self.commit();
    }

    /// Whether tilemaps would have to be cut into new tiles if the canvas had
    /// its corner at a pixel.
    pub fn splits_tiles(&self, corner: (i32, i32)) -> bool {
        let sprite = self.sprite();
        let mut tilesets = sprite.layers().iter().filter_map(Layer::tileset);
        tilesets.any(|index| !is_aligned(&sprite.tilesets()[index], corner))
    }

    /// Cuts the canvas down to `bounds`, or extends it to them. The artwork
    /// stays where it is, and what is outside of them is still there.
    pub fn set_canvas(&mut self, bounds: Bounds) -> Result<(), CanvasError> {
        self.change_canvas(bounds, false)
    }

    /// The same, but artwork outside of `bounds` gets lost. That can also be done
    /// without changing the size.
    pub fn cut_canvas(&mut self, bounds: Bounds) -> Result<(), CanvasError> {
        self.change_canvas(bounds, true)
    }

    fn change_canvas(&mut self, bounds: Bounds, cut: bool) -> Result<(), CanvasError> {
        let bounds = Bounds {
            width: bounds.width.clamp(1, MAX_SIZE as i32),
            height: bounds.height.clamp(1, MAX_SIZE as i32),
            ..bounds
        };
        self.commit();
        if bounds == self.sprite().whole() && !(cut && self.sprite().has_outside()) {
            return Ok(());
        }
        let sprite = self.sprite().with_canvas(bounds, cut)?;
        let selection = self.selection().and_then(|selection| {
            Selection::from_fn(sprite.whole(), |x, y| {
                selection.contains(x + bounds.x, y + bounds.y)
            })
        });
        self.or_named(t!("core.canvas.canvas_size")).reshape(sprite, selection);
        Ok(())
    }

    /// What cropping to the selection would leave, if that makes a difference.
    fn crop_bounds(&self) -> Option<Bounds> {
        let whole = self.sprite().whole();
        let bounds = self.selection()?.bounds().intersection(whole);
        (!bounds.is_empty() && bounds != whole).then_some(bounds)
    }

    pub fn can_crop(&self) -> bool {
        self.crop_bounds().is_some()
    }

    /// Cuts the canvas down to the rectangle around the selection.
    pub fn crop_to_selection(&mut self) -> Result<(), CanvasError> {
        let Some(bounds) = self.crop_bounds() else {
            return Ok(());
        };
        self.set_canvas(bounds)?;
        // Having everything selected would be of no use.
        let whole = Selection::rect(self.sprite().whole());
        if self.selection().map(|selection| &**selection) == whole.as_ref() {
            self.state.selection = None;
        }
        Ok(())
    }

    pub fn can_trim(&self) -> bool {
        let mut layers = self.sprite().layers().iter().filter(|layer| layer.is_artwork());
        layers.any(|layer| layer.cels.iter().any(|cel| cel.has_inside()))
    }

    /// Cuts off what is empty around the artwork of all layers and frames.
    pub fn trim(&mut self) -> Result<(), CanvasError> {
        self.commit();
        match self.sprite().content() {
            Some(bounds) => self.set_canvas(bounds),
            None => Ok(()),
        }
    }

    /// The same, but leaves whole cells of the grid, as far as there is canvas.
    pub fn trim_to_grid(&mut self) -> Result<(), CanvasError> {
        self.commit();
        let sprite = self.sprite();
        match sprite.content() {
            Some(bounds) => self.set_canvas(sprite.grid().cells_around(bounds).intersection(sprite.whole())),
            None => Ok(()),
        }
    }

    /// Stretches the sprite with everything in it to another size.
    pub fn resize_sprite(
        &mut self,
        width: u32,
        height: u32,
        how: Scaling,
    ) -> Result<(), CanvasError> {
        self.commit();
        let old = (self.sprite().width(), self.sprite().height());
        let new = (width.clamp(1, MAX_SIZE), height.clamp(1, MAX_SIZE));
        if new == old {
            return Ok(());
        }
        let sprite = self.sprite().scaled(new, how)?;
        let selection = self.selection().and_then(|selection| {
            Selection::from_fn(sprite.whole(), |x, y| {
                selection.contains(
                    scaling::source(x, old.0, new.0),
                    scaling::source(y, old.1, new.1),
                )
            })
        });
        self.or_named(t!("core.canvas.sprite_size")).reshape(sprite, selection);
        Ok(())
    }

    /// Flips or turns the sprite with everything in it.
    pub fn transform_sprite(&mut self, transform: Transform) -> Result<(), CanvasError> {
        self.commit();
        let sprite = self.sprite().transformed(transform)?;
        let size = (self.sprite().width() as i32, self.sprite().height() as i32);
        let selection = self.selection().and_then(|selection| {
            Selection::from_fn(transform.place(selection.bounds(), size), |x, y| {
                let (x, y) = transform.source((x, y), size);
                selection.contains(x, y)
            })
        });
        self.or_named(t!("core.canvas.turn_sprite")).reshape(sprite, selection);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Color;

    const RED: Color = [255, 0, 0, 255];
    const BLUE: Color = [0, 0, 255, 255];
    const TRANSFORMS: [Transform; 5] = [
        Transform::FlipX,
        Transform::FlipY,
        Transform::HalfTurn,
        Transform::Clockwise,
        Transform::Counterclockwise,
    ];

    fn bounds(x: i32, y: i32, width: i32, height: i32) -> Bounds {
        Bounds { x, y, width, height }
    }

    /// Every pixel in a colour of its own, on a tilemap if there is a tile size.
    fn colorful(size: Size, tile: Option<Size>) -> Document {
        let mut doc = Document::new(size.0, size.1);
        if let Some((width, height)) = tile {
            doc.add_tilemap(None, width, height);
        }
        for y in 0..size.1 as i32 {
            for x in 0..size.0 as i32 {
                doc.stamp(x, y, 1, [x as u8 * 8, y as u8 * 8, 99, 255]);
            }
        }
        doc.commit();
        doc
    }

    fn picture(doc: &Document) -> Image {
        doc.sprite().flatten(doc.active_frame())
    }

    fn check_grids(doc: &Document) {
        let sprite = doc.sprite();
        for layer in sprite.layers().iter().filter(|layer| layer.is_artwork()) {
            let size = layer.tileset().map_or((sprite.width, sprite.height), |i| {
                sprite.tilesets[i].grid_size(sprite.width, sprite.height)
            });
            for cel in layer.cels.iter() {
                assert_eq!((cel.width(), cel.height()), size);
            }
        }
    }

    #[test]
    fn tilemaps_look_the_same_as_images() {
        let tiles = [(4, 4), (4, 2), (2, 4), (3, 3), (5, 3), (16, 16), (1, 1)];
        for tile in tiles {
            for size in [(12, 12), (12, 8), (13, 11)] {
                let check = |change: &dyn Fn(&mut Document)| {
                    let (mut image, mut map) = (colorful(size, None), colorful(size, Some(tile)));
                    // Nothing may depend on the tiles being as they were drawn.
                    if tile.0 == tile.1 && size == (12, 12) && size.0 % tile.0 == 0 {
                        for doc in [&mut image, &mut map] {
                            doc.transform_sprite(Transform::Clockwise).unwrap();
                            doc.transform_sprite(Transform::FlipX).unwrap();
                        }
                    }
                    change(&mut image);
                    change(&mut map);
                    check_grids(&map);
                    assert_eq!(picture(&image), picture(&map), "{tile:?} in {size:?}");
                    map.undo();
                    check_grids(&map);
                };
                for transform in TRANSFORMS {
                    check(&|doc| doc.transform_sprite(transform).unwrap());
                }
                for area in [bounds(4, 4, 5, 6), bounds(3, 1, 7, 7), bounds(0, 0, 3, 3)] {
                    check(&|doc| doc.set_canvas(area).unwrap());
                }
                for (width, height) in [(24, 24), (36, 12), (7, 9)] {
                    check(&|doc| doc.resize_sprite(width, height, Scaling::Nearest).unwrap());
                }
            }
        }
    }

    #[test]
    fn growing_and_cropping_back() {
        for tile in [None, Some((4, 4))] {
            let mut doc = colorful((12, 8), tile);
            let before = picture(&doc);
            for (x, y) in [(-4, -8), (-3, -1)] {
                doc.set_canvas(bounds(x, y, 20, 21)).unwrap();
                assert_eq!((doc.sprite().width(), doc.sprite().height()), (20, 21));
                assert_eq!(doc.sprite().color_at(0, -x, -y), Some([0, 0, 99, 255]));
                assert_eq!(doc.sprite().color_at(0, -x - 1, -y), Some(TRANSPARENT));
                doc.set_canvas(bounds(-x, -y, 12, 8)).unwrap();
                assert_eq!(picture(&doc), before);
            }
        }
    }

    #[test]
    fn artwork_outside_comes_back() {
        type Change = fn(&mut Document);
        let changes: [(Change, Change); 7] = [
            (|_| {}, |_| {}),
            (|doc| turn(doc, Transform::Clockwise), |doc| turn(doc, Transform::Counterclockwise)),
            (|doc| turn(doc, Transform::FlipX), |doc| turn(doc, Transform::FlipX)),
            (|doc| turn(doc, Transform::HalfTurn), |doc| turn(doc, Transform::HalfTurn)),
            (|doc| scale(doc, 2), |doc| scale(doc, 1)),
            (Document::convert_to_indexed, Document::convert_to_rgb),
            // Drawing on it, and taking that back.
            (|doc| { doc.stamp(1, 1, 1, RED); doc.commit(); }, Document::undo),
        ];
        fn turn(doc: &mut Document, transform: Transform) {
            doc.transform_sprite(transform).unwrap();
        }
        fn scale(doc: &mut Document, by: u32) {
            doc.resize_sprite(4 * by, 4 * by, Scaling::Nearest).unwrap();
        }
        for tile in [None, Some((4, 4)), Some((4, 2)), Some((3, 5))] {
            for corner in [(4, 4), (3, 1)] {
                for (there, back) in changes {
                    let mut doc = colorful((12, 8), tile);
                    let before = picture(&doc);
                    doc.set_canvas(bounds(corner.0, corner.1, 4, 4)).unwrap();
                    let cropped = picture(&doc);
                    there(&mut doc);
                    check_grids(&doc);
                    back(&mut doc);
                    check_grids(&doc);
                    assert_eq!(picture(&doc), cropped, "{tile:?}");
                    doc.set_canvas(bounds(-corner.0, -corner.1, 12, 8)).unwrap();
                    assert_eq!(picture(&doc), before, "{tile:?} from {corner:?}");
                }
            }
        }
    }

    #[test]
    fn scaling_with_artwork_outside_leaves_no_seam() {
        for how in Scaling::ALL {
            let mut doc = Document::new(8, 8);
            for y in 0..8 {
                doc.line((0, y), (7, y), 1, RED);
            }
            doc.commit();
            doc.set_canvas(bounds(3, 3, 2, 2)).unwrap();
            doc.resize_sprite(6, 6, how).unwrap();
            assert_eq!(doc.active_cel().painted_bounds(), Some(bounds(-9, -9, 24, 24)));
            assert_eq!(doc.active_cel().painted_anywhere(), 24 * 24, "{how:?}");
        }
    }

    #[test]
    fn cutting_off_what_is_outside() {
        for tile in [None, Some((4, 4))] {
            let mut doc = colorful((12, 8), tile);
            doc.set_canvas(bounds(4, 4, 4, 4)).unwrap();
            assert!(doc.sprite().has_outside() && doc.can_trim());
            let cropped = picture(&doc);
            // Without changing the size.
            doc.cut_canvas(bounds(0, 0, 4, 4)).unwrap();
            assert!(!doc.sprite().has_outside());
            assert_eq!(picture(&doc), cropped);
            doc.mark_saved();
            doc.cut_canvas(bounds(0, 0, 4, 4)).unwrap();
            assert!(!doc.is_modified());
            doc.undo();
            assert!(doc.sprite().has_outside());
            doc.cut_canvas(bounds(-1, 0, 4, 4)).unwrap();
            doc.set_canvas(bounds(-8, -8, 24, 24)).unwrap();
            // Nothing but what the canvas had on it, with a column from outside.
            let left = picture(&doc).painted_region().unwrap();
            assert_eq!((left.x, left.width, left.height), (8, 4, 4));
        }
    }

    #[test]
    fn only_artwork_inside_counts_for_trimming() {
        let mut doc = Document::new(8, 8);
        doc.line((0, 0), (4, 0), 1, RED);
        doc.commit();
        doc.set_canvas(bounds(5, 0, 3, 3)).unwrap();
        assert!(!doc.active_cel().is_blank() && !doc.can_trim());
        doc.trim().unwrap();
        assert_eq!(doc.sprite().width(), 3);
        // Emptying the layer takes all of it away.
        doc.clear();
        assert!(doc.active_cel().is_blank());
    }

    #[test]
    fn whole_tiles_need_no_new_ones() {
        let mut doc = colorful((12, 8), Some((4, 4)));
        let count = |doc: &Document| doc.sprite().tilesets()[0].tiles().len();
        let tiles = count(&doc);
        assert!(!doc.splits_tiles((-4, 8)) && doc.splits_tiles((1, 0)));
        doc.set_canvas(bounds(-4, 0, 16, 7)).unwrap();
        doc.set_canvas(bounds(4, 0, 12, 8)).unwrap();
        for transform in TRANSFORMS {
            doc.transform_sprite(transform).unwrap();
        }
        doc.resize_sprite(24, 36, Scaling::Nearest).unwrap();
        assert_eq!(count(&doc), tiles);
        doc.set_canvas(bounds(1, 0, 12, 8)).unwrap();
        assert!(count(&doc) > tiles);
    }

    #[test]
    fn turning_there_and_back() {
        for (there, back) in [
            (Transform::Clockwise, Transform::Counterclockwise),
            (Transform::FlipX, Transform::FlipX),
            (Transform::FlipY, Transform::FlipY),
            (Transform::HalfTurn, Transform::HalfTurn),
        ] {
            let mut doc = colorful((10, 6), None);
            let slice = doc.add_slice(bounds(1, 2, 5, 3));
            let key = SliceKey {
                center: Some(bounds(1, 1, 2, 1)),
                pivot: Some((4, 0)),
                ..doc.sprite().slices()[slice].keys()[0]
            };
            doc.set_slice_key(slice, key);
            doc.select(Selection::from_fn(bounds(0, 0, 4, 4), |x, y| x <= y));
            doc.commit();
            let before = (doc.sprite().clone(), doc.selection().cloned());
            let color = |doc: &Document| {
                let key = doc.sprite().slices()[0].keys()[0];
                let pivot = key.pivot.unwrap();
                doc.sprite().color_at(0, key.bounds.x + pivot.0, key.bounds.y + pivot.1)
            };
            let marked = color(&doc);
            doc.transform_sprite(there).unwrap();
            assert_ne!(doc.sprite(), &before.0);
            // The pivot is on the same piece of the artwork.
            assert_eq!(color(&doc), marked);
            let area = doc.selection().unwrap().pixels().count();
            assert_eq!(area, before.1.as_ref().unwrap().pixels().count());
            doc.transform_sprite(back).unwrap();
            assert_eq!((doc.sprite(), doc.selection()), (&before.0, before.1.as_ref()));
        }
    }

    #[test]
    fn slices_and_selections_come_along() {
        let mut doc = colorful((8, 8), None);
        doc.add_slice(bounds(2, 2, 4, 4));
        let key = SliceKey {
            center: Some(bounds(1, 1, 2, 2)),
            pivot: Some((1, 3)),
            ..doc.sprite().slices()[0].keys()[0]
        };
        doc.set_slice_key(0, key);
        doc.select(Selection::rect(bounds(2, 2, 3, 3)));
        doc.commit();

        doc.resize_sprite(16, 24, Scaling::Nearest).unwrap();
        let scaled = doc.sprite().slices()[0].keys()[0];
        assert_eq!(scaled.bounds, bounds(4, 6, 8, 12));
        assert_eq!(scaled.center, Some(bounds(2, 3, 4, 6)));
        assert_eq!(scaled.pivot, Some((3, 10)));
        assert_eq!(doc.selection().unwrap().bounds(), bounds(4, 6, 6, 9));
        // Far too small for all of it.
        doc.resize_sprite(1, 1, Scaling::Nearest).unwrap();
        let tiny = doc.sprite().slices()[0].keys()[0];
        assert_eq!((tiny.bounds.width, tiny.center.unwrap().width), (1, 1));
        doc.undo();
        doc.undo();
        assert_eq!(doc.sprite().slices()[0].keys()[0], key);

        doc.set_canvas(bounds(-2, 3, 12, 5)).unwrap();
        assert_eq!(doc.sprite().slices()[0].keys()[0].bounds, bounds(4, -1, 4, 4));
        assert_eq!(doc.selection().unwrap().bounds(), bounds(4, 0, 3, 2));
    }

    #[test]
    fn cropping_and_trimming() {
        let mut doc = Document::new(16, 16);
        assert!(!doc.can_crop() && !doc.can_trim());
        doc.stamp(5, 6, 1, RED);
        doc.add_frame(false);
        doc.add_layer();
        doc.stamp(9, 3, 1, BLUE);
        // Artwork counts even if it cannot be seen.
        let layer = doc.active_layer();
        doc.toggle_layer_visible(layer);
        doc.trim().unwrap();
        assert_eq!((doc.sprite().width(), doc.sprite().height()), (5, 4));
        assert_eq!(doc.sprite().color_at(0, 0, 3), Some(RED));
        assert_eq!(doc.sprite().layers()[layer].cel(1).get(4, 0), Some(BLUE));
        // Nothing left to do, which is no undo step.
        doc.mark_saved();
        doc.trim().unwrap();
        assert!(!doc.is_modified());

        doc.select(Selection::rect(bounds(0, 3, 2, 1)));
        assert!(doc.can_crop());
        doc.crop_to_selection().unwrap();
        assert_eq!((doc.sprite().width(), doc.sprite().height()), (2, 1));
        assert!(doc.selection().is_none());
        doc.undo();
        assert_eq!(doc.sprite().width(), 5);
        assert!(doc.selection().is_some());
    }

    #[test]
    fn copied_frames_stay_shared() {
        let mut doc = colorful((8, 8), None);
        doc.add_frame(true);
        doc.set_canvas(bounds(1, 1, 5, 5)).unwrap();
        doc.resize_sprite(9, 9, Scaling::Bilinear).unwrap();
        doc.transform_sprite(Transform::Clockwise).unwrap();
        let cels = &doc.sprite().layers()[0].cels;
        assert!(Arc::ptr_eq(&cels[0], &cels[1]));
    }

    #[test]
    fn indexed_sprites_stay_within_their_palette() {
        for how in Scaling::ALL {
            let mut doc = colorful((6, 6), None);
            doc.stamp(2, 2, 3, TRANSPARENT);
            doc.convert_to_indexed();
            let palette = doc.sprite().palette().to_vec();
            doc.resize_sprite(17, 5, how).unwrap();
            let image = picture(&doc);
            assert!(image.pixels().iter().all(|p| p[3] == 0 || palette.contains(p)));
            assert_eq!(doc.sprite().palette(), palette);
        }
    }

    #[test]
    fn unreasonable_sizes_are_refused() {
        let mut doc = Document::new(16, 16);
        doc.add_tilemap(None, 32, 32);
        doc.stamp(0, 0, 1, RED);
        doc.commit();
        doc.mark_saved();
        // The tile would be larger than any sprite.
        let result = doc.resize_sprite(4096, 4096, Scaling::Nearest);
        assert_eq!(result, Err(CanvasError::TooLarge));
        assert_eq!(doc.sprite().width(), 16);
        assert!(!doc.is_modified());
    }
}
