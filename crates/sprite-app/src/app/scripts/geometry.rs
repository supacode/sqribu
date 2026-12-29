//! Points, sizes and rectangles for scripts.

use mlua::{FromLua, Lua, MetaMethod, MultiValue, Table, UserData, UserDataFields, UserDataMethods, Value};
use sprite_core::Bounds;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Point {
    pub(super) x: i32,
    pub(super) y: i32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Size {
    pub(super) width: i32,
    pub(super) height: i32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Rectangle(pub(super) Bounds);

/// A whole number out of any number, without what is after the point.
pub(super) fn whole(value: &Value) -> Option<i32> {
    match value {
        Value::Integer(number) => Some((*number).clamp(i32::MIN.into(), i32::MAX.into()) as i32),
        Value::Number(number) => Some(*number as i32),
        Value::String(text) => text.to_str().ok()?.trim().parse::<f64>().ok().map(|number| number as i32),
        _ => None,
    }
}

/// A text, or a number as one. Nothing else is.
pub(super) fn text(value: &Value) -> Option<String> {
    match value {
        Value::String(text) => Some(text.to_string_lossy()),
        Value::Integer(_) | Value::Number(_) => value.to_string().ok(),
        _ => None,
    }
}

/// The numbers in a table, by one of two names or by their place. What is missing
/// is 0.
fn numbers<const N: usize>(table: &Table, names: [[&str; 2]; N]) -> mlua::Result<[i32; N]> {
    let mut found = [0; N];
    for (place, (number, names)) in found.iter_mut().zip(names).enumerate() {
        for name in names {
            if let Some(value) = whole(&table.get(name)?) {
                *number = value;
            }
        }
        if let Some(value) = whole(&table.raw_get(place + 1)?) {
            *number = value;
        }
    }
    Ok(found)
}

fn wrong(value: &Value, to: &str) -> mlua::Error {
    mlua::Error::FromLuaConversionError { from: value.type_name(), to: to.into(), message: None }
}

/// The numbers that a function was given, if it was.
fn plain<const N: usize>(values: &MultiValue) -> Option<[i32; N]> {
    let mut found = [0; N];
    if values.len() < N {
        return None;
    }
    for (number, value) in found.iter_mut().zip(values.iter()) {
        *number = whole(value)?;
    }
    Some(found)
}

impl Point {
    /// From what a function was given: two numbers, a table or another point.
    pub(super) fn of(values: &MultiValue, lua: &Lua) -> mlua::Result<Self> {
        match (plain(values), values.front()) {
            (Some([x, y]), _) => Ok(Self { x, y }),
            (None, None | Some(Value::Nil)) => Ok(Self::default()),
            (None, Some(value)) => Self::from_lua(value.clone(), lua),
        }
    }
}

impl Size {
    pub(super) fn of(values: &MultiValue, lua: &Lua) -> mlua::Result<Self> {
        match (plain(values), values.front()) {
            (Some([width, height]), _) => Ok(Self { width, height }),
            (None, None | Some(Value::Nil)) => Ok(Self::default()),
            (None, Some(value)) => Self::from_lua(value.clone(), lua),
        }
    }
}

impl Rectangle {
    /// Four numbers, a point and a size, or one thing.
    pub(super) fn of(values: &MultiValue, lua: &Lua) -> mlua::Result<Self> {
        if let Some([x, y, width, height]) = plain(values) {
            return Ok(Self(Bounds { x, y, width, height }));
        }
        match (values.front(), values.get(1)) {
            (None | Some(Value::Nil), _) => Ok(Self::default()),
            (Some(corner), Some(size @ (Value::UserData(_) | Value::Table(_)))) => {
                let (corner, size) = (Point::from_lua(corner.clone(), lua)?, Size::from_lua(size.clone(), lua)?);
                Ok(Self(Bounds { x: corner.x, y: corner.y, width: size.width, height: size.height }))
            }
            (Some(value), _) => Self::from_lua(value.clone(), lua),
        }
    }
}

impl FromLua for Point {
    fn from_lua(value: Value, _: &Lua) -> mlua::Result<Self> {
        match &value {
            Value::UserData(data) if data.is::<Self>() => Ok(*data.borrow::<Self>()?),
            Value::Table(table) => numbers(table, [["x"; 2], ["y"; 2]]).map(|[x, y]| Self { x, y }),
            _ => Err(wrong(&value, "Point")),
        }
    }
}

impl FromLua for Size {
    fn from_lua(value: Value, _: &Lua) -> mlua::Result<Self> {
        match &value {
            Value::UserData(data) if data.is::<Self>() => Ok(*data.borrow::<Self>()?),
            Value::Table(table) => {
                numbers(table, [["w", "width"], ["h", "height"]]).map(|[width, height]| Self { width, height })
            }
            _ => Err(wrong(&value, "Size")),
        }
    }
}

impl FromLua for Rectangle {
    fn from_lua(value: Value, _: &Lua) -> mlua::Result<Self> {
        match &value {
            Value::UserData(data) if data.is::<Self>() => Ok(*data.borrow::<Self>()?),
            Value::Table(table) => {
                let [x, y, width, height] = numbers(table, [["x"; 2], ["y"; 2], ["w", "width"], ["h", "height"]])?;
                Ok(Self(Bounds { x, y, width, height }))
            }
            _ => Err(wrong(&value, "Rectangle")),
        }
    }
}

/// What `a // b` is in Lua, or an error.
fn divided(a: i32, b: i32) -> mlua::Result<i32> {
    let result = a.checked_div(b).ok_or_else(|| mlua::Error::runtime("attempt to perform 'n//0'"))?;
    Ok(if a % b != 0 && (a < 0) != (b < 0) { result - 1 } else { result })
}

fn powered(a: i32, b: i32) -> i32 {
    f64::from(a).powi(b) as i32
}

/// Adds the operators that work on both numbers of a point or a size.
macro_rules! operators {
    ($methods:ident, $type:ident, $a:ident, $b:ident) => {
        for (operator, work) in [
            (MetaMethod::Add, (|a, b| Ok(a.wrapping_add(b))) as fn(i32, i32) -> mlua::Result<i32>),
            (MetaMethod::Sub, |a, b| Ok(a.wrapping_sub(b))),
            (MetaMethod::Mul, |a, b| Ok(a.wrapping_mul(b))),
            (MetaMethod::Div, |a, b| a.checked_div(b).ok_or_else(|| mlua::Error::runtime("attempt to divide by zero"))),
            (MetaMethod::IDiv, divided),
            (MetaMethod::Mod, |a, b| Ok(a - divided(a, b)?.wrapping_mul(b))),
            (MetaMethod::Pow, |a, b| Ok(powered(a, b))),
        ] {
            $methods.add_meta_function(operator, move |lua, (one, other): (Value, Value)| {
                let read = |value: Value| match whole(&value) {
                    Some(number) => Ok($type { $a: number, $b: number }),
                    None => $type::from_lua(value, lua),
                };
                let (one, other) = (read(one)?, read(other)?);
                Ok($type { $a: work(one.$a, other.$a)?, $b: work(one.$b, other.$b)? })
            });
        }
        $methods.add_meta_method(MetaMethod::Unm, |_, this, ()| {
            Ok($type { $a: this.$a.wrapping_neg(), $b: this.$b.wrapping_neg() })
        });
        $methods.add_meta_function(MetaMethod::Eq, |_, (one, other): (Value, Value)| {
            let read = |value: &Value| value.as_userdata().and_then(|data| data.borrow::<$type>().ok().map(|value| *value));
            Ok(read(&one).is_some() && read(&one) == read(&other))
        });
    };
}

/// Adds numbers that can be read and set, by several names.
macro_rules! numbers {
    ($fields:ident, $($name:literal => $($field:tt).+),+) => {
        $(
            $fields.add_field_method_get($name, |_, this| Ok(this.$($field).+));
            $fields.add_field_method_set($name, |_, this, value: Value| {
                this.$($field).+ = whole(&value).ok_or_else(|| wrong(&value, "number"))?;
                Ok(())
            });
        )+
    };
}

impl UserData for Point {
    fn add_fields<F: UserDataFields<Self>>(fields: &mut F) {
        fields.add_meta_field("__name", "Point");
        numbers!(fields, "x" => x, "y" => y);
    }

    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        super::lenient(methods);
        operators!(methods, Point, x, y);
        methods.add_meta_method(MetaMethod::ToString, |_, this, ()| Ok(format!("Point{{ x={}, y={} }}", this.x, this.y)));
    }
}

impl UserData for Size {
    fn add_fields<F: UserDataFields<Self>>(fields: &mut F) {
        fields.add_meta_field("__name", "Size");
        numbers!(fields, "width" => width, "w" => width, "height" => height, "h" => height);
    }

    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        super::lenient(methods);
        operators!(methods, Size, width, height);
        methods.add_method("union", |_, this, other: Self| {
            Ok(Self { width: this.width.max(other.width), height: this.height.max(other.height) })
        });
        methods.add_meta_method(MetaMethod::ToString, |_, this, ()| {
            Ok(format!("Size{{ width={}, height={} }}", this.width, this.height))
        });
    }
}

/// The smallest rectangle around both, of which empty ones don't count.
fn union(a: Bounds, b: Bounds) -> Bounds {
    match (a.is_empty(), b.is_empty()) {
        (true, _) => b,
        (_, true) => a,
        _ => {
            let (x, y) = (a.x.min(b.x), a.y.min(b.y));
            let (right, bottom) = ((a.x + a.width).max(b.x + b.width), (a.y + a.height).max(b.y + b.height));
            Bounds { x, y, width: right - x, height: bottom - y }
        }
    }
}

fn intersection(a: Bounds, b: Bounds) -> Bounds {
    let both = a.intersection(b);
    if both.is_empty() || a.is_empty() || b.is_empty() { Bounds::default() } else { both }
}

impl UserData for Rectangle {
    fn add_fields<F: UserDataFields<Self>>(fields: &mut F) {
        fields.add_meta_field("__name", "Rectangle");
        numbers!(fields, "x" => 0.x, "y" => 0.y, "width" => 0.width, "w" => 0.width, "height" => 0.height, "h" => 0.height);
        fields.add_field_method_get("isEmpty", |_, this| Ok(this.0.is_empty()));
        fields.add_field_method_get("origin", |_, this| Ok(Point { x: this.0.x, y: this.0.y }));
        fields.add_field_method_set("origin", |_, this, to: Point| {
            (this.0.x, this.0.y) = (to.x, to.y);
            Ok(())
        });
        fields.add_field_method_get("size", |_, this| Ok(Size { width: this.0.width, height: this.0.height }));
        fields.add_field_method_set("size", |_, this, to: Size| {
            (this.0.width, this.0.height) = (to.width, to.height);
            Ok(())
        });
    }

    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        super::lenient(methods);
        methods.add_method("contains", |_, this, inner: Value| {
            let (outer, inner) = (this.0, match &inner {
                Value::UserData(data) if data.is::<Point>() => {
                    let at = *data.borrow::<Point>()?;
                    Bounds { x: at.x, y: at.y, width: 1, height: 1 }
                }
                Value::UserData(data) if data.is::<Self>() => data.borrow::<Self>()?.0,
                _ => return Err(wrong(&inner, "Point or Rectangle")),
            });
            Ok(!outer.is_empty() && !inner.is_empty() && intersection(outer, inner) == inner)
        });
        methods.add_method("intersects", |_, this, other: Self| Ok(!intersection(this.0, other.0).is_empty()));
        methods.add_method("union", |_, this, other: Self| Ok(Self(union(this.0, other.0))));
        methods.add_method("intersect", |_, this, other: Self| Ok(Self(intersection(this.0, other.0))));
        methods.add_meta_method(MetaMethod::BAnd, |_, this, other: Self| Ok(Self(intersection(this.0, other.0))));
        methods.add_meta_method(MetaMethod::BOr, |_, this, other: Self| Ok(Self(union(this.0, other.0))));
        methods.add_meta_method(MetaMethod::Eq, |_, this, other: Value| {
            let other = other.as_userdata().and_then(|data| data.borrow::<Self>().ok().map(|other| *other));
            Ok(other == Some(*this))
        });
        methods.add_meta_method(MetaMethod::ToString, |_, this, ()| {
            let Bounds { x, y, width, height } = this.0;
            Ok(format!("Rectangle{{ x={x}, y={y}, width={width}, height={height} }}"))
        });
    }
}

pub(super) fn install(lua: &Lua) -> mlua::Result<()> {
    let globals = lua.globals();
    globals.set("Point", lua.create_function(|lua, values: MultiValue| Point::of(&values, lua))?)?;
    globals.set("Size", lua.create_function(|lua, values: MultiValue| Size::of(&values, lua))?)?;
    globals.set("Rectangle", lua.create_function(|lua, values: MultiValue| Rectangle::of(&values, lua))?)
}
