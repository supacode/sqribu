//! The question whether a script may do something outside of the app.

use std::fmt::Write as _;

use eframe::egui::{Button, Label, RichText, ScrollArea, TextStyle, Ui};

use super::{App, Ask, CONNECT, COPY, LOAD, Need, Owner, PASTE, READ, RUN, WRITE, What};
use crate::{theme, widgets::{check_box, primary_button}};

/// How much room there is for what is long, until it scrolls.
const HEIGHT: f32 = 110.0;

/// A text just as it is: what would hide or turn around parts of it is spelled out.
fn plain(text: &str) -> String {
    let mut plain = String::with_capacity(text.len());
    for sign in text.chars() {
        let hides = matches!(sign, '\u{ad}' | '\u{61c}' | '\u{180e}' | '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}'
            | '\u{2060}'..='\u{206f}' | '\u{feff}' | '\u{fff9}'..='\u{fffb}' | '\u{e0000}'..='\u{e007f}');
        if sign.is_control() || hides {
            let _ = write!(plain, "\\u{{{:x}}}", u32::from(sign));
        } else {
            plain.push(sign);
        }
    }
    plain
}

impl Need {
    /// What it wants, to go on after "wants to".
    fn wish(&self) -> &'static str {
        match (&self.what, self.kind) {
            (What::Files(files), READ) if files.len() > 1 => t!("scripts.access.read_files"),
            (What::Files(files), WRITE) if files.len() > 1 => t!("scripts.access.write_files"),
            (What::Files(_), READ) => t!("scripts.access.read_file"),
            (What::Files(_), WRITE) => t!("scripts.access.write_file"),
            (What::Files(_), _) => t!("scripts.access.read_and_write_file"),
            (What::Remove(_), _) => t!("scripts.access.remove"),
            (What::Folder(_), _) => t!("scripts.access.make_folder"),
            (What::Move(..), _) => t!("scripts.access.move_file"),
            (What::Code(..), _) => t!("scripts.access.run_file"),
            (What::Text(_), CONNECT) => t!("scripts.access.connect"),
            (What::Text(_), _) => t!("scripts.access.run_command"),
            (What::Clipboard, COPY) => t!("scripts.access.write_clipboard"),
            (What::Clipboard, _) => t!("scripts.access.read_clipboard"),
        }
    }

    /// All of what it is about, line by line.
    fn lines(&self) -> Vec<String> {
        match &self.what {
            What::Files(files) => files.iter().map(|file| plain(&file.to_string_lossy())).collect(),
            What::Move(from, to, replaces) => {
                let how = if *replaces { t!("scripts.access.in_place_of") } else { t!("scripts.access.to") };
                vec![plain(&from.to_string_lossy()), format!("{how} {}", plain(&to.to_string_lossy()))]
            }
            What::Code(file, _) | What::Folder(file) | What::Remove(file) => vec![plain(&file.to_string_lossy())],
            What::Text(text) => vec![plain(text)],
            What::Clipboard => Vec::new(),
        }
    }

    pub(in crate::app::scripts) fn in_words(&self) -> String {
        format!("{} {}", self.wish(), self.lines().join(", ")).trim_end_matches([' ', '.']).to_owned()
    }

    /// What it does not have to ask for any more if that is wanted.
    fn always(&self) -> &'static str {
        match self.kind {
            RUN => t!("scripts.access.always.run_programs"),
            WRITE => t!("scripts.access.always.write_files"),
            READ => t!("scripts.access.always.read_files"),
            CONNECT => t!("scripts.access.always.connect"),
            LOAD => t!("scripts.access.always.run_files"),
            PASTE => t!("scripts.access.always.read_clipboard"),
            COPY => t!("scripts.access.always.write_clipboard"),
            _ => t!("scripts.access.always.read_and_write_files"),
        }
    }
}

impl Owner {
    fn name(&self) -> String {
        self.script.as_ref().map_or_else(|| t!("scripts.access.script_without_file").to_owned(), |(path, _)| plain(&path.to_string_lossy()))
    }
}

impl Ask {
    /// Returns the answer once there is one. No key allows anything, as one may
    /// just have been meant for something else.
    pub(in crate::app::scripts) fn show(&mut self, ui: &mut Ui) -> Option<bool> {
        ui.heading(t!("scripts.access.allow_this"));
        ui.add_space(8.0);
        let long = |ui: &mut Ui, id: &str, lines: &[String]| {
            ScrollArea::vertical().id_salt(id).max_height(HEIGHT).show(ui, |ui| {
                ui.set_width(ui.available_width());
                for line in lines {
                    let text = RichText::new(line).text_style(TextStyle::Monospace);
                    ui.add(Label::new(text).wrap().selectable(true));
                }
            });
        };
        ui.colored_label(theme::colors().muted, t!("scripts.access.this_script"));
        long(ui, "script", &[self.owner.name()]);
        ui.add_space(8.0);
        ui.colored_label(theme::colors().muted, t!("scripts.access.request", wish = self.need.wish()));
        long(ui, "wish", &self.need.lines());
        ui.add_space(8.0);
        if self.owner.script.is_some() {
            let mut always = self.always || self.everything;
            ui.add_enabled_ui(!self.everything, |ui| {
                if check_box(ui, &mut always, self.need.always()).changed() {
                    self.always = always;
                }
            });
            check_box(ui, &mut self.everything, t!("scripts.access.trust"))
                .on_hover_text(t!("scripts.access.trust.hint"));
            ui.colored_label(theme::colors().muted, t!("scripts.access.ask_again.hint"));
        }
        ui.add_space(12.0);
        ui.horizontal(|ui| {
            let allow = if self.everything { t!("scripts.access.allow_everything") } else { t!("scripts.access.allow") };
            if primary_button(ui, allow).clicked() {
                return Some(true);
            }
            ui.button(t!("scripts.access.stop_script")).clicked().then_some(false)
        })
        .inner
    }
}

impl App {
    /// How many scripts may do things without asking, and a way back.
    pub(in crate::app) fn trusted_scripts_row(&mut self, ui: &mut Ui) {
        let count = self.scripts.access.trusted.count();
        if count == 0 {
            return;
        }
        ui.horizontal(|ui| {
            ui.label(if count == 1 { t!("scripts.access.trusted_scripts.one").to_owned() } else { t!("scripts.access.trusted_scripts.many", count = count) });
            ui.with_layout(eframe::egui::Layout::right_to_left(eframe::egui::Align::Center), |ui| {
                let button = ui.add(Button::new(t!("scripts.access.ask_again"))).on_hover_text(t!("scripts.access.settings.hint"));
                if button.clicked() {
                    self.scripts.access.trusted = Default::default();
                }
            });
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nothing_hides_in_what_is_shown() {
        assert_eq!(plain("a b/ü.png"), "a b/ü.png");
        assert_eq!(plain("a\n\u{202e}gnp\u{200b}\0"), "a\\u{a}\\u{202e}gnp\\u{200b}\\u{0}");
    }
}
