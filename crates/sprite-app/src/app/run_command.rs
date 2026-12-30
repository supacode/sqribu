//! Finding any command by its name, and running it. Formulas are worked out as well.

use eframe::egui::{
    self, Align2, Id, Key, Modifiers, Rect, ScrollArea, Sense, Ui, WidgetInfo, accesskit::Role, pos2, vec2,
};
use egui_phosphor::regular as icon;
use sprite_core::{MathError, calculate, number_text};

use super::{
    App, Command, Dialog, Tool,
    commands::{groups, shortcut_text},
    menu::{Entry, Item, Menu},
    theme,
};
use crate::widgets::paint_icon;

const ROW: f32 = 30.0;
/// How many rows are in view at most.
const ROWS: f32 = 11.0;

/// A command with the menus that lead to it.
#[derive(Clone)]
pub(super) struct Listed {
    pub(super) entry: Entry<Command>,
    pub(super) path: String,
}

impl Listed {
    /// How well it matches lower case words, less being better. Every one of them
    /// has to be in there somewhere.
    pub(super) fn rank(&self, words: &[&str]) -> Option<usize> {
        let (label, path) = (self.entry.label.to_lowercase(), self.path.to_lowercase());
        let starts = |text: &str, word: &str| text.split([' ', '-', '/', '(']).any(|part| part.starts_with(word));
        let one = |(place, word): (usize, &&str)| match word {
            word if place == 0 && label.starts_with(*word) => Some(0),
            word if starts(&label, word) => Some(1),
            word if label.contains(*word) => Some(2),
            word if path.contains(*word) => Some(3),
            _ => None,
        };
        words.iter().enumerate().map(one).sum()
    }
}

/// What is being looked for.
pub(super) struct CommandSearch {
    all: Vec<Listed>,
    text: String,
    selected: usize,
    /// Whether to bring the selected one into view, and where the list is.
    scroll: bool,
    offset: f32,
    new: bool,
}

impl CommandSearch {
    /// The positions of what fits, the best first. What can't be run is last.
    fn found(&self) -> Vec<usize> {
        let text = self.text.to_lowercase();
        let words: Vec<&str> = text.split_whitespace().collect();
        let ranks = self.all.iter().enumerate().filter_map(|(index, listed)| Some((listed.rank(&words)?, index)));
        let mut ranks: Vec<_> = ranks.collect();
        if !words.is_empty() {
            ranks.sort_by_key(|(rank, index)| (!self.all[*index].entry.enabled, *rank, *index));
        }
        ranks.into_iter().map(|(_, index)| index).collect()
    }
}

/// What a formula comes to, if that is what was typed. Names of commands have
/// numbers in them too, so without a `=` in front it has to be a whole formula.
fn result(text: &str) -> Option<Result<f64, MathError>> {
    let text = text.trim();
    if let Some(formula) = text.strip_prefix('=') {
        return (!formula.trim().is_empty()).then(|| calculate(formula));
    }
    let formula = text.contains(|letter: char| letter.is_ascii_digit()) && text.parse::<f64>().is_err();
    let found = formula.then(|| calculate(text));
    found.filter(|found| !matches!(found, Err(MathError::NotMath | MathError::TooLong)))
}

/// The line of Lua, if that is what was typed.
fn lua(text: &str) -> Option<&str> {
    text.trim().strip_prefix('@').map(str::trim)
}

/// Adds everything that is in a menu, with the way there.
fn collect(menu: &Menu, path: &str, all: &mut Vec<Listed>) {
    for item in menu.items() {
        match item {
            Item::Line => {}
            Item::Entry(entry) => all.push(Listed { entry: entry.clone(), path: path.to_owned() }),
            Item::Menu { label, menu, .. } => collect(menu, &format!("{path} › {label}"), all),
        }
    }
}

impl App {
    /// Everything in the menus of the bar, and what only has a shortcut or a
    /// button.
    pub(super) fn all_commands(&self) -> Vec<Listed> {
        let mut all = Vec::new();
        for (title, menu) in self.bar_menus() {
            collect(&menu, title, &mut all);
        }
        let more = groups().flat_map(|(title, commands)| commands.map(move |command| (title, command)));
        let tools = Tool::ALL.iter().map(|(tool, _)| (t!("menus.tools"), Command::Tool(*tool)));
        for (title, command) in more.chain(tools) {
            all.push(Listed { entry: self.entry(command), path: title.to_owned() });
        }
        let mut known: Vec<Command> = Vec::new();
        all.retain(|listed| {
            let new = !known.contains(&listed.entry.action);
            known.push(listed.entry.action);
            new
        });
        all
    }

    /// Also what only context menus have.
    fn searched_commands(&self) -> Vec<Listed> {
        let mut all = self.all_commands();
        for listed in self.known_commands() {
            if all.iter().all(|other| other.entry.action != listed.entry.action) {
                all.push(listed);
            }
        }
        all.retain(|listed| listed.entry.action != Command::RunByName);
        all
    }

    pub(super) fn search_commands(&mut self) {
        let search = CommandSearch { all: self.searched_commands(), text: String::new(), selected: 0, scroll: true, offset: 0.0, new: true };
        self.dialog = Some(Dialog::RunCommand(search));
    }

    pub(super) fn run_command_dialog(&mut self, ui: &mut Ui, search: &mut CommandSearch) -> bool {
        // Before the field gets them.
        let pressed = |key| ui.input_mut(|i| i.count_and_consume_key(Modifiers::NONE, key));
        let [up, down, page_up, page_down] = [Key::ArrowUp, Key::ArrowDown, Key::PageUp, Key::PageDown].map(pressed);
        let enter = pressed(Key::Enter) > 0;

        let field = egui::TextEdit::singleline(&mut search.text).id(Id::unique("find a command")).hint_text(t!("run_command.find_a_command_calculate_12_3_4"));
        let field = field.align(Align2::LEFT_CENTER);
        let field = ui.add_sized(vec2(ui.available_width(), 32.0), field);
        field.widget_info(|| WidgetInfo::labeled(Role::TextInput, true, t!("run_command.find_a_command")));
        if std::mem::take(&mut search.new) || !field.has_focus() {
            field.request_focus();
        }
        if field.changed() {
            (search.selected, search.scroll) = (0, true);
        }
        // Nothing else is meant then.
        if let Some(line) = lua(&search.text) {
            let label = if line.is_empty() { t!("run_command.type_a_line_of_lua") } else { line };
            let clicked = command_row(ui, &Entry::new(icon::SCROLL, label, !line.is_empty(), ()), t!("run_command.run_as_lua"), true);
            let runs = (enter || clicked) && !line.is_empty();
            if runs {
                self.run_line(line, true);
            }
            return runs;
        }
        let found = search.found();
        // The result of a formula is above the commands.
        let result = result(&search.text);
        let above = usize::from(result.is_some());
        let rows = above + found.len();
        let last = rows.saturating_sub(1);
        if up + down + page_up + page_down > 0 {
            const PAGE: usize = ROWS as usize - 1;
            let (back, on) = (up + PAGE * page_up, down + PAGE * page_down);
            // From one end to the other, but only a single step at a time.
            search.selected = match search.selected {
                0 if back == 1 => last,
                at if at == last && on == 1 => 0,
                at => (at + on).saturating_sub(back).min(last),
            };
            search.scroll = true;
        }
        ui.add_space(8.0);

        let room = (ui.ctx().content_rect().height() - 160.0) / ROW;
        let height = ROW * room.floor().clamp(3.0, ROWS);
        ui.spacing_mut().item_spacing.y = 0.0;
        if rows == 0 {
            let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
            ui.put(rect.with_max_y(rect.top() + ROW), egui::Label::new(t!("run_command.nothing_has_that_in_its_name")));
            return false;
        }
        let mut chosen = enter.then_some(search.selected);
        let mut list = ScrollArea::vertical().max_height(height).min_scrolled_height(height).auto_shrink(false);
        if std::mem::take(&mut search.scroll) {
            let top = search.selected as f32 * ROW;
            list = list.vertical_scroll_offset(search.offset.clamp((top + ROW - height).max(0.0), top));
        }
        let shown = list.id_salt("commands").show_rows(ui, ROW, rows, |ui, rows| {
            for place in rows {
                let selected = place == search.selected;
                let clicked = match &result {
                    Some(result) if place == 0 => result_row(ui, *result, selected),
                    _ => {
                        let listed = &search.all[found[place - above]];
                        command_row(ui, &listed.entry, &listed.path, selected)
                    }
                };
                if clicked {
                    chosen = Some(place);
                }
            }
        });
        search.offset = shown.state.clamped_offset().y;
        if let (Some(0), Some(result)) = (chosen, result) {
            if let Ok(value) = result {
                ui.ctx().copy_text(number_text(value));
            }
            return result.is_ok();
        }
        let entry = chosen.and_then(|place| Some(&search.all[*found.get(place - above)?].entry));
        if let Some(entry) = entry.filter(|entry| entry.enabled) {
            self.command = Some(entry.action);
            return true;
        }
        false
    }
}

/// Choosing it copies the number.
fn result_row(ui: &mut Ui, result: Result<f64, MathError>, selected: bool) -> bool {
    let (label, what) = match result {
        Ok(value) => (format!("= {}", number_text(value)), t!("run_command.copy")),
        Err(error) => (error.to_string(), ""),
    };
    command_row(ui, &Entry::new(icon::CALCULATOR, &label, result.is_ok(), ()), what, selected)
}

/// Returns whether it was clicked.
fn command_row<A>(ui: &mut Ui, entry: &Entry<A>, path: &str, selected: bool) -> bool {
    // Leaves room for the scroll bar.
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), ROW), Sense::click());
    let rect = rect.with_max_x(rect.right() - 12.0);
    response.widget_info(|| match entry.checked {
        Some(on) => WidgetInfo::selected(Role::CheckBox, entry.enabled, on, &entry.label),
        None => WidgetInfo::labeled(Role::Button, entry.enabled, &entry.label),
    });
    let colors = theme::colors();
    if selected || response.hovered() {
        let fill = if selected { colors.hover } else { colors.raised };
        ui.painter().rect_filled(rect, theme::RADIUS, fill);
    }
    let fade = if entry.enabled { 1.0 } else { 0.45 };
    let muted = colors.muted.gamma_multiply(fade);
    let icon = Rect::from_center_size(pos2(rect.left() + 18.0, rect.center().y), vec2(16.0, 16.0));
    let mark = if entry.checked == Some(true) { icon::CHECK } else { entry.icon };
    paint_icon(ui.painter(), icon, mark, 16.0, if entry.checked == Some(true) { theme::colors().accent } else { muted });

    let font = egui::TextStyle::Body.resolve(ui.style());
    let mut right = rect.right() - 10.0;
    if let Some(shortcut) = &entry.shortcut {
        let text = shortcut_text(ui.ctx(), shortcut);
        let text = ui.painter().text(pos2(right, rect.center().y), Align2::RIGHT_CENTER, text, font.clone(), muted);
        right = text.left() - 12.0;
    }
    let room = Rect::from_x_y_ranges(icon.right() + 10.0..=right, rect.y_range());
    let painter = ui.painter().with_clip_rect(room.intersect(ui.clip_rect()));
    let color = colors.text.gamma_multiply(fade);
    let label = painter.text(room.left_center(), Align2::LEFT_CENTER, &entry.label, font.clone(), color);
    painter.text(pos2(label.right() + 10.0, rect.center().y), Align2::LEFT_CENTER, path, font, muted);
    response.clicked()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn found(app: &App, text: &str) -> Vec<String> {
        let search = CommandSearch { all: app.searched_commands(), text: text.into(), selected: 0, scroll: false, offset: 0.0, new: false };
        search.found().into_iter().map(|index| search.all[index].entry.label.clone()).collect()
    }

    #[test]
    fn every_command_is_there_once() {
        let app = App::new(&egui::Context::default());
        let all = app.all_commands();
        for (_, menu) in app.bar_menus() {
            for entry in menu.entries() {
                let count = all.iter().filter(|listed| listed.entry.action == entry.action).count();
                assert_eq!(count, 1, "{}", entry.label);
            }
        }
        let path = |command| all.iter().find(|listed| listed.entry.action == command).unwrap().path.as_str();
        assert_eq!(path(Command::ExportGif), "File › Export");
        assert_eq!(path(Command::Tool(Tool::Jumble)), "Tools");
        assert!(all.iter().all(|listed| !listed.entry.label.is_empty()));
    }

    #[test]
    fn formulas_are_told_from_names() {
        for text in ["", "=", "gif", "e", "pi", "8", "-8", "1.5", "8-bit", "rotate 90", "90°", "2 x"] {
            assert_eq!(result(text), None, "{text}");
        }
        assert_eq!(result(" 12*(3+4)"), Some(Ok(84.0)));
        assert_eq!(result("sqrt(16)"), Some(Ok(4.0)));
        assert_eq!(result("1/0"), Some(Err(MathError::DividedByZero)));
        assert_eq!(result("= 8"), Some(Ok(8.0)));
        assert_eq!(result("=x"), Some(Err(MathError::NotMath)));
    }

    #[test]
    fn lua_is_told_from_names_and_formulas() {
        assert_eq!(lua(" @app.sprite.width "), Some("app.sprite.width"));
        assert_eq!(lua("@"), Some(""));
        for text in ["", "app.sprite", "12*(3+4)", "=1+1", "a@b"] {
            assert_eq!(lua(text), None, "{text}");
        }
        assert_eq!(result("@1+1"), None);
    }

    #[test]
    fn searching_by_words() {
        let app = App::new(&egui::Context::default());
        assert_eq!(found(&app, "  SAVE as")[0], "Save As…");
        assert_eq!(found(&app, "gif"), ["Export Animated GIF or WebP…"]);
        // The menu counts too, and so does the middle of a word.
        assert_eq!(found(&app, "canvas edges"), ["Edges of the Artwork", "Edges of the Selection"]);
        assert!(found(&app, "imeli").contains(&"Timeline".to_owned()));
        assert!(found(&app, "nothing like this").is_empty());
        // What can be done comes first.
        let layers = found(&app, "layer");
        let place = |name: &str| layers.iter().position(|label| label == name).unwrap();
        assert!(place("New Layer") < place("Delete Layer"));
        // Also what is only in context menus.
        assert_eq!(found(&app, "duplicate tileset").len(), 1);
        assert_eq!(found(&app, "").len(), app.searched_commands().len());
    }
}
