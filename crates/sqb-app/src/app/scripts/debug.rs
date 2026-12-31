//! The `debug` library of scripts, which only tells them where they are.
//!
//! All that gives away functions, variables, upvalues, metatables or the registry, or
//! that sets hooks, is left out. It would lead to functions of the app that scripts
//! must not have, and around the questions to the user.

use std::ffi::c_int;

use mlua::{Lua, MultiValue, Table, Thread, Value};

use super::stack::{self, Info, Level};

fn wrong(name: &str, place: usize, text: &str) -> mlua::Error {
    mlua::Error::runtime(format!("bad argument #{place} to '{name}' ({text})"))
}

/// The coroutine that is asked about, if one is given first, and how many arguments
/// that takes.
fn thread(lua: &Lua, given: &mut MultiValue) -> (Thread, usize) {
    match given.front() {
        Some(Value::Thread(thread)) => {
            let thread = thread.clone();
            given.pop_front();
            (thread, 1)
        }
        _ => (lua.current_thread(), 0),
    }
}

fn whole(name: &str, place: usize, value: Option<Value>) -> mlua::Result<c_int> {
    let value = value.unwrap_or(Value::Nil);
    let number = value.as_integer().or_else(|| {
        let number = match &value {
            Value::Number(number) => Some(*number),
            Value::String(text) => text.to_str().ok().and_then(|text| text.trim().parse().ok()),
            _ => None,
        };
        number.filter(|number| number.fract() == 0.0).map(|number| number as i64)
    });
    let number = number.ok_or_else(|| wrong(name, place, &format!("number expected, got {}", value.type_name())))?;
    Ok(number.clamp(c_int::MIN.into(), c_int::MAX.into()) as c_int)
}

/// The function at a level that a script has counted.
fn level(thread: &Thread, level: c_int) -> Option<Level> {
    if level < 0 { None } else { Level::any(thread, stack::level_of(thread, level)) }
}

fn traceback(lua: &Lua, mut given: MultiValue) -> mlua::Result<Value> {
    let (thread, before) = thread(lua, &mut given);
    let message = given.pop_front().unwrap_or(Value::Nil);
    let mut text = Vec::new();
    match &message {
        Value::Nil => {}
        Value::String(_) | Value::Integer(_) | Value::Number(_) => {
            text.extend_from_slice(message.to_string()?.as_bytes());
            if let Value::String(message) = &message {
                text = message.as_bytes().to_vec();
            }
            text.push(b'\n');
        }
        _ => return Ok(message),
    }
    let from = match given.pop_front() {
        None | Some(Value::Nil) => i32::from(thread == lua.current_thread()),
        from => whole("traceback", before + 2, from)?,
    };
    let from = if from < 0 { c_int::MAX } else { stack::level_of(&thread, from) };
    text.extend_from_slice(stack::traceback(lua, &thread, from)?.as_bytes());
    Ok(Value::String(lua.create_string(text)?))
}

fn table_of(lua: &Lua, info: &Info, options: &str) -> mlua::Result<Table> {
    let table = lua.create_table()?;
    if options.contains('S') {
        table.set("source", lua.create_string(&info.source)?)?;
        table.set("short_src", info.short.as_str())?;
        table.set("what", info.what.as_str())?;
        table.set("linedefined", info.first)?;
        table.set("lastlinedefined", info.last)?;
    }
    if options.contains('l') {
        table.set("currentline", info.line)?;
    }
    if options.contains('u') {
        table.set("nups", info.upvalues)?;
        table.set("nparams", info.parameters)?;
        table.set("isvararg", info.is_vararg)?;
    }
    if options.contains('n') {
        table.set("name", info.name.as_deref())?;
        table.set("namewhat", info.kind.as_str())?;
    }
    if options.contains('r') {
        table.set("ftransfer", 0)?;
        table.set("ntransfer", 0)?;
    }
    if options.contains('t') {
        table.set("istailcall", info.is_tail_call)?;
    }
    Ok(table)
}

fn get_info(lua: &Lua, mut given: MultiValue) -> mlua::Result<Option<Table>> {
    const NAME: &str = "getinfo";
    let (thread, before) = thread(lua, &mut given);
    let about = given.pop_front();
    let options = match given.pop_front() {
        None | Some(Value::Nil) => "flnSrutL".to_owned(),
        Some(Value::String(options)) => options.to_string_lossy(),
        Some(other) => return Err(wrong(NAME, before + 2, &format!("string expected, got {}", other.type_name()))),
    };
    if options.contains(|option| !"SlnrutLf".contains(option)) {
        return Err(wrong(NAME, before + 2, "invalid option"));
    }
    // Functions are not given away, also if they are asked for.
    let (info, function) = match about {
        Some(Value::Function(function)) => (stack::info_of(lua, &function)?, Some(function)),
        about => {
            let number = whole(NAME, before + 1, about)?;
            let Some(level) = level(&thread, number) else {
                return Ok(None);
            };
            (level.info(), level.function(lua)?)
        }
    };
    let table = table_of(lua, &info, &options)?;
    if options.contains('L')
        && let Some(function) = &function
    {
        table.set("activelines", stack::active_lines(lua, function)?)?;
    }
    Ok(Some(table))
}

pub(super) fn install(lua: &Lua) -> mlua::Result<()> {
    let debug = lua.create_table()?;
    debug.set("traceback", lua.create_function(traceback)?)?;
    debug.set("getinfo", lua.create_function(get_info)?)?;
    lua.globals().set("debug", debug)
}

#[cfg(test)]
mod tests {
    use super::super::tests::ran;

    fn printed(source: &str) -> String {
        ran(source).1
    }

    #[test]
    fn scripts_know_where_they_are() {
        assert_eq!(printed("local info = debug.getinfo(1, 'Sl')\nprint(info.source, info.short_src, info.currentline, info.what, info.name)"), "=test\ttest\t1\tmain\tnil");
        assert_eq!(printed("local function f(a, b, ...)\n return debug.getinfo(1, 'nSutf')\nend\nlocal i = f()\nprint(i.name, i.namewhat, i.linedefined, i.lastlinedefined, i.nparams, i.isvararg, i.istailcall, i.func)"), "f\tlocal\t1\t3\t2\ttrue\tfalse\tnil");
        assert_eq!(printed("local function f()\n return 1\nend\nlocal lines = {} for line in pairs(debug.getinfo(f, 'L').activelines) do lines[#lines + 1] = line end\ntable.sort(lines) print(table.concat(lines, ' '))"), "2 3");
        assert_eq!(printed("print(debug.getinfo(50), debug.getinfo(-1), debug.getinfo(1 << 40), debug.getinfo(print).what, debug.getinfo(print, 'S').source)"), "nil\tnil\tnil\tC\t=[C]");
        // Our functions in between do not count.
        assert_eq!(printed("pcall(function()\n print(debug.getinfo(1, 'l').currentline, debug.getinfo(2, 'S').what, debug.getinfo(3, 'l').currentline)\nend)"), "2\tC\t1");
        assert_eq!(printed("print(pcall(debug.getinfo, 1, 'x'))"), "false\ttest:1: bad argument #2 to 'getinfo' (invalid option)");
        assert_eq!(printed("print(pcall(debug.getinfo, 1, '>S'))"), "false\ttest:1: bad argument #2 to 'getinfo' (invalid option)");
        assert_eq!(printed("print(pcall(debug.getinfo, {}))"), "false\ttest:1: bad argument #1 to 'getinfo' (number expected, got table)");
    }

    #[test]
    fn tracebacks_are_those_of_lua() {
        assert_eq!(
            printed("local function f()\n print(debug.traceback('here'))\nend\nf()"),
            "here\nstack traceback:\n\ttest:2: in local 'f'\n\ttest:4: in main chunk"
        );
        let text = printed("local function f() error('no') end\nlocal ok, text = xpcall(f, debug.traceback)\nprint(text)");
        assert!(text.starts_with("test:1: no\nstack traceback:\n\t[C]: in function 'error'\n\ttest:1: in "), "{text}");
        assert!(text.contains("\n\ttest:2: in main chunk") && !text.contains("prelude"), "{text}");
        assert_eq!(printed("print(debug.traceback(nil), debug.traceback('x', 9), type(debug.traceback({})), debug.traceback(3, 9))"), "stack traceback:\n\ttest:1: in main chunk\tx\nstack traceback:\ttable\t3\nstack traceback:");
        // Another coroutine, which waits or has failed.
        let source = "local co = coroutine.create(function()\n coroutine.yield()\n error('no')\nend)
            coroutine.resume(co) print(debug.traceback(co)) coroutine.resume(co) print(debug.traceback(co, 'x', 1), debug.getinfo(co, 1, 'l').currentline)";
        assert_eq!(printed(source), "stack traceback:\n\t[C]: in function 'coroutine.yield'\n\ttest:2: in function <test:1>\nx\nstack traceback:\n\ttest:3: in function <test:1>\t3");
    }

    #[test]
    fn nothing_leads_around_the_questions() {
        assert_eq!(
            printed("local names = {} for name in pairs(debug) do names[#names + 1] = name end table.sort(names) print(table.concat(names, ' '), getmetatable(debug))"),
            "getinfo traceback\tnil"
        );
        // From within something that our functions call, and with what those call.
        let look = "local function look(thread)
              for level = 0, 60 do
                local info = thread and debug.getinfo(thread, level) or not thread and debug.getinfo(level)
                if not info then break end
                assert(not (info.source .. info.short_src):find('prelude') and not info.source:find('mlua'), info.source)
                assert(info.what ~= 'C' or info.activelines == nil)
                for name, value in pairs(info) do
                  assert(type(value) ~= 'function' and type(value) ~= 'userdata' and (type(value) ~= 'table' or name == 'activelines'), name)
                end
              end
              assert(not (thread and debug.traceback(thread) or debug.traceback()):find('prelude'))
              seen = (seen or 0) + 1
              return 'x'
            end\n";
        for source in [
            "print(setmetatable({}, { __tostring = function() return look() end }))",
            "xpcall(function() error('no') end, function() look() end)",
            "pcall(look)",
            "app.transaction(function() look() end)",
            "coroutine.wrap(look)()",
            "local main = coroutine.running() coroutine.wrap(function() look(main) end)()",
            "local co = coroutine.create(function() app.transaction(function() coroutine.yield() end) end) coroutine.resume(co) look(co)",
            "local mt = { __index = function() return look() end } app.command.Undo(setmetatable({}, mt)) look()",
            "table.sort({ 1, 2 }, function() look() end)",
            "app.sprite.events:on('change', function() look() end) app.layer.name = 'x' while not seen do end",
            "pcall(Image, setmetatable({}, { __index = function() look() end })) look()",
            "local function deep(n) if n == 0 then return look() end pcall(deep, n - 1) end deep(60)",
        ] {
            let (mut app, _) = ran("Sprite(4, 4)");
            let text = super::super::tests::run(&mut app, &format!("{look}{source}\nassert(seen)"));
            assert!(!app.scripts.failed, "{source}: {text}");
        }
        // Not even far down, where counting would take too long.
        let source = "local function deep(n) if n > 0 then return (pcall(deep, n - 1)) end
              for level = 1000, 2000, 7 do
                local info = debug.getinfo(level)
                assert(not info or not info.source:find('prelude'))
              end
              print('fine') end deep(180)
            local function deeper(n) if n > 0 then return 1 + deeper(n - 1) end return debug.getinfo(1 << 30) and 1 or 0 end print(deeper(1e5))";
        assert_eq!(printed(source), "fine\n100000");
        for function in ["print", "pcall", "load", "require", "io.open", "os.execute", "coroutine.wrap(function() end)", "app.transaction", "app.open"] {
            let source = format!("local i = debug.getinfo({function}, 'flnSrutL') print(i.source, i.what, i.nups, i.linedefined, i.activelines, i.func)");
            assert_eq!(printed(&source), "=[C]\tC\t0\t-1\tnil\tnil", "{function}");
        }
    }
}
