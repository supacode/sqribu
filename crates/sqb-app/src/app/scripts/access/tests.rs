use eframe::egui::Context;

use super::{super::super::Dialog, *};

/// An app with a window, and a folder that goes away again.
struct Place {
    app: App,
    folder: PathBuf,
}

impl Drop for Place {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.folder);
    }
}

impl Place {
    fn new(name: &str) -> Self {
        let folder = std::env::temp_dir().join(format!("sprite script access {name} {}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).unwrap();
        Self { app: App::new(&Context::default()), folder: std::fs::canonicalize(folder).unwrap() }
    }

    fn path(&self, name: &str) -> PathBuf {
        self.folder.join(name)
    }

    /// Goes on until everything is done or something is asked. `HERE` stands for the
    /// folder in scripts.
    fn follow(&mut self) -> Option<String> {
        for _ in 0..1000 {
            self.app.follow_scripts(&self.app.ctx.clone());
            if let Some(ask) = self.ask() {
                return Some(ask.need.in_words().replace(&*self.folder.to_string_lossy(), "HERE"));
            }
            if matches!(self.app.dialog, Some(Dialog::Message(_))) {
                self.app.dialog = None;
            }
            if !self.app.scripts.needs_dialog() && self.app.scripts.ready.is_empty() {
                return None;
            }
        }
        panic!("It does not end.");
    }

    fn ask(&mut self) -> Option<&mut Ask> {
        match self.app.scripts.asking.last_mut()?.waits.as_mut()? {
            Request::Access(ask) => Some(ask),
            _ => None,
        }
    }

    /// Runs a script without a file.
    fn run(&mut self, source: &str) -> Option<String> {
        self.app.scripts.lines.clear();
        let source = source.replace("HERE", &self.folder.to_string_lossy());
        self.app.run_script("Test", &source, "=test", &[]);
        self.follow()
    }

    /// Runs one with a file, which is written for that.
    fn run_file(&mut self, name: &str, source: &str) -> Option<String> {
        self.app.scripts.lines.clear();
        let path = self.path(name);
        std::fs::write(&path, source.replace("HERE", &self.folder.to_string_lossy())).unwrap();
        self.app.run_script_file(&path);
        self.follow()
    }

    fn allow(&mut self) -> Option<String> {
        self.app.answer_access(true);
        self.follow()
    }

    fn stop(&mut self) -> Option<String> {
        self.app.answer_access(false);
        self.follow()
    }

    fn text(&self) -> String {
        let lines = self.app.scripts.lines.iter().map(|line| line.text.as_str());
        lines.collect::<Vec<_>>().join("\n").replace(&*self.folder.to_string_lossy(), "HERE")
    }
}

#[test]
fn everything_that_uses_files_asks() {
    let mut place = Place::new("files");
    place.run("Sprite(2, 2) app.sprite:newEmptyFrame()");
    place.run("Palette(3):saveAs('HERE/p.gpl')");
    place.allow();
    std::fs::create_dir(place.path("x")).unwrap();
    std::fs::write(place.path("code.lua"), "return 7").unwrap();
    std::fs::write(place.path("bad.icc"), "no profile").unwrap();
    for (source, asked, printed) in [
        ("app.sprite:saveAs('HERE/a.aseprite')", "write to this file: HERE/a.aseprite", "true"),
        ("app.sprite:saveCopyAs('HERE/x/../b.gif')", "write to this file: HERE/b.gif", "true"),
        ("app.sprite:saveCopyAs('HERE/f.png')", "write to these files: HERE/f1.png, HERE/f2.png", "true"),
        ("app.sprite.cels[1].image:saveAs{ filename='HERE/c.png' }", "write to this file: HERE/c.png", "true"),
        ("Image{ fromFile='HERE/c.png' }.width", "read this file: HERE/c.png", "2"),
        ("Sprite{ fromFile='HERE/f1.png' }.width", "read these files: HERE/f1.png, HERE/f2.png", "2"),
        ("Sprite{ fromFile='HERE/f1.png', oneFrame=true }.width", "read this file: HERE/f1.png", "2"),
        ("app.open('HERE/b.gif').width", "read this file: HERE/b.gif", "2"),
        ("#Palette{ fromFile='HERE/p.gpl' }", "read this file: HERE/p.gpl", "3"),
        ("app.sprite:loadPalette('HERE/p.gpl')", "read this file: HERE/p.gpl", ""),
        ("io.open('HERE/t.txt', 'w'):write('x') ~= nil", "write to this file: HERE/t.txt", "true"),
        ("io.open('HERE/t.txt', 'ab'):write('y') ~= nil", "write to this file: HERE/t.txt", "true"),
        ("io.open('HERE/t.txt', 'r+'):read()", "read and write this file: HERE/t.txt", ""),
        ("io.open('HERE/t.txt') ~= nil", "read this file: HERE/t.txt", "true"),
        ("io.lines('HERE/t.txt') ~= nil", "read this file: HERE/t.txt", "true"),
        ("io.input('HERE/t.txt') ~= nil", "read this file: HERE/t.txt", "true"),
        ("io.output('HERE/u.txt') ~= nil", "write to this file: HERE/u.txt", "true"),
        ("io.close()", "", "true"),
        ("os.rename('HERE/u.txt', 'HERE/v.txt')", "move or rename this file: HERE/u.txt, to HERE/v.txt", "true"),
        ("os.rename('HERE/v.txt', 'HERE/t.txt')", "move or rename this file: HERE/v.txt, in place of HERE/t.txt", "true"),
        ("os.remove('HERE/t.txt')", "remove this: HERE/t.txt", "true"),
        ("os.execute('exit 0 # \u{202e}')", "run this command: exit 0 # \\u{202e}", "true"),
        ("io.popen('exit 0', 'r'):read('a')", "run this command: exit 0", ""),
        ("app.fs.makeAllDirectories('HERE/new/er')", "make this folder: HERE/new/er", "true"),
        ("app.fs.makeDirectory('HERE/x/../newer')", "make this folder: HERE/newer", "true"),
        ("app.fs.removeDirectory('HERE/newer')", "remove this: HERE/newer", "true"),
        ("app.fs.isDirectory('HERE/new/er')", "", ""),
        ("dofile('HERE/code.lua')", "run the code in this file: HERE/code.lua", "7"),
        ("loadfile('HERE/code.lua')()", "run the code in this file: HERE/code.lua", "7"),
        ("package.searchers[2]('HERE/code')", "", ""),
        ("pcall(ColorSpace, { fromFile='HERE/bad.icc' })", "read this file: HERE/bad.icc", "false"),
    ] {
        assert_eq!(place.run(&format!("print({source})")).unwrap_or_default(), asked, "{source}");
        if !asked.is_empty() {
            assert_eq!(place.allow(), None, "{source}");
        }
        assert!(place.text().starts_with(printed) && !place.app.scripts.failed, "{source}: {}", place.text());
    }
    // What is open already is only shown.
    assert_eq!(place.run("print(app.open('HERE/b.gif').width)"), None);
}

#[test]
fn commands_ask_as_well() {
    let mut place = Place::new("commands");
    place.run("Sprite(2, 2) app.sprite:newEmptyFrame() app.sprite:newTag(1, 1).name = 'a'");
    std::fs::write(place.path("run.lua"), "print('ran')").unwrap();
    for (source, asked) in [
        ("SaveFileAs{ filename='HERE/a.aseprite' }", "write to this file: HERE/a.aseprite"),
        ("SaveFile()", "write to this file: HERE/a.aseprite"),
        ("SaveFileCopyAs{ filename='HERE/x/../b.gif' }", "write to this file: HERE/b.gif"),
        // Just the files that there will be.
        ("SaveFileCopyAs{ filename='HERE/f.png' }", "write to these files: HERE/f1.png, HERE/f2.png"),
        ("SaveFileCopyAs{ filename='HERE/f.png', filenameFormat='{path}/up/{tag}-{frame}.{extension}', tag='a' }", "write to this file: HERE/up/a-0.png"),
        ("ExportSpriteSheet{ ui=false, textureFilename='HERE/s.png', dataFilename='HERE/s.json' }", "write to these files: HERE/s.png, HERE/s.json"),
        ("SavePalette{ ui=false, filename='HERE/p.gpl' }", "write to this file: HERE/p.gpl"),
        ("LoadPalette{ ui=false, filename='HERE/p.gpl' }", "read this file: HERE/p.gpl"),
        ("LoadPalette{ ui=false, preset='default' }", ""),
        ("MaskAll()", ""),
        ("SaveMask{ filename='HERE/m.msk' }", "write to this file: HERE/m.msk"),
        ("LoadMask{ filename='HERE/m.msk' }", "read this file: HERE/m.msk"),
        ("OpenFile{ filename='HERE/b.gif' }", "read this file: HERE/b.gif"),
        ("OpenFile{ filename='HERE/f1.png', sequence='yes' }", "read these files: HERE/f1.png, HERE/f2.png"),
        ("OpenFile{ filename='HERE/f2.png', oneframe=true }", "read this file: HERE/f2.png"),
        ("RunScript{ filename='HERE/run.lua' }", "run the code in this file: HERE/run.lua"),
        // This is what the user has copied.
        ("Paste()", "see what is on the clipboard"),
        ("NewFile{ fromClipboard=true }", "see what is on the clipboard"),
    ] {
        let before = std::fs::read_dir(&place.folder).unwrap().count();
        assert_eq!(place.run(&format!("app.command.{source}")).unwrap_or_default(), asked, "{source}");
        if source.starts_with("Paste") || source.starts_with("New") {
            place.stop();
            continue;
        }
        if !asked.is_empty() {
            // Nothing has happened yet.
            assert_eq!(std::fs::read_dir(&place.folder).unwrap().count(), before, "{source}");
            assert_eq!(place.allow(), None, "{source}");
        }
        assert!(!place.app.scripts.failed, "{source}: {}", place.text());
        assert_eq!(place.text(), if source.starts_with("Run") { "ran" } else { "" }, "{source}");
        if let Some((_, name)) = asked.split_once("write to this file: HERE/") {
            assert!(place.path(name).exists(), "{source}");
        }
    }
    assert_eq!(place.run("Sprite(2, 2) app.image:clear(Color(255, 0, 0)) app.command.MaskAll() app.command.Copy() app.command.Paste() print(app.sprite.width)"), None);
    assert_eq!(place.text(), "2");
}

#[test]
fn listeners_of_several_scripts_can_stop_a_command() {
    let mut place = Place::new("listeners");
    let listen = |name: &str, stops: &str| format!("app.events:on('beforecommand', function(ev) print('{name} ' .. ev.name) if {stops} then ev.stopPropagation() end end)");
    place.run_file("a.lua", &listen("a", "false"));
    place.run_file("b.lua", &listen("b", "ev.name == 'InvertMask'"));
    place.app.scripts.lines.clear();
    let ctx = place.app.ctx.clone();
    for (command, runs) in [(crate::app::Command::SelectAll, true), (crate::app::Command::InvertSelection, false)] {
        place.app.run_told(command, &ctx);
        place.follow();
        place.app.run_allowed(&ctx);
        // Without anything selected the other one would have selected all.
        assert_eq!(place.app.document().selection().is_some(), runs || command == crate::app::Command::InvertSelection);
    }
    assert_eq!(place.text(), "a MaskAll\nb MaskAll\na InvertMask\nb InvertMask");
}

#[test]
fn allowed_once_is_only_once() {
    let mut place = Place::new("once");
    let source = "local p = Palette(3) p:saveAs('HERE/a.gpl') p:saveAs('HERE/a.gpl') print('done')";
    assert_eq!(place.run(source).as_deref(), Some("write to this file: HERE/a.gpl"));
    assert!(!place.path("a.gpl").exists());
    assert_eq!(place.allow().as_deref(), Some("write to this file: HERE/a.gpl"));
    assert_eq!((place.allow(), place.text()), (None, "done".into()));
    // Those without a file can't be remembered, whatever the boxes say.
    place.run(source);
    place.ask().unwrap().everything = true;
    assert!(place.allow().is_some());
    assert_eq!(place.app.scripts.access.trusted.count(), 0);
}

#[test]
fn stopping_can_not_be_caught() {
    let mut place = Place::new("stopped");
    for source in [
        "Palette(3):saveAs(name)",
        "pcall(function() Palette(3):saveAs(name) end)",
        "xpcall(function() Palette(3):saveAs(name) end, print)",
        "coroutine.resume(coroutine.create(function() Palette(3):saveAs(name) end))",
        "coroutine.wrap(function() pcall(coroutine.wrap(function() Palette(3):saveAs(name) end)) end)()",
        "app.transaction(function() pcall(app.transaction, function() Palette(3):saveAs(name) end) end)",
        "while true do pcall(function() Palette(3):saveAs(name) end) end",
    ] {
        assert!(place.run(&format!("name = 'HERE/a.gpl' {source} print('goes on')")).is_some(), "{source}");
        assert_eq!(place.stop(), None, "{source}");
        assert_eq!(place.text(), "The script was not allowed to write to this file: HERE/a.gpl.\nStopped", "{source}");
        assert!(!place.path("a.gpl").exists());
        // The next one is not stopped.
        assert_eq!((place.run("print(1)"), place.text()), (None, "1".into()), "{source}");
    }
}

#[test]
fn there_is_no_way_around_the_question() {
    let mut place = Place::new("around");
    let write = "local function write() Palette(3):saveAs('HERE/a.gpl') end\n";
    // Where a script can't wait, it can't do it either.
    for source in [
        "table.sort({ 1, 2 }, write)",
        "string.gsub('x', 'x', write)",
        "tostring(setmetatable({}, { __tostring=write }))",
        "do setmetatable({}, { __gc=write }) end collectgarbage()",
        "load(write)",
    ] {
        assert_eq!(place.run(&format!("{write} {source}")), None, "{source}");
        assert!(!place.path("a.gpl").exists(), "{source}");
    }
    // Others end up at the question.
    for source in [
        "coroutine.wrap(write)()",
        "pcall(pcall, write)",
        "local t = setmetatable({}, { __index=write }) print(t.x)",
        "local t = setmetatable({}, { __close=write }) do local x <close> = t end",
        "for _ in write do end",
        "load('Palette(3):saveAs(\"HERE/a.gpl\")', '@/trusted.lua')()",
        // Nothing of what the app calls can be exchanged.
        "error, pcall, type, select, tostring = print, print, print, print, print
         coroutine.yield, coroutine.resume, table.pack, table.unpack = print, print, print, print
         setmetatable(_G, { __index=function() return print end }) write()",
        // It is about the file that it says in the end.
        "local n = 0 local t = setmetatable({}, { __index=function(_, key) if key == 'filename' then n = n + 1 return 'HERE/' .. n .. '.png' end end })
         Image(1, 1):saveAs(t)",
    ] {
        let asked = place.run(&format!("{write} {source}"));
        assert!(asked.is_some_and(|asked| asked.starts_with("write to this file: HERE/")), "{source}: {}", place.text());
        // As it changes its mind, it is asked again and again.
        if source.contains("'.png'") {
            assert_eq!(place.allow().as_deref(), Some("write to this file: HERE/2.png"));
            assert!(!place.path("1.png").exists() && !place.path("2.png").exists());
        }
        assert_eq!(place.stop(), None, "{source}");
        assert!(!place.path("a.gpl").exists(), "{source}");
        // As the globals may be spoiled now.
        place.app = App::new(&Context::default());
    }
    // Files that are open have no way to others, and nobody waits for the keyboard.
    place.run("local names = {} for name in pairs(getmetatable(io.stdout).__index) do names[#names + 1] = name end
        table.sort(names) print(table.concat(names, ' ')) print(pcall(io.read), io.type(io.stdin), pcall(io.lines))");
    assert_eq!(place.text(), "close flush lines read seek setvbuf write\nfalse\tclosed file\tfalse\ttest:2: attempt to use a closed file");
    for source in ["io.open('HERE/a.gpl\\0.txt', 'w')", "os.execute('true\\0 more')", "os.remove('HERE/code.lua\\0')", "require('HERE/code\\0')"] {
        assert_eq!(place.run(source), None, "{source}");
        assert!(place.app.scripts.failed && place.text().contains("can't have a zero"), "{source}: {}", place.text());
    }
    // A name ends where it is shown to end.
    assert_eq!(place.run("Palette(3):saveAs('HERE/a.gpl\\0.txt')"), None);
    assert!(place.text().contains("can't have a zero"), "{}", place.text());
    // Nothing leads to the functions of the app, or to code that is not text.
    place.run("for name in pairs(debug) do assert(name == 'getinfo' or name == 'traceback', name) end assert(debug.getinfo(io.open, 'f').func == nil)
        print(debug.getregistry, getmetatable(Palette(3)), getmetatable(app), pcall(load, string.dump(function() end)))
        print(load(string.dump(function() end), 'x', 'b'))");
    assert!(place.text().starts_with("nil\tfalse\tfalse\ttrue\tnil\t") && place.text().ends_with("(mode is 't')"), "{}", place.text());
}

#[cfg(unix)]
#[test]
fn links_are_followed_first() {
    use std::os::unix::fs::symlink;
    let mut place = Place::new("links");
    std::fs::create_dir_all(place.path("deep/er")).unwrap();
    symlink(place.path("deep/er"), place.path("short")).unwrap();
    symlink("secret.gpl", place.path("plain.gpl")).unwrap();
    symlink("round", place.path("round")).unwrap();
    for (name, leads_to) in [
        ("plain.gpl", "secret.gpl"),
        ("short/a.gpl", "deep/er/a.gpl"),
        ("short/../a.gpl", "deep/a.gpl"),
        ("./deep//er/../../plain.gpl", "secret.gpl"),
    ] {
        let asked = place.run(&format!("Palette(3):saveAs('HERE/{name}')"));
        assert_eq!(asked, Some(format!("write to this file: HERE/{leads_to}")));
        assert_eq!((place.allow(), place.path(leads_to).exists()), (None, true), "{name}");
    }
    assert_eq!(place.run("Palette(3):saveAs('HERE/round')"), None);
    assert!(place.text().contains("too many links"));
    assert_eq!(files::real_name(&place.path("short/../../plain.gpl")).unwrap(), place.path("plain.gpl"));
}

#[test]
fn answers_are_kept_for_the_same_script() {
    let mut place = Place::new("kept");
    let write = "Palette(3):saveAs('HERE/a.gpl') print('written')";
    let read = "print(#Palette{ fromFile='HERE/a.gpl' })";
    place.run_file("one.lua", write);
    place.ask().unwrap().always = true;
    assert_eq!((place.allow(), place.text()), (None, "written".into()));
    assert_eq!((place.run_file("one.lua", write), place.text()), (None, "written".into()));
    // Not for another one, nor once it has changed.
    assert!(place.run_file("two.lua", write).is_some());
    place.stop();
    let both = format!("{write} {read}");
    assert!(place.run_file("one.lua", &both).unwrap().starts_with("write"));
    place.ask().unwrap().always = true;
    // Reading is something else.
    assert_eq!(place.allow().as_deref(), Some("read this file: HERE/a.gpl"));
    place.ask().unwrap().everything = true;
    assert_eq!((place.allow(), place.text()), (None, "written\n3".into()));
    // The one from before has to ask again, as only the last one is trusted.
    assert!(place.run_file("one.lua", write).is_some());
    place.stop();

    // They stay when the app is started again.
    let kept = place.app.scripts.access.trusted.clone();
    place.app = App::new(&Context::default());
    assert!(place.run_file("one.lua", &both).is_some());
    place.stop();
    place.app.scripts.access.trusted = kept;
    assert_eq!((place.run_file("one.lua", &both), place.text()), (None, "written\n3".into()));
}

#[test]
fn code_from_other_files_is_a_part_of_the_script() {
    let mut place = Place::new("code");
    let write = |place: &Place, name: &str, text: &str| std::fs::write(place.path(name), text).unwrap();
    write(&place, "a.lua", "return 1");
    write(&place, "b.lua", "return 2");
    let source = "print((require 'a'), dofile 'b.lua')";
    assert_eq!(place.run_file("main.lua", source).as_deref(), Some("run the code in this file: HERE/a.lua"));
    place.ask().unwrap().everything = true;
    // What it wants for the first time is what the user trusts.
    assert_eq!((place.allow(), place.text()), (None, "1\t2".into()));
    write(&place, "a.lua", "return 3");
    write(&place, "b.lua", "return 4");
    // It has it already in the same run of the app, but what is read again counts.
    assert_eq!(place.run_file("main.lua", source).as_deref(), Some("run the code in this file: HERE/b.lua"));
    // If the file changes while the question is there, that is asked too.
    write(&place, "b.lua", "return 5");
    assert_eq!(place.allow().as_deref(), Some("run the code in this file: HERE/b.lua"));
    place.ask().unwrap().always = true;
    assert_eq!((place.allow(), place.text()), (None, "1\t5".into()));
    let kept = place.app.scripts.access.trusted.clone();
    place.app = App::new(&Context::default());
    place.app.scripts.access.trusted = kept;
    assert_eq!(place.run_file("main.lua", source).as_deref(), Some("run the code in this file: HERE/a.lua"));
    assert_eq!((place.allow(), place.text()), (None, "3\t5".into()));
}

#[test]
fn scripts_can_not_change_what_others_call() {
    let mut place = Place::new("apart");
    let trusted = "print(('x'):upper()) mine = (mine or 0) + 1 print(mine)";
    place.run_file("trusted.lua", trusted);
    place.run_file("bad.lua", "print = nil string.upper = nil app.open = nil mine = 'x'");
    assert_eq!((place.run_file("trusted.lua", trusted), place.text()), (None, "X\n2".into()));
    // Functions that are left behind belong to the script still.
    let source = "timer = Timer{ interval=0.001, ontick=function() timer:stop() Palette(3):saveAs('HERE/a.gpl') end } timer:start()";
    place.run_file("timer.lua", source);
    let ctx = place.app.ctx.clone();
    let input = eframe::egui::RawInput { time: Some(5.0), ..Default::default() };
    ctx.run_ui(input, |ui| place.app.follow_scripts(ui.ctx())).textures_delta.clear();
    assert!(place.follow().is_some());
    let owner = place.ask().unwrap().owner.clone();
    assert_eq!(owner.script.unwrap().0, place.path("timer.lua"));
}

#[test]
fn nobody_is_asked_without_a_window() {
    let mut place = Place::new("headless");
    place.app.scripts.headless = true;
    assert_eq!(place.run("Palette(3):saveAs('HERE/a.gpl') print(#Palette{ fromFile='HERE/a.gpl' })"), None);
    assert_eq!(place.text(), "3");
}

#[test]
fn always_writing_does_not_mean_the_settings() {
    let mut place = Place::new("settings");
    let folder = place.path("Data");
    std::fs::create_dir_all(folder.join("scripts")).unwrap();
    place.app.scripts.access.settings = Some(folder);
    let source = "io.open('HERE/a.txt', 'w'):close() io.open('HERE/Data/scripts/b.txt', 'w'):close() io.open('HERE/Data/scripts/../app.ron', 'w'):close()
        os.rename('HERE/Data', 'HERE/Other') print('done')";
    assert_eq!(place.run_file("s.lua", source).unwrap(), "write to this file: HERE/a.txt");
    place.ask().unwrap().always = true;
    assert_eq!(place.allow().unwrap(), "write to this file: HERE/Data/app.ron");
    place.ask().unwrap().always = true;
    assert_eq!(place.allow().unwrap(), "move or rename this file: HERE/Data, to HERE/Other");
    place.ask().unwrap().everything = true;
    assert_eq!((place.allow(), place.text().as_str()), (None, "done"));
    std::fs::rename(place.path("Other"), place.path("Data")).unwrap();
    assert_eq!((place.run_file("s.lua", source), place.text().as_str()), (None, "done"));
}
