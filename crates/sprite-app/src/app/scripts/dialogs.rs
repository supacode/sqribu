//! Dialogs that scripts put together. What is in one is kept here; the window shows
//! it and changes it ([`show`]), and tells about that with [`Event`]s, which run the
//! functions of the script one after the other. Those functions are only known to Lua,
//! in a table that belongs to the dialog, so that both can go together.

mod arrange;
mod canvas;
mod keys;
mod running;
mod show;

use std::{
    cell::{Cell, RefCell},
    collections::BTreeMap,
    path::{Path, PathBuf},
    rc::Rc,
};

use eframe::egui::{Pos2, Vec2, pos2};
use mlua::{AnyUserData, IntoLua, Lua, MetaMethod, MultiValue, Table, UserData, UserDataFields, UserDataMethods, Value};
use sprite_core::{Bounds, calculate};

use super::{
    Request,
    color::Color,
    geometry::{Point, Rectangle, Size, whole},
    host, truth,
};
use crate::color_picker::ColorPicker;
use canvas::Canvas;
pub(super) use keys::Key;

/// The numbers that scripts have for sides.
const LEFT: i32 = 0x4_0000;
const CENTER: i32 = 0x8_0000;
const RIGHT: i32 = 0x10_0000;
const TOP: i32 = 0x20_0000;
const BOTTOM: i32 = 0x80_0000;
const SIDES: i32 = LEFT | CENTER | RIGHT | TOP | BOTTOM;

/// How many letters fit into a field.
const MOST_LETTERS: usize = 4096;
/// Where Lua finds the methods that are written in it.
const METHODS: &str = "sprite dialog methods";

pub(in crate::app) type Shared = Rc<RefCell<Window>>;

/// A dialog, open or not.
pub(in crate::app) struct Window {
    /// Tells it apart from others on the screen.
    number: u64,
    title: String,
    has_title: bool,
    resizeable: bool,
    /// Which sides may move when it changes its size to fit its contents.
    autofit: i32,
    widgets: Vec<Widget>,
    rows: Vec<Row>,
    ids: BTreeMap<String, Target>,
    building: Building,
    /// The button that was pressed last.
    last_button: Option<usize>,
    pub(super) open: Option<Opened>,
    corner: Option<Pos2>,
    /// If it is not that of the contents.
    size: [Option<f32>; 2],
    /// As it was last on the screen.
    shown_size: Option<Vec2>,
    /// What gets the keys next, and whether something in it has them.
    wants_focus: Option<usize>,
    has_focus: bool,
    /// Whether Enter was pressed, and nothing else had a use for it.
    entered: bool,
}

/// How a dialog is shown.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Opened {
    /// Whether nothing else can be used meanwhile.
    pub(super) is_modal: bool,
    /// Only a list of what can be chosen.
    is_menu: bool,
    /// Whether the canvas can be moved behind it.
    moves_canvas: bool,
}

/// Where the next widget goes.
#[derive(Default)]
struct Building {
    last: Option<&'static str>,
    same_row: bool,
    always_same_row: bool,
    always_new_row: bool,
    /// Whether there is a row to go on with.
    has_row: bool,
    radio_group: usize,
    /// The widget with the tabs that are being made.
    tabs: Option<usize>,
}

/// What an id is about.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Target {
    Widget(usize),
    Tab(usize, usize),
}

struct Widget {
    id: String,
    /// With where it goes.
    label: Option<(String, i32)>,
    kind: Kind,
    enabled: bool,
    visible: bool,
    /// Whether it gets the keys at first, or Enter if it is a button.
    focus: bool,
    /// Whether it takes the space that is left in its row.
    grows: bool,
    /// Which events have a function.
    handles: Vec<&'static str>,
}

#[derive(Default)]
struct Row {
    /// Without room for labels.
    is_whole: bool,
    /// Whether it takes space that is left below.
    grows: bool,
    /// Whether everything in it has the same width.
    is_even: bool,
    widgets: Vec<usize>,
}

/// What can be pressed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Press {
    Button,
    Check,
    /// With the number of its group, of which only one is on.
    Radio(usize),
    Item,
}

struct Tab {
    id: String,
    text: String,
    rows: Vec<Row>,
    enabled: bool,
    visible: bool,
    handles: bool,
}

enum Kind {
    Separator(String),
    Label(String),
    Press { style: Press, text: String, key: Option<char>, on: bool },
    Entry { text: String, hint: String },
    Number { text: String, decimals: usize },
    /// `moved` is whether nothing was told yet about letting it go.
    Slider { least: i32, most: i32, value: i32, moved: bool },
    List { options: Vec<String>, chosen: Option<usize> },
    Color { color: Color, picker: Box<ColorPicker> },
    Shades { colors: Vec<Color>, sorts: bool, hot: Option<usize>, held: Option<usize> },
    File(File),
    Canvas(Box<Canvas>),
    Tabs { tabs: Vec<Tab>, chosen: usize, align: i32 },
}

struct File {
    title: String,
    path: String,
    /// Extensions, without the dot.
    types: Vec<String>,
    saves: bool,
    has_entry: bool,
}

impl Kind {
    /// Widgets of the same kind share a row.
    fn name(&self) -> &'static str {
        match self {
            Self::Separator(_) => "separator",
            Self::Label(_) => "label",
            Self::Press { style: Press::Button, .. } => "button",
            Self::Press { style: Press::Check, .. } => "check",
            Self::Press { style: Press::Radio(_), .. } => "radio",
            Self::Press { style: Press::Item, .. } => "item",
            // Numbers are typed too.
            Self::Entry { .. } | Self::Number { .. } => "entry",
            Self::Slider { .. } => "slider",
            Self::List { .. } => "list",
            Self::Color { .. } => "color",
            Self::Shades { .. } => "shades",
            Self::File(_) => "file",
            Self::Canvas(_) => "canvas",
            Self::Tabs { .. } => "tabs",
        }
    }
}

/// Something that a script may have a function for.
pub(super) struct Event {
    /// The dialog or timer that the function belongs to.
    pub(super) owner: AnyUserData,
    /// The dialog, which has to be open still.
    pub(super) window: Option<Shared>,
    pub(super) name: String,
    pub(super) facts: Facts,
    /// If it was a key, which others may have a use for afterwards.
    pub(super) key: Option<Key>,
}

/// What there is to know about an event, by name.
pub(super) type Facts = Vec<(&'static str, Fact)>;

/// A part of what there is to know about an event.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum Fact {
    Yes(bool),
    Whole(i64),
    Number(f64),
    Text(String),
    Color(Color),
}

impl IntoLua for Fact {
    fn into_lua(self, lua: &Lua) -> mlua::Result<Value> {
        match self {
            Self::Yes(yes) => Ok(Value::Boolean(yes)),
            Self::Whole(number) => Ok(Value::Integer(number)),
            Self::Number(number) => Ok(Value::Number(number)),
            Self::Text(text) => text.into_lua(lua),
            Self::Color(color) => color.into_lua(lua),
        }
    }
}

/// An open dialog, which Lua keeps for as long as that is there.
#[derive(Clone)]
pub(in crate::app) struct Open {
    pub(super) window: Shared,
    pub(super) owner: AnyUserData,
}

impl Window {
    fn new(title: String) -> Self {
        thread_local! {
            static MADE: Cell<u64> = const { Cell::new(0) };
        }
        Self {
            number: MADE.replace(MADE.get() + 1),
            title,
            has_title: true,
            resizeable: true,
            autofit: LEFT | TOP,
            widgets: Vec::new(),
            rows: Vec::new(),
            ids: BTreeMap::new(),
            building: Building::default(),
            last_button: None,
            open: None,
            corner: None,
            size: [None; 2],
            shown_size: None,
            wants_focus: None,
            has_focus: false,
            entered: false,
        }
    }

    /// Adds a widget where it belongs. Those of the same kind follow each other in a
    /// row, unless they have a label.
    fn place(&mut self, index: usize) {
        let widget = &self.widgets[index];
        let (kind, has_label) = (widget.kind.name(), widget.label.is_some());
        let row = Row {
            is_whole: kind == "tabs" || (kind == "separator" && !has_label),
            grows: matches!(&widget.kind, Kind::Canvas(canvas) if canvas.grows),
            is_even: kind == "button",
            widgets: Vec::new(),
        };
        let building = &mut self.building;
        if building.same_row && kind != "separator" && building.last != Some("separator") {
            building.last = Some(kind);
        } else if building.last != Some(kind) || building.always_new_row || kind == "separator" {
            building.last = Some(kind);
            building.has_row = false;
        }
        building.same_row = building.always_same_row;
        let starts = !std::mem::replace(&mut building.has_row, true) || has_label;
        let rows = match building.tabs.map(|tabs| &mut self.widgets[tabs].kind) {
            Some(Kind::Tabs { tabs, .. }) => tabs.last_mut().map(|tab| &mut tab.rows),
            _ => None,
        };
        let rows = rows.unwrap_or(&mut self.rows);
        if starts || rows.is_empty() {
            rows.push(row);
        }
        if let Some(row) = rows.last_mut() {
            row.widgets.push(index);
        }
    }

    /// Turns something on or off, and the others of its group off.
    fn select(&mut self, index: usize, to: bool) {
        let Kind::Press { style, on, .. } = &mut self.widgets[index].kind else {
            return;
        };
        *on = to;
        let Press::Radio(group) = *style else {
            return;
        };
        for (other, widget) in self.widgets.iter_mut().enumerate() {
            if let Kind::Press { style: Press::Radio(its), on, .. } = &mut widget.kind {
                *on &= !to || other == index || *its != group;
            }
        }
    }

    /// Whether something in a menu, a tab and so on may be used.
    fn is_usable(&self, index: usize) -> bool {
        self.widgets[index].enabled && self.widgets[index].visible
    }
}

impl Widget {
    /// What it is called, for those who can't see it.
    fn name(&self) -> &str {
        match &self.label {
            Some((label, _)) if !label.is_empty() => label.trim_end_matches(':'),
            _ if !self.id.is_empty() => &self.id,
            _ => match self.kind {
                Kind::Press { .. } => "Button",
                Kind::Number { .. } => "Number",
                Kind::Slider { .. } => "Slider",
                Kind::List { .. } => "List",
                Kind::Color { .. } => "Color",
                Kind::Shades { .. } => "Colors",
                Kind::File(_) => "File",
                Kind::Canvas(_) => "Canvas",
                _ => "Text",
            },
        }
    }
}

/// A table that a function was given, or nothing.
struct Options(Option<Table>);

impl Options {
    fn of(value: &Value) -> Self {
        Self(value.as_table().cloned())
    }

    fn get(&self, name: &str) -> mlua::Result<Value> {
        self.0.as_ref().map_or(Ok(Value::Nil), |table| table.get(name))
    }

    fn text(&self, name: &str) -> mlua::Result<Option<String>> {
        Ok(text_of(&self.get(name)?))
    }

    /// `None` if it is not there.
    fn flag(&self, name: &str) -> mlua::Result<Option<bool>> {
        Ok(match self.get(name)? {
            Value::Nil => None,
            value => Some(truth(&value)),
        })
    }

    fn whole(&self, name: &str) -> mlua::Result<Option<i32>> {
        Ok(match self.get(name)? {
            Value::Nil => None,
            value => Some(whole(&value).unwrap_or(0)),
        })
    }

    fn texts(&self, name: &str) -> mlua::Result<Option<Vec<String>>> {
        let Value::Table(list) = self.get(name)? else {
            return Ok(None);
        };
        let mut texts = Vec::new();
        for pair in list.pairs::<Value, Value>() {
            texts.extend(text_of(&pair?.1));
        }
        Ok(Some(texts))
    }

    fn color(&self, name: &str, lua: &Lua) -> mlua::Result<Option<Color>> {
        Ok(match self.get(name)? {
            Value::Nil => None,
            value => Some(color_of(value, lua)),
        })
    }

    fn colors(&self, name: &str, lua: &Lua) -> mlua::Result<Option<Vec<Color>>> {
        match self.get(name)? {
            Value::Nil => Ok(None),
            value => colors_of(&value, lua).map(Some),
        }
    }
}

fn color_of(value: Value, lua: &Lua) -> Color {
    Color::of(&MultiValue::from_vec(vec![value]), lua).unwrap_or_default()
}

fn colors_of(value: &Value, lua: &Lua) -> mlua::Result<Vec<Color>> {
    let mut colors = Vec::new();
    if let Value::Table(list) = value {
        for pair in list.pairs::<Value, Value>() {
            colors.push(color_of(pair?.1, lua));
        }
    }
    Ok(colors)
}

/// Texts and numbers.
fn text_of(value: &Value) -> Option<String> {
    match value {
        Value::String(text) => Some(text.to_string_lossy()),
        Value::Integer(_) | Value::Number(_) => value.to_string().ok(),
        _ => None,
    }
}

fn number_of(value: &Value) -> f64 {
    let number = match value {
        Value::Integer(number) => *number as f64,
        Value::Number(number) => *number,
        Value::String(text) => text.to_str().ok().and_then(|text| text.trim().parse().ok()).unwrap_or(0.0),
        _ => 0.0,
    };
    if number.is_finite() { number } else { 0.0 }
}

/// Takes out the `&` in front of the letter that presses it together with Alt.
fn with_key(text: &str) -> (String, Option<char>) {
    let (mut plain, mut key) = (String::new(), None);
    let mut letters = text.chars();
    while let Some(letter) = letters.next() {
        if letter != '&' {
            plain.push(letter);
            continue;
        }
        let Some(next) = letters.next() else { break };
        if next.is_whitespace() {
            plain.push('&');
        } else if next != '&' {
            key = next.to_lowercase().next();
        }
        plain.push(next);
    }
    (plain, key)
}

/// The number that was typed, which can be a formula. If it is none, whatever it
/// starts with counts.
fn typed(text: &str) -> f64 {
    let plain = || text.trim().parse::<f64>().ok().filter(|number| number.is_finite());
    plain().or_else(|| calculate(text).ok()).unwrap_or_else(|| {
        let text = text.trim_start();
        let digits = text.char_indices().take_while(|(at, letter)| letter.is_ascii_digit() || (*at == 0 && "+-".contains(*letter)));
        digits.last().and_then(|(at, _)| text[..=at].parse().ok()).unwrap_or(0.0)
    })
}

/// How a number is written in a field.
fn written(number: f64, decimals: usize) -> String {
    if decimals == 0 { format!("{}", number as i32) } else { format!("{number:.decimals$}") }
}

/// Where a file field starts, like the sprite.
fn start_folder() -> mlua::Result<String> {
    host::with(|app| {
        let folder = match (&app.project.path, app.project.is_unused()) {
            (Some(path), _) => path.parent().map(Path::to_owned),
            (None, true) => std::env::current_dir().ok(),
            (None, false) => None,
        };
        Ok(folder.unwrap_or_default().to_string_lossy().into_owned())
    })
}

impl File {
    fn read(options: &Options) -> mlua::Result<Self> {
        let saves = options.flag("save")? == Some(true);
        let types = options.texts("filetypes")?.unwrap_or_default();
        let mut name = PathBuf::from(options.text("filename")?.unwrap_or_default());
        if let Some(first) = types.first().filter(|_| !name.as_os_str().is_empty() && name.extension().is_none()) {
            name.set_extension(first);
        }
        let mut folder = options.text("basepath")?.unwrap_or_default();
        if folder.is_empty() {
            folder = name.parent().unwrap_or(Path::new("")).to_string_lossy().into_owned();
        }
        if folder.is_empty() {
            folder = start_folder()?;
        }
        let name = name.file_name().unwrap_or_default().to_string_lossy();
        let path = match folder.as_str() {
            "" => name.into_owned(),
            // Which ends with a line if there is no name.
            folder => Path::new(folder).join(&*name).to_string_lossy().into_owned(),
        };
        let title = options.text("title")?.unwrap_or_else(|| if saves { "Save File" } else { "Open File" }.to_owned());
        let types = types.iter().map(|kind| kind.trim_start_matches('.').to_owned()).collect();
        Ok(Self { title, path, types, saves, has_entry: options.flag("entry")?.is_some() })
    }

    fn name(&self) -> &str {
        self.path.rsplit(std::path::is_separator).next().unwrap_or_default()
    }
}

/// What scripts have of a dialog.
pub(super) struct DialogRef(pub(super) Shared);

/// The functions of a dialog, in a table that belongs to it.
pub(super) fn functions(lua: &Lua, dialog: &AnyUserData) -> mlua::Result<Table> {
    if let Value::Table(table) = dialog.user_value()? {
        return Ok(table);
    }
    let table = lua.create_table()?;
    dialog.set_user_value(&table)?;
    Ok(table)
}

fn shared(dialog: &AnyUserData) -> mlua::Result<Shared> {
    Ok(Rc::clone(&dialog.borrow::<DialogRef>()?.0))
}

fn new_dialog(lua: &Lua, values: &Value) -> mlua::Result<AnyUserData> {
    let options = Options::of(values);
    let title = text_of(values).or(options.text("title")?).unwrap_or_else(|| "Script".to_owned());
    let mut window = Window::new(title);
    window.has_title = options.flag("notitlebar")? != Some(true);
    window.resizeable = options.flag("resizeable")? != Some(false);
    if let Some(sides) = options.whole("autofit")? {
        window.set_autofit(sides);
    }
    let dialog = lua.create_userdata(DialogRef(Rc::new(RefCell::new(window))))?;
    let functions = functions(lua, &dialog)?;
    for name in ["onclose", "onresize"] {
        if let function @ Value::Function(_) = options.get(name)? {
            functions.raw_set(name, function)?;
        }
    }
    Ok(dialog)
}

/// Adds a widget with what all of them have. It is not in a row yet.
fn add_widget(lua: &Lua, dialog: &AnyUserData, options: &Options, kind: Kind, events: &[&'static str]) -> mlua::Result<usize> {
    let label = match options.text("label")? {
        Some(label) => {
            let align = options.whole("labelalign")?.map_or(0, |align| align & SIDES);
            Some((label, if align == 0 { LEFT | CENTER } else { align }))
        }
        None => None,
    };
    let mut widget = Widget {
        id: match options.get("id")? {
            Value::String(id) => id.to_string_lossy(),
            _ => String::new(),
        },
        label,
        kind,
        enabled: options.flag("enabled")?.unwrap_or(true),
        visible: options.flag("visible")?.unwrap_or(true),
        focus: options.flag("focus")? == Some(true),
        grows: options.flag("hexpand")?.unwrap_or(true),
        handles: Vec::new(),
    };
    let mut found = Vec::new();
    for name in events {
        if let function @ Value::Function(_) = options.get(name)? {
            widget.handles.push(name);
            found.push((name, function));
        }
    }
    let window = shared(dialog)?;
    let index = window.borrow().widgets.len();
    let functions = functions(lua, dialog)?;
    for (name, function) in found {
        functions.raw_set(format!("{index}.{name}"), function)?;
    }
    let mut window = window.borrow_mut();
    if !widget.id.is_empty() {
        window.ids.insert(widget.id.clone(), Target::Widget(index));
    }
    window.widgets.push(widget);
    Ok(index)
}

fn add(lua: &Lua, dialog: &AnyUserData, options: &Options, kind: Kind, events: &[&'static str]) -> mlua::Result<()> {
    let index = add_widget(lua, dialog, options, kind, events)?;
    shared(dialog)?.borrow_mut().place(index);
    Ok(())
}

/// Buttons and the like.
fn press(lua: &Lua, dialog: &AnyUserData, options: &Options, style: Press) -> mlua::Result<()> {
    let (text, key) = with_key(&options.text("text")?.unwrap_or_default());
    let on = options.flag("selected")? == Some(true);
    let index = add_widget(lua, dialog, options, Kind::Press { style, text, key, on }, &["onclick"])?;
    let window = shared(dialog)?;
    let mut window = window.borrow_mut();
    window.place(index);
    if on {
        window.select(index, true);
    }
    Ok(())
}

fn radio(lua: &Lua, dialog: &AnyUserData, options: &Options) -> mlua::Result<()> {
    let has_label = matches!(options.get("label")?, Value::String(_));
    let group = {
        let window = shared(dialog)?;
        let group = &mut window.borrow_mut().building.radio_group;
        *group += usize::from(*group == 0 || has_label);
        *group
    };
    press(lua, dialog, options, Press::Radio(group))
}

/// Starts another tab, for what is added next.
fn tab(lua: &Lua, dialog: &AnyUserData, options: &Options) -> mlua::Result<()> {
    let text = options.text("text")?.unwrap_or_default();
    let id = options.text("id")?.unwrap_or_default();
    let (enabled, visible) = (options.flag("enabled")?.unwrap_or(true), options.flag("visible")?.unwrap_or(true));
    let onclick = options.get("onclick")?;
    let window = shared(dialog)?;
    let at = window.borrow().building.tabs;
    let at = match at {
        Some(at) => at,
        None => {
            let kind = Kind::Tabs { tabs: Vec::new(), chosen: 0, align: CENTER };
            add_widget(lua, dialog, &Options(None), kind, &[])?
        }
    };
    let functions = functions(lua, dialog)?;
    let mut window = window.borrow_mut();
    window.building.tabs = Some(at);
    window.building.has_row = false;
    let Kind::Tabs { tabs, .. } = &mut window.widgets[at].kind else {
        return Ok(());
    };
    let place = tabs.len();
    let handles = onclick.is_function();
    // Without an id, the text is the id, but it can't be changed by that.
    let known = if id.is_empty() { text.clone() } else { id.clone() };
    tabs.push(Tab { id: known, text, rows: Vec::new(), enabled, visible, handles });
    if !id.is_empty() {
        window.ids.insert(id, Target::Tab(at, place));
    }
    drop(window);
    if handles {
        functions.raw_set(format!("{at}.onclick.{place}"), onclick)?;
    }
    Ok(())
}

/// Adds the tabs that were made.
fn end_tabs(lua: &Lua, dialog: &AnyUserData, options: &Options) -> mlua::Result<()> {
    let window = shared(dialog)?;
    let Some(at) = window.borrow().building.tabs else {
        return Ok(());
    };
    // What all widgets have, for the one that is there already.
    let extra = add_widget(lua, dialog, options, Kind::Label(String::new()), &["onchange"])?;
    let selected = options.get("selected")?;
    let sides = options.whole("align")?.map_or(0, |align| align & SIDES);
    let functions = functions(lua, dialog)?;
    let onchange: Value = functions.raw_get(format!("{extra}.onchange"))?;
    functions.raw_set(format!("{extra}.onchange"), Value::Nil)?;
    functions.raw_set(format!("{at}.onchange"), onchange)?;

    let mut window = window.borrow_mut();
    window.building.tabs = None;
    window.building.has_row = false;
    let Some(widget) = window.widgets.pop() else {
        return Ok(());
    };
    if !widget.id.is_empty() {
        window.ids.insert(widget.id.clone(), Target::Widget(at));
    }
    let made = std::mem::replace(&mut window.widgets[at], widget);
    window.widgets[at].kind = made.kind;
    if let Kind::Tabs { tabs, chosen, align } = &mut window.widgets[at].kind {
        if sides != 0 {
            *align = sides;
        }
        *chosen = match &selected {
            Value::String(name) => {
                let name = name.to_string_lossy();
                let find = |of: fn(&Tab) -> &str| tabs.iter().position(|tab| of(tab) == name);
                find(|tab| &tab.id).or_else(|| find(|tab| &tab.text)).unwrap_or(0)
            }
            Value::Nil => 0,
            number => whole(number).map_or(0, |number| (number.max(1) as usize).min(tabs.len()) - 1),
        };
    }
    window.place(at);
    Ok(())
}

/// Does what a method of that name is for: adding something.
fn build(lua: &Lua, dialog: &AnyUserData, name: &str, values: &Value) -> mlua::Result<()> {
    let options = &Options::of(values);
    let kind = match name {
        "button" => return press(lua, dialog, options, Press::Button),
        "check" => return press(lua, dialog, options, Press::Check),
        "menuItem" => return press(lua, dialog, options, Press::Item),
        "radio" => return radio(lua, dialog, options),
        "tab" => return tab(lua, dialog, options),
        "endtabs" => return end_tabs(lua, dialog, options),
        "separator" => Kind::Separator(text_of(values).or(options.text("text")?).unwrap_or_default()),
        "label" => Kind::Label(options.text("text")?.unwrap_or_default()),
        "entry" => Kind::Entry {
            text: cut(options.text("text")?.unwrap_or_default()),
            hint: options.text("placeholder")?.unwrap_or_default(),
        },
        "number" => Kind::Number {
            text: cut(options.text("text")?.unwrap_or_default()),
            decimals: decimals(options.whole("decimals")?.unwrap_or(0)),
        },
        "slider" => {
            let (least, most) = (options.whole("min")?.unwrap_or(0), options.whole("max")?.unwrap_or(100));
            let mut kind = Kind::Slider { least, most, value: 0, moved: false };
            kind.slide(None, None, options.whole("value")?.or(Some(100)));
            kind
        }
        "combobox" => {
            let list = options.texts("options")?.unwrap_or_default();
            let wanted = options.text("option")?;
            let chosen = list.iter().position(|option| Some(option) == wanted.as_ref()).or((!list.is_empty()).then_some(0));
            Kind::List { options: list, chosen }
        }
        "color" => Kind::Color { color: options.color("color", lua)?.unwrap_or_default(), picker: Box::default() },
        "shades" => Kind::Shades {
            colors: options.colors("colors", lua)?.unwrap_or_default(),
            sorts: options.text("mode")?.is_some_and(|mode| mode.eq_ignore_ascii_case("sort")),
            hot: None,
            held: None,
        },
        "file" => Kind::File(File::read(options)?),
        _ => Kind::Canvas(Box::new(Canvas::new(
            options.whole("width")?.unwrap_or(0),
            options.whole("height")?.unwrap_or(0),
            options.flag("vexpand")?.unwrap_or(true),
        ))),
    };
    let events: &[_] = match &kind {
        Kind::Slider { .. } => &["onchange", "onrelease"],
        Kind::Shades { .. } => &["onclick"],
        Kind::Canvas(_) => &canvas::EVENTS,
        Kind::Separator(_) | Kind::Label(_) => &[],
        _ => &["onchange"],
    };
    add(lua, dialog, options, kind, events)
}

/// No more than there is room for in a field.
fn cut(text: String) -> String {
    if text.len() > MOST_LETTERS { text.chars().take(MOST_LETTERS).collect() } else { text }
}

fn decimals(number: i32) -> usize {
    number.clamp(0, 15) as usize
}

impl Kind {
    /// Changes the range or value of a slider.
    fn slide(&mut self, low: Option<i32>, high: Option<i32>, to: Option<i32>) {
        if let Self::Slider { least, most, value, .. } = self {
            (*least, *most) = (low.unwrap_or(*least), high.unwrap_or(*most));
            *value = to.unwrap_or(*value).clamp((*least).min(*most), (*least).max(*most));
        }
    }

    /// Chooses another option, if there is one like that. Returns whether that is a
    /// change.
    fn choose(&mut self, option: &str) -> bool {
        let Self::List { options, chosen } = self else {
            return false;
        };
        let found = options.iter().position(|other| other == option);
        let changes = found.is_some() && found != *chosen;
        *chosen = found.or(*chosen);
        changes
    }

    /// Another color or file. Returns whether that is a change.
    fn set_color(&mut self, to: Color) -> bool {
        let Self::Color { color, .. } = self else {
            return false;
        };
        std::mem::replace(color, to) != to
    }

    fn set_file(&mut self, to: String) -> bool {
        let Self::File(File { path, .. }) = self else {
            return false;
        };
        let changes = *path != to;
        *path = to;
        changes
    }

    /// What it has for a script. `None` if there is never anything.
    fn value(&self) -> Option<Data> {
        Some(match self {
            Self::Separator(_) => return None,
            Self::Label(text) | Self::Entry { text, .. } => Data::One(Fact::Text(text.clone())),
            Self::Press { on, .. } => Data::One(Fact::Yes(*on)),
            Self::Number { text, decimals: 0 } => Data::One(Fact::Whole((typed(text) as i32).into())),
            Self::Number { text, .. } => Data::One(Fact::Number(typed(text))),
            Self::Slider { value, .. } => Data::One(Fact::Whole((*value).into())),
            Self::List { options, chosen } => Data::One(Fact::Text(options.get((*chosen)?)?.clone())),
            Self::Color { color, .. } => Data::One(Fact::Color(*color)),
            Self::Shades { colors, sorts: true, .. } => Data::Colors(colors.clone()),
            Self::Shades { colors, hot, .. } => Data::One(Fact::Color(*colors.get((*hot)?)?)),
            Self::File(file) => Data::One(Fact::Text(file.path.clone())),
            Self::Canvas(_) => return None,
            Self::Tabs { tabs, chosen, .. } => Data::One(Fact::Text(tabs.get(*chosen)?.id.clone())),
        })
    }
}

enum Data {
    One(Fact),
    Colors(Vec<Color>),
}

fn data(lua: &Lua, dialog: &AnyUserData) -> mlua::Result<Table> {
    let window = shared(dialog)?;
    let values: Vec<_> = {
        let window = window.borrow();
        let value = |target: &Target| match target {
            Target::Tab(..) => None,
            Target::Widget(index) if window.last_button == Some(*index) => Some(Data::One(Fact::Yes(true))),
            Target::Widget(index) => window.widgets[*index].kind.value(),
        };
        window.ids.iter().filter_map(|(id, target)| Some((id.clone(), value(target)?))).collect()
    };
    let table = lua.create_table()?;
    for (id, value) in values {
        match value {
            Data::One(fact) => table.raw_set(id, fact)?,
            Data::Colors(colors) => table.raw_set(id, colors)?,
        }
    }
    Ok(table)
}

fn set_data(lua: &Lua, dialog: &AnyUserData, values: &Value) -> mlua::Result<()> {
    let Value::Table(table) = values else {
        return Ok(());
    };
    let window = shared(dialog)?;
    let ids: Vec<_> = window.borrow().ids.iter().map(|(id, target)| (id.clone(), *target)).collect();
    for (id, target) in ids {
        let Target::Widget(index) = target else {
            continue;
        };
        let value: Value = table.get(id)?;
        let color = color_of(value.clone(), lua);
        let colors = colors_of(&value, lua)?;
        let mut window = window.borrow_mut();
        let text = text_of(&value);
        let mut changes = false;
        match &mut window.widgets[index].kind {
            Kind::Separator(_) | Kind::Canvas(_) => {}
            Kind::Press { style: Press::Item, .. } => {}
            Kind::Press { .. } => window.select(index, truth(&value)),
            Kind::Label(old) | Kind::Entry { text: old, .. } => *old = text.map_or(std::mem::take(old), cut),
            Kind::Number { text, decimals } => *text = written(number_of(&value), *decimals),
            kind @ Kind::Slider { .. } => kind.slide(None, None, Some(whole(&value).unwrap_or(0))),
            kind @ Kind::List { .. } => changes = text.is_some_and(|text| kind.choose(&text)),
            kind @ Kind::Color { .. } => changes = kind.set_color(color),
            Kind::Shades { colors: old, sorts: true, .. } => *old = colors,
            Kind::Shades { .. } => {}
            kind @ Kind::File(_) => changes = text.is_some_and(|text| kind.set_file(text)),
            Kind::Tabs { tabs, chosen, .. } => {
                let found = match &value {
                    Value::String(id) => tabs.iter().position(|tab| tab.id == id.to_string_lossy()),
                    number => whole(number).and_then(|number| usize::try_from(i64::from(number) - 1).ok()),
                };
                *chosen = found.filter(|index| *index < tabs.len()).unwrap_or(*chosen);
            }
        }
        drop(window);
        if changes {
            tell_change(dialog, index)?;
        }
    }
    Ok(())
}

/// Has the function run that is for changes of a widget.
fn tell_change(dialog: &AnyUserData, index: usize) -> mlua::Result<()> {
    let window = shared(dialog)?;
    let facts = {
        let widget = &window.borrow().widgets[index];
        if !widget.handles.contains(&"onchange") {
            return Ok(());
        }
        match &widget.kind {
            Kind::Color { color, .. } => vec![("color", Fact::Color(*color))],
            _ => Vec::new(),
        }
    };
    let event = Event { owner: dialog.clone(), window: Some(window), name: format!("{index}.onchange"), facts, key: None };
    host::with(|app| {
        app.scripts.events.push_back(event);
        Ok(())
    })
}

fn modify(lua: &Lua, dialog: &AnyUserData, values: &Value) -> mlua::Result<()> {
    let options = Options::of(values);
    if options.0.is_none() {
        return Ok(());
    }
    let window = shared(dialog)?;
    let text = options.text("text")?;
    let Some(id) = options.text("id")? else {
        if let Some(title) = options.text("title")?.or(text) {
            window.borrow_mut().title = title;
            window.borrow_mut().fit();
        }
        return Ok(());
    };
    let Some(target) = window.borrow().ids.get(&id).copied() else {
        return Err(mlua::Error::runtime(format!("Given id=\"{id}\" in Dialog:modify{{}} not found in dialog")));
    };
    let (enabled, visible) = (options.flag("enabled")?, options.flag("visible")?);
    let index = match target {
        Target::Widget(index) => index,
        Target::Tab(index, tab) => {
            let mut window = window.borrow_mut();
            if let Kind::Tabs { tabs, .. } = &mut window.widgets[index].kind {
                let tab = &mut tabs[tab];
                tab.enabled = enabled.unwrap_or(tab.enabled);
                tab.visible = visible.unwrap_or(tab.visible);
                tab.text = text.unwrap_or(std::mem::take(&mut tab.text));
            }
            window.fit();
            return Ok(());
        }
    };
    let (label, focus, selected) = (options.text("label")?, options.flag("focus")? == Some(true), options.flag("selected")?);
    let places = options.whole("decimals")?;
    let [least, most, value] = [options.whole("min")?, options.whole("max")?, options.whole("value")?];
    let (list, option) = (options.texts("options")?, options.text("option")?);
    let (color, colors) = (options.color("color", lua)?, options.colors("colors", lua)?);
    let file = options.text("filename")?;
    let cursor = options.whole("mouseCursor")?.or(options.whole("mousecursor")?);

    let mut changes = false;
    {
        let mut window = window.borrow_mut();
        let fits = visible.is_some() || text.is_some() || label.is_some() || focus;
        let widget = &mut window.widgets[index];
        widget.enabled = enabled.unwrap_or(widget.enabled);
        widget.visible = visible.unwrap_or(widget.visible);
        if let (Some(label), Some((old, _))) = (label, &mut widget.label) {
            *old = label;
        }
        if let Some(text) = text {
            match &mut widget.kind {
                Kind::Separator(old) | Kind::Label(old) => *old = text,
                Kind::Press { text: old, key, style, .. } => {
                    let (plain, letter) = with_key(&text);
                    (*old, *key) = if *style == Press::Button { (plain, letter) } else { (text, *key) };
                }
                Kind::Entry { text: old, .. } | Kind::Number { text: old, .. } => *old = cut(text),
                _ => {}
            }
        }
        if let (Some(places), Kind::Number { decimals: old, .. }) = (places, &mut widget.kind) {
            *old = decimals(places);
        }
        widget.kind.slide(least, most, value);
        if let (Some(list), Kind::List { options, chosen }) = (list, &mut widget.kind) {
            let first = (!list.is_empty()).then_some(0);
            changes |= first.is_some() && *chosen != first;
            (*options, *chosen) = (list, first);
        }
        changes |= option.is_some_and(|option| widget.kind.choose(&option));
        changes |= color.is_some_and(|color| widget.kind.set_color(color));
        changes |= file.is_some_and(|file| widget.kind.set_file(file));
        match (&mut widget.kind, colors, cursor) {
            (Kind::Shades { colors: old, .. }, Some(colors), _) => *old = colors,
            (Kind::Canvas(canvas), _, Some(cursor)) => canvas.cursor = cursor,
            _ => {}
        }
        if let Some(selected) = selected {
            window.select(index, selected);
        }
        if focus {
            window.wants_focus = Some(index);
        }
        if fits {
            window.fit();
        }
    }
    if changes { tell_change(dialog, index) } else { Ok(()) }
}

impl Window {
    /// Only takes sides that there are, or none.
    fn set_autofit(&mut self, sides: i32) {
        if sides == 0 || sides & (LEFT | RIGHT | TOP | BOTTOM) != 0 {
            self.autofit = sides;
        }
    }

    /// Whether the width and the height may follow the contents. If both sides are
    /// to stay, they can't.
    fn may_fit(&self) -> [bool; 2] {
        let has = |side: i32| self.autofit & side != 0;
        [has(LEFT) != has(RIGHT), has(TOP) != has(BOTTOM)]
    }

    /// Follows the size of the contents again, after a change of those.
    fn fit(&mut self) {
        let may_fit = self.may_fit();
        for (size, may) in self.size.iter_mut().zip(may_fit) {
            if may {
                *size = None;
            }
        }
    }
}

/// Shows a dialog. Returns what to wait for, if the script has to.
fn show(lua: &Lua, dialog: &AnyUserData, values: &Value, is_menu: bool) -> mlua::Result<Option<Request>> {
    let options = Options::of(values);
    let is_modal = is_menu || options.get("wait")? != Value::Boolean(false);
    let bounds = match options.get("bounds")? {
        Value::Nil => Bounds::default(),
        value => Rectangle::of(&MultiValue::from_vec(vec![value]), lua)?.0,
    };
    let at = match options.get("position")? {
        Value::Nil => None,
        value => Some(Point::of(&MultiValue::from_vec(vec![value]), lua)?),
    };
    let moves_canvas = options.get("hand")? == Value::Boolean(true);
    let shared = shared(dialog)?;
    host::with(|app| {
        let mut window = shared.borrow_mut();
        if is_menu {
            let pointer = app.ctx.input(|i| i.pointer.latest_pos()).unwrap_or_default();
            window.corner = Some(at.map_or(pointer, |at| pos2(at.x as f32, at.y as f32)));
            window.size = [None; 2];
        } else if !bounds.is_empty() {
            window.set_bounds(bounds);
        }
        // Buttons only get Enter.
        let is_typed = |widget: &&Widget| matches!(widget.kind, Kind::Entry { .. } | Kind::Number { .. });
        let takes_keys = |widget: &&Widget| widget.focus && !matches!(widget.kind, Kind::Press { style: Press::Button, .. });
        let place = |suits: &dyn Fn(&&Widget) -> bool| window.widgets.iter().position(|widget| suits(&widget));
        let focus = place(&takes_keys).or_else(|| if is_modal && !is_menu { place(&is_typed) } else { None });
        window.wants_focus = focus;
        window.entered = false;
        window.open = Some(Opened { is_modal, is_menu, moves_canvas });
        drop(window);
        // It comes to the front if it is open already.
        app.scripts.windows.retain(|open| !Rc::ptr_eq(&open.window, &shared));
        app.scripts.windows.push(Open { window: Rc::clone(&shared), owner: dialog.clone() });
        app.ctx.request_repaint();
        Ok(())
    })?;
    Ok(is_modal.then_some(Request::Window(shared)))
}

impl Window {
    fn set_bounds(&mut self, bounds: Bounds) {
        self.corner = Some(pos2(bounds.x as f32, bounds.y as f32));
        self.size = [Some(bounds.width as f32), Some(bounds.height as f32)];
    }
}

/// Where a dialog is on the screen.
fn bounds(dialog: &AnyUserData) -> mlua::Result<Bounds> {
    let window = shared(dialog)?;
    host::with(|app| {
        let rect = window.borrow_mut().rect(&app.ctx);
        let [x, y, width, height] = [rect.min.x, rect.min.y, rect.width(), rect.height()].map(|number| number as i32);
        Ok(Bounds { x, y, width, height })
    })
}

impl UserData for DialogRef {
    fn add_fields<F: UserDataFields<Self>>(fields: &mut F) {
        fields.add_meta_field("__name", "Dialog");
        fields.add_field_function_get("data", |lua, dialog| data(lua, &dialog));
        fields.add_field_function_set("data", |lua, dialog, values: Value| set_data(lua, &dialog, &values));
        fields.add_field_function_get("bounds", |_, dialog| bounds(&dialog).map(Rectangle));
        fields.add_field_function_set("bounds", |_, dialog, to: Value| {
            let Some(to) = to.as_userdata().and_then(|data| data.borrow::<Rectangle>().ok().map(|to| to.0)) else {
                return Ok(());
            };
            if to != bounds(&dialog)? {
                shared(&dialog)?.borrow_mut().set_bounds(to);
            }
            Ok(())
        });
        fields.add_field_function_get("sizeHint", |_, dialog| {
            let window = shared(&dialog)?;
            let size = host::with(|app| {
                Ok(arrange::outer(&app.ctx, &window.borrow()))
            })?;
            Ok(Size { width: size.x as i32, height: size.y as i32 })
        });
        fields.add_field_method_get("autofit", |_, this| Ok(this.0.borrow().autofit));
        fields.add_field_method_set("autofit", |_, this, sides: Value| {
            this.0.borrow_mut().set_autofit(whole(&sides).unwrap_or(0));
            Ok(())
        });
    }

    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        // Those that call others are written in Lua.
        methods.add_meta_function(MetaMethod::Index, |lua, (_, name): (Value, Value)| {
            lua.named_registry_value::<Table>(METHODS)?.raw_get::<Value>(name)
        });
        for name in [
            "button", "check", "menuItem", "radio", "tab", "endtabs", "separator", "label", "entry", "number", "slider",
            "combobox", "color", "shades", "file", "canvas",
        ] {
            methods.add_function(name, move |lua, (dialog, options): (AnyUserData, Value)| {
                build(lua, &dialog, name, &options)?;
                Ok(dialog)
            });
        }
        methods.add_function("modify", |lua, (dialog, options): (AnyUserData, Value)| {
            modify(lua, &dialog, &options)?;
            Ok(dialog)
        });
        methods.add_function("newrow", |_, (dialog, options): (AnyUserData, Value)| {
            let always = Options::of(&options).flag("always")? == Some(true);
            {
                let window = shared(&dialog)?;
                let building = &mut window.borrow_mut().building;
                building.has_row = false;
                building.always_new_row = always;
                building.always_same_row &= !always;
            }
            Ok(dialog)
        });
        methods.add_function("samerow", |_, (dialog, options): (AnyUserData, Value)| {
            let always = Options::of(&options).flag("always")? == Some(true);
            {
                let window = shared(&dialog)?;
                let building = &mut window.borrow_mut().building;
                (building.same_row, building.always_same_row) = (true, always);
            }
            Ok(dialog)
        });
        methods.add_function("close", |_, dialog: AnyUserData| {
            let window = shared(&dialog)?;
            host::with(|app| {
                app.close_script_window(&window);
                Ok(())
            })?;
            Ok(dialog)
        });
    }
}

pub(super) fn install(lua: &Lua, host: &Table) -> mlua::Result<()> {
    let methods = lua.create_table()?;
    lua.set_named_registry_value(METHODS, &methods)?;
    host.set("dialog_methods", methods)?;
    host.set("functions", lua.create_function(|lua, owner: AnyUserData| functions(lua, &owner))?)?;
    host.set("show", lua.create_function(|lua, (dialog, options): (AnyUserData, Value)| show(lua, &dialog, &options, false))?)?;
    host.set("show_menu", lua.create_function(|lua, (dialog, options): (AnyUserData, Value)| show(lua, &dialog, &options, true))?)?;
    host.set("is_stopping", lua.create_function(|_, ()| host::with(|app| Ok(app.scripts.signals.stop.get())))?)?;
    host.set("pass_key", lua.create_function(|_, key: mlua::UserDataRef<Key>| {
        host::with(|app| {
            app.pass_script_key(&key);
            Ok(())
        })
    })?)?;
    canvas::install(lua, host)?;
    lua.load(include_str!("dialogs.lua")).set_name("=prelude").call::<()>(host)?;
    running::keep(lua, host)?;
    lua.globals().set("Dialog", lua.create_function(|lua, options: Value| {
        // Without a window there are no dialogs, which scripts check for.
        if host::with(|app| Ok(app.scripts.headless))? {
            return Ok(Value::Nil);
        }
        new_dialog(lua, &options).map(Value::UserData)
    })?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::App;

    /// What a script prints without a window.
    fn printed(source: &str) -> String {
        let mut app = App::new(&eframe::egui::Context::default());
        app.scripts.headless = true;
        app.run_lua(source);
        app.finish_scripts();
        app.scripts.lines.iter().map(|line| line.text.as_str()).collect::<Vec<_>>().join("\n")
    }

    #[test]
    fn without_a_window_there_are_no_dialogs() {
        let source = "print(Dialog(), Dialog{ title='T' }, Dialog 'T')
            app.tip('x') app.refresh()
            print(app.window, app.uiScale, app.theme.dimension.nothing, app.theme.color.text.alpha, app.theme.styleMetrics)";
        let text = printed(source);
        assert!(text.starts_with("nil\tnil\tnil\nnil\t1\t0\t255\tfunction"), "{text}");
    }

    #[test]
    fn letters_after_an_and_are_keys() {
        assert_eq!(with_key("&Save"), ("Save".to_owned(), Some('s')));
        assert_eq!(with_key("This && that & more"), ("This & that & more".to_owned(), None));
    }

    #[test]
    fn typed_numbers() {
        for (text, number) in [("12", 12.0), (" 1.5 ", 1.5), ("2*8", 16.0), ("-3px", -3.0), ("", 0.0), ("px", 0.0), ("inf", 0.0)] {
            assert_eq!(typed(text), number, "{text}");
        }
        assert_eq!((written(7.9, 0), written(1.0, 2)), ("7".to_owned(), "1.00".to_owned()));
    }
}
