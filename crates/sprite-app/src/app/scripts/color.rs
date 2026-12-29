//! Colors for scripts.

use mlua::{FromLua, Lua, MetaMethod, MultiValue, Table, UserData, UserDataFields, UserDataMethods, Value};

use super::host;

/// A color as a script wrote it down.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Color {
    Rgb([u8; 4]),
    /// A place in the palette of the active sprite.
    Index(usize),
}

impl Default for Color {
    fn default() -> Self {
        Self::Rgb([0; 4])
    }
}

/// A number of a color, which stays within its range.
fn part(value: &Value) -> Option<u8> {
    match value {
        Value::Integer(number) => Some((*number).clamp(0, 255) as u8),
        Value::Number(number) => Some(number.clamp(0.0, 255.0) as u8),
        _ => None,
    }
}

impl Color {
    /// What it looks like.
    pub(super) fn rgba(self) -> mlua::Result<sprite_core::Color> {
        match self {
            Self::Rgb(color) => Ok(color),
            Self::Index(index) => host::with(|app| Ok(app.document().sprite().palette().get(index).copied().unwrap_or_default())),
        }
    }

    /// From what a function was given: three or four numbers, a place in the
    /// palette, a table or another color.
    pub(super) fn of(values: &MultiValue, lua: &Lua) -> mlua::Result<Self> {
        let parts: Vec<_> = values.iter().map_while(part).collect();
        match (&parts[..], values.front()) {
            ([r, g, b, rest @ ..], _) => Ok(Self::Rgb([*r, *g, *b, rest.first().copied().unwrap_or(255)])),
            (_, None | Some(Value::Nil)) => Ok(Self::default()),
            (_, Some(value)) => Self::from_lua(value.clone(), lua),
        }
    }

    fn of_table(table: &Table) -> mlua::Result<Self> {
        let get = |names: [&str; 2]| -> mlua::Result<Option<u8>> {
            for name in names {
                if let Some(found) = part(&table.get(name)?) {
                    return Ok(Some(found));
                }
            }
            Ok(None)
        };
        if let Some(index) = super::geometry::whole(&table.get("index")?) {
            return Ok(Self::Index(index.max(0) as usize));
        }
        let color = [get(["r", "red"])?, get(["g", "green"])?, get(["b", "blue"])?];
        let alpha = get(["a", "alpha"])?.unwrap_or(255);
        Ok(Self::Rgb([color[0].unwrap_or(0), color[1].unwrap_or(0), color[2].unwrap_or(0), alpha]))
    }
}

impl FromLua for Color {
    fn from_lua(value: Value, _: &Lua) -> mlua::Result<Self> {
        match &value {
            Value::UserData(data) if data.is::<Self>() => Ok(*data.borrow::<Self>()?),
            Value::Table(table) => Self::of_table(table),
            Value::Integer(index) => Ok(Self::Index((*index).clamp(0, 0xFFFF) as usize)),
            _ => Err(mlua::Error::FromLuaConversionError { from: value.type_name(), to: "Color".into(), message: None }),
        }
    }
}

impl UserData for Color {
    fn add_fields<F: UserDataFields<Self>>(fields: &mut F) {
        fields.add_meta_field("__name", "Color");
        for (place, names) in [["red", "r"], ["green", "g"], ["blue", "b"], ["alpha", "a"]].into_iter().enumerate() {
            for name in names {
                fields.add_field_method_get(name, move |_, this| Ok(this.rgba()?[place]));
                fields.add_field_method_set(name, move |_, this, value: Value| {
                    let mut color = this.rgba()?;
                    color[place] = part(&value).unwrap_or(0);
                    *this = Self::Rgb(color);
                    Ok(())
                });
            }
        }
    }

    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        super::lenient(methods);
        methods.add_meta_method(MetaMethod::Eq, |_, this, other: Value| {
            let other = other.as_userdata().and_then(|data| data.borrow::<Self>().ok().map(|other| *other));
            Ok(other == Some(*this))
        });
    }
}

pub(super) fn install(lua: &Lua) -> mlua::Result<()> {
    lua.globals().set("Color", lua.create_function(|lua, values: MultiValue| Color::of(&values, lua))?)
}
