#[macro_use]
extern crate sprite_core;

mod app;
mod background;
mod canvas;
pub mod cli;
mod color_picker;
mod disk;
mod film;
#[cfg(target_arch = "wasm32")]
mod libc;
mod picture;
mod platform;
mod shown;
mod theme;
#[cfg(target_arch = "wasm32")]
pub mod web;
mod widgets;

pub use app::{App, SMALLEST, Tool};
#[cfg(not(target_arch = "wasm32"))]
pub use disk::move_earlier_storage;
