//! The global `app` of scripts.

use mlua::{Lua, MetaMethod, UserData, UserDataFields, UserDataMethods, Value};

use super::{
    host,
    parts::{LayerRef, SpriteRef, or_nil},
};

/// What `app` is made of. Values that are not from here can be added to it, which
/// is how the prelude does it; they are in the table that comes with it.
pub(super) struct AppObject;

impl UserData for AppObject {
    fn add_fields<F: UserDataFields<Self>>(fields: &mut F) {
        fields.add_meta_field("__name", "App");
        super::app_parts::fields(fields);
        for name in ["sprite", "activeSprite"] {
            fields.add_field_method_get(name, |lua, _| or_nil(lua, host::with(|app| Ok(SpriteRef::active(app)))?));
        }
        for name in ["layer", "activeLayer"] {
            fields.add_field_method_get(name, |lua, _| {
                let layer = host::with(|app| {
                    let doc = app.document();
                    Ok(SpriteRef::active(app).map(|sprite| LayerRef::new(sprite, doc, doc.active_layer())))
                });
                or_nil(lua, layer?)
            });
        }
        fields.add_field_method_get("isUIAvailable", |_, _| host::with(|app| Ok(!app.scripts.headless)));
    }

    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        methods.add_function("undo", |_, ()| {
            host::with(|app| {
                app.project.doc.undo();
                Ok(())
            })
        });
        methods.add_function("redo", |_, ()| {
            host::with(|app| {
                app.project.doc.redo();
                Ok(())
            })
        });
        // What scripts and the prelude have added themselves.
        methods.add_meta_function(MetaMethod::Index, |lua, (_, name): (Value, Value)| added(lua)?.raw_get::<Value>(name));
        methods.add_meta_function(MetaMethod::NewIndex, |lua, (_, name, value): (Value, Value, Value)| {
            added(lua)?.raw_set(name, value)
        });
    }
}

fn added(lua: &Lua) -> mlua::Result<mlua::Table> {
    const KEY: &str = "sprite app additions";
    if let Value::Table(table) = lua.named_registry_value(KEY)? {
        return Ok(table);
    }
    let table = lua.create_table()?;
    lua.set_named_registry_value(KEY, &table)?;
    Ok(table)
}

pub(super) fn install(lua: &Lua) -> mlua::Result<()> {
    lua.globals().set("app", AppObject)
}
