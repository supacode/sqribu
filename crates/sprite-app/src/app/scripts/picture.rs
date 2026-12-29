//! Pixels as scripts see them: numbers that are colors, grays, palette entries or
//! tiles.

use sprite_core::{Color, TRANSPARENT};

use super::image_spec::Mode;

pub(super) fn rgba_number([r, g, b, a]: Color) -> u32 {
    u32::from_le_bytes([r, g, b, a])
}

pub(super) fn gray_number(gray: u8, alpha: u8) -> u32 {
    u32::from_le_bytes([gray, alpha, 0, 0])
}

/// What a pixel looks like. Tiles have no color.
pub(super) fn color_of(number: u32, mode: Mode, mask: u32, palette: &[Color]) -> Color {
    match mode {
        Mode::Rgb => number.to_le_bytes(),
        Mode::Gray => {
            let [gray, alpha, ..] = number.to_le_bytes();
            [gray, gray, gray, alpha]
        }
        Mode::Indexed if number == mask => TRANSPARENT,
        Mode::Indexed => palette.get(number as usize).copied().unwrap_or([0, 0, 0, 255]),
        Mode::Tilemap => TRANSPARENT,
    }
}
