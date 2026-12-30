//! Stops scripts for the debugger, and knows where they have stopped.
//!
//! Lua only tells of every line while the debugger is on. A script that stops takes a
//! break like a long one does, but is put aside until the user goes on with it, along
//! with all others. Meanwhile what the user types can run.

use std::{
    cell::{Cell, RefCell},
    collections::{BTreeSet, HashMap, HashSet, VecDeque},
    path::{Path, PathBuf},
    rc::Rc,
    time::Duration,
};

use mlua::{Function, Lua, Table, Thread, Value, VmState, ffi};
use web_time::{Instant, SystemTime};

use super::{
    App, HOST, Line, Run, Signals, access::number_of, error_text, host,
    inspect::{Row, Rows},
    stack::{self, Level},
};
use crate::disk::fs;

/// How many of the functions on the stack are looked at.
const MOST_FRAMES: usize = 100;
/// How many variables of one function.
const MOST_VARIABLES: i32 = 250;
/// How many lines of what was typed and what that came to are kept.
const MOST_SAID: usize = 200;
/// How large a file can be to be shown.
const LARGEST: u64 = 4 << 20;
/// How often files are looked at for changes.
const LOOKS: Duration = Duration::from_secs(1);

/// Why a script has stopped.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::app) enum Why {
    /// It has just begun.
    Start,
    Step,
    Pause,
    Breakpoint,
    /// It can't go on.
    Error(String),
}

/// Where a script stops next, other than at breakpoints.
pub(super) enum Step {
    /// At the next line, wherever that is.
    Into(Why),
    /// Once no more functions are running in this coroutine than that.
    Until(Thread, i32),
}

/// What the user can do with a script that has stopped.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::app) enum Next {
    Continue,
    Into,
    Over,
    Out,
    Stop,
}

/// What went wrong, and where.
struct Failure {
    text: String,
    frames: Vec<Frame>,
    threads: Vec<Thread>,
    /// Whether nothing in the script gets to know of it.
    ends: bool,
}

/// What the running script has to know about the debugger.
#[derive(Default)]
pub(super) struct Watch {
    on: Cell<bool>,
    /// Whether a script has stopped, so that no other one does.
    holds: Cell<bool>,
    /// Whether the next that a script asks of the app ends it.
    pub(super) ends: Cell<bool>,
    /// The coroutines of that one, which nobody else may go on with, as the debugger
    /// knows where in them everything is.
    held: RefCell<Vec<Thread>>,
    step: RefCell<Option<Step>>,
    /// The lines by the names of the sources.
    breakpoints: RefCell<HashMap<Vec<u8>, BTreeSet<u32>>>,
    stopped: Cell<Option<(Thread, Why)>>,
    /// Where it could not stop.
    missed: RefCell<HashSet<(Vec<u8>, u32)>>,
    failure: RefCell<Option<Failure>>,
}

/// Has Lua tell of every line of a coroutine, or not.
fn tell_lines(thread: &Thread, tells: bool) {
    let state = thread.state();
    // SAFETY: The state is there as long as the thread, and its hook stays the same.
    unsafe {
        let mask = ffi::lua_gethookmask(state);
        let wanted = if tells { mask | ffi::LUA_MASKLINE } else { mask & !ffi::LUA_MASKLINE };
        if mask != wanted
            && let Some(hook) = ffi::lua_gethook(state)
        {
            ffi::lua_sethook(state, Some(hook), wanted, ffi::lua_gethookcount(state));
        }
    }
}

/// Whether both are the same coroutine. They can be from the Lua of different scripts,
/// which can't be compared otherwise.
fn is_same(one: &Thread, other: &Thread) -> bool {
    one.state() == other.state()
}

impl Watch {
    /// Before a script goes on.
    pub(super) fn begin(&self, run: &mut Run) {
        if self.on.get() {
            tell_lines(&run.thread, true);
            *self.step.borrow_mut() = run.step.take();
        }
    }

    /// After that. Returns where it has stopped, if it has.
    pub(super) fn end(&self, run: &mut Run) -> Option<(Thread, Why)> {
        run.step = self.step.take();
        self.stopped.take()
    }

    /// Has no script stop, or lets them. Returns how it was before.
    pub(super) fn hold(&self, holds: bool) -> bool {
        self.holds.replace(holds)
    }

    fn why(&self, thread: &Thread, source: &[u8], line: u32) -> Option<Why> {
        if self.breakpoints.borrow().get(source).is_some_and(|lines| lines.contains(&line)) {
            return Some(Why::Breakpoint);
        }
        match &*self.step.borrow() {
            None => None,
            Some(Step::Into(why)) => Some(why.clone()),
            Some(Step::Until(other, depth)) if is_same(other, thread) => (!stack::has_level(thread, *depth)).then_some(Why::Step),
            // It has gone on with this one, unless it has ended or waits itself.
            Some(Step::Until(other, _)) => (!other.is_normal()).then_some(Why::Step),
        }
    }
}

/// A script has come to another line.
pub(super) fn at_line(signals: &Signals, lua: &Lua) -> mlua::Result<VmState> {
    let (watch, thread) = (&signals.watch, lua.current_thread());
    if !watch.on.get() {
        tell_lines(&thread, false);
        return Ok(VmState::Continue);
    }
    let found = stack::here(&thread, |source, line| {
        let why = if watch.holds.get() || signals.stop.get() { None } else { watch.why(&thread, source, line) };
        why.map(|why| (why, source.to_vec(), line))
    });
    let Some(found) = found else {
        // It is a function of ours, and those can always clean up.
        return Ok(VmState::Continue);
    };
    // SAFETY: Both only look at numbers of the thread, which is the running one.
    let (takes_break, can_stop) = unsafe { (ffi::lua_status(thread.state()) == ffi::LUA_YIELD, ffi::lua_isyieldable(thread.state()) != 0) };
    if signals.stop.get() && !takes_break {
        return Err(mlua::Error::runtime(t!("scripts.debugging.stopped")));
    }
    let Some((why, source, line)) = found else {
        return Ok(VmState::Continue);
    };
    if !can_stop {
        if watch.missed.borrow_mut().insert((source.clone(), line)) {
            let text = t!("scripts.debugging.the_debugger_cant_stop_at_short_name", short_name = short_name(&String::from_utf8_lossy(&source)), line = line);
            host::with(|app| {
                app.scripts.print(text, false);
                Ok(())
            })?;
        }
        return Ok(VmState::Continue);
    }
    watch.step.take();
    watch.stopped.set(Some((thread, why)));
    signals.on_break.set(true);
    Ok(VmState::Yield)
}

/// How a source is called in a few words.
pub(in crate::app) fn short_name(chunk: &str) -> String {
    match chunk.strip_prefix('@') {
        Some(path) => Path::new(path).file_name().map_or(path.into(), |name| name.to_string_lossy()).into_owned(),
        None => match chunk.strip_prefix('=') {
            Some(name) => name.to_owned(),
            None => format!("“{}”", chunk.trim().chars().map(|c| if c.is_control() { ' ' } else { c }).take(30).collect::<String>()),
        },
    }
}

pub(super) struct Variable {
    name: String,
    value: Value,
    /// Which one it is for Lua.
    number: i32,
}

/// A function that is running.
pub(in crate::app) struct Frame {
    pub(in crate::app) name: String,
    pub(in crate::app) chunk: String,
    pub(in crate::app) line: u32,
    locals: Vec<Variable>,
    upvalues: Vec<Variable>,
    function: Option<Function>,
    level: Level,
}

impl Frame {
    fn new(lua: &Lua, level: Level) -> mlua::Result<Self> {
        let info = level.info();
        let mut locals = Vec::new();
        let mut add = |numbers: &mut dyn Iterator<Item = i32>| -> mlua::Result<()> {
            for number in numbers {
                let Some((name, value)) = level.local(lua, number)? else {
                    break;
                };
                let name = if number < 0 { format!("... {}", -number) } else { name };
                // Loops have some without names.
                if !name.starts_with('(') {
                    locals.push(Variable { name, value, number });
                }
            }
            Ok(())
        };
        add(&mut (1..=MOST_VARIABLES))?;
        add(&mut (-MOST_VARIABLES..0).rev())?;
        let function = level.function(lua)?;
        let mut upvalues = Vec::new();
        if let Some(function) = &function {
            for number in 1..=MOST_VARIABLES {
                let Some((name, value)) = stack::upvalue(lua, function, number)? else {
                    break;
                };
                upvalues.push(Variable { name, value, number });
            }
        }
        let name = match (info.what.as_str(), info.name) {
            ("main", _) => "main chunk".to_owned(),
            (_, Some(name)) => name,
            _ => format!("function at line {}", info.first),
        };
        let chunk = String::from_utf8_lossy(&info.source).into_owned();
        Ok(Self { name, chunk, line: info.line.max(0) as u32, locals, upvalues, function, level })
    }

    fn lua(&self) -> Lua {
        self.level.thread().weak_lua().upgrade()
    }

    /// What it has for its globals.
    fn globals(&self, lua: &Lua) -> Table {
        let own = self.upvalues.iter().find(|variable| variable.name == "_ENV").and_then(|variable| variable.value.as_table());
        own.cloned().unwrap_or_else(|| lua.globals())
    }

    fn shown_upvalues(&self) -> impl Iterator<Item = &Variable> {
        self.upvalues.iter().filter(|variable| variable.name != "_ENV")
    }
}

/// The functions of scripts that are running in a coroutine, the innermost first.
fn frames(lua: &Lua, thread: &Thread, into: &mut Vec<Frame>) {
    for level in 0..i32::MAX {
        let Some(level) = Level::any(thread, level).filter(|_| into.len() < MOST_FRAMES) else {
            return;
        };
        if level.is_scripts()
            && let Ok(frame) = Frame::new(lua, level)
        {
            into.push(frame);
        }
    }
}

pub(in crate::app) struct Stopped {
    /// It is over if there was an error.
    run: Option<Run>,
    /// How many of the others go first.
    before: usize,
    pub(in crate::app) why: Why,
    pub(in crate::app) frames: Vec<Frame>,
    /// All that waits meanwhile.
    pub(super) ready: VecDeque<Run>,
    asking: Vec<Run>,
}

/// A text that scripts were made of.
pub(in crate::app) struct Source {
    pub(in crate::app) lines: Vec<String>,
    /// When its file was written.
    written: Option<SystemTime>,
    /// Whether that has changed since a script that has not ended was started.
    pub(in crate::app) has_changed: bool,
}

impl Source {
    fn new(text: &str, chunk: &str) -> Self {
        // Lua takes any of these for the end of a line.
        let text = text.replace("\r\n", "\n").replace('\r', "\n");
        let lines = text.split('\n').map(|line| line.replace('\t', "    ")).collect();
        Self { lines, written: file(chunk).and_then(|path| written(&path)), has_changed: false }
    }
}

fn file(chunk: &str) -> Option<PathBuf> {
    chunk.strip_prefix('@').map(PathBuf::from)
}

fn written(path: &Path) -> Option<SystemTime> {
    fs::metadata(path).ok().and_then(|about| about.modified().ok())
}

fn read(chunk: &str) -> Option<Source> {
    match file(chunk) {
        Some(path) => {
            let is_fine = fs::metadata(&path).is_ok_and(|about| about.is_file() && about.len() <= LARGEST);
            let text = is_fine.then(|| fs::read(&path).ok()).flatten()?;
            Some(Source::new(&String::from_utf8_lossy(&text), chunk))
        }
        None if chunk.starts_with('=') => None,
        // Without a name, it is called by its text.
        None => Some(Source::new(chunk, chunk)),
    }
}

/// What the window of the debugger shows.
pub(in crate::app) struct Debugger {
    pub(in crate::app) open: bool,
    pub(in crate::app) stopped: Option<Stopped>,
    /// How often scripts have stopped.
    count: u64,
    /// Which of the functions is looked at.
    pub(in crate::app) level: usize,
    /// Which source is shown, and the line to bring into view.
    pub(in crate::app) shown: Option<String>,
    pub(in crate::app) looks_for: Option<u32>,
    /// For how many frames the window has to come to the top. The dialogs of scripts
    /// only take their new place below it after the first.
    pub(in crate::app) comes_up: u8,
    sources: HashMap<String, Source>,
    looked: Option<Instant>,
    opened: HashSet<String>,
    rows: Option<Rc<Vec<Row>>>,
    pub(in crate::app) typed: String,
    pub(in crate::app) said: VecDeque<Line>,
    /// The globals that every script finds.
    known: HashSet<String>,
}

impl Default for Debugger {
    fn default() -> Self {
        Self {
            open: false,
            stopped: None,
            count: 0,
            level: 0,
            shown: None,
            looks_for: None,
            comes_up: 0,
            sources: HashMap::new(),
            looked: None,
            opened: ["locals", "upvalues"].map(String::from).into(),
            rows: None,
            typed: String::new(),
            said: VecDeque::new(),
            known: HashSet::new(),
        }
    }
}

impl Debugger {
    fn say(&mut self, text: String, is_error: bool) {
        self.said.push_back(Line { text, is_error });
        while self.said.len() > MOST_SAID {
            self.said.pop_front();
        }
    }

    pub(in crate::app) fn source(&self) -> Option<&Source> {
        self.shown.as_ref().and_then(|chunk| self.sources.get(chunk))
    }

    /// Shows a source, and brings one of its lines into view.
    pub(in crate::app) fn show(&mut self, chunk: &str, line: Option<u32>) {
        if !self.sources.contains_key(chunk)
            && let Some(source) = read(chunk)
        {
            self.sources.insert(chunk.to_owned(), source);
        }
        self.shown = Some(chunk.to_owned());
        self.looks_for = line;
    }

    /// Shows one of the functions that are running.
    pub(in crate::app) fn look_at(&mut self, level: usize) {
        let Some(frame) = self.stopped.as_ref().and_then(|stopped| stopped.frames.get(level)) else {
            return;
        };
        let (chunk, line) = (frame.chunk.clone(), frame.line);
        (self.level, self.rows) = (level, None);
        self.show(&chunk, Some(line));
    }

    pub(in crate::app) fn frame(&self) -> Option<&Frame> {
        self.stopped.as_ref().and_then(|stopped| stopped.frames.get(self.level))
    }

    pub(in crate::app) fn open_row(&mut self, path: &str) {
        if !self.opened.remove(path) {
            self.opened.insert(path.to_owned());
        }
        self.rows = None;
    }

    /// The names of all that has run and has a text, but for single lines.
    pub(in crate::app) fn known_files(&self) -> Vec<String> {
        self.sources.keys().filter(|chunk| chunk.starts_with('@')).cloned().collect()
    }
}

pub(super) fn install(lua: &Lua, host: &Table, signals: &Rc<Signals>) -> mlua::Result<()> {
    host.set("evaluated", lua.create_function(|_, text: mlua::LuaString| {
        host::with(|app| {
            app.scripts.debugger.say(text.to_string_lossy(), false);
            Ok(())
        })
    })?)?;
    // Before a coroutine goes on or is closed. Returns whether it can.
    let own = Rc::clone(signals);
    host.set("watch", lua.create_function(move |_, thread: Thread| {
        if own.watch.held.borrow().iter().any(|held| is_same(held, &thread)) {
            return Err(mlua::Error::runtime("The debugger has stopped this coroutine."));
        }
        tell_lines(&thread, true);
        Ok(thread.is_resumable())
    })?)?;
    let own = Rc::clone(signals);
    host.set("note", lua.create_function(move |lua, (problem, ends, thread): (Value, bool, Option<Thread>)| {
        note(&own, lua, &problem, ends, thread);
        Ok(())
    })?)
}

/// Remembers an error and where it was, while that is still there.
fn note(signals: &Signals, lua: &Lua, problem: &Value, ends: bool, thread: Option<Thread>) {
    if signals.stop.get() {
        return;
    }
    let text = match problem {
        Value::Error(error) => error_text(error),
        Value::String(text) => text.to_string_lossy(),
        other => format!("error object is a {} value", other.type_name()),
    };
    let thread = thread.unwrap_or_else(|| lua.current_thread());
    let mut noted = signals.watch.failure.borrow_mut();
    // It comes by again on its way out.
    let mut failure = noted.take().filter(|failure| failure.text == text).unwrap_or(Failure { text, frames: Vec::new(), threads: Vec::new(), ends });
    if !failure.threads.iter().any(|other| is_same(other, &thread)) {
        frames(lua, &thread, &mut failure.frames);
        failure.threads.push(thread);
    }
    failure.ends |= ends;
    *noted = Some(failure);
}

/// Has Lua tell of lines and errors, or not.
pub(super) fn arm(lua: &Lua, on: bool) -> mlua::Result<()> {
    lua.named_registry_value::<Table>(HOST)?.get::<Function>("debug")?.call(on)
}

/// What is typed at a stopped script finds the variables of a function, and can
/// change them.
fn scope(lua: &Lua, frame: &Frame, count: u64) -> mlua::Result<Table> {
    let known = lua.create_table()?;
    // The innermost one of a name is the last.
    for variable in frame.shown_upvalues().chain(&frame.locals) {
        known.raw_set(variable.name.as_str(), lua.create_sequence_from([variable.value.clone()])?)?;
    }
    let set = lua.create_function(move |lua, (name, value): (String, Value)| {
        let Some((change, function)) = host::with(|app| {
            let debugger = &mut app.scripts.debugger;
            debugger.rows = None;
            let level = debugger.level;
            let Some(stopped) = debugger.stopped.as_mut().filter(|_| debugger.count == count) else {
                return Ok(None);
            };
            let is_over = stopped.run.is_none();
            let Some(frame) = stopped.frames.get_mut(level) else {
                return Ok(None);
            };
            if let Some(variable) = frame.locals.iter_mut().rfind(|variable| variable.name == name) {
                variable.value = value.clone();
                return Ok((!is_over).then(|| (Change::Local(frame.level.clone(), variable.number), None)));
            }
            let Some(variable) = frame.upvalues.iter_mut().find(|variable| variable.name == name) else {
                return Ok(None);
            };
            variable.value = value.clone();
            Ok(Some((Change::Upvalue(variable.number), frame.function.clone())))
        })? else {
            return Ok(());
        };
        match (change, function) {
            (Change::Local(level, number), _) => level.set_local(lua, number, value).map(drop),
            (Change::Upvalue(number), Some(function)) => stack::set_upvalue(lua, &function, number, &value),
            _ => Ok(()),
        }
    })?;
    lua.named_registry_value::<Table>(HOST)?.get::<Function>("scope")?.call((known, set, frame.globals(lua)))
}

enum Change {
    Local(Level, i32),
    Upvalue(i32),
}

impl App {
    pub(in crate::app) fn toggle_debugger(&mut self) {
        let opens = !self.scripts.debugger.open;
        self.scripts.debugger.open = opens;
        self.set_debugging(opens);
        // There is something to set breakpoints in from the start.
        if opens
            && self.scripts.debugger.shown.is_none()
            && let Some(path) = self.script_files.last()
        {
            let chunk = format!("@{}", path.display());
            self.scripts.debugger.show(&chunk, None);
        }
    }

    pub(in crate::app) fn is_debugging(&self) -> bool {
        self.scripts.signals.watch.on.get()
    }

    /// Whether scripts stop for the debugger.
    pub(in crate::app) fn set_debugging(&mut self, on: bool) {
        // Without a window nobody could go on.
        if self.scripts.headless || on == self.is_debugging() {
            return;
        }
        if !on {
            self.go_on_debugging(Next::Continue);
        }
        let watch = &self.scripts.signals.watch;
        watch.on.set(on);
        watch.missed.borrow_mut().clear();
        watch.failure.take();
        let scripts = &mut self.scripts;
        for run in scripts.busy.iter_mut().chain(&mut scripts.asking).chain(&mut scripts.ready) {
            run.step = None;
        }
        // Each script with a file has a Lua of its own.
        let luas = scripts.lua.iter().chain(scripts.own_luas.iter().map(|(_, lua)| lua));
        if let Some(error) = luas.filter_map(|lua| arm(lua, on).err()).next() {
            self.script_failed(&error);
        }
    }

    /// Whether there is a script that could be stopped.
    pub(in crate::app) fn is_script_busy(&self) -> bool {
        self.scripts.busy.is_some()
    }

    /// Has the script that is running stop where it is.
    pub(in crate::app) fn pause_script(&mut self) {
        if let Some(run) = self.scripts.busy.as_mut().filter(|_| self.scripts.signals.watch.on.get()) {
            run.step = Some(Step::Into(Why::Pause));
        }
    }

    /// Puts a script aside that has stopped, and all others with it.
    pub(super) fn hold(&mut self, run: Run, thread: Thread, why: Why, before: usize) {
        let lua = run.lua();
        // From the coroutine that has stopped to the first one, which goes on with it.
        let mut threads = vec![run.thread.clone()];
        while let Some(inner) = threads.last().filter(|last| !is_same(last, &thread)).and_then(|last| stack::inner(&lua, last)) {
            threads.push(inner);
        }
        let mut found = Vec::new();
        threads.iter().rev().for_each(|thread| frames(&lua, thread, &mut found));
        *self.scripts.signals.watch.held.borrow_mut() = threads;
        self.stop_at(Some(run), before, why, found);
    }

    /// Stops at an error that has just ended a script, if that was seen.
    pub(super) fn hold_failure(&mut self) {
        let failure = self.scripts.signals.watch.failure.take();
        if let Some(failure) = failure.filter(|failure| failure.ends && !failure.frames.is_empty())
            && self.is_debugging()
            && self.scripts.debugger.stopped.is_none()
        {
            self.stop_at(None, 0, Why::Error(failure.text), failure.frames);
        }
    }

    fn stop_at(&mut self, run: Option<Run>, before: usize, why: Why, frames: Vec<Frame>) {
        let scripts = &mut self.scripts;
        scripts.signals.watch.holds.set(true);
        let (ready, asking) = (std::mem::take(&mut scripts.ready), std::mem::take(&mut scripts.asking));
        scripts.debugger.count += 1;
        scripts.debugger.stopped = Some(Stopped { run, before, why, frames, ready, asking });
        scripts.debugger.look_at(0);
        scripts.debugger.comes_up = 2;
        self.ctx.request_repaint();
    }

    /// Goes on with the script that has stopped.
    pub(in crate::app) fn go_on_debugging(&mut self, next: Next) {
        let scripts = &mut self.scripts;
        let Some(mut stopped) = scripts.debugger.stopped.take() else {
            return;
        };
        scripts.debugger.rows = None;
        scripts.debugger.level = 0;
        let signals = &scripts.signals;
        signals.watch.holds.set(false);
        signals.watch.held.take();
        if let Some(mut run) = stopped.run {
            let at = stopped.frames.first().map(|frame| frame.level.thread().clone());
            let until = |out: i32| at.clone().map(|thread| {
                let depth = stack::depth(&thread) - out;
                Step::Until(thread, depth)
            });
            run.step = match next {
                Next::Continue | Next::Stop => None,
                Next::Into => Some(Step::Into(Why::Step)),
                Next::Over => until(0),
                Next::Out => until(1),
            };
            if next == Next::Stop {
                signals.stop.set(true);
                // Before it does what is in this line.
                signals.watch.ends.set(true);
                if let Some(at) = &at {
                    super::count_steps(at, 1);
                }
            }
            stopped.ready.insert(stopped.before.min(stopped.ready.len()), run);
        }
        stopped.ready.append(&mut scripts.ready);
        stopped.asking.append(&mut scripts.asking);
        (scripts.ready, scripts.asking) = (stopped.ready, stopped.asking);
        self.ctx.request_repaint();
    }

    /// Ends the script that has stopped, if it is in the Lua with this number.
    pub(in crate::app) fn end_stopped(&mut self, number: u64) {
        let Some(stopped) = &self.scripts.debugger.stopped else {
            return;
        };
        let before = stopped.before.min(stopped.ready.len());
        let is_over = stopped.run.is_none();
        if stopped.frames.first().is_none_or(|frame| number_of(&frame.lua()) != number) {
            return;
        }
        self.go_on_debugging(Next::Stop);
        if !is_over && let Some(run) = self.scripts.ready.remove(before) {
            self.go_on(run, None);
            self.scripts.signals.stop.set(false);
            self.scripts.signals.watch.ends.set(false);
        }
    }

    /// Runs a line where a script has stopped, or else like one in the console.
    pub(in crate::app) fn evaluate(&mut self, line: &str) {
        self.scripts.debugger.say(format!("> {line}"), false);
        let start = || -> mlua::Result<Run> {
            // In the Lua of that script, and so with what the user has allowed it.
            let lua = self.scripts.stopped_lua()?;
            let debugger = &self.scripts.debugger;
            let scope = debugger.frame().map(|frame| scope(&lua, frame, debugger.count)).transpose()?;
            let load = |text: &str| {
                let chunk = lua.load(text).set_name("=Lua").set_mode(mlua::chunk::ChunkMode::Text);
                match &scope {
                    Some(scope) => chunk.set_environment(scope.clone()),
                    None => chunk,
                }.into_function()
            };
            let line = load(&format!("return {line}")).or_else(|_| load(line))?;
            let evaluate = lua.named_registry_value::<Table>(HOST)?.get::<Function>("evaluate")?;
            Ok(Run { is_typed: true, ..Run::new("Lua", lua.create_thread(evaluate)?, line, &lua)? })
        };
        let start = { start }();
        match start {
            Ok(run) => self.scripts.ready.push_back(run),
            Err(error) => self.scripts.debugger.say(error_text(&error), true),
        }
        self.ctx.request_repaint();
    }

    /// What was typed is done.
    pub(super) fn evaluated(&mut self, error: Option<&mlua::Error>) {
        if let Some(error) = error {
            let text = if self.scripts.signals.stop.take() { t!("scripts.debugging.stopped").to_owned() } else { error_text(error) };
            self.scripts.debugger.say(text, true);
        }
        self.scripts.debugger.rows = None;
        // Functions share variables, and any of them can be another now.
        if let Some(stopped) = self.scripts.debugger.stopped.as_mut().filter(|stopped| stopped.run.is_some()) {
            for frame in &mut stopped.frames {
                if let Ok(now) = Frame::new(&frame.lua(), frame.level.clone()) {
                    *frame = now;
                }
            }
        }
    }

    /// Keeps the text of a script as it is now, whatever happens to its file.
    pub(super) fn keep_source(&mut self, chunk: &str, text: &str) {
        if !self.scripts.headless {
            self.scripts.debugger.sources.insert(chunk.to_owned(), Source::new(text, chunk));
        }
    }

    /// Looks whether the file that is shown has changed. The new text only shows once
    /// nothing runs that is made of the old one.
    pub(in crate::app) fn follow_source(&mut self) {
        let is_running = self.scripts.is_running() || !self.scripts.ready.is_empty();
        let debugger = &mut self.scripts.debugger;
        if debugger.looked.is_some_and(|last| last.elapsed() < LOOKS) {
            return;
        }
        debugger.looked = Some(Instant::now());
        let Some(chunk) = debugger.shown.clone() else {
            return;
        };
        let now = file(&chunk).and_then(|path| written(&path));
        match debugger.sources.get_mut(&chunk) {
            Some(source) if source.written == now || now.is_none() => source.has_changed = false,
            Some(source) if is_running => source.has_changed = true,
            _ => debugger.sources.extend(read(&chunk).map(|source| (chunk, source))),
        }
    }

    pub(in crate::app) fn breakpoints(&self, chunk: &str) -> BTreeSet<u32> {
        self.scripts.signals.watch.breakpoints.borrow().get(chunk.as_bytes()).cloned().unwrap_or_default()
    }

    /// Sets a breakpoint beside a line, or takes it away. In lines with nothing to do
    /// it goes to the next one that has something.
    pub(in crate::app) fn toggle_breakpoint(&mut self, line: u32) {
        let debugger = &self.scripts.debugger;
        let Some((chunk, source)) = debugger.shown.as_ref().zip(debugger.source()) else {
            return;
        };
        let mut breakpoints = self.scripts.signals.watch.breakpoints.borrow_mut();
        let lines = breakpoints.entry(chunk.clone().into_bytes()).or_default();
        if lines.remove(&line) {
            return;
        }
        let does_something = |text: &String| !text.trim().is_empty() && !text.trim_start().starts_with("--");
        let after = source.lines.iter().skip(line.saturating_sub(1) as usize);
        if let Some(further) = after.map(does_something).position(|does| does) {
            lines.insert(line + further as u32);
        }
    }

    /// The variables of the function that is looked at.
    pub(in crate::app) fn variables(&mut self) -> Rc<Vec<Row>> {
        if let Some(rows) = &self.scripts.debugger.rows {
            return Rc::clone(rows);
        }
        let Ok(lua) = self.scripts.stopped_lua() else {
            return Rc::default();
        };
        // Our objects have to ask the app, which has the rest of the debugger.
        let debugger = std::mem::take(&mut self.scripts.debugger);
        let rows = host::lend(self, || {
            let mut rows = Rows { lua: &lua, opened: &debugger.opened, rows: Vec::new() };
            if let Some(frame) = debugger.frame() {
                if rows.part(0, "locals", t!("scripts.debugging.locals"), frame.locals.is_empty()) {
                    rows.all(1, "locals", frame.locals.iter().map(|variable| (variable.name.as_str(), &variable.value)));
                }
                if rows.part(0, "upvalues", t!("scripts.debugging.upvalues"), frame.shown_upvalues().next().is_none()) {
                    rows.all(1, "upvalues", frame.shown_upvalues().map(|variable| (variable.name.as_str(), &variable.value)));
                }
                if rows.part(0, "globals", t!("scripts.debugging.globals"), false) {
                    let globals = frame.globals(&lua);
                    rows.globals(1, "globals", &globals, |name| !debugger.known.contains(name));
                    if rows.part(1, "globals of the app", t!("scripts.debugging.of_the_app"), false) {
                        rows.globals(2, "globals of the app", &globals, |name| debugger.known.contains(name));
                    }
                }
            }
            Rc::new(rows.rows)
        });
        self.scripts.debugger = debugger;
        self.scripts.debugger.rows = Some(Rc::clone(&rows));
        rows
    }
}

impl super::Scripts {
    /// Gets a new Lua ready for the debugger.
    pub(super) fn prepare_debugging(&mut self, lua: &Lua) -> mlua::Result<()> {
        let globals = lua.globals();
        self.debugger.known = globals.pairs::<Value, Value>().flatten().filter_map(|(name, _)| name.as_string().map(|name| name.to_string_lossy())).collect();
        if self.signals.watch.on.get() { arm(lua, true) } else { Ok(()) }
    }

    /// Has a script go on its way: right away, or after the one that has stopped.
    pub(super) fn queue(&mut self, run: Run) {
        match &mut self.debugger.stopped {
            Some(stopped) => stopped.ready.push_back(run),
            None => self.ready.push_back(run),
        }
    }

    /// The same for one that goes on before all others.
    pub(super) fn queue_first(&mut self, run: Run) {
        match &mut self.debugger.stopped {
            Some(stopped) if !run.is_typed => stopped.ready.push_front(run),
            _ => self.ready.push_front(run),
        }
    }

    /// The Lua of the script that has stopped, or else the one of those without files.
    fn stopped_lua(&mut self) -> mlua::Result<Lua> {
        match self.debugger.frame() {
            Some(frame) => Ok(frame.lua()),
            None => self.lua(),
        }
    }

    /// Whether a script stops at its first line.
    pub(super) fn first_step(&self) -> Option<Step> {
        self.signals.watch.on.get().then(|| Step::Into(Why::Start))
    }

    /// Has errors of a function be seen before all that has called it is gone.
    pub(super) fn watched(&self, lua: &Lua, function: Function) -> mlua::Result<Function> {
        match self.signals.watch.on.get() {
            true => lua.named_registry_value::<Table>(HOST)?.get::<Function>("watched")?.call(function),
            false => Ok(function),
        }
    }
}

#[cfg(test)]
mod tests {
    use eframe::egui::Context;

    use super::{super::tests::follow, *};
    use crate::app::Dialog;

    /// Goes on until a script stops or all are done.
    fn settle(app: &mut App) {
        for _ in 0..2000 {
            app.follow_scripts(&app.ctx.clone());
            let scripts = &app.scripts;
            if scripts.busy.is_none() && scripts.ready.is_empty() {
                return;
            }
        }
        panic!("no end");
    }

    /// A debugger with a script that has stopped at its first line.
    fn debugged(source: &str) -> App {
        let mut app = App::new(&Context::default());
        app.toggle_debugger();
        app.run_script("Test", source, "=test", &[]);
        settle(&mut app);
        app
    }

    /// Where the script has stopped: the lines of the stack.
    fn lines(app: &App) -> Vec<u32> {
        app.scripts.debugger.stopped.as_ref().map_or_else(Vec::new, |stopped| stopped.frames.iter().map(|frame| frame.line).collect())
    }

    fn why(app: &App) -> Option<Why> {
        app.scripts.debugger.stopped.as_ref().map(|stopped| stopped.why.clone())
    }

    fn go(app: &mut App, next: Next) -> Vec<u32> {
        app.go_on_debugging(next);
        settle(app);
        lines(app)
    }

    fn printed(app: &App) -> Vec<&str> {
        app.scripts.lines.iter().map(|line| line.text.as_str()).collect()
    }

    /// What something that is typed comes to.
    fn typed(app: &mut App, line: &str) -> String {
        app.scripts.debugger.said.clear();
        app.evaluate(line);
        settle(app);
        app.scripts.debugger.said.iter().skip(1).map(|line| line.text.as_str()).collect::<Vec<_>>().join("|")
    }

    const STEPS: &str = "local function add(a, b)\n  local sum = a + b\n  return sum\nend\nlocal x = add(1, 2)\nlocal y = add(x, 4)\nprint(x, y)";

    #[test]
    fn steps_go_into_over_and_out() {
        let mut app = debugged(STEPS);
        assert_eq!((lines(&app), why(&app)), (vec![4], Some(Why::Start)));
        assert_eq!(go(&mut app, Next::Over), [5]);
        assert_eq!(go(&mut app, Next::Over), [6]);
        assert_eq!(go(&mut app, Next::Into), [2, 6]);
        assert_eq!(app.scripts.debugger.stopped.as_ref().unwrap().frames[0].name, "add");
        assert_eq!(go(&mut app, Next::Into), [3, 6]);
        // The rest of that line has no line of its own.
        assert_eq!(go(&mut app, Next::Out), [7]);
        assert_eq!(why(&app), Some(Why::Step));
        assert_eq!(go(&mut app, Next::Over), []);
        assert_eq!(printed(&app), ["3\t7"]);
        // The next one stops again.
        app.run_script("Test", STEPS, "=test", &[]);
        settle(&mut app);
        assert_eq!(lines(&app), [4]);
        assert_eq!(go(&mut app, Next::Continue), []);
        assert!(!app.scripts.is_running() && app.dialog.is_none());
        // Scripts can open and close it, and it can all end anywhere.
        app.run_lua("app.command.Debugger()");
        settle(&mut app);
        go(&mut app, Next::Continue);
        assert!(!app.is_debugging() && !app.scripts.debugger.open);
        app.run_lua("app.command.Debugger()");
        settle(&mut app);
        app.run_lua("coroutine.wrap(function() local x = 1 end)()");
        settle(&mut app);
        go(&mut app, Next::Into);
        assert_eq!(typed(&mut app, "app.command.Debugger()"), "true");
        assert!(!app.scripts.is_running() && !app.is_debugging());
        drop(debugged(STEPS));
    }

    #[test]
    fn nobody_else_goes_on_with_a_stopped_coroutine() {
        let mut app = debugged("main = coroutine.running()\nco = coroutine.create(function()\n  local x = 1\n  return x\nend)\nprint(coroutine.resume(co))");
        app.toggle_breakpoint(4);
        assert_eq!(go(&mut app, Next::Continue), [4, 6]);
        for line in ["coroutine.resume(co)", "coroutine.resume(main)", "coroutine.close(co)", "coroutine.close(main)"] {
            assert_eq!(typed(&mut app, line), "The debugger has stopped this coroutine.", "{line}");
        }
        assert_eq!(typed(&mut app, "x, coroutine.resume(coroutine.create(function() return 2 end))"), "1\ttrue\t2");
        assert_eq!(go(&mut app, Next::Continue), []);
        assert_eq!(printed(&app), ["true\t1"]);
    }

    #[test]
    fn breakpoints_stop_everywhere() {
        let source = "local function inner()\n  for i = 1, 2 do\n    -- a comment\n\n    coroutine.yield(i)\n  end\nend\nlocal co = coroutine.create(inner)\nprint(coroutine.resume(co))\nlocal ok = pcall(function()\n  print(coroutine.resume(co))\nend)\nprint(ok, coroutine.wrap(function() return 5 end)())";
        let mut app = App::new(&Context::default());
        app.toggle_debugger();
        app.keep_source("=test", source);
        app.scripts.debugger.show("=test", None);
        // There is nothing to do in that line.
        app.toggle_breakpoint(3);
        assert_eq!(app.breakpoints("=test"), BTreeSet::from([5]));
        app.run_script("Test", source, "=test", &[]);
        settle(&mut app);
        assert_eq!(go(&mut app, Next::Continue), [5, 9]);
        assert_eq!(why(&app), Some(Why::Breakpoint));
        assert_eq!(go(&mut app, Next::Continue), [5, 11, 10]);
        assert_eq!(printed(&app), ["true\t1"]);
        // Out of a coroutine that waits.
        assert_eq!(go(&mut app, Next::Over), [12, 10]);
        app.toggle_breakpoint(5);
        app.toggle_breakpoint(13);
        assert_eq!(go(&mut app, Next::Continue), [13]);
        assert_eq!(go(&mut app, Next::Into), [13, 13]);
        // They stay when the debugger is closed, but nothing stops.
        app.toggle_debugger();
        settle(&mut app);
        assert!(printed(&app) == ["true\t1", "true\t2", "true\t5"] && app.scripts.debugger.stopped.is_none());
        app.run_script("Test", source, "=test", &[]);
        settle(&mut app);
        assert!(app.scripts.debugger.stopped.is_none() && app.breakpoints("=test") == BTreeSet::from([13]));
    }

    #[test]
    fn it_says_where_it_can_not_stop() {
        let mut app = debugged("local list = { 3, 1, 2 }\ntable.sort(list, function(a, b)\n  return a < b\nend)\nlocal s = ('ab'):gsub('.', function(c)\n  return c:upper()\nend)\nprint(list[1], s)");
        app.toggle_breakpoint(3);
        app.toggle_breakpoint(6);
        assert_eq!(go(&mut app, Next::Continue), []);
        let text = |line| format!("The debugger can't stop at test:{line}, as the script is called by something like table.sort there.");
        assert_eq!(printed(&app), [text(3).as_str(), text(6).as_str(), "1\tAB"]);
        assert!(!app.scripts.failed);
    }

    #[test]
    fn errors_stop_before_the_stack_is_gone() {
        let fail = "local function fail(n)\n  local kept = n * 2\n  error('no')\nend\n";
        for (source, stack) in [
            ("fail(4)", vec![3, 5]),
            ("app.transaction(function() fail(4) end)", vec![3, 5, 5]),
            ("coroutine.wrap(function() fail(4) end)()", vec![3, 5, 5]),
            ("coroutine.wrap(function() coroutine.wrap(fail)(4) end)()", vec![3, 5, 5]),
            ("table.sort({ 1, 2 }, function() fail(4) end)", vec![3, 5, 5]),
        ] {
            let mut app = debugged(&format!("{fail}{source}"));
            app.go_on_debugging(Next::Continue);
            settle(&mut app);
            assert_eq!((lines(&app), why(&app)), (stack, Some(Why::Error("test:3: no".into()))), "{source}");
            assert_eq!(typed(&mut app, "n, kept"), "4\t8", "{source}");
            assert_eq!(printed(&app), ["test:3: no"], "{source}");
            assert_eq!(go(&mut app, Next::Continue), []);
            assert_eq!(printed(&app).len(), 1);
        }
        // What the script catches is its own thing, and so are syntax errors.
        for source in ["print(pcall(error, 'a'))", "print(coroutine.resume(coroutine.create(function() error('a') end)))", "x = = 1"] {
            let mut app = App::new(&Context::default());
            app.toggle_debugger();
            app.run_script("Test", source, "=test", &[]);
            settle(&mut app);
            assert_eq!(go(&mut app, Next::Continue), [], "{source}");
        }
        // Those of our functions, and those that leave little room.
        let mut app = debugged("local p = Point(1, 2)\np:nothing()");
        assert_eq!(go(&mut app, Next::Continue), [2]);
        let mut app = debugged("local function f(n)\n return 1 + f(n + 1)\nend\nf(1)");
        app.go_on_debugging(Next::Continue);
        settle(&mut app);
        assert!(printed(&app)[0].contains("stack overflow"), "{:?}", printed(&app));
        assert!(app.scripts.debugger.stopped.as_ref().is_none_or(|stopped| stopped.frames.len() == MOST_FRAMES));
        go(&mut app, Next::Continue);
        assert!(!app.scripts.is_running());
    }

    #[test]
    fn variables_are_read_as_they_are() {
        let source = "local ran = 0
local function run() ran = ran + 1 end
mine = { b = 2, a = 'x\\n', 7 }
local odd = setmetatable({ 1 }, { __index = run, __tostring = run, __len = run, __pairs = run, __name = 'Odd' })
local sprite, point, nothing = app.sprite, Point(3, 4), nil
local function look(a, ...)
  return ran, odd, a
end
look(1.5, 'more')";
        let mut app = App::new(&Context::default());
        app.toggle_debugger();
        app.run_script("Test", &format!("Sprite(8, 6)\n{source}"), "=test", &[]);
        settle(&mut app);
        app.toggle_breakpoint(8);
        assert_eq!(go(&mut app, Next::Continue), [8, 10]);
        let rows = |app: &mut App| app.variables().iter().map(|row| format!("{}{}: {}", " ".repeat(row.depth), row.name, row.value)).collect::<Vec<_>>();
        assert_eq!(rows(&mut app), ["Locals: ", " a: 1.5", " ... 1: \"more\"", "Upvalues: ", " ran: 0", " odd: table, 1 entry", "Globals: "]);
        app.scripts.debugger.open_row("upvalues/1 odd");
        app.scripts.debugger.open_row("globals");
        app.scripts.debugger.open_row("globals/mine");
        let all = rows(&mut app);
        assert_eq!(all[5..], [" odd: table, 1 entry", "  [1]: 1", "  (metatable): table, 5 entries", "Globals: ", " mine: table, 3 entries", "  [1]: 7", "  a: \"x\\n\"", "  b: 2", " Of the app: "], "{all:?}");
        app.scripts.debugger.look_at(1);
        app.scripts.debugger.open_row("locals/3 sprite");
        app.scripts.debugger.open_row("locals/4 point");
        let all = rows(&mut app);
        for row in [" run: function, test:3", " sprite: Sprite \"Untitled.aseprite\"", "  width: 8", " point: Point{ x=3, y=4 }", "  y: 4", " nothing: nil"] {
            assert!(all.iter().any(|other| other == row), "{row}: {all:?}");
        }
        app.scripts.debugger.open_row("globals of the app");
        assert!(rows(&mut app).iter().any(|row| row == "  print: function of the app"));
        // Nothing of the script has run for that.
        assert_eq!(typed(&mut app, "ran"), "0");
        // Things can be gone.
        app.scripts.debugger.open_row("locals/3 sprite");
        typed(&mut app, "sprite:close()");
        assert!(rows(&mut app).iter().any(|row| row.starts_with(" sprite: Sprite")));
    }

    #[test]
    fn what_is_typed_runs_where_it_has_stopped() {
        let mut app = debugged("local up = 1\nshared = 'g'\nlocal function f(a)\n  local a = a + up\n  return a, up\nend\nprint(f(5))\nprint(up, shared)");
        app.toggle_breakpoint(5);
        assert_eq!(go(&mut app, Next::Continue), [5, 7]);
        assert_eq!(typed(&mut app, "a, up, shared, nothing"), "6\t1\tg\tnil");
        assert_eq!(typed(&mut app, "a = a * 10"), "");
        assert_eq!(typed(&mut app, "up = 7 shared = up new = 1 return a"), "60");
        assert_eq!(typed(&mut app, "a.b.c"), "Lua:1: attempt to index a number value (global 'a')");
        assert_eq!(typed(&mut app, "x x"), "Lua:1: syntax error near 'x'");
        app.scripts.debugger.look_at(1);
        assert_eq!(typed(&mut app, "a, up"), "nil\t7");
        // It can ask, and take long, and be stopped, while the script waits.
        app.evaluate("app.alert('x')");
        settle(&mut app);
        assert!(matches!(app.dialog, Some(Dialog::Script)) && app.scripts.asking.len() == 1);
        app.close_script_dialog();
        app.dialog = None;
        settle(&mut app);
        app.scripts.debugger.said.clear();
        app.evaluate("while true do end");
        app.follow_scripts(&app.ctx.clone());
        assert!(app.scripts.busy.is_some());
        app.close_script_dialog();
        settle(&mut app);
        assert_eq!(app.scripts.debugger.said.back().unwrap().text, "Stopped");
        // It gets no further than scripts do, and what it leaves behind does nothing.
        assert_eq!(typed(&mut app, "getmetatable(_ENV), debug.getlocal, debug.sethook, debug.getupvalue"), "false\tnil\tnil\tnil");
        assert_eq!(typed(&mut app, "later = function() up = 9 end"), "");
        assert_eq!(go(&mut app, Next::Continue), []);
        assert_eq!(printed(&app), ["60\t7", "7\t7"]);
        app.run_lua("later()");
        settle(&mut app);
        go(&mut app, Next::Continue);
        assert!(!app.scripts.is_running() && printed(&app).len() == 2);
        assert_eq!(typed(&mut app, "1 + 1"), "2");
    }

    #[test]
    fn a_stopped_script_can_be_ended() {
        // Not even the rest of the line runs, also if that is only a call.
        let source = "app.transaction(function()\n  app.layer.name = 'a'\n  app.command.NewLayer{\n    name='b',\n  }\n  app.layer.name = 'c'\nend)\nprint('no')";
        for line in 1..=6 {
            let mut app = App::new(&Context::default());
            app.run_lua("Sprite(4, 4) app.layer.name = 'old'");
            settle(&mut app);
            app.toggle_debugger();
            app.run_script("Test", source, "=test", &[]);
            settle(&mut app);
            for _ in 0..line {
                go(&mut app, Next::Into);
            }
            assert!(!lines(&app).is_empty());
            assert_eq!(go(&mut app, Next::Stop), []);
            assert_eq!(printed(&app), ["Stopped"], "{line}");
            assert_eq!(app.project.doc.sprite().layers().len(), 1);
            assert_eq!(app.project.doc.sprite().layers()[0].name, "old", "{line}");
            // The next one is not stopped.
            app.toggle_debugger();
            app.run_lua("print(app.layer.name)");
            settle(&mut app);
            assert_eq!(printed(&app)[1], "old");
        }
        // Whatever it catches.
        let mut app = debugged("while true do\n  pcall(function()\n    x = 1\n  end)\nend");
        go(&mut app, Next::Into);
        app.go_on_debugging(Next::Stop);
        settle(&mut app);
        assert_eq!(printed(&app), ["Stopped"]);
        // Also on the way to where a step ends, which never comes.
        let mut app = debugged("local function f()\n  while true do pcall(error) end\nend\nf()\nprint('no')");
        assert_eq!(go(&mut app, Next::Into), [4]);
        app.go_on_debugging(Next::Over);
        for _ in 0..3 {
            app.follow_scripts(&app.ctx.clone());
        }
        assert!(app.is_script_busy() && app.scripts.debugger.stopped.is_none());
        app.close_script_dialog();
        settle(&mut app);
        assert!(!app.is_script_busy() && lines(&app).is_empty());
        assert_eq!(printed(&app), ["Stopped"]);
    }

    #[test]
    fn long_scripts_can_be_paused() {
        let mut app = debugged("local n = 0\nwhile not done do\n  n = n + 1\nend\nprint('done')");
        app.go_on_debugging(Next::Continue);
        app.follow_scripts(&app.ctx.clone());
        assert!(app.is_script_busy() && matches!(app.dialog, Some(Dialog::Script)));
        app.pause_script();
        settle(&mut app);
        assert!(why(&app) == Some(Why::Pause) && app.dialog.is_none());
        assert_eq!(typed(&mut app, "n > 10"), "true");
        typed(&mut app, "done = true");
        assert_eq!(go(&mut app, Next::Continue), []);
        assert_eq!(printed(&app), ["done"]);
        // The debugger can come and go while one runs, also in a coroutine.
        let mut app = App::new(&Context::default());
        app.run_script("Test", "coroutine.wrap(function()\n while not done do\n  x = 1\n end\nend)()", "=test", &[]);
        app.follow_scripts(&app.ctx.clone());
        app.toggle_debugger();
        app.pause_script();
        settle(&mut app);
        assert_eq!(lines(&app).len(), 2);
        app.toggle_debugger();
        app.follow_scripts(&app.ctx.clone());
        assert!(app.is_script_busy() && app.scripts.debugger.stopped.is_none());
        app.close_script_dialog();
        follow(&mut app);
    }

    #[test]
    fn others_wait_for_a_stopped_script() {
        let mut app = debugged("app.sprite.events:on('change', function(ev)\n  heard = (heard or 0) + 1\nend)\napp.layer.name = 'a'\nprint(heard)");
        // Without a sprite there is nothing to listen to.
        assert_eq!(go(&mut app, Next::Stop), []);
        let source = "app.sprite.events:on('change', function(ev)\n  heard = (heard or 0) + 1\nend)\napp.layer.name = 'a'\nprint(heard)";
        app.scripts.lines.clear();
        app.run_script("Test", &format!("Sprite(4, 4) {source}"), "=test", &[]);
        settle(&mut app);
        app.toggle_breakpoint(2);
        assert_eq!(go(&mut app, Next::Continue), [2]);
        app.run_lua("print('other')");
        settle(&mut app);
        assert!(printed(&app).is_empty());
        // The user goes on with everything else, and commands do not wait for listeners.
        app.project.doc.add_layer();
        app.toggle_breakpoint(2);
        app.go_on_debugging(Next::Continue);
        settle(&mut app);
        // That one stops as well, at its start.
        assert_eq!((printed(&app), why(&app)), (vec!["2"], Some(Why::Start)));
        go(&mut app, Next::Continue);
        assert_eq!(printed(&app), ["2", "other"]);
        assert_eq!(typed(&mut app, "heard"), "2");
    }

    #[test]
    fn lines_only_count_while_debugging() {
        let mut app = App::new(&Context::default());
        let tells = |app: &App| {
            let thread = &app.scripts.busy.as_ref().unwrap().thread;
            // SAFETY: It only looks at a number.
            unsafe { ffi::lua_gethookmask(thread.state()) & ffi::LUA_MASKLINE != 0 }
        };
        let source = "while true do local x = 1 end";
        app.run_script("Test", source, "=test", &[]);
        app.follow_scripts(&app.ctx.clone());
        assert!(!tells(&app));
        app.toggle_debugger();
        app.follow_scripts(&app.ctx.clone());
        assert!(tells(&app));
        app.toggle_debugger();
        app.follow_scripts(&app.ctx.clone());
        assert!(!tells(&app));
        app.close_script_dialog();
        follow(&mut app);
        // Without a window there is no debugger.
        let mut app = App::without_window();
        app.set_debugging(true);
        assert!(!app.is_debugging());
    }

    /// Allows whatever a script asks for.
    fn allow(app: &mut App) {
        assert!(matches!(app.scripts.asking.last().and_then(|run| run.waits.as_ref()), Some(super::super::Request::Access(_))));
        app.answer_access(true);
        app.dialog = None;
        settle(app);
    }

    #[test]
    fn each_script_is_debugged_where_it_runs() {
        let folder = std::env::temp_dir().join(format!("sprite-debugging-luas-{}", std::process::id()));
        let _ = fs::remove_dir_all(&folder);
        fs::create_dir_all(&folder).unwrap();
        let write = |name: &str, text: &str| {
            fs::write(folder.join(name), text).unwrap();
            folder.join(name)
        };
        let part = write("part.lua", "local value = 5\nreturn value");
        let one = write("one.lua", &format!("mine = 1\nlocal got = dofile({:?})\nlocal function f()\n  return got + mine\nend\nprint(f())", part.display().to_string()));
        let two = write("two.lua", "mine = 2\ncoroutine.wrap(function()\n  mine = 3\nend)()\nerror('two')");
        let mut app = App::new(&Context::default());
        app.toggle_debugger();
        let set = |app: &mut App, path: &Path, line| {
            app.scripts.debugger.show(&format!("@{}", path.display()), None);
            app.toggle_breakpoint(line);
        };
        set(&mut app, &fs::canonicalize(&part).unwrap(), 2);
        set(&mut app, &one, 4);
        set(&mut app, &two, 3);

        app.run_script_file(&one);
        settle(&mut app);
        assert_eq!(lines(&app), [1]);
        // Another one that starts meanwhile waits, and stops in its own turn.
        app.run_script_file(&two);
        settle(&mut app);
        assert_eq!(app.scripts.own_luas.len(), 2);
        app.go_on_debugging(Next::Continue);
        settle(&mut app);
        // It asks for the other file, and the second script comes to its first line.
        assert_eq!((lines(&app), why(&app)), (vec![1], Some(Why::Start)));
        assert_eq!(go(&mut app, Next::Continue), [3, 4]);
        assert_eq!(typed(&mut app, "mine"), "2");
        assert_eq!(go(&mut app, Next::Continue), [5]);
        assert!(matches!(why(&app), Some(Why::Error(text)) if text.ends_with("two.lua:5: two")));
        assert_eq!(typed(&mut app, "mine"), "3");
        app.go_on_debugging(Next::Continue);
        settle(&mut app);
        allow(&mut app);
        // In the file that it has loaded.
        assert_eq!((lines(&app), why(&app)), (vec![2, 2], Some(Why::Breakpoint)));
        assert_eq!(app.scripts.debugger.source().unwrap().lines[1], "return value");
        assert_eq!(typed(&mut app, "value, mine"), "5\t1");

        // What is typed may do what this script may, and asks for the rest in its name.
        app.scripts.debugger.said.clear();
        app.evaluate(&format!("io.open({:?}):read(3)", one.display().to_string()));
        settle(&mut app);
        let Some(super::super::Request::Access(_)) = app.scripts.asking.last().and_then(|run| run.waits.as_ref()) else {
            panic!("it did not ask");
        };
        let owner = |lua: &Lua| super::super::access::number_of(lua);
        assert_eq!(owner(&app.scripts.asking.last().unwrap().lua()), owner(&app.scripts.own_luas[0].1));
        app.answer_access(false);
        app.dialog = None;
        settle(&mut app);
        // That only ends what was typed.
        assert_eq!(app.scripts.debugger.said.back().unwrap().text, "Stopped");
        assert_eq!(lines(&app), [2, 2]);
        assert_eq!(go(&mut app, Next::Continue), [4, 6]);
        assert_eq!(go(&mut app, Next::Stop), []);
        assert_eq!(printed(&app).last(), Some(&"Stopped"));

        // It is the same Lua the next time, which the debugger has left alone since.
        app.toggle_debugger();
        app.scripts.lines.clear();
        app.run_script_file(&one);
        settle(&mut app);
        if !app.scripts.asking.is_empty() {
            allow(&mut app);
        }
        assert_eq!((printed(&app), app.scripts.own_luas.len()), (vec!["6"], 2));
        fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn files_can_change_while_a_script_has_stopped() {
        let folder = std::env::temp_dir().join(format!("sprite-debugging-{}", std::process::id()));
        let _ = fs::remove_dir_all(&folder);
        fs::create_dir_all(&folder).unwrap();
        let path = folder.join("one.lua");
        fs::write(&path, "local a = 1\r\nprint(a)").unwrap();
        let mut app = App::new(&Context::default());
        app.toggle_debugger();
        app.run_script_file(&path);
        settle(&mut app);
        let look = |app: &mut App| {
            app.scripts.debugger.looked = None;
            app.follow_source();
            let source = app.scripts.debugger.source().unwrap();
            (source.lines.clone(), source.has_changed)
        };
        let old = vec!["local a = 1".to_owned(), "print(a)".to_owned()];
        assert_eq!(look(&mut app), (old.clone(), false));
        fs::write(&path, "print('new')").unwrap();
        fs::File::options().write(true).open(&path).unwrap().set_modified(SystemTime::now() + Duration::from_secs(5)).unwrap();
        assert_eq!(look(&mut app), (old.clone(), true));
        assert_eq!(go(&mut app, Next::Over), [2]);
        fs::remove_file(&path).unwrap();
        assert_eq!(look(&mut app), (old, false));
        fs::write(&path, "print('newer')").unwrap();
        assert_eq!(go(&mut app, Next::Continue), []);
        assert_eq!(look(&mut app).0, ["print('newer')"]);
        // One that is not a file, and one that is made of its name.
        app.scripts.debugger.show("@/nowhere/at all.lua", None);
        assert!(app.scripts.debugger.source().is_none());
        app.toggle_breakpoint(1);
        app.run_lua("load('local x = 1\\nreturn x')()");
        settle(&mut app);
        assert_eq!(go(&mut app, Next::Into), [1, 1]);
        assert_eq!(app.scripts.debugger.source().unwrap().lines.len(), 2);
        go(&mut app, Next::Continue);
        fs::remove_dir_all(&folder).unwrap();
    }
}
