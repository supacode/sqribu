//! What images and sprites are like, for scripts: their size and colors.

use mlua::{Lua, MetaMethod, UserData, UserDataFields, UserDataMethods, Value};
use sprite_core::{ColorMode, ColorProfile, Sprite};

use super::{
    color_space::ColorSpace,
    parts::error,
    values::{integer, raw, short, thing},
};

/// What the pixels of an image are.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum Mode {
    #[default]
    Rgb,
    Gray,
    Indexed,
    /// Tiles instead of pixels.
    Tilemap,
}

impl Mode {
    /// The number that scripts know it by.
    pub(super) fn number(self) -> i64 {
        match self {
            Self::Rgb => 0,
            Self::Gray => 1,
            Self::Indexed => 2,
            Self::Tilemap => 4,
        }
    }

    pub(super) fn of(value: &Value) -> mlua::Result<Self> {
        let number = integer(value);
        let mut all = [Self::Rgb, Self::Gray, Self::Indexed, Self::Tilemap].into_iter();
        all.find(|mode| mode.number() == number).ok_or_else(|| error(format!("There is no color mode {number}.")))
    }

    pub(super) fn of_sprite(sprite: &Sprite) -> Self {
        match sprite.color_mode() {
            ColorMode::Rgb => Self::Rgb,
            ColorMode::Gray => Self::Gray,
            ColorMode::Indexed { .. } => Self::Indexed,
        }
    }

    /// How many bytes a pixel has.
    pub(super) fn bytes(self) -> usize {
        match self {
            Self::Rgb | Self::Tilemap => 4,
            Self::Gray => 2,
            Self::Indexed => 1,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub(super) struct ImageSpec {
    pub(super) mode: Mode,
    pub(super) width: i32,
    pub(super) height: i32,
    /// The value of pixels that are transparent.
    pub(super) mask: u32,
    pub(super) profile: ColorProfile,
}

impl Default for ImageSpec {
    fn default() -> Self {
        Self { mode: Mode::Rgb, width: 1, height: 1, mask: 0, profile: ColorProfile::None }
    }
}

/// The palette entry that means transparent, or 0.
pub(super) fn mask_of(sprite: &Sprite) -> u32 {
    match sprite.color_mode() {
        ColorMode::Indexed { transparent } => transparent.into(),
        _ => 0,
    }
}

impl ImageSpec {
    pub(super) fn of_sprite(sprite: &Sprite) -> Self {
        Self {
            mode: Mode::of_sprite(sprite),
            width: sprite.width() as i32,
            height: sprite.height() as i32,
            mask: mask_of(sprite),
            profile: sprite.color_profile().clone(),
        }
    }

    pub(super) fn of(value: &Value) -> mlua::Result<Self> {
        if let Some(other) = thing::<Self>(value) {
            return Ok(other);
        }
        let mut spec = Self::default();
        if let Value::Table(table) = value {
            if let mode @ (Value::Integer(_) | Value::Number(_)) = table.get("colorMode")? {
                spec.mode = Mode::of(&mode)?;
            }
            for (name, side) in [("width", &mut spec.width), ("height", &mut spec.height)] {
                if let size @ (Value::Integer(_) | Value::Number(_) | Value::String(_)) = table.get(name)? {
                    *side = short(&size);
                }
            }
            spec.mask = raw(&table.get("transparentColor")?);
        }
        Ok(spec)
    }
}

impl UserData for ImageSpec {
    fn add_fields<F: UserDataFields<Self>>(fields: &mut F) {
        fields.add_meta_field("__name", "ImageSpec");
        fields.add_field_method_get("colorMode", |_, this| Ok(this.mode.number()));
        fields.add_field_method_set("colorMode", |_, this, mode: Value| {
            this.mode = Mode::of(&mode)?;
            Ok(())
        });
        fields.add_field_method_get("colorSpace", |_, this| Ok(ColorSpace::new(this.profile.clone())));
        fields.add_field_method_set("colorSpace", |_, this, space: Value| {
            this.profile = thing::<ColorSpace>(&space).ok_or_else(|| error("ColorSpace expected"))?.profile;
            Ok(())
        });
        fields.add_field_method_get("width", |_, this| Ok(this.width));
        fields.add_field_method_set("width", |_, this, width: Value| {
            this.width = short(&width);
            Ok(())
        });
        fields.add_field_method_get("height", |_, this| Ok(this.height));
        fields.add_field_method_set("height", |_, this, height: Value| {
            this.height = short(&height);
            Ok(())
        });
        fields.add_field_method_get("transparentColor", |_, this| Ok(this.mask));
        fields.add_field_method_set("transparentColor", |_, this, mask: Value| {
            this.mask = raw(&mask);
            Ok(())
        });
    }

    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        super::lenient(methods);
        methods.add_meta_method(MetaMethod::Eq, |_, this, other: Value| Ok(super::parts::is_same(this, &other)));
    }
}

pub(super) fn install(lua: &Lua) -> mlua::Result<()> {
    lua.globals().set("ImageSpec", lua.create_function(|_, value: Value| ImageSpec::of(&value))?)
}
