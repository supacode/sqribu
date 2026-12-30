//! Lua scripts.
//!
//! Each run of a script, or of a function that a script has left behind, is a
//! coroutine. That way it can stop in the middle to let the window go on: when it
//! asks the user something (a [`Request`]), and when it takes long. Functions of
//! ours that call into Lua would be in the way of that, so those are written in Lua
//! themselves, in `prelude.lua`.

mod access;
mod app_object;
mod app_parts;
mod brushes;
mod cels;
mod clipboard;
mod code;
mod color;
mod color_space;
mod commands;
mod constants;
mod context;
mod debug;
mod debugging;
mod dialogs;
mod editor;
mod events;
mod file_system;
mod frames;
mod geometry;
mod host;
mod ids;
mod image_spec;
mod images;
mod inspect;
mod json;
mod layers;
mod looks;
mod notes;
mod palettes;
mod parts;
mod picture;
mod pictures;
mod pixel_color;
mod plugin;
mod preferences;
mod ranges;
mod saving;
mod selections;
mod site;
mod slices;
mod sprite_parts;
mod sprites;
mod stack;
mod surface;
mod system;
mod tags;
mod tilesets;
mod timers;
mod tips;
mod tools;
mod values;
mod web_socket;

use std::{
    cell::Cell,
    collections::VecDeque,
    path::PathBuf,
    rc::{Rc, Weak},
    time::Duration,
};

use eframe::egui::{Context, Id, Ui};
use mlua::{AnyUserData, Function, debug::DebugEvent, HookTriggers, IntoLuaMulti, Lua, LuaOptions, MetaMethod, MultiValue, StdLib, Table, Thread, UserData, UserDataMethods, Value, VmState};
use sprite_core::{StepGroup, step_name};
use web_time::Instant;

pub(super) use debugging::{Next, Why, short_name};
pub(super) use inspect::Row;
pub(super) use plugin::preferences_text;

use super::{App, Dialog, console::Console};
use crate::widgets::primary_button;

/// How long scripts run before the window gets its turn.
const SLICE: Duration = Duration::from_millis(80);
/// How long a function runs that a script has left behind until that is shown.
const QUIET: Duration = Duration::from_millis(500);
/// How many steps Lua makes until the time is looked at.
const STEPS: u32 = 5_000;
/// What scripts are told that had to end after a certain time.
pub(super) const TOO_LONG: &str = "This takes too long.";
/// How many lines the console keeps, and how many bytes.
const MOST_LINES: usize = 5_000;
const MOST_TEXT: usize = 4 << 20;

/// What a script asks the user. It goes on with the answer.
pub(super) enum Request {
    Alert(Alert),
    /// A dialog of its own, until that closes.
    Window(dialogs::Shared),
    /// A dialog of the app itself is open, or it waits for the clipboard.
    Dialog,
    /// Whether it may do something outside of the app.
    Access(Box<access::Ask>),
    /// What is on the clipboard, which the system is asked for.
    Clipboard,
}

impl UserData for Request {}

/// A text with buttons. The answer is which one was clicked, from 1 on, or 0.
pub(super) struct Alert {
    title: String,
    lines: Vec<String>,
    buttons: Vec<String>,
}

/// What a script has printed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Line {
    pub(super) text: String,
    pub(super) is_error: bool,
}

/// What the engine tells the running script.
#[derive(Default)]
struct Signals {
    stop: Cell<bool>,
    /// When it has to let others go on.
    until: Cell<Option<Instant>>,
    /// When it has to end, if nobody can wait for it.
    end: Cell<Option<Instant>>,
    /// Whether it does that now.
    on_break: Cell<bool>,
    /// Whether to do so as soon as possible, as something has happened that others
    /// want to hear of.
    tells: Cell<bool>,
    watch: debugging::Watch,
}

struct Run {
    title: String,
    thread: Thread,
    /// What it gets when it goes on.
    given: MultiValue,
    waits: Option<Request>,
    /// Whether it is a whole script, and not a function that one has left behind.
    /// What that returns is for whoever has started it.
    is_script: bool,
    /// The events that it was started for.
    chain: Vec<(events::About, events::Kind)>,
    /// Where the debugger stops it next.
    step: Option<debugging::Step>,
    /// Whether it was typed into the debugger.
    is_typed: bool,
}

impl Run {
    fn new(title: &str, thread: Thread, given: impl IntoLuaMulti, lua: &Lua) -> mlua::Result<Self> {
        Ok(Self { title: title.to_owned(), thread, given: given.into_lua_multi(lua)?, waits: None, is_script: false, chain: Vec::new(), step: None, is_typed: false })
    }

    fn lua(&self) -> Lua {
        self.thread.weak_lua().upgrade()
    }
}

#[derive(Default)]
pub(super) struct Scripts {
    lua: Option<Lua>,
    /// Those of scripts with a file, while there is a window.
    own_luas: Vec<(access::Owner, Lua)>,
    signals: Rc<Signals>,
    /// The one of the script that is running, or was last.
    running_lua: Option<Lua>,
    pub(super) access: access::Access,
    clipboard: clipboard::Clipboard,
    /// The one that is in the middle of something. No other one goes on before it
    /// has ended or asks for something.
    busy: Option<Run>,
    /// Those that wait for an answer. The last one has the dialog.
    asking: Vec<Run>,
    ready: VecDeque<Run>,
    /// Its dialogs that are open, the last one on top.
    windows: Vec<dialogs::Open>,
    /// What its dialogs and timers have functions for, in this order.
    events: VecDeque<dialogs::Event>,
    /// The canvas that wants the keys, as a widget and by its place in the dialog.
    key_canvas: Option<(Id, usize)>,
    timers: Vec<AnyUserData>,
    /// The connections, and how many there have been.
    sockets: Vec<web_socket::Connected>,
    socket_count: u64,
    tip: Option<tips::Tip>,
    /// Whether there is no window, and so nobody to ask.
    pub(super) headless: bool,
    pub(super) lines: VecDeque<Line>,
    /// A project that a script has said is not the active one, so that none is.
    turned_from: Option<u64>,
    /// The colors of both buttons that a script has set, and what they look like.
    inks: [Option<(color::Color, sprite_core::Color)>; 2],
    /// How long all lines are together, and how often they have changed.
    length: usize,
    pub(super) printed: u64,
    /// Whether scripts have copied something since the last one was started, and so
    /// know what is on the clipboard.
    copied: bool,
    /// Where to put what comes from the clipboard.
    pastes_to: Option<(i32, i32)>,
    pub(super) console: Console,
    /// What the last script returned, if that is a whole number, and whether one
    /// has failed.
    pub(super) result: i64,
    pub(super) failed: bool,
    /// The transactions that have not ended, with the numbers of their projects.
    groups: Vec<(u64, Weak<()>)>,
    /// What a script has selected in the timeline.
    range: Option<ranges::Held>,
    /// The other tile, which only scripts know about.
    other_tile: sprite_core::Tile,
    /// Whether one wants the program to end.
    pub(super) ends: bool,
    preferences: preferences::Preferences,
    /// What the next click on the canvas is for.
    point: Option<editor::Asked>,
    /// Who listens to what happens.
    heard: events::Events,
    pub(super) debugger: debugging::Debugger,
}

impl Scripts {
    /// The Lua of all scripts without a file, which share what is global. Without a
    /// window it is that of all scripts.
    pub(super) fn lua(&mut self) -> mlua::Result<Lua> {
        if let Some(lua) = &self.lua {
            return Ok(lua.clone());
        }
        let lua = new_lua(&self.signals, access::Owner { number: 0, script: None }, !self.headless)?;
        self.prepare_debugging(&lua)?;
        self.lua = Some(lua.clone());
        Ok(lua)
    }

    /// The Lua of a script by its name for errors, which is its path after `@` if it
    /// has one. It finds what it has left there, for as long as it is the same.
    fn lua_of(&mut self, chunk: &str, source: &str) -> mlua::Result<Lua> {
        let path = chunk.strip_prefix('@').filter(|_| !self.headless);
        let path = path.and_then(|path| access::real(&PathBuf::from(path)).ok());
        let Some(path) = path else {
            return self.lua();
        };
        self.lua_for(path, access::hash(source.as_bytes()))
    }

    /// The Lua for a file or a folder with this in it.
    fn lua_for(&mut self, path: PathBuf, content: String) -> mlua::Result<Lua> {
        let script = Some((path, content));
        if let Some((_, lua)) = self.own_luas.iter().find(|(owner, _)| owner.script == script) {
            return Ok(lua.clone());
        }
        let owner = access::Owner { number: self.own_luas.len() as u64 + 1, script };
        let lua = new_lua(&self.signals, owner.clone(), true)?;
        self.prepare_debugging(&lua)?;
        self.own_luas.push((owner, lua.clone()));
        Ok(lua)
    }

    pub(super) fn print(&mut self, text: String, is_error: bool) {
        self.length += text.len();
        self.printed += 1;
        self.lines.push_back(Line { text, is_error });
        // Without a window they go elsewhere, and none may be missing.
        if self.headless {
            return;
        }
        self.console.open = true;
        while self.lines.len() > MOST_LINES || (self.length > MOST_TEXT && self.lines.len() > 1) {
            self.length -= self.lines.pop_front().map_or(0, |line| line.text.len());
        }
    }

    pub(super) fn clear(&mut self) {
        self.lines.clear();
        self.length = 0;
        self.printed += 1;
    }

    /// Whether changes to a project are a part of a transaction.
    fn is_in_transaction(&mut self, project: u64) -> bool {
        self.groups.retain(|(_, group)| group.strong_count() > 0);
        self.groups.iter().any(|(other, _)| *other == project)
    }

    /// Whether a script has begun and not ended.
    fn is_running(&self) -> bool {
        self.busy.is_some() || !self.asking.is_empty() || self.debugger.stopped.is_some()
    }

    /// Whether there is nothing to go on with.
    pub(super) fn is_idle(&self) -> bool {
        !self.is_running() && self.ready.is_empty()
    }

    /// Whether a script is in the middle of something or asks something.
    fn needs_dialog(&self) -> bool {
        // While it waits for a dialog of the app or the clipboard there is nothing to show.
        let shows = |run: &Run| !matches!(run.waits, Some(Request::Dialog));
        self.busy.is_some() || self.asking.last().is_some_and(shows)
    }

    /// Tells scripts that a sprite was saved.
    pub(super) fn saved(&mut self, sprite: u64) {
        self.heard.saved(sprite);
    }

    /// Goes on with the script that asked last.
    fn answer(&mut self, answer: MultiValue) {
        if let Some(mut run) = self.asking.pop() {
            (run.given, run.waits) = (answer, None);
            self.ready.push_front(run);
        }
    }
}

/// Tells contents apart, also if someone tries to make two that look the same.
pub(super) fn hash(content: &[u8]) -> String {
    access::hash(content)
}

/// The command of the app that scripts know by a name.
pub(super) fn command_named(name: &str) -> Option<super::Command> {
    commands::named(name)
}

/// Which of two versions, such as 1.2 and 1.10-beta, comes first.
pub(super) fn compare_versions(one: &str, other: &str) -> std::cmp::Ordering {
    ids::Version::parse(one).compare(&ids::Version::parse(other))
}

/// Where Lua keeps the functions that the prelude shares with us.
const HOST: &str = "sprite host";

/// Has the time of the running script be looked at after that many steps.
fn look_after(lua: &Lua, steps: u32) {
    count_steps(&lua.current_thread(), steps);
}

fn count_steps(thread: &Thread, steps: u32) {
    let state = thread.state();
    // SAFETY: The state is there as long as the thread, and its hook stays the same.
    unsafe {
        if mlua::ffi::lua_gethookcount(state) != steps as _
            && let Some(hook) = mlua::ffi::lua_gethook(state)
        {
            mlua::ffi::lua_sethook(state, Some(hook), mlua::ffi::lua_gethookmask(state), steps as _);
        }
    }
}

/// Lua with everything that scripts can use.
fn new_lua(signals: &Rc<Signals>, owner: access::Owner, has_window: bool) -> mlua::Result<Lua> {
    // `package` is our own, without native code, and nothing in `debug` may be used.
    let libraries = StdLib::TABLE | StdLib::STRING | StdLib::MATH | StdLib::UTF8 | StdLib::COROUTINE | StdLib::IO | StdLib::OS;
    // The other choice of `catch_rust_panics` has a `pcall` that can't take breaks.
    let lua = Lua::new_with(libraries, LuaOptions::new().catch_rust_panics(true))?;
    lua.set_app_data(owner);
    let globals = lua.globals();
    for name in ["dofile", "loadfile"] {
        globals.set(name, Value::Nil)?;
    }

    let own = Rc::clone(signals);
    lua.set_global_hook(HookTriggers::new().every_nth_instruction(STEPS), move |lua, about| {
        if about.event() == DebugEvent::Line {
            return debugging::at_line(&own, lua);
        }
        if own.stop.get() {
            // What cleans up after this can go on.
            look_after(lua, STEPS);
            own.watch.ends.set(false);
            return Err(mlua::Error::runtime(t!("scripts.stopped")));
        }
        if own.end.get().is_some_and(|end| Instant::now() >= end) {
            // So that nothing catches it.
            own.stop.set(true);
            return Err(mlua::Error::runtime(TOO_LONG));
        }
        let tells = own.tells.get();
        if !tells {
            look_after(lua, STEPS);
        }
        if !tells && own.until.get().is_none_or(|until| Instant::now() < until) {
            return Ok(VmState::Continue);
        }
        let thread = lua.current_thread();
        // SAFETY: It only looks at a number of the thread, which is the running one.
        if unsafe { mlua::ffi::lua_isyieldable(thread.state()) } == 0 {
            return Ok(VmState::Continue);
        }
        own.on_break.set(true);
        Ok(VmState::Yield)
    })?;

    geometry::install(&lua)?;
    color::install(&lua)?;
    color_space::install(&lua)?;
    image_spec::install(&lua)?;
    images::install(&lua)?;
    sprites::install(&lua)?;
    constants::install(&lua)?;
    app_object::install(&lua)?;
    ids::install(&lua)?;
    json::install(&lua)?;
    palettes::install(&lua)?;
    selections::install(&lua)?;
    tilesets::install(&lua)?;
    timers::install(&lua)?;
    debug::install(&lua)?;

    let host = lua.create_table()?;
    host.set("is_request", lua.create_function(|_, value: Value| Ok(value.as_userdata().is_some_and(|data| data.is::<Request>())))?)?;
    let own = Rc::clone(signals);
    host.set("takes_break", lua.create_function(move |_, ()| Ok(own.on_break.get()))?)?;
    host.set("print", lua.create_function(|_, text: mlua::LuaString| {
        host::with(|app| {
            app.scripts.print(text.to_string_lossy(), false);
            Ok(())
        })
    })?)?;
    host.set("start_group", lua.create_function(|_, ()| {
        host::with(|app| {
            let (project, open) = (app.project.id(), Rc::new(()));
            app.scripts.groups.push((project, Rc::downgrade(&open)));
            let group = app.project.doc.start_group();
            // What was before that is no part of it.
            app.notice_events();
            app.scripts.heard.start_group(project);
            Ok(Group(project, Some((group, open))))
        })
    })?)?;
    host.set("end_group", lua.create_function(|_, (group, worked, name): (AnyUserData, bool, Option<String>)| {
        let mut group = group.borrow_mut::<Group>()?;
        host::with(|app| {
            // It may have been closed.
            if let Some((project, (steps, _open))) = app.project_with(group.0).zip(group.1.take()) {
                match worked {
                    true => project.doc.end_group(steps, step_name(name.as_deref().unwrap_or_default())),
                    false => project.doc.cancel_group(steps),
                }
            }
            app.scripts.heard.end_group(group.0, worked);
            Ok(())
        })
    })?)?;
    host.set("error_text", lua.create_function(|_, error: Value| match error {
        Value::Error(error) => Ok(Some(error_text(&error))),
        _ => Ok(None),
    })?)?;
    access::install(&lua, &host)?;
    saving::install(&lua, &host)?;
    system::install(&lua, &host, has_window)?;
    file_system::install(&lua, &host)?;
    clipboard::install(&lua, &host)?;
    web_socket::install(&lua, &host)?;
    host.set("alert", lua.create_function(|_, options: Value| alert(&options))?)?;
    debugging::install(&lua, &host, signals)?;
    brushes::install(&lua)?;
    commands::install(&lua, &host)?;
    events::install(&lua, &host)?;
    plugin::install(&lua, &host)?;
    lua.load(include_str!("scripts/prelude.lua")).set_name("=prelude").call::<()>(&host)?;
    code::install(&lua, &host)?;
    dialogs::install(&lua, &host)?;
    lua.set_named_registry_value(HOST, host)?;
    Ok(lua)
}

/// Whether Lua takes something for true.
fn truth(value: &Value) -> bool {
    !matches!(value, Value::Nil | Value::Boolean(false))
}

/// A transaction that has not ended, with the number of the project it is in.
/// The last part is there for as long as it goes on.
struct Group(u64, Option<(StepGroup, Rc<()>)>);

impl UserData for Group {}

fn alert(options: &Value) -> mlua::Result<Option<Request>> {
    if host::with(|app| Ok(app.scripts.headless))? {
        return Ok(None);
    }
    let texts = |value: Value| -> mlua::Result<Vec<String>> {
        match value {
            Value::Nil => Ok(Vec::new()),
            Value::Table(list) => list.sequence_values::<Value>().map(|text| text?.to_string()).collect(),
            text => Ok(vec![text.to_string()?]),
        }
    };
    let (title, lines, mut buttons) = match options {
        Value::Table(options) => {
            let title = texts(options.get("title")?)?;
            (title.concat(), texts(options.get("text")?)?, texts(options.get("buttons")?)?)
        }
        Value::Nil => return Ok(None),
        text => (String::new(), texts(text.clone())?, Vec::new()),
    };
    if buttons.is_empty() {
        buttons.push("OK".into());
    }
    Ok(Some(Request::Alert(Alert { title, lines, buttons })))
}

/// Has scripts get nil for what something does not have, like for tables. Every type
/// has to have this.
fn lenient<T, M: UserDataMethods<T>>(methods: &mut M) {
    methods.add_meta_function(MetaMethod::Index, |_, (_, _): (Value, Value)| Ok(Value::Nil));
}

/// The same for a type that has methods in the prelude, by the name of that table.
fn lenient_with<T, M: UserDataMethods<T>>(methods: &mut M, kind: &'static str) {
    methods.add_meta_function(MetaMethod::Index, |lua, (_, name): (Value, Value)| access::methods(lua, kind)?.raw_get::<Value>(name));
}

/// An error in words, and where in the script it was, without what called it.
fn error_text(error: &mlua::Error) -> String {
    let text = error.to_string();
    let end = text.find("\nstack traceback:").unwrap_or(text.len());
    let (short, calls) = text.split_at(end);
    let short = short.trim().trim_start_matches("runtime error: ").trim_start_matches("syntax error: ");
    // Lua says where its own errors are, but not those of our functions.
    let place = |line: &str| {
        let (place, _) = line.trim().split_once(": in ")?;
        let (chunk, number) = place.rsplit_once(':')?;
        (chunk != "prelude" && !chunk.starts_with("__mlua") && number.parse::<u32>().is_ok()).then(|| place.to_owned())
    };
    match calls.lines().find_map(place) {
        Some(place) if matches!(error, mlua::Error::CallbackError { .. }) => format!("{place}: {short}"),
        _ => short.to_owned(),
    }
}

impl App {
    /// Runs a script, as soon as nothing is in the way. `chunk` is what errors call
    /// it: a path after `@`, or a name after `=`. The `parameters` are what it finds
    /// in `app.params`.
    pub(super) fn run_script(&mut self, title: &str, source: &str, chunk: &str, parameters: &[(String, String)]) {
        let start = || -> mlua::Result<Run> {
            let lua = self.scripts.lua_of(chunk, source)?;
            let params = lua.create_table_from(parameters.iter().map(|(name, value)| (name.as_str(), value.as_str())))?;
            lua.globals().get::<Value>("app")?.as_userdata().map_or(Ok(()), |app| mlua::ObjectLike::set(app, "params", params))?;
            if let Some(folder) = chunk.strip_prefix('@').and_then(|path| std::path::absolute(path).ok()?.parent().map(ToOwned::to_owned)) {
                code::use_folder(&lua, &folder)?;
            }
            self.scripts.turned_from = None;
            // Some start with a line for the shell.
            let source = if source.starts_with('#') { format!("--{source}") } else { source.to_owned() };
            let script = lua.load(source).set_name(chunk).set_mode(mlua::chunk::ChunkMode::Text).into_function()?;
            let script = self.scripts.watched(&lua, script)?;
            Ok(Run { is_script: true, step: self.scripts.first_step(), ..Run::new(title, lua.create_thread(script)?, (), &lua)? })
        };
        let start = { start }();
        self.keep_source(chunk, source);
        match start {
            Ok(run) => {
                self.scripts.copied &= self.scripts.is_running();
                self.scripts.queue(run);
            }
            Err(error) => self.script_failed(&error),
        }
    }

    /// Runs a script that is only a text.
    pub fn run_lua(&mut self, source: &str) {
        self.run_script("Script", source, "=script", &[]);
    }

    /// Runs a function that a script has left to be called later.
    pub(super) fn run_function(&mut self, title: &str, function: Function, given: impl IntoLuaMulti) {
        // Each function belongs to one Lua.
        let lua = function.weak_lua().upgrade();
        let start = self.scripts.watched(&lua, function).and_then(|function| Run::new(title, lua.create_thread(function)?, given, &lua));
        match start {
            Ok(run) => self.scripts.queue(run),
            Err(error) => self.script_failed(&error),
        }
    }

    /// Runs a line that was typed, and prints what it comes to. A `quiet` one says
    /// nothing if it only worked.
    pub(super) fn run_line(&mut self, line: &str, quiet: bool) {
        const NAME: &str = "Lua";
        let start = || -> mlua::Result<Function> {
            let lua = self.scripts.lua()?;
            let load = |text: &str| lua.load(text).set_name("=Lua").set_mode(mlua::chunk::ChunkMode::Text).into_function();
            let line = load(&format!("return {line}")).or_else(|_| load(line))?;
            lua.named_registry_value::<Table>(HOST)?.get::<Function>("run_line")?.bind((line, quiet))
        };
        let start = { start }();
        match start {
            Ok(function) => self.run_function(NAME, function, ()),
            Err(error) => self.script_failed(&error),
        }
    }

    fn script_failed(&mut self, error: &mlua::Error) {
        let stopped = self.scripts.signals.stop.take();
        let text = if stopped { t!("scripts.stopped").to_owned() } else { error_text(error) };
        self.scripts.failed = true;
        self.scripts.print(text, true);
    }

    /// Goes on with one script until it is done, asks something or has to take a
    /// break.
    fn go_on(&mut self, mut run: Run, slice: Option<Duration>) {
        let signals = Rc::clone(&self.scripts.signals);
        signals.on_break.set(false);
        signals.until.set(slice.map(|slice| Instant::now() + slice));
        let given = std::mem::take(&mut run.given);
        self.scripts.running_lua = Some(run.lua());
        signals.watch.begin(&mut run);
        self.check_script_range();
        self.scripts.heard.chain.clone_from(&run.chain);
        let result = host::lend(self, || run.thread.resume::<MultiValue>(given));
        self.keep_script_range();
        let stopped = signals.watch.end(&mut run);
        let is_over = result.is_err() || !run.thread.is_resumable();
        // What is drawn pixel by pixel stays one undo step during a break.
        let goes_on = !is_over && signals.on_break.get();
        self.settle_scripted(!goes_on);
        if is_over && !self.scripts.is_running() && self.scripts.ready.is_empty() {
            self.scripts.heard.forget_groups();
        }
        self.notice_events();
        self.scripts.heard.chain.clear();
        let values = match result {
            Ok(values) => values,
            Err(error) => {
                match run.is_typed {
                    true => self.evaluated(Some(&error)),
                    false => self.script_failed(&error),
                }
                self.queue_listeners();
                return self.hold_failure();
            }
        };
        if is_over {
            // It is not for the next one.
            signals.stop.set(false);
            signals.watch.ends.set(false);
            if run.is_typed {
                self.evaluated(None);
            }
            if run.is_script {
                self.scripts.result = values.front().and_then(Value::as_integer).unwrap_or(0);
            }
            self.queue_listeners();
            return self.hold_failure();
        }
        if let Some((thread, why)) = stopped {
            let others = self.scripts.ready.len();
            self.queue_listeners();
            return self.hold(run, thread, why, self.scripts.ready.len() - others);
        }
        let request = values.front().and_then(Value::as_userdata).and_then(|data| data.take::<Request>().ok());
        match request {
            Some(Request::Clipboard) => self.scripts.clipboard.wait(run),
            Some(request) => {
                run.waits = Some(request);
                self.scripts.asking.push(run);
            }
            // It goes on after those who listen to what it has done.
            None if self.scripts.heard.is_waiting() => self.scripts.ready.push_front(run),
            None => self.scripts.busy = Some(run),
        }
        self.queue_listeners();
    }

    /// Has all sprites show what a script has drawn. If it is `done` with that, it is
    /// an undo step.
    fn settle_scripted(&mut self, done: bool) {
        for project in self.projects_mut() {
            if done { project.doc.commit() } else { project.doc.settle_writing() }
        }
    }

    /// Goes on with the scripts, once in every frame.
    pub(super) fn follow_scripts(&mut self, ctx: &Context) {
        // Everything but what is typed waits for one that the debugger has stopped.
        if self.scripts.debugger.stopped.is_none() {
            self.follow_timers(ctx);
            self.follow_sockets(ctx);
        }
        self.follow_script_clipboard(ctx);
        self.end_own_dialog();
        let is_free = matches!(self.dialog, None | Some(Dialog::Script | Dialog::Extensions(_))) && self.drag.is_none();
        if is_free && self.scripts.debugger.stopped.is_none() {
            self.tell_of_user();
        }
        let start = Instant::now();
        while is_free && start.elapsed() < SLICE {
            let Some(run) = self.scripts.busy.take().or_else(|| self.scripts.ready.pop_front()) else {
                match self.scripts.debugger.stopped.is_none() && self.follow_script_events() {
                    true => continue,
                    false => break,
                }
            };
            // Most of those are short, and a dialog for a moment would flicker.
            // Without a dialog nobody can stop it, so the window has to go on.
            let slice = if run.is_script || self.dialog.is_some() { SLICE } else { QUIET };
            self.go_on(run, Some(slice));
        }
        if self.scripts.busy.is_some() || !self.scripts.ready.is_empty() || (!self.scripts.events.is_empty() && self.scripts.debugger.stopped.is_none()) {
            ctx.request_repaint();
        }
        if matches!(self.dialog, Some(Dialog::Script)) && !self.scripts.needs_dialog() {
            self.dialog = None;
        }
        if self.scripts.needs_dialog() && self.dialog.is_none() {
            self.dialog = Some(Dialog::Script);
        }
    }

    /// Goes on with the script that has opened a dialog of the app, once that is
    /// closed.
    fn end_own_dialog(&mut self) {
        let waits = matches!(self.scripts.asking.last(), Some(Run { waits: Some(Request::Dialog), .. }));
        if waits && self.dialog.is_none() && self.closing.is_empty() && !self.asked_to_paste() {
            if let Some(to) = self.scripts.pastes_to.take() {
                self.project.doc.move_selected(to);
                self.project.doc.commit();
            }
            self.scripts.answer(MultiValue::new());
        }
    }

    /// Goes on for a while without a window. What asks something gets no answer.
    /// Returns whether there is more to do.
    pub(super) fn go_on_without_window(&mut self) -> bool {
        if let Some(run) = self.scripts.busy.take().or_else(|| self.scripts.ready.pop_front()) {
            self.go_on(run, Some(SLICE));
        }
        while !self.scripts.asking.is_empty() {
            self.scripts.answer(MultiValue::new());
        }
        self.scripts.busy.is_some() || !self.scripts.ready.is_empty()
    }

    /// The same until everything is done.
    #[cfg(test)]
    pub(super) fn finish_scripts(&mut self) {
        while self.go_on_without_window() {}
    }

    /// What the script that runs or waits has to show.
    pub(super) fn script_dialog(&mut self, ui: &mut Ui) -> bool {
        if let Some(run) = &self.scripts.busy {
            ui.heading(run.title.as_str());
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(t!("scripts.the_script_is_running"));
            });
            ui.add_space(12.0);
            let mut stops = false;
            ui.horizontal(|ui| {
                stops = ui.button(t!("scripts.stop")).clicked();
                if self.is_debugging() && ui.button(t!("scripts.pause")).clicked() {
                    self.pause_script();
                }
            });
            if stops {
                self.scripts.signals.stop.set(true);
            }
            return false;
        }
        if let Some(Request::Access(ask)) = self.scripts.asking.last_mut().and_then(|run| run.waits.as_mut()) {
            let answer = ask.show(ui);
            if let Some(allow) = answer {
                self.answer_access(allow);
            }
            return answer.is_some();
        }
        let mut clicked = None;
        match self.scripts.asking.last().and_then(|run| run.waits.as_ref()) {
            None | Some(Request::Dialog) => return true,
            // It is not in here.
            Some(Request::Window(_) | Request::Access(_) | Request::Clipboard) => return false,
            Some(Request::Alert(alert)) => {
                if !alert.title.is_empty() {
                    ui.heading(alert.title.as_str());
                    ui.add_space(8.0);
                }
                alert.lines.iter().for_each(|line| drop(ui.label(line.as_str())));
                ui.add_space(12.0);
                ui.horizontal_wrapped(|ui| {
                    for (index, button) in alert.buttons.iter().enumerate() {
                        let is_first = index == 0;
                        if if is_first { primary_button(ui, button) } else { ui.button(button.as_str()) }.clicked() {
                            clicked = Some(index + 1);
                        }
                    }
                });
            }
        }
        if super::enter_pressed(ui.ctx()) {
            clicked = clicked.or(Some(1));
        }
        if let Some(clicked) = clicked {
            self.answer_script(Some(clicked));
        }
        clicked.is_some()
    }

    fn answer_script(&mut self, answer: Option<usize>) {
        let value = Value::Integer(answer.unwrap_or(0) as i64);
        self.scripts.answer(MultiValue::from_vec(vec![value]));
    }

    /// The dialog was closed without a button.
    pub(super) fn close_script_dialog(&mut self) {
        if self.scripts.busy.is_some() {
            self.scripts.signals.stop.set(true);
        } else if matches!(self.scripts.asking.last().and_then(|run| run.waits.as_ref()), Some(Request::Access(_))) {
            self.answer_access(false);
        } else {
            self.answer_script(None);
        }
    }
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;

    /// An app without a window that has run a script, with what was printed.
    pub(in crate::app::scripts) fn ran(source: &str) -> (App, String) {
        let mut app = App::new(&Context::default());
        app.scripts.headless = true;
        let text = run(&mut app, source);
        (app, text)
    }

    pub(in crate::app::scripts) fn run(app: &mut App, source: &str) -> String {
        app.scripts.lines.clear();
        app.run_script("Test", source, "=test", &[("size".into(), "3".into())]);
        app.finish_scripts();
        app.scripts.lines.iter().map(|line| format!("{}{}", if line.is_error { "! " } else { "" }, line.text)).collect::<Vec<_>>().join("\n")
    }

    /// An app with a sprite that has this many frames, and a grid of 8×8 pixels.
    pub(super) fn with_frames(count: usize) -> App {
        let (mut app, _) = ran("");
        (1..count).for_each(|_| app.project.doc.add_frame(false));
        app.project.doc.select_frame(0);
        app.project.doc.set_grid(sprite_core::Grid { x: 0, y: 0, width: 8, height: 8 });
        app.project.doc.commit();
        app
    }

    #[test]
    fn scripts_print_and_return() {
        let (app, text) = ran("#!/usr/bin/lua\nprint('a', 1, nil, true)\nprint(app.params.size)\nreturn 7");
        assert_eq!((text.as_str(), app.scripts.result, app.scripts.failed), ("a\t1\tnil\ttrue\n3", 7, false));
        assert_eq!(ran("print(app.sprite, app.isUIAvailable)").1, "nil\tfalse");
    }

    #[test]
    fn errors_say_where_they_are() {
        let (app, text) = ran("local a\nprint(a.b)");
        assert_eq!(text, "! test:2: attempt to index a nil value (local 'a')");
        assert!(app.scripts.failed);
        assert!(ran("x = = 2").1.starts_with("! test:1: unexpected symbol"));
        // What a script catches is a text, whoever it is from.
        assert_eq!(ran("print(pcall(function()\n Point(1, 2):no() end))").1, "false\ttest:2: attempt to call a nil value (method 'no')");
        assert_eq!(ran("local ok, text = pcall(function()\n return Point('a') end) print(type(text), text:sub(1, 7))").1, "string\ttest:2:");
        // The next one is fine.
        let (mut app, _) = ran("error('no')");
        assert_eq!(run(&mut app, "print(2)"), "2");
    }

    #[test]
    fn native_code_and_what_is_inside_are_out_of_reach() {
        assert_eq!(ran("print(debug.sethook, package.loadlib('x', 'y'), load('\\27Lua') == nil, pcall(require, 'debug') == false)").1, "nil\tnil\ttrue\ttrue");
        assert_eq!(ran("print(os.time() > 0, os.clock() >= 0)").1, "true\ttrue");
    }

    #[test]
    fn globals_stay_and_app_takes_values() {
        let (mut app, _) = ran("shared = 4 app.mine = 'x'");
        assert_eq!(run(&mut app, "print(shared, app.mine, app.other)"), "4\tx\tnil");
    }

    #[test]
    fn transactions_are_one_step_or_none() {
        let (mut app, _) = ran("");
        app.project.doc.add_layer();
        let text = run(
            &mut app,
            "local layer = app.layer
             print(app.transaction('Two names', function()
               layer.name = 'a'
               layer.name = 'b'
               return 1, nil, 3
             end))
             print(layer.name)
             app.undo()
             print(layer.name)
             print(pcall(app.transaction, function() layer.name = 'c' error('no', 0) end))
             print(layer.name)
             app.redo()
             print(layer.name, layer == app.layer, layer.sprite == app.sprite)",
        );
        // What failed has taken the place of what could be redone.
        assert_eq!(text, "1\tnil\t3\nb\nLayer 2\nfalse\tno\nLayer 2\nLayer 2\ttrue\ttrue");
    }

    #[test]
    fn what_is_gone_is_an_error() {
        let (mut app, _) = ran("");
        app.project.doc.add_layer();
        run(&mut app, "kept = app.layer");
        app.project.doc.remove_layer();
        assert_eq!(run(&mut app, "print(kept.name)"), "! test:1: This layer is gone.");
        app.project.doc.undo();
        assert_eq!(run(&mut app, "print(kept.name)"), "Layer 2");
    }

    /// Goes through frames until all scripts are done, and says how many it took.
    pub(in crate::app::scripts) fn follow(app: &mut App) -> usize {
        for frames in 1.. {
            app.follow_scripts(&app.ctx.clone());
            if !app.scripts.is_running() && app.scripts.ready.is_empty() {
                return frames;
            }
            assert!(frames < 1000);
        }
        0
    }

    #[test]
    fn long_scripts_take_breaks_and_can_be_stopped() {
        let count = "local function count(to) local n = 0 while n < to do n = n + 1 end return n end\n";
        for source in ["print(count(6e7))", "print(select(2, pcall(count, 6e7)))", "print(coroutine.wrap(function() return coroutine.wrap(count)(6e7) end)())"] {
            let mut app = App::new(&Context::default());
            app.run_script("Test", &format!("{count}{source}"), "=test", &[]);
            assert!(follow(&mut app) > 1, "{source}");
            assert_eq!(app.scripts.lines.back().map(|line| line.text.as_str()), Some("60000000"), "{source}");
        }
        for source in ["while true do end", "coroutine.wrap(function() while true do end end)()", "table.sort({1, 2}, function() while true do end end)"] {
            let mut app = App::new(&Context::default());
            if source.starts_with("table") {
                // There is Rust or C in between, so it can only end.
                app.scripts.signals.stop.set(true);
            }
            app.run_script("Test", source, "=test", &[]);
            app.follow_scripts(&app.ctx.clone());
            if app.scripts.busy.is_some() {
                app.close_script_dialog();
                follow(&mut app);
            }
            assert!(app.scripts.failed && app.scripts.lines.back().unwrap().text.ends_with("Stopped"), "{source}");
        }
    }

    #[test]
    fn alerts_wait_for_an_answer() {
        let mut app = App::new(&Context::default());
        let source = "local ask = coroutine.wrap(function() return app.alert{ title='T', text={'a', 'b'}, buttons={'Yes', 'No'} } end)
            print(ask()) print(select('#', pcall(app.alert, 'x')))";
        app.run_script("Test", source, "=test", &[]);
        app.follow_scripts(&app.ctx.clone());
        assert!(matches!(app.dialog, Some(Dialog::Script)));
        app.answer_script(Some(2));
        app.follow_scripts(&app.ctx.clone());
        assert_eq!(app.scripts.lines.back().unwrap().text, "2");
        app.close_script_dialog();
        app.follow_scripts(&app.ctx.clone());
        assert_eq!(app.scripts.lines.back().unwrap().text, "2");
        assert!(!app.scripts.is_running() && app.scripts.lines.len() == 2);
        // Without a window there is nobody to ask.
        assert_eq!(ran("print(app.alert('x'))").1, "");
    }

    #[test]
    fn drawing_goes_on_after_a_break() {
        let mut app = App::new(&Context::default());
        let source = "sprite = Sprite(64, 64) local image = app.image
            for round = 1, 60 do for y = 0, 63 do for x = 0, 63 do image:putPixel(x, y, 0xFF000000 + round) end end end";
        app.run_script("Test", source, "=test", &[]);
        assert!(follow(&mut app) > 1);
        assert_eq!(run(&mut app, "print(sprite.undoHistory.undoSteps, sprite.cels[1].image:isPlain(0xFF00003C)) app.undo() print(app.image:isEmpty())"), "1\ttrue\ntrue");
    }

    /// Runs every script in a folder that checks something with `assert`:
    /// `SPRITE_SCRIPTS=folder cargo test -p sprite-app scripts_in_a_folder -- --nocapture`
    #[test]
    fn scripts_in_a_folder() {
        let Some(folder) = std::env::var_os("SPRITE_SCRIPTS") else {
            return;
        };
        // They find their files from the folder around theirs.
        std::env::set_current_dir(std::path::Path::new(&folder).parent().unwrap()).unwrap();
        let mut paths: Vec<_> = std::fs::read_dir(folder).unwrap().map(|entry| entry.unwrap().path()).collect();
        paths.sort();
        let mut failed = 0;
        for path in paths.iter().filter(|path| path.extension().is_some_and(|extension| extension == "lua")) {
            let name = path.file_name().unwrap().to_string_lossy();
            let mut app = App::without_window();
            app.run_script(&name, &std::fs::read_to_string(path).unwrap(), &format!("@{}", path.display()), &[]);
            app.finish_scripts();
            failed += usize::from(app.scripts.failed);
            match app.scripts.lines.iter().rfind(|line| line.is_error) {
                Some(line) => println!("FAILED {name}: {}", line.text),
                None => println!("fine   {name}"),
            }
        }
        println!("{failed} of {} failed", paths.len());
    }
}
