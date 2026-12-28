//! The sprite document model. Knows nothing about windows or UI.

mod aseprite;
pub mod brand;
mod document;
mod image;
pub mod palette;
mod png_io;
mod sprite;

pub use aseprite::{AsepriteError, Loaded, decode_aseprite, encode_aseprite, is_aseprite};
pub use document::{Changes, Document};
pub use image::{Color, Image, MAX_SIZE, Region, TRANSPARENT};
pub use png_io::{PngError, decode_png, encode_png};
pub use sprite::{Frame, Layer, MAX_FRAMES, MAX_LAYERS, Sprite};
