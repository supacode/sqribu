//! What scripts give to functions, read as generously as they are used to.

use mlua::{AnyUserData, Value};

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
