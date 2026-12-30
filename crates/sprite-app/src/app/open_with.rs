//! Opening the file of a sprite in another program.

use std::{
    cell::RefCell,
    collections::HashMap,
    ffi::OsString,
    io,
    path::{Path, PathBuf},
    process,
};

use egui_phosphor::regular as icon;

use super::{
    App, Command, images,
    menu::{Entry, Menu},
    recent,
};

/// What the menu is called, and what is in it.
pub(super) const TITLE: &str = key!("open_with.open_with");
pub(super) const DEFAULT: &str = key!("open_with.default_app");

/// How many programs a menu has at most.
const MOST: usize = 20;

/// Which program to use.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum With {
    /// The one that the system has for such files.
    Default,
    /// One of those that the system knows for them, by its place in the list.
    Known(usize),
    /// One to be chosen.
    Other,
}

/// How to get to other programs. Until [`App::use_other_apps`] there are none.
pub(super) struct OtherApps {
    list: fn(&Path) -> Vec<PathBuf>,
    start: fn(process::Command) -> io::Result<()>,
    /// Those for files with an extension. Asking the system for them takes a moment.
    known: RefCell<HashMap<OsString, Vec<PathBuf>>>,
}

impl Default for OtherApps {
    fn default() -> Self {
        Self { list: |_| Vec::new(), start: |_| Err(io::ErrorKind::Unsupported.into()), known: RefCell::default() }
    }
}

impl OtherApps {
    fn known(&self, file: &Path) -> Vec<PathBuf> {
        let kind = file.extension().unwrap_or_default().to_ascii_lowercase();
        if let Some(known) = self.known.borrow().get(&kind) {
            return known.clone();
        }
        let mut apps = (self.list)(file);
        // Not this one.
        let own = std::env::current_exe().unwrap_or_default();
        apps.retain(|app| !own.starts_with(app));
        apps.truncate(MOST);
        self.known.borrow_mut().insert(kind, apps.clone());
        apps
    }

    /// Asks again next time, as some may have been installed.
    pub(super) fn forget(&mut self) {
        self.known.get_mut().clear();
    }
}

/// Starts a program and leaves it alone.
pub(super) fn start(mut command: process::Command) -> io::Result<()> {
    let mut child = command.spawn()?;
    // Someone has to wait for it to end, but not the interface.
    std::thread::spawn(move || child.wait());
    Ok(())
}

/// Those that the system knows for a file, the best ones first.
#[cfg(target_os = "macos")]
fn apps_for(file: &Path) -> Vec<PathBuf> {
    use objc2::available;
    use objc2_app_kit::NSWorkspace;
    use objc2_foundation::{NSString, NSURL};

    let Some(text) = file.to_str().filter(|_| available!(macos = 12.0)) else {
        return Vec::new();
    };
    let url = NSURL::fileURLWithPath(&NSString::from_str(text));
    let apps = NSWorkspace::sharedWorkspace().URLsForApplicationsToOpenURL(&url);
    let paths = (0..apps.count()).filter_map(|index| apps.objectAtIndex(index).path());
    paths.map(|path| path.to_string().into()).collect()
}

/// The others have no list that is easy to get at.
#[cfg(not(target_os = "macos"))]
fn apps_for(_: &Path) -> Vec<PathBuf> {
    Vec::new()
}

// No shell ever sees the names of files. They are whole paths, so that none looks
// like an option.

/// Opens a file with what the system has for it.
#[cfg(target_os = "macos")]
fn default_command(file: &Path) -> process::Command {
    let mut command = process::Command::new("open");
    command.arg(file);
    command
}

#[cfg(target_os = "windows")]
fn default_command(file: &Path) -> process::Command {
    use std::os::windows::process::CommandExt as _;
    let mut command = process::Command::new("explorer");
    // Names cannot have quotes in them, and Explorer would cut others at commas.
    command.raw_arg(format!("\"{}\"", file.display()));
    command
}

#[cfg(not(any(target_os = "macos", target_os = "windows")))]
fn default_command(file: &Path) -> process::Command {
    let mut command = process::Command::new("xdg-open");
    command.arg(file);
    command
}

/// Opens a file with a certain program.
fn command_with(app: &Path, file: &Path) -> process::Command {
    if cfg!(target_os = "macos") {
        // Those are folders, which cannot be run themselves.
        let mut command = process::Command::new("open");
        command.arg("-a").arg(app).arg(file);
        return command;
    }
    let mut command = process::Command::new(app);
    command.arg(file);
    command
}

/// Has the user choose a program. `None` if that was cancelled.
#[cfg(not(target_os = "windows"))]
fn chosen_command(file: &Path) -> Option<process::Command> {
    let dialog = rfd::FileDialog::new().set_title(t!("open_with.open_with_2"));
    let dialog = if cfg!(target_os = "macos") {
        dialog.set_directory("/Applications").add_filter(t!("open_with.applications"), &["app"])
    } else {
        dialog.set_directory("/usr/bin")
    };
    Some(command_with(&dialog.pick_file()?, file))
}

/// Windows has a dialog of its own for that, which also starts the program.
#[cfg(target_os = "windows")]
fn chosen_command(file: &Path) -> Option<process::Command> {
    use std::os::windows::process::CommandExt as _;
    let mut command = process::Command::new("rundll32");
    // It takes everything after the name of the function as the path, without quotes.
    command.raw_arg(format!("shell32.dll,OpenAs_RunDLL {}", file.display()));
    Some(command)
}

impl App {
    /// Lets files be opened in other programs.
    pub fn use_other_apps(&mut self) {
        self.other_apps = OtherApps { list: apps_for, start, ..OtherApps::default() };
    }

    /// The programs for a file. What is chosen becomes an action.
    pub(super) fn open_with_menu<A: Clone>(&self, file: Option<&Path>, action: impl Fn(With) -> A) -> Menu<A> {
        let mut menu = Menu::default();
        // Other files may do anything when they are opened.
        let enabled = file.is_some_and(images::is_sprite_or_palette);
        menu.add(Entry::new(icon::ARROW_SQUARE_OUT, t!(DEFAULT), enabled, action(With::Default)));
        menu.separator();
        let apps = file.filter(|_| enabled).map_or_else(Vec::new, |file| self.other_apps.known(file));
        let names: Vec<PathBuf> = apps.iter().map(|app| app.with_extension("")).collect();
        for (place, name) in recent::names(&names).iter().enumerate() {
            menu.add(Entry::new(icon::APP_WINDOW, name, true, action(With::Known(place))));
        }
        menu.separator();
        menu.add(Entry::new(icon::MAGNIFYING_GLASS, t!("open_with.other_app"), enabled, action(With::Other)));
        menu
    }

    /// The same for the file of the showing sprite.
    pub(super) fn open_with_commands(&self) -> Menu {
        self.open_with_menu(self.project.path.as_deref(), Command::OpenWith)
    }

    pub(super) fn can_open_with(&self, _: With) -> bool {
        self.project.path.as_deref().is_some_and(images::is_sprite_or_palette)
    }

    /// Opens a file as it was last saved.
    pub(super) fn open_with(&mut self, file: &Path, with: With) {
        let started = std::path::absolute(file).and_then(|file| {
            // Otherwise it is up to the program to say so, which not all do.
            file.metadata()?;
            let command = match with {
                With::Default => Some(default_command(&file)),
                With::Known(place) => self.other_apps.known(&file).get(place).map(|app| command_with(app, &file)),
                With::Other => chosen_command(&file),
            };
            command.map_or(Ok(()), self.other_apps.start)
        });
        if let Err(e) = started {
            self.fail(key!("could_not.open"), file, &e.to_string());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::Context;

    thread_local! {
        /// The programs with their arguments that would have been started.
        static STARTED: RefCell<Vec<Vec<OsString>>> = const { RefCell::new(Vec::new()) };
    }

    fn parts(command: &process::Command) -> Vec<OsString> {
        std::iter::once(command.get_program()).chain(command.get_args()).map(OsString::from).collect()
    }

    /// Starts nothing.
    fn app() -> App {
        let mut app = App::new(&Context::default());
        app.other_apps = OtherApps {
            list: |_| ["/Applications/Paint.app", "/Applications/View.app", "/Old/View.app"].map(PathBuf::from).into(),
            start: |command| {
                STARTED.with_borrow_mut(|all| all.push(parts(&command)));
                Ok(())
            },
            ..OtherApps::default()
        };
        app
    }

    fn labels<A: Clone>(menu: &Menu<A>, enabled: bool) -> Vec<String> {
        menu.entries().iter().filter(|entry| entry.enabled == enabled).map(|entry| entry.label.clone()).collect()
    }

    #[test]
    fn names_of_files_are_never_more_than_that() {
        // Whatever is in a name, it stays one argument.
        let odd = Path::new("/art/-a \"b\" $(rm) ; c&d,e.png");
        let with = command_with(Path::new("/Applications/My Paint.app"), odd);
        #[cfg(target_os = "macos")]
        {
            assert_eq!(parts(&default_command(odd)), ["open", odd.to_str().unwrap()]);
            assert_eq!(parts(&with), ["open", "-a", "/Applications/My Paint.app", odd.to_str().unwrap()]);
        }
        #[cfg(target_os = "windows")]
        {
            // Those that are quoted by hand are not in the list of arguments.
            assert_eq!(default_command(odd).get_program(), "explorer");
            assert_eq!(chosen_command(odd).unwrap().get_program(), "rundll32");
        }
        #[cfg(not(any(target_os = "macos", target_os = "windows")))]
        assert_eq!(parts(&default_command(odd)), ["xdg-open", odd.to_str().unwrap()]);
        #[cfg(not(target_os = "macos"))]
        assert_eq!(parts(&with), ["/Applications/My Paint.app", odd.to_str().unwrap()]);
    }

    #[test]
    fn the_menu_has_the_programs_for_the_file() {
        let mut app = app();
        assert_eq!(labels(&app.open_with_commands(), false), ["Default App", "Other App…"]);
        assert!(labels(&app.open_with_commands(), true).is_empty() && !app.can_run(Command::OpenWith(With::Default)));
        // Nor for what may be a program itself.
        assert!(labels(&app.open_with_menu(Some(Path::new("/a/hero.exe")), Command::OpenWith), true).is_empty());

        let folder = std::env::temp_dir().join(format!("sprite-open-with-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let file = folder.join("two words.aseprite");
        std::fs::write(&file, sprite_core::encode_aseprite(&sprite_core::Sprite::new(4, 4))).unwrap();
        app.open(file.clone());
        let expected = ["Default App", "Paint", "View — Applications", "View — Old", "Other App…"];
        assert_eq!(labels(&app.open_with_commands(), true), expected);

        app.run(Command::OpenWith(With::Default), &Context::default());
        app.run(Command::OpenWith(With::Known(2)), &Context::default());
        // There is none at that place.
        app.open_with(&file, With::Known(3));
        let started = STARTED.take();
        assert_eq!(started, [parts(&default_command(&file)), parts(&command_with(Path::new("/Old/View.app"), &file))]);

        // A file that is gone is not given to anything.
        std::fs::remove_dir_all(&folder).unwrap();
        app.open_with(&file, With::Default);
        assert!(STARTED.take().is_empty() && app.dialog.is_some());
    }

    #[test]
    fn nothing_starts_before_it_is_asked_for() {
        let app = App::new(&Context::default());
        assert!((app.other_apps.start)(process::Command::new("sprite-test-nothing")).is_err());
    }
}
