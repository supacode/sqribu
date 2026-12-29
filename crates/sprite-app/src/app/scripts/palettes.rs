//! Palettes for scripts, on their own or as a part of a sprite.

use std::path::Path;

use mlua::{Lua, MetaMethod, MultiValue, Table, UserData, UserDataFields, UserDataMethods, Value};
use sprite_core::{Color, ColorNames, MAX_INDEXED, palette::PRESETS};

use super::{
    frames::FrameRef,
    super::palettes::{read_palette, write_palette},
    color,
    geometry::whole,
    values::{List, Listed},
    parts::{SpriteRef, gone, or_nil},
};

const BLACK: Color = [0, 0, 0, 255];
/// The most colors that a palette can have on its own.
const MOST: usize = 1 << 16;

#[derive(Clone)]
pub(super) enum Palette {
    Own(Vec<Color>, ColorNames),
    /// The one that a sprite has from a frame on.
    Of(SpriteRef, usize),
}

impl Listed for Palette {
    const LIST: &'static str = "Palettes";
    const STRICT: bool = true;
}

/// All files with palettes that scripts read go through here.
fn read(path: &str) -> Option<(Vec<Color>, ColorNames)> {
    read_palette(Path::new(path)).ok()
}

/// All files with palettes that scripts write go through here.
fn write(path: &str, colors: &[Color], names: &ColorNames) -> mlua::Result<()> {
    write_palette(Path::new(path), colors, names).map_err(|e| mlua::Error::runtime(format!("Could not save {path}: {e}")))
}

/// A palette that comes with the app, by its name. Case, spaces and signs make no
/// difference, and some have short names.
fn preset(name: &str) -> Option<Palette> {
    let plain = |name: &str| name.chars().filter(|c| c.is_alphanumeric()).collect::<String>().to_lowercase();
    let name = match plain(name).as_str() {
        "edg16" => "endesga16".to_owned(),
        "edg32" => "endesga32".to_owned(),
        "win16" => "windows16".to_owned(),
        "websafergb" => "websafe".to_owned(),
        name => name.to_owned(),
    };
    let preset = PRESETS.iter().find(|preset| plain(preset.name) == name)?;
    Some(Palette::Own(preset.colors.to_vec(), preset.color_names()))
}

impl Palette {
    pub(super) fn colors(&self) -> mlua::Result<(Vec<Color>, ColorNames)> {
        match self {
            Self::Own(colors, names) => Ok((colors.clone(), names.clone())),
            Self::Of(..) => self.read(|colors, names| (colors.to_vec(), names.clone())),
        }
    }

    fn read<R>(&self, read: impl FnOnce(&[Color], &ColorNames) -> R) -> mlua::Result<R> {
        match self {
            Self::Own(colors, names) => Ok(read(colors, names)),
            Self::Of(sprite, frame) => sprite.doc(|doc| {
                let sprite = doc.sprite();
                if *frame >= sprite.frames().len() {
                    return Err(gone("palette"));
                }
                Ok(read(sprite.palette_of(*frame), sprite.color_names_of(*frame)))
            }),
        }
    }

    /// Changes the colors, as an undo step if they are of a sprite.
    fn change(&mut self, change: impl FnOnce(&mut Vec<Color>)) -> mlua::Result<()> {
        match self {
            Self::Own(colors, _) => change(colors),
            Self::Of(sprite, frame) => {
                let (sprite, frame) = (*sprite, *frame);
                let (mut colors, names) = self.colors()?;
                change(&mut colors);
                sprite.change(|doc| {
                    doc.put_palette(frame, &colors, &names);
                    Ok(())
                })?;
            }
        }
        Ok(())
    }

    /// The palette that a script gives to something.
    pub(super) fn given(value: &Value) -> mlua::Result<Self> {
        let palette = value.as_userdata().and_then(|data| data.borrow::<Self>().ok().map(|palette| palette.clone()));
        palette.ok_or_else(|| mlua::Error::runtime("A palette is needed here."))
    }

    /// Which entry a number means, if there is one.
    fn place(&self, value: &Value) -> mlua::Result<usize> {
        let place = whole(value).unwrap_or(0);
        let count = self.read(|colors, _| colors.len())?;
        usize::try_from(place).ok().filter(|place| *place < count).ok_or_else(|| mlua::Error::runtime(format!("index out of bounds {place}")))
    }
}

fn new(value: &Value) -> mlua::Result<Option<Palette>> {
    let file = |table: &Table, name: &str| table.get::<Option<String>>(name);
    match value {
        Value::Nil => Ok(Some(Palette::Own(vec![BLACK; MAX_INDEXED], ColorNames::default()))),
        Value::UserData(_) => {
            let (colors, names) = Palette::given(value)?.colors()?;
            Ok(Some(Palette::Own(colors, names)))
        }
        Value::Table(table) => {
            if let Some(path) = file(table, "fromFile")? {
                return Ok(read(&path).map(|(colors, names)| Palette::Own(colors, names)));
            }
            if let Some(name) = file(table, "fromResource")? {
                let found = preset(&name);
                return found.map(Some).ok_or_else(|| mlua::Error::runtime(format!("palette resource with ID {name} not found")));
            }
            new(&Value::Nil)
        }
        number => match whole(number).map(usize::try_from) {
            Some(Ok(count @ 1..)) if count > MOST => {
                Err(mlua::Error::runtime(format!("A palette can have up to {MOST} colors.")))
            }
            Some(Ok(count @ 1..)) => Ok(Some(Palette::Own(vec![BLACK; count], ColorNames::default()))),
            _ => new(&Value::Nil),
        },
    }
}

impl UserData for Palette {
    fn add_fields<F: UserDataFields<Self>>(fields: &mut F) {
        fields.add_meta_field("__name", "Palette");
        fields.add_field_method_get("frame", |lua, this| {
            let frame = match this {
                Self::Own(..) => None,
                Self::Of(sprite, frame) => Some(FrameRef::new(*sprite, *frame)),
            };
            or_nil(lua, frame)
        });
        fields.add_field_method_get("frameNumber", |_, this| match this {
            Self::Own(..) => Ok(1),
            Self::Of(_, frame) => Ok(frame + 1),
        });
    }

    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        super::lenient(methods);
        methods.add_meta_method(MetaMethod::Len, |_, this, ()| this.read(|colors, _| colors.len()));
        methods.add_meta_method(MetaMethod::Eq, |_, this, other: Value| {
            Ok(Self::given(&other)?.colors()?.0 == this.colors()?.0)
        });
        methods.add_method_mut("resize", |_, this, count: Value| {
            let count = usize::try_from(whole(&count).unwrap_or(0)).unwrap_or(0);
            let (least, most) = match this {
                Self::Own(..) => (0, MOST),
                Self::Of(..) => (1, MAX_INDEXED),
            };
            if count > most {
                return Err(mlua::Error::runtime(format!("This palette can have up to {most} colors.")));
            }
            this.change(|colors| colors.resize(count.max(least), BLACK))
        });
        methods.add_method("getColor", |_, this, place: Value| {
            let place = this.place(&place)?;
            this.read(|colors, _| color::Color::Rgb(colors[place]))
        });
        methods.add_method_mut("setColor", |lua, this, (place, color): (Value, MultiValue)| {
            let (place, color) = (this.place(&place)?, color::Color::of(&color, lua)?.rgba()?);
            this.change(|colors| colors[place] = color)
        });
        methods.add_method("saveAs", |_, this, path: String| {
            let (colors, names) = this.colors()?;
            write(&path, &colors, &names)
        });
    }
}

pub(super) fn sprite_fields<F: UserDataFields<SpriteRef>>(fields: &mut F) {
    fields.add_field_method_get("palettes", |_, this| {
        this.doc(|doc| {
            let sprite = doc.sprite();
            let starts = (0..sprite.frames().len()).filter(|frame| *frame == 0 || !sprite.share_palette(frame - 1, *frame));
            Ok(List(starts.map(|frame| Palette::Of(*this, frame)).collect()))
        })
    });
}

pub(super) fn sprite_methods<M: UserDataMethods<SpriteRef>>(methods: &mut M) {
    methods.add_method("setPalette", |_, this, palette: Value| {
        let (colors, names) = Palette::given(&palette)?.colors()?;
        this.change(|doc| {
            doc.put_palette(0, &colors, &names);
            Ok(())
        })
    });
    methods.add_method("loadPalette", |_, this, path: String| {
        let Some((colors, names)) = read(&path) else {
            return Ok(());
        };
        this.change(|doc| {
            doc.put_palette(0, &colors, &names);
            Ok(())
        })
    });
}

pub(super) fn install(lua: &Lua) -> mlua::Result<()> {
    lua.globals().set("Palette", lua.create_function(|lua, value: Value| or_nil(lua, new(&value)?))?)
}

#[cfg(test)]
mod tests {
    use super::super::tests::{ran, run, with_frames};

    #[test]
    fn palettes_on_their_own() {
        let script = "local p = Palette()
            print(#p, p:getColor(255) == Color(0, 0, 0), #Palette(3), #Palette(-1), p.frame, p.frameNumber)
            p:resize(2) p:setColor(1, 10, 20, 30, 40)
            local q = Palette(p) q:setColor(0, Color(1, 2, 3))
            print(#p, p:getColor(1).alpha, p == q, p == Palette(p), p:getColor(0).red)
            print(#Palette{ fromResource='DB16' }, #Palette{ fromResource='edg32' }, #Palette{ fromResource='pico 8' })";
        assert_eq!(ran(script).1, "256\ttrue\t3\t256\tnil\t1\n2\t40\tfalse\ttrue\t0\n16\t32\t16");
        for (script, error) in [
            ("Palette(2):getColor(2)", "index out of bounds 2"),
            ("Palette(2):setColor(-1, Color())", "index out of bounds -1"),
            ("Palette(1 << 40)", "A palette can have up to 65536 colors."),
            ("Palette(2):resize(math.huge)", "This palette can have up to 65536 colors."),
            ("Palette{ fromResource='x' }", "palette resource with ID x not found"),
            ("Palette(2):saveAs('x.unknown')", "Could not save x.unknown: The name has to end in one of"),
        ] {
            assert!(ran(script).1.contains(error), "{script}: {}", ran(script).1);
        }
    }

    #[test]
    fn palettes_of_a_sprite() {
        let mut app = with_frames(3);
        app.project.doc.separate_palette(&[2]);
        app.project.doc.commit();
        let text = run(&mut app, "local s = app.sprite
            print(#s.palettes, s.palettes[1].frameNumber, s.palettes[2].frameNumber, pcall(function() return s.palettes[3] end))
            local one, two = s.palettes[1], s.palettes[2]
            local before = one:getColor(0)
            two:setColor(0, Color(9, 8, 7))
            print(two:getColor(0).red, one:getColor(0) == before)
            one:resize(5) print(#one, #two == #one)
            app.undo() app.undo()
            print(two:getColor(0) == before)
            s:setPalette(Palette(7)) print(#one, #s.palettes[1]) app.undo()
            one:resize(0) print(#one) app.undo()
            print(pcall(one.resize, one, 257))
            app.defaultPalette = Palette(4) print(#app.defaultPalette)
            app.defaultPalette = Palette(300) print(#app.defaultPalette)");
        assert_eq!(
            text,
            "2\t1\t3\tfalse\ttest:2: index out of bounds\n9\ttrue\n5\tfalse\ntrue\n7\t7\n1\n\
             false\ttest:12: This palette can have up to 256 colors.\n4\n256"
        );
    }

    #[test]
    fn palettes_in_files() {
        let folder = std::env::temp_dir().join(format!("sprite script palettes {}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let mut app = with_frames(1);
        let file = folder.join("p.gpl").to_string_lossy().replace('\\', "/");
        let text = run(&mut app, &format!("local p = Palette(3) p:setColor(2, Color(200, 100, 50)) p:saveAs('{file}')
            print(p == Palette{{ fromFile='{file}' }}, Palette{{ fromFile='{file}.gpl' }})
            app.sprite:loadPalette('{file}') print(app.sprite.palettes[1] == p)
            app.sprite:loadPalette('{file}.gpl') print(app.sprite.palettes[1] == p)"));
        std::fs::remove_dir_all(&folder).unwrap();
        assert_eq!(text, "true\tnil\ntrue\ntrue");
    }
}
