//! The scripts in the user's folder, for File → Scripts, and those from anywhere else.

use std::{
    path::{Path, PathBuf},
};

use eframe::egui::Context;
use egui_phosphor::regular as icon;

use super::{App, Command, extensions::Place, files, menu::Menu};
use crate::disk::{self, FileDialog, Wanted, fs};

/// How many scripts and how many folders inside of each other are looked at.
const MOST: usize = 500;
const DEEPEST: usize = 8;

/// Scripts of a folder, by their places among all.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Folder {
    name: String,
    folders: Vec<Folder>,
    scripts: Vec<usize>,
}

#[derive(Default)]
pub(super) struct ScriptFiles {
    /// Only once there is one for them.
    folder: Option<PathBuf>,
    inside: Folder,
    /// The paths in the folder of all that have been there while the app runs, so
    /// that each keeps its place when others come and go.
    names: Vec<String>,
    last: Option<PathBuf>,
    /// Whether the window had the keys the last time.
    focused: bool,
}

impl ScriptFiles {
    fn place(&mut self, name: String) -> usize {
        self.names.iter().position(|other| *other == name).unwrap_or_else(|| {
            self.names.push(name);
            self.names.len() - 1
        })
    }

    /// Looks what there is in a folder. `within` is the way to it, with a slash at
    /// the end.
    fn look(&mut self, path: &Path, within: &str, depth: usize, left: &mut usize) -> Folder {
        let mut found = Folder::default();
        let entries = fs::read_dir(path).into_iter().flatten().flatten();
        // Shortcuts are kept by the names, one to a line.
        let mut names: Vec<_> = entries.filter_map(|entry| entry.file_name().into_string().ok()).collect();
        names.retain(|name| !name.starts_with('.') && !name.contains(char::is_control));
        names.sort_by_cached_key(|name| (name.to_lowercase(), name.clone()));
        for name in names {
            let path = path.join(&name);
            let is_script = path.extension().is_some_and(|kind| kind.eq_ignore_ascii_case("lua"));
            if disk::is_dir(&path) {
                if depth < DEEPEST {
                    let inside = self.look(&path, &format!("{within}{name}/"), depth + 1, left);
                    if !inside.folders.is_empty() || !inside.scripts.is_empty() {
                        found.folders.push(Folder { name, ..inside });
                    }
                }
            } else if is_script && *left > 0 {
                *left -= 1;
                let place = self.place(format!("{within}{name}"));
                found.scripts.push(place);
            }
        }
        found
    }

    /// Where all scripts of the folder are.
    pub(super) fn paths(&self) -> impl Iterator<Item = PathBuf> {
        let there = self.folder.iter().flat_map(|folder| {
            let names = self.names.iter().enumerate().filter(|(place, _)| self.is_there(*place));
            names.map(|(_, name)| files::join(folder, Path::new(name)))
        });
        there.collect::<Vec<_>>().into_iter()
    }

    /// The one that has run last.
    pub(super) fn last(&self) -> Option<PathBuf> {
        self.last.clone()
    }

    fn is_there(&self, place: usize) -> bool {
        fn has(folder: &Folder, place: usize) -> bool {
            folder.scripts.contains(&place) || folder.folders.iter().any(|folder| has(folder, place))
        }
        has(&self.inside, place)
    }

    /// The name of a script in menus.
    pub(super) fn title(&self, place: usize) -> String {
        self.names.get(place).map_or_else(String::new, |name| title(Path::new(name)))
    }
}

fn title(path: &Path) -> String {
    path.file_stem().unwrap_or_default().to_string_lossy().into_owned()
}

impl App {
    /// Has File → Scripts show what is in a folder.
    pub fn use_scripts(&mut self, folder: PathBuf) {
        self.script_files.folder = Some(folder);
        self.look_for_scripts();
    }

    pub(super) fn look_for_scripts(&mut self) {
        let Some(folder) = self.script_files.folder.clone() else {
            return;
        };
        let inside = self.script_files.look(&folder, "", 0, &mut { MOST });
        if inside != self.script_files.inside {
            self.script_files.inside = inside;
            self.name_scripts(self.script_files.names.clone());
        }
    }

    /// Looks again when the user comes back from somewhere else.
    pub(super) fn follow_script_files(&mut self, ctx: &Context) {
        let focused = ctx.input(|i| i.focused);
        if focused && !std::mem::replace(&mut self.script_files.focused, focused) {
            self.look_for_scripts();
        }
        self.script_files.focused = focused;
    }

    pub(super) fn scripts_menu(&self) -> Menu {
        let mut menu = self.script_folder_menu(&self.script_files.inside);
        menu.separator();
        self.item(&mut menu, Command::RunScriptFile);
        self.item(&mut menu, Command::RunLastScript);
        self.check_item(&mut menu, self.scripts.console.open, Command::ToggleConsole);
        self.check_item(&mut menu, self.scripts.debugger.open, Command::ToggleDebugger);
        menu.separator();
        self.item(&mut menu, Command::OpenScriptsFolder);
        self.item(&mut menu, Command::RescanScripts);
        self.added_items(&mut menu, Place::Scripts);
        menu.separator();
        self.added_items(&mut menu, Place::Elsewhere);
        self.item(&mut menu, Command::Extensions);
        menu
    }

    fn script_folder_menu(&self, folder: &Folder) -> Menu {
        let mut menu = Menu::default();
        for inside in &folder.folders {
            menu.submenu(icon::FOLDER, &inside.name, self.script_folder_menu(inside));
        }
        menu.separator();
        for place in &folder.scripts {
            self.item(&mut menu, Command::RunScript(*place));
        }
        menu
    }

    pub(super) fn can_run_on_scripts(&self, command: Command) -> bool {
        let files = &self.script_files;
        match command {
            Command::RunScript(place) => files.is_there(place),
            Command::RunLastScript => files.last.is_some(),
            _ => files.folder.is_some(),
        }
    }

    pub(super) fn run_for_scripts(&mut self, command: Command) {
        match command {
            Command::RunScript(place) => {
                let files = &self.script_files;
                if let Some((folder, name)) = files.folder.as_ref().zip(files.names.get(place)) {
                    self.run_script_file(&files::join(folder, Path::new(name)));
                }
            }
            Command::RunScriptFile => {
                let mut dialog = FileDialog::new().set_title(t!("script_files.run_script")).add_filter(t!("script_files.lua_scripts"), &["lua"]);
                if let Some(folder) = self.script_files.last.as_ref().and_then(|last| last.parent()) {
                    dialog = dialog.set_directory(folder);
                }
                self.ask_for_file(dialog, Wanted::File, |app, path| app.run_script_file(&path));
            }
            Command::RunLastScript => {
                if let Some(path) = self.script_files.last.clone() {
                    self.with_places(&[path.clone()], move |app| app.run_script_file(&path));
                }
            }
            #[cfg(target_arch = "wasm32")]
            Command::OpenScriptsFolder => {
                let dialog = FileDialog::new().set_title(t!("script_files.folder_for_scripts"));
                self.ask_for_file(dialog, Wanted::Folder, |app, folder| {
                    app.scripts_folder = Some(folder.clone());
                    app.use_scripts(folder);
                });
            }
            #[cfg(not(target_arch = "wasm32"))]
            Command::OpenScriptsFolder => {
                let Some(folder) = self.script_files.folder.clone() else {
                    return;
                };
                match fs::create_dir_all(&folder) {
                    Ok(()) => self.open_with(&folder, super::open_with::With::Default),
                    Err(e) => self.fail(key!("could_not.make"), &folder, &e.to_string()),
                }
            }
            _ => {
                let folder: Vec<_> = self.script_files.folder.iter().cloned().collect();
                #[cfg(target_arch = "wasm32")]
                self.with_places(&folder, |_| disk::look(Self::look_for_scripts));
                #[cfg(not(target_arch = "wasm32"))]
                self.with_places(&folder, Self::look_for_scripts);
            }
        }
    }

    /// Runs the script in a file.
    pub fn run_script_file(&mut self, path: &Path) {
        // Errors say where they are, so it should be clear from anywhere.
        let path = disk::absolute(path);
        match fs::read(&path) {
            Ok(source) => {
                let source = String::from_utf8_lossy(&source);
                self.run_script(&title(&path), &source, &format!("@{}", path.display()), &[]);
                self.script_files.last = Some(path);
            }
            Err(e) => self.fail(key!("could_not.run"), &path, &e.to_string()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use super::super::menu::Item;

    fn labels(menu: &Menu) -> Vec<String> {
        let labels = menu.items().iter().map(|item| match item {
            Item::Line => "-".to_owned(),
            Item::Entry(entry) => entry.label.clone(),
            Item::Menu { label, menu, .. } => format!("{label}: {}", labels(menu).join(", ")),
        });
        labels.collect()
    }

    #[test]
    fn the_menu_has_the_scripts_of_the_folder() {
        let folder = std::env::temp_dir().join(format!("sprite-script-files-{}", std::process::id()));
        let _ = fs::remove_dir_all(&folder);
        for inside in ["Shapes/Round", "empty", ".hidden"] {
            fs::create_dir_all(folder.join(inside)).unwrap();
        }
        let write = |name: &str, text: &str| fs::write(folder.join(name), text).unwrap();
        for name in ["zoom.lua", "Border.LUA", "notes.txt", ".secret.lua", "Shapes/Star.lua", "Shapes/Round/Ball.lua", ".hidden/no.lua"] {
            write(name, "");
        }
        let mut app = App::new(&Context::default());
        app.scripts.headless = true;
        assert!(!app.can_run(Command::OpenScriptsFolder));
        app.use_scripts(folder.clone());
        let first = |app: &App| labels(&app.scripts_menu())[..4].to_vec();
        assert_eq!(first(&app), ["Shapes: Round: Ball, -, Star", "-", "Border", "zoom"]);

        // One has a shortcut, and others come and go.
        let known = |app: &App, title: &str| {
            app.known_commands().into_iter().find(|listed| listed.entry.label == title).map(|listed| (listed.entry.action, listed.path))
        };
        let (zoom, path) = known(&app, "zoom").unwrap();
        assert_eq!(path, "File › Scripts");
        assert_eq!(known(&app, "Star").unwrap().1, "File › Scripts › Shapes");
        let keys = super::super::keymap::shortcut_from(eframe::egui::Key::F6, eframe::egui::Modifiers::SHIFT);
        app.set_shortcuts(zoom, &[keys]);
        write("Arc.lua", "");
        write("Arch.lua", "");
        fs::remove_file(folder.join("Border.LUA")).unwrap();
        app.run_for_scripts(Command::RescanScripts);
        assert_eq!(first(&app)[2..], ["Arc", "Arch"]);
        assert_eq!(app.keymap.find(eframe::egui::Key::F6, eframe::egui::Modifiers::SHIFT).map(|found| found.0), Some(zoom));

        // The next run of the app has them in other places.
        let changes = app.changed_shortcuts().clone();
        let mut next = App::new(&Context::default());
        next.scripts.headless = true;
        next.restore_shortcuts(changes);
        next.use_scripts(folder.clone());
        let (moved, _) = known(&next, "zoom").unwrap();
        assert_ne!(moved, zoom);
        assert_eq!(next.keymap.keys(moved), [keys]);
        // They also survive in files.
        let file = folder.join("keys.txt");
        next.export_shortcuts(&file).unwrap();
        assert!(fs::read_to_string(&file).unwrap().contains("\nScript zoom.lua = Shift+F6\n"));
        assert_eq!(app.import_shortcuts(&file), Ok(Vec::new()));
        assert_eq!(app.keymap.keys(zoom), [keys]);

        // Running one, and then again.
        write("zoom.lua", "print(1)\nerror('no')");
        assert!(!next.can_run(Command::RunLastScript));
        next.run_for_scripts(moved);
        next.finish_scripts();
        assert!(next.can_run(Command::RunLastScript));
        next.run_for_scripts(Command::RunLastScript);
        next.finish_scripts();
        let lines: Vec<_> = next.scripts.lines.iter().map(|line| line.text.as_str()).collect();
        assert_eq!(lines[..], [lines[0], lines[1], "1", lines[1]]);
        assert!(lines[1].contains("zoom.lua:2: no"), "{}", lines[1]);

        fs::remove_file(folder.join("zoom.lua")).unwrap();
        next.look_for_scripts();
        assert!(!next.can_run(moved));
        fs::remove_dir_all(&folder).unwrap();
    }
}
