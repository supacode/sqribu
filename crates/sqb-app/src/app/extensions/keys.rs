//! Shortcuts that extensions bring along, in files with XML.

use eframe::egui::{Key, KeyboardShortcut, Modifiers};
use roxmltree::{Document, Node};

use crate::app::{Command, Tool, commands::BRUSHES, keymap::{ExtraKey, refusal}, scripts::command_named, symmetry::Axis};
use sqb_core::{TilesetMode, Transform};

/// The tool with a name that such files have for it.
fn tool(name: &str) -> Option<Tool> {
    Some(match name {
        "rectangular_marquee" => Tool::Marquee,
        "elliptical_marquee" => Tool::EllipseMarquee,
        "lasso" => Tool::Lasso,
        "polygonal_lasso" => Tool::PolygonLasso,
        "magic_wand" => Tool::Wand,
        "pencil" => Tool::Pencil,
        "spray" => Tool::Spray,
        "eraser" => Tool::Eraser,
        "eyedropper" => Tool::Eyedropper,
        "zoom" => Tool::Zoom,
        "hand" => Tool::Hand,
        "move" => Tool::Move,
        "slice" => Tool::Slice,
        "paint_bucket" => Tool::Fill,
        "gradient" => Tool::Gradient,
        "line" => Tool::Line,
        "curve" => Tool::Curve,
        "rectangle" => Tool::Rectangle,
        "filled_rectangle" => Tool::FilledRectangle,
        "isometric_box" => Tool::IsometricBox,
        "ellipse" => Tool::Ellipse,
        "filled_ellipse" => Tool::FilledEllipse,
        "contour" => Tool::Contour,
        "polygon" => Tool::Polygon,
        "blur" => Tool::Blur,
        "jumble" => Tool::Jumble,
        "text" => Tool::Text,
        _ => return None,
    })
}

/// What a command does when it is told more.
fn told(name: &str, params: &[(&str, &str)]) -> Option<Command> {
    let get = |name: &str| params.iter().find(|(other, _)| *other == name).map(|(_, value)| *value);
    let is_on = |name| get(name).is_some_and(|value| matches!(value, "true" | "1" | "yes"));
    let clockwise = |angle: Option<&str>| match angle {
        Some("90") => Some(Transform::Clockwise),
        Some("-90" | "270") => Some(Transform::Counterclockwise),
        Some("180") => Some(Transform::HalfTurn),
        _ => None,
    };
    let turned = |transform| if get("target") == Some("mask") { Command::Transform(transform) } else { Command::TransformSprite(transform) };
    match name {
        "Cancel" => Some(Command::Deselect),
        "AutocropSprite" if params.is_empty() => Some(Command::Trim),
        "Flip" => Some(turned(if get("orientation") == Some("vertical") { Transform::FlipY } else { Transform::FlipX })),
        "Rotate" => clockwise(get("angle")).map(turned),
        "NewFrame" => match get("content")? {
            "empty" => Some(Command::NewEmptyFrame),
            "celcopies" => Some(Command::DuplicateCels { linked: false }),
            "cellinked" => Some(Command::DuplicateCels { linked: true }),
            _ => None,
        },
        "NewLayer" if is_on("group") => Some(Command::Group),
        "NewLayer" if is_on("tilemap") => Some(Command::NewTilemap),
        "NewLayer" if is_on("reference") => Some(Command::NewReference),
        "NewLayer" if is_on("viaCut") || is_on("viaCopy") => Some(Command::LayerFromSelection { cut: is_on("viaCut") }),
        "NewLayer" if is_on("fromClipboard") => Some(Command::PasteAsLayer),
        "NewFile" if is_on("fromClipboard") => Some(Command::PasteAsSprite),
        "ChangePixelFormat" => match get("format")? {
            "rgb" => Some(Command::ConvertToRgb),
            "gray" | "grayscale" => Some(Command::ConvertToGray),
            "indexed" => Some(Command::ConvertToIndexed),
            _ => None,
        },
        "ChangeBrush" => match get("change")? {
            "increment-size" => Some(Command::LargerBrush),
            "decrement-size" => Some(Command::SmallerBrush),
            "flip-x" => Some(Command::TransformBrush(Transform::FlipX)),
            "flip-y" => Some(Command::TransformBrush(Transform::FlipY)),
            "rotate-90cw" => Some(Command::TransformBrush(Transform::Clockwise)),
            "custom" => {
                let place = get("slot")?.parse::<usize>().ok()?.checked_sub(1)?;
                BRUSHES.get(place).map(|(command, _)| *command)
            }
            _ => None,
        },
        "TilesetMode" => match get("mode")? {
            "manual" => Some(Command::TilesetMode(TilesetMode::Edit)),
            "auto" => Some(Command::TilesetMode(TilesetMode::Automatic)),
            "stack" => Some(Command::TilesetMode(TilesetMode::Add)),
            _ => None,
        },
        "Timeline" if is_on("switch") => Some(Command::ToggleTimeline),
        "Zoom" => match get("action")? {
            "in" => Some(Command::ZoomIn),
            "out" => Some(Command::ZoomOut),
            _ => None,
        },
        "SymmetryMode" => {
            let axis = match get("orientation")? {
                "vertical" => Axis::LeftRight,
                "horizontal" => Axis::TopBottom,
                _ => return None,
            };
            Some(Command::ToggleMirror(axis))
        }
        _ => None,
    }
}

/// The keys in words like "Ctrl+Shift+N".
fn keys(text: &str) -> Option<KeyboardShortcut> {
    // The last one can be a plus itself.
    let (before, last) = match text.strip_suffix("++") {
        Some(before) => (before, "+"),
        None if text == "+" => ("", text),
        None => text.rsplit_once('+').unwrap_or(("", text)),
    };
    let mut modifiers = Modifiers::NONE;
    for part in before.split('+').filter(|part| !part.is_empty()) {
        match part.trim().to_ascii_lowercase().as_str() {
            "shift" => modifiers.shift = true,
            "alt" => modifiers.alt = true,
            // Only macOS has both.
            "ctrl" if cfg!(target_os = "macos") => modifiers.ctrl = true,
            "ctrl" => modifiers.command = true,
            "cmd" if cfg!(target_os = "macos") => modifiers.command = true,
            _ => return None,
        }
    }
    let last = last.trim();
    let key = match last.to_ascii_lowercase().as_str() {
        "esc" | "escape" => Key::Escape,
        "backspace" => Key::Backspace,
        "tab" => Key::Tab,
        "enter" => Key::Enter,
        "space" => Key::Space,
        "ins" | "insert" => Key::Insert,
        "del" | "delete" => Key::Delete,
        "home" => Key::Home,
        "end" => Key::End,
        "page up" | "pgup" => Key::PageUp,
        "page down" | "pgdn" => Key::PageDown,
        "left" => Key::ArrowLeft,
        "right" => Key::ArrowRight,
        "up" => Key::ArrowUp,
        "down" => Key::ArrowDown,
        lower if lower.chars().count() == 1 || (lower.starts_with('f') && lower.len() <= 3) => Key::from_name(&lower.to_ascii_uppercase())?,
        _ => return None,
    };
    let shortcut = KeyboardShortcut::new(modifiers, key);
    refusal(&shortcut).is_none().then_some(shortcut)
}

/// A shortcut for a command that is not one of the app. An extension may add it.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct OwnKey {
    pub(super) name: String,
    pub(super) keys: KeyboardShortcut,
    pub(super) removed: bool,
}

/// All shortcuts in a file that mean something here, and those for commands that may
/// come from an extension. The others are left out.
pub(super) fn read_keys(text: &str) -> Result<(Vec<ExtraKey>, Vec<OwnKey>), String> {
    let document = Document::parse(text).map_err(|e| e.to_string())?;
    let is = |node: &Node, name| node.tag_name().name() == name;
    let keyboard = document.descendants().find(|node| is(node, "keyboard")).ok_or(t!("extensions.keys.empty"))?;
    let system = if cfg!(target_os = "macos") { "mac" } else if cfg!(windows) { "win" } else { "linux" };
    let (mut found, mut own) = (Vec::new(), Vec::new());
    for list in keyboard.children() {
        for key in list.children().filter(|node| is(node, "key")) {
            // Those for certain moments would be there all the time.
            if key.attribute("context").is_some_and(|context| !matches!(context, "" | "Any" | "Normal")) {
                continue;
            }
            let params: Vec<_> = key.children().filter(|node| is(node, "param")).filter_map(|param| Some((param.attribute("name")?, param.attribute("value")?))).collect();
            let command = match (list.tag_name().name(), key.attribute("command"), key.attribute("tool")) {
                ("commands", Some(name), _) => told(name, &params).or_else(|| command_named(name).filter(|_| params.is_empty())),
                ("tools", _, Some(name)) => tool(name).map(Command::Tool),
                _ => None,
            };
            let keys = key.attribute(system).or_else(|| key.attribute("shortcut")).and_then(keys);
            let Some(keys) = keys else {
                continue;
            };
            let removed = key.attribute("removed").is_some_and(|value| matches!(value, "true" | "1" | "yes"));
            match (command, key.attribute("command")) {
                (Some(command), _) => found.push(ExtraKey { command, keys, removed }),
                (None, Some(name)) if command_named(name).is_none() => own.push(OwnKey { name: name.to_owned(), keys, removed }),
                _ => {}
            }
        }
    }
    Ok((found, own))
}

#[cfg(test)]
mod tests {
    use super::*;

    const fn with(modifiers: Modifiers, key: Key) -> KeyboardShortcut {
        KeyboardShortcut::new(modifiers, key)
    }

    #[test]
    fn keys_in_words() {
        let ctrl = if cfg!(target_os = "macos") { Modifiers::CTRL } else { Modifiers::COMMAND };
        for (text, key) in [
            ("b", with(Modifiers::NONE, Key::B)),
            ("Shift+Ctrl+N", with(Modifiers::SHIFT | ctrl, Key::N)),
            ("+", with(Modifiers::NONE, Key::Plus)),
            ("Alt++", with(Modifiers::ALT, Key::Plus)),
            ("alt+page up", with(Modifiers::ALT, Key::PageUp)),
            ("F12", with(Modifiers::NONE, Key::F12)),
            ("[", with(Modifiers::NONE, Key::OpenBracket)),
        ] {
            assert_eq!(keys(text), Some(key), "{text}");
        }
        for text in ["", "Space+A", "Foo+A", "F99", "Escape", "Left Mouse Button", "Shift", "Shift+"] {
            assert_eq!(keys(text), None, "{text}");
        }
    }

    #[test]
    fn files_with_shortcuts() {
        let text = r#"<?xml version="1.0"?><gui><keyboard version="1">
            <commands>
              <key command="Nothing" shortcut="K" /><key command="InvertMask" shortcut="Alt+I" mac="Alt+J" linux="Alt+J" win="Alt+J" />
              <key command="NewLayer" shortcut="Alt+L"><param name="group" value="true" /></key>
              <key command="NewLayer" shortcut="Alt+M"><param name="unknown" value="true" /></key>
              <key command="Undo" shortcut="Alt+U" removed="true" />
              <key command="Copy" context="Timeline" shortcut="Alt+C" />
            </commands>
            <tools><key tool="spray" shortcut="A" /><key tool="other" shortcut="A" /></tools>
            <quicktools><key tool="pencil" shortcut="Q" /></quicktools>
        </keyboard></gui>"#;
        let expected = [
            (Command::InvertSelection, with(Modifiers::ALT, Key::J), false),
            (Command::Group, with(Modifiers::ALT, Key::L), false),
            (Command::Undo, with(Modifiers::ALT, Key::U), true),
            (Command::Tool(Tool::Spray), with(Modifiers::NONE, Key::A), false),
        ];
        let (found, own) = read_keys(text).unwrap();
        assert_eq!(own, [OwnKey { name: "Nothing".into(), keys: with(Modifiers::NONE, Key::K), removed: false }]);
        let found: Vec<_> = found.into_iter().map(|key| (key.command, key.keys, key.removed)).collect();
        assert_eq!(found, expected);
        assert!(read_keys("<gui/>").is_err() && read_keys("no").is_err() && read_keys("").is_err());
        // No file can name others, or grow out of all proportion.
        assert!(read_keys("<!DOCTYPE a [<!ENTITY b 'c'>]><keyboard>&b;</keyboard>").is_err());
    }
}
