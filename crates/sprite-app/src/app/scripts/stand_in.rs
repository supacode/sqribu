//! Frames, as far as palettes, tags and so on need them. This is where
//! the classes for those have to be connected.

use mlua::{MetaMethod, UserData, UserDataFields, UserDataMethods, Value};

use super::{
    parts::{SpriteRef, is_same},
};

/// A frame, by its position.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct FrameRef {
    sprite: SpriteRef,
    frame: usize,
}

pub(super) fn frame(sprite: SpriteRef, frame: usize) -> FrameRef {
    FrameRef { sprite, frame }
}

impl UserData for FrameRef {
    fn add_fields<F: UserDataFields<Self>>(fields: &mut F) {
        fields.add_meta_field("__name", "Frame");
        fields.add_field_method_get("sprite", |_, this| Ok(this.sprite));
        fields.add_field_method_get("frameNumber", |_, this| Ok(this.frame + 1));
    }

    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        super::lenient(methods);
        methods.add_meta_method(MetaMethod::Eq, |_, this, other: Value| Ok(is_same(this, &other)));
    }
}
