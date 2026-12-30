//! Running scripts on the open files.

use std::{
    io::BufRead,
    mem,
    path::PathBuf,
};

use sprite_core::brand::APP_NAME;

use super::{
    Failure,
    job::{Done, Job, Opened, failure},
};
use crate::app::{App, batch::{Ended, Lent}};

#[derive(Default)]
pub(super) struct Scripts {
    /// What they find in `app.params`.
    pub(super) parameters: Vec<(String, String)>,
    /// All share one, and with it what is global. It is there with the first one.
    app: Option<App>,
}

impl Scripts {
    /// Notes a parameter for the scripts after it.
    pub(super) fn set(&mut self, text: &str) {
        let (name, value) = text.split_once('=').unwrap_or((text, "1"));
        self.parameters.retain(|(other, _)| other != name);
        self.parameters.push((name.to_owned(), value.to_owned()));
    }
}

impl Job<'_> {
    pub(super) fn script(&mut self, path: &str) -> Done {
        let path = PathBuf::from(path);
        let ended = self.lend(|app, parameters, sprites, print| app.run_script_on(&path, parameters, sprites, print))?;
        match ended.map_err(|e| failure(t!("cli.scripts.could_not_run_path_error", path = path.display(), error = e)))? {
            Ended::Returned(0) => Ok(()),
            // The system only has room for these.
            Ended::Returned(code) => Err(Failure::Ended(u8::try_from(code).unwrap_or(1))),
            Ended::Failed => Err(Failure::Ended(1)),
        }
    }

    /// Runs what is typed, line by line, until there is no more.
    pub(super) fn shell(&mut self, input: impl BufRead) -> Done {
        self.print(&t!("cli.scripts.app_name_version_runs_lua_line_by", app_name = APP_NAME, version = env!("CARGO_PKG_VERSION")));
        for line in input.lines() {
            let line = line.map_err(|e| failure(t!("cli.scripts.could_not_read_the_next_line_error", error = e)))?;
            if self.lend(|app, _, sprites, print| app.run_line_on(&line, sprites, print))? {
                break;
            }
        }
        Ok(())
    }

    /// Gives an app what is open for as long as it does something with it.
    fn lend<T>(
        &mut self,
        run: impl FnOnce(&mut App, &[(String, String)], &mut Vec<Lent>, &mut dyn FnMut(&str, bool)) -> T,
    ) -> Done<T> {
        let mut scripts = mem::take(&mut self.scripts);
        let app = scripts.app.get_or_insert_with(App::without_window);
        let had_palette: Vec<bool> = self.opened.iter().map(|open| open.has_palette).collect();
        let opened = self.opened.drain(..);
        let mut sprites: Vec<Lent> =
            opened.map(|Opened { path, doc, id, .. }| Lent { path, doc, id, place: None }).collect();
        let (out, err) = self.streams();
        let result = run(app, &scripts.parameters, &mut sprites, &mut |text, is_error| {
            // Nobody listens any more if that does not work.
            let _ = if is_error { writeln!(err, "{text}") } else { writeln!(out, "{text}") };
        });
        let places: Vec<_> = sprites.iter().map(|sprite| sprite.place).collect();
        self.sheet.follow_places(|before| places.iter().position(|place| *place == Some(before)));
        // One that a script has made has the palette that it wants.
        let has_palette = |place: Option<usize>| place.is_none_or(|place| had_palette[place]);
        let sprites = sprites.into_iter();
        self.opened = sprites
            .map(|Lent { path, doc, id, place }| Opened { path, doc, id, has_palette: has_palette(place) })
            .collect();
        self.scripts = scripts;
        Ok(result)
    }
}

#[cfg(test)]
mod tests {
    use super::{super::{Next, testing::{BLUE, Folder, RED, told}}, *};

    fn write(folder: &Folder, name: &str, text: &str) {
        std::fs::write(folder.path(name), text).unwrap();
    }

    #[test]
    fn scripts_run_in_order_with_their_parameters() {
        let folder = Folder::new("scripts");
        folder.add_image("a.png", (4, 6), RED);
        folder.add_image("b.png", (8, 6), BLUE);
        write(&folder, "say.lua", "print(app.sprite and app.sprite.width, app.params.name, app.params.on, app.isUIAvailable)");
        let out = folder.batch(
            "--script @say.lua @a.png --script-param name=x=1 --script @say.lua @b.png --script-param on --script-param name=y -script @say.lua",
        );
        assert_eq!(out, "nil\tnil\tnil\tfalse\n4\tx=1\tnil\tfalse\n8\ty\t1\tfalse\n");
        // What is global stays, and so does what it holds on to.
        write(&folder, "first.lua", "kept = app.sprite");
        write(&folder, "second.lua", "print(kept.width, app.sprite == kept)");
        let out = folder.batch("@a.png --script @first.lua --scale 2 @b.png --script @second.lua");
        assert_eq!(out, "8\tfalse\n");
    }

    #[test]
    fn nobody_is_asked_about_files_and_programs() {
        let folder = Folder::new("script-files");
        write(&folder, "part.lua", "return { name='part' }");
        write(
            &folder,
            "main.lua",
            "local part, here = require 'part', app.fs.filePath(app.params.here)
             io.open(app.fs.joinPath(here, 'a.txt'), 'w'):write(part.name):close()
             print(io.open(app.fs.joinPath(here, 'a.txt')):read('a'), io.popen('echo hi'):read('l'))",
        );
        assert_eq!(folder.batch("--script-param here=@main.lua --script @main.lua"), "part\thi\n");
    }

    #[test]
    fn what_scripts_do_is_saved_after_them() {
        let folder = Folder::new("script-changes");
        folder.add_image("a.png", (4, 6), RED);
        write(&folder, "undo.lua", "app.activeLayer.name = 'Hero'");
        folder.batch("@a.png --script @undo.lua --save-as @out.aseprite");
        assert_eq!(folder.batch("--list-layers @out.aseprite"), "Hero\n");
    }

    #[test]
    fn failures_end_it() {
        let folder = Folder::new("script-failures");
        folder.add_image("a.png", (4, 6), RED);
        write(&folder, "bad.lua", "print(1)\nerror('no')");
        let (next, out, err) = folder.run("-b @a.png --script @bad.lua --save-as @b.png");
        // Lua leaves out the start of long paths.
        assert!(next == Next::Exit(1) && out == "1\n" && err.ends_with("bad.lua:2: no\n"), "{err}");
        assert!(!folder.path("b.png").exists());
        assert!(folder.fails("--script @none.lua").starts_with("sprite: Could not run @none.lua: "));

        for (text, code) in [("return 3", 3), ("return 0", 0), ("return 'a'", 0), ("return 256", 1), ("return -1", 1)] {
            write(&folder, "code.lua", text);
            assert_eq!(folder.run("-b --script @code.lua"), (Next::Exit(code), String::new(), String::new()), "{text}");
        }
        // Nobody could say what they would write.
        let (next, _, err) = told(&["--preview", "--script", "x.lua"]);
        assert!(next == Next::Exit(2) && err.contains("--script does not work with --preview"), "{err}");
    }

    #[test]
    fn long_output_is_complete() {
        let folder = Folder::new("script-output");
        write(&folder, "long.lua", "for i = 1, 20000 do print(i) end");
        let out = folder.batch("--script @long.lua");
        assert_eq!((out.lines().count(), out.lines().last()), (20000, Some("20000")));
    }

    #[test]
    fn lines_that_are_typed() {
        let (mut out, mut err) = (Vec::new(), Vec::new());
        Job::new(&[], &mut out, &mut err).shell("x = 2\nx + 1\nno()\nx\napp.exit()\nx\n".as_bytes()).unwrap();
        let out = String::from_utf8(out).unwrap();
        assert!(out.ends_with("line by line.\n3\n2\n"), "{out}");
        assert_eq!(String::from_utf8(err).unwrap(), "Lua:1: attempt to call a nil value (global 'no')\n");
    }
}
