//! Takes the values of pixels apart, and puts them together.

use mlua::{Lua, Table, Value};

use super::values::integer;

/// One byte of a value.
fn byte(value: &Value, place: u32) -> i64 {
    integer(value) >> (8 * place) & 0xFF
}

/// The opacity, which nobody has to give.
fn alpha(value: &Value) -> i64 {
    if value.is_nil() { 255 } else { byte(value, 0) }
}

pub(super) fn table(lua: &Lua) -> mlua::Result<Table> {
    let table = lua.create_table()?;
    table.set("rgba", lua.create_function(|_, (r, g, b, a): (Value, Value, Value, Value)| {
        Ok(byte(&r, 0) | byte(&g, 0) << 8 | byte(&b, 0) << 16 | alpha(&a) << 24)
    })?)?;
    table.set("graya", lua.create_function(|_, (gray, a): (Value, Value)| Ok(byte(&gray, 0) | alpha(&a) << 8))?)?;
    for (name, place) in [("rgbaR", 0), ("rgbaG", 1), ("rgbaB", 2), ("rgbaA", 3), ("grayaV", 0), ("grayaA", 1)] {
        table.set(name, lua.create_function(move |_, value: Value| Ok(byte(&value, place)))?)?;
    }

    const INDEX: i64 = 0x1FFF_FFFF;
    const FLAGS: i64 = 0xE000_0000;
    table.set("tile", lua.create_function(|_, (index, flags): (Value, Value)| Ok(integer(&index) & INDEX | integer(&flags) & FLAGS))?)?;
    table.set("tileI", lua.create_function(|_, tile: Value| Ok(integer(&tile) & INDEX))?)?;
    table.set("tileF", lua.create_function(|_, tile: Value| Ok(integer(&tile) & FLAGS))?)?;
    table.set("TILE_XFLIP", 0x8000_0000_i64)?;
    table.set("TILE_YFLIP", 0x4000_0000)?;
    table.set("TILE_DFLIP", 0x2000_0000)?;
    Ok(table)
}
