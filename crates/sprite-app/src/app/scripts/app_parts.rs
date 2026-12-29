//! What `app` has besides sprites and their artwork.

use mlua::{UserDataFields, Value};

use super::{
    app_object::AppObject,
    host,
    ids::{API_VERSION, VERSION, Version},
    palettes::Palette,
};

pub(super) fn fields<F: UserDataFields<AppObject>>(fields: &mut F) {
    fields.add_field_method_get("defaultPalette", |_, _| {
        host::with(|app| Ok(Palette::Own(app.default_palette.clone(), Default::default())))
    });
    fields.add_field_method_set("defaultPalette", |_, _, palette: Value| {
        let (mut colors, _) = Palette::given(&palette)?.colors()?;
        colors.truncate(sprite_core::MAX_INDEXED);
        host::with(|app| {
            if !colors.is_empty() {
                app.default_palette = colors;
            }
            Ok(())
        })
    });
    fields.add_field_method_get("version", |_, _| Ok(Version::parse(VERSION)));
    fields.add_field_method_get("apiVersion", |_, _| Ok(API_VERSION));
}
