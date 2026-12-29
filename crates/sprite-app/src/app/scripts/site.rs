//! What is active, as it was when a script asked for it.

use mlua::{UserData, UserDataFields, UserDataMethods};
use sprite_core::TilesetMode;

use super::{
    super::App,
    frames::FrameRef,
    images::ImageRef,
    parts::{CelRef, LayerRef, SpriteRef, or_nil},
};

#[derive(Clone, Copy, Default)]
pub(super) struct Site {
    pub(super) sprite: Option<SpriteRef>,
    pub(super) layer: Option<LayerRef>,
    pub(super) frame: Option<FrameRef>,
    pub(super) cel: Option<CelRef>,
    places_tiles: bool,
    tileset_mode: i64,
}

impl Site {
    pub(super) fn active(app: &mut App) -> Self {
        let tileset_mode = match app.tileset_mode {
            TilesetMode::Edit | TilesetMode::EditAndAdd => 0,
            TilesetMode::Automatic => 1,
            TilesetMode::Add => 2,
        };
        let Some(sprite) = SpriteRef::active(app) else {
            return Self { tileset_mode, ..Self::default() };
        };
        let doc = &mut app.project.doc;
        doc.settle_writing();
        let (layer, frame) = (doc.active_layer(), doc.active_frame());
        Self {
            sprite: Some(sprite),
            layer: Some(LayerRef::new(sprite, doc, layer)),
            frame: Some(FrameRef::new(sprite, frame)),
            cel: CelRef::at(sprite, doc.sprite(), layer, frame),
            places_tiles: doc.places_tiles(),
            tileset_mode,
        }
    }
}

impl UserData for Site {
    fn add_fields<F: UserDataFields<Self>>(fields: &mut F) {
        fields.add_meta_field("__name", "Site");
        fields.add_field_method_get("sprite", |lua, this| or_nil(lua, this.sprite));
        fields.add_field_method_get("layer", |lua, this| or_nil(lua, this.layer));
        fields.add_field_method_get("frame", |lua, this| or_nil(lua, this.frame));
        fields.add_field_method_get("frameNumber", |_, this| Ok(this.frame.map_or(1, |frame| frame.place + 1)));
        fields.add_field_method_get("cel", |lua, this| or_nil(lua, this.cel));
        fields.add_field_method_get("image", |lua, this| or_nil(lua, this.cel.map(ImageRef::of_cel)));
        fields.add_field_method_get("tilemapMode", |_, this| Ok(i64::from(this.places_tiles)));
        fields.add_field_method_get("tilesetMode", |_, this| Ok(this.tileset_mode));
    }

    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        super::lenient(methods);
    }
}
