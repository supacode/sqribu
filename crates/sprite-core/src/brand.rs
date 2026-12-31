//! The product name. To rename the app, change these constants, the
//! README, and the texts in `locales/`. Crate names are internal and can stay as they are.
//!
//! Settings and backups are in a folder named after `APP_SLUG`. `disk/native.rs` in the app
//! knows the earlier one, and moves it.

/// Shown in window titles and used for the macOS bundle.
pub const APP_NAME: &str = "Sqribu";

/// Lowercase, no spaces: executable file name and window class.
pub const APP_SLUG: &str = "sqribu";

/// Reverse-DNS identifier for the macOS bundle.
pub const BUNDLE_ID: &str = "dev.sqribu.app";

/// Where the version for browsers is, for the preview of links to it. Ends with a slash.
pub const WEB_ADDRESS: &str = "https://sqribu.netlify.app/";

/// Where the source, the user guide and the releases are.
pub const REPOSITORY: &str = "https://github.com/supacode/sqribu";
