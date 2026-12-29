//! What scripts give to functions, read as generously as they are used to.

use mlua::{AnyUserData, Lua, MetaMethod, UserData, UserDataMethods, Value};

use super::{
    frames::FrameRef,
    parts::{LayerRef, SpriteRef, error, or_nil},
};

/// A whole number, or 0 for what is none.
pub(super) fn integer(value: &Value) -> i64 {
    match value {
        Value::Integer(number) => *number,
        Value::Number(number) if number.fract() == 0.0 => *number as i64,
        Value::String(text) => text.to_str().ok().and_then(|text| text.trim().parse::<f64>().ok()).map_or(0, |number| number as i64),
        _ => 0,
    }
}

/// The same for sizes and places.
pub(super) fn short(value: &Value) -> i32 {
    integer(value).clamp(i32::MIN.into(), i32::MAX.into()) as i32
}

/// The value of a pixel, of which only the last 32 bits count.
pub(super) fn raw(value: &Value) -> u32 {
    integer(value) as u32
}

pub(super) fn number(value: &Value) -> f64 {
    match value {
        Value::Integer(number) => *number as f64,
        Value::Number(number) => *number,
        Value::String(text) => text.to_str().ok().and_then(|text| text.trim().parse().ok()).unwrap_or(0.0),
        _ => 0.0,
    }
}

/// Whether it counts as true in Lua.
pub(super) fn is_true(value: &Value) -> bool {
    !matches!(value, Value::Nil | Value::Boolean(false))
}

/// The text of something, if it has one.
pub(super) fn text(value: &Value) -> Option<String> {
    match value {
        Value::String(text) => Some(text.to_string_lossy()),
        Value::Integer(number) => Some(number.to_string()),
        Value::Number(number) => Some(number.to_string()),
        _ => None,
    }
}

/// What a value is, if it is one of our things of that type.
pub(super) fn thing<T: Clone + 'static>(value: &Value) -> Option<T> {
    let data: &AnyUserData = value.as_userdata()?;
    data.borrow::<T>().ok().map(|thing| thing.clone())
}

/// The place of a frame, from 0 on, by its number or the frame itself. It is the
/// first one if there is nothing. It may not exist.
pub(super) fn frame_place(value: &Value) -> i64 {
    match (thing::<FrameRef>(value), value) {
        (Some(frame), _) => frame.place,
        (None, Value::Nil) => 0,
        (None, value) => integer(value).saturating_sub(1),
    }
}

/// What can be in a list for scripts.
pub(super) trait Listed: Clone + mlua::IntoLua + 'static {
    /// What the list is called.
    const LIST: &'static str;
    /// Whether places that are not in the list are an error.
    const STRICT: bool = false;

    /// Whether a text stands for it, for lists that can be asked that way.
    fn is_called(&self, _name: &str) -> bool {
        false
    }
}

/// A list as it was when a script asked for it. It counts from 1.
pub(super) struct List<T>(pub(super) Vec<T>);

impl<T: Listed> UserData for List<T> {
    fn add_fields<F: mlua::UserDataFields<Self>>(fields: &mut F) {
        fields.add_meta_field("__name", T::LIST);
    }

    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        methods.add_meta_method(MetaMethod::Len, |_, this, ()| Ok(this.0.len()));
        methods.add_meta_method(MetaMethod::Index, |lua: &Lua, this, key: Value| {
            if let Value::String(name) = &key {
                let name = name.to_string_lossy();
                if let Some(found) = this.0.iter().find(|item| item.is_called(&name)) {
                    return found.clone().into_lua(lua);
                }
            }
            let place = usize::try_from(integer(&key) - 1).ok();
            match place.and_then(|place| this.0.get(place)) {
                None if T::STRICT && place.is_some() => Err(error("index out of bounds")),
                found => or_nil(lua, found.cloned()),
            }
        });
    }
}

impl Listed for SpriteRef {
    const LIST: &'static str = "Sprites";
}

impl Listed for LayerRef {
    const LIST: &'static str = "Layers";

    fn is_called(&self, name: &str) -> bool {
        self.look(|sprite, layer| Ok(sprite.layers()[layer].name.to_lowercase() == name.to_lowercase())).unwrap_or(false)
    }
}
