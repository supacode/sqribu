//! What a sprite has besides its artwork: palettes, tags and slices.

use mlua::{UserDataFields, UserDataMethods};
use sprite_core::Document;

use super::{
    palettes,
    parts::SpriteRef,
    slices, tags,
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
}

pub(super) fn methods<M: UserDataMethods<SpriteRef>>(methods: &mut M) {
    palettes::sprite_methods(methods);
    tags::sprite_methods(methods);
    slices::sprite_methods(methods);
}
