//! What scripts can note on any part of a sprite: a color, a text and properties.
//! Extensions have properties of their own on the same parts.

use mlua::{IntoLua, Lua, MetaMethod, MultiValue, Table, UserData, UserDataFields, UserDataMethods, Value};
use sprite_core::{Bounds, Decimal, Part, Properties, UserData as Notes, Value as Kept};

use super::{
    color::Color,
    geometry::{Point, Rectangle, Size, text},
    host,
    ids::Uuid,
    parts::{CelRef, LayerRef, SpriteRef, gone},
    slices::SliceRef,
    tags::TagRef,
    tilesets::{TileRef, TilesetRef},
};

/// How deep tables can be in one another in a property, and how many values it
/// can have in all.
const MOST_LEVELS: usize = 32;
const MOST_VALUES: usize = 1 << 20;

/// What the notes are on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Owner {
    Sprite(SpriteRef),
    Layer(LayerRef),
    Cel(CelRef),
    Tag(TagRef),
    Slice(SliceRef),
    Tileset(TilesetRef),
    Tile(TilesetRef, usize),
}

pub(super) trait Noted: Copy {
    fn owner(&self) -> Owner;
}

impl Noted for SpriteRef {
    fn owner(&self) -> Owner {
        Owner::Sprite(*self)
    }
}

impl Noted for LayerRef {
    fn owner(&self) -> Owner {
        Owner::Layer(*self)
    }
}

impl Noted for CelRef {
    fn owner(&self) -> Owner {
        Owner::Cel(*self)
    }
}

impl Noted for TagRef {
    fn owner(&self) -> Owner {
        Owner::Tag(*self)
    }
}

impl Noted for SliceRef {
    fn owner(&self) -> Owner {
        Owner::Slice(*self)
    }
}

impl Noted for TilesetRef {
    fn owner(&self) -> Owner {
        Owner::Tileset(*self)
    }
}

impl Noted for TileRef {
    fn owner(&self) -> Owner {
        Owner::Tile(self.tileset, self.index)
    }
}

impl Owner {
    /// The sprite, the part of it, and what to call that.
    fn place(self) -> (SpriteRef, Part, &'static str) {
        match self {
            Self::Sprite(sprite) => (sprite, Part::Sprite, "sprite"),
            Self::Layer(layer) => (layer.sprite, Part::Layer(layer.key), "layer"),
            Self::Cel(cel) => (cel.sprite, Part::Cel(cel.key), "cel"),
            Self::Tag(tag) => (tag.sprite, Part::Tag(tag.key), "tag"),
            Self::Slice(slice) => (slice.sprite, Part::Slice(slice.key), "slice"),
            Self::Tileset(tileset) => (tileset.sprite, Part::Tileset(tileset.key), "tileset"),
            Self::Tile(tileset, index) => (tileset.sprite, Part::Tile(tileset.key, index), "tile"),
        }
    }

    fn read<R>(self, read: impl FnOnce(&Notes) -> R) -> mlua::Result<R> {
        let (sprite, part, kind) = self.place();
        sprite.doc(|doc| doc.sprite().notes(part).map(|notes| read(&notes)).ok_or_else(|| gone(kind)))
    }

    /// Changes the color or the text, as an undo step.
    fn change(self, change: impl FnOnce(&mut Notes)) -> mlua::Result<()> {
        let mut notes = self.read(Notes::clone)?;
        change(&mut notes);
        let (sprite, part, _) = self.place();
        sprite.change(|doc| {
            doc.set_notes(part, notes);
            Ok(())
        })
    }

    /// Changes properties. That is only an undo step within a transaction, so that
    /// scripts can keep something of their own without getting in the way.
    fn change_properties(self, extension: &str, change: impl FnOnce(&mut Properties)) -> mlua::Result<()> {
        let mut notes = self.read(Notes::clone)?;
        if extension.is_empty() {
            change(&mut notes.properties);
        } else {
            let mut properties = notes.extensions.get(extension).to_vec();
            change(&mut properties);
            notes.extensions = notes.extensions.with(extension, properties);
        }
        let (sprite, part, _) = self.place();
        let in_transaction = host::with(|app| Ok(app.scripts.is_in_transaction(sprite.0)))?;
        sprite.change(|doc| {
            match in_transaction {
                true => doc.set_notes(part, notes),
                false => doc.set_properties_quietly(part, notes),
            }
            Ok(())
        })
    }
}

/// The color that a script has given to something. Those that can't be seen are
/// none.
pub(super) fn given_color(value: Value, lua: &Lua) -> mlua::Result<Option<sprite_core::Color>> {
    let color = Color::of(&MultiValue::from_vec(vec![value]), lua)?.rgba()?;
    Ok(Some(color).filter(|color| color[3] != 0))
}

pub(super) fn fields<T: Noted + 'static, F: UserDataFields<T>>(fields: &mut F) {
    fields.add_field_method_get("data", |_, this| this.owner().read(|notes| notes.text.clone()));
    fields.add_field_method_set("data", |_, this, value: Value| {
        let text = text(&value).unwrap_or_default();
        this.owner().change(|notes| notes.text = text)
    });
    fields.add_field_method_get("color", |_, this| {
        this.owner().read(|notes| notes.color.map_or(Color::default(), Color::Rgb))
    });
    fields.add_field_method_set("color", |lua, this, value: Value| {
        let color = given_color(value, lua)?;
        this.owner().change(|notes| notes.color = color)
    });
    fields.add_field_method_get("properties", |_, this| {
        this.owner().read(|_| ())?;
        Ok(OwnProperties { owner: this.owner(), extension: String::new() })
    });
    fields.add_field_method_set("properties", |_, this, value: Value| {
        let new = all_given(&value)?;
        let new = new.ok_or_else(|| mlua::Error::runtime("table or properties expected to set the 'properties' field"))?;
        this.owner().change_properties("", |properties| *properties = new)
    });
}

/// There are none yet that all parts have.
pub(super) fn methods<T: Noted + 'static, M: UserDataMethods<T>>(_: &mut M) {}

/// The properties of something, those of the user or of an extension.
struct OwnProperties {
    owner: Owner,
    extension: String,
}

impl OwnProperties {
    fn read<R>(&self, read: impl FnOnce(&[(String, Kept)]) -> R) -> mlua::Result<R> {
        self.owner.read(|notes| match self.extension.as_str() {
            "" => read(&notes.properties),
            extension => read(notes.extensions.get(extension)),
        })
    }
}

/// Whole sets of properties, out of a table or of what else has some.
fn all_given(value: &Value) -> mlua::Result<Option<Properties>> {
    match value {
        Value::Table(table) => map_of(table, 0, &mut 0).map(Some),
        Value::UserData(data) if data.is::<OwnProperties>() => data.borrow::<OwnProperties>()?.read(|map| Some(map.to_vec())),
        _ => Ok(None),
    }
}

fn field_name(value: &Value) -> mlua::Result<String> {
    text(value).ok_or_else(|| mlua::Error::runtime("field in 'properties.field' must be a string"))
}

impl UserData for OwnProperties {
    fn add_fields<F: UserDataFields<Self>>(fields: &mut F) {
        fields.add_meta_field("__name", "Properties");
    }

    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        methods.add_meta_method(MetaMethod::Len, |_, this, ()| this.read(<[_]>::len));
        methods.add_meta_method(MetaMethod::Index, |lua, this, name: Value| {
            let name = field_name(&name)?;
            let found = this.read(|map| map.iter().find(|(other, _)| *other == name).map(|(_, value)| value.clone()))?;
            found.map_or(Ok(Value::Nil), |value| into_lua(value, lua))
        });
        methods.add_meta_method(MetaMethod::NewIndex, |_, this, (name, value): (Value, Value)| {
            let name = field_name(&name)?;
            let value = kept(&value, 0, &mut 0)?;
            this.owner.change_properties(&this.extension, |map| {
                let old = map.iter().position(|(other, _)| *other == name);
                match (old, value) {
                    (Some(place), Some(value)) => map[place].1 = value,
                    (Some(place), None) => drop(map.remove(place)),
                    (None, Some(value)) => map.push((name, value)),
                    (None, None) => {}
                }
            })
        });
        methods.add_meta_method(MetaMethod::Call, |_, this, (extension, all): (Value, Value)| {
            let extension = text(&extension)
                .ok_or_else(|| mlua::Error::runtime("extensionID in 'properties(\"extensionID\")' must be a string"))?;
            if let Some(new) = all_given(&all)? {
                this.owner.change_properties(&extension, |properties| *properties = new)?;
            }
            Ok(Self { owner: this.owner, extension })
        });
        methods.add_meta_method(MetaMethod::Pairs, |lua, this, ()| {
            let mut all = this.read(<[_]>::to_vec)?;
            all.sort_by(|one, other| one.0.cmp(&other.0));
            let mut all = all.into_iter();
            let next = lua.create_function_mut(move |lua, _: MultiValue| match all.next() {
                Some((name, value)) => Ok((Some(name), into_lua(value, lua)?)),
                None => Ok((None, Value::Nil)),
            })?;
            Ok((next, Value::Nil, Value::Nil))
        });
    }
}

/// What a value of a script is as a property, or nothing if it can't be one.
fn kept(value: &Value, level: usize, count: &mut usize) -> mlua::Result<Option<Kept>> {
    *count += 1;
    if *count > MOST_VALUES || level > MOST_LEVELS {
        return Err(mlua::Error::runtime("There is too much in this table for a property."));
    }
    Ok(Some(match value {
        Value::Boolean(on) => Kept::Bool(*on),
        Value::Integer(number) => Kept::Whole((*number).into()),
        Value::Number(number) => Kept::Decimal(Decimal::new(*number)),
        Value::String(text) => Kept::Text(text.to_string_lossy()),
        Value::Table(table) => match list_of(table, level, count)? {
            Some(list) => Kept::List(list),
            None => Kept::Map(map_of(table, level, count)?),
        },
        Value::UserData(data) => {
            if let Ok(Rectangle(Bounds { x, y, width, height })) = data.borrow::<Rectangle>().map(|value| *value) {
                Kept::Rect([x, y, width, height])
            } else if let Ok(Point { x, y }) = data.borrow::<Point>().map(|value| *value) {
                Kept::Point([x, y])
            } else if let Ok(Size { width, height }) = data.borrow::<Size>().map(|value| *value) {
                Kept::Size([width, height])
            } else if let Ok(Uuid(id)) = data.borrow::<Uuid>().map(|value| *value) {
                Kept::Uuid(id)
            } else {
                return Ok(None);
            }
        }
        _ => return Ok(None),
    }))
}

/// The values of a table with nothing but numbers from 1 on.
fn list_of(table: &Table, level: usize, count: &mut usize) -> mlua::Result<Option<Vec<Kept>>> {
    let length = table.raw_len();
    let mut found = 0;
    for pair in table.pairs::<Value, Value>() {
        match pair?.0 {
            Value::Integer(place) if (1..=length as i64).contains(&place) => found += 1,
            _ => return Ok(None),
        }
    }
    if found != length {
        return Ok(None);
    }
    let mut list = Vec::new();
    for place in 1..=length {
        list.extend(kept(&table.raw_get(place)?, level + 1, count)?);
    }
    Ok(Some(list))
}

/// By name, as tables have no order that stays the same.
fn map_of(table: &Table, level: usize, count: &mut usize) -> mlua::Result<Properties> {
    let mut map = Properties::new();
    for pair in table.pairs::<Value, Value>() {
        let (name, value) = pair?;
        if let (Some(name), Some(value)) = (text(&name), kept(&value, level + 1, count)?) {
            map.push((name, value));
        }
    }
    map.sort_by(|one, other| one.0.cmp(&other.0));
    // Such as 1 and "1".
    map.dedup_by(|one, other| one.0 == other.0);
    Ok(map)
}

fn into_lua(value: Kept, lua: &Lua) -> mlua::Result<Value> {
    match value {
        Kept::Bool(on) => Ok(Value::Boolean(on)),
        // The largest ones turn negative, as they do in Lua.
        Kept::Whole(number) => Ok(Value::Integer(number as i64)),
        Kept::Decimal(number) => Ok(Value::Number(number.get())),
        Kept::Text(text) => text.into_lua(lua),
        Kept::Point([x, y]) => Point { x, y }.into_lua(lua),
        Kept::Size([width, height]) => Size { width, height }.into_lua(lua),
        Kept::Rect([x, y, width, height]) => Rectangle(Bounds { x, y, width, height }).into_lua(lua),
        Kept::Uuid(id) => Uuid(id).into_lua(lua),
        Kept::List(values) => {
            let table = lua.create_table()?;
            for value in values {
                table.raw_push(into_lua(value, lua)?)?;
            }
            Ok(Value::Table(table))
        }
        Kept::Map(map) => {
            let table = lua.create_table()?;
            for (name, value) in map {
                table.raw_set(name, into_lua(value, lua)?)?;
            }
            Ok(Value::Table(table))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{run, with_frames};

    #[test]
    fn every_part_takes_notes() {
        let mut app = with_frames(1);
        app.project.doc.stamp(0, 0, 1, [9, 9, 9, 255]);
        app.project.doc.commit();
        let text = run(&mut app, "local s = app.sprite
            local set = s:newTileset(Grid(), 2)
            for _, part in ipairs{ s, app.layer, app.range.cels[1], s:newTag(1, 1), s:newSlice(0, 0, 1, 1), set, set:tile(1) } do
              part.data = 'text' part.color = Color(1, 2, 3)
              part.properties.a = 1 part.properties('me/mine').b = Point(1, 2)
              print(part.data, part.color == Color(1, 2, 3), #part.properties, part.properties.a, part.properties('me/mine').b, part.properties.b)
              part.data = nil app.undo() app.undo() app.undo()
              print(part.data == '', part.color == Color(1, 2, 3), part.properties.a)
            end");
        assert_eq!(text, ["text\ttrue\t1\t1\tPoint{ x=1, y=2 }\tnil\ntrue\tfalse\t1"; 7].join("\n"));
    }

    #[test]
    fn properties_keep_what_they_are_given() {
        let mut app = with_frames(1);
        let text = run(&mut app, "local p = app.sprite.properties
            p.whole = 3 p.decimal = 2.5 p.on = true p.text = 'x' p.list = { 1, 'b', { 3 } } p.map = { x=1, [7]=2 }
            p.rect = Rectangle(1, 2, 3, 4) p.size = Size(5, 6) p.id = Uuid('01020304-0506-0708-090a-0b0c0d0e0f10')
            print(math.type(p.whole), p.decimal, p.on, p.text, #p.list, p.list[3][1], p.map.x, p.map['7'], p.rect, p.size, p.id)
            local names = {} for name, value in pairs(p) do names[#names + 1] = name end print(table.concat(names, ' '))
            p.whole = nil p.f = print print(#p, p.whole, p.f)
            app.sprite.properties = { b=2 } print(#p, p.b) p('e', { c=3 }) print(#p, #p('e'), p('e').c)
            app.sprite.properties = p('e') print(p.c, p.b) app.sprite.properties = app.sprite.properties print(#p)
            print(pcall(function() app.sprite.properties = 3 end)) print(pcall(function() return p[{}] end)) print(pcall(p))
            local loop = {} loop.x = loop print(pcall(function() p.loop = loop end))");
        assert_eq!(
            text,
            "integer\t2.5\ttrue\tx\t3\t3\t1\t2\tRectangle{ x=1, y=2, width=3, height=4 }\tSize{ width=5, height=6 }\t01020304-0506-0708-090a-0b0c0d0e0f10\n\
             decimal id list map on rect size text whole\n8\tnil\tnil\n1\t2\n1\t1\t3\n3\tnil\n1\n\
             false\ttest:9: table or properties expected to set the 'properties' field\n\
             false\ttest:9: field in 'properties.field' must be a string\n\
             false\ttest:9: extensionID in 'properties(\"extensionID\")' must be a string\n\
             false\ttest:10: There is too much in this table for a property."
        );
    }

    #[test]
    fn properties_are_only_steps_in_transactions() {
        let mut app = with_frames(1);
        let steps = app.project.doc.current_step();
        assert_eq!(run(&mut app, "p = app.sprite.properties p.a = 1 p.b = 2 print(#p)"), "2");
        assert_eq!(app.project.doc.current_step(), steps);
        let text = run(&mut app, "app.transaction(function() p.c = 3 p.a = nil end) print(#p) app.undo() print(#p, p.a, p.c) app.redo() print(#p)
            pcall(app.transaction, function() p.d = 1 error('x') end) print(#p, p.d) p.e = 1");
        assert_eq!(text, "2\n2\t1\tnil\n2\n2\tnil");
        assert_eq!(app.project.doc.current_step(), steps + 1);
    }
}
