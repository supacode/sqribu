//! The scripts of extensions that are on: starting them, ending them, and the
//! commands that they add.

use std::{
    collections::{BTreeMap, HashMap},
    path::{Path, PathBuf},
    time::Duration,
};

use eframe::egui::{Context, Event};
use mlua::{Function, Table};
use web_time::Instant;

use super::{INFO, PACKAGE, PREFERENCES, installing, package::Kind, places::{self, Node, Place}, small};
use crate::disk::fs;
use crate::app::{App, Command, Dialog, keymap::ExtraKey, scripts::{self, TOO_LONG}, writing};

/// How long the last function of an extension may take. Nobody can wait for it.
const FAREWELL: Duration = Duration::from_secs(3);
/// How long one function may take to say whether a command is enabled, and all of
/// them before the window goes on.
const MOMENT: Duration = Duration::from_millis(15);
const MOMENTS: Duration = Duration::from_millis(40);
/// How long to wait with asking them after something has happened.
const LATER: Duration = Duration::from_millis(200);
/// How many commands and so on one extension can add.
const MOST: usize = 200;

/// What an extension adds to the menus.
pub(in crate::app) struct Added {
    /// The part of a menu that it is in, if any.
    pub(in crate::app) group: Option<String>,
    pub(in crate::app) what: What,
}

pub(in crate::app) enum What {
    Command(Box<AddedCommand>),
    /// A menu for others that have its name as their group.
    Menu { id: String, title: String },
    Line,
}

pub(in crate::app) struct AddedCommand {
    pub(in crate::app) id: String,
    pub(in crate::app) title: String,
    /// Among all that there have been since the app was started.
    pub(in crate::app) place: usize,
    pub(in crate::app) onclick: Function,
    pub(in crate::app) onenabled: Option<Function>,
    pub(in crate::app) onchecked: Option<Function>,
    /// What those two have said the last time.
    pub(in crate::app) enabled: bool,
    pub(in crate::app) checked: Option<bool>,
    /// Whether something was wrong with them, which is said once.
    failed: bool,
}

impl AddedCommand {
    pub(in crate::app) fn new(id: String, title: String, onclick: Function, onenabled: Option<Function>, onchecked: Option<Function>) -> Self {
        let checked = onchecked.is_some().then_some(false);
        // Until it is known, as most can do something.
        Self { id, title, place: 0, onclick, onenabled, onchecked, enabled: true, checked, failed: false }
    }
}

/// An extension with scripts that were started.
pub(in crate::app) struct Running {
    pub(in crate::app) name: String,
    pub(in crate::app) title: String,
    pub(in crate::app) version: String,
    pub(in crate::app) folder: PathBuf,
    /// Tells it from an earlier time that it was on.
    pub(in crate::app) number: u64,
    /// The number of the Lua that it is in.
    lua: Option<u64>,
    /// Only there once its scripts have begun.
    pub(in crate::app) preferences: Option<Table>,
    /// What the file has.
    saved: Vec<u8>,
    pub(in crate::app) exits: Vec<Function>,
    pub(in crate::app) added: Vec<Added>,
    /// What it wanted to do and can't.
    pub(in crate::app) notes: Vec<String>,
}

impl Running {
    pub(in crate::app) fn commands(&self) -> impl Iterator<Item = &AddedCommand> {
        self.added.iter().filter_map(|added| match &added.what {
            What::Command(command) => Some(&**command),
            _ => None,
        })
    }

    fn commands_mut(&mut self) -> impl Iterator<Item = &mut AddedCommand> {
        self.added.iter_mut().filter_map(|added| match &mut added.what {
            What::Command(command) => Some(&mut **command),
            _ => None,
        })
    }

    pub(in crate::app) fn has_room(&self) -> bool {
        self.added.len() < MOST
    }
}

/// All of them, and what is known about their commands.
#[derive(Default)]
pub(in crate::app) struct Scripted {
    pub(in crate::app) running: Vec<Running>,
    last_number: u64,
    /// The names of all commands that there have been, by their places. They have the
    /// extension in front.
    names: Vec<String>,
    /// Whether commands have come or gone.
    changed: bool,
    /// When to ask which commands are enabled, and where to begin with it.
    due: Option<Instant>,
    next: usize,
    /// What is in which menu.
    pub(super) menus: HashMap<Place, Vec<Node>>,
}

impl Scripted {
    pub(in crate::app) fn get_mut(&mut self, number: u64) -> Option<&mut Running> {
        self.running.iter_mut().find(|running| running.number == number)
    }

    /// What the scripts of an extension wanted to do and can't.
    pub(super) fn notes(&self, name: &str) -> &[String] {
        self.running.iter().find(|running| running.name == name).map_or(&[], |running| &running.notes)
    }

    pub(in crate::app) fn command(&self, place: usize) -> Option<&AddedCommand> {
        self.commands().find(|command| command.place == place)
    }

    /// The last one wins if several extensions have the same name for one.
    pub(in crate::app) fn command_named(&self, id: &str) -> Option<&AddedCommand> {
        self.commands().filter(|command| command.id == id).last()
    }

    pub(in crate::app) fn commands(&self) -> impl Iterator<Item = &AddedCommand> {
        self.running.iter().flat_map(Running::commands)
    }

    /// Adds something, or puts it in the place of what had the same name.
    pub(in crate::app) fn add(&mut self, number: u64, mut added: Added) {
        let Some(running) = self.running.iter_mut().find(|running| running.number == number) else {
            return;
        };
        let same = |other: &Added| match (&other.what, &added.what) {
            (What::Command(one), What::Command(other)) => one.id == other.id,
            (What::Menu { id: one, .. }, What::Menu { id: other, .. }) => one == other,
            _ => false,
        };
        let before = running.added.iter().position(same);
        if let What::Command(command) = &mut added.what {
            let name = format!("{}/{}", running.name, command.id);
            command.place = self.names.iter().position(|other| *other == name).unwrap_or_else(|| {
                self.names.push(name);
                self.names.len() - 1
            });
        }
        match before {
            Some(place) => running.added[place] = added,
            None => running.added.push(added),
        }
        self.has_changed();
    }

    pub(in crate::app) fn has_changed(&mut self) {
        self.changed = true;
        self.due = Some(Instant::now());
    }
}

/// How many files of an extension are looked at, how deep inside and how large all
/// of them can be.
const MOST_FILES: usize = 20_000;
const DEEPEST: usize = 16;
const MOST_BYTES: u64 = 256 << 20;

/// Finds everything with code in a folder, and not what links lead to.
fn find_code(folder: &Path, within: &str, depth: usize, found: &mut BTreeMap<String, String>) {
    for entry in fs::read_dir(folder.join(within)).into_iter().flatten().flatten() {
        if found.len() > MOST_FILES {
            return;
        }
        let name = entry.file_name().to_string_lossy().into_owned();
        let path = if within.is_empty() { name } else { format!("{within}/{name}") };
        if entry.file_type().is_ok_and(|kind| kind.is_dir()) {
            if depth < DEEPEST {
                find_code(folder, &path, depth + 1, found);
            }
        } else if Path::new(&path).extension().is_some_and(|ending| ending.eq_ignore_ascii_case("lua")) {
            found.entry(path).or_default();
        }
    }
}

/// Tells what an extension consists of apart from any other version of it: the files
/// that it came with, and all code. Whatever the user allows it ends once that is
/// different. What it remembers may change. `read` has what is known already.
/// Nothing if there is too much to look at.
fn contents(folder: &Path, read: BTreeMap<String, String>) -> Option<String> {
    let is_run = read.contains_key(PREFERENCES);
    let mut files = read;
    find_code(folder, "", 0, &mut files);
    for path in installing::list(folder).unwrap_or_default().into_iter().chain([PACKAGE, INFO].map(str::to_owned)) {
        files.entry(path).or_default();
    }
    if !is_run {
        files.remove(PREFERENCES);
    }
    if files.len() > MOST_FILES {
        return None;
    }
    let mut left = MOST_BYTES;
    let mut all = String::new();
    for (path, mut hash) in files {
        let file = folder.join(&path);
        if hash.is_empty()
            && let Ok(about) = fs::metadata(&file)
            && about.is_file()
        {
            left = left.checked_sub(about.len())?;
            hash = scripts::hash(&fs::read(&file).ok()?);
        }
        all += &format!("{path:?} {hash}\n");
    }
    Some(scripts::hash(all.as_bytes()))
}

impl App {
    /// Starts the scripts of those that are on, unless they run already.
    pub(super) fn start_extensions(&mut self) {
        for place in 0..self.extensions.list.len() {
            let extension = &self.extensions.list[place];
            let package = &extension.package;
            let runs = self.extensions.scripted.running.iter().any(|running| running.name == package.name);
            if !extension.on || runs || package.parts(Kind::Scripts).next().is_none() {
                continue;
            }
            let (mut sources, mut problems) = (Vec::new(), Vec::new());
            // What is run is what they are known by.
            let mut read = BTreeMap::new();
            for part in package.parts(Kind::Scripts) {
                let path = extension.folder.join(&part.path);
                match small(&path).and_then(|path| fs::read(path).map_err(|e| e.to_string())) {
                    Ok(source) => {
                        read.insert(part.path.clone(), scripts::hash(&source));
                        sources.push((format!("@{}", path.display()), source));
                    }
                    Err(e) => problems.push(format!("{}: {}: {e}", package.title, part.path)),
                }
            }
            let (folder, content) = (extension.folder.clone(), contents(&extension.folder, read));
            let kept = small(&extension.folder.join(PREFERENCES)).and_then(|path| fs::read(path).map_err(|e| e.to_string())).ok();
            let running = Running {
                name: package.name.clone(),
                title: package.title.clone(),
                version: package.version.clone(),
                folder: extension.folder.clone(),
                number: self.extensions.scripted.last_number + 1,
                lua: None,
                preferences: None,
                saved: kept.clone().unwrap_or_default(),
                exits: Vec::new(),
                added: Vec::new(),
                notes: Vec::new(),
            };
            let (title, number) = (running.title.clone(), running.number);
            self.extensions.scripted.last_number = number;
            self.extensions.scripted.running.push(running);
            problems.into_iter().for_each(|problem| self.scripts.print(problem, true));
            let lua = self.start_plugin(&title, number, folder, content, sources, kept);
            if let Some(running) = self.extensions.scripted.get_mut(number) {
                running.lua = lua;
            }
        }
    }

    /// Lets the scripts of an extension end, and forgets what they have added.
    pub(super) fn stop_extension(&mut self, name: &str) {
        let Some(place) = self.extensions.scripted.running.iter().position(|running| running.name.eq_ignore_ascii_case(name)) else {
            return;
        };
        let running = &self.extensions.scripted.running[place];
        let (number, title, lua) = (running.number, running.title.clone(), running.lua);
        let exits = running.exits.clone();
        lua.into_iter().for_each(|lua| self.end_stopped(lua));
        for exit in exits {
            if let Err(problem) = self.say_farewell(number, &exit, FAREWELL) {
                self.scripts.print(format!("{title}: {problem}"), true);
            }
        }
        lua.into_iter().for_each(|lua| self.forget_lua(lua));
        self.save_preferences();
        self.extensions.scripted.running.retain(|running| running.number != number);
        self.extensions.scripted.has_changed();
    }

    /// Ends all of them, along with the app.
    pub(in crate::app) fn stop_extensions(&mut self) {
        while let Some(last) = self.extensions.scripted.running.last() {
            let name = last.name.clone();
            self.stop_extension(&name);
        }
    }

    /// Writes down what the extensions want to remember, where that has changed.
    pub(in crate::app) fn save_preferences(&mut self) {
        let mut problems = Vec::new();
        for running in &mut self.extensions.scripted.running {
            let Some(preferences) = &running.preferences else {
                continue;
            };
            let text = match scripts::preferences_text(preferences) {
                Ok(text) => text,
                Err(problem) => {
                    problems.push(format!("{}: {problem}", running.title));
                    continue;
                }
            };
            // A file for nothing at all would only be in the way.
            if text == running.saved || (running.saved.is_empty() && preferences.is_empty()) {
                continue;
            }
            // It would be a way to write to any other file.
            if running.folder.join(PREFERENCES).is_symlink() {
                problems.push(t!("extensions.running.title_preferences_is_a_link_so_nothing", title = running.title, preferences = PREFERENCES));
                continue;
            }
            match writing::replace(&running.folder.join(PREFERENCES), text.clone()) {
                Ok(()) => running.saved = text,
                Err(e) => problems.push(format!("{}: {PREFERENCES}: {e}", running.title)),
            }
        }
        problems.into_iter().for_each(|problem| self.scripts.print(problem, true));
    }

    /// Keeps up with the commands of extensions, once in every frame.
    pub(in crate::app) fn follow_extensions(&mut self, ctx: &Context) {
        if std::mem::take(&mut self.extensions.scripted.changed) {
            self.extensions.scripted.menus = places::menus(&self.extensions.scripted.running);
            self.name_extension_commands(self.extensions.scripted.names.clone());
            self.use_shortcuts_of_extensions();
        }
        let is_idle = self.scripts.is_idle();
        let scripted = &mut self.extensions.scripted;
        let asks = |command: &AddedCommand| command.onenabled.is_some() || command.onchecked.is_some();
        if !scripted.commands().any(asks) {
            return;
        }
        // The answers can only be others after something has happened.
        let happened = |event: &Event| !matches!(event, Event::PointerMoved(_) | Event::MouseMoved(_));
        if scripted.due.is_none() && (!is_idle || ctx.input(|i| i.events.iter().any(happened))) {
            scripted.due = Some(Instant::now() + LATER);
        }
        let Some(wait) = scripted.due.map(|due| due.saturating_duration_since(Instant::now())) else {
            return;
        };
        let is_free = matches!(self.dialog, None | Some(Dialog::Extensions(_))) && self.drag.is_none() && is_idle;
        if wait.is_zero() && is_free {
            self.extensions.scripted.due = None;
            self.ask_extensions();
        } else if is_free {
            ctx.request_repaint_after(wait);
        }
    }

    /// Asks which commands are enabled and checked. Menus are drawn all the time, and
    /// only show what is known from here.
    pub(in crate::app) fn ask_extensions(&mut self) {
        let places: Vec<_> = self.extensions.scripted.commands().map(|command| command.place).collect();
        let start = Instant::now();
        let first = self.extensions.scripted.next.min(places.len());
        for (count, place) in places.iter().skip(first).chain(&places[..first]).enumerate() {
            if start.elapsed() > MOMENTS {
                self.extensions.scripted.next = (first + count) % places.len();
                self.extensions.scripted.due = Some(Instant::now() + LATER);
                return;
            }
            self.ask_extension_command(*place);
        }
    }

    fn ask_extension_command(&mut self, place: usize) {
        let Some(command) = self.extensions.scripted.command(place) else {
            return;
        };
        let title = command.title.clone();
        let functions = [command.onenabled.clone(), command.onchecked.clone()];
        for (is_enabled, function) in [true, false].into_iter().zip(functions) {
            let Some(function) = function else {
                continue;
            };
            let answer = self.ask_function(&function, MOMENT);
            let command = self.extensions.scripted.running.iter_mut().flat_map(Running::commands_mut).find(|command| command.place == place);
            let Some(command) = command else {
                return;
            };
            let (answer, problem) = match answer {
                Ok(answer) => (answer, None),
                Err(problem) if problem.contains(TOO_LONG) => {
                    // It would be slow each time.
                    let what = if is_enabled { &mut command.onenabled } else { &mut command.onchecked };
                    *what = None;
                    (is_enabled, Some(problem))
                }
                Err(problem) => (false, Some(problem)),
            };
            if is_enabled {
                command.enabled = answer;
            } else {
                command.checked = Some(answer);
            }
            if let Some(problem) = problem.filter(|_| !std::mem::replace(&mut command.failed, true)) {
                self.scripts.print(format!("{title}: {problem}"), true);
            }
        }
    }

    /// Uses the shortcuts of extensions, also those for their own commands.
    pub(super) fn use_shortcuts_of_extensions(&mut self) {
        let mut all = self.extensions.shortcuts.clone();
        all.extend(self.extensions.own_shortcuts.iter().filter_map(|own| {
            let command = self.extensions.scripted.command_named(&own.name)?;
            Some(ExtraKey { command: Command::RunExtension(command.place), keys: own.keys, removed: own.removed })
        }));
        self.use_extra_keys(all);
    }

    pub(in crate::app) fn run_extension_command(&mut self, place: usize) {
        // Something may have changed a moment ago.
        self.ask_extension_command(place);
        let command = self.extensions.scripted.command(place).filter(|command| command.enabled);
        if let Some((title, onclick)) = command.map(|command| (command.title.clone(), command.onclick.clone())) {
            self.run_function(&title, onclick, ());
            self.extensions.scripted.due = Some(Instant::now());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An app with extensions that each have one script, and the folder they are in.
    fn with(test: &str, scripts: &[(&str, &str)]) -> (App, PathBuf) {
        let folder = std::env::temp_dir().join(format!("sprite-running-{test}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&folder);
        for (name, script) in scripts {
            let folder = folder.join(name);
            fs::create_dir_all(&folder).unwrap();
            let package = format!(r#"{{ "name": "{name}", "displayName": "The {name}", "version": "1.2", "contributes": {{ "scripts": [{{ "path": "./main.lua" }}] }} }}"#);
            fs::write(folder.join("package.json"), package).unwrap();
            fs::write(folder.join("main.lua"), script).unwrap();
        }
        let mut app = App::new(&Context::default());
        app.use_extensions(folder.clone());
        settle(&mut app);
        (app, folder)
    }

    fn settle(app: &mut App) {
        for _ in 0..200 {
            let ctx = app.ctx.clone();
            app.follow_scripts(&ctx);
            app.follow_extensions(&ctx);
            if app.scripts.is_idle() {
                return;
            }
        }
        panic!("It never ends.");
    }

    fn printed(app: &mut App) -> String {
        let text = app.scripts.lines.iter().map(|line| line.text.as_str()).collect::<Vec<_>>().join("\n");
        app.scripts.clear();
        text
    }

    fn run(app: &mut App, id: &str) {
        let place = app.extensions.scripted.command_named(id).unwrap().place;
        app.run_extension_command(place);
        settle(app);
    }

    #[test]
    fn scripts_start_remember_and_end() {
        let script = "function init(plugin)
               print(plugin.name, plugin.displayName, plugin.version, plugin.path:sub(-3), plugin.preferences.count, plugin.nothing)
               plugin.preferences.count = (plugin.preferences.count or 0) + 1
               kept = plugin
               Timer{ interval=0.01, ontick=print }:start()
               app.events:on('sitechange', print)
             end
             function exit(plugin) print('bye') plugin.preferences.ended = true end";
        let (mut app, folder) = with("remember", &[("one", script)]);
        assert_eq!(printed(&mut app), "one\tThe one\t1.2\tone\tnil\tnil");
        let file = folder.join("one").join(PREFERENCES);
        assert!(!file.exists());
        app.save_preferences();
        assert_eq!(fs::read(&file).unwrap(), b"return {count=1}\n");

        app.turn_extension("one", false);
        assert_eq!(printed(&mut app), "bye");
        assert_eq!(fs::read(&file).unwrap(), b"return {count=1,ended=true}\n");

        app.turn_extension("one", true);
        settle(&mut app);
        assert_eq!(printed(&mut app), "one\tThe one\t1.2\tone\t1\tnil");
        app.stop_extensions();
        assert_eq!(fs::read(&file).unwrap(), b"return {count=2,ended=true}\n");
        assert!(app.extensions.scripted.running.is_empty());
        // What is damaged is no reason not to start.
        fs::write(&file, "return {").unwrap();
        app.start_extensions();
        settle(&mut app);
        let text = printed(&mut app);
        assert!(text.contains("The one: __pref.lua:1:") && text.ends_with("one\tnil\tnil"), "{text}");
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn the_debugger_stops_in_extensions() {
        let script = "function init(plugin)
               plugin:newCommand{ id='Go', title='Go', onclick=function()
                 print('begins')
                 print('ends')
               end, onenabled=function()
                 return coroutine.wrap(function()
                   return true
                 end)()
               end }
             end
             function exit()
               print('bye')
             end";
        let (mut app, folder) = with("debugger", &[("one", script)]);
        let chunk = app.scripts.debugger.known_files().into_iter().find(|chunk| chunk.ends_with("main.lua")).unwrap();
        app.toggle_debugger();
        app.scripts.debugger.show(&chunk, None);
        // In what has to end at once it does not stop.
        [4, 7, 12].into_iter().for_each(|line| app.toggle_breakpoint(line));
        app.ask_extensions();
        assert!(app.scripts.debugger.stopped.is_none() && app.extensions.scripted.commands().all(|command| command.enabled));
        let go = |app: &mut App| {
            let place = app.extensions.scripted.command_named("Go").unwrap().place;
            app.run_extension_command(place);
            (0..20).for_each(|_| app.follow_scripts(&app.ctx.clone()));
        };
        go(&mut app);
        assert_eq!(app.scripts.debugger.frame().map(|frame| frame.line), Some(4));
        // Turning it off ends the script, and nothing of it is left.
        app.turn_extension("one", false);
        assert!(app.scripts.is_idle() && !app.scripts.debugger.known_files().is_empty());
        assert_eq!(printed(&mut app), "begins\nStopped\nbye");

        app.turn_extension("one", true);
        settle(&mut app);
        go(&mut app);
        app.go_on_debugging(scripts::Next::Continue);
        settle(&mut app);
        assert_eq!(printed(&mut app), "begins\nends");

        // It also stops where a start goes wrong.
        app.turn_extension("one", false);
        fs::write(folder.join("one/main.lua"), "function init()\n  error('no')\nend").unwrap();
        app.turn_extension("one", true);
        (0..20).for_each(|_| app.follow_scripts(&app.ctx.clone()));
        assert_eq!(app.scripts.debugger.stopped.as_ref().map(|stopped| &stopped.why).cloned().map(|why| matches!(why, scripts::Why::Error(text) if text.contains("no"))), Some(true));
        app.turn_extension("one", false);
        assert!(app.scripts.is_idle());
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn a_broken_one_does_not_harm_the_others() {
        let hangs = "function init(plugin) plugin:newCommand{ id='Slow', title='Slow', onclick=function() end, onenabled=function() while true do end end } end
             function exit() while true do pcall(function() while true do end end) end end";
        let good = "function init(plugin) plugin:newCommand{ id='Good', title='&Good', group='sprite_size', onclick=function() print('clicked') end } end";
        let (mut app, folder) = with("broken", &[("a", "x = = 1"), ("b", "function init() error('no') end"), ("c", hangs), ("d", good), ("e", "init = 3 exit = {}")]);
        let text = printed(&mut app);
        assert!(text.contains("The a: ") && text.contains("main.lua:1: no"), "{text}");
        app.ask_extensions();
        assert_eq!(format!("{text}\n{}", printed(&mut app)).matches(TOO_LONG).count(), 1);
        run(&mut app, "Good");
        assert_eq!(app.extensions.scripted.command_named("Good").unwrap().title, "Good");
        app.ask_extensions();
        assert_eq!(printed(&mut app), "clicked");
        // It is not asked again.
        assert!(app.extensions.scripted.command_named("Slow").is_some_and(|command| command.enabled && command.onenabled.is_none()));
        let start = Instant::now();
        app.turn_extension("c", false);
        assert!(start.elapsed() < FAREWELL * 2 && printed(&mut app).contains("The c: "));
        run(&mut app, "Good");
        assert_eq!(printed(&mut app), "clicked");
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn commands_come_and_go() {
        let script = "function init(plugin)
               local on = false
               plugin:newMenuGroup{ id='mine', title='Mine', group='file_scripts' }
               plugin:newCommand{ id='Switch', title='Switch', group='mine', onclick=function() on = not on end, onchecked=function() return on end }
               plugin:newMenuSeparator{ group='mine' }
               plugin:newCommand{ id='Other', group='mine', onclick=function() app.command.Switch() print(app.command.Switch.id, app.command.Other.enabled) end, onenabled=function() return on end }
               plugin:newCommand{ id='None', title='No function' }
               plugin:newCommand{ id='Away', onclick=function() plugin:deleteCommand('Away') plugin:deleteMenuGroup{ id='mine' } end }
               print(pcall(plugin.newCommand, plugin, {}))
               print(pcall(plugin.deleteCommand, plugin))
               print(pcall(plugin.newMenuGroup, plugin, { title='x' }))
             end";
        let (mut app, folder) = with("commands", &[("one", script)]);
        let text = printed(&mut app);
        assert!(text.contains("Empty id field in plugin:newCommand") && text.contains("No command id") && text.contains("Empty id field in plugin:newMenuGroup"), "{text}");
        app.ask_extensions();
        let ids = |app: &App| app.extensions.scripted.commands().map(|command| (command.id.clone(), command.enabled, command.checked)).collect::<Vec<_>>();
        assert_eq!(ids(&app), [("Switch".into(), true, Some(false)), ("Other".into(), false, None), ("Away".into(), true, None)]);
        let menu = |app: &App| app.extensions.scripted.menus.get(&Place::Scripts).map(|nodes| format!("{nodes:?}"));
        assert_eq!(menu(&app).unwrap(), r#"[Menu("Mine", [Command(0), Line, Command(1)])]"#);

        // What can't be run does nothing.
        run(&mut app, "Other");
        assert_eq!(printed(&mut app), "");
        run(&mut app, "Switch");
        app.ask_extensions();
        assert_eq!(ids(&app)[0].2, Some(true));
        run(&mut app, "Other");
        assert_eq!(printed(&mut app), "Switch\tfalse");
        run(&mut app, "Away");
        settle(&mut app);
        assert_eq!((ids(&app).len(), menu(&app)), (2, None));
        // They are no business of other scripts.
        app.run_lua("print(pcall(function() return app.command.Switch end))");
        settle(&mut app);
        assert!(printed(&mut app).contains("'Switch' not found"));
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn another_content_is_another_extension() {
        let (_, folder) = with("contents", &[("one", "")]);
        let one = folder.join("one");
        let now = || contents(&one, BTreeMap::new()).unwrap();
        let first = now();
        // What it remembers and what it has written itself does not count.
        fs::write(one.join(PREFERENCES), "return {}").unwrap();
        fs::write(one.join("own.txt"), "x").unwrap();
        assert_eq!(now(), first);
        // All code does, wherever it is, and everything that came with it.
        let mut seen = vec![first];
        fs::create_dir(one.join("lib")).unwrap();
        for (name, text) in [("lib/a.lua", "return 1"), ("lib/a.lua", "return 2"), ("main.lua", "x = 1"), ("package.json", "{}"), (INFO, r#"{"installedFiles": ["own.txt"]}"#), ("own.txt", "y")] {
            fs::write(one.join(name), text).unwrap();
            assert!(!seen.contains(&now()), "{name}");
            seen.push(now());
        }
        // Unless it is run as a script.
        let run = |text: &str| contents(&one, BTreeMap::from([(PREFERENCES.to_owned(), text.to_owned())]));
        assert_ne!(run("1"), run("2"));
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn extensions_ask_like_other_scripts() {
        let script = "function init(plugin)
               plugin:newCommand{ id='Write', title='Write', onclick=function() io.open(plugin.path .. '/out.txt', 'w'):close() print('written') end }
             end
             function exit(plugin) io.open(plugin.path .. '/last.txt', 'w'):close() end";
        let (mut app, folder) = with("asks", &[("one", script)]);
        let out = folder.join("one/out.txt");
        let start = |app: &mut App| {
            let place = app.extensions.scripted.command_named("Write").unwrap().place;
            app.run_extension_command(place);
            let ctx = app.ctx.clone();
            (0..5).for_each(|_| app.follow_scripts(&ctx));
        };
        start(&mut app);
        assert!(matches!(app.dialog, Some(Dialog::Script)) && !out.exists());
        app.close_script_dialog();
        app.dialog = None;
        settle(&mut app);
        assert!(!out.exists() && printed(&mut app).contains("not allowed to write"));
        // At the end nobody can be asked, and it is not done.
        let begin = Instant::now();
        app.turn_extension("one", false);
        assert!(begin.elapsed() < FAREWELL && !folder.join("one/last.txt").exists());
        assert!(printed(&mut app).contains("nobody can be asked"));
        fs::remove_dir_all(folder).unwrap();
    }
}
