//! The window that lists the extensions, to add, turn off and remove them.

use std::path::PathBuf;

use eframe::egui::{
    Button, Color32, Frame, ScrollArea, Sense, TextStyle, Ui, WidgetInfo, accesskit::Role, pos2, text::{LayoutJob, TextWrapping}, vec2,
};

use super::{Extension, Offer, installing, package::{Kind, Package}};
use crate::disk::{self, FileDialog, Wanted};
use crate::platform::IS_WEB;
use crate::{
    app::{App, Dialog, dialog_buttons, enter_pressed, open_with::With, scripts},
    theme,
    widgets::{check_box, primary_button_sized, switch_row},
};

/// Longer lists of what is in one are cut off.
const MOST_NAMES: usize = 12;

enum Question {
    Install(Box<Offer>),
    Remove(String),
}

#[derive(Default)]
pub(in crate::app) struct ExtensionsDialog {
    /// The name of the one that shows more.
    selected: Option<String>,
    question: Option<Question>,
    /// Files that have not been asked about.
    files: Vec<PathBuf>,
    problems: Vec<String>,
}

impl ExtensionsDialog {
    pub(super) fn offer(&mut self, paths: Vec<PathBuf>) {
        self.files.extend(paths);
        self.problems.clear();
    }

    pub(super) fn say(&mut self, problem: String) {
        self.problems.push(problem);
    }

    /// Goes on to the next file.
    fn next(&mut self) {
        while self.question.is_none() && !self.files.is_empty() {
            let path = self.files.remove(0);
            match Offer::read(&path) {
                Ok(offer) => self.question = Some(Question::Install(Box::new(offer))),
                Err(e) => self.problems.push(t!("extensions.window.could_not_install_file_name_error", file_name = path.file_name().unwrap_or_default().to_string_lossy(), error = e)),
            }
        }
    }
}

/// What it brings along, a line for each kind.
fn contents(ui: &mut Ui, package: &Package) {
    for kind in Kind::ALL {
        let mut names: Vec<_> = package.parts(kind).map(|part| part.name.as_str()).collect();
        let more = names.len().saturating_sub(MOST_NAMES);
        names.truncate(MOST_NAMES);
        if !names.is_empty() {
            let names = names.join(", ");
            let names = if more > 0 { t!("extensions.window.and_more", names = names, count = more) } else { names };
            ui.label(format!("{}: {names}", kind.label()));
        }
    }
}

fn title(package: &Package) -> String {
    format!("{} {}", package.title, package.version).trim_end().to_owned()
}

fn about(ui: &mut Ui, package: &Package) {
    if !package.description.is_empty() {
        ui.label(package.description.as_str());
    }
    if !package.author.is_empty() {
        ui.colored_label(theme::colors().muted, t!("extensions.window.by_author", author = package.author));
    }
    contents(ui, package);
}

/// Returns whether it was clicked, and whether it was turned on or off.
fn row(ui: &mut Ui, extension: &Extension, notes: &[String], selected: bool) -> (bool, bool) {
    let package = &extension.package;
    let title = title(package);
    let colors = theme::colors();
    let fill = if selected { colors.raised } else { Color32::TRANSPARENT };
    let frame = Frame::new().fill(fill).corner_radius(theme::RADIUS).inner_margin(vec2(8.0, 4.0));
    let inside = frame.show(ui, |ui| {
        ui.set_width(ui.available_width());
        let mut on = extension.on;
        let clicked = ui.horizontal(|ui| {
            // The box alone, as the name shows what is in it.
            let response = ui.push_id(&package.name, |ui| check_box(ui, &mut on, "")).inner;
            response.widget_info(|| WidgetInfo::selected(Role::CheckBox, true, on, t!("extensions.window.use_title", title = package.title)));
            response.on_hover_text(if extension.on { t!("extensions.window.turn_off") } else { t!("extensions.window.turn_on") });
            let color = if extension.on { colors.text } else { colors.muted };
            let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), 28.0), Sense::click());
            let mut job = LayoutJob::simple_singleline(title.clone(), TextStyle::Body.resolve(ui.style()), color);
            job.wrap = TextWrapping::truncate_at_width(rect.width());
            let text = ui.painter().layout_job(job);
            ui.painter().galley(pos2(rect.left(), rect.center().y - text.size().y / 2.0), text, color);
            response.widget_info(|| WidgetInfo::selected(Role::Button, true, selected, &title));
            response.clicked()
        });
        if selected {
            about(ui, package);
            for problem in extension.problems.iter().chain(notes) {
                ui.colored_label(colors.error, problem);
            }
            ui.add_space(4.0);
        }
        (clicked.inner, on != extension.on)
    });
    inside.inner
}

impl App {
    /// Turns extensions on and off in the settings. The rest is in their own window.
    pub(in crate::app) fn extension_rows(&mut self, ui: &mut Ui) {
        if self.extensions.list.is_empty() {
            ui.colored_label(theme::colors().muted, t!("extensions.window.none_are_installed"));
        }
        let mut turned = None;
        for extension in &self.extensions.list {
            let mut on = extension.on;
            let response = switch_row(ui, &mut on, &title(&extension.package));
            if response.changed() {
                turned = Some((extension.package.name.clone(), on));
            }
            if !extension.package.description.is_empty() {
                response.on_hover_text(extension.package.description.as_str());
            }
        }
        if let Some((name, on)) = turned {
            self.turn_extension(&name, on);
        }
        ui.add_space(8.0);
        if ui.button(t!("extensions.window.manage_extensions")).on_hover_text(t!("extensions.window.to_add_and_remove_them_and_to")).clicked() {
            self.dialog = Some(Dialog::Extensions(Box::default()));
        }
    }

    pub(in crate::app) fn extensions_dialog(&mut self, ui: &mut Ui, dialog: &mut ExtensionsDialog) -> bool {
        dialog.next();
        match dialog.question.take() {
            Some(question) => {
                let done = match &question {
                    Question::Install(offer) => self.ask_to_install(ui, offer),
                    Question::Remove(name) => self.ask_to_remove(ui, name),
                };
                match done {
                    None => dialog.question = Some(question),
                    Some(done) => {
                        if let Question::Install(offer) = &question {
                            dialog.selected = Some(offer.package.name.clone());
                        }
                        dialog.problems.extend(done.err());
                        ui.ctx().request_repaint();
                    }
                }
                false
            }
            None => self.extension_list(ui, dialog),
        }
    }

    /// Returns what came of it, once there is an answer.
    fn ask_to_install(&mut self, ui: &mut Ui, offer: &Offer) -> Option<Result<(), String>> {
        let package = &offer.package;
        let there = self.extensions.get(&package.name).map(|extension| extension.package.version.clone());
        let (question, action) = match &there {
            None => (t!("extensions.window.install_title", title = title(package)), t!("extensions.window.install")),
            Some(before) => match scripts::compare_versions(before, &package.version) {
                std::cmp::Ordering::Less => (t!("extensions.window.update_title", title = package.title), t!("extensions.window.update")),
                std::cmp::Ordering::Equal => (t!("extensions.window.install_title_again", title = title(package)), t!("extensions.window.install")),
                std::cmp::Ordering::Greater => (t!("extensions.window.go_back_to_an_older_version_of", title = package.title), t!("extensions.window.go_back")),
            },
        };
        let enter = enter_pressed(ui.ctx());
        ui.heading(question);
        ui.add_space(8.0);
        if let Some(before) = there {
            let name = |version: &str| if version.is_empty() { t!("extensions.window.one_without_a_number").to_owned() } else { version.to_owned() };
            ui.label(t!("extensions.window.version_installed_is_installed_and_this_is", installed = name(&before), new = name(&package.version)));
            ui.add_space(4.0);
        }
        about(ui, package);
        if package.parts(Kind::Scripts).next().is_some() {
            ui.add_space(4.0);
            ui.colored_label(theme::colors().muted, t!("extensions.window.only_install_scripts_from_people_that_you"));
        }
        ui.add_space(12.0);
        let (install, cancel) = dialog_buttons(ui, action, enter);
        if install {
            let done = self.install_extension(offer);
            return Some(done.map_err(|e| t!("extensions.window.could_not_install_title_error", title = package.title, error = e)));
        }
        cancel.then_some(Ok(()))
    }

    fn ask_to_remove(&mut self, ui: &mut Ui, name: &str) -> Option<Result<(), String>> {
        let Some(extension) = self.extensions.get(name) else {
            return Some(Ok(()));
        };
        let title = extension.package.title.clone();
        let enter = enter_pressed(ui.ctx());
        ui.heading(t!("extensions.window.remove_title", title = title));
        ui.add_space(8.0);
        ui.label(t!("extensions.window.its_files_and_what_it_remembers_will"));
        ui.add_space(12.0);
        let (remove, cancel) = dialog_buttons(ui, t!("extensions.window.remove"), enter);
        if remove {
            return Some(self.remove_extension(name).map_err(|e| t!("extensions.window.could_not_remove_title_error", title = title, error = e)));
        }
        cancel.then_some(Ok(()))
    }

    fn extension_list(&mut self, ui: &mut Ui, dialog: &mut ExtensionsDialog) -> bool {
        ui.heading(t!("extensions.window.extensions"));
        ui.add_space(8.0);
        let muted = theme::colors().muted;
        let extensions = &self.extensions;
        if extensions.list.is_empty() {
            ui.colored_label(muted, t!("extensions.window.none_are_installed_add_one_from_a"));
        }
        let mut turned = None;
        let height = (ui.ctx().content_rect().height() - 300.0).clamp(80.0, 420.0);
        ScrollArea::vertical().max_height(height).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            for extension in &extensions.list {
                let name = &extension.package.name;
                let selected = dialog.selected.as_ref().is_some_and(|other| other.eq_ignore_ascii_case(name));
                let (clicked, switched) = row(ui, extension, extensions.scripted.notes(name), selected);
                if clicked {
                    dialog.selected = (!selected).then(|| name.clone());
                }
                if switched {
                    turned = Some((name.clone(), !extension.on));
                }
            }
            for (name, problem) in &extensions.broken {
                ui.colored_label(theme::colors().error, format!("{name}: {problem}"));
            }
        });
        for problem in &dialog.problems {
            ui.add_space(4.0);
            ui.colored_label(theme::colors().error, problem.as_str());
        }
        if let Some((name, on)) = turned {
            self.turn_extension(&name, on);
        }

        ui.add_space(12.0);
        let chosen = dialog.selected.as_ref().and_then(|name| self.extensions.get(name));
        let chosen = chosen.map(|extension| (extension.package.name.clone(), extension.folder.clone()));
        let removable = chosen.as_ref().is_some_and(|(_, folder)| installing::can_remove(folder));
        ui.horizontal(|ui| {
            const GAP: f32 = 8.0;
            ui.spacing_mut().item_spacing.x = GAP;
            let size = vec2((ui.available_width() - 3.0 * GAP) / 4.0, 34.0);
            if ui.add_sized(size, Button::new(t!("extensions.window.add"))).clicked() {
                let window = FileDialog::new().set_title(t!("extensions.window.add_extensions")).add_filter(t!("extensions.window.extensions"), &[super::ENDING, "zip"]);
                self.ask_from_dialog(window, Wanted::Files, |app, paths| {
                    if let Some(Dialog::Extensions(dialog)) = &mut app.dialog {
                        dialog.offer(paths);
                    }
                });
            }
            let remove = ui.add_enabled_ui(removable, |ui| ui.add_sized(size, Button::new(t!("extensions.window.remove_2")))).inner;
            let remove = if chosen.is_some() { remove.on_disabled_hover_text(t!("extensions.window.it_was_put_there_by_hand_take")) } else { remove.on_disabled_hover_text(t!("extensions.window.click_one_first")) };
            if let Some((name, _)) = chosen.as_ref().filter(|_| remove.clicked()) {
                dialog.problems.clear();
                dialog.question = Some(Question::Remove(name.clone()));
            }
            if !IS_WEB && ui.add_sized(size, Button::new(t!("extensions.window.open_folder"))).clicked() {
                let folder = chosen.map(|(_, folder)| folder).or_else(|| self.extensions.folder.clone());
                if let Some(folder) = folder {
                    // There is none yet before the first one is installed.
                    let made = disk::fs::create_dir_all(&folder);
                    match made {
                        Ok(()) => self.open_with(&folder, With::Default),
                        Err(e) => dialog.problems.push(e.to_string()),
                    }
                }
            }
            primary_button_sized(ui, t!("common.done"), size).clicked()
        })
        .inner
    }
}
