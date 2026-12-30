//! The sprites and images that scripts read and write. All of them go through here.

use std::path::{Path, PathBuf};

use mlua::{IntoLuaMulti, Lua, MultiValue, Table, UserDataRef, Value};
use sprite_core::{ImageSeries, Loaded, PixelShape, Sprite, StillScale, Stills};

use super::{
    access::{Need, READ, WRITE, guard, name_in},
    super::{App, images, numbered, outside::Known, writing},
    host,
    images::ImageRef,
    palettes::{self, Palette},
    parts::{SpriteRef, error},
};
use crate::disk;
use crate::cli::Target;

/// A path that does not depend on the folder that the app was started in.
pub(super) fn absolute(path: &str) -> mlua::Result<PathBuf> {
    std::path::absolute(path).map_err(|e| error(format!("{path}: {e}")))
}

/// Reads a file. Images with numbers that go on from it become an animation,
/// unless only one is wanted.
pub(super) fn read(app: &App, path: &Path, only_one: bool) -> Result<Loaded, String> {
    let whole = |e: String| format!("Could not open {}: {e}", path.display());
    let series = if only_one { None } else { numbered::series_of(path) };
    let mut loaded = match series {
        Some(files) => {
            let mut series = ImageSeries::default();
            let mut unsupported = Vec::new();
            for (_, file) in &files {
                let (sprite, missing) = numbered::read(file).map_err(whole)?;
                series.add(sprite).map_err(|e| whole(e.to_string()))?;
                unsupported.extend(missing);
            }
            let sprite = series.sprite(100).ok_or_else(|| whole("There are no images.".into()))?;
            Loaded { sprite, unsupported, has_profile: true }
        }
        None => {
            let bytes = disk::fs::read(path).map_err(|e| whole(e.to_string()))?;
            images::read(path, &bytes).map_err(whole)?
        }
    };
    app.colors.settle(&mut loaded.sprite, loaded.has_profile);
    if images::format(path).is_some() {
        loaded.sprite = loaded.sprite.with_whole_cels();
    }
    Ok(loaded)
}

/// Tells what went wrong, while the script goes on with nil.
pub(super) fn explain<T>(problem: String) -> mlua::Result<Option<T>> {
    host::with(|app| {
        app.scripts.print(problem, true);
        Ok(None)
    })
}

/// Opens a file in a tab. One that is open already is only shown, unless it is to
/// be read `anew`.
pub(super) fn open(lua: &Lua, path: &str, only_one: bool, anew: bool) -> mlua::Result<MultiValue> {
    let path = absolute(path)?;
    if !anew && host::with(|app| Ok(app.tab_of(&path).is_some()))? {
        return open_now(path, only_one, anew)?.into_lua_multi(lua);
    }
    let series = if only_one { None } else { numbered::series_of(&path) };
    // The one that was asked for comes first.
    let others = series.into_iter().flatten().map(|(_, file)| file).filter(|file| *file != path);
    let need = Need::files(READ, std::iter::once(path.clone()).chain(others))?;
    guard(lua, need, || open_now(path, only_one, anew))
}

fn open_now(path: PathBuf, only_one: bool, anew: bool) -> mlua::Result<Option<SpriteRef>> {
    let opened = host::with(|app| {
        let tab = app.tab_of(&path);
        if let Some(tab) = tab.filter(|_| !anew) {
            app.scripts.turned_from = None;
            app.select_project(tab);
            return Ok(Ok(SpriteRef(app.project.id())));
        }
        let loaded = match read(app, &path, only_one) {
            Ok(loaded) => loaded,
            Err(problem) => return Ok(Err(problem)),
        };
        let name = path.file_name().map(|name| name.to_string_lossy().into_owned());
        // Saving must not lose what this app can't keep, or write over what is open.
        let is_copy = tab.is_some() || !loaded.unsupported.is_empty();
        let known = disk::fs::read(&path).ok().map(|bytes| Known::new(&bytes));
        app.add_project(loaded.sprite, (!is_copy).then(|| path.clone()), name);
        if !is_copy {
            app.project.known = known;
            app.recent.add_file(&path);
        }
        Ok(Ok(SpriteRef(app.project.id())))
    })?;
    opened.map(Some).or_else(explain)
}

/// Writes one file.
pub(super) fn write(sprite: &Sprite, path: &Path) -> mlua::Result<()> {
    let bytes = Target::of(path).and_then(|target| target.encode(sprite));
    let written = bytes.and_then(|bytes| writing::replace(path, bytes).map_err(|e| e.to_string()));
    written.map_err(|e| error(format!("Could not save {}: {e}", path.display())))
}

/// The files for the frames of a sprite, counting on from the number in the name,
/// or from 1.
fn numbered_paths(path: &Path, count: usize) -> Vec<PathBuf> {
    let part = |text: Option<&std::ffi::OsStr>| text.unwrap_or_default().to_string_lossy().into_owned();
    let (title, extension) = (part(path.file_stem()), part(path.extension()));
    let name = title.trim_end_matches(|c: char| c.is_ascii_digit());
    let digits = &title[name.len()..];
    let first: usize = digits.parse().unwrap_or(1);
    let length = digits.len();
    (0..count).map(|frame| path.with_file_name(format!("{name}{:0length$}.{extension}", first.saturating_add(frame)))).collect()
}

/// Saves a sprite, in several files if the format has only one frame. The sprite
/// goes on with the new file, unless it is a `copy`.
fn save(lua: &Lua, sprite: SpriteRef, path: &Value, copy: bool) -> mlua::Result<MultiValue> {
    let path = name_in(path)?.filter(|path| !path.is_empty()).ok_or_else(|| error("The sprite needs a file name to be saved."))?;
    let path = absolute(&path)?;
    let target = Target::of(&path).map_err(|e| error(format!("Could not save {}: {e}", path.display())))?;
    let picture = sprite.change(|doc| Ok(doc.sprite().clone()))?;
    let count = picture.frames().len();
    let paths = if target.is_still() && count > 1 { numbered_paths(&path, count) } else { vec![path.clone()] };
    guard(lua, Need::files(WRITE, &paths)?, || save_now(sprite, &picture, path, target, paths, copy).map(|()| true))
}

fn save_now(sprite: SpriteRef, picture: &Sprite, path: PathBuf, target: Target, paths: Vec<PathBuf>, copy: bool) -> mlua::Result<()> {
    let count = picture.frames().len();
    let first = if target.is_still() && count > 1 {
        let format = images::format(&path).ok_or_else(|| error("There is no such format."))?;
        let stills = Stills::new(picture, None, PixelShape::Square);
        for (frame, path) in paths.iter().enumerate() {
            let failed = |e: String| error(format!("Could not save {}: {e}", path.display()));
            let file = stills.file(frame, StillScale::default(), format).map_err(|e| failed(e.to_string()))?;
            writing::replace(path, file.bytes).map_err(|e| failed(e.to_string()))?;
        }
        paths.into_iter().next().unwrap_or(path)
    } else if images::fits(picture, &path) {
        // Just as it is, where the other way only keeps the look.
        let bytes = images::encode(picture, &path);
        let written = bytes.and_then(|bytes| writing::replace(&path, bytes).map_err(|e| e.to_string()));
        written.map_err(|e| error(format!("Could not save {}: {e}", path.display())))?;
        path
    } else {
        write(picture, &path)?;
        path
    };
    if copy {
        return host::with(|app| {
            app.wrote(&first);
            Ok(())
        });
    }
    let known = disk::fs::read(&first).ok().map(|bytes| Known::new(&bytes));
    host::with(|app| {
        app.recent.add_file(&first);
        app.wrote(&first);
        // If it is open in another tab, that one no longer has a file.
        let tab = app.tab_of(&first).map(|tab| app.project_at(tab).id()).filter(|id| *id != sprite.0);
        if let Some(other) = tab.and_then(|id| app.project_with(id)) {
            other.name = other.file_name();
            (other.path, other.known, other.preview) = (None, None, None);
            other.doc.mark_unsaved();
        }
        if let Some(project) = app.project_with(sprite.0) {
            project.known = known;
            // What the file could not take is still only here.
            if count == 1 && images::fits(picture, &first) || images::format(&first).is_none() {
                project.doc.mark_saved();
            }
            project.path = Some(first);
            project.preview = None;
        }
        app.scripts.heard.saved(sprite.0);
        Ok(())
    })
}

/// What the prelude makes functions of that ask first.
pub(super) fn install(lua: &Lua, host: &Table) -> mlua::Result<()> {
    host.set("open_sprite", lua.create_function(|lua, path: Value| {
        let path = name_in(&path)?.ok_or_else(|| error("app.open() needs a file name"))?;
        open(lua, &path, false, false)
    })?)?;
    for (name, copy) in [("save_sprite", false), ("save_copy", true)] {
        host.set(name, lua.create_function(move |lua, (sprite, path): (UserDataRef<SpriteRef>, Value)| save(lua, *sprite, &path, copy))?)?;
    }
    host.set("save_image", lua.create_function(|lua, (image, to): (UserDataRef<ImageRef>, Value)| image.save(lua, &to))?)?;
    host.set("load_palette", lua.create_function(|lua, (sprite, path): (UserDataRef<SpriteRef>, Value)| palettes::load(lua, *sprite, &path))?)?;
    host.set("save_palette", lua.create_function(|lua, (palette, path): (UserDataRef<Palette>, Value)| palette.save(lua, &path))?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frames_count_on_from_the_name() {
        let names = |path: &str| numbered_paths(Path::new(path), 3);
        assert_eq!(names("a/walk.png"), ["a/walk1.png", "a/walk2.png", "a/walk3.png"].map(PathBuf::from));
        assert_eq!(names("walk08.png"), ["walk08.png", "walk09.png", "walk10.png"].map(PathBuf::from));
    }
}
