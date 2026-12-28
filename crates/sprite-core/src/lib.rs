//! The sprite document model. Knows nothing about windows or UI.

mod aseprite;
mod blend;
pub mod brand;
mod brush;
mod canvas;
mod cels;
mod clip;
mod color_mode;
mod document;
mod gif;
mod gradient;
mod image;
pub mod onion;
pub mod palette;
mod palette_change;
mod palette_file;
mod playing;
mod png_io;
mod scaling;
mod selection;
mod shape;
mod sheet;
mod slice;
mod sprite;
mod symmetry;
mod tag;
mod tile;
mod transform;

pub use aseprite::{AsepriteError, Loaded, decode_aseprite, encode_aseprite, is_aseprite};
pub use blend::BlendMode;
pub use canvas::CanvasError;
pub use brush::{Brush, MAX_BRUSH};
pub use cels::CelRange;
pub use clip::{Clip, FillOptions};
pub use color_mode::{ColorMode, MAX_INDEXED};
pub use document::{Changes, Document, LABEL_COLORS, Tiled};
pub use gif::{GifError, GifOptions, encode_gif, gif_frame};
pub use gradient::{DITHER_SIZES, Gradient, GradientArea, GradientKind};
pub use image::{Color, Image, MAX_SIZE, Pixel, Region, TRANSPARENT};
pub use onion::OnionSkin;
pub use palette_change::PaletteOrder;
pub use palette_file::{PaletteError, PaletteFormat, palette_from_image};
pub use png_io::{PngError, decode_png, encode_png};
pub use scaling::Scaling;
pub use selection::{Combine, Selection};
pub use shape::Shape;
pub use sheet::{
    Sheet, SheetData, SheetError, SheetFrame, SheetLayout, SheetNames, SheetOptions, SheetTrim,
};
pub use slice::{Bounds, Slice, SliceKey};
pub use sprite::{Frame, Layer, LayerKind, MAX_FRAMES, MAX_LAYERS, Sprite};
pub use symmetry::Symmetry;
pub use tag::{Direction, Tag};
pub use tile::{MAX_TILE_SIZE, MAX_TILES, Tile, Tileset};
pub use transform::Transform;
