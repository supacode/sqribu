//! The sprite document model. Knows nothing about windows or UI.

pub mod brand;
mod document;
mod image;
mod png_io;

pub use document::Document;
pub use image::{Color, Image, MAX_SIZE, TRANSPARENT};
pub use png_io::{PngError, decode_png, encode_png};
