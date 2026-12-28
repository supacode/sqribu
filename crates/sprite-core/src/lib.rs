//! The sprite document model. Knows nothing about windows or UI.

mod aseprite;
mod blend;
pub mod brand;
mod canvas;
mod clip;
mod color_mode;
mod document;
mod image;
pub mod onion;
pub mod palette;
mod png_io;
mod scaling;
mod selection;
mod shape;
mod slice;
mod sprite;
mod tag;
mod tile;
mod transform;

pub use aseprite::{AsepriteError, Loaded, decode_aseprite, encode_aseprite, is_aseprite};
pub use blend::BlendMode;
pub use canvas::CanvasError;
pub use clip::Clip;
pub use color_mode::{ColorMode, MAX_INDEXED};
pub use document::{Changes, Document, LABEL_COLORS};
pub use image::{Color, Image, MAX_SIZE, Pixel, Region, TRANSPARENT};
pub use onion::OnionSkin;
pub use png_io::{PngError, decode_png, encode_png};
pub use scaling::Scaling;
pub use selection::{Combine, Selection};
pub use shape::Shape;
pub use slice::{Bounds, Slice, SliceKey};
pub use sprite::{Frame, Layer, LayerKind, MAX_FRAMES, MAX_LAYERS, Sprite};
pub use tag::{Direction, Tag};
pub use tile::{MAX_TILE_SIZE, MAX_TILES, Tile, Tileset};
pub use transform::Transform;
