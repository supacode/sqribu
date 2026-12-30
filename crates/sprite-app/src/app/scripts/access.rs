//! What scripts may do outside of the app: files, programs, other code, connections
//! and the clipboard. The user is asked before any of it.
//!
//! Whatever reaches outside asks here first, with [`guard`], in the same call that
//! then does it, and with the very path or command that it uses. If the user has to
//! be asked, all it returns is a [`Request`]. The prelude waits for the answer and
//! calls it again. So it is no use to a script to get hold of such a function, or to
//! answer itself: only the window can note down that something is allowed.
//!
//! Without a window there is nobody to ask, and everything is allowed, as whoever
//! starts a script from the command line can do all of it anyway.

mod files;
mod show;

use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
};

use mlua::{IntoLuaMulti, Lua, MultiValue, Table, Value};
use serde::{Deserialize, Serialize};
use sha2::{Digest as _, Sha256};

use super::{App, Request, host, parts::error};
use crate::disk;
pub(super) use files::{name_in, real, real_name};

/// What can be allowed, as bits that can be combined.
pub(super) const RUN: u8 = 1;
pub(super) const WRITE: u8 = 2;
pub(super) const READ: u8 = 4;
pub(super) const CONNECT: u8 = 8;
const LOAD: u8 = 16;
pub(super) const PASTE: u8 = 32;
pub(super) const COPY: u8 = 64;
const ALL: u8 = RUN | WRITE | READ | CONNECT | LOAD | PASTE | COPY;

/// How many files with code are remembered for a script.
const MOST_CODE: usize = 500;

/// Whose Lua it is. Each script with a file has one of its own while there is a
/// window, so that no script can change what another one calls, which the user may
/// trust with more.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Owner {
    /// Tells it apart from all others.
    pub(super) number: u64,
    /// The file and what was in it. The others can't be remembered.
    pub(super) script: Option<(PathBuf, String)>,
}

/// What a script is about to do.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Need {
    kind: u8,
    what: What,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum What {
    Files(Vec<PathBuf>),
    /// From where to where, and whether something is there already.
    Move(PathBuf, PathBuf, bool),
    /// A file, and what is in it.
    Code(PathBuf, String),
    /// A file or an empty folder.
    Remove(PathBuf),
    /// A folder that is made.
    Folder(PathBuf),
    /// A command or an address.
    Text(String),
    Clipboard,
}

impl Need {
    /// Files that are read or written, or both, with links followed.
    pub(super) fn files(kind: u8, paths: impl IntoIterator<Item = impl AsRef<Path>>) -> mlua::Result<Self> {
        let paths = paths.into_iter().map(|path| real(path.as_ref())).collect::<mlua::Result<_>>()?;
        Ok(Self { kind, what: What::Files(paths) })
    }

    /// Something that is removed, itself if it is a link.
    pub(super) fn removing(path: &Path) -> Self {
        Self { kind: WRITE, what: What::Remove(path.to_owned()) }
    }

    pub(super) fn folder(path: &Path) -> Self {
        Self { kind: WRITE, what: What::Folder(path.to_owned()) }
    }

    pub(super) fn renaming(from: &Path, to: &Path) -> Self {
        Self { kind: WRITE, what: What::Move(from.to_owned(), to.to_owned(), disk::fs::symlink_metadata(to).is_ok()) }
    }

    pub(super) fn code(path: &Path, content: &[u8]) -> Self {
        Self { kind: LOAD, what: What::Code(path.to_owned(), hash(content)) }
    }

    pub(super) fn command(command: &str) -> Self {
        Self { kind: RUN, what: What::Text(command.to_owned()) }
    }

    pub(super) fn address(address: &str) -> Self {
        Self { kind: CONNECT, what: What::Text(address.to_owned()) }
    }

    pub(super) fn clipboard(kind: u8) -> Self {
        Self { kind, what: What::Clipboard }
    }

    /// Whether it changes a file right in this folder, or the folder or one around it.
    fn changes(&self, folder: &Path) -> bool {
        let is_in = |path: &PathBuf| {
            path.parent().is_some_and(|parent| is_same_place(parent, folder)) || folder.ancestors().any(|around| is_same_place(path, around))
        };
        self.kind & WRITE != 0
            && match &self.what {
                What::Files(paths) => paths.iter().any(is_in),
                What::Move(from, to, _) => is_in(from) || is_in(to),
                What::Remove(path) | What::Folder(path) => is_in(path),
                _ => false,
            }
    }
}

/// Tells contents apart, also if someone tries to make two that look the same.
pub(super) fn hash(content: &[u8]) -> String {
    Sha256::digest(content).iter().map(|byte| format!("{byte:02x}")).collect()
}

/// Whether both are the same folder, however they are written.
fn is_same_place(one: &Path, other: &Path) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt as _;
        let place = |path: &Path| disk::fs::metadata(path).ok().map(|about| (about.dev(), about.ino()));
        if let (Some(one), Some(other)) = (place(one), place(other)) {
            return one == other;
        }
    }
    let real = |path: &Path| disk::fs::canonicalize(path).unwrap_or_else(|_| path.to_owned());
    real(one) == real(other)
}

/// What the user has allowed a script for good.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
struct Trust {
    /// What was in the file then. A script that has changed asks again.
    content: String,
    allows: u8,
    /// The files with code that it has run, and what was in them.
    code: BTreeMap<String, String>,
}

/// The answers of the user.
#[derive(Default)]
pub(in crate::app) struct Access {
    /// By the paths of scripts. This is what is kept between runs.
    pub(in crate::app) trusted: Trusted,
    /// What is allowed a single time, with the number of the owner.
    once: Vec<(u64, Need)>,
    /// The folder with the settings, if it is not the usual one.
    settings: Option<PathBuf>,
}

/// What is kept between runs.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub(in crate::app) struct Trusted(BTreeMap<String, Trust>);

impl Trusted {
    pub(in crate::app) fn count(&self) -> usize {
        self.0.len()
    }
}

impl Access {
    /// Whether it may go on. Something allowed once is used up with that.
    fn allows(&mut self, owner: &Owner, need: &Need) -> bool {
        let before = self.once.len();
        self.once.retain(|(number, allowed)| *number != owner.number || allowed != need);
        if self.once.len() < before {
            return true;
        }
        let Some((path, content)) = known(owner) else {
            return false;
        };
        let Some(trust) = self.trusted.0.get_mut(path).filter(|trust| trust.content == content) else {
            return false;
        };
        if trust.allows & need.kind != need.kind {
            return false;
        }
        // Whoever may change what is remembered here could allow itself the rest.
        let settings = self.settings.clone().or_else(|| disk::storage_folder());
        if trust.allows != ALL && settings.is_some_and(|settings| need.changes(&settings)) {
            return false;
        }
        let What::Code(path, content) = &need.what else {
            return true;
        };
        // What it runs is a part of it, so that must not change either.
        let Some(path) = path.to_str() else {
            return false;
        };
        match trust.code.get(path) {
            Some(before) => before == content,
            None if trust.code.len() >= MOST_CODE => false,
            None => {
                trust.code.insert(path.to_owned(), content.clone());
                true
            }
        }
    }

    /// Notes down that something is allowed. `kinds` is what does not have to be
    /// asked for any more.
    fn allow(&mut self, owner: &Owner, need: Need, kinds: u8) {
        if let Some((path, content)) = known(owner).filter(|_| kinds != 0) {
            let trust = self.trusted.0.entry(path.to_owned()).or_default();
            if trust.content != content {
                *trust = Trust { content: content.to_owned(), ..Trust::default() };
            }
            trust.allows |= kinds;
            if let What::Code(path, content) = &need.what
                && let Some(path) = path.to_str().filter(|_| kinds & LOAD != 0)
                && (trust.code.len() < MOST_CODE || trust.code.contains_key(path))
            {
                trust.code.insert(path.to_owned(), content.clone());
            }
        }
        // It only asks for one thing at a time.
        self.once.retain(|(number, _)| *number != owner.number);
        self.once.push((owner.number, need));
    }
}

/// What a script is remembered by. A name that is no text could be mistaken for
/// another one.
fn known(owner: &Owner) -> Option<(&str, &str)> {
    let (path, content) = owner.script.as_ref()?;
    Some((path.to_str()?, content))
}

/// What the user is asked, with the boxes that are checked so far.
pub(in crate::app) struct Ask {
    owner: Owner,
    pub(super) need: Need,
    always: bool,
    everything: bool,
}

/// Does something outside of the app if that is allowed. Otherwise it is only
/// returned what to ask, for `guarded` in the prelude.
pub(super) fn guard<R: IntoLuaMulti>(lua: &Lua, need: Need, act: impl FnOnce() -> mlua::Result<R>) -> mlua::Result<MultiValue> {
    match question(lua, need)? {
        Some(request) => lua.create_userdata(request)?.into_lua_multi(lua),
        None => act()?.into_lua_multi(lua),
    }
}

/// What has to be asked before something may be done. An error if the script was
/// stopped, or can't wait where it is.
pub(super) fn question(lua: &Lua, need: Need) -> mlua::Result<Option<Request>> {
    let owner = lua.app_data_ref::<Owner>().map(|owner| owner.clone());
    let owner = owner.ok_or_else(|| error(t!("scripts.access.nobody_knows_whose_script_this_is")))?;
    let allowed = host::with(|app| {
        if app.scripts.signals.stop.get() {
            return Err(error("Stopped"));
        }
        Ok(app.scripts.headless || app.scripts.access.allows(&owner, &need))
    })?;
    if allowed {
        return Ok(None);
    }
    can_wait(lua)?;
    Ok(Some(Request::Access(Box::new(Ask { owner, need, always: false, everything: false }))))
}

/// An error if a script was stopped, or can't wait for anything where it is.
pub(super) fn can_wait(lua: &Lua) -> mlua::Result<()> {
    if host::with(|app| Ok(app.scripts.signals.stop.get()))? {
        return Err(error("Stopped"));
    }
    let thread = lua.current_thread();
    // SAFETY: It only looks at a number of the thread, which is the running one.
    if unsafe { mlua::ffi::lua_isyieldable(thread.state()) } == 0 {
        return Err(error(t!("scripts.access.the_script_needs_your_permission_which_it")));
    }
    Ok(())
}

/// Tells the Lua of one script apart from the others.
pub(super) fn number_of(lua: &Lua) -> u64 {
    lua.app_data_ref::<Owner>().map_or(0, |owner| owner.number)
}

impl App {
    /// Goes on with the script that asked, or stops it.
    pub(super) fn answer_access(&mut self, allow: bool) {
        let Some(Request::Access(ask)) = self.scripts.asking.last_mut().and_then(|run| run.waits.take()) else {
            return;
        };
        if allow {
            let kinds = if ask.everything { ALL } else if ask.always { ask.need.kind } else { 0 };
            self.scripts.access.allow(&ask.owner, ask.need, kinds);
        } else {
            self.scripts.print(t!("scripts.access.the_script_was_not_allowed_to_in", in_words = ask.need.in_words()), true);
            self.scripts.clipboard.forget_said();
            // It finds out as soon as it goes on.
            self.scripts.signals.stop.set(true);
        }
        self.scripts.answer(MultiValue::new());
    }
}

/// The table with the methods of a type that are written in Lua.
pub(super) fn methods(lua: &Lua, kind: &str) -> mlua::Result<Table> {
    let name = format!("sprite methods of {kind}");
    if let Value::Table(table) = lua.named_registry_value(&name)? {
        return Ok(table);
    }
    let table = lua.create_table()?;
    lua.set_named_registry_value(&name, &table)?;
    Ok(table)
}

pub(super) fn install(lua: &Lua, host: &Table) -> mlua::Result<()> {
    host.set("methods", lua.create_function(|lua, kind: String| methods(lua, &kind))?)?;
    host.set("is_stopping", lua.create_function(|_, ()| host::with(|app| Ok(app.scripts.signals.stop.get())))?)
}

#[cfg(test)]
mod tests;
