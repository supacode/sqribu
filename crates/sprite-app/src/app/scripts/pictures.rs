//! The images of scripts, as far as other things are made of them. They are only
//! known by the properties that scripts see.

use mlua::{Lua, MultiValue, ObjectLike, Value};
use sprite_core::ToGray;

use super::{color::Color, commands, geometry::whole, host};

/// Most pixels that such an image may have.
const MOST: usize = 1 << 22;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Mode {
    Rgb,
    Gray,
    Indexed,
}

impl Mode {
    fn of(number: i32) -> Option<Self> {
        [Self::Rgb, Self::Gray, Self::Indexed].into_iter().find(|mode| *mode as i32 == number)
    }

    /// How many bytes a pixel takes.
    fn bytes(self) -> usize {
        match self {
            Self::Rgb => 4,
            Self::Gray => 2,
            Self::Indexed => 1,
        }
    }

    /// The alpha of a pixel with the rest of it. Palette entries have none.
    pub(super) fn alpha(self, pixel: u32) -> Option<(u32, u8)> {
        match self {
            Self::Rgb => Some((pixel & 0x00FF_FFFF, (pixel >> 24) as u8)),
            Self::Gray => Some((pixel & 0xFF, (pixel >> 8) as u8)),
            Self::Indexed => None,
        }
    }

    pub(super) fn with_alpha(self, rest: u32, alpha: u8) -> u32 {
        match self {
            Self::Rgb => rest | u32::from(alpha) << 24,
            Self::Gray => rest | u32::from(alpha) << 8,
            Self::Indexed => rest,
        }
    }
}

/// The pixels of an image, as the numbers that scripts have for them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Picture {
    pub(super) mode: Mode,
    pub(super) width: i32,
    pub(super) height: i32,
    pub(super) pixels: Vec<u32>,
}

/// A property of something in Lua, or nil.
pub(super) fn property(of: &Value, name: &str) -> mlua::Result<Value> {
    match of {
        Value::Table(table) => table.get(name),
        Value::UserData(data) => data.get(name),
        _ => Ok(Value::Nil),
    }
}

impl Picture {
    /// The pixels of an image. `None` if it is something else.
    pub(super) fn of(value: &Value) -> mlua::Result<Option<Self>> {
        let Value::String(bytes) = property(value, "bytes")? else {
            return Ok(None);
        };
        let number = |name| Ok::<_, mlua::Error>(whole(&property(value, name)?).unwrap_or(0));
        let (width, height) = (number("width")?, number("height")?);
        let Some(mode) = Mode::of(number("colorMode")?).filter(|_| width > 0 && height > 0) else {
            return Ok(None);
        };
        let count = width as usize * height as usize;
        if count > MOST {
            return Err(mlua::Error::runtime(format!("An image of {width} × {height} pixels is too large for this.")));
        }
        let bytes = bytes.as_bytes();
        let number = |bytes: &[u8]| bytes.iter().rev().fold(0, |number, byte| number << 8 | u32::from(*byte));
        let pixels: Vec<u32> = bytes.chunks_exact(mode.bytes()).map(number).collect();
        Ok(Some(Self { mode, width, height, pixels }).filter(|picture| picture.pixels.len() == count))
    }

    /// A new image for a script.
    pub(super) fn to_lua(&self, lua: &Lua) -> mlua::Result<Value> {
        let Value::Function(new) = lua.globals().get("Image")? else {
            return Ok(Value::Nil);
        };
        let image: mlua::AnyUserData = new.call((self.width, self.height, self.mode as i32))?;
        let bytes = self.pixels.iter().flat_map(|pixel| pixel.to_le_bytes().into_iter().take(self.mode.bytes()));
        image.set("bytes", lua.create_string(bytes.collect::<Vec<_>>())?)?;
        Ok(Value::UserData(image))
    }
}

/// The number of a pixel with a color, which may be that number already.
pub(super) fn pixel_number(values: &MultiValue, mode: Mode, lua: &Lua) -> mlua::Result<u32> {
    if let (1, Some(Value::Integer(number))) = (values.len(), values.front()) {
        return Ok(*number as u32);
    }
    let ink = commands::ink(Color::of(values, lua)?)?;
    let [r, g, b, a] = ink.color;
    match (mode, ink.index) {
        (Mode::Rgb, _) => Ok(u32::from_le_bytes([r, g, b, a])),
        (Mode::Gray, _) => Ok(u32::from_le_bytes([ToGray::default().gray([r, g, b, a])[0], a, 0, 0])),
        (Mode::Indexed, Some(index)) => Ok(index as u32),
        (Mode::Indexed, None) => host::with(|app| Ok(app.document().sprite().pixel_for(ink.color, None)[0].into())),
    }
}

/// An image with nothing but what is needed here.
#[cfg(test)]
pub(super) mod stand_in {
    use mlua::{Lua, UserData, UserDataFields};

    struct Image {
        size: [i32; 2],
        mode: i32,
        bytes: Vec<u8>,
    }

    impl UserData for Image {
        fn add_fields<F: UserDataFields<Self>>(fields: &mut F) {
            fields.add_field_method_get("width", |_, this| Ok(this.size[0]));
            fields.add_field_method_get("height", |_, this| Ok(this.size[1]));
            fields.add_field_method_get("colorMode", |_, this| Ok(this.mode));
            fields.add_field_method_get("bytes", |lua, this| lua.create_string(&this.bytes));
            fields.add_field_method_set("bytes", |_, this, bytes: mlua::LuaString| {
                this.bytes = bytes.as_bytes().to_vec();
                Ok(())
            });
        }
    }

    pub(in crate::app::scripts) fn install(lua: &Lua) -> mlua::Result<()> {
        let new = |_: &Lua, (width, height, mode): (i32, i32, i32)| Ok(Image { size: [width, height], mode, bytes: Vec::new() });
        lua.globals().set("Image", lua.create_function(new)?)
    }
}
