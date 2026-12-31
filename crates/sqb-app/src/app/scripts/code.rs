//! How scripts run code from other files. `code.lua` has `require` and the like, as
//! what they run may wait and take breaks.

use std::path::{MAIN_SEPARATOR, Path, PathBuf};

use mlua::{IntoLuaMulti, Lua, Table, Value};

use super::{
    access::{Need, guard, name_in, real},
    parts::error,
};
use crate::disk;

/// The most that a file with code may have.
const LARGEST: u64 = 64 << 20;
/// How far back to look for who calls something.
const DEEPEST: usize = 100;
/// What sets where modules are looked for.
const USE_FOLDER: &str = "sprite use folder";

/// The folders that a script has run code from, the last one at the end.
#[derive(Default)]
struct Folders(Vec<PathBuf>);

fn note_folder(lua: &Lua, folder: &Path) {
    let mut folders = lua.remove_app_data::<Folders>().unwrap_or_default();
    folders.0.retain(|other| other != folder);
    folders.0.push(folder.to_owned());
    lua.set_app_data(folders);
}

/// The folder of the file that the running code is from, which its name after `@`
/// tells. Nothing if that can't be said, as with `return f()`, where the function
/// that calls is forgotten.
fn folder_of_caller(lua: &Lua) -> Option<PathBuf> {
    for level in 0..DEEPEST {
        let (source, is_forgotten) = lua.inspect_stack(level, |about| {
            (about.source().source.map(|source| source.into_owned()), about.is_tail_call())
        })?;
        if let Some(path) = source.as_deref().and_then(|source| source.strip_prefix('@')) {
            return Path::new(path).parent().map(Path::to_owned);
        }
        if is_forgotten {
            break;
        }
    }
    None
}

/// Where the code with this name is: in the current folder, or else beside the code
/// that asks for it, or beside what has run last.
fn find(lua: &Lua, name: &str) -> PathBuf {
    let path = PathBuf::from(name);
    if disk::is_file(&path) {
        return path;
    }
    let caller = folder_of_caller(lua);
    let last = lua.app_data_ref::<Folders>().map_or_else(Vec::new, |folders| folders.0.iter().rev().cloned().collect());
    let beside = caller.into_iter().chain(last).map(|folder| folder.join(name)).find(|path| disk::is_file(path));
    beside.unwrap_or(path)
}

/// The code in a file, without what is only for the shell.
fn read(path: &Path) -> Result<Vec<u8>, String> {
    let about = disk::fs::metadata(path).map_err(|e| e.to_string())?;
    if !about.is_file() || about.len() > LARGEST {
        return Err("This is no file with code.".into());
    }
    let mut code = disk::fs::read(path).map_err(|e| e.to_string())?;
    if code.starts_with(b"\xef\xbb\xbf") {
        code.drain(..3);
    }
    if code.starts_with(b"#") {
        let end = code.iter().position(|byte| *byte == b'\n').unwrap_or(code.len());
        code.drain(..end);
    }
    Ok(code)
}

/// Has a script find modules in its own folder.
pub(super) fn use_folder(lua: &Lua, folder: &Path) -> mlua::Result<()> {
    note_folder(lua, folder);
    lua.named_registry_value::<mlua::Function>(USE_FOLDER)?.call(folder.to_string_lossy())
}

pub(super) fn install(lua: &Lua, host: &Table) -> mlua::Result<()> {
    // The code and what errors call it, or nothing and what is wrong.
    host.set("read_code", lua.create_function(|lua, name: Value| {
        let name = name_in(&name)?.ok_or_else(|| error("A file name is needed here."))?;
        let path = real(&find(lua, &name))?;
        match read(&path) {
            Err(problem) => (Value::Nil, format!("cannot open {name}: {problem}")).into_lua_multi(lua),
            Ok(code) => guard(lua, Need::code(&path, &code), || {
                path.parent().into_iter().for_each(|folder| note_folder(lua, folder));
                Ok((lua.create_string(&code)?, format!("@{}", path.display())))
            }),
        }
    })?)?;
    host.set("is_file", lua.create_function(|_, name: Value| Ok(name_in(&name)?.is_some_and(|name| Path::new(&name).is_file())))?)?;
    host.set("separator", String::from(MAIN_SEPARATOR))?;
    lua.load(include_str!("code.lua")).set_name("=prelude").call::<()>(host)?;
    lua.set_named_registry_value(USE_FOLDER, host.get::<mlua::Function>("use_folder")?)
}

#[cfg(test)]
mod tests {
    use eframe::egui::Context;

    use crate::app::App;

    /// Runs `main.lua` of these files, once without a window and once with one where
    /// everything is allowed, and returns what it prints. `HERE` is the folder.
    fn run(name: &str, files: &[(&str, &str)]) -> String {
        let folder = std::env::temp_dir().join(format!("sprite script code {name} {}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(folder.join("sub")).unwrap();
        let folder = std::fs::canonicalize(folder).unwrap();
        for (name, text) in files {
            std::fs::write(folder.join(name), text.replace("HERE", &folder.to_string_lossy())).unwrap();
        }
        let texts = [true, false].map(|headless| {
            let mut app = App::new(&Context::default());
            app.scripts.headless = headless;
            app.run_script_file(&folder.join("main.lua"));
            for _ in 0..1000 {
                if headless {
                    app.finish_scripts();
                }
                app.follow_scripts(&app.ctx.clone());
                app.answer_access(true);
                if !app.scripts.needs_dialog() && app.scripts.ready.is_empty() {
                    break;
                }
            }
            let lines: Vec<_> = app.scripts.lines.iter().map(|line| line.text.as_str()).collect();
            let folder = folder.to_string_lossy();
            // Lua only shows the end of long names.
            let ends = (0..folder.len() - 4).filter(|start| folder.is_char_boundary(*start)).map(|start| format!("...{}", &folder[start..]));
            ends.fold(lines.join("\n").replace(&*folder, "HERE"), |text, end| text.replace(&end, "HERE"))
        });
        std::fs::remove_dir_all(&folder).unwrap();
        assert_eq!(texts[0], texts[1]);
        let [text, _] = texts;
        text
    }

    #[test]
    fn modules_are_found_beside_the_script() {
        let text = run("modules", &[
            ("main.lua", "local a, from = require 'a' print(a.x, from) a.x = 2 print(require('a').x, package.loaded.a == a)
                print(require 'sub.b') print((require('none')), package.loaded.none)
                package.preload.c = function(name, more) return name .. more end print(require 'c')
                local ok, problem = pcall(require, 'missing') print(ok, (problem:gsub('\\n\\t[^\\n]*/usr/[^\\n]*', '')))
                print(select(2, pcall(require, 'broken'))) print(select(2, pcall(require, 'fails')))
                print(package.loaded.string == string, package.searchpath('sub.b', 'HERE/?.lua'), package.cpath == '')
                print(package.loadlib('x', '*'))"),
            ("a.lua", "return { x=1 }"),
            ("sub/b.lua", "#!/bin/lua\nreturn require('a').x + 1, ..."),
            ("none.lua", ""),
            ("broken.lua", "x = = 1"),
            ("fails.lua", "\nerror('oh')"),
        ]);
        assert_eq!(
            text,
            "1\tHERE/a.lua\n2\ttrue\n3\tHERE/sub/b.lua\ntrue\ttrue\nc:preload:\t:preload:\n\
             false\tmodule 'missing' not found:\n\tno field package.preload['missing']\n\
             \tno file 'HERE/missing.lua'\n\tno file 'HERE/missing/init.lua'\n\tno file './missing.lua'\n\tno file './missing/init.lua'\n\
             error loading module 'broken' from file 'HERE/broken.lua':\n\tHERE/broken.lua:1: unexpected symbol near '='\n\
             HERE/fails.lua:2: oh\ntrue\tHERE/sub/b.lua\ttrue\n\
             nil\tNative code can't be loaded.\tabsent"
        );
    }

    #[test]
    fn files_run_from_beside_the_one_that_wants_them() {
        let text = run("files", &[
            ("main.lua", "print(dofile('sub/one.lua')) print(late()) print(dofile 'HERE/sub/two.lua')
                local f = loadfile('sub/two.lua', 't', { x=5 }) print(f()) print(loadfile('none.lua')) print(pcall(dofile, 'none.lua'))
                print(pcall(loadfile)) print(loadfile('bytes.lua'))"),
            ("sub/one.lua", "function late() return dofile('two.lua') end return dofile('two.lua') + dofile('three.lua'), 'one'"),
            ("sub/three.lua", "return dofile('two.lua')"),
            ("two.lua", "return 'the wrong one'"),
            ("sub/two.lua", "return x or 2"),
            ("bytes.lua", "\u{1b}Lua"),
        ]);
        assert_eq!(
            text,
            "4\tone\n2\n2\n5\nnil\tcannot open none.lua: No such file or directory (os error 2)\n\
             false\tcannot open none.lua: No such file or directory (os error 2)\n\
             false\tHERE/main.lua:3: A file name is needed here.\n\
             nil\tattempt to load a binary chunk (mode is 't')"
        );
    }

    #[test]
    fn code_from_files_takes_breaks_and_waits() {
        let text = run("breaks", &[
            ("main.lua", "print(require('slow'), dofile('writes.lua'))"),
            ("slow.lua", "local n = 0 while n < 3e7 do n = n + 1 end return n"),
            ("writes.lua", "Palette(2):saveAs('HERE/a.gpl') return #Palette{ fromFile='HERE/a.gpl' }"),
        ]);
        assert_eq!(text, "30000000\t2");
    }
}
