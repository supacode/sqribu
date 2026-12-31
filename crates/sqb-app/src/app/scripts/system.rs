//! `io` and `os` for scripts: the usual functions of Lua, but those that use files or
//! run programs ask first. The original ones are only known in here.

use std::path::Path;

use mlua::{Function, IntoLuaMulti, Lua, MultiValue, Table, UserData, UserDataFields, UserDataMethods, Value};
use web_time::Instant;

use super::{
    access::{Need, READ, WRITE, guard, name_in, real, real_name},
    ids::Version,
    parts::error,
};
use crate::disk;

const NOTHING: &str = if cfg!(windows) { "NUL" } else { "/dev/null" };

fn needs_text(function: &str) -> mlua::Error {
    error(format!("bad argument #1 to '{function}' (string expected)"))
}

/// What a file is opened for, by the letters that C has for that.
fn kind_of(mode: &str) -> Option<u8> {
    let kind = match mode.trim_end_matches('b') {
        "r" => READ,
        "w" | "a" => WRITE,
        "r+" | "w+" | "a+" => READ | WRITE,
        _ => return None,
    };
    Some(kind)
}

/// Calls something of Lua with the path that the user knows about.
fn call_with(lua: &Lua, original: &Function, kind: u8, name: &str, others: MultiValue) -> mlua::Result<MultiValue> {
    let call = |name: &str| {
        let mut given = others;
        given.push_front(Value::String(lua.create_string(name)?));
        original.call::<MultiValue>(given)
    };
    if name.is_empty() {
        // No file is called that, which Lua says best.
        return call("");
    }
    let path = real(Path::new(name))?;
    let text = path.to_str().ok_or_else(|| error("Names of files have to be valid text (UTF-8)."))?;
    guard(lua, Need::files(kind, [&path])?, || call(text))
}

fn install_io(lua: &Lua, host: &Table, has_window: bool) -> mlua::Result<()> {
    let io: Table = lua.globals().get("io")?;
    let asking = lua.create_table()?;
    let original = |name: &str| io.get::<Function>(name);

    let open = original("open")?;
    let own = open.clone();
    asking.set("open", lua.create_function(move |lua, (name, mode): (Value, Value)| {
        let name = name_in(&name)?.ok_or_else(|| needs_text("open"))?;
        let mode = name_in(&mode)?.unwrap_or_else(|| "r".into());
        let kind = kind_of(&mode).ok_or_else(|| error("bad argument #2 to 'open' (invalid mode)"))?;
        call_with(lua, &own, kind, &name, mode.into_lua_multi(lua)?)
    })?)?;
    let popen = original("popen")?;
    asking.set("popen", lua.create_function(move |lua, (command, mode): (Value, Value)| {
        let command = name_in(&command)?.ok_or_else(|| needs_text("popen"))?;
        let mode = name_in(&mode)?.unwrap_or_else(|| "r".into());
        if !matches!(mode.as_str(), "r" | "w") {
            return Err(error("bad argument #2 to 'popen' (invalid mode)"));
        }
        guard(lua, Need::command(&command), || popen.call::<MultiValue>((command.as_str(), mode)))
    })?)?;
    // Without a name, these are about what is open already.
    for (name, kind) in [("lines", READ), ("input", READ), ("output", WRITE)] {
        let original = original(name)?;
        asking.set(name, lua.create_function(move |lua, mut values: MultiValue| {
            let Some(name) = values.front().map(name_in).transpose()?.flatten() else {
                return original.call::<MultiValue>(values);
            };
            values.pop_front();
            call_with(lua, &original, kind, &name, values)
        })?)?;
    }
    if has_window {
        // Nobody can type there, and the window would wait for it forever.
        let nothing: Value = open.call(NOTHING)?;
        original("input")?.call::<()>(&nothing)?;
        original("close")?.call::<()>(&nothing)?;
        io.set("stdin", nothing)?;
    }
    host.set("asking_io", asking)
}

/// True, or nothing with what went wrong.
fn result_of(lua: &Lua, path: &Path, result: std::io::Result<()>) -> mlua::Result<MultiValue> {
    let Err(problem) = result else {
        return true.into_lua_multi(lua);
    };
    let text = problem.to_string();
    let text = text.split(" (os error").next().unwrap_or_default();
    (Value::Nil, format!("{}: {text}", path.display()), problem.raw_os_error()).into_lua_multi(lua)
}

fn remove(path: &Path) -> std::io::Result<()> {
    let about = disk::fs::symlink_metadata(path)?;
    if about.is_dir() { disk::fs::remove_dir(path) } else { disk::fs::remove_file(path) }
}

fn install_os(lua: &Lua, host: &Table) -> mlua::Result<()> {
    let os: Table = lua.globals().get("os")?;
    let asking = lua.create_table()?;
    let execute: Function = os.get("execute")?;
    asking.set("execute", lua.create_function(move |lua, command: Value| {
        let command = name_in(&command)?.ok_or_else(|| needs_text("execute"))?;
        guard(lua, Need::command(&command), || execute.call::<MultiValue>(command.as_str()))
    })?)?;
    asking.set("remove", lua.create_function(|lua, name: Value| {
        let name = name_in(&name)?.ok_or_else(|| needs_text("remove"))?;
        if let Err(problem) = disk::fs::symlink_metadata(&name) {
            return result_of(lua, Path::new(&name), Err(problem));
        }
        let path = real_name(Path::new(&name))?;
        guard(lua, Need::removing(&path), || result_of(lua, &path, remove(&path)))
    })?)?;
    asking.set("rename", lua.create_function(|lua, (from, to): (Value, Value)| {
        let from = name_in(&from)?.ok_or_else(|| needs_text("rename"))?;
        let to = name_in(&to)?.ok_or_else(|| error("bad argument #2 to 'rename' (string expected)"))?;
        if let Err(problem) = disk::fs::symlink_metadata(&from) {
            return result_of(lua, Path::new(&from), Err(problem));
        }
        let (from, to) = (real_name(Path::new(&from))?, real_name(Path::new(&to))?);
        guard(lua, Need::renaming(&from, &to), || result_of(lua, &from, disk::fs::rename(&from, &to)))
    })?)?;
    host.set("asking_os", asking)?;

    // The app is not theirs to end, and a name that nobody has yet is not theirs for
    // long.
    for name in ["exit", "tmpname"] {
        os.set(name, lua.create_function(move |_, _: MultiValue| -> mlua::Result<()> { Err(error(format!("unsupported function '{name}'"))) })?)?;
    }
    let start = Instant::now();
    os.set("clock", lua.create_function(move |_, ()| Ok(start.elapsed().as_secs_f64()))?)?;
    // It would count for all of the app, where numbers would be read in other ways.
    os.set("setlocale", lua.create_function(|_, (locale, _): (Option<String>, Value)| {
        Ok(matches!(locale.as_deref(), None | Some("" | "C" | "POSIX")).then_some("C"))
    })?)
}

/// `app.os`: what the app runs on.
struct System;

/// The version of the system, as far as that is easy to find out.
fn system_version() -> String {
    let read = |path: &str| disk::fs::read_to_string(path).unwrap_or_default();
    if cfg!(target_os = "macos") {
        let about = read("/System/Library/CoreServices/SystemVersion.plist");
        let version = about.split("<key>ProductVersion</key>").nth(1).and_then(|rest| rest.split("<string>").nth(1)?.split('<').next());
        return version.unwrap_or_default().to_owned();
    }
    if cfg!(target_os = "linux") { read("/proc/sys/kernel/osrelease").trim().to_owned() } else { String::new() }
}

fn system_name() -> &'static str {
    match std::env::consts::OS {
        "macos" => "macOS",
        "windows" => "Windows",
        "linux" => "Linux",
        other => other,
    }
}

impl UserData for System {
    fn add_fields<F: UserDataFields<Self>>(fields: &mut F) {
        fields.add_meta_field("__name", "AppOS");
        fields.add_field_method_get("name", |_, _| Ok(system_name()));
        fields.add_field_method_get("version", |_, _| Ok(Version::parse(&system_version())));
        fields.add_field_method_get("fullName", |_, _| Ok(format!("{} {}", system_name(), system_version()).trim_end().to_owned()));
        for (name, system) in [("windows", "windows"), ("macos", "macos"), ("linux", "linux")] {
            fields.add_field_method_get(name, move |_, _| Ok(std::env::consts::OS == system));
        }
        for (name, processor) in [("x64", "x86_64"), ("x86", "x86"), ("arm64", "aarch64")] {
            fields.add_field_method_get(name, move |_, _| Ok(std::env::consts::ARCH == processor));
        }
    }

    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        super::lenient(methods);
    }
}

pub(super) fn install(lua: &Lua, host: &Table, has_window: bool) -> mlua::Result<()> {
    host.set("system", System)?;
    install_io(lua, host, has_window)?;
    install_os(lua, host)
}

#[cfg(test)]
mod tests {
    use super::super::tests::ran;

    #[test]
    fn files_are_read_and_written() {
        let folder = std::env::temp_dir().join(format!("sprite script io {}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let (_, text) = ran(&format!(
            "local name = '{}/a.txt'
             local f = assert(io.open(name, 'w')) print(io.type(f), f:write('one\\n', 2, '\\nthree') == f, f:close(), io.type(f))
             for line in io.lines(name) do io.write('') print(line) end
             for a, b in io.lines(name, 1, 2) do print(a .. '|' .. b) break end
             f = io.open(name, 'r+') f:seek('end') f:write('!') f:seek('set', 4) print(f:read('n', 'l', 'a')) f:close()
             print(io.open(name .. 'x')) print(pcall(io.open, name, 'rw')) print(pcall(io.lines, name .. 'x'))
             print(io.open('')) print(pcall(io.open, {{}}))
             print(os.rename(name, name .. '2'), io.open(name) == nil, os.remove(name .. '2'), os.remove(name .. '2'))
             print(select(3, os.rename(name, name .. '2')))",
            folder.display(),
        ));
        std::fs::remove_dir_all(&folder).unwrap();
        let text = text.replace(&*std::fs::canonicalize(std::env::temp_dir()).unwrap().to_string_lossy(), "T");
        let text = text.replace(&*folder.to_string_lossy(), "F").replace(&*format!("T/{}", folder.file_name().unwrap().to_string_lossy()), "F");
        assert_eq!(
            text,
            "file\ttrue\ttrue\tclosed file\none\n2\nthree\no|ne\n2\t\tthree!\n\
             nil\tF/a.txtx: No such file or directory\t2\n\
             false\ttest:6: bad argument #2 to 'open' (invalid mode)\n\
             false\ttest:6: cannot open file 'F/a.txtx' (No such file or directory)\n\
             nil\t: No such file or directory\t2\n\
             false\ttest:7: bad argument #1 to 'open' (string expected)\n\
             true\ttrue\ttrue\tnil\tF/a.txt2: No such file or directory\t2\n2"
        );
    }

    #[test]
    fn some_of_os_is_left_out() {
        let (_, text) = ran(
            "print(pcall(os.exit)) print(pcall(os.tmpname))
             print(os.setlocale(), os.setlocale('C'), os.setlocale('de_DE'), os.getenv('PATH') ~= nil, os.getenv('no such') == nil)
             print(os.date('!%Y', 0), os.time{ year=2020, month=1, day=1, hour=12 } > 0, os.clock() >= 0, os.difftime(3, 1))",
        );
        assert_eq!(
            text,
            "false\ttest:1: unsupported function 'exit'\nfalse\ttest:1: unsupported function 'tmpname'\n\
             C\tC\tnil\ttrue\ttrue\n1970\ttrue\ttrue\t2.0"
        );
    }

    #[test]
    fn scripts_know_the_system() {
        let (_, text) = ran(
            "local os, n = app.os, 0 for _, name in ipairs{ 'windows', 'macos', 'linux' } do if os[name] then n = n + 1 end end
             print(n, os.name ~= '', os.fullName:sub(1, #os.name) == os.name, os.x64 ~= os.arm64, os.other)
             print(os.windows or os.version > Version('1.0'))",
        );
        assert_eq!(text, "1\ttrue\ttrue\ttrue\tnil\ntrue");
    }

    #[cfg(unix)]
    #[test]
    fn programs_run() {
        let (_, text) = ran(
            "local p = io.popen('echo hello; exit 3') print(p:read('a')) print(p:close())
             print(os.execute('exit 2')) print(pcall(os.execute)) print(pcall(io.popen, 'true', 'x'))",
        );
        assert_eq!(
            text,
            "hello\n\nnil\texit\t3\nnil\texit\t2\nfalse\ttest:2: bad argument #1 to 'execute' (string expected)\n\
             false\ttest:2: bad argument #2 to 'popen' (invalid mode)"
        );
    }
}
