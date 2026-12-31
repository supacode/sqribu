//! Frames for scripts. They only have a number, and are whatever is there.

use mlua::{MetaMethod, UserData, UserDataFields, UserDataMethods, Value};

use super::{
    parts::{SpriteRef, is_same, or_nil},
    values::{Listed, number},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct FrameRef {
    pub(super) sprite: SpriteRef,
    /// From 0 on. There may be no such frame.
    pub(super) place: i64,
}

impl FrameRef {
    pub(super) fn new(sprite: SpriteRef, frame: usize) -> Self {
        Self { sprite, place: frame as i64 }
    }

    /// One that is some frames away, if it exists.
    fn beside(self, by: i64) -> mlua::Result<Option<Self>> {
        let place = self.place.saturating_add(by);
        self.sprite.look(|sprite| {
            let exists = (0..sprite.frames().len() as i64).contains(&place);
            Ok(exists.then_some(Self { place, ..self }))
        })
    }
}

impl Listed for FrameRef {
    const LIST: &'static str = "Frames";
}

impl UserData for FrameRef {
    fn add_fields<F: UserDataFields<Self>>(fields: &mut F) {
        fields.add_meta_field("__name", "Frame");
        fields.add_field_method_get("sprite", |_, this| Ok(this.sprite));
        fields.add_field_method_get("frameNumber", |_, this| Ok(this.place.saturating_add(1)));
        fields.add_field_method_get("previous", |lua, this| or_nil(lua, this.beside(-1)?));
        fields.add_field_method_get("next", |lua, this| or_nil(lua, this.beside(1)?));
        fields.add_field_method_get("duration", |_, this| {
            this.sprite.look(|sprite| {
                let frame = usize::try_from(this.place).ok().and_then(|place| sprite.frames().get(place));
                Ok(frame.map_or(0.0, |frame| f64::from(frame.duration_ms) / 1000.0))
            })
        });
        fields.add_field_method_set("duration", |_, this, seconds: Value| {
            let duration = (number(&seconds) * 1000.0).round().clamp(1.0, u16::MAX.into()) as u16;
            this.sprite.change(|doc| {
                if let Some(frame) = usize::try_from(this.place).ok().filter(|frame| *frame < doc.sprite().frames().len()) {
                    doc.set_frame_duration(frame, duration);
                }
                Ok(())
            })
        });
    }

    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        super::lenient(methods);
        methods.add_meta_method(MetaMethod::Eq, |_, this, other: Value| Ok(is_same(this, &other)));
    }
}
