//! Keys for canvases that want them. A canvas gets them while it has the focus, and
//! what its function does not keep for itself goes on to the app.

use eframe::egui::{Context, Event as Input, Key as Named, Modifiers};
use mlua::UserData;

use super::{Fact, canvas::held_keys, show::Told};
use crate::app::{App, Dialog};

/// A key that was pressed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::app) struct Key {
    key: Named,
    modifiers: Modifiers,
}

impl UserData for Key {}

/// What scripts call a key, which is about where it is on the keyboard.
fn code(key: Named) -> String {
    let name = key.name();
    match key {
        Named::ArrowLeft | Named::ArrowRight | Named::ArrowUp | Named::ArrowDown => format!("Arrow{name}"),
        Named::OpenBracket => "BracketLeft".to_owned(),
        Named::CloseBracket => "BracketRight".to_owned(),
        Named::Backtick => "Backquote".to_owned(),
        Named::Equals | Named::Plus => "Equal".to_owned(),
        Named::Pipe => "Backslash".to_owned(),
        Named::Questionmark => "Slash".to_owned(),
        Named::Colon => "Semicolon".to_owned(),
        Named::SuperLeft => "MetaLeft".to_owned(),
        Named::SuperRight => "MetaRight".to_owned(),
        Named::Menu => "ContextMenu".to_owned(),
        _ if name.len() == 1 && name.chars().all(|letter| letter.is_ascii_digit()) => format!("Digit{name}"),
        _ if name.len() == 1 => format!("Key{name}"),
        _ => name.to_owned(),
    }
}

/// What a key would type, if there is nothing that says what it did.
fn letter(key: Named, modifiers: Modifiers) -> String {
    match key {
        Named::Enter => "\r".to_owned(),
        Named::Escape => "\u{1b}".to_owned(),
        Named::Backspace => "\u{8}".to_owned(),
        Named::Tab => "\t".to_owned(),
        Named::Space => " ".to_owned(),
        Named::Minus => "-".to_owned(),
        _ => {
            let symbol = key.symbol_or_name();
            let is_one = symbol.is_ascii() && symbol.len() == 1;
            match (is_one, modifiers.shift) {
                (false, _) => String::new(),
                (true, false) => symbol.to_lowercase(),
                (true, true) => symbol.to_owned(),
            }
        }
    }
}

impl App {
    /// Takes the keys that a canvas of a script wants, before anything else sees them.
    pub(in crate::app) fn take_script_keys(&mut self, ctx: &Context) {
        let focused = ctx.memory(|memory| memory.focused());
        let Some((id, index)) = self.scripts.key_canvas.filter(|(id, _)| Some(*id) == focused) else {
            return;
        };
        let find = |open: &&super::Open| open.window.borrow().widget_id(index) == id;
        let Some(open) = self.scripts.windows.iter().find(find).cloned() else {
            return;
        };
        let handles = open.window.borrow().widgets[index].handles.clone();
        let (goes_down, goes_up) = (handles.contains(&"onkeydown"), handles.contains(&"onkeyup"));
        let mut told = Told::default();
        ctx.input_mut(|i| {
            let has_space = i.key_down(Named::Space);
            let mut events = std::mem::take(&mut i.events).into_iter().peekable();
            while let Some(event) = events.next() {
                let Input::Key { key, physical_key, pressed, repeat, modifiers } = event else {
                    i.events.push(event);
                    continue;
                };
                if !(if pressed { goes_down } else { goes_up }) {
                    i.events.push(event);
                    continue;
                }
                let typed = match events.next_if(|next| pressed && matches!(next, Input::Text(_))) {
                    Some(Input::Text(text)) => text,
                    _ => letter(key, modifiers),
                };
                let repeats = Fact::Whole(repeat.into());
                let mut facts = held_keys(modifiers, has_space);
                facts.extend([
                    ("repeat", repeats.clone()),
                    ("repeatCount", repeats),
                    ("key", Fact::Text(typed)),
                    ("code", Fact::Text(code(physical_key.unwrap_or(key)))),
                ]);
                told.event(index, if pressed { "onkeydown" } else { "onkeyup" }, facts);
                if pressed && let Some(told) = told.events.last_mut() {
                    told.2 = Some(Key { key, modifiers });
                }
            }
        });
        self.tell_scripts(&open, told);
    }

    /// Goes on with a key that a script did not keep for itself.
    pub(in crate::app) fn pass_script_key(&mut self, key: &Key) {
        let plain = key.modifiers.is_none();
        if let Some(window) = self.scripts.modal() {
            match key.key {
                Named::Escape if plain => self.close_script_window(&window),
                Named::Enter if plain => window.borrow_mut().entered = true,
                _ => {}
            }
        } else if matches!(self.dialog, None | Some(Dialog::Script))
            && let Some((command, _)) = self.keymap.find(key.key, key.modifiers)
        {
            let command = self.in_context(command);
            if self.can_run(command) {
                self.command = Some(command);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_have_the_names_of_scripts() {
        for (key, name) in [
            (Named::A, "KeyA"),
            (Named::Num7, "Digit7"),
            (Named::F5, "F5"),
            (Named::ArrowUp, "ArrowUp"),
            (Named::Escape, "Escape"),
            (Named::Space, "Space"),
            (Named::OpenBracket, "BracketLeft"),
            (Named::Minus, "Minus"),
            (Named::PageDown, "PageDown"),
        ] {
            assert_eq!(code(key), name);
        }
        assert_eq!((letter(Named::A, Modifiers::NONE), letter(Named::A, Modifiers::SHIFT)), ("a".to_owned(), "A".to_owned()));
        assert_eq!((letter(Named::F1, Modifiers::NONE), letter(Named::Enter, Modifiers::NONE)), (String::new(), "\r".to_owned()));
    }
}
