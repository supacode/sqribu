//! Tables of numbers with names, which scripts use for choices.

use mlua::Lua;

type Numbers = &'static [(&'static str, i64)];

const TABLES: &[(&str, Numbers)] = &[
    ("ColorMode", &[("RGB", 0), ("GRAY", 1), ("GRAYSCALE", 1), ("INDEXED", 2), ("TILEMAP", 4)]),
    ("AniDir", &[("FORWARD", 0), ("REVERSE", 1), ("PING_PONG", 2), ("PING_PONG_REVERSE", 3)]),
    ("BlendMode", &[
        ("CLEAR", 0), ("SRC", 1), ("DST", 2), ("SRC_OVER", 3), ("DST_OVER", 4), ("SRC_IN", 5), ("DST_IN", 6),
        ("SRC_OUT", 7), ("DST_OUT", 8), ("SRC_ATOP", 9), ("DST_ATOP", 10), ("XOR", 11), ("PLUS", 12),
        ("MODULATE", 13), ("MULTIPLY", 14), ("SCREEN", 15), ("OVERLAY", 16), ("DARKEN", 17), ("LIGHTEN", 18),
        ("COLOR_DODGE", 19), ("COLOR_BURN", 20), ("HARD_LIGHT", 21), ("SOFT_LIGHT", 22), ("DIFFERENCE", 23),
        ("EXCLUSION", 24), ("HUE", 25), ("SATURATION", 26), ("COLOR", 27), ("LUMINOSITY", 28), ("ADDITION", 29),
        ("SUBTRACT", 30), ("DIVIDE", 31), ("NORMAL", 3), ("HSL_HUE", 25), ("HSL_SATURATION", 26),
        ("HSL_COLOR", 27), ("HSL_LUMINOSITY", 28),
    ]),
    ("RangeType", &[("EMPTY", 0), ("LAYERS", 4), ("FRAMES", 2), ("CELS", 1)]),
    ("SpriteSheetType", &[("HORIZONTAL", 1), ("VERTICAL", 2), ("ROWS", 3), ("COLUMNS", 4), ("PACKED", 5)]),
    ("SpriteSheetDataFormat", &[("JSON_HASH", 0), ("JSON_ARRAY", 1)]),
    ("BrushType", &[("CIRCLE", 0), ("SQUARE", 1), ("LINE", 2), ("IMAGE", 3)]),
    ("BrushPattern", &[("ORIGIN", 0), ("TARGET", 1), ("NONE", 2)]),
    ("Ink", &[("SIMPLE", 0), ("ALPHA_COMPOSITING", 1), ("COPY_COLOR", 2), ("LOCK_ALPHA", 3), ("SHADING", 4)]),
    ("FilterChannels", &[
        ("RED", 1), ("GREEN", 2), ("BLUE", 4), ("ALPHA", 8), ("GRAY", 16), ("INDEX", 32), ("RGB", 7),
        ("RGBA", 15), ("GRAYA", 24),
    ]),
    ("MouseCursor", &[
        ("NONE", 0), ("ARROW", 1), ("CROSSHAIR", 3), ("POINTER", 5), ("NOT_ALLOWED", 4), ("GRAB", 6),
        ("GRABBING", 6), ("MOVE", 7), ("NS_RESIZE", 8), ("WE_RESIZE", 9), ("N_RESIZE", 10), ("NE_RESIZE", 11),
        ("E_RESIZE", 12), ("SE_RESIZE", 13), ("S_RESIZE", 14), ("SW_RESIZE", 15), ("W_RESIZE", 16),
        ("NW_RESIZE", 17),
    ]),
    ("MouseButton", &[("NONE", 0), ("LEFT", 1), ("RIGHT", 2), ("MIDDLE", 3), ("X1", 4), ("X2", 5)]),
    ("TilemapMode", &[("PIXELS", 0), ("TILES", 1)]),
    ("TilesetMode", &[("MANUAL", 0), ("AUTO", 1), ("STACK", 2)]),
    ("SelectionMode", &[("REPLACE", 0), ("ADD", 1), ("SUBTRACT", 2), ("INTERSECT", 3)]),
    ("FlipType", &[("HORIZONTAL", 0), ("VERTICAL", 1), ("DIAGONAL", 2)]),
    ("Align", &[("LEFT", 0x4_0000), ("CENTER", 0x8_0000), ("RIGHT", 0x10_0000), ("TOP", 0x20_0000), ("BOTTOM", 0x80_0000)]),
    ("FormatSupport", &[
        ("RGB", 0x4), ("RGBA", 0x8), ("GRAY", 0x10), ("GRAYA", 0x20), ("INDEXED", 0x40), ("LAYER", 0x80),
        ("FRAME", 0x100), ("PALETTE", 0x2200), ("PALETTE_ALPHA", 0x4000),
    ]),
];

pub(super) fn install(lua: &Lua) -> mlua::Result<()> {
    for (name, numbers) in TABLES {
        lua.globals().set(*name, lua.create_table_from(numbers.iter().copied())?)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::super::tests::ran;

    #[test]
    fn choices_have_numbers() {
        let (_, text) = ran(
            "print(ColorMode.TILEMAP, BlendMode.DIVIDE, BlendMode.NORMAL, RangeType.CELS, FilterChannels.RGBA, Align.BOTTOM == 0x800000, FormatSupport.PALETTE)
             print(app.pixelColor.rgba(1, 2, 3), app.pixelColor.rgbaB(0x030201), app.pixelColor.graya(5), app.pixelColor.tileF(0xA0000005) == 0xA0000000)",
        );
        assert_eq!(text, "4\t31\t3\t1\t15\ttrue\t8704\n4278387201\t3\t65285\ttrue");
    }
}
