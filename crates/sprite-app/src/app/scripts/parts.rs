//! What scripts hold on to: sprites, layers and so on. A script can keep these for
//! as long as it likes, so they only have the number of what they are about, and
//! look for it whenever they are used.

use mlua::{IntoLua, Lua, MetaMethod, UserData, UserDataFields, UserDataMethods, Value};
use sprite_core::Document;

use super::{
    super::{App, projects::Project},
    host,
};

pub(super) fn gone(kind: &str) -> mlua::Error {
    error(format!("This {kind} is gone."))
}

pub(super) fn error(text: impl std::fmt::Display) -> mlua::Error {
    mlua::Error::runtime(text)
}

/// An open sprite, by the number of its project.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) struct SpriteRef(pub(super) u64);

/// A layer, by its key.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) struct LayerRef {
    pub(super) sprite: SpriteRef,
    pub(super) key: u64,
}

/// A cel, by its key. Linked ones have the same, so there is the frame, too.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) struct CelRef {
    pub(super) sprite: SpriteRef,
    pub(super) key: u64,
    pub(super) frame: usize,
}

impl SpriteRef {
    /// The one that is showing. The empty one that is there while nothing is open
    /// does not count.
    pub(super) fn active(app: &App) -> Option<Self> {
        (!app.project.is_unused()).then(|| Self(app.project.id()))
    }

    pub(super) fn with<R>(self, use_it: impl FnOnce(&mut Project) -> mlua::Result<R>) -> mlua::Result<R> {
        host::with(|app| use_it(app.project_with(self.0).ok_or_else(|| gone("sprite"))?))
    }

    pub(super) fn doc<R>(self, use_it: impl FnOnce(&mut Document) -> mlua::Result<R>) -> mlua::Result<R> {
        self.with(|project| use_it(&mut project.doc))
    }
}

impl LayerRef {
    pub(super) fn new(sprite: SpriteRef, doc: &Document, layer: usize) -> Self {
        Self { sprite, key: doc.sprite().layers()[layer].key().number() }
    }

    /// Where the layer is now.
    pub(super) fn find(self, doc: &Document) -> mlua::Result<usize> {
        let mut layers = doc.sprite().layers().iter();
        layers.position(|layer| layer.key().number() == self.key).ok_or_else(|| gone("layer"))
    }

    pub(super) fn doc<R>(self, use_it: impl FnOnce(&mut Document, usize) -> mlua::Result<R>) -> mlua::Result<R> {
        self.sprite.doc(|doc| {
            let layer = self.find(doc)?;
            use_it(doc, layer)
        })
    }
}

impl CelRef {
    pub(super) fn new(sprite: SpriteRef, doc: &Document, layer: usize, frame: usize) -> Self {
        Self { sprite, key: doc.sprite().layers()[layer].cel_key(frame).number(), frame }
    }

    /// The layer and the frame where the cel is now. Of linked ones, that is the
    /// one on the same frame, or else the first.
    pub(super) fn find(self, doc: &Document) -> mlua::Result<(usize, usize)> {
        let frames = doc.sprite().frames().len();
        let mut layers = doc.sprite().layers().iter().enumerate();
        let found = layers.find_map(|(index, layer)| {
            let is_here = |frame: &usize| layer.cel_key(*frame).number() == self.key;
            let same = Some(self.frame).filter(|frame| *frame < frames).filter(is_here);
            Some((index, same.or_else(|| (0..frames).find(is_here))?))
        });
        found.ok_or_else(|| gone("cel"))
    }

    pub(super) fn doc<R>(self, use_it: impl FnOnce(&mut Document, usize, usize) -> mlua::Result<R>) -> mlua::Result<R> {
        self.sprite.doc(|doc| {
            let (layer, frame) = self.find(doc)?;
            use_it(doc, layer, frame)
        })
    }
}

/// Whether something in Lua is the same thing as this.
pub(super) fn is_same<T: PartialEq + 'static>(this: &T, other: &Value) -> bool {
    other.as_userdata().is_some_and(|data| data.borrow::<T>().is_ok_and(|other| *other == *this))
}

impl UserData for SpriteRef {
    fn add_fields<F: UserDataFields<Self>>(fields: &mut F) {
        fields.add_meta_field("__name", "Sprite");
        fields.add_field_method_get("width", |_, this| this.doc(|doc| Ok(doc.sprite().width())));
        fields.add_field_method_get("height", |_, this| this.doc(|doc| Ok(doc.sprite().height())));
        super::sprite_parts::fields(fields);
        super::notes::fields(fields);
    }

    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        super::lenient(methods);
        methods.add_meta_method(MetaMethod::Eq, |_, this, other: Value| Ok(is_same(this, &other)));
        super::sprite_parts::methods(methods);
        super::notes::methods(methods);
    }
}

impl UserData for LayerRef {
    fn add_fields<F: UserDataFields<Self>>(fields: &mut F) {
        fields.add_meta_field("__name", "Layer");
        super::notes::fields(fields);
        fields.add_field_method_get("sprite", |_, this| Ok(this.sprite));
        fields.add_field_method_get("name", |_, this| this.doc(|doc, layer| Ok(doc.sprite().layers()[layer].name.clone())));
        fields.add_field_method_set("name", |_, this, name: String| {
            this.doc(|doc, layer| {
                doc.rename_layer(layer, &name);
                Ok(())
            })
        });
    }

    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        super::lenient(methods);
        methods.add_meta_method(MetaMethod::Eq, |_, this, other: Value| Ok(is_same(this, &other)));
        super::notes::methods(methods);
    }
}

/// Something in Lua, or nil.
pub(super) fn or_nil(lua: &Lua, value: Option<impl IntoLua>) -> mlua::Result<Value> {
    value.map_or(Ok(Value::Nil), |value| value.into_lua(lua))
}
