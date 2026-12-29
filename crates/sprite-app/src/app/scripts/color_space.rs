//! Color profiles for scripts, which know them as color spaces.

use std::path::Path;

use mlua::{Lua, MetaMethod, UserData, UserDataFields, UserDataMethods, Value};
use sprite_core::ColorProfile;

use super::{
    super::color_profiles::read_profile,
    parts::error,
    values::{is_true, text, thing},
};

#[derive(Clone, Debug, Default)]
pub(super) struct ColorSpace {
    pub(super) profile: ColorProfile,
    /// Another name, if a script gave it one. That is not a part of the profile.
    name: Option<String>,
}

impl ColorSpace {
    pub(super) fn new(profile: ColorProfile) -> Self {
        Self { profile, name: None }
    }

    /// From what the function was given: another one, a file or a choice.
    fn of(value: &Value) -> mlua::Result<Self> {
        if let Some(other) = thing::<Self>(value) {
            return Ok(other);
        }
        let mut profile = ColorProfile::None;
        if let Value::Table(table) = value {
            if let Some(path) = text(&table.get("fromFile")?) {
                profile = read_profile(Path::new(&path), true).map_err(error)?;
            } else if is_true(&table.get("sRGB")?) {
                profile = ColorProfile::Srgb;
            }
        }
        Ok(Self::new(profile))
    }
}

impl UserData for ColorSpace {
    fn add_fields<F: UserDataFields<Self>>(fields: &mut F) {
        fields.add_meta_field("__name", "ColorSpace");
        fields.add_field_method_get("name", |_, this| Ok(this.name.clone().unwrap_or_else(|| this.profile.name())));
        fields.add_field_method_set("name", |_, this, name: Value| {
            this.name = text(&name).or(this.name.take());
            Ok(())
        });
    }

    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        super::lenient(methods);
        methods.add_meta_method(MetaMethod::Eq, |_, this, other: Value| {
            Ok(thing::<Self>(&other).is_some_and(|other| other.profile == this.profile))
        });
    }
}

pub(super) fn install(lua: &Lua) -> mlua::Result<()> {
    lua.globals().set("ColorSpace", lua.create_function(|_, value: Value| ColorSpace::of(&value))?)
}
