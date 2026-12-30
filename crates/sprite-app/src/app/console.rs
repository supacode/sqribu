//! The console: what scripts print, what went wrong, and a field to run a line of Lua.

use std::collections::VecDeque;

use eframe::egui::{
    self, Align, Context, Id, Key, Layout, Modifiers, RichText, ScrollArea, Sense, Ui, WidgetInfo, accesskit::Role, pos2, vec2,
};
use egui_phosphor::regular as icon;

use super::{App, GAP, scripts::Line, theme};
use crate::widgets::icon_button;

/// Longer lines go on in the next row.
const ROW_LENGTH: usize = 400;
/// How many lines that were typed can be brought back.
const MOST_TYPED: usize = 100;
const TITLE: &str = key!("console.console");

/// What is shown in one row.
struct Row {
    text: String,
    is_error: bool,
}

#[derive(Default)]
pub(super) struct Console {
    pub(super) open: bool,
    rows: Vec<Row>,
    /// How much had been printed when the rows were made.
    shown: u64,
    typed: String,
    /// The last one is at the end.
    before: Vec<String>,
    /// Which of those is there now.
    at: Option<usize>,
}

/// Cuts lines into rows that can be shown quickly.
fn rows(lines: &VecDeque<Line>) -> Vec<Row> {
    let mut rows = Vec::new();
    for line in lines {
        for mut rest in line.text.split('\n') {
            loop {
                let end = rest.char_indices().nth(ROW_LENGTH).map_or(rest.len(), |(end, _)| end);
                let (text, next) = rest.split_at(end);
                rows.push(Row { text: text.trim_end_matches('\r').replace('\t', "    "), is_error: line.is_error });
                if next.is_empty() {
                    break;
                }
                rest = next;
            }
        }
    }
    rows
}

impl Console {
    /// Brings back what was typed before, or after that.
    fn recall(&mut self, back: bool) {
        let last = self.before.len();
        let at = self.at.unwrap_or(last);
        let next = if back { at.saturating_sub(1) } else { (at + 1).min(last) };
        self.typed = self.before.get(next).cloned().unwrap_or_default();
        self.at = (next < last).then_some(next);
    }

    fn remember(&mut self, line: &str) {
        if self.before.last().is_none_or(|last| last != line) {
            self.before.push(line.to_owned());
        }
        if self.before.len() > MOST_TYPED {
            self.before.remove(0);
        }
        self.at = None;
    }
}

impl App {
    /// Shows it if it is open.
    pub(super) fn console(&mut self, ctx: &Context) {
        if !self.scripts.console.open {
            return;
        }
        if self.scripts.console.shown != self.scripts.printed {
            self.scripts.console.rows = rows(&self.scripts.lines);
            self.scripts.console.shown = self.scripts.printed;
        }
        let area = ctx.content_rect();
        let size = vec2(460.0, 240.0).min(area.size() - vec2(2.0 * GAP, 2.0 * GAP));
        let blocked = self.dialog.is_some();
        egui::Window::new(t!(TITLE))
            .id(Id::unique("console"))
            .title_bar(false)
            .frame(theme::floating(12, 10))
            .default_pos(pos2(area.center().x - size.x / 2.0, theme::BAR_HEIGHT + 48.0))
            .default_size(size)
            .min_size(vec2(280.0, 140.0))
            .max_size(area.size() - vec2(2.0 * GAP, 2.0 * GAP))
            .resizable(true)
            .enabled(!blocked)
            .show(ctx, |ui| self.console_content(ui));
    }

    fn console_content(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            ui.heading(t!(TITLE));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if icon_button(ui, icon::X, t!("console.close_console"), "", true).clicked() {
                    self.scripts.console.open = false;
                }
                let any = !self.scripts.lines.is_empty();
                if icon_button(ui, icon::BROOM, t!("console.clear_console"), "", any).clicked() {
                    self.scripts.clear();
                }
                if icon_button(ui, icon::COPY, t!("console.copy_console"), "", any).clicked() {
                    let lines: Vec<&str> = self.scripts.lines.iter().map(|line| line.text.as_str()).collect();
                    ui.ctx().copy_text(lines.join("\n"));
                }
            });
        });
        const FIELD: f32 = 28.0;
        let font = egui::TextStyle::Monospace.resolve(ui.style());
        let height = ui.fonts_mut(|fonts| fonts.row_height(&font));
        let colors = theme::colors();
        let room = (ui.available_height() - FIELD - ui.spacing().item_spacing.y).max(height);
        ui.scope(|ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            let rows = &self.scripts.console.rows;
            let list = ScrollArea::both().id_salt("printed").auto_shrink(false).stick_to_bottom(true).max_height(room).min_scrolled_height(room);
            list.show_rows(ui, height, rows.len(), |ui, range| {
                for row in &rows[range] {
                    let color = if row.is_error { colors.error } else { colors.text };
                    let text = RichText::new(row.text.as_str()).font(font.clone()).color(color);
                    ui.add(egui::Label::new(text).extend().selectable(true).sense(Sense::hover()));
                }
            });
        });
        self.console_field(ui, vec2(ui.available_width(), FIELD));
    }

    fn console_field(&mut self, ui: &mut Ui, size: egui::Vec2) {
        let console = &mut self.scripts.console;
        let id = Id::unique("console line");
        if ui.memory(|m| m.has_focus(id)) {
            let pressed = |key| ui.input_mut(|i| i.consume_key(Modifiers::NONE, key));
            let (up, down) = (pressed(Key::ArrowUp), pressed(Key::ArrowDown));
            if up || down {
                console.recall(up);
            }
        }
        let field = egui::TextEdit::singleline(&mut console.typed).id(id).hint_text(t!("console.run_a_line_of_lua_such_as")).code_editor();
        let field = ui.add_sized(size, field.desired_width(size.x).align(egui::Align2::LEFT_CENTER));
        field.widget_info(|| WidgetInfo::labeled(Role::TextInput, true, t!("console.run_a_line_of_lua")));
        if field.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
            field.request_focus();
            let line = std::mem::take(&mut console.typed);
            if !line.trim().is_empty() {
                console.remember(&line);
                self.scripts.print(format!("> {line}"), false);
                self.run_line(&line, false);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn long_output_is_cut_into_rows() {
        let line = |text: &str, is_error| Line { text: text.into(), is_error };
        let long = "é".repeat(ROW_LENGTH + 3);
        let lines = VecDeque::from([line("a\tb\n\nc\r", false), line(&long, true)]);
        let rows = rows(&lines);
        let texts: Vec<_> = rows.iter().map(|row| row.text.as_str()).collect();
        assert_eq!(texts[..3], ["a    b", "", "c"]);
        assert_eq!((texts[3].chars().count(), texts[4]), (ROW_LENGTH, "ééé"));
        assert_eq!(rows.iter().filter(|row| row.is_error).count(), 2);
    }

    #[test]
    fn typed_lines_come_back() {
        let mut console = Console::default();
        for line in ["a", "b", "b", "c"] {
            console.remember(line);
        }
        let mut recall = |back| {
            console.recall(back);
            console.typed.clone()
        };
        assert_eq!([true, true, true, true, false, false, false, false].map(&mut recall), ["c", "b", "a", "a", "b", "c", "", ""]);
    }

    #[test]
    fn lines_show_what_they_come_to() {
        let mut app = App::new(&Context::default());
        app.scripts.headless = true;
        let mut run = |line: &str, quiet| {
            app.scripts.lines.clear();
            app.run_line(line, quiet);
            app.finish_scripts();
            app.scripts.lines.iter().map(|line| line.text.clone()).collect::<Vec<_>>().join("|")
        };
        assert_eq!(run("1 + 2, 'a'", false), "3\ta");
        assert_eq!(run("x = 4", false), "");
        assert_eq!(run("print(x)", false), "4");
        assert_eq!(run("return x", false), "4");
        assert_eq!(run("nil", false), "nil");
        // What was typed for its effect only says so if it did not work.
        assert_eq!(run("true", true), "");
        assert_eq!(run("false", true), "false");
        assert_eq!(run("x x", false), "Lua:1: syntax error near 'x'");
        assert_eq!(run("nothing()", false), "Lua:1: attempt to call a nil value (global 'nothing')");
    }
}
