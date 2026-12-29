//! Slices for scripts. They have one position here, the one on the first frame.

use mlua::{FromLua, MetaMethod, MultiValue, UserData, UserDataFields, UserDataMethods, Value};
use sprite_core::{Bounds, Document, Slice, SliceKey};

use super::{
    geometry::{Point, Rectangle, text},
    values::{List, Listed},
    parts::{SpriteRef, gone, is_same, or_nil},
};

/// A slice, by its key.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct SliceRef {
    pub(super) sprite: SpriteRef,
    pub(super) key: u64,
}

impl Listed for SliceRef {
    const LIST: &'static str = "Slices";
}

impl SliceRef {
    pub(super) fn new(sprite: SpriteRef, slice: &Slice) -> Self {
        Self { sprite, key: slice.key.number() }
    }

    pub(super) fn find(self, doc: &Document) -> mlua::Result<usize> {
        doc.sprite().slices().iter().position(|slice| slice.key.number() == self.key).ok_or_else(|| gone("slice"))
    }

    fn read<R>(self, read: impl FnOnce(&Slice) -> R) -> mlua::Result<R> {
        self.sprite.doc(|doc| Ok(read(&doc.sprite().slices()[self.find(doc)?])))
    }

    fn change(self, change: impl FnOnce(&mut Slice)) -> mlua::Result<()> {
        self.sprite.change(|doc| {
            let index = self.find(doc)?;
            let mut slice = doc.sprite().slices()[index].clone();
            change(&mut slice);
            doc.set_slice(index, slice);
            Ok(())
        })
    }

    fn first_key(self) -> mlua::Result<SliceKey> {
        self.read(|slice| slice.keys()[0])
    }
}

impl UserData for SliceRef {
    fn add_fields<F: UserDataFields<Self>>(fields: &mut F) {
        fields.add_meta_field("__name", "Slice");
        super::notes::fields(fields);
        fields.add_field_method_get("sprite", |_, this| Ok(this.sprite));
        fields.add_field_method_get("name", |_, this| this.read(|slice| slice.name.clone()));
        fields.add_field_method_set("name", |_, this, name: String| this.change(|slice| slice.name = name));
        // Nil until it was put anywhere.
        fields.add_field_method_get("bounds", |lua, this| {
            let bounds = Some(this.first_key()?.bounds).filter(|bounds| *bounds != Bounds::default());
            or_nil(lua, bounds.map(Rectangle))
        });
        fields.add_field_method_set("bounds", |lua, this, value: Value| {
            let Rectangle(bounds) = Rectangle::of(&MultiValue::from_vec(vec![value]), lua)?;
            this.change(|slice| slice.change_first_key(|key| key.bounds = bounds))
        });
        fields.add_field_method_get("center", |lua, this| or_nil(lua, this.first_key()?.center.map(Rectangle)));
        fields.add_field_method_set("center", |lua, this, value: Value| {
            let Rectangle(center) = Rectangle::of(&MultiValue::from_vec(vec![value]), lua)?;
            this.change(|slice| slice.change_first_key(|key| key.center = Some(center).filter(|center| !center.is_empty())))
        });
        fields.add_field_method_get("pivot", |lua, this| {
            or_nil(lua, this.first_key()?.pivot.map(|(x, y)| Point { x, y }))
        });
        fields.add_field_method_set("pivot", |lua, this, value: Value| {
            let pivot = match value {
                Value::Nil => None,
                value => Some(Point::from_lua(value, lua)?),
            };
            this.change(|slice| slice.change_first_key(|key| key.pivot = pivot.map(|pivot| (pivot.x, pivot.y))))
        });
    }

    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        super::lenient(methods);
        super::notes::methods(methods);
        methods.add_meta_method(MetaMethod::Eq, |_, this, other: Value| Ok(is_same(this, &other)));
    }
}

pub(super) fn sprite_fields<F: UserDataFields<SpriteRef>>(fields: &mut F) {
    // The newest one comes first.
    fields.add_field_method_get("slices", |_, this| {
        this.doc(|doc| Ok(List(doc.sprite().slices().iter().rev().map(|slice| SliceRef::new(*this, slice)).collect())))
    });
}

pub(super) fn sprite_methods<M: UserDataMethods<SpriteRef>>(methods: &mut M) {
    methods.add_method("newSlice", |lua, this, bounds: MultiValue| {
        let Rectangle(bounds) = Rectangle::of(&bounds, lua)?;
        this.change(|doc| {
            let index = doc.put_slice(Slice::new("Slice".into(), [0, 0, 255, 255], bounds));
            Ok(SliceRef::new(*this, &doc.sprite().slices()[index]))
        })
    });
    methods.add_method("deleteSlice", |_, this, which: Value| {
        let slice = which.as_userdata().and_then(|data| data.borrow::<SliceRef>().ok().map(|slice| *slice));
        if slice.is_some_and(|slice| slice.sprite != *this) {
            return Err(mlua::Error::runtime("the slice doesn't belong to the sprite"));
        }
        this.change(|doc| {
            let index = match (slice, text(&which)) {
                (Some(slice), _) => slice.find(doc)?,
                (None, name) => {
                    let found = doc.sprite().slices().iter().rposition(|slice| Some(&slice.name) == name.as_ref());
                    found.ok_or_else(|| mlua::Error::runtime("slice not found"))?
                }
            };
            doc.remove_slice(index);
            Ok(())
        })?;
        // Others may be at the places of the selected ones now.
        this.with(|project| {
            project.slice = None;
            project.more_slices = Default::default();
            Ok(())
        })
    });
}

#[cfg(test)]
mod tests {
    use super::super::tests::{run, with_frames};

    #[test]
    fn slices_are_added_changed_and_deleted() {
        let mut app = with_frames(2);
        let text = run(&mut app, "local s = app.sprite
            local a, b = s:newSlice(), s:newSlice{ x=1, y=2, width=8, height=9 }
            print(#s.slices, s.slices[1] == b, s.slices[2] == a, a.bounds, b.bounds, a.name, a.sprite == s)
            print(b.center, b.pivot)
            b.center = Rectangle(1, 2, 3, 4) b.pivot = Point(5, 6) print(b.center, b.pivot)
            b.center = nil b.pivot = nil print(b.center, b.pivot)
            a.bounds = Rectangle(1 << 40, 0, 1 << 40, 5) print(a.bounds.x + a.bounds.width > 0)
            s:deleteSlice(b) print(#s.slices, pcall(function() b.name = 'x' end))
            app.undo() b.name = 'x' s:deleteSlice('x') print(#s.slices, pcall(s.deleteSlice, s, 'x'))");
        assert_eq!(
            text,
            "2\ttrue\ttrue\tnil\tRectangle{ x=1, y=2, width=8, height=9 }\tSlice\ttrue\nnil\tnil\n\
             Rectangle{ x=1, y=2, width=3, height=4 }\tPoint{ x=5, y=6 }\nnil\tnil\ntrue\n\
             1\tfalse\ttest:8: This slice is gone.\n1\tfalse\ttest:9: slice not found"
        );
    }
}
