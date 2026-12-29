//! The names of files as scripts give them.

use std::path::{Component, Path, PathBuf};

use mlua::Value;

use super::super::parts::error;

/// How many links may lead to others.
const MOST_LINKS: usize = 40;

/// A text for the system. In C it would end at a zero, unlike what is shown.
fn whole(text: &mlua::LuaString) -> mlua::Result<String> {
    let text = text.to_str().map_err(|_| error("Names of files and commands have to be valid text (UTF-8)."))?;
    match text.contains('\0') {
        true => Err(error("Names of files and commands can't have a zero in them.")),
        false => Ok(text.to_owned()),
    }
}

/// The text that a script gives as a file name or a command. Numbers count too.
pub(in crate::app::scripts) fn name_in(value: &Value) -> mlua::Result<Option<String>> {
    match value {
        Value::String(text) => whole(text).map(Some),
        Value::Integer(_) | Value::Number(_) => value.to_string().map(Some),
        _ => Ok(None),
    }
}

/// Where a path leads: from the top, without any links or `..` in it. What is not
/// there yet is where it would be.
pub(in crate::app::scripts) fn real(path: &Path) -> mlua::Result<PathBuf> {
    follow(path, true)
}

/// The same, but if it is a link itself, that stays.
#[cfg_attr(not(test), expect(dead_code, reason = "for removing and renaming"))]
pub(in crate::app::scripts) fn real_name(path: &Path) -> mlua::Result<PathBuf> {
    follow(path, false)
}

fn follow(path: &Path, to_the_end: bool) -> mlua::Result<PathBuf> {
    let failed = |problem: &str| error(format!("{}: {problem}", path.display()));
    let whole = std::path::absolute(path).map_err(|e| failed(&e.to_string()))?;
    let parts = |path: &Path| path.components().rev().map(|part| part.as_os_str().to_owned()).collect::<Vec<_>>();
    let (mut left, mut done, mut links) = (parts(&whole), PathBuf::new(), 0);
    while let Some(part) = left.pop() {
        match Path::new(&part).components().next() {
            Some(Component::ParentDir) => drop(done.pop()),
            Some(Component::Normal(name)) => {
                let next = done.join(name);
                let link = if left.is_empty() && !to_the_end { None } else { std::fs::read_link(&next).ok() };
                let Some(to) = link else {
                    done = next;
                    continue;
                };
                links += 1;
                if links > MOST_LINKS {
                    return Err(failed("There are too many links."));
                }
                if to.is_absolute() {
                    done = PathBuf::new();
                }
                left.extend(parts(&to));
            }
            Some(Component::CurDir) | None => {}
            Some(start) => done.push(start),
        }
    }
    Ok(done)
}
