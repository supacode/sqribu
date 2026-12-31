//! `app.fs`: names of files, and what there is in folders. What changes something
//! asks first.

use std::path::{Component, MAIN_SEPARATOR, Path, PathBuf, is_separator};

use mlua::{Lua, MultiValue, Table, UserData, UserDataFields, UserDataMethods, Value};

use super::{
    access::{Need, guard, name_in, real, real_name},
    parts::error,
};
use crate::disk;

/// Functions with the name they have for scripts.
type Place = (&'static str, fn() -> PathBuf);
type NamePart = (&'static str, fn(&str) -> String);
type Change = (&'static str, fn(&Path) -> std::io::Result<()>);

struct FileSystem;

/// Where the name begins, after the last separator.
fn name_start(path: &str) -> usize {
    path.char_indices().rev().find(|(_, sign)| is_separator(*sign)).map_or(0, |(place, sign)| place + sign.len_utf8())
}

fn folder(path: &str) -> String {
    let start = name_start(path);
    path[..start.saturating_sub(1)].to_owned()
}

fn name(path: &str) -> String {
    path[name_start(path)..].to_owned()
}

fn extension(path: &str) -> String {
    name(path).rsplit_once('.').map_or_else(String::new, |(_, extension)| extension.to_owned())
}

fn title(path: &str) -> String {
    let name = name(path);
    name.rsplit_once('.').map_or(name.as_str(), |(title, _)| title).to_owned()
}

fn without_extension(path: &str) -> String {
    match extension(path).len() {
        0 => path.to_owned(),
        length => path[..path.len() - length - 1].to_owned(),
    }
}

/// The shortest way to write a path, without looking whether it is there.
fn normal(path: &str) -> String {
    if path.is_empty() {
        return String::new();
    }
    let mut parts = PathBuf::new();
    for part in Path::new(path).components() {
        match part {
            Component::CurDir => {}
            Component::ParentDir => match parts.components().next_back() {
                Some(Component::Normal(_)) => drop(parts.pop()),
                Some(Component::RootDir) => {}
                _ => parts.push(part),
            },
            part => parts.push(part),
        }
    }
    let mut normal = parts.to_string_lossy().into_owned();
    if normal.is_empty() {
        normal.push('.');
    }
    if path.ends_with(is_separator) && !normal.ends_with(is_separator) {
        normal.push(MAIN_SEPARATOR);
    }
    normal
}

fn joined(parts: &[Value]) -> mlua::Result<Option<String>> {
    let Some(mut path) = parts.first().map(name_in).transpose()?.flatten() else {
        return Ok(None);
    };
    for part in &parts[1..] {
        if let Some(part) = name_in(part)? {
            if !path.is_empty() && !path.ends_with(is_separator) {
                path.push(MAIN_SEPARATOR);
            }
            path.push_str(&part);
        }
    }
    Ok(Some(path))
}

/// The names of everything in a folder, in order.
fn entries(path: &Path) -> Vec<String> {
    let entries = disk::fs::read_dir(path).into_iter().flatten().flatten();
    let mut names: Vec<_> = entries.map(|entry| entry.file_name().to_string_lossy().into_owned()).collect();
    names.sort();
    names
}

fn documents() -> PathBuf {
    let home = std::env::home_dir().unwrap_or_else(|| "/".into());
    // Elsewhere there is no certain place for them.
    if cfg!(any(windows, target_os = "macos")) { home.join("Documents") } else { home }
}

impl UserData for FileSystem {
    fn add_fields<F: UserDataFields<Self>>(fields: &mut F) {
        fields.add_meta_field("__name", "AppFS");
        fields.add_field_method_get("pathSeparator", |_, _| Ok(String::from(MAIN_SEPARATOR)));
        let places: [Place; 5] = [
            ("currentPath", || std::env::current_dir().unwrap_or_default()),
            ("appPath", || std::env::current_exe().unwrap_or_default()),
            ("tempPath", disk::temp_folder),
            ("userDocsPath", documents),
            ("userConfigPath", || disk::storage_folder().unwrap_or_default()),
        ];
        for (name, place) in places {
            fields.add_field_method_get(name, move |_, _| Ok(place().to_string_lossy().into_owned()));
        }
    }

    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        super::lenient_with(methods, "AppFS");
        let about_names: [NamePart; 6] = [
            ("filePath", folder),
            ("fileName", name),
            ("fileExtension", extension),
            ("fileTitle", title),
            ("filePathAndTitle", without_extension),
            ("normalizePath", normal),
        ];
        for (name, part) in about_names {
            methods.add_function(name, move |_, path: Value| Ok(name_in(&path)?.map(|path| part(&path))));
        }
        methods.add_function("joinPath", |_, parts: MultiValue| joined(&parts.into_vec()));
        for (name, is) in [("isFile", (|path| disk::is_file(path)) as fn(&Path) -> bool), ("isDirectory", |path| disk::is_dir(path))] {
            methods.add_function(name, move |_, path: Value| Ok(name_in(&path)?.is_some_and(|path| is(Path::new(&path)))));
        }
        methods.add_function("fileSize", |_, path: Value| {
            Ok(name_in(&path)?.map(|path| disk::fs::metadata(path).map_or(0, |about| about.len())))
        });
        methods.add_function("listFiles", |_, path: Value| Ok(name_in(&path)?.map_or_else(Vec::new, |path| entries(Path::new(&path)))));
    }
}

fn given(path: &Value) -> mlua::Result<PathBuf> {
    name_in(path)?.map(PathBuf::from).ok_or_else(|| error("The name of a folder is needed here."))
}

pub(super) fn install(lua: &Lua, host: &Table) -> mlua::Result<()> {
    host.set("fs", FileSystem)?;
    let make: [Change; 2] = [
        ("make_folder", |path| disk::fs::create_dir(path)),
        ("make_folders", |path| disk::fs::create_dir_all(path)),
    ];
    for (name, make) in make {
        host.set(name, lua.create_function(move |lua, path: Value| {
            let path = given(&path)?;
            if disk::is_dir(&path) {
                return Ok(MultiValue::from_vec(vec![Value::Boolean(true)]));
            }
            let path = real(&path)?;
            guard(lua, Need::folder(&path), || {
                let _ = make(&path);
                Ok(disk::is_dir(path))
            })
        })?)?;
    }
    host.set("remove_folder", lua.create_function(|lua, path: Value| {
        let path = given(&path)?;
        if !disk::is_dir(&path) {
            // It is gone already, unless it is a file, which stays.
            return Ok(MultiValue::from_vec(vec![Value::Boolean(!disk::is_file(path))]));
        }
        let path = real_name(&path)?;
        guard(lua, Need::removing(&path), || {
            let _ = disk::fs::remove_dir(&path);
            Ok(!disk::is_dir(path))
        })
    })?)
}

#[cfg(test)]
mod tests {
    use super::super::tests::ran;

    #[cfg(unix)]
    #[test]
    fn names_are_taken_apart() {
        let (_, text) = ran(
            "local fs = app.fs
             for _, path in ipairs{ 'a/b/c.tar.gz', '/a', 'a', 'a.b/c', '.x', 'a/', '' } do
               print(fs.filePath(path), fs.fileName(path), fs.fileExtension(path), fs.fileTitle(path), fs.filePathAndTitle(path))
             end
             for _, path in ipairs{ './a//b/../c/', '../../a/..', '/../a', './.', '' } do io.write('') print(fs.normalizePath(path)) end
             print(fs.joinPath('a', 'b/', 'c.png'), fs.joinPath('', 'b'), fs.joinPath(), fs.filePath(nil), fs.pathSeparator, fs.other)",
        );
        assert_eq!(
            text,
            "a/b\tc.tar.gz\tgz\tc.tar\ta/b/c.tar\n\ta\t\ta\t/a\n\ta\t\ta\ta\na.b\tc\t\tc\ta.b/c\n\t.x\tx\t\t\na\t\t\t\ta/\n\t\t\t\t\n\
             a/c/\n../..\n/a\n.\n\na/b/c.png\tb\tnil\tnil\t/\tnil"
        );
    }

    #[test]
    fn folders_are_made_and_removed() {
        let folder = std::env::temp_dir().join(format!("sprite script folders {}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join("a.txt"), "12345").unwrap();
        let (_, text) = ran(&format!(
            "local fs, here = app.fs, '{}'
             local function at(...) return fs.joinPath(here, ...) end
             print(fs.isFile(at('a.txt')), fs.isDirectory(at('a.txt')), fs.fileSize(at('a.txt')), fs.fileSize(at('b')), fs.fileSize())
             print(fs.makeDirectory(at('x', 'y')), fs.makeAllDirectories(at('x', 'y')), fs.makeDirectory(at('x')))
             print(table.concat(fs.listFiles(here), ' '), #fs.listFiles(at('no')), #fs.listFiles())
             print(fs.removeDirectory(at('x')), fs.removeDirectory(at('x', 'y')), fs.removeDirectory(at('x')), fs.removeDirectory(at('x')))
             print(fs.removeDirectory(at('a.txt')), pcall(fs.makeDirectory))
             for _, place in ipairs{{ 'currentPath', 'tempPath' }} do print(fs.isDirectory(fs[place])) end
             print(fs.isFile(fs.appPath), fs.userDocsPath ~= '', type(fs.userConfigPath))",
            folder.display(),
        ));
        std::fs::remove_dir_all(&folder).unwrap();
        assert_eq!(
            text,
            "true\tfalse\t5\t0\tnil\nfalse\ttrue\ttrue\na.txt x\t0\t0\nfalse\ttrue\ttrue\ttrue\n\
             false\tfalse\ttest:7: The name of a folder is needed here.\ntrue\ntrue\ntrue\ttrue\tstring"
        );
    }
}
