//! What a sprite has besides its artwork: palettes, tags, slices, tilesets, the
//! selection and the grid.

use mlua::{UserDataFields, UserDataMethods, Value};
use sprite_core::{Document, Grid};

use super::{
    geometry::{Rectangle, text},
    palettes,
    parts::SpriteRef,
    selections, slices, tags, tilesets,
};

impl SpriteRef {
    /// Changes something as an undo step of its own.
    pub(super) fn step<R>(self, change: impl FnOnce(&mut Document) -> mlua::Result<R>) -> mlua::Result<R> {
        self.doc(|doc| {
            doc.commit();
            let result = change(doc);
            doc.commit();
            result
        })
    }
}

pub(super) fn fields<F: UserDataFields<SpriteRef>>(fields: &mut F) {
    palettes::sprite_fields(fields);
    tags::sprite_fields(fields);
    slices::sprite_fields(fields);
    tilesets::sprite_fields(fields);
    selections::sprite_fields(fields);
    fields.add_field_method_get("gridBounds", |_, this| {
        let Grid { x, y, width, height } = this.doc(|doc| Ok(doc.sprite().grid()))?;
        Ok(Rectangle(sprite_core::Bounds { x, y, width, height }))
    });
    fields.add_field_method_set("gridBounds", |_, this, Rectangle(bounds): Rectangle| {
        this.step(|doc| {
            doc.set_grid(Grid { x: bounds.x, y: bounds.y, width: bounds.width, height: bounds.height });
            Ok(())
        })
    });
    fields.add_field_method_get("tileManagementPlugin", |_, this| {
        this.doc(|doc| Ok(doc.sprite().tile_plugin().map(str::to_owned)))
    });
    fields.add_field_method_set("tileManagementPlugin", |_, this, name: Value| {
        this.step(|doc| {
            doc.set_tile_plugin(&text(&name).unwrap_or_default());
            Ok(())
        })
    });
}

pub(super) fn methods<M: UserDataMethods<SpriteRef>>(methods: &mut M) {
    palettes::sprite_methods(methods);
    tags::sprite_methods(methods);
    slices::sprite_methods(methods);
    tilesets::sprite_methods(methods);
}
