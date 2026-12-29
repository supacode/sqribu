//! What the scripts of an extension get to add commands with, and to remember things.

use std::{path::PathBuf, rc::Rc, time::{Duration, Instant}};

use mlua::{AnyUserData, FromLuaMulti, Function, IntoLuaMulti, Lua, MultiValue, Table, UserData, UserDataFields, UserDataMethods, Value};

use super::{App, HOST, Request, TOO_LONG, access::{self, number_of}, code, error_text, host, ids::Version, truth};
use crate::app::extensions::running::{Added, AddedCommand, Running, What};

/// How deep tables can be inside each other that an extension wants to remember, and
/// how long all of it can be as a text.
const DEEPEST: usize = 32;
const LONGEST: usize = 4 << 20;

/// An extension, by the number that it was started with.
struct Plugin(u64);

impl Plugin {
    fn with<R>(&self, use_it: impl FnOnce(&mut Running) -> R) -> mlua::Result<R> {
        host::with(|app| {
            let running = app.extensions.scripted.get_mut(self.0);
            running.map(use_it).ok_or_else(|| mlua::Error::runtime("This extension is turned off."))
        })
    }

    fn add(&self, group: Option<String>, what: What) -> mlua::Result<()> {
        if !self.with(|running| running.has_room())? {
            return Err(mlua::Error::runtime("This extension has added too many commands."));
        }
        host::with(|app| {
            app.extensions.scripted.add(self.0, Added { group, what });
            Ok(())
        })
    }

    /// Takes away what fits.
    fn delete(&self, fits: impl Fn(&What) -> bool) -> mlua::Result<()> {
        self.with(|running| running.added.retain(|added| !fits(&added.what)))?;
        host::with(|app| {
            app.extensions.scripted.has_changed();
            Ok(())
        })
    }
}

/// A text of a table, if there is one in it.
fn text(table: &Table, name: &str) -> mlua::Result<Option<String>> {
    let value: Value = table.get(name)?;
    let is_text = matches!(value, Value::String(_) | Value::Integer(_) | Value::Number(_));
    let text = if is_text { Some(value.to_string()?) } else { None };
    Ok(text.filter(|text| !text.is_empty()))
}

/// Titles can have a `&` before the letter that is underlined elsewhere.
fn title(table: &Table, id: &str) -> mlua::Result<String> {
    let title = text(table, "title")?.map(|title| title.replace("&&", "\0").replace('&', "").replace('\0', "&"));
    Ok(title.unwrap_or_else(|| id.to_owned()))
}

/// The id, which is alone or in a table.
fn id(value: &Value, problem: &str) -> mlua::Result<String> {
    let id = match value {
        Value::Table(table) => text(table, "id")?,
        Value::String(_) | Value::Integer(_) | Value::Number(_) => Some(value.to_string()?),
        _ => None,
    };
    id.filter(|id| !id.is_empty()).ok_or_else(|| mlua::Error::runtime(problem))
}

impl UserData for Plugin {
    fn add_fields<F: UserDataFields<Self>>(fields: &mut F) {
        fields.add_meta_field("__name", "Plugin");
        fields.add_field_method_get("name", |_, this| this.with(|running| running.name.clone()));
        fields.add_field_method_get("displayName", |_, this| this.with(|running| running.title.clone()));
        fields.add_field_method_get("path", |_, this| this.with(|running| running.folder.display().to_string()));
        fields.add_field_method_get("version", |_, this| Ok(Version::parse(&this.with(|running| running.version.clone())?)));
        fields.add_field_method_get("preferences", |lua, this| {
            let empty = lua.create_table()?;
            this.with(|running| running.preferences.get_or_insert(empty).clone())
        });
        fields.add_field_method_set("preferences", |lua, this, value: Value| {
            let table = match value {
                Value::Table(table) => table,
                Value::Nil => lua.create_table()?,
                _ => return Err(mlua::Error::runtime("The preferences have to be a table.")),
            };
            this.with(|running| running.preferences = Some(table))
        });
    }

    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        super::lenient(methods);
        methods.add_method("newCommand", |_, this, about: Value| {
            let Value::Table(about) = about else {
                return Ok(());
            };
            let id = text(&about, "id")?.ok_or_else(|| mlua::Error::runtime("Empty id field in plugin:newCommand{ id=... }"))?;
            let function = |name| about.get::<Value>(name).map(|value| value.as_function().cloned());
            let Some(onclick) = function("onclick")? else {
                return Ok(());
            };
            let command = AddedCommand::new(id.clone(), title(&about, &id)?, onclick, function("onenabled")?, function("onchecked")?);
            this.add(text(&about, "group")?, What::Command(Box::new(command)))
        });
        methods.add_method("deleteCommand", |_, this, value: Value| {
            let gone = id(&value, "No command id specified in plugin:deleteCommand()")?;
            this.delete(|what| matches!(what, What::Command(command) if command.id == gone))
        });
        methods.add_method("newMenuGroup", |_, this, about: Value| {
            let Value::Table(about) = about else {
                return Ok(());
            };
            let id = text(&about, "id")?.ok_or_else(|| mlua::Error::runtime("Empty id field in plugin:newMenuGroup{ id=... }"))?;
            let title = title(&about, &id)?;
            this.add(text(&about, "group")?, What::Menu { id, title })
        });
        methods.add_method("deleteMenuGroup", |_, this, value: Value| {
            let gone = id(&value, "No menu group id specified in plugin:deleteMenuGroup()")?;
            this.delete(|what| matches!(what, What::Menu { id, .. } if *id == gone))
        });
        methods.add_method("newMenuSeparator", |_, this, about: Value| {
            let group = about.as_table().map(|about| text(about, "group")).transpose()?.flatten();
            group.map_or(Ok(()), |group| this.add(Some(group), What::Line))
        });
        methods.add_method("newFileFormat", |_, this, _: Value| {
            // Not in the console, as it would be there at every start.
            let note = "It has a file format of its own, which can't be used here.";
            this.with(|running| {
                if running.notes.is_empty() {
                    running.notes.push(note.to_owned());
                }
            })
        });
    }
}

pub(super) fn install(lua: &Lua, host: &Table) -> mlua::Result<()> {
    host.set("keep_exit", lua.create_function(|_, (plugin, exit): (mlua::UserDataRef<Plugin>, Function)| plugin.with(|running| running.exits.push(exit)))?)?;
    host.set("added_command", lua.create_function(|lua, name: String| {
        let own = number_of(lua);
        host::with(|app| {
            // Those of others may be allowed more than who calls this, and functions can't
            // go from one Lua to another.
            let command = app.extensions.scripted.command_named(&name);
            let command = command.filter(|command| number_of(&command.onclick.weak_lua().upgrade()) == own);
            Ok(command.map_or((None, None), |command| (Some(command.onclick.clone()), command.onenabled.clone())))
        })
    })?)
}

/// What a file has to say for a script to get this table again.
pub(in crate::app) fn preferences_text(table: &Table) -> Result<Vec<u8>, String> {
    let mut text = b"return ".to_vec();
    write(&Value::Table(table.clone()), &mut text, 0)?;
    text.push(b'\n');
    Ok(text)
}

/// Whether it can be in a file.
fn is_plain(value: &Value) -> bool {
    matches!(value, Value::Boolean(_) | Value::Integer(_) | Value::Number(_) | Value::String(_) | Value::Table(_))
}

fn write(value: &Value, text: &mut Vec<u8>, depth: usize) -> Result<(), String> {
    if text.len() > LONGEST {
        return Err(format!("The preferences are longer than {} MB, so they are not saved.", LONGEST >> 20));
    }
    match value {
        Value::Boolean(value) => text.extend(value.to_string().bytes()),
        // It would be another kind of number with a minus in front.
        Value::Integer(i64::MIN) => text.extend(b"0x8000000000000000"),
        Value::Integer(value) => text.extend(value.to_string().bytes()),
        Value::Number(value) if value.is_nan() => text.extend(b"0/0"),
        Value::Number(value) if value.is_infinite() => text.extend(if *value > 0.0 { &b"1/0"[..] } else { b"-1/0" }),
        Value::Number(value) => text.extend(format!("{value:?}").bytes()),
        Value::String(value) => write_text(&value.as_bytes(), text),
        Value::Table(table) => write_table(table, text, depth)?,
        _ => text.extend(b"nil"),
    }
    Ok(())
}

fn write_text(value: &[u8], text: &mut Vec<u8>) {
    let is_text = std::str::from_utf8(value).is_ok();
    text.push(b'"');
    for byte in value {
        match byte {
            b'"' | b'\\' => text.extend([b'\\', *byte]),
            b'\n' => text.extend(b"\\n"),
            0..32 | 127 => text.extend(format!("\\{byte:03}").bytes()),
            128.. if !is_text => text.extend(format!("\\{byte:03}").bytes()),
            _ => text.push(*byte),
        }
    }
    text.push(b'"');
}

fn write_table(table: &Table, text: &mut Vec<u8>, depth: usize) -> Result<(), String> {
    if depth == DEEPEST {
        return Err("The preferences have too many tables inside each other, so they are not saved.".into());
    }
    let mut named = Vec::new();
    let mut other = Vec::new();
    let length = table.raw_len() as i64;
    let sorted = table.for_each(|key: Value, value: Value| {
        match &key {
            _ if !is_plain(&value) => {}
            Value::String(name) => named.push((name.as_bytes().to_vec(), value)),
            Value::Integer(place) if (1..=length).contains(place) => {}
            Value::Integer(_) | Value::Number(_) | Value::Boolean(_) => other.push((key, value)),
            _ => {}
        }
        Ok(())
    });
    sorted.map_err(|e| e.to_string())?;
    named.sort_by(|(one, _), (other, _)| one.cmp(other));
    text.push(b'{');
    let start = text.len();
    let next = |text: &mut Vec<u8>| {
        if text.len() > start {
            text.push(b',');
        }
    };
    for place in 1..=length {
        next(text);
        write(&table.raw_get(place).map_err(|e| e.to_string())?, text, depth + 1)?;
    }
    for (name, value) in named {
        next(text);
        if is_name(&name) {
            text.extend(&name);
        } else {
            text.push(b'[');
            write_text(&name, text);
            text.push(b']');
        }
        text.push(b'=');
        write(&value, text, depth + 1)?;
    }
    for (key, value) in other {
        next(text);
        text.push(b'[');
        write(&key, text, depth + 1)?;
        text.extend(b"]=");
        write(&value, text, depth + 1)?;
    }
    text.push(b'}');
    Ok(())
}

/// Whether it needs no quotes as the name of something.
fn is_name(name: &[u8]) -> bool {
    const WORDS: &[&str] = &[
        "and", "break", "do", "else", "elseif", "end", "false", "for", "function", "goto", "if", "in", "local", "nil", "not", "or", "repeat", "return",
        "then", "true", "until", "while",
    ];
    let is_letter = |byte: &u8| byte.is_ascii_alphabetic() || *byte == b'_';
    name.first().is_some_and(is_letter) && name.iter().all(|byte| is_letter(byte) || byte.is_ascii_digit()) && !WORDS.iter().any(|word| word.as_bytes() == name)
}

impl App {
    /// Starts the scripts of an extension that is running by that number. All of them
    /// are one script for the user, who may allow it things: its `folder` with this
    /// `content`. Without that it has to ask each time.
    pub(in crate::app) fn start_plugin(&mut self, title: &str, number: u64, folder: PathBuf, content: Option<String>, sources: Vec<(String, Vec<u8>)>, preferences: Option<Vec<u8>>) -> Option<u64> {
        // The debugger can show them before they have stopped anywhere.
        sources.iter().for_each(|(name, source)| self.keep_source(name, &String::from_utf8_lossy(source)));
        let start = || -> mlua::Result<(Function, MultiValue)> {
            let real = access::real(&folder)?;
            // The number is no content that anything has, now or in the next run.
            let content = content.unwrap_or_else(|| format!("unknown {number} {:?}", std::time::SystemTime::now()));
            let lua = self.scripts.lua_for(real, content)?;
            code::use_folder(&lua, &folder)?;
            let list = lua.create_table()?;
            for (name, source) in sources {
                let source = source.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(&source);
                // Some start with a line for the shell.
                let source = if source.starts_with(b"#") { [b"--", source].concat() } else { source.to_vec() };
                let about = lua.create_table()?;
                about.set("name", name)?;
                about.set("text", lua.create_string(source)?)?;
                list.push(about)?;
            }
            let preferences = preferences.map(|text| lua.create_string(text)).transpose()?;
            let function = lua.named_registry_value::<Table>(HOST)?.get("start_plugin")?;
            Ok((function, (Plugin(number), title, preferences, list).into_lua_multi(&lua)?))
        };
        match { start }() {
            Ok((function, given)) => {
                let lua = number_of(&function.weak_lua().upgrade());
                self.run_function(title, function, given);
                Some(lua)
            }
            Err(error) => {
                self.script_failed(&error);
                None
            }
        }
    }

    /// Runs the function of an extension that comes at the end of it.
    pub(in crate::app) fn say_farewell(&mut self, number: u64, exit: &Function, limit: Duration) -> Result<(), String> {
        let done = self.run_now(exit, Plugin(number), limit);
        self.settle_scripted(true);
        self.notice_events();
        done
    }

    /// Whether a function says yes. It has only a moment for that.
    pub(in crate::app) fn ask_function(&mut self, function: &Function, limit: Duration) -> Result<bool, String> {
        self.run_now::<Value>(function, (), limit).map(|answer| truth(&answer))
    }

    /// Has nothing go on that was left behind in the Lua with this number.
    pub(in crate::app) fn forget_lua(&mut self, number: u64) {
        let is_of = |data: &AnyUserData| number_of(&data.weak_lua().upgrade()) == number;
        let windows: Vec<_> = self.scripts.windows.iter().filter(|open| is_of(&open.owner)).map(|open| Rc::clone(&open.window)).collect();
        windows.iter().for_each(|window| self.close_script_window(window));
        self.scripts.events.retain(|event| !is_of(&event.owner));
        self.scripts.timers.retain(|timer| !is_of(timer));
        if let Some(run) = self.scripts.busy.take_if(|run| number_of(&run.lua()) == number) {
            // It ends what it has begun.
            self.scripts.signals.stop.set(true);
            self.go_on(run, None);
            self.scripts.signals.stop.set(false);
        }
        self.scripts.heard.forget_listeners(number);
        self.scripts.leave_sockets(number);
    }

    /// Runs a function to its end at once. It can't ask anything, as nobody waits for
    /// it, and only does what is allowed already.
    fn run_now<R: FromLuaMulti>(&mut self, function: &Function, given: impl IntoLuaMulti, limit: Duration) -> Result<R, String> {
        let signals = Rc::clone(&self.scripts.signals);
        let end = Instant::now() + limit;
        // Another one may be on a break.
        let (stop, until) = (signals.stop.take(), signals.until.take());
        // The debugger would keep it from ending.
        let holds = signals.watch.hold(true);
        let windows = self.scripts.windows.len();
        signals.end.set(Some(end));
        let run = || -> mlua::Result<R> {
            let lua = function.weak_lua().upgrade();
            self.scripts.running_lua = Some(lua.clone());
            let thread = lua.create_thread(function.clone())?;
            let mut given = given.into_lua_multi(&lua)?;
            loop {
                signals.on_break.set(false);
                signals.tells.set(false);
                let values = host::lend(self, || thread.resume::<MultiValue>(std::mem::take(&mut given)))?;
                if !thread.is_resumable() {
                    return R::from_lua_multi(values, &lua);
                }
                match values.front().and_then(Value::as_userdata).and_then(|data| data.take::<Request>().ok()) {
                    Some(Request::Access(ask)) => {
                        return Err(mlua::Error::runtime(format!("It wants to {}, which nobody can be asked about now.", ask.need.in_words())));
                    }
                    Some(Request::Clipboard) => return Err(mlua::Error::runtime("There is no time for the clipboard now.")),
                    // The others get no answer.
                    _ => {}
                }
                if Instant::now() >= end {
                    return Err(mlua::Error::runtime(TOO_LONG));
                }
            }
        };
        let result = { run }();
        signals.end.set(None);
        signals.watch.hold(holds);
        let was_too_long = signals.stop.replace(stop);
        signals.until.set(until);
        signals.on_break.set(false);
        for open in self.scripts.windows.split_off(windows.min(self.scripts.windows.len())) {
            open.window.borrow_mut().open = None;
        }
        self.queue_listeners();
        result.map_err(|error| if was_too_long { TOO_LONG.to_owned() } else { error_text(&error) })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lua() -> Lua {
        Lua::new()
    }

    #[test]
    fn preferences_are_read_again() {
        let lua = lua();
        let source = r#"return { b = 1, a = "x\n\"\\\0é", ["odd key"] = true, ["end"] = 2.0, 10, { 20, deep = {} }, [7] = -1.5, [-1] = false,
            least = math.mininteger, large = math.huge, small = -math.huge, bytes = "\xff1", gone = print, [print] = 1 }"#;
        let text = preferences_text(&lua.load(source).eval().unwrap()).unwrap();
        let start = br#"return {10,{20,deep={}},a="x\n\"\\\000"#;
        assert!(text.starts_with(start), "{}", String::from_utf8_lossy(&text));
        let again: Table = lua.load(&text[..]).eval().unwrap();
        lua.globals().set("t", again.clone()).unwrap();
        let check = r#"assert(t.a == "x\n\"\\\0é" and t["odd key"] and math.type(t["end"]) == "float" and t[7] == -1.5 and t[-1] == false)
            assert(math.type(t.least) == "integer" and t.least == math.mininteger and t.large == math.huge and t.small == -math.huge and t.bytes == "\xff1")
            assert(t.gone == nil and t[2].deep)"#;
        lua.load(check).exec().unwrap();
        // It is the same text each time.
        assert_eq!(preferences_text(&lua.load(r#"return { b = 1, a = 2, c = 3 }"#).eval().unwrap()).unwrap(), b"return {a=2,b=1,c=3}\n");
    }

    #[test]
    fn endless_preferences_are_not_written() {
        let lua = lua();
        for source in ["local t = {} t.t = t return t", "local t = {} for i = 1, 30 do t = { t, t } end return t", "return { ('x'):rep(5000000), 1 }"] {
            assert!(preferences_text(&lua.load(source).eval().unwrap()).unwrap_err().contains("not saved"), "{source}");
        }
    }
}
