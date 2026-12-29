//! What is on the stack of a script: functions, where they are and their variables.
//!
//! The functions of the prelude are ours. They hold on to what scripts must not get
//! at, so scripts see neither them nor what is in them.

use std::{
    ffi::{CStr, c_int},
    mem,
};

use mlua::{Function, Lua, Thread, Value, ffi};

/// What our own functions in Lua are loaded as, and those of the library that we have
/// Lua from.
const OWN: &str = "=prelude";
const LIBRARY: &str = "=__mlua";
/// Up to where our functions are left out when levels are counted.
const DEEPEST: c_int = 1000;

/// A function that is running, by its place on the stack of a coroutine.
pub(super) struct Level {
    thread: Thread,
    place: ffi::lua_Debug,
}

impl Clone for Level {
    fn clone(&self) -> Self {
        // SAFETY: It only has numbers and pointers, which nobody frees.
        Self { thread: self.thread.clone(), place: unsafe { std::ptr::read(&raw const self.place) } }
    }
}

/// What Lua says about a function.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Info {
    /// The name of its file after `@`, any other name after `=`, or else its text.
    pub(super) source: Vec<u8>,
    pub(super) short: String,
    pub(super) what: String,
    /// Which line it is at, or -1.
    pub(super) line: c_int,
    pub(super) first: c_int,
    pub(super) last: c_int,
    pub(super) name: Option<String>,
    pub(super) kind: String,
    pub(super) upvalues: u8,
    pub(super) parameters: u8,
    pub(super) is_vararg: bool,
    pub(super) is_tail_call: bool,
}

/// # Safety
/// The text has to be one that Lua still has, or null.
unsafe fn text(text: *const std::ffi::c_char) -> Option<String> {
    // SAFETY: See above.
    (!text.is_null()).then(|| unsafe { CStr::from_ptr(text) }.to_string_lossy().into_owned())
}

/// Whether a source is that of our own functions.
///
/// # Safety
/// `place` has to be filled in with `S`, and its function still be there.
unsafe fn is_own(place: &ffi::lua_Debug) -> bool {
    // SAFETY: See above.
    let source = if place.source.is_null() { c"" } else { unsafe { CStr::from_ptr(place.source) } };
    source.to_bytes() == OWN.as_bytes() || source.to_bytes().starts_with(LIBRARY.as_bytes())
}

/// # Safety
/// `place` has to be filled in with `nSltu`, and its function still be there.
unsafe fn info(place: &ffi::lua_Debug) -> Info {
    // SAFETY: See above.
    unsafe {
        let source = match place.source.is_null() {
            true => Vec::new(),
            false => std::slice::from_raw_parts(place.source.cast::<u8>(), place.srclen).to_vec(),
        };
        let mut info = Info {
            source,
            short: text(place.short_src.as_ptr()).unwrap_or_default(),
            what: text(place.what).unwrap_or_default(),
            line: place.currentline,
            first: place.linedefined,
            last: place.lastlinedefined,
            name: text(place.name),
            kind: text(place.namewhat).unwrap_or_default(),
            upvalues: place.nups,
            parameters: place.nparams,
            is_vararg: place.isvararg != 0,
            is_tail_call: place.istailcall != 0,
        };
        // Those are like any other function that the app has.
        if info.what == "C" || is_own(place) {
            (info.source, info.short, info.what) = (b"=[C]".to_vec(), "[C]".into(), "C".into());
            (info.line, info.first, info.last) = (-1, -1, -1);
            (info.upvalues, info.parameters, info.is_vararg) = (0, 0, true);
        }
        info
    }
}

impl Level {
    /// The function at a level, with ours. 0 is the innermost.
    pub(super) fn any(thread: &Thread, level: c_int) -> Option<Self> {
        // SAFETY: Plain numbers and pointers, which Lua fills in. The state is there for
        // as long as the thread, and looking at it changes nothing.
        unsafe {
            let mut place: ffi::lua_Debug = mem::zeroed();
            if level < 0 || ffi::lua_getstack(thread.state(), level, &raw mut place) == 0 {
                return None;
            }
            ffi::lua_getinfo(thread.state(), c"nSltu".as_ptr(), &raw mut place);
            Some(Self { thread: thread.clone(), place })
        }
    }

    pub(super) fn thread(&self) -> &Thread {
        &self.thread
    }

    pub(super) fn is_own(&self) -> bool {
        // SAFETY: It was filled in, and nobody has gone on with the coroutine since.
        unsafe { is_own(&self.place) }
    }

    pub(super) fn info(&self) -> Info {
        // SAFETY: It was filled in, and nobody has gone on with the coroutine since.
        unsafe { info(&self.place) }
    }

    /// Whether it is a function of a script.
    pub(super) fn is_scripts(&self) -> bool {
        self.info().what != "C"
    }

    /// The function, if it is one of a script.
    pub(super) fn function(&self, lua: &Lua) -> mlua::Result<Option<Function>> {
        if !self.is_scripts() {
            return Ok(None);
        }
        let (from, mut place) = (self.thread.state(), self.clone().place);
        // SAFETY: There is room for it, and it goes from the one stack to the other.
        unsafe {
            lua.exec_raw((), |state| {
                ffi::luaL_checkstack(state, 2, std::ptr::null());
                ffi::luaL_checkstack(from, 2, std::ptr::null());
                ffi::lua_getinfo(from, c"f".as_ptr(), &raw mut place);
                if from != state {
                    ffi::lua_xmove(from, state, 1);
                }
            })
        }
    }

    /// A variable of a function of a script, by its number. What is more than it was
    /// given has numbers below 0.
    pub(super) fn local(&self, lua: &Lua, number: c_int) -> mlua::Result<Option<(String, Value)>> {
        if self.is_scripts() { self.any_local(lua, number) } else { Ok(None) }
    }

    /// The same, but also for our functions.
    fn any_local(&self, lua: &Lua, number: c_int) -> mlua::Result<Option<(String, Value)>> {
        let (from, place) = (self.thread.state(), &raw const self.place);
        let mut name = None;
        // SAFETY: There is room for it, and it goes from the one stack to the other.
        let value: Value = unsafe {
            lua.exec_raw((), |state| {
                ffi::luaL_checkstack(state, 2, std::ptr::null());
                ffi::luaL_checkstack(from, 2, std::ptr::null());
                name = text(ffi::lua_getlocal(from, place, number));
                if name.is_some() && from != state {
                    ffi::lua_xmove(from, state, 1);
                }
            })?
        };
        // Those are what Lua is in the middle of calculating.
        Ok(name.filter(|name| name != "(temporary)").map(|name| (name, value)))
    }

    /// Changes a variable, and returns its name if there is such a one.
    pub(super) fn set_local(&self, lua: &Lua, number: c_int, value: Value) -> mlua::Result<Option<String>> {
        // Lua itself counts on what is in those of loops.
        let Some((name, _)) = self.local(lua, number)?.filter(|(name, _)| !name.starts_with('(') || name == "(vararg)") else {
            return Ok(None);
        };
        let (to, place) = (self.thread.state(), &raw const self.place);
        // SAFETY: The variable is there, as was just seen, so the value is taken.
        unsafe {
            lua.exec_raw::<()>(value, |state| {
                if to != state {
                    ffi::luaL_checkstack(to, 2, std::ptr::null());
                    ffi::lua_xmove(state, to, 1);
                }
                ffi::lua_setlocal(to, place, number);
            })?;
        }
        Ok(Some(name))
    }
}

/// The level among all that a script means, for which ours are not there.
pub(super) fn level_of(thread: &Thread, level: c_int) -> c_int {
    let (mut place, mut left) = (0, level);
    while place < DEEPEST {
        match Level::any(thread, place) {
            Some(own) if own.is_own() => {}
            Some(_) if left > 0 => left -= 1,
            _ => return place.saturating_add(left),
        }
        place += 1;
    }
    place.saturating_add(left)
}

/// What Lua says about a function that is not running.
pub(super) fn info_of(lua: &Lua, function: &Function) -> mlua::Result<Info> {
    // SAFETY: Plain numbers and pointers, which Lua fills in. They stay for as long as
    // the function.
    unsafe {
        let mut place: ffi::lua_Debug = mem::zeroed();
        lua.exec_raw::<()>(function, |state| {
            ffi::lua_getinfo(state, c">nSltu".as_ptr(), &raw mut place);
        })?;
        Ok(info(&place))
    }
}

/// The lines of a function of a script where something is done, as the keys.
pub(super) fn active_lines(lua: &Lua, function: &Function) -> mlua::Result<Value> {
    if info_of(lua, function)?.what == "C" {
        return Ok(Value::Nil);
    }
    // SAFETY: It takes the function and puts a table in its place.
    unsafe {
        let mut place: ffi::lua_Debug = mem::zeroed();
        lua.exec_raw(function, |state| {
            ffi::lua_getinfo(state, c">L".as_ptr(), &raw mut place);
        })
    }
}

/// The functions that are running as a text, in the words of Lua. The level is one
/// among all.
pub(super) fn traceback(lua: &Lua, thread: &Thread, level: c_int) -> mlua::Result<String> {
    let from = thread.state();
    // SAFETY: It only adds a text.
    let text: mlua::LuaString = unsafe {
        lua.exec_raw((), |state| {
            // This one is itself running there.
            let level = level.saturating_add(c_int::from(from == state));
            ffi::luaL_traceback(state, from, std::ptr::null(), level);
        })?
    };
    let text = text.to_string_lossy();
    let mut kept = String::new();
    let mut is_own = false;
    for line in text.lines() {
        // What it says after a function is about that.
        let is_note = line.trim_start().starts_with("(...tail");
        is_own = line.starts_with("\tprelude:") || line.starts_with("\t__mlua") || is_own && is_note;
        if !is_own {
            if !kept.is_empty() {
                kept.push('\n');
            }
            kept.push_str(line);
        }
    }
    Ok(kept)
}

/// How many functions are running in a coroutine, one in another, with ours.
pub(super) fn depth(thread: &Thread) -> c_int {
    let (mut low, mut high) = (0, 1);
    while has_level(thread, high - 1) {
        (low, high) = (high, high.saturating_mul(2));
    }
    // It has that of `low` and not that of `high`, counted from 1.
    while high - low > 1 {
        let middle = low + (high - low) / 2;
        if has_level(thread, middle - 1) { low = middle } else { high = middle }
    }
    low
}

/// Whether so many functions are running, and one more.
pub(super) fn has_level(thread: &Thread, level: c_int) -> bool {
    // SAFETY: Like in `Level::any`.
    unsafe {
        let mut place: ffi::lua_Debug = mem::zeroed();
        level >= 0 && ffi::lua_getstack(thread.state(), level, &raw mut place) != 0
    }
}

/// Tells the source and the line of the function that runs, unless it is ours.
pub(super) fn here<R>(thread: &Thread, look: impl FnOnce(&[u8], u32) -> R) -> Option<R> {
    // SAFETY: Like in `Level::any`. The text is there while the function runs.
    unsafe {
        let mut place: ffi::lua_Debug = mem::zeroed();
        if ffi::lua_getstack(thread.state(), 0, &raw mut place) == 0 {
            return None;
        }
        ffi::lua_getinfo(thread.state(), c"Sl".as_ptr(), &raw mut place);
        if place.source.is_null() || place.currentline <= 0 || is_own(&place) {
            return None;
        }
        let source = std::slice::from_raw_parts(place.source.cast::<u8>(), place.srclen);
        Some(look(source, place.currentline as u32))
    }
}

/// The coroutine that this one goes on with, if it has a break because of that one.
/// The prelude does that, in a function that knows it as `thread`.
pub(super) fn inner(lua: &Lua, thread: &Thread) -> Option<Thread> {
    let level = Level::any(thread, 1).filter(Level::is_own)?;
    (1..=3).find_map(|number| match level.any_local(lua, number) {
        Ok(Some((name, Value::Thread(inner)))) if name == "thread" => Some(inner),
        _ => None,
    })
}

/// A variable of the functions around a function of a script, by its number.
pub(super) fn upvalue(lua: &Lua, function: &Function, number: c_int) -> mlua::Result<Option<(String, Value)>> {
    let mut name = None;
    // SAFETY: It takes the function and leaves the value.
    let value: Value = unsafe {
        lua.exec_raw(function, |state| {
            name = text(ffi::lua_getupvalue(state, 1, number));
            ffi::lua_remove(state, 1);
        })?
    };
    Ok(name.map(|name| (name, value)))
}

pub(super) fn set_upvalue(lua: &Lua, function: &Function, number: c_int, value: &Value) -> mlua::Result<()> {
    // SAFETY: It takes both the function and the value.
    unsafe {
        lua.exec_raw((function, value), |state| {
            ffi::lua_setupvalue(state, 1, number);
            ffi::lua_settop(state, 0);
        })
    }
}
