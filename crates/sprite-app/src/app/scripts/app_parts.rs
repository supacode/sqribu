//! What `app` has besides sprites and their artwork.

use mlua::{UserDataFields, Value};
use sprite_core::Tile;

use super::{
    app_object::AppObject,
    geometry::whole,
    host,
    ids::{API_VERSION, VERSION, Version},
    palettes::Palette,
    parts::{SpriteRef, or_nil},
    ranges, tags,
};

const FLIP_X: u32 = 1 << 31;
const FLIP_Y: u32 = 1 << 30;
const SWAP_AXES: u32 = 1 << 29;

/// A tile as one number: its index, with how it is turned in the highest bits.
fn packed(tile: Tile) -> u32 {
    let flag = |on: bool, bit: u32| if on { bit } else { 0 };
    u32::from(tile.index) | flag(tile.flip_x, FLIP_X) | flag(tile.flip_y, FLIP_Y) | flag(tile.swap_axes, SWAP_AXES)
}

pub(super) fn unpacked(value: &Value) -> Tile {
    let number = match value {
        Value::Integer(number) => *number as u32,
        // Such as with a calculation that was not in whole numbers.
        Value::Number(number) => *number as u32,
        value => whole(value).unwrap_or(0) as u32,
    };
    match u16::try_from(number & !(FLIP_X | FLIP_Y | SWAP_AXES)) {
        Ok(index @ 1..) => Tile {
            index,
            flip_x: number & FLIP_X != 0,
            flip_y: number & FLIP_Y != 0,
            swap_axes: number & SWAP_AXES != 0,
        },
        _ => Tile::EMPTY,
    }
}

pub(super) fn fields<F: UserDataFields<AppObject>>(fields: &mut F) {
    for name in ["tag", "activeTag"] {
        fields.add_field_method_get(name, |lua, _| {
            let tag = host::with(|app| Ok(SpriteRef::active(app).and_then(|sprite| tags::active(sprite, app.document()))))?;
            or_nil(lua, tag)
        });
    }
    fields.add_field_method_get("range", |lua, _| ranges::now(lua));
    fields.add_field_method_get("defaultPalette", |_, _| {
        host::with(|app| Ok(Palette::Own(app.default_palette.clone(), Default::default())))
    });
    fields.add_field_method_set("defaultPalette", |_, _, palette: Value| {
        let (mut colors, _) = Palette::given(&palette)?.colors()?;
        colors.truncate(sprite_core::MAX_INDEXED);
        host::with(|app| {
            if !colors.is_empty() {
                app.default_palette = colors;
            }
            Ok(())
        })
    });
    fields.add_field_method_get("fgTile", |_, _| host::with(|app| Ok(packed(app.project.tile))));
    fields.add_field_method_set("fgTile", |_, _, tile: Value| {
        host::with(|app| {
            app.project.tile = unpacked(&tile);
            Ok(())
        })
    });
    fields.add_field_method_get("bgTile", |_, _| host::with(|app| Ok(packed(app.scripts.other_tile))));
    fields.add_field_method_set("bgTile", |_, _, tile: Value| {
        host::with(|app| {
            app.scripts.other_tile = unpacked(&tile);
            Ok(())
        })
    });
    fields.add_field_method_get("version", |_, _| Ok(Version::parse(VERSION)));
    fields.add_field_method_get("apiVersion", |_, _| Ok(API_VERSION));
}

#[cfg(test)]
mod tests {
    use super::super::tests::{run, with_frames};

    #[test]
    fn tiles_to_draw_with() {
        let mut app = with_frames(1);
        let text = run(&mut app, "print(app.fgTile, app.bgTile)
            app.fgTile = 5 | 0x80000000 app.bgTile = 6 | 0x20000000 print(app.fgTile & 0xffff, app.fgTile >> 29, app.bgTile >> 29)
            app.fgTile = 1 << 20 print(app.fgTile) app.fgTile = 0.0 / 0.0 app.fgTile = -1 print(app.fgTile)
            app.fgTile = 7 | 0x40000000");
        assert_eq!(text, "0\t0\n5\t4\t1\n0\n0");
        let tile = app.project.tile;
        assert_eq!((tile.index, tile.flip_x, tile.flip_y, tile.swap_axes), (7, false, true, false));
    }
}
