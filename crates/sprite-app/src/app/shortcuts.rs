//! The list of all shortcuts, and changing them there.

use std::path::Path;

use eframe::egui::{
    self, Align, Align2, Event, Key, KeyboardShortcut, Layout, Modifiers, Rect, RichText, Sense, Ui, WidgetInfo,
    accesskit::Role, pos2, vec2,
};
use egui_phosphor::regular as icon;

use super::{
    App, Command, Dialog,
    commands::{BRUSHES, NUDGES, groups, mouse, saved_brushes, selected_frames, selection_tools, shortcut_text},
    keymap::{encode, refusal, shortcut_from},
    run_command::Listed,
    theme,
};
use crate::disk::{FileDialog, Wanted};
use crate::widgets::{check_box, primary_button, small_icon};

const ROW: f32 = 26.0;
const TITLE: f32 = 24.0;
const AFTER_GROUP: f32 = 12.0;

/// Which commands use the arrow keys, unless there is something to move.
const ARROWS: [Command; 4] =
    [Command::PreviousFrame, Command::NextFrame, Command::LayerAbove, Command::LayerBelow];

pub(super) struct ShortcutsDialog {
    /// Every command, with the group that it is in.
    all: Vec<(&'static str, Listed)>,
    search: String,
    everything: bool,
    selected: Option<Command>,
    step: Step,
    note: String,
}

/// What is being done with the selected command, or with all.
#[derive(Clone, Copy, PartialEq)]
enum Step {
    Nothing,
    /// The next keys are the new shortcut.
    Waiting,
    /// Other commands have these.
    Taken(KeyboardShortcut),
    /// Asks before all changes are gone.
    ResetAll,
}

/// A line of the list.
enum Row<'a> {
    Command(&'a Listed),
    /// What can't be changed.
    Fixed(&'static str, &'static str),
}

/// The group for a menu, which is the same for most.
fn group(path: &str) -> &'static str {
    let menu = path.split(" › ").next().unwrap_or(path);
    let title = groups().map(|(title, _)| title).find(|title| *title == menu);
    let others = [
        (t!("menus.layer"), t!("menus.layers")),
        (t!("menus.frame"), t!("menus.animation")),
        (t!("menus.palette"), t!("menus.palette")),
        (t!("menus.extensions"), t!("menus.file")),
    ];
    let other = || others.iter().find(|(name, _)| *name == menu).map(|(_, title)| *title);
    title.or_else(other).unwrap_or(t!("menus.view"))
}

/// Takes all keys away from everything else, and returns the first ones pressed.
fn captured(ui: &Ui) -> Option<(Key, Modifiers)> {
    if let Some(focused) = ui.memory(|m| m.focused()) {
        ui.memory_mut(|m| m.surrender_focus(focused));
    }
    let mut pressed = None;
    ui.input_mut(|i| {
        i.events.retain(|event| {
            let keys = match event {
                Event::Key { key, pressed: true, repeat: false, modifiers, .. } => Some((*key, *modifiers)),
                Event::Key { .. } | Event::Text(_) | Event::Ime(_) => None,
                // The system has these instead of the keys.
                Event::Cut => Some((Key::X, Modifiers::COMMAND)),
                Event::Copy => Some((Key::C, Modifiers::COMMAND)),
                Event::Paste(_) | Event::PasteImage(_) => Some((Key::V, Modifiers::COMMAND)),
                _ => return true,
            };
            // Holding down Shift is not all there is to come.
            let is_modifier = |key: Key| {
                ["Shift", "Control", "Alt", "Super", "Caps", "Fn"].iter().any(|name| key.name().starts_with(name))
            };
            pressed = pressed.or(keys.filter(|(key, _)| !is_modifier(*key)));
            false
        });
    });
    pressed
}

fn name(listed: &Listed) -> &str {
    &listed.entry.label
}

impl ShortcutsDialog {
    fn find(&self, command: Command) -> Option<&Listed> {
        self.all.iter().map(|(_, listed)| listed).find(|listed| listed.entry.action == command)
    }

    fn names(&self, commands: &[Command]) -> String {
        let names = commands.iter().filter_map(|command| self.find(*command)).map(name);
        names.collect::<Vec<_>>().join(", ")
    }
}

impl App {
    pub(super) fn open_shortcuts(&mut self) -> ShortcutsDialog {
        let order: Vec<Command> = groups().flat_map(|(_, commands)| commands).collect();
        let known = self.known_commands().into_iter();
        let mut all: Vec<_> = known
            .map(|listed| {
                let action = listed.entry.action;
                // Some are in another group than their menu.
                let own = groups().find_map(|(title, mut commands)| commands.any(|c| c == action).then_some(title));
                (own.unwrap_or_else(|| group(&listed.path)), listed)
            })
            .collect();
        all.sort_by_key(|(_, listed)| {
            order.iter().position(|command| *command == listed.entry.action).unwrap_or(order.len())
        });
        ShortcutsDialog {
            all,
            search: String::new(),
            everything: false,
            selected: None,
            step: Step::Nothing,
            note: String::new(),
        }
    }

    /// Whether the next keys are for a shortcut, not for what they usually do.
    pub(super) fn waits_for_shortcut(&self) -> bool {
        matches!(&self.dialog, Some(super::Dialog::Shortcuts(dialog)) if dialog.step == Step::Waiting)
    }

    /// Every shortcut there is. Returns whether the dialog is finished.
    pub(super) fn shortcuts_dialog(&mut self, ui: &mut Ui, dialog: &mut ShortcutsDialog) -> bool {
        if dialog.step == Step::Waiting
            && let Some((key, modifiers)) = captured(ui)
        {
            self.take_keys(ui.ctx(), dialog, key, modifiers);
        }
        ui.heading(t!("shortcuts.keyboard_shortcuts"));
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            let field = egui::TextEdit::singleline(&mut dialog.search).hint_text(t!("shortcuts.find_a_command_or_keys"));
            let field = ui.add_sized(vec2(ui.available_width() - 150.0, 30.0), field.align(Align2::LEFT_CENTER));
            field.widget_info(|| WidgetInfo::labeled(Role::TextInput, true, t!("shortcuts.find_a_command_or_keys")));
            ui.add_space(8.0);
            check_box(ui, &mut dialog.everything, t!("shortcuts.all_commands"))
                .on_hover_text(t!("shortcuts.also_those_without_a_shortcut"));
        });
        ui.add_space(8.0);

        let height = ui.ctx().content_rect().height() - 330.0;
        let clicked = self.shortcut_list(ui, dialog, height);
        if clicked.is_some() {
            (dialog.selected, dialog.step) = (clicked, Step::Nothing);
            dialog.note.clear();
        }
        ui.add_space(8.0);
        ui.allocate_ui_with_layout(vec2(ui.available_width(), 72.0), Layout::top_down(Align::Min), |ui| {
            ui.set_min_size(vec2(ui.available_width(), 72.0));
            self.edit_shortcut(ui, dialog);
        });
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            if ui.button(t!("shortcuts.import")).clicked() {
                self.ask_for_shortcuts();
            }
            if ui.button(t!("shortcuts.export")).clicked() {
                self.ask_where_to_save_shortcuts();
            }
            let changed = self.keymap.has_changes();
            if ui.add_enabled(changed, egui::Button::new(t!("shortcuts.reset_all"))).clicked() {
                (dialog.selected, dialog.step) = (None, Step::ResetAll);
                dialog.note.clear();
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.add_sized(vec2(96.0, 34.0), egui::Button::new(t!("common.done"))).clicked()
            })
            .inner
        })
        .inner
    }

    fn take_keys(&mut self, ctx: &egui::Context, dialog: &mut ShortcutsDialog, key: Key, modifiers: Modifiers) {
        let Some(command) = dialog.selected else {
            dialog.step = Step::Nothing;
            return;
        };
        let shortcut = shortcut_from(key, modifiers);
        dialog.note.clear();
        if key == Key::Escape && modifiers.is_none() {
            dialog.step = Step::Nothing;
        } else if let Some(why) = refusal(&shortcut) {
            dialog.note = t!("shortcuts.shortcut_text_cant_be_used_why", shortcut_text = shortcut_text(ctx, &shortcut), why = why);
        } else if self.keymap.others(command, &shortcut).is_empty() {
            self.move_shortcut(command, shortcut);
            dialog.step = Step::Nothing;
        } else {
            dialog.step = Step::Taken(shortcut);
        }
    }

    /// Returns the command that was clicked.
    fn shortcut_list(&self, ui: &mut Ui, dialog: &ShortcutsDialog, height: f32) -> Option<Command> {
        let text = dialog.search.to_lowercase();
        let words: Vec<&str> = text.split_whitespace().collect();
        let fits = |label: &str, keys: &str| {
            let text = format!("{label} {keys}").to_lowercase();
            words.iter().all(|word| text.contains(word))
        };
        let summed = NUDGES.iter().chain(BRUSHES).map(|(command, _)| *command);
        let summed: Vec<Command> = summed.collect();
        let sums_up = |commands: &[Command]| !commands.iter().any(|command| self.keymap.is_changed(*command));
        let sums_up_all = !dialog.everything && words.is_empty() && sums_up(&summed);

        let mut lists: Vec<(&str, Vec<Row>)> = groups().map(|(title, _)| (title, Vec::new())).collect();
        lists.push((t!("menus.palette"), Vec::new()));
        for (title, listed) in &dialog.all {
            let command = listed.entry.action;
            let keys = self.keymap.keys(command);
            let shown = if words.is_empty() {
                let has_some = !keys.is_empty() || self.keymap.is_changed(command);
                (dialog.everything || has_some) && !(sums_up_all && summed.contains(&command))
            } else {
                let texts = keys.iter().map(|key| format!("{} {}", shortcut_text(ui.ctx(), key), encode(key)));
                listed.rank(&words).is_some() || fits(name(listed), &texts.collect::<Vec<_>>().join(" "))
            };
            if let Some((_, rows)) = lists.iter_mut().find(|(other, _)| other == title && shown) {
                rows.push(Row::Command(listed));
            }
        }
        let fixed = |rows: &[(&'static str, &'static str)]| {
            let rows = rows.iter().filter(|(label, keys)| fits(label, keys));
            rows.map(|(label, keys)| Row::Fixed(label, keys)).collect::<Vec<_>>()
        };
        if sums_up_all {
            lists.push((t!("shortcuts.brushes"), fixed(&saved_brushes())));
        }
        // These are the keys of others too.
        if sums_up(&[Command::RenameLayer, Command::Clear]) {
            lists.push((t!("shortcuts.several_frames"), fixed(&selected_frames())));
        }
        // The first one is about the arrow keys, which others have.
        let skipped = usize::from(!sums_up(&ARROWS));
        let tools = selection_tools();
        let shown = if sums_up_all { tools.len() } else { 1 };
        lists.push((t!("shortcuts.selection_tools"), fixed(&tools[skipped.min(shown)..shown])));
        let mouse = mouse();
        let (left, others) = mouse.split_at(1);
        let chosen: Vec<_> = std::iter::once(self.right_button.row()).chain(self.wheel.rows()).chain(self.value_drags.rows()).collect();
        let (right, wheel) = chosen.split_at(1);
        lists.push((t!("shortcuts.mouse"), [left, right, others, wheel].into_iter().flat_map(fixed).collect()));
        lists.retain(|(_, rows)| !rows.is_empty());

        let mut clicked = None;
        egui::ScrollArea::vertical()
            .max_height(height)
            // Right away, instead of growing into the space it has.
            .min_scrolled_height(height)
            .auto_shrink(false)
            .show(ui, |ui| {
                if lists.is_empty() {
                    ui.label(t!("shortcuts.nothing_has_that_in_its_name"));
                }
                ui.columns(2, |columns| {
                    // Fills the first column up to about half of all rows.
                    let size = |rows: &Vec<_>| rows.len() + 2;
                    let total: usize = lists.iter().map(|(_, rows)| size(rows)).sum();
                    let mut before = 0;
                    for (title, rows) in &lists {
                        let ui = &mut columns[usize::from(2 * before + size(rows) > total && before > 0)];
                        before += size(rows);
                        ui.spacing_mut().item_spacing.y = 0.0;
                        let title = RichText::new(*title).font(theme::semibold(13.0));
                        let size = vec2(ui.available_width(), TITLE);
                        ui.allocate_ui_with_layout(size, Layout::left_to_right(Align::Center), |ui| {
                            ui.set_min_height(TITLE);
                            // In line with the names below.
                            ui.add_space(6.0);
                            ui.label(title);
                        });
                        for row in rows {
                            clicked = clicked.or(self.shortcut_row(ui, dialog, row));
                        }
                        ui.add_space(AFTER_GROUP);
                    }
                });
            });
        clicked
    }

    fn shortcut_row(&self, ui: &mut Ui, dialog: &ShortcutsDialog, row: &Row) -> Option<Command> {
        let colors = theme::colors();
        let size = vec2(ui.available_width() - 12.0, ROW);
        let (command, label, keys) = match row {
            Row::Fixed(label, keys) => (None, *label, (*keys).to_owned()),
            Row::Command(listed) => {
                let command = listed.entry.action;
                let first = self.keymap.keys(command).first();
                (Some(command), name(listed), first.map_or_else(String::new, |key| shortcut_text(ui.ctx(), key)))
            }
        };
        let sense = if command.is_some() { Sense::click() } else { Sense::hover() };
        let (rect, mut response) = ui.allocate_exact_size(size, sense);
        let selected = command.is_some() && command == dialog.selected;
        response.widget_info(|| {
            let role = if command.is_some() { Role::Button } else { Role::Label };
            let mut info = WidgetInfo::labeled(role, true, label);
            info.selected = command.map(|_| selected);
            info.current_text_value = Some(keys.clone());
            info
        });
        if !ui.is_rect_visible(rect) {
            return None;
        }
        // Files can give the same keys to several.
        let mut taken = Vec::new();
        if let Some(command) = command {
            let all = self.keymap.keys(command);
            taken = all.iter().flat_map(|key| self.keymap.others(command, key)).collect();
            if !taken.is_empty() {
                let text = t!("shortcuts.also_the_shortcut_of_names_only_one", names = dialog.names(&taken));
                response = response.on_hover_text(text);
            } else if all.len() > 1 {
                let all: Vec<_> = all.iter().map(|key| shortcut_text(ui.ctx(), key)).collect();
                response = response.on_hover_text(all.join(", "));
            }
        }
        let painter = ui.painter();
        if selected || response.hovered() && command.is_some() || response.has_focus() {
            let fill = if selected { colors.hover } else { colors.raised };
            painter.rect_filled(rect, 4, fill);
        }
        let font = egui::TextStyle::Body.resolve(ui.style());
        let mut right = rect.right() - 6.0;
        if !keys.is_empty() {
            let color = if taken.is_empty() { colors.text } else { ui.visuals().warn_fg_color };
            let text = painter.layout_no_wrap(keys, egui::FontId::proportional(12.0), color);
            let around = text.size() + vec2(12.0, 4.0);
            let chip = Rect::from_min_size(pos2(right - around.x, rect.center().y - around.y / 2.0), around);
            let fill = if selected || response.hovered() && command.is_some() { colors.window } else { colors.raised };
            painter.rect_filled(chip, 4, fill);
            painter.galley(chip.min + vec2(6.0, 2.0), text, color);
            right = chip.left();
        }
        // Marks what is not as usual.
        if command.is_some_and(|command| self.keymap.is_changed(command)) {
            right -= 10.0;
            painter.circle_filled(pos2(right, rect.center().y), 3.0, theme::colors().accent);
        }
        let color = if selected { colors.text } else { colors.muted };
        let room = Rect::from_x_y_ranges(rect.left() + 6.0..=(right - 8.0).max(rect.left() + 6.0), rect.y_range());
        let painter = painter.with_clip_rect(room.intersect(ui.clip_rect()));
        painter.text(room.left_center(), Align2::LEFT_CENTER, label, font, color);
        command.filter(|_| response.clicked())
    }

    /// What can be done with the selected command, below the list.
    fn edit_shortcut(&mut self, ui: &mut Ui, dialog: &mut ShortcutsDialog) {
        let selected = dialog.selected.and_then(|command| Some((command, name(dialog.find(command)?).to_owned())));
        let muted = theme::colors().muted;
        match (dialog.step, selected) {
            (Step::ResetAll, _) => {
                ui.label(t!("shortcuts.give_all_commands_their_usual_shortcuts_again"));
                ui.horizontal(|ui| {
                    if primary_button(ui, t!("shortcuts.reset")).clicked() {
                        self.reset_shortcuts(None);
                        dialog.step = Step::Nothing;
                    }
                    if ui.button(t!("common.cancel")).clicked() {
                        dialog.step = Step::Nothing;
                    }
                });
            }
            (Step::Waiting, Some((_, name))) => {
                ui.horizontal(|ui| {
                    ui.label(t!("shortcuts.press_the_keys_for_name", name = name));
                    if ui.button(t!("common.cancel")).clicked() {
                        dialog.step = Step::Nothing;
                        dialog.note.clear();
                    }
                });
                ui.colored_label(muted, if dialog.note.is_empty() { t!("shortcuts.escape_cancels") } else { &dialog.note });
            }
            (Step::Taken(shortcut), Some((command, name))) => {
                let others = dialog.names(&self.keymap.others(command, &shortcut));
                ui.label(t!("shortcuts.shortcut_text_is_the_shortcut_of_others", shortcut_text = shortcut_text(ui.ctx(), &shortcut), others = others));
                ui.horizontal(|ui| {
                    if primary_button(ui, t!("shortcuts.use_it_here")).on_hover_text(t!("shortcuts.others_loses_it_to_name", others = others, name = name)).clicked() {
                        self.move_shortcut(command, shortcut);
                        dialog.step = Step::Nothing;
                    }
                    if ui.button(t!("shortcuts.other_keys")).clicked() {
                        dialog.step = Step::Waiting;
                    }
                    if ui.button(t!("common.cancel")).clicked() {
                        dialog.step = Step::Nothing;
                    }
                });
            }
            (_, Some((command, name))) => {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(name).font(theme::semibold(13.0)));
                    let keys = self.keymap.keys(command).to_vec();
                    ui.add_space(8.0);
                    if keys.is_empty() {
                        ui.colored_label(muted, t!("shortcuts.no_shortcut"));
                    }
                    for key in &keys {
                        let text = shortcut_text(ui.ctx(), key);
                        ui.label(&text);
                        let (id, rect) = ui.allocate_space(vec2(20.0, 20.0));
                        if small_icon(ui, rect, id, icon::X, &t!("shortcuts.remove_text", text = text), false).clicked() {
                            let left: Vec<_> = keys.iter().copied().filter(|other| other != key).collect();
                            self.set_shortcuts(command, &left);
                        }
                    }
                });
                ui.horizontal(|ui| {
                    if ui.button(t!("shortcuts.add_shortcut")).clicked() {
                        dialog.step = Step::Waiting;
                        dialog.note.clear();
                    }
                    let changed = self.keymap.is_changed(command);
                    if ui.add_enabled(changed, egui::Button::new(t!("shortcuts.reset"))).clicked() {
                        self.reset_shortcuts(Some(command));
                    }
                });
            }
            (_, None) => {
                let usual = t!("shortcuts.click_a_command_to_change_its_shortcuts");
                let note = if dialog.note.is_empty() { usual } else { &dialog.note };
                ui.add(egui::Label::new(RichText::new(note).color(muted)).wrap());
            }
        }
    }

    fn ask_for_shortcuts(&mut self) {
        let dialog = FileDialog::new().set_title(t!("shortcuts.import_shortcuts")).add_filter(t!("shortcuts.shortcuts"), &["txt"]);
        self.ask_from_dialog(dialog, Wanted::File, |app, paths| {
            let note = app.note_after_import(&paths[0]);
            app.note_in_shortcuts(note);
        });
    }

    /// Says what has become of a file, as long as the dialog is there.
    fn note_in_shortcuts(&mut self, note: String) {
        if let Some(Dialog::Shortcuts(dialog)) = &mut self.dialog {
            (dialog.selected, dialog.step, dialog.note) = (None, Step::Nothing, note);
        }
    }

    fn note_after_import(&mut self, path: &Path) -> String {
        match self.import_shortcuts(path) {
            Ok(problems) if problems.is_empty() => t!("shortcuts.the_shortcuts_are_in_use_now").into(),
            Ok(problems) => {
                let more = if problems.len() > 3 { ", …" } else { "" };
                let some: Vec<_> = problems.iter().take(3).map(|text| text.chars().take(40).collect::<String>()).collect();
                t!("shortcuts.the_shortcuts_are_in_use_now_except", some = some.join(", "), more = more)
            }
            Err(e) => t!("shortcuts.could_not_import_path_error", path = path.display(), error = e),
        }
    }

    fn ask_where_to_save_shortcuts(&mut self) {
        let dialog = FileDialog::new()
            .set_title(t!("shortcuts.export_shortcuts"))
            .set_file_name("shortcuts.txt")
            .add_filter(t!("shortcuts.shortcuts"), &["txt"]);
        self.ask_from_dialog(dialog, Wanted::Save, |app, paths| {
            let path = &paths[0];
            let note = match app.export_shortcuts(path) {
                Ok(()) => t!("shortcuts.saved_as_path", path = path.display()),
                Err(e) => t!("shortcuts.could_not_save_path_error", path = path.display(), error = e),
            };
            app.note_in_shortcuts(note);
        });
    }
}
