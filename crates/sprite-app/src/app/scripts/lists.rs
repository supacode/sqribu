//! Lists of what a sprite has, such as its tags. They stay as they were when a
//! script asked for them, so that it can delete things while it goes through.

use mlua::{IntoLua, MetaMethod, UserData, UserDataFields, UserDataMethods, Value};

use super::geometry::whole;

pub(super) trait Listed: Clone + IntoLua + 'static {
    /// What the type of the list is called.
    const LIST: &'static str;
    /// Whether places that are not in the list are an error.
    const STRICT: bool = false;
}

pub(super) struct List<T>(pub(super) Vec<T>);

impl<T: Listed> UserData for List<T> {
    fn add_fields<F: UserDataFields<Self>>(fields: &mut F) {
        fields.add_meta_field("__name", T::LIST);
    }

    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        methods.add_meta_method(MetaMethod::Len, |_, this, ()| Ok(this.0.len()));
        methods.add_meta_method(MetaMethod::Index, |lua, this, place: Value| {
            let index = whole(&place).and_then(|place| usize::try_from(place).ok()?.checked_sub(1));
            match index.and_then(|index| this.0.get(index)) {
                Some(item) => item.clone().into_lua(lua),
                None if T::STRICT && index.is_some() => Err(mlua::Error::runtime("index out of bounds")),
                None => Ok(Value::Nil),
            }
        });
    }
}
