//! Frames, as far as palettes, tags and so on need them. This is where
//! the classes for those have to be connected.

use mlua::{MetaMethod, UserData, UserDataFields, UserDataMethods, Value};

use super::{
    geometry::whole,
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

/// Which frame a script means with a frame or a number, counted from 0. Nothing
/// is the first one.
pub(super) fn frame_number(value: &Value) -> i32 {
    match value {
        Value::Nil => 0,
        Value::UserData(data) => data.borrow::<FrameRef>().map_or(-1, |frame| frame.frame as i32),
        other => whole(other).unwrap_or(0).saturating_sub(1),
    }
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
