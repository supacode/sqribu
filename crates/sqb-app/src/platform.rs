//! What the app runs on. In browsers that is only known once it runs.

/// Whether it is a page in a browser.
pub const IS_WEB: bool = cfg!(target_arch = "wasm32");

/// Whether the computer has the keys and habits of a Mac.
#[cfg(not(target_arch = "wasm32"))]
pub fn is_mac() -> bool {
    cfg!(target_os = "macos")
}

#[cfg(target_arch = "wasm32")]
pub use crate::web::is_mac;
