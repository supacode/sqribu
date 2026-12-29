//! What a sprite has besides its artwork: palettes.

use mlua::{UserDataFields, UserDataMethods};
use sprite_core::Document;

use super::{
    palettes,
    parts::SpriteRef,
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
}

pub(super) fn methods<M: UserDataMethods<SpriteRef>>(methods: &mut M) {
    palettes::sprite_methods(methods);
}
