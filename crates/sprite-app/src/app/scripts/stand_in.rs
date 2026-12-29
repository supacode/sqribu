//! Frames and pictures, as far as palettes, tags and so on need them. This is where
//! the classes for those have to be connected.

use std::sync::Arc;

use mlua::{MetaMethod, UserData, UserDataFields, UserDataMethods, Value};
use sprite_core::{Document, Image};

use super::{
    geometry::whole,
    parts::{CelRef, SpriteRef, is_same},
    tilesets::TilesetRef,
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

impl UserData for CelRef {
    fn add_fields<F: UserDataFields<Self>>(fields: &mut F) {
        fields.add_meta_field("__name", "Cel");
        super::notes::fields(fields);
        fields.add_field_method_get("sprite", |_, this| Ok(this.sprite));
        fields.add_field_method_get("frameNumber", |_, this| Ok(this.frame + 1));
    }

    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        super::lenient(methods);
        super::notes::methods(methods);
        methods.add_meta_method(MetaMethod::Eq, |_, this, other: Value| Ok(is_same(this, &other)));
    }
}

/// Whether there is anything on a frame of a layer.
pub(super) fn has_cel(doc: &Document, layer: usize, frame: usize) -> bool {
    let layer = &doc.sprite().layers()[layer];
    !layer.is_group() && !layer.cel(frame).is_blank()
}

/// A copy of the pixels of a tile or a cel.
#[derive(Clone)]
pub(super) struct Picture(Arc<Image>);

/// The picture of a tile, or nothing if there is no such tile.
pub(super) fn tile_image(tileset: TilesetRef, tile: usize) -> mlua::Result<Option<Picture>> {
    tileset.doc(|doc, tileset| Ok(doc.sprite().tilesets()[tileset].tiles().get(tile).cloned().map(Picture)))
}

pub(super) fn cel_image(cel: CelRef) -> mlua::Result<Picture> {
    cel.doc(|doc, layer, frame| Ok(Picture(Arc::new(doc.sprite().layers()[layer].cel(frame).clone()))))
}

/// The pixels of a picture that a script gives to something.
pub(super) fn given_image(value: &Value) -> mlua::Result<Arc<Image>> {
    let picture = value.as_userdata().and_then(|data| data.borrow::<Picture>().ok().map(|picture| Arc::clone(&picture.0)));
    picture.ok_or_else(|| mlua::Error::runtime("An image is needed here."))
}

impl UserData for Picture {
    fn add_fields<F: UserDataFields<Self>>(fields: &mut F) {
        fields.add_meta_field("__name", "Image");
        fields.add_field_method_get("width", |_, this| Ok(this.0.width()));
        fields.add_field_method_get("height", |_, this| Ok(this.0.height()));
    }

    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        super::lenient(methods);
        methods.add_method("isEmpty", |_, this, ()| Ok(this.0.is_blank()));
        methods.add_method("getPixel", |_, this, (x, y): (i32, i32)| {
            Ok(this.0.get(x, y).map(u32::from_le_bytes))
        });
    }
}
