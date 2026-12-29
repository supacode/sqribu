//! Tilesets, their tiles, and grids for scripts.

use mlua::{FromLua, Lua, MetaMethod, UserData, UserDataFields, UserDataMethods, Value};
use sprite_core::{Bounds, Document, MAX_TILES, Tileset, TilesetProperties};

use super::{
    cels::pixels_for,
    geometry::{Point, Rectangle, Size, whole},
    images::ImageRef,
    parts::{SpriteRef, gone, is_same, or_nil},
    values::{List, Listed, thing},
};

/// A tileset, by its key.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct TilesetRef {
    pub(super) sprite: SpriteRef,
    pub(super) key: u64,
}

/// A tile of a tileset, by its place in there.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct TileRef {
    pub(super) tileset: TilesetRef,
    pub(super) index: usize,
}

/// Where the cells of a tileset start, and how large they are.
#[derive(Clone, Copy)]
struct Grid(Bounds);

impl Listed for TilesetRef {
    const LIST: &'static str = "Tilesets";
}

fn error(text: &str) -> mlua::Error {
    mlua::Error::runtime(text)
}

impl TilesetRef {
    pub(super) fn new(sprite: SpriteRef, tileset: &Tileset) -> Self {
        Self { sprite, key: tileset.key.number() }
    }

    pub(super) fn find(self, doc: &Document) -> mlua::Result<usize> {
        doc.sprite().tilesets().iter().position(|set| set.key.number() == self.key).ok_or_else(|| gone("tileset"))
    }

    pub(super) fn doc<R>(self, use_it: impl FnOnce(&mut Document, usize) -> mlua::Result<R>) -> mlua::Result<R> {
        self.sprite.doc(|doc| {
            let index = self.find(doc)?;
            use_it(doc, index)
        })
    }

    fn read<R>(self, read: impl FnOnce(&Tileset) -> R) -> mlua::Result<R> {
        self.doc(|doc, index| Ok(read(&doc.sprite().tilesets()[index])))
    }

    fn change(self, change: impl FnOnce(&mut TilesetProperties)) -> mlua::Result<()> {
        self.sprite.change(|doc| {
            let index = self.find(doc)?;
            let mut properties = doc.sprite().tilesets()[index].properties();
            change(&mut properties);
            doc.set_tileset_properties(index, properties);
            Ok(())
        })
    }

    /// The place of a tile that is there.
    fn place(self, value: &Value) -> mlua::Result<Option<usize>> {
        let count = self.read(|set| set.tiles().len())?;
        Ok(whole(value).and_then(|index| usize::try_from(index).ok()).filter(|index| *index < count))
    }
}

/// The tileset that something in Lua is, if it is one.
fn as_tileset(value: &Value) -> Option<TilesetRef> {
    value.as_userdata()?.borrow::<TilesetRef>().ok().map(|tileset| *tileset)
}

impl UserData for TilesetRef {
    fn add_fields<F: UserDataFields<Self>>(fields: &mut F) {
        fields.add_meta_field("__name", "Tileset");
        super::notes::fields(fields);
        fields.add_field_method_get("sprite", |_, this| Ok(this.sprite));
        fields.add_field_method_get("name", |_, this| this.read(|set| set.name.clone()));
        fields.add_field_method_set("name", |_, this, name: String| this.change(|set| set.name = name));
        fields.add_field_method_get("grid", |_, this| {
            this.read(|set| Grid(Bounds { x: 0, y: 0, width: set.tile_width() as i32, height: set.tile_height() as i32 }))
        });
        fields.add_field_method_get("baseIndex", |_, this| this.read(|set| set.properties().first_number));
        fields.add_field_method_set("baseIndex", |_, this, value: Value| {
            let number = whole(&value).unwrap_or(0).clamp(i16::MIN.into(), i16::MAX.into()) as i16;
            this.change(|set| set.first_number = number)
        });
    }

    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        super::lenient(methods);
        super::notes::methods(methods);
        methods.add_meta_method(MetaMethod::Len, |_, this, ()| this.read(|set| set.tiles().len()));
        methods.add_meta_method(MetaMethod::Eq, |_, this, other: Value| Ok(is_same(this, &other)));
        methods.add_method("tile", |lua, this, index: Value| {
            or_nil(lua, this.place(&index)?.map(|index| TileRef { tileset: *this, index }))
        });
        methods.add_method("getTile", |lua, this, index: Value| {
            let index = this.place(&index)?;
            or_nil(lua, index.map(|index| ImageRef::of_tile(TileRef { tileset: *this, index })))
        });
    }
}

impl UserData for TileRef {
    fn add_fields<F: UserDataFields<Self>>(fields: &mut F) {
        fields.add_meta_field("__name", "Tile");
        super::notes::fields(fields);
        fields.add_field_method_get("index", |_, this| Ok(this.index));
        fields.add_field_method_get("image", |lua, this| {
            let exists = this.tileset.read(|set| this.index < set.tiles().len())?;
            or_nil(lua, exists.then(|| ImageRef::of_tile(*this)))
        });
        fields.add_field_method_set("image", |_, this, image: Value| {
            let image = thing::<ImageRef>(&image).ok_or_else(|| error("An image is needed here."))?;
            let (picture, palette) = (image.read()?, image.palette()?);
            this.tileset.sprite.change(|doc| {
                let tileset = this.tileset.find(doc)?;
                let image = pixels_for(doc.sprite(), &picture, &palette)?;
                doc.set_tile_image(tileset, this.index, &image);
                Ok(())
            })
        });
    }

    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        super::lenient(methods);
        super::notes::methods(methods);
        methods.add_meta_method(MetaMethod::Eq, |_, this, other: Value| Ok(is_same(this, &other)));
    }
}

impl FromLua for Grid {
    /// From another grid, or like a rectangle.
    fn from_lua(value: Value, lua: &Lua) -> mlua::Result<Self> {
        match &value {
            Value::UserData(data) if data.is::<Self>() => Ok(*data.borrow::<Self>()?),
            _ => Rectangle::from_lua(value, lua).map(|Rectangle(bounds)| Self(bounds)),
        }
    }
}

impl UserData for Grid {
    fn add_fields<F: UserDataFields<Self>>(fields: &mut F) {
        fields.add_meta_field("__name", "Grid");
        fields.add_field_method_get("origin", |_, this| Ok(Point { x: this.0.x, y: this.0.y }));
        fields.add_field_method_get("tileSize", |_, this| Ok(Size { width: this.0.width, height: this.0.height }));
    }

    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        super::lenient(methods);
    }
}

pub(super) fn sprite_fields<F: UserDataFields<SpriteRef>>(fields: &mut F) {
    fields.add_field_method_get("tilesets", |_, this| {
        this.doc(|doc| Ok(List(doc.sprite().tilesets().iter().map(|set| TilesetRef::new(*this, set)).collect())))
    });
}

/// The tileset that `newTileset` was asked for.
fn wanted(sprite: SpriteRef, like: Value, count: &Value, lua: &Lua) -> mlua::Result<Tileset> {
    if let Some(tileset) = as_tileset(&like) {
        if tileset.sprite != sprite {
            return Err(error("cannot duplicate a tileset that belongs to another sprite"));
        }
        return tileset.read(Tileset::clone);
    }
    let bounds = match like {
        Value::Nil => sprite.doc(|doc| {
            let sprite_core::Grid { width, height, .. } = doc.sprite().grid();
            Ok(Bounds { x: 0, y: 0, width, height })
        })?,
        like => Grid::from_lua(like, lua).map_err(|_| error("grid or table expected"))?.0,
    };
    let count = match count {
        Value::Nil => 1,
        Value::Integer(_) | Value::Number(_) => whole(count).unwrap_or(0),
        _ => return Err(error("ntiles field must be a number")),
    };
    if count < 1 {
        return Err(error("ntiles field must be an integer greater than 0"));
    }
    if (bounds.x, bounds.y) != (0, 0) {
        return Err(error("a tileset with origin different than 0,0 cannot be created"));
    }
    if count as usize > MAX_TILES {
        return Err(error(&format!("A tileset can have up to {MAX_TILES} tiles.")));
    }
    let side = |side: i32| side.max(1) as u32;
    Ok(Tileset::blank(String::new(), side(bounds.width), side(bounds.height), count as usize))
}

pub(super) fn sprite_methods<M: UserDataMethods<SpriteRef>>(methods: &mut M) {
    methods.add_method("newTileset", |lua, this, (like, count): (Value, Value)| {
        let tileset = wanted(*this, like, &count, lua)?;
        this.change(|doc| {
            doc.add_tileset(tileset);
            let sets = doc.sprite().tilesets();
            Ok(TilesetRef::new(*this, &sets[sets.len() - 1]))
        })
    });
    methods.add_method("deleteTileset", |_, this, which: Value| {
        let tileset = as_tileset(&which);
        if tileset.is_some_and(|tileset| tileset.sprite != *this) {
            return Err(error("the tileset belongs to another sprite"));
        }
        this.change(|doc| {
            let index = match tileset {
                Some(tileset) => tileset.find(doc)?,
                None => {
                    let index = whole(&which).and_then(|index| usize::try_from(index).ok());
                    index.filter(|index| *index < doc.sprite().tilesets().len()).ok_or_else(|| error("tileset not found"))?
                }
            };
            doc.remove_used_tileset(index).map_err(|e| error(&e.to_string()))
        })
    });
    methods.add_method("newTile", |_, this, (tileset, index): (Value, Value)| {
        let tileset = as_tileset(&tileset).ok_or_else(|| error("empty argument not allowed and must be a Tileset object"))?;
        if tileset.sprite != *this {
            return Err(error("the tileset belongs to another sprite"));
        }
        let index = match index {
            Value::Nil => None,
            index => Some(whole(&index).and_then(|index| usize::try_from(index).ok()).filter(|index| *index > 0).ok_or_else(|| error("index must be equal to or greater than 1"))?),
        };
        this.change(|doc| {
            let set = tileset.find(doc)?;
            let count = doc.sprite().tilesets()[set].tiles().len();
            if count >= MAX_TILES {
                return Err(error("There is no room for more tiles."));
            }
            let index = index.unwrap_or(count).min(count);
            doc.add_empty_tile(set, index);
            Ok(TileRef { tileset, index })
        })
    });
    methods.add_method("deleteTile", |_, this, (which, index): (Value, Value)| {
        let tile = which.as_userdata().and_then(|data| data.borrow::<TileRef>().ok().map(|tile| *tile));
        let (tileset, index) = match (tile, as_tileset(&which)) {
            (Some(tile), _) => (tile.tileset, Some(tile.index)),
            (None, Some(tileset)) => (tileset, whole(&index).and_then(|index| usize::try_from(index).ok())),
            _ => return Err(error("Sprite:deleteTile() needs a Tileset or Tile as first argument")),
        };
        if tileset.sprite != *this {
            return Err(error("the tileset belongs to another sprite"));
        }
        if index == Some(0) {
            return Err(error("tile index = 0 cannot be removed"));
        }
        this.change(|doc| {
            let set = tileset.find(doc)?;
            let count = doc.sprite().tilesets()[set].tiles().len();
            let index = index.filter(|index| *index < count).ok_or_else(|| error("index out of bounds"))?;
            doc.remove_tiles(set, &[index]);
            Ok(TileRef { tileset, index })
        })
    });
}

pub(super) fn install(lua: &Lua) -> mlua::Result<()> {
    lua.globals().set("Grid", lua.create_function(|lua, value: Value| match value {
        Value::Nil => Ok(Grid(Bounds { x: 0, y: 0, width: 16, height: 16 })),
        value => Grid::from_lua(value, lua),
    })?)
}

#[cfg(test)]
mod tests {
    use super::super::tests::{run, with_frames};
    use sprite_core::Tile;

    #[test]
    fn tilesets_are_added_and_deleted() {
        let mut app = with_frames(1);
        let text = run(&mut app, "local s = app.sprite
            local a = s:newTileset() local b = s:newTileset(Grid{ 0, 0, 3, 4 }, 5)
            print(#s.tilesets, #a, a.grid.tileSize, a.grid.origin, #b, b.grid.tileSize, a.name == '', a.baseIndex)
            b.name = 'B' b.baseIndex = 1e6 local c = s:newTileset(b)
            print(c.name, c == b, s.tilesets[3] == c, #c, c.baseIndex)
            s:deleteTileset(1) print(#s.tilesets, pcall(function() return #b end))
            app.undo() print(#b, #s:newTileset(Rectangle(0, 0, 2, 2), 1 << 16))
            s:deleteTileset(a) print(#s.tilesets)");
        assert_eq!(
            text,
            "2\t1\tSize{ width=8, height=8 }\tPoint{ x=0, y=0 }\t5\tSize{ width=3, height=4 }\ttrue\t1\n\
             B\tfalse\ttrue\t5\t32767\n2\tfalse\ttest:6: This tileset is gone.\n5\t65536\n3"
        );
        for (script, error) in [
            ("s:newTileset('x')", "grid or table expected"),
            ("s:newTileset({0, 0, 8, 8}, 'x')", "ntiles field must be a number"),
            ("s:newTileset({0, 0, 8, 8}, 0)", "ntiles field must be an integer greater than 0"),
            ("s:newTileset({1, 0, 8, 8})", "a tileset with origin different than 0,0 cannot be created"),
            ("s:newTileset({0, 0, 8, 8}, 1 << 40)", "A tileset can have up to 65536 tiles."),
            ("s:deleteTileset(99)", "tileset not found"),
            ("s:newTile(s.tilesets[3])", "There is no room for more tiles."),
            ("s:newTile()", "must be a Tileset object"),
            ("s:newTile(s.tilesets[1], 0)", "index must be equal to or greater than 1"),
            ("s:deleteTile(3)", "needs a Tileset or Tile"),
            ("s:deleteTile(s.tilesets[1], 0)", "tile index = 0 cannot be removed"),
            ("s:deleteTile(s.tilesets[1], 99)", "index out of bounds"),
        ] {
            let text = run(&mut app, &format!("local s = app.sprite {script}"));
            assert!(text.contains(error), "{script}: {text}");
        }
    }

    #[test]
    fn tiles_are_added_changed_and_deleted() {
        let mut app = with_frames(1);
        let text = run(&mut app, "local s = app.sprite
            s.gridBounds = Rectangle(1, 2, 2, 2) print(s.gridBounds)
            set = s:newTileset() local other = s:newTileset({0, 0, 16, 16}, 3)
            local tile = s:newTile(set) print(tile.index, tile == set:tile(1), set:tile(2), set:getTile(-1), tile.image.width)
            print(s:newTile(set, 1).index, s:newTile(set, 50).index, #set)
            s:deleteTile(set, 3) s:deleteTile(tile) print(#set)
            app.undo() print(#set)");
        assert_eq!(text, "Rectangle{ x=1, y=2, width=2, height=2 }\n1\ttrue\tnil\tnil\t2\n1\t3\t4\n2\n3");
        // A picture only changes the tile that gets it.
        app.project.doc.set_tile_image(1, 2, &sprite_core::Image::from_pixels(1, 1, vec![[1, 2, 3, 255]]));
        let text = run(&mut app, "local s = app.sprite
            set:tile(1).image = s.tilesets[2]:getTile(2)
            print(set:getTile(1):isEmpty(), set:tile(1).image:getPixel(0, 0) & 255, set:getTile(2):isEmpty())
            app.undo() print(set:getTile(1):isEmpty())
            s.tileManagementPlugin = 'one' print(s.tileManagementPlugin) s.tileManagementPlugin = nil print(s.tileManagementPlugin)");
        assert_eq!(text, "false\t1\ttrue\ntrue\none\nnil");
    }

    #[test]
    fn deleting_the_tileset_of_a_layer_keeps_its_look() {
        let mut app = with_frames(1);
        app.project.doc.add_tilemap(None, 4, 4);
        app.project.doc.stamp(0, 0, 1, [200, 0, 0, 255]);
        app.project.doc.commit();
        let before = app.document().sprite().flatten(0);
        assert_eq!(run(&mut app, "app.sprite:deleteTileset(0) print(#app.sprite.tilesets)"), "0");
        assert!(app.document().active_tileset().is_none() && app.document().sprite().flatten(0) == before);
        assert_eq!(app.project.tile, Tile::EMPTY);
    }

    #[test]
    fn images_of_tiles_are_live() {
        let mut app = with_frames(1);
        app.project.doc.add_tilemap(None, 8, 8);
        let text = run(
            &mut app,
            "local s, l = app.sprite, app.layer local set = l.tileset print(set == s.tilesets[1], s.layers[1].tileset)
             s:newTile(set) local before = s.undoHistory.undoSteps local i = set:tile(1).image
             for x = 0, 7 do i:putPixel(x, 0, 0xFF0000FF) end
             print(set:getTile(1):getPixel(7, 0) == 0xFF0000FF, s.undoHistory.undoSteps - before, i.id == set:getTile(1).id, i.id == set:getTile(0).id)
             i:clear(0) print(i:isEmpty()) app.undo() print(i:isEmpty()) app.undo() print(i:isEmpty())
             set:getTile(0):putPixel(0, 0, 0xFFFFFFFF) print(set:getTile(0):isEmpty())
             local other, large = s:newTileset(set), s:newTileset(Rectangle(0, 0, 16, 16))
             l.tileset = other print(l.tileset == other) l.tileset = 0 print(l.tileset == set) app.undo() print(l.tileset == other)
             print(pcall(function() l.tileset = large end)) s:deleteTile(set, 1) print(pcall(i.getPixel, i, 0, 0))",
        );
        let expected = "true\tnil\ntrue\t1\ttrue\tfalse\ntrue\nfalse\ntrue\ntrue\ntrue\ntrue\ntrue\n\
                        false\ttest:9: The tiles of the other tileset have another size.\nfalse\ttest:9: This tile is gone.";
        assert_eq!(text, expected);
    }
}
