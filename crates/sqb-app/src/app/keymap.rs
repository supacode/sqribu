//! Which keys run which command: the usual ones, and what the user has changed
//! about them.

use std::{collections::BTreeMap, path::Path};

use eframe::egui::{Key, KeyboardShortcut, Modifiers};
use sqb_core::{TilesetMode, brand::APP_NAME};

use super::{
    App, Command,
    commands::{BRUSHES, NUDGES, bindings},
    run_command::Listed,
};
use crate::disk;
use crate::platform::is_mac;

/// What the user has changed: the shortcuts of commands, by the names that these
/// have in the code. Names that are not known, such as those of other versions,
/// stay.
pub(super) type Changes = BTreeMap<String, Vec<String>>;

pub(super) struct Keymap {
    /// Every command that has shortcuts, in the order of the list.
    bindings: Vec<(Command, Vec<KeyboardShortcut>)>,
    changes: Changes,
    /// The names of the scripts, by their places.
    scripts: Vec<String>,
    /// The names of commands of extensions, in the same way.
    added: Vec<String>,
    /// The shortcuts of extensions. They count until the user changes something.
    extra: Vec<ExtraKey>,
}

/// A shortcut that an extension gives to a command, or takes away from it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct ExtraKey {
    pub(super) command: Command,
    pub(super) keys: KeyboardShortcut,
    pub(super) removed: bool,
}

impl Default for Keymap {
    fn default() -> Self {
        let mut keymap = Self { bindings: Vec::new(), changes: Changes::new(), scripts: Vec::new(), added: Vec::new(), extra: Vec::new() };
        keymap.resolve(&[]);
        keymap
    }
}

/// Commands that menus have only sometimes, or only context menus, in the groups
/// of the list. Without being here they could lose their shortcuts.
const MORE: &[(&str, &[Command])] = &[
    (key!("menus.file"), &[Command::ClearRecent, Command::RecoverWork, Command::Settings, Command::Quit]),
    (key!("menus.edit"), &[Command::SelectArtwork, Command::SelectionAsGrid]),
    (key!("menus.sprite"), &[Command::ConvertToRgb, Command::ConvertToGray, Command::ConvertToIndexed]),
    (
        key!("menus.tools"),
        &[
            Command::FlipTileX,
            Command::FlipTileY,
            Command::SwapTileAxes,
            Command::ToggleShelf,
            Command::PutOnShelf,
            Command::FitShelf,
            Command::CutTiles,
            Command::CopyTiles,
            Command::PasteTiles,
            Command::DeleteTiles,
            Command::TileProperties,
            Command::SelectTiles { used: true },
            Command::SelectTiles { used: false },
            Command::TilesetMode(TilesetMode::Edit),
            Command::TilesetMode(TilesetMode::EditAndAdd),
            Command::TilesetMode(TilesetMode::Automatic),
            Command::TilesetMode(TilesetMode::Add),
            Command::TilesetProperties,
            Command::DuplicateTileset,
            Command::DeleteTileset,
            Command::SelectSlices,
            Command::DeselectSlices,
            Command::RenameSlice,
            Command::DuplicateSlice,
            Command::SliceProperties,
            Command::DeleteSlice,
            Command::ToggleNineSlice,
            Command::TogglePivot,
            Command::ChangeSliceFromHere,
            Command::ExportSlice,
        ],
    ),
    (
        key!("menus.layers"),
        &[
            Command::NewReference,
            Command::FitReference,
            Command::MakeBackground,
            Command::MakeTilemap,
            Command::MakePlain,
            Command::ToggleLayerContinuous,
            Command::ToggleGroupCollapsed,
        ],
    ),
    (
        key!("menus.animation"),
        &[
            Command::ClearCels,
            Command::CelProperties,
            Command::LinkCels,
            Command::UnlinkCels,
            Command::ResetCelOrder,
            Command::UseDurationForAll,
            Command::TogglePlayInnerTags,
        ],
    ),
    (key!("menus.palette"), &[Command::ToggleKeepArtwork, Command::RemapArtwork, Command::SeparatePalette, Command::JoinPalette]),
    (key!("menus.view"), &[Command::ToggleFullScreen, Command::ToggleLightMode]),
    (key!("menus.help"), &[Command::About]),
];

/// Whether a command is about one certain thing in the sprite or a list, which
/// may be another one tomorrow.
fn is_about_one_thing(command: Command) -> bool {
    #[cfg(not(target_arch = "wasm32"))]
    if matches!(command, Command::OpenWith(super::open_with::With::Known(_))) {
        return true;
    }
    matches!(
        command,
        Command::OpenRecent(_)
            | Command::OpenRecentFolder(_)
            | Command::GoToStep(_)
            | Command::UseLayout(_)
            | Command::UseLook(_)
            | Command::SelectLayer(_)
            | Command::GoToFrame(_)
            | Command::EditTag(_)
            | Command::DeleteTag(_)
            | Command::EditPaletteColor(_)
            | Command::NameColor(Some(_))
            | Command::DeletePaletteColor(_)
            | Command::UsePaletteColor { .. }
            | Command::UseColor { .. }
            | Command::CopyHex(_)
            | Command::AddToPalette(_)
            | Command::PasteColors { after: Some(_) }
    )
}

fn usual(command: Command) -> &'static [KeyboardShortcut] {
    bindings().find(|(bound, _)| *bound == command).map_or(&[], |(_, keys)| *keys)
}

/// The keys that are pressed for a shortcut. Two that look different in the code
/// may be the same ones, as other systems have Ctrl for Cmd.
fn pressed_for(shortcut: &KeyboardShortcut) -> KeyboardShortcut {
    let Modifiers { alt, ctrl, shift, mac_cmd, command } = shortcut.modifiers;
    let mac = is_mac();
    let modifiers = Modifiers {
        alt,
        ctrl: mac && ctrl,
        shift,
        mac_cmd: false,
        command: command || mac_cmd || (!mac && ctrl),
    };
    KeyboardShortcut::new(modifiers, shortcut.logical_key)
}

/// The shortcut for keys that were pressed.
pub(super) fn shortcut_from(key: Key, modifiers: Modifiers) -> KeyboardShortcut {
    pressed_for(&KeyboardShortcut::new(modifiers, key))
}

/// Why keys can't be a shortcut.
pub(super) fn refusal(shortcut: &KeyboardShortcut) -> Option<&'static str> {
    let KeyboardShortcut { modifiers, logical_key: key } = pressed_for(shortcut);
    let plain = !(modifiers.command || modifiers.ctrl || modifiers.alt);
    if matches!(
        key,
        Key::ShiftLeft | Key::ShiftRight | Key::ControlLeft | Key::ControlRight | Key::AltLeft | Key::AltRight | Key::SuperLeft | Key::SuperRight
    ) {
        return Some(t!("keymap.needs_another_key"));
    }
    if key == Key::Escape {
        return Some(t!("keymap.escape_is_taken"));
    }
    if key == Key::Space && plain {
        return Some(t!("keymap.space_is_taken"));
    }
    if key == Key::Tab && plain {
        return Some(t!("keymap.tab_is_taken"));
    }
    let system = is_mac()
        && match (modifiers.ctrl, modifiers.alt, modifiers.shift) {
            (false, false, false) => matches!(key, Key::H | Key::M),
            (false, true, false) => key == Key::H,
            (true, false, false) => key == Key::F,
            _ => false,
        };
    (modifiers.command && system).then_some(t!("keymap.used_by_system"))
}

pub(super) fn encode(shortcut: &KeyboardShortcut) -> String {
    let modifiers = shortcut.modifiers;
    let mut text = String::new();
    for (on, name) in [
        (modifiers.command || modifiers.mac_cmd, "Cmd+"),
        (modifiers.ctrl, "Ctrl+"),
        (modifiers.alt, "Alt+"),
        (modifiers.shift, "Shift+"),
    ] {
        if on {
            text += name;
        }
    }
    text + shortcut.logical_key.name()
}

fn decode(text: &str) -> Option<KeyboardShortcut> {
    let mut modifiers = Modifiers::NONE;
    let mut parts = text.split('+').map(str::trim).rev();
    let name = parts.next()?;
    let key = Key::from_name(name).or_else(|| Key::ALL.iter().copied().find(|key| key.name().eq_ignore_ascii_case(name)))?;
    for part in parts {
        match part.to_ascii_lowercase().as_str() {
            "cmd" | "command" => modifiers.command = true,
            "ctrl" | "control" => modifiers.ctrl = true,
            "alt" | "option" => modifiers.alt = true,
            "shift" => modifiers.shift = true,
            _ => return None,
        }
    }
    let shortcut = KeyboardShortcut::new(modifiers, key);
    refusal(&shortcut).is_none().then_some(shortcut)
}

impl Keymap {
    /// The name of a command in files. Scripts have other places in the next run.
    fn id(&self, command: Command) -> String {
        match command {
            Command::RunScript(place) => format!("Script {}", self.scripts.get(place).map_or("", String::as_str)),
            Command::RunExtension(place) => format!("Extension {}", self.added.get(place).map_or("", String::as_str)),
            command => format!("{command:?}"),
        }
    }

    /// The shortcuts that a command has as long as the user changes nothing. What
    /// extensions give to one command is taken away from the others.
    fn basic(&self, command: Command) -> Vec<KeyboardShortcut> {
        let mut keys = usual(command).to_vec();
        for extra in &self.extra {
            let is_own = extra.command == command;
            if is_own || !extra.removed {
                keys.retain(|key| pressed_for(key) != pressed_for(&extra.keys));
            }
            if is_own && !extra.removed {
                keys.push(extra.keys);
            }
        }
        keys
    }

    /// Works out all shortcuts. Changes count for commands that are `known` or
    /// have a usual shortcut.
    fn resolve(&mut self, known: &[Command]) {
        let changed = |command| {
            let keys = self.changes.get(&self.id(command))?;
            Some(keys.iter().filter_map(|text| decode(text)).collect::<Vec<_>>())
        };
        let mut all: Vec<_> =
            bindings().map(|(command, _)| (*command, changed(*command).unwrap_or_else(|| self.basic(*command)))).collect();
        for command in known {
            if all.iter().all(|(other, _)| other != command) {
                all.push((*command, changed(*command).unwrap_or_else(|| self.basic(*command))));
            }
        }
        all.retain(|(_, keys)| !keys.is_empty());
        self.bindings = all;
    }

    /// The command for a key press.
    pub(super) fn find(&self, pressed: Key, modifiers: Modifiers) -> Option<(Command, KeyboardShortcut)> {
        let find = |matches: &dyn Fn(Modifiers) -> bool| {
            let all = self.bindings.iter().flat_map(|(command, keys)| keys.iter().map(|key| (*command, *key)));
            let mut all = all.filter(|(_, shortcut)| shortcut.logical_key == pressed);
            all.find(|(_, shortcut)| matches(shortcut.modifiers))
        };
        find(&|pattern| modifiers.matches_exact(pattern)).or_else(|| {
            // Some keyboards need Shift for characters such as plus. Without Cmd
            // this would take Shift+B for B.
            find(&|pattern| pattern.command && modifiers.matches_logically(pattern))
        })
    }

    pub(super) fn bindings(&self) -> impl Iterator<Item = (Command, &[KeyboardShortcut])> {
        self.bindings.iter().map(|(command, keys)| (*command, &keys[..]))
    }

    pub(super) fn keys(&self, command: Command) -> &[KeyboardShortcut] {
        self.bindings().find(|(other, _)| *other == command).map_or(&[], |(_, keys)| keys)
    }

    /// The other commands with the same shortcut.
    pub(super) fn others(&self, command: Command, shortcut: &KeyboardShortcut) -> Vec<Command> {
        let wanted = pressed_for(shortcut);
        let same = self.bindings().filter(|(other, keys)| *other != command && keys.iter().any(|key| pressed_for(key) == wanted));
        same.map(|(other, _)| other).collect()
    }

    pub(super) fn is_changed(&self, command: Command) -> bool {
        self.changes.contains_key(&self.id(command))
    }

    pub(super) fn has_changes(&self) -> bool {
        !self.changes.is_empty()
    }

    /// Gives a command other shortcuts, without looking at those of others.
    fn set(&mut self, command: Command, keys: &[KeyboardShortcut]) {
        let pressed = |keys: &[KeyboardShortcut]| keys.iter().map(pressed_for).collect::<Vec<_>>();
        if pressed(keys) == pressed(&self.basic(command)) {
            self.changes.remove(&self.id(command));
        } else {
            self.changes.insert(self.id(command), keys.iter().map(encode).collect());
        }
    }

    /// All shortcuts as a file, also what has none any more.
    fn file(&self) -> String {
        let mut text = t!("keymap.file_header", app_name = APP_NAME);
        for (command, keys) in self.bindings() {
            let keys: Vec<_> = keys.iter().map(encode).collect();
            text += &format!("{} = {}\n", self.id(command), keys.join(", "));
        }
        let bound: Vec<String> = self.bindings().map(|(command, _)| self.id(command)).collect();
        for (command, keys) in self.changes.iter().filter(|(command, _)| !bound.contains(command)) {
            text += &format!("{command} = {}\n", keys.join(", "));
        }
        text
    }
}

/// Reads a file with shortcuts. Returns the changes and what made no sense, or
/// `None` if nothing did.
fn read(text: &str, known: &[Command], now: &Keymap) -> Option<(Keymap, Vec<String>)> {
    let mut keymap = Keymap { scripts: now.scripts.clone(), added: now.added.clone(), extra: now.extra.clone(), ..Keymap::default() };
    let mut problems = Vec::new();
    let mut any = false;
    let lines = text.trim_start_matches('\u{feff}').lines().map(str::trim);
    for line in lines.filter(|line| !line.is_empty() && !line.starts_with('#')) {
        // The names of scripts can have a `=` too.
        let command = known.iter().find_map(|command| {
            Some((command, line.strip_prefix(&keymap.id(*command))?.trim_start().strip_prefix('=')?))
        });
        let Some((command, keys)) = command else {
            problems.push(line.to_owned());
            continue;
        };
        any = true;
        let mut good: Vec<KeyboardShortcut> = Vec::new();
        for text in keys.split(',').filter(|text| !text.trim().is_empty()) {
            match decode(text) {
                Some(key) if !good.contains(&key) => good.push(key),
                Some(_) => {}
                None => problems.push(format!("{}: {}", keymap.id(*command), text.trim())),
            }
        }
        // Keys that can't be read are no wish to have none.
        if !good.is_empty() || keys.trim().is_empty() {
            keymap.set(*command, &good);
        }
    }
    keymap.resolve(known);
    any.then_some((keymap, problems))
}

impl App {
    /// Every command that can have shortcuts, with where to find it.
    pub(super) fn known_commands(&self) -> Vec<Listed> {
        let mut all = self.all_commands();
        all.retain(|listed| !is_about_one_thing(listed.entry.action));
        let more = MORE.iter().flat_map(|(title, commands)| commands.iter().map(|command| (t!(*title), *command)));
        let summed_up = NUDGES.iter().chain(BRUSHES).map(|(command, _)| (t!("menus.tools"), *command));
        for (title, command) in more.chain(summed_up) {
            if all.iter().all(|listed| listed.entry.action != command) {
                all.push(Listed { entry: self.entry(command), path: title.to_owned() });
            }
        }
        // Some are in no menu, or in one that is only there at times.
        for command in self.extensions.scripted.commands() {
            let action = Command::RunExtension(command.place);
            if all.iter().all(|listed| listed.entry.action != action) {
                all.push(Listed { entry: self.entry(action), path: t!("menus.extensions").to_owned() });
            }
        }
        // Menus have other names for some, depending on what is there.
        for listed in &mut all {
            listed.entry.label = match listed.entry.action {
                Command::RunScript(place) => self.script_files.title(place),
                Command::RunExtension(_) => std::mem::take(&mut listed.entry.label),
                Command::UseBrush(place) => t!("keymap.use_saved_brush", place = place + 1),
                Command::Nudge { x, y } => {
                    let steps = x.abs().max(y.abs());
                    match (x.signum(), y.signum()) {
                        (-1, _) => t!("keymap.move_selection_left", steps = steps),
                        (1, _) => t!("keymap.move_selection_right", steps = steps),
                        (_, -1) => t!("keymap.move_selection_up", steps = steps),
                        _ => t!("keymap.move_selection_down", steps = steps),
                    }
                }
                command => command.label().trim_end_matches('…').to_owned(),
            };
        }
        all
    }

    fn resolve_shortcuts(&mut self) {
        let known: Vec<_> = self.known_commands().iter().map(|listed| listed.entry.action).collect();
        self.keymap.resolve(&known);
    }

    /// Says which scripts there are. Shortcuts wait for those that are gone.
    pub(super) fn name_scripts(&mut self, names: Vec<String>) {
        self.keymap.scripts = names;
        self.resolve_shortcuts();
    }

    /// Does the same for the commands that extensions have added.
    pub(super) fn name_extension_commands(&mut self, names: Vec<String>) {
        self.keymap.added = names;
        self.resolve_shortcuts();
    }

    /// Uses the shortcuts of extensions.
    pub(super) fn use_extra_keys(&mut self, extra: Vec<ExtraKey>) {
        if extra != self.keymap.extra {
            self.keymap.extra = extra;
            self.resolve_shortcuts();
        }
    }

    /// What is worth remembering of the shortcuts.
    pub(super) fn changed_shortcuts(&self) -> &Changes {
        &self.keymap.changes
    }

    pub(super) fn restore_shortcuts(&mut self, changes: Changes) {
        self.keymap.changes = changes;
        self.resolve_shortcuts();
    }

    pub(super) fn set_shortcuts(&mut self, command: Command, keys: &[KeyboardShortcut]) {
        self.keymap.set(command, keys);
        self.resolve_shortcuts();
    }

    /// Adds a shortcut to a command and takes it away from all others.
    pub(super) fn move_shortcut(&mut self, command: Command, shortcut: KeyboardShortcut) {
        for other in self.keymap.others(command, &shortcut) {
            let keys = self.keymap.keys(other).iter().copied();
            let left: Vec<_> = keys.filter(|key| pressed_for(key) != pressed_for(&shortcut)).collect();
            self.keymap.set(other, &left);
        }
        let mut keys = self.keymap.keys(command).to_vec();
        if keys.iter().all(|key| pressed_for(key) != pressed_for(&shortcut)) {
            keys.push(shortcut);
        }
        self.set_shortcuts(command, &keys);
    }

    /// Brings back the usual shortcuts of a command, or of all.
    pub(super) fn reset_shortcuts(&mut self, command: Option<Command>) {
        match command {
            Some(command) => {
                let id = self.keymap.id(command);
                self.keymap.changes.remove(&id);
            }
            None => self.keymap.changes.clear(),
        }
        self.resolve_shortcuts();
    }

    pub fn export_shortcuts(&self, path: &Path) -> Result<(), String> {
        disk::fs::write(path, self.keymap.file()).map_err(|e| e.to_string())
    }

    /// Uses the shortcuts from a file, and the usual ones for commands that are
    /// not in there. Returns the lines that made no sense. If there is no other
    /// one, everything stays as it was.
    pub fn import_shortcuts(&mut self, path: &Path) -> Result<Vec<String>, String> {
        let bytes = disk::fs::read(path).map_err(|e| e.to_string())?;
        let known: Vec<_> = self.known_commands().iter().map(|listed| listed.entry.action).collect();
        let read = read(&String::from_utf8_lossy(&bytes), &known, &self.keymap);
        let (keymap, problems) = read.ok_or(t!("keymap.no_shortcuts_in_file"))?;
        self.keymap = keymap;
        Ok(problems)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use super::super::Tool;
    use eframe::egui::Context;

    const K: KeyboardShortcut = KeyboardShortcut::new(Modifiers::COMMAND, Key::K);

    fn app() -> App {
        App::new(&Context::default())
    }

    fn command(app: &App, key: Key, modifiers: Modifiers) -> Option<Command> {
        app.keymap.find(key, modifiers).map(|(command, _)| command)
    }

    #[test]
    fn shortcuts_can_be_written_down() {
        let modifiers = [Modifiers::NONE, Modifiers::COMMAND | Modifiers::SHIFT, Modifiers::CTRL | Modifiers::ALT];
        for (key, modifiers) in Key::ALL.iter().flat_map(|key| modifiers.map(|modifiers| (*key, modifiers))) {
            let shortcut = KeyboardShortcut::new(modifiers, key);
            let text = encode(&shortcut);
            assert!(!text.contains([',', '=', '#']), "{text}");
            assert_eq!(decode(&text), refusal(&shortcut).is_none().then_some(shortcut), "{text}");
        }
        assert_eq!(decode(" command + shift + k "), Some(KeyboardShortcut::new(Modifiers::COMMAND | Modifiers::SHIFT, Key::K)));
        assert_eq!(["", "+", "Cmd+", "Hyper+K", "Cmd+Nokey", "Space"].map(decode), [None; 6]);
        // None of the usual ones are refused.
        assert!(bindings().flat_map(|(_, keys)| *keys).all(|key| refusal(key).is_none()));
    }

    #[test]
    fn every_command_with_a_shortcut_is_known_by_its_own_name() {
        let app = app();
        let known = app.known_commands();
        let mut names: Vec<_> = known.iter().map(|listed| app.keymap.id(listed.entry.action)).collect();
        for (command, _) in bindings() {
            assert!(names.contains(&app.keymap.id(*command)), "{command:?}");
        }
        assert!(names.iter().all(|name| !name.contains('=')));
        let count = names.len();
        names.sort();
        names.dedup();
        assert_eq!(names.len(), count);
    }

    #[test]
    fn changing_and_resetting() {
        let mut app = app();
        // One that had none, and it is not in any menu.
        app.set_shortcuts(Command::DeleteTiles, &[K]);
        assert_eq!(command(&app, Key::K, Modifiers::COMMAND), Some(Command::DeleteTiles));
        app.move_shortcut(Command::Undo, K);
        assert_eq!(command(&app, Key::K, Modifiers::COMMAND), Some(Command::Undo));
        assert_eq!(app.keymap.keys(Command::Undo).len(), 2);
        assert!(app.keymap.keys(Command::DeleteTiles).is_empty() && !app.keymap.is_changed(Command::DeleteTiles));

        // Menus and buttons show the first one that there is.
        let undo = app.entry(Command::Undo).shortcut.unwrap();
        assert_eq!(undo, usual(Command::Undo)[0]);
        app.set_shortcuts(Command::Undo, &[K]);
        assert_eq!(app.entry(Command::Undo).shortcut, Some(K));
        assert!(app.hint(&Context::default(), Command::Undo).ends_with('K'));
        // Filled shapes share one, unless they have their own.
        let filled = Command::Tool(Tool::FilledRectangle);
        assert_eq!(app.hint(&Context::default(), filled), "U");
        app.set_shortcuts(filled, &[KeyboardShortcut::new(Modifiers::NONE, Key::Num7)]);
        assert_eq!(app.hint(&Context::default(), filled), "7");
        app.tool = Tool::Rectangle;
        assert_eq!(app.tool_for_key(Tool::Rectangle), Tool::Rectangle);
        app.reset_shortcuts(Some(filled));
        assert_eq!(app.tool_for_key(Tool::Rectangle), Tool::FilledRectangle);

        // Taking the only one of another command.
        app.move_shortcut(Command::DeleteTiles, KeyboardShortcut::new(Modifiers::NONE, Key::B));
        assert_eq!(command(&app, Key::B, Modifiers::NONE), Some(Command::DeleteTiles));
        assert!(app.keymap.keys(Command::Tool(Tool::Pencil)).is_empty());
        app.reset_shortcuts(Some(Command::DeleteTiles));
        assert_eq!(command(&app, Key::B, Modifiers::NONE), None);
        app.set_shortcuts(Command::Undo, &[KeyboardShortcut::new(Modifiers::COMMAND, Key::Z)]);
        assert!(!app.keymap.is_changed(Command::Undo) && app.keymap.has_changes());
        app.reset_shortcuts(None);
        assert_eq!(command(&app, Key::B, Modifiers::NONE), Some(Command::Tool(Tool::Pencil)));
        for (command, keys) in bindings() {
            assert_eq!(app.keymap.keys(*command), *keys);
            assert!(app.keymap.others(*command, &keys[0]).is_empty());
        }
    }

    #[test]
    fn files_with_shortcuts() {
        let path = std::env::temp_dir().join(format!("sqb-shortcuts-{}.txt", std::process::id()));
        let mut first = app();
        first.set_shortcuts(Command::Undo, &[]);
        first.set_shortcuts(Command::Trim, &[K, KeyboardShortcut::new(Modifiers::ALT, Key::F12)]);
        first.restore_shortcuts({
            let mut changes = first.changed_shortcuts().clone();
            changes.insert("FromTheFuture(9)".into(), vec!["Alt+Q".into()]);
            changes
        });
        first.export_shortcuts(&path).unwrap();
        let mut second = app();
        second.set_shortcuts(Command::Redo, &[]);
        // Only the one that is not known.
        assert_eq!(second.import_shortcuts(&path).unwrap(), ["FromTheFuture(9) = Alt+Q"]);
        assert!(second.keymap.keys(Command::Undo).is_empty() && second.keymap.keys(Command::Trim).len() == 2);
        assert!(!second.keymap.is_changed(Command::Redo));

        // Written by hand, with mistakes.
        std::fs::write(&path, "\u{feff}# mine\r\n\r\nRedo=cmd+shift+y,Nokey\nWhat is this\nTrim = Bad\nUndo = \n").unwrap();
        assert_eq!(second.import_shortcuts(&path).unwrap(), ["Redo: Nokey", "What is this", "Trim: Bad"]);
        assert_eq!(command(&second, Key::Y, Modifiers::COMMAND | Modifiers::SHIFT), Some(Command::Redo));
        assert!(!second.keymap.is_changed(Command::Trim) && second.keymap.keys(Command::Undo).is_empty());

        // Nothing changes with a file that is something else.
        for bytes in [&b""[..], &[0xff, 0x00, 0x3d, 0x0a], b"{ \"Undo\": 1 }"] {
            std::fs::write(&path, bytes).unwrap();
            assert!(second.import_shortcuts(&path).is_err());
        }
        std::fs::remove_file(&path).unwrap();
        assert!(second.import_shortcuts(&path).is_err());
        assert!(second.keymap.keys(Command::Undo).is_empty());
        assert!(second.export_shortcuts(&path.join("no folder")).is_err());
    }

    #[test]
    fn shortcuts_of_extensions_count_until_they_are_changed() {
        let mut app = app();
        let undo = usual(Command::Undo)[0];
        let give = |command, keys| ExtraKey { command, keys, removed: false };
        let taken = ExtraKey { command: Command::Redo, keys: usual(Command::Redo)[0], removed: true };
        app.use_extra_keys(vec![give(Command::Trim, K), give(Command::Trim, undo), taken]);
        assert_eq!(app.keymap.keys(Command::Trim), [K, undo]);
        assert!(!app.keymap.keys(Command::Undo).contains(&undo) && !app.keymap.is_changed(Command::Trim));
        assert!(!app.keymap.keys(Command::Redo).contains(&taken.keys));

        // The user has the last word, also after another start.
        app.set_shortcuts(Command::Trim, &[]);
        app.set_shortcuts(Command::Undo, &[undo]);
        let changes = app.changed_shortcuts().clone();
        assert_eq!(changes.len(), 2);
        let mut next = self::app();
        next.restore_shortcuts(changes);
        next.use_extra_keys(app.keymap.extra.clone());
        assert!(next.keymap.keys(Command::Trim).is_empty() && next.keymap.keys(Command::Undo) == [undo]);
        next.reset_shortcuts(None);
        assert_eq!(next.keymap.keys(Command::Trim), [K, undo]);
        next.use_extra_keys(Vec::new());
        assert!(next.keymap.keys(Command::Trim).is_empty() && next.keymap.keys(Command::Undo) == usual(Command::Undo));
    }

    #[test]
    fn the_same_keys_for_two_commands() {
        let mut app = app();
        let undo = KeyboardShortcut::new(Modifiers::COMMAND, Key::Z);
        app.set_shortcuts(Command::Trim, &[undo]);
        assert_eq!(app.keymap.others(Command::Trim, &undo), [Command::Undo]);
        assert_eq!(app.keymap.others(Command::Undo, &undo), [Command::Trim]);
        // Always the same one runs.
        assert_eq!(command(&app, Key::Z, Modifiers::COMMAND), Some(Command::Undo));
    }
}
