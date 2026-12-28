use sprite_core::Color;

const fn rgb(hex: u32) -> Color {
    let [_, r, g, b] = hex.to_be_bytes();
    [r, g, b, 255]
}

/// Starter palette: a neutral ramp, then short ramps around the hue circle.
#[rustfmt::skip]
pub const DEFAULT: [Color; 32] = [
    rgb(0x0e0d14), rgb(0x2a2936), rgb(0x4c4b5e), rgb(0x77778c),
    rgb(0xa5a7b8), rgb(0xcfd2dc), rgb(0xf6f6f2), rgb(0x3b1f2b),
    rgb(0x6e2a35), rgb(0xb0353c), rgb(0xe8574a), rgb(0xf79a78),
    rgb(0x5a3424), rgb(0x8f5530), rgb(0xc98242), rgb(0xf0b765),
    rgb(0xf9e08b), rgb(0x24402f), rgb(0x34703f), rgb(0x62a647),
    rgb(0xb0d65c), rgb(0x174a55), rgb(0x23838a), rgb(0x58c4b5),
    rgb(0x22305f), rgb(0x3159a6), rgb(0x4a94dd), rgb(0x92d2f2),
    rgb(0x46286b), rgb(0x7f43a3), rgb(0xc46cc4), rgb(0xf2abcf),
];
