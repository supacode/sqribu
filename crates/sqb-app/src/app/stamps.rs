//! Placing several tiles at once. They are drawn with like a picture, by every tool
//! that can.

use std::sync::Arc;

use eframe::egui::{Painter, Rect, Vec2, pos2, vec2};
use sqb_core::{Bounds, BrushImage, ImageBrush, Pattern, Selection, Tile, Transform};

use super::{App, Command, Tool, tiles::{Atlas, fit}};
use crate::canvas::pixel_size;

/// More than that on a side would be too small to see in a preview.
const PREVIEW: i32 = 24;

/// Tiles of a tileset, next to each other.
pub(super) struct Stamp {
    image: Arc<BrushImage>,
    /// The number of the key of the tileset.
    set: u64,
}

impl App {
    /// The number of the key of the active tileset.
    pub(super) fn active_set(&self) -> Option<u64> {
        let doc = &self.project.doc;
        doc.active_tileset().map(|tileset| doc.sprite().tilesets()[tileset].key.number())
    }

    pub(super) fn has_square_tiles(&self) -> bool {
        let doc = &self.project.doc;
        doc.active_tileset().is_some_and(|tileset| {
            let set = &doc.sprite().tilesets()[tileset];
            set.tile_width() == set.tile_height()
        })
    }

    /// How large one tile shows, in pixels that may not be square.
    pub(super) fn tile_size(&self) -> Option<Vec2> {
        let sprite = self.project.doc.sprite();
        let set = &sprite.tilesets()[self.project.doc.active_tileset()?];
        Some(vec2(set.tile_width() as f32, set.tile_height() as f32) * pixel_size(sprite))
    }

    /// The tiles that are placed together, if it is not a single one.
    pub(super) fn stamp(&self) -> Option<&Arc<BrushImage>> {
        let set = self.active_set();
        self.project.stamp.as_ref().filter(|stamp| Some(stamp.set) == set).map(|stamp| &stamp.image)
    }

    /// The same if the tool draws with them right now.
    pub(super) fn drawn_stamp(&self) -> Option<&Arc<BrushImage>> {
        self.stamp().filter(|_| self.draws_with_pictures() && self.project.doc.places_tiles())
    }

    /// How many tiles wide and high it is.
    pub fn stamp_size(&self) -> Option<(i32, i32)> {
        self.stamp().map(|image| image.size())
    }

    /// What the document has to draw with for that.
    pub(super) fn stamp_brush(&self, own_colors: bool) -> Option<ImageBrush> {
        let image = Arc::clone(self.drawn_stamp()?);
        Some(ImageBrush { image, pattern: self.stamp_pattern, own_colors })
    }

    /// Places one tile from now on.
    pub(super) fn use_tile(&mut self, tile: Tile) {
        self.project.tile = tile;
        self.project.stamp = None;
    }

    /// Places these tiles from now on.
    pub(super) fn use_tiles(&mut self, image: BrushImage) {
        let Some(set) = self.active_set() else {
            return;
        };
        if image.size() == (1, 1) {
            image.tiles().for_each(|(_, tile)| self.use_tile(tile));
        } else {
            self.project.stamp = Some(Stamp { image: Arc::new(image), set });
        }
        self.project.doc.set_tile_mode(true);
        self.draw_with_brush();
    }

    /// What there is to place, even if it is a single tile.
    pub(super) fn tiles_to_place(&self) -> Option<BrushImage> {
        match self.stamp() {
            Some(image) => Some(BrushImage::clone(image)),
            None => BrushImage::of_tiles([((0, 0), self.current_tile())]),
        }
    }

    /// Has it follow its tiles to where they are now. Those that are gone are left out.
    pub(super) fn follow_stamp(&mut self, place: impl Fn(usize) -> Option<usize>) {
        let Some(image) = self.stamp() else {
            return;
        };
        let new = |tile: Tile| match place(tile.index.into()) {
            Some(index) if index != 0 => Tile { index: index as u16, ..tile },
            _ => Tile::EMPTY,
        };
        if image.tiles().all(|(_, tile)| new(tile) == tile) {
            return;
        }
        let (image, set) = (image.with_other_tiles(new), self.active_set());
        self.project.stamp = image.zip(set).map(|(image, set)| Stamp { image: Arc::new(image), set });
    }

    /// Turns the tiles to place over, or those that are selected on the shelf.
    pub(super) fn turn_tiles(&mut self, command: Command) {
        let turn = |image: &BrushImage| match command {
            Command::FlipTileX => image.transformed(Transform::FlipX),
            Command::FlipTileY => image.transformed(Transform::FlipY),
            Command::TransformBrush(transform) => image.transformed(transform),
            _ => image.with_swapped_axes(),
        };
        if self.shelf_has_keys() && self.turn_on_shelf(turn) {
            return;
        }
        if let Some(image) = self.tiles_to_place() {
            let tool = self.tool;
            self.use_tiles(turn(&image));
            self.tool = tool;
        }
    }

    pub(super) fn can_turn_tiles(&self, command: Command) -> bool {
        let swaps = match command {
            Command::TransformBrush(transform) => matches!(transform, Transform::Clockwise | Transform::Counterclockwise),
            _ => command == Command::SwapTileAxes,
        };
        let any = self.stamp().is_some() || self.current_tile() != Tile::EMPTY || self.shelf_has_keys();
        any && (!swaps || self.has_square_tiles())
    }

    /// Makes one of what is selected, or was dragged over. Returns whether there were
    /// any tiles.
    pub(super) fn take_stamp(&mut self, selection: &Selection) -> bool {
        match self.project.doc.take_stamp(selection) {
            Some(image) => {
                self.use_tiles(image);
                true
            }
            None => {
                self.message(t!("stamps.nothing_there").into());
                false
            }
        }
    }

    /// Whole tiles around what is dragged over to take them.
    pub(super) fn whole_cells(&self, bounds: Bounds) -> Bounds {
        let (width, height) = self.project.doc.cell_size();
        let start = (bounds.x.div_euclid(width) * width, bounds.y.div_euclid(height) * height);
        let last = (bounds.x + bounds.width - 1, bounds.y + bounds.height - 1);
        let end = (last.0.div_euclid(width) * width + width - 1, last.1.div_euclid(height) * height + height - 1);
        Bounds::around(start, end)
    }

    /// Whether the tool draws with a picture if there is one.
    pub(super) fn draws_with_pictures(&self) -> bool {
        let other = matches!(self.tool, Tool::Eyedropper | Tool::Slice | Tool::Gradient | Tool::Move | Tool::Text);
        !self.tool.selects() && !self.tool.views() && !other && !(self.tool.mixes() && self.project.doc.places_tiles())
    }
}

/// Shows several tiles as large as there is room for. `size` is that of one.
pub(super) fn paint_tiles(painter: &Painter, atlas: &Atlas, rect: Rect, size: Vec2, image: &BrushImage) {
    let (width, height) = image.size();
    let step = (width.max(height) + PREVIEW - 1) / PREVIEW;
    let (columns, rows) = ((width + step - 1) / step, (height + step - 1) / step);
    let all = fit(rect, size * vec2(columns as f32, rows as f32));
    let cell = all.size() / vec2(columns as f32, rows as f32);
    for ((x, y), tile) in image.tiles().filter(|((x, y), _)| x % step == 0 && y % step == 0) {
        let corner = pos2(all.left() + (x / step) as f32 * cell.x, all.top() + (y / step) as f32 * cell.y);
        atlas.paint(painter, Rect::from_min_size(corner, cell), tile);
    }
}

/// Repeating them lines up, however far a stroke goes.
pub(super) const USUAL_PATTERN: Pattern = Pattern::FromStart;
