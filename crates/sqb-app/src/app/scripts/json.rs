//! `json` for scripts: turns texts into things that scripts can look through and
//! change, and those or tables into texts.

mod text;

use std::{cell::RefCell, collections::BTreeMap, rc::Rc};

use mlua::{IntoLua, Lua, MetaMethod, MultiValue, Table, UserData, UserDataFields, UserDataMethods, Value};

use super::{parts::error, values::integer};

/// How many can be inside of each other.
const DEEPEST: usize = 200;
/// How long a list can get by setting an item far behind its end.
const LONGEST: usize = 1 << 20;

#[derive(Clone, Debug, Default, PartialEq)]
enum Json {
    #[default]
    Null,
    Yes(bool),
    Number(f64),
    Text(Vec<u8>),
    Many(Many),
}

/// A list or an object. What a script gets out of one is still a part of it.
#[derive(Clone, Debug)]
struct Many {
    items: Rc<RefCell<Items>>,
    /// How many it is inside of, so that nothing gets too deep to go through.
    depth: usize,
}

#[derive(Debug, PartialEq)]
enum Items {
    List(Vec<Json>),
    Object(BTreeMap<Vec<u8>, Json>),
}

impl PartialEq for Many {
    fn eq(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.items, &other.items) || *self.items.borrow() == *other.items.borrow()
    }
}

fn too_deep() -> mlua::Error {
    error(format!("JSON can only be {DEEPEST} levels deep."))
}

impl Many {
    fn new(items: Items, depth: usize) -> Self {
        Self { items: Rc::new(RefCell::new(items)), depth }
    }
}

impl Json {
    /// From a value of Lua. All of it is copied. What JSON has no word for is null.
    fn of(value: &Value, depth: usize) -> mlua::Result<Self> {
        if depth > DEEPEST {
            return Err(too_deep());
        }
        Ok(match value {
            Value::Boolean(yes) => Self::Yes(*yes),
            Value::Integer(number) => Self::Number(*number as f64),
            Value::Number(number) => Self::Number(*number),
            Value::String(text) => Self::Text(text.as_bytes().to_vec()),
            Value::Table(table) => Self::Many(Many::new(items_of(table, depth)?, depth)),
            Value::UserData(data) => match data.borrow::<Many>() {
                Ok(many) => Self::Many(many.copy(depth)?),
                Err(_) => Self::Null,
            },
            _ => Self::Null,
        })
    }

    fn copy(&self, depth: usize) -> mlua::Result<Self> {
        match self {
            Self::Many(many) => many.copy(depth).map(Self::Many),
            other => Ok(other.clone()),
        }
    }
}

impl Many {
    fn copy(&self, depth: usize) -> mlua::Result<Self> {
        if depth > DEEPEST {
            return Err(too_deep());
        }
        let items = match &*self.items.borrow() {
            Items::List(list) => Items::List(list.iter().map(|item| item.copy(depth + 1)).collect::<mlua::Result<_>>()?),
            Items::Object(object) => {
                let copies = object.iter().map(|(key, item)| Ok((key.clone(), item.copy(depth + 1)?)));
                Items::Object(copies.collect::<mlua::Result<_>>()?)
            }
        };
        Ok(Self::new(items, depth))
    }
}

/// A table is a list if its keys count up from 1, as they come.
fn items_of(table: &Table, depth: usize) -> mlua::Result<Items> {
    let pairs = table.pairs::<Value, Value>().collect::<mlua::Result<Vec<_>>>()?;
    let is_list = pairs.iter().enumerate().all(|(place, (key, _))| key.as_integer() == Some(place as i64 + 1));
    if is_list {
        return Ok(Items::List(pairs.iter().map(|(_, value)| Json::of(value, depth + 1)).collect::<mlua::Result<_>>()?));
    }
    let mut object = BTreeMap::new();
    for (key, value) in &pairs {
        if let Some(key) = key_of(key)? {
            object.insert(key, Json::of(value, depth + 1)?);
        }
    }
    Ok(Items::Object(object))
}

fn key_of(key: &Value) -> mlua::Result<Option<Vec<u8>>> {
    Ok(match key {
        Value::String(text) => Some(text.as_bytes().to_vec()),
        Value::Integer(_) | Value::Number(_) => Some(key.to_string()?.into_bytes()),
        _ => None,
    })
}

impl IntoLua for Json {
    fn into_lua(self, lua: &Lua) -> mlua::Result<Value> {
        match self {
            Self::Null => Ok(Value::Nil),
            Self::Yes(yes) => Ok(Value::Boolean(yes)),
            Self::Number(number) => Ok(Value::Number(number)),
            Self::Text(text) => lua.create_string(text).map(Value::String),
            Self::Many(many) => lua.create_userdata(many).map(Value::UserData),
        }
    }
}

impl UserData for Many {
    fn add_fields<F: UserDataFields<Self>>(fields: &mut F) {
        fields.add_meta_field("__name", "JsonObj");
    }

    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        methods.add_meta_method(MetaMethod::Eq, |_, this, other: Value| {
            Ok(other.as_userdata().is_some_and(|other| other.borrow::<Self>().is_ok_and(|other| *other == *this)))
        });
        methods.add_meta_method(MetaMethod::Len, |_, this, ()| {
            Ok(match &*this.items.borrow() {
                Items::List(list) => list.len(),
                Items::Object(object) => object.len(),
            })
        });
        methods.add_meta_method(MetaMethod::Index, |_, this, key: Value| {
            Ok(match &*this.items.borrow() {
                Items::List(list) => usize::try_from(integer(&key)).ok().and_then(|place| list.get(place.checked_sub(1)?)).cloned(),
                Items::Object(object) => key_of(&key)?.and_then(|key| object.get(&key)).cloned(),
            })
        });
        methods.add_meta_method(MetaMethod::NewIndex, |_, this, (key, value): (Value, Value)| {
            let value = Json::of(&value, this.depth + 1)?;
            let mut items = this.items.borrow_mut();
            // Nobody can tell what an empty table is meant to be.
            if key.is_string() && matches!(&*items, Items::List(list) if list.is_empty()) {
                *items = Items::Object(BTreeMap::new());
            }
            match &mut *items {
                Items::List(list) => {
                    let Some(place) = usize::try_from(integer(&key)).ok().and_then(|place| place.checked_sub(1)) else {
                        return Ok(());
                    };
                    if place >= list.len() {
                        if place >= LONGEST.max(list.len() + 1) {
                            return Err(error(format!("The list is too short for an item {}.", place + 1)));
                        }
                        list.resize(place + 1, Json::Null);
                    }
                    list[place] = value;
                }
                Items::Object(object) => {
                    if let Some(key) = key_of(&key)? {
                        object.insert(key, value);
                    }
                }
            }
            Ok(())
        });
        // It goes on after the last key, so that things can change in between.
        methods.add_meta_function(MetaMethod::Pairs, |lua, this: Value| {
            let next = lua.create_function(|lua, (this, last): (mlua::UserDataRef<Self>, Value)| {
                let found = match &*this.items.borrow() {
                    Items::List(list) => {
                        let place = usize::try_from(integer(&last)).unwrap_or(0);
                        list.get(place).map(|item| (Value::Integer(place as i64 + 1), item.clone()))
                    }
                    Items::Object(object) => {
                        use std::ops::Bound::{Excluded, Unbounded};
                        let from = key_of(&last)?.map_or(Unbounded, Excluded);
                        let mut rest = object.range::<Vec<u8>, _>((from, Unbounded));
                        rest.next().map(|(key, item)| Ok::<_, mlua::Error>((Value::String(lua.create_string(key)?), item.clone()))).transpose()?
                    }
                };
                match found {
                    Some((key, item)) => Ok(MultiValue::from_vec(vec![key, item.into_lua(lua)?])),
                    None => Ok(MultiValue::new()),
                }
            })?;
            Ok((next, this))
        });
        methods.add_meta_method(MetaMethod::ToString, |lua, this, ()| lua.create_string(text::written(&Json::Many(this.clone()))));
    }
}

pub(super) fn install(lua: &Lua) -> mlua::Result<()> {
    let json = lua.create_table()?;
    json.set("decode", lua.create_function(|_, text: Option<mlua::LuaString>| {
        text.map(|text| text::read(&text.as_bytes()).map_err(error)).transpose()
    })?)?;
    json.set("encode", lua.create_function(|lua, value: Value| {
        if value.is_nil() {
            return Ok(None);
        }
        lua.create_string(text::written(&Json::of(&value, 0)?)).map(Some)
    })?)?;
    lua.globals().set("json", json)
}

#[cfg(test)]
mod tests {
    use super::super::tests::ran;

    #[test]
    fn json_can_be_looked_through_and_changed() {
        let (_, text) = ran(
            r#"local o = json.decode([[{ "b": [1, 2.5, "x", null, {"c": true}], "a": "\u00e4\ud83d\ude00\n", "n": -1e2 }]])
             print(#o, o.a, o.n == -100, o.missing, #o.b, o.b[2], o.b[4], o.b[5].c, o.b[9], o.b.x, o.b[0])
             local keys = {} for key, value in pairs(o) do keys[#keys + 1] = key .. type(value) end print(table.concat(keys, ' '))
             local n = 0 for i, value in ipairs(o.b) do n = n + i end for i in pairs(o.b) do n = n + 100 end print(n)
             local copy = json.decode(json.encode(o)) print(copy == o, copy.b == o.b, copy.b == o, o == 1)
             o.b[5].c = nil o.b[7] = { 1, { x=o.b } } o.n = Point(1, 2) o[3] = 'three'
             print(o) print(copy == o, tostring(copy.b))
             for key in pairs(copy) do copy[key .. 'z'] = nil if #copy > 9 then break end end print(#copy)
             print(json.encode({}), json.encode({ 1, nil, 3 }) ~= nil, json.encode({ [2]=1 }), json.encode({ 0.1, 1e20, 0 / 0, 1 / 0, '"\\\1/' }))
             print(json.encode('x'), json.encode(5), json.decode('5'), json.encode(nil), json.decode(nil))"#,
        );
        assert_eq!(
            text,
            "3\tä😀\n\ttrue\tnil\t5\t2.5\tnil\ttrue\tnil\tnil\tnil\nastring btable nnumber\n".replace("btable", "buserdata")
                + "506\ntrue\ttrue\tfalse\tfalse\n"
                + r#"{"3": "three", "a": "ä😀\n", "b": [1, 2.5, "x", null, {"c": null}, null, [1, {"x": [1, 2.5, "x", null, {"c": null}]}]], "n": null}"#
                + "\nfalse\t[1, 2.5, \"x\", null, {\"c\": true}]\n10\n"
                + "[]\ttrue\t{\"2\": 1}\t[0.1, 100000000000000000000, null, null, \"\\\"\\\\\\u0001/\"]\n\"x\"\t5\t5.0\tnil\tnil"
        );
    }

    #[test]
    fn odd_json_does_no_harm() {
        let (_, text) = ran(
            "local t = {} t.t = t print(pcall(json.encode, t))
             local o = json.decode('{}') local at = o print(pcall(function() while true do at.a = {} at = at.a end end))
             print(#tostring(o)) print(pcall(function() o.a.a = o end))
             print(pcall(json.decode, ('['):rep(1e6))) print(pcall(function() json.decode('[]')[1 << 40] = 1 end))
             json.decode('[1]')[-5] = 2 json.decode('[1]')[0 / 0] = 2 print(getmetatable(o))",
        );
        let deep = "JSON can only be 200 levels deep.";
        assert_eq!(
            text,
            format!("false\ttest:1: {deep}\nfalse\ttest:2: {deep}\n1402\nfalse\ttest:3: {deep}\nfalse\ttest:4: {deep}\n\
                false\ttest:4: The list is too short for an item 1099511627776.\nfalse")
        );
    }
}
