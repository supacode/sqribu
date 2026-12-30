//! What is in the variables of a script, for the debugger to show.
//!
//! Looking must not change anything, so nothing of the script runs for it: tables are
//! read as they are, whatever their metatables say, and only our own functions are
//! asked about what is ours.

use std::collections::HashSet;

use mlua::{AnyUserData, Lua, ObjectLike, Table, Value};

use super::{error_text, stack};

/// How many entries of one table are shown, and how many rows there can be.
const MOST: usize = 300;
const MOST_ROWS: usize = 5_000;
/// How long a table is counted for.
const MOST_COUNTED: usize = 100_000;
const LONGEST: usize = 200;

/// The parts that an object can be opened to, by its type. All of them are only read.
const PARTS: &[(&str, &[&str])] = &[
    ("App", &["sprite", "layer", "frame", "cel", "tag", "fgColor", "bgColor", "tool", "params"]),
    ("Brush", &["type", "size", "angle", "center"]),
    ("Cel", &["layer", "frameNumber", "position", "bounds", "opacity", "zIndex", "image", "color", "data"]),
    ("Color", &["red", "green", "blue", "alpha", "index"]),
    ("Dialog", &["bounds", "data"]),
    ("Editor", &["sprite", "zoom", "scroll"]),
    ("Frame", &["frameNumber", "duration"]),
    ("Grid", &["origin", "tileSize"]),
    ("Image", &["width", "height", "colorMode"]),
    ("ImageSpec", &["width", "height", "colorMode", "transparentColor"]),
    ("Layer", &["name", "isVisible", "isEditable", "isGroup", "isTilemap", "opacity", "blendMode", "stackIndex", "parent", "color", "data"]),
    ("Point", &["x", "y"]),
    ("Range", &["type", "isEmpty"]),
    ("Rectangle", &["x", "y", "width", "height"]),
    ("Selection", &["isEmpty", "bounds"]),
    ("Site", &["sprite", "layer", "cel", "frameNumber"]),
    ("Size", &["width", "height"]),
    ("Slice", &["name", "bounds", "center", "pivot", "color", "data"]),
    ("Sprite", &["filename", "width", "height", "colorMode", "isModified", "selection", "gridBounds", "color", "data"]),
    ("Tag", &["name", "fromFrame", "toFrame", "aniDir", "repeats", "color", "data"]),
    ("Tile", &["index", "color", "data"]),
    ("Tileset", &["name", "grid", "baseIndex", "color", "data"]),
    ("Timer", &["interval", "isRunning"]),
    ("Tool", &["id"]),
    ("Window", &["width", "height"]),
];
/// Which part says best which one it is.
const NAMES: &[&str] = &["name", "filename", "id", "frameNumber"];

/// A variable, or something in one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::app) struct Row {
    pub(in crate::app) depth: usize,
    /// Where it is, which stays the same when the script goes on.
    pub(in crate::app) path: String,
    pub(in crate::app) name: String,
    pub(in crate::app) value: String,
    /// Whether what is in it shows, if there can be anything.
    pub(in crate::app) open: Option<bool>,
}

fn short(text: &str) -> String {
    match text.char_indices().nth(LONGEST) {
        Some((end, _)) => format!("{}…", &text[..end]),
        None => text.to_owned(),
    }
}

fn quoted(text: &str) -> String {
    let escaped: String = short(text).chars().map(|c| match c {
        '\n' => "\\n".to_owned(),
        '\r' => "\\r".to_owned(),
        '\t' => "\\t".to_owned(),
        '"' => "\\\"".to_owned(),
        '\\' => "\\\\".to_owned(),
        c if c.is_control() => format!("\\{}", u32::from(c)),
        c => c.to_string(),
    }).collect();
    format!("\"{escaped}\"")
}

fn parts(kind: &str) -> &'static [&'static str] {
    PARTS.iter().find(|(name, _)| *name == kind).map_or(&[], |(_, parts)| parts)
}

fn kind(object: &AnyUserData) -> String {
    object.type_name().map_or_else(|_| "object".to_owned(), |name| name.to_string_lossy())
}

/// An object of ours in a few words.
fn object(object: &AnyUserData) -> (String, bool) {
    let kind = kind(object);
    let parts = parts(&kind);
    // Most have no text of their own, but only a place in memory.
    let text = Value::UserData(object.clone()).to_string().unwrap_or_default();
    if !text.starts_with(&format!("{kind}: 0x")) && !text.is_empty() {
        return (short(&text), !parts.is_empty());
    }
    let name = NAMES.iter().filter(|name| parts.contains(name)).find_map(|name| match object.get::<Value>(*name) {
        Ok(Value::String(name)) => Some(quoted(&name.to_string_lossy())),
        Ok(Value::Integer(number)) => Some(number.to_string()),
        Err(error) => Some(format!("({})", error_text(&error))),
        Ok(_) => None,
    });
    let text = match name {
        Some(name) => format!("{kind} {name}"),
        None => kind,
    };
    (short(&text), !parts.is_empty())
}

/// A value in a few words, and whether there is more in it.
pub(super) fn described(lua: &Lua, value: &Value) -> (String, bool) {
    let text = match value {
        Value::Nil => "nil".to_owned(),
        Value::Boolean(is) => is.to_string(),
        Value::Integer(_) | Value::Number(_) => value.to_string().unwrap_or_default(),
        Value::String(text) => quoted(&text.to_string_lossy()),
        Value::Table(table) => {
            let count = table.pairs::<Value, Value>().take(MOST_COUNTED).count();
            let text = match count {
                0 => t!("scripts.inspect.empty_table").to_owned(),
                1 => t!("scripts.inspect.table_1_entry").to_owned(),
                MOST_COUNTED => t!("scripts.inspect.table_count_entries_or_more", count = count),
                _ => t!("scripts.inspect.table_count_entries", count = count),
            };
            return (text, count > 0 || table.metatable().is_some());
        }
        Value::Function(function) => match stack::info_of(lua, function) {
            Ok(info) if info.what != "C" => t!("scripts.inspect.function_place_name_first", place_name = place_name(&info.short), first = info.first),
            _ => t!("scripts.inspect.function_of_the_app").to_owned(),
        },
        Value::Thread(_) => "coroutine".to_owned(),
        Value::UserData(data) => return object(data),
        Value::Error(error) => format!("error: {}", short(&error_text(error))),
        _ => value.type_name().to_owned(),
    };
    (text, false)
}

/// The last part of a path, or all of another name.
pub(in crate::app) fn place_name(short: &str) -> &str {
    short.rsplit(['/', '\\']).next().filter(|name| !name.is_empty()).unwrap_or(short)
}

/// What is in a value, and how many entries are left out.
fn inside(value: &Value) -> (Vec<(String, Value)>, usize) {
    match value {
        Value::Table(table) => entries(table, |_| true),
        Value::UserData(data) => {
            let get = |name: &&str| ((*name).to_owned(), data.get::<Value>(*name).unwrap_or_else(|error| Value::Error(Box::new(error))));
            (parts(&kind(data)).iter().map(get).collect(), 0)
        }
        _ => (Vec::new(), 0),
    }
}

fn entries(table: &Table, shows: impl Fn(&str) -> bool) -> (Vec<(String, Value)>, usize) {
    let mut found = Vec::new();
    for (key, value) in table.pairs::<Value, Value>().take(MOST_COUNTED).flatten() {
        // Numbers come first and in their order.
        let (order, name) = match &key {
            Value::Integer(number) => (*number as f64, format!("[{number}]")),
            Value::Number(number) => (*number, format!("[{number}]")),
            Value::String(text) => (f64::INFINITY, short(&text.to_string_lossy())),
            Value::Boolean(is) => (f64::INFINITY, format!("[{is}]")),
            Value::UserData(data) => (f64::INFINITY, format!("[{}]", object(data).0)),
            other => (f64::INFINITY, format!("[{}]", other.type_name())),
        };
        if shows(&name) {
            found.push((order, name, value));
        }
    }
    found.sort_by(|a, b| a.0.total_cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
    let left_out = found.len().saturating_sub(MOST);
    found.truncate(MOST);
    let mut found: Vec<_> = found.into_iter().map(|(_, name, value)| (name, value)).collect();
    if let Some(metatable) = table.metatable() {
        found.push(("(metatable)".to_owned(), Value::Table(metatable)));
    }
    (found, left_out)
}

/// Collects the rows for everything that is open.
pub(super) struct Rows<'a> {
    pub(super) lua: &'a Lua,
    pub(super) opened: &'a HashSet<String>,
    pub(super) rows: Vec<Row>,
}

impl Rows<'_> {
    /// Starts a part. Returns whether what is in it shows.
    pub(super) fn part(&mut self, depth: usize, path: &str, name: &str, is_empty: bool) -> bool {
        let open = self.opened.contains(path);
        let value = if is_empty { "none" } else { "" };
        self.rows.push(Row { depth, path: path.to_owned(), name: name.to_owned(), value: value.to_owned(), open: (!is_empty).then_some(open) });
        open && !is_empty
    }

    pub(super) fn all<'v>(&mut self, depth: usize, path: &str, values: impl Iterator<Item = (&'v str, &'v Value)>) {
        for (index, (name, value)) in values.enumerate() {
            // Several can have the same name.
            self.add(depth, &format!("{path}/{index} {name}"), name, value);
        }
    }

    pub(super) fn globals(&mut self, depth: usize, path: &str, table: &Table, shows: impl Fn(&str) -> bool) {
        let (inside, left_out) = entries(table, shows);
        for (name, value) in inside {
            self.add(depth, &format!("{path}/{name}"), &name, &value);
        }
        self.more(depth, path, left_out);
    }

    fn more(&mut self, depth: usize, path: &str, left_out: usize) {
        if left_out > 0 {
            let value = t!("scripts.inspect.left_out_more", left_out = left_out);
            self.rows.push(Row { depth, path: format!("{path}/…"), name: "…".to_owned(), value, open: None });
        }
    }

    fn add(&mut self, depth: usize, path: &str, name: &str, value: &Value) {
        if self.rows.len() >= MOST_ROWS {
            return;
        }
        let (text, opens) = described(self.lua, value);
        let open = opens.then(|| self.opened.contains(path));
        self.rows.push(Row { depth, path: path.to_owned(), name: name.to_owned(), value: text, open });
        if open == Some(true) {
            let (inside, left_out) = inside(value);
            for (index, (name, value)) in inside.iter().enumerate() {
                // Only those that are no texts or numbers can have the same name.
                let salt = if name.starts_with('[') { format!("{index} ") } else { String::new() };
                self.add(depth + 1, &format!("{path}/{salt}{name}"), name, value);
            }
            self.more(depth + 1, path, left_out);
        }
    }
}
