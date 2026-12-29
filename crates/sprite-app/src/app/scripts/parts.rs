//! What scripts hold on to: sprites, layers and so on. A script can keep these for
//! as long as it likes, so they only have the number of what they are about, and
//! look for it whenever they are used.

use mlua::{IntoLua, Lua, Value};
use sprite_core::{Document, Sprite};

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

/// A cel, by its key. Linked cels have the same one, so the frame says which of
/// them it is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) struct CelRef {
    pub(super) sprite: SpriteRef,
    pub(super) key: u64,
    pub(super) frame: usize,
}

impl SpriteRef {
    /// The one that is showing. The empty one that is there while nothing is open
    /// does not count, and neither does one that a script has turned away from.
    pub(super) fn active(app: &App) -> Option<Self> {
        let id = app.project.id();
        (!app.project.is_unused() && app.scripts.turned_from != Some(id)).then_some(Self(id))
    }

    pub(super) fn with<R>(self, use_it: impl FnOnce(&mut Project) -> mlua::Result<R>) -> mlua::Result<R> {
        host::with(|app| {
            let background = app.secondary.color;
            let project = app.project_with(self.0).ok_or_else(|| gone("sprite"))?;
            project.doc.set_background_color(background);
            use_it(project)
        })
    }

    pub(super) fn doc<R>(self, use_it: impl FnOnce(&mut Document) -> mlua::Result<R>) -> mlua::Result<R> {
        self.with(|project| use_it(&mut project.doc))
    }

    /// Looks at the sprite, with everything that was drawn so far.
    pub(super) fn look<R>(self, use_it: impl FnOnce(&Sprite) -> mlua::Result<R>) -> mlua::Result<R> {
        self.doc(|doc| {
            doc.settle_writing();
            use_it(doc.sprite())
        })
    }

    /// Changes the sprite, as an undo step of its own.
    pub(super) fn change<R>(self, use_it: impl FnOnce(&mut Document) -> mlua::Result<R>) -> mlua::Result<R> {
        self.doc(|doc| {
            doc.commit();
            let result = use_it(doc);
            doc.commit();
            result
        })
    }

    /// Goes to the tab of the sprite.
    pub(super) fn select(self) -> mlua::Result<()> {
        host::with(|app| {
            let place = (0..app.project_count()).find(|place| app.project_at(*place).id() == self.0);
            let place = place.ok_or_else(|| gone("sprite"))?;
            app.scripts.turned_from = None;
            if place != app.active_project() {
                app.select_project(place);
            }
            Ok(())
        })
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

    /// Looks at the layer, with everything that was drawn so far.
    pub(super) fn look<R>(self, use_it: impl FnOnce(&Sprite, usize) -> mlua::Result<R>) -> mlua::Result<R> {
        self.doc(|doc, layer| {
            doc.settle_writing();
            use_it(doc.sprite(), layer)
        })
    }

    /// Changes the layer, as an undo step of its own.
    pub(super) fn change<R>(self, use_it: impl FnOnce(&mut Document, usize) -> mlua::Result<R>) -> mlua::Result<R> {
        self.sprite.change(|doc| {
            let layer = self.find(doc)?;
            use_it(doc, layer)
        })
    }
}

impl CelRef {
    /// The cel of a layer on a frame, if there is one.
    pub(super) fn at(sprite: SpriteRef, of: &Sprite, layer: usize, frame: usize) -> Option<Self> {
        (frame < of.frames().len() && of.has_cel(layer, frame))
            .then(|| Self { sprite, key: of.layers()[layer].cel_key(frame).number(), frame })
    }

    /// The layer and the frame where the cel is now.
    pub(super) fn find(self, doc: &Document) -> mlua::Result<(usize, usize)> {
        let sprite = doc.sprite();
        let is_it = |layer: usize, frame: usize| {
            let layer = &sprite.layers()[layer];
            !layer.is_group() && layer.cel_key(frame).number() == self.key
        };
        let layers = 0..sprite.layers().len();
        let here = layers.clone().find(|layer| self.frame < sprite.frames().len() && is_it(*layer, self.frame));
        let here = here.map(|layer| (layer, self.frame));
        // It may have moved, or frames before it have.
        let anywhere = || {
            layers.flat_map(|layer| (0..sprite.frames().len()).map(move |frame| (layer, frame)))
                .filter(|(layer, frame)| is_it(*layer, *frame))
                .min_by_key(|(_, frame)| frame.abs_diff(self.frame))
        };
        here.or_else(anywhere).filter(|(layer, frame)| sprite.has_cel(*layer, *frame)).ok_or_else(|| gone("cel"))
    }

    pub(super) fn doc<R>(self, use_it: impl FnOnce(&mut Document, usize, usize) -> mlua::Result<R>) -> mlua::Result<R> {
        self.sprite.doc(|doc| {
            let (layer, frame) = self.find(doc)?;
            use_it(doc, layer, frame)
        })
    }

    pub(super) fn look<R>(self, use_it: impl FnOnce(&Sprite, usize, usize) -> mlua::Result<R>) -> mlua::Result<R> {
        self.doc(|doc, layer, frame| {
            doc.settle_writing();
            use_it(doc.sprite(), layer, frame)
        })
    }

    /// Changes the cel, as an undo step of its own.
    pub(super) fn change<R>(self, use_it: impl FnOnce(&mut Document, usize, usize) -> mlua::Result<R>) -> mlua::Result<R> {
        self.sprite.change(|doc| {
            let (layer, frame) = self.find(doc)?;
            use_it(doc, layer, frame)
        })
    }
}

/// Whether something in Lua is the same thing as this.
pub(super) fn is_same<T: PartialEq + 'static>(this: &T, other: &Value) -> bool {
    other.as_userdata().is_some_and(|data| data.borrow::<T>().is_ok_and(|other| *other == *this))
}

/// Something in Lua, or nil.
pub(super) fn or_nil(lua: &Lua, value: Option<impl IntoLua>) -> mlua::Result<Value> {
    value.map_or(Ok(Value::Nil), |value| value.into_lua(lua))
}
