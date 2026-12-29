//! Colors for scripts.

use mlua::{FromLua, Lua, MetaMethod, MultiValue, Table, UserData, UserDataFields, UserDataMethods, Value};
use sprite_core::{HueModel, Sprite, hue::{from_hue, to_hue}};

use super::{
    host,
    image_spec::Mode,
    picture::{color_of, gray_number, rgba_number},
    values::{integer, number, raw},
};

/// A color as a script wrote it down.
#[derive(Clone, Copy, Debug, Default)]
pub(super) enum Color {
    /// None at all.
    #[default]
    Mask,
    Rgb([u8; 4]),
    /// Hue in degrees, saturation and value from 0 to 1, and the opacity.
    Hsv([f64; 3], u8),
    /// The same with lightness.
    Hsl([f64; 3], u8),
    /// How light it is, and the opacity.
    Gray(u8, u8),
    /// A place in the palette of the active sprite.
    Index(usize),
    /// A tile, which only has a color where one is asked for.
    Tile(u32),
}

impl PartialEq for Color {
    fn eq(&self, other: &Self) -> bool {
        let close = |a: &[f64; 3], b: &[f64; 3]| (a[0] - b[0]).abs() < 0.001 && (a[1] - b[1]).abs() < 0.00001 && (a[2] - b[2]).abs() < 0.00001;
        match (self, other) {
            (Self::Mask, Self::Mask) => true,
            // Another way to say that there is none.
            (Self::Mask, Self::Rgb(color)) | (Self::Rgb(color), Self::Mask) => *color == [0; 4],
            (Self::Rgb(a), Self::Rgb(b)) => a == b,
            (Self::Hsv(a, alpha), Self::Hsv(b, other)) | (Self::Hsl(a, alpha), Self::Hsl(b, other)) => alpha == other && close(a, b),
            (Self::Gray(a, alpha), Self::Gray(b, other)) => (a, alpha) == (b, other),
            (Self::Index(a), Self::Index(b)) => a == b,
            (Self::Tile(a), Self::Tile(b)) => a == b,
            _ => false,
        }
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

/// How the active sprite stores its pixels.
fn active_mode() -> mlua::Result<Mode> {
    host::with(|app| Ok(Mode::of_sprite(app.document().sprite())))
}

impl Color {
    /// What it looks like.
    pub(super) fn rgba(self) -> mlua::Result<sprite_core::Color> {
        let with = |[r, g, b]: [u8; 3], alpha: u8| [r, g, b, alpha];
        match self {
            Self::Mask | Self::Tile(_) => Ok([0; 4]),
            Self::Rgb(color) => Ok(color),
            Self::Hsv(color, alpha) => Ok(with(from_hue(color, HueModel::Hsv), alpha)),
            Self::Hsl(color, alpha) => Ok(with(from_hue(color, HueModel::Hsl), alpha)),
            Self::Gray(gray, alpha) => Ok([gray, gray, gray, alpha]),
            Self::Index(index) => host::with(|app| Ok(app.document().sprite().palette().get(index).copied().unwrap_or_default())),
        }
    }

    /// Hue, saturation and value or lightness.
    fn hue(self, model: HueModel) -> mlua::Result<[f64; 3]> {
        match (self, model) {
            (Self::Hsv(color, _), HueModel::Hsv) | (Self::Hsl(color, _), HueModel::Hsl) => Ok(color),
            _ => {
                let [r, g, b, _] = self.rgba()?;
                Ok(to_hue([r, g, b], model))
            }
        }
    }

    /// Whether its own hue is the one that goes with lightness.
    fn own_model(self) -> HueModel {
        if matches!(self, Self::Hsl(..)) { HueModel::Hsl } else { HueModel::Hsv }
    }

    fn set_hue(&mut self, model: HueModel, place: usize, to: f64) -> mlua::Result<()> {
        let mut color = self.hue(model)?;
        let alpha = self.rgba()?[3];
        color[place] = if to.is_finite() { to } else { 0.0 };
        *self = match model {
            HueModel::Hsv => Self::Hsv(color, alpha),
            HueModel::Hsl => Self::Hsl(color, alpha),
        };
        Ok(())
    }

    fn gray(self) -> mlua::Result<u8> {
        match self {
            Self::Gray(gray, _) => Ok(gray),
            _ => Ok((self.hue(HueModel::Hsl)?[2] * 255.0) as u8),
        }
    }

    /// The palette entry in the active sprite that it is, or is most like.
    fn index(self) -> mlua::Result<usize> {
        match self {
            Self::Mask => Ok(0),
            Self::Index(index) => Ok(index),
            Self::Tile(tile) => Ok(tile as usize),
            _ => {
                let color = self.rgba()?;
                host::with(|app| Ok(Sprite::entry_like(app.document().sprite().palette(), color).unwrap_or(0)))
            }
        }
    }

    /// The value of a pixel of an image that has this color.
    pub(super) fn pixel(self, mode: Mode) -> mlua::Result<u32> {
        match (mode, self) {
            (Mode::Tilemap, Self::Tile(tile)) => Ok(tile),
            (Mode::Rgb, _) => self.rgba().map(rgba_number),
            (Mode::Gray, _) => Ok(gray_number(self.gray()?, self.rgba()?[3])),
            (Mode::Indexed | Mode::Tilemap, _) => Ok(self.index()? as u32),
        }
    }

    /// The other way around.
    pub(super) fn of_pixel(number: u32, mode: Mode) -> Self {
        let [gray, alpha, ..] = number.to_le_bytes();
        match mode {
            Mode::Rgb => Self::Rgb(color_of(number, mode, 0, &[])),
            Mode::Gray => Self::Gray(gray, alpha),
            Mode::Indexed => Self::Index(number as usize),
            Mode::Tilemap => Self::Tile(number),
        }
    }

    /// From what a function was given: three or four numbers, a pixel of the
    /// active sprite, a table or another color.
    pub(super) fn of(values: &MultiValue, lua: &Lua) -> mlua::Result<Self> {
        let parts: Vec<_> = values.iter().map_while(part).collect();
        match (&parts[..], values.front()) {
            ([r, g, b, rest @ ..], _) => Ok(Self::Rgb([*r, *g, *b, rest.first().copied().unwrap_or(255)])),
            ([r, g], _) => Ok(Self::Rgb([*r, *g, 0, 255])),
            (_, None | Some(Value::Nil)) => Ok(Self::default()),
            (_, Some(value)) => Self::from_lua(value.clone(), lua),
        }
    }

    /// The pixel that a function was given: its value, or any color from there on.
    pub(super) fn pixel_from(values: &[Value], mode: Mode, lua: &Lua) -> mlua::Result<u32> {
        match values {
            [value @ (Value::Integer(_) | Value::Number(_)), ..] => Ok(raw(value)),
            values => Self::of(&values.iter().cloned().collect(), lua)?.pixel(mode),
        }
    }

    fn of_table(table: &Table) -> mlua::Result<Self> {
        let given = |name: &str| -> mlua::Result<Option<Value>> { Ok(Some(table.get::<Value>(name)?).filter(|value| !value.is_nil())) };
        let any = |names: [&str; 3]| -> mlua::Result<bool> { Ok(given(names[0])?.is_some() || given(names[1])?.is_some() || given(names[2])?.is_some()) };
        let get = |name: &str| -> mlua::Result<Value> { table.get(name) };
        let alpha = |name: &str| -> mlua::Result<u8> { Ok(part(&get(name)?).unwrap_or(255)) };
        let bytes = |names: [&str; 3]| -> mlua::Result<[u8; 3]> {
            let mut color = [0; 3];
            for (value, name) in color.iter_mut().zip(names) {
                *value = part(&get(name)?).unwrap_or(0);
            }
            Ok(color)
        };
        let numbers = |names: [&str; 3]| -> mlua::Result<[f64; 3]> {
            let mut color = [0.0; 3];
            for (value, name) in color.iter_mut().zip(names) {
                *value = Some(number(&get(name)?)).filter(|number| number.is_finite()).unwrap_or(0.0);
            }
            Ok(color)
        };
        for (names, opacity) in [(["r", "g", "b"], "a"), (["red", "green", "blue"], "alpha")] {
            if any(names)? {
                let [r, g, b] = bytes(names)?;
                return Ok(Self::Rgb([r, g, b, alpha(opacity)?]));
            }
        }
        for (names, opacity) in [(["h", "s", "v"], "a"), (["hue", "saturation", "value"], "alpha")] {
            if given(names[2])?.is_some() {
                return Ok(Self::Hsv(numbers(names)?, alpha(opacity)?));
            }
        }
        for (names, opacity) in [(["h", "s", "l"], "a"), (["hue", "saturation", "lightness"], "alpha")] {
            if given(names[2])?.is_some() {
                return Ok(Self::Hsl(numbers(names)?, alpha(opacity)?));
            }
        }
        if let Some(gray) = given("gray")? {
            return Ok(Self::Gray(part(&gray).unwrap_or(0), alpha("alpha")?));
        }
        if let Some(index) = given("index")? {
            return Ok(Self::Index(integer(&index).clamp(0, 0xFFFF) as usize));
        }
        Ok(given("tile")?.map_or(Self::Mask, |tile| Self::Tile(raw(&tile))))
    }
}

impl FromLua for Color {
    fn from_lua(value: Value, _: &Lua) -> mlua::Result<Self> {
        match &value {
            Value::UserData(data) if data.is::<Self>() => Ok(*data.borrow::<Self>()?),
            Value::Table(table) => Self::of_table(table),
            Value::Integer(number) => Ok(Self::of_pixel(*number as u32, active_mode()?)),
            Value::Nil => Ok(Self::Mask),
            _ => Err(mlua::Error::FromLuaConversionError { from: value.type_name(), to: "Color".into(), message: None }),
        }
    }
}

impl UserData for Color {
    fn add_fields<F: UserDataFields<Self>>(fields: &mut F) {
        fields.add_meta_field("__name", "Color");
        for (place, name) in [(0, "red"), (0, "r"), (1, "green"), (1, "g"), (2, "blue"), (2, "b")] {
            fields.add_field_method_get(name, move |_, this| Ok(this.rgba()?[place]));
            fields.add_field_method_set(name, move |_, this, value: Value| {
                let mut color = this.rgba()?;
                color[place] = part(&value).unwrap_or(0);
                *this = Self::Rgb(color);
                Ok(())
            });
        }
        for name in ["alpha", "a"] {
            fields.add_field_method_get(name, |_, this| Ok(this.rgba()?[3]));
            fields.add_field_method_set(name, |_, this, value: Value| {
                let alpha = part(&value).unwrap_or(0);
                match this {
                    Self::Hsv(_, old) | Self::Hsl(_, old) | Self::Gray(_, old) => *old = alpha,
                    _ => {
                        let [r, g, b, _] = this.rgba()?;
                        *this = Self::Rgb([r, g, b, alpha]);
                    }
                }
                Ok(())
            });
        }
        for (name, model, place) in [
            ("hsvHue", Some(HueModel::Hsv), 0),
            ("hsvSaturation", Some(HueModel::Hsv), 1),
            ("hsvValue", Some(HueModel::Hsv), 2),
            ("hslHue", Some(HueModel::Hsl), 0),
            ("hslSaturation", Some(HueModel::Hsl), 1),
            ("hslLightness", Some(HueModel::Hsl), 2),
            ("hue", None, 0),
            ("saturation", None, 1),
            ("value", Some(HueModel::Hsv), 2),
            ("lightness", Some(HueModel::Hsl), 2),
        ] {
            fields.add_field_method_get(name, move |_, this| Ok(this.hue(model.unwrap_or(this.own_model()))?[place]));
            fields.add_field_method_set(name, move |_, this, value: Value| {
                this.set_hue(model.unwrap_or(this.own_model()), place, number(&value))
            });
        }
        fields.add_field_method_get("gray", |_, this| this.gray());
        fields.add_field_method_set("gray", |_, this, value: Value| {
            *this = Self::Gray(part(&value).unwrap_or(0), this.rgba()?[3]);
            Ok(())
        });
        fields.add_field_method_get("index", |_, this| this.index());
        fields.add_field_method_set("index", |_, this, value: Value| {
            *this = Self::Index(integer(&value).clamp(0, 0xFFFF) as usize);
            Ok(())
        });
        fields.add_field_method_get("rgbaPixel", |_, this| this.pixel(Mode::Rgb));
        fields.add_field_method_get("grayPixel", |_, this| this.pixel(Mode::Gray));
    }

    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        super::lenient(methods);
        methods.add_meta_method(MetaMethod::Eq, |_, this, other: Value| Ok(super::parts::is_same(this, &other)));
        methods.add_meta_method(MetaMethod::ToString, |_, this, ()| {
            Ok(match this {
                Self::Mask => "Color{ }".to_owned(),
                Self::Rgb([r, g, b, a]) => format!("Color{{ r={r}, g={g}, b={b}, a={a} }}"),
                Self::Hsv([h, s, v], a) => format!("Color{{ h={h}, s={s}, v={v}, a={a} }}"),
                Self::Hsl([h, s, l], a) => format!("Color{{ h={h}, s={s}, l={l}, a={a} }}"),
                Self::Gray(gray, a) => format!("Color{{ gray={gray}, alpha={a} }}"),
                Self::Index(index) => format!("Color{{ index={index} }}"),
                Self::Tile(tile) => format!("Color{{ tile={tile} }}"),
            })
        });
    }
}

pub(super) fn install(lua: &Lua) -> mlua::Result<()> {
    lua.globals().set("Color", lua.create_function(|lua, values: MultiValue| Color::of(&values, lua))?)
}

#[cfg(test)]
mod tests {
    use super::super::tests::{ran, run};

    #[test]
    fn colors_can_be_written_in_many_ways() {
        let (_, text) = ran(
            "print(Color(), Color(1, 2, 3), Color{ red=1, green=2, blue=3, alpha=4 }, Color{ gray=9 }, Color{ index=3 }, Color{ tile=5 })
             print(Color{ h=120, s=1, v=1 }.green, Color{ hue=120, saturation=1, lightness=0.5 }.green, Color{ h=1, s=2, l=0/0 }.red >= 0)
             print(Color(0xFF030201) == Color(1, 2, 3), Color{ h=9, s=0.5, v=0.5 } == Color{ h=9.0001, s=0.5, v=0.5 }, Color(1, 2, 3) ~= 1, Color(9, 9, 9) == Color{ gray=9 })
             local c = Color(255, 0, 0) print(c.hue, c.saturation, c.value, c.lightness, c.gray, c.rgbaPixel == 0xFF0000FF, c.grayPixel)
             c.hue = 240 print(c, c.blue) c.alpha = 7 print(c.alpha) c.hslLightness = 1 print(c) c.red = 300 print(c.red) c.gray = 8 print(c) c.index = 2 print(c)",
        );
        let expected = "Color{ }\tColor{ r=1, g=2, b=3, a=255 }\tColor{ r=1, g=2, b=3, a=4 }\tColor{ gray=9, alpha=255 }\tColor{ index=3 }\tColor{ tile=5 }\n\
                        255\t255\ttrue\ntrue\ttrue\ttrue\tfalse\n0.0\t1.0\t1.0\t0.5\t127\ttrue\t65407\n\
                        Color{ h=240, s=1, v=1, a=255 }\t255\n7\nColor{ h=240, s=1, l=1, a=7 }\n255\nColor{ gray=8, alpha=7 }\nColor{ index=2 }";
        assert_eq!(text, expected);
    }

    #[test]
    fn both_buttons_have_a_color() {
        let (mut app, text) = ran(
            "local s = Sprite(4, 4, ColorMode.INDEXED) app.fgColor = Color{ h=120, s=1, v=1 } app.bgColor = 2
             print(app.fgColor, app.bgColor, app.fgColor.green) app.bgColor = Color(1, 2, 3) print(app.bgColor)
             print(Color(4), Color(4) == Color{ index=4 })",
        );
        assert_eq!(text, "Color{ h=120, s=1, v=1, a=255 }\tColor{ index=2 }\t255\nColor{ r=1, g=2, b=3, a=255 }\nColor{ index=4 }\ttrue");
        assert_eq!(app.primary(), [0, 255, 0, 255]);
        app.primary.color = [5, 6, 7, 255];
        assert_eq!(run(&mut app, "print(app.fgColor)"), "Color{ r=5, g=6, b=7, a=255 }");
    }
}
