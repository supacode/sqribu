//! What `app` has besides sprites and their artwork.

use mlua::UserDataFields;

use super::{
    app_object::AppObject,
    ids::{API_VERSION, VERSION, Version},
};

pub(super) fn fields<F: UserDataFields<AppObject>>(fields: &mut F) {
    fields.add_field_method_get("version", |_, _| Ok(Version::parse(VERSION)));
    fields.add_field_method_get("apiVersion", |_, _| Ok(API_VERSION));
}
