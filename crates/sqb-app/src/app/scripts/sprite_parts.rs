//! What a sprite has besides its artwork: palettes, tags, slices, tilesets, the
//! selection and the grid.

use mlua::{UserDataFields, UserDataMethods, Value};
use sqb_core::Grid;

use super::{
    geometry::{Rectangle, text},
    palettes,
    parts::SpriteRef,
    selections, slices, tags, tilesets,
};

pub(super) fn fields<F: UserDataFields<SpriteRef>>(fields: &mut F) {
    palettes::sprite_fields(fields);
    tags::sprite_fields(fields);
    slices::sprite_fields(fields);
    tilesets::sprite_fields(fields);
    selections::sprite_fields(fields);
    fields.add_field_method_get("gridBounds", |_, this| {
        let Grid { x, y, width, height, .. } = this.doc(|doc| Ok(doc.sprite().grid()))?;
        Ok(Rectangle(sqb_core::Bounds { x, y, width, height }))
    });
    fields.add_field_method_set("gridBounds", |_, this, Rectangle(bounds): Rectangle| {
        this.change(|doc| {
            doc.set_grid(Grid { x: bounds.x, y: bounds.y, width: bounds.width, height: bounds.height, ..doc.sprite().grid() });
            Ok(())
        })
    });
    fields.add_field_method_get("isometricGrid", |_, this| this.doc(|doc| Ok(doc.sprite().grid().isometric)));
    fields.add_field_method_set("isometricGrid", |_, this, isometric: bool| {
        this.change(|doc| {
            doc.set_grid(Grid { isometric, ..doc.sprite().grid() });
            Ok(())
        })
    });
    fields.add_field_method_get("tileManagementPlugin", |_, this| {
        this.doc(|doc| Ok(doc.sprite().tile_plugin().map(str::to_owned)))
    });
    fields.add_field_method_set("tileManagementPlugin", |_, this, name: Value| {
        this.change(|doc| {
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
