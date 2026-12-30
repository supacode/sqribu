//! The window that lists the extensions, to add, turn off and remove them.

use std::path::PathBuf;

use eframe::egui::{
    Button, Color32, Frame, ScrollArea, Sense, TextStyle, Ui, WidgetInfo, accesskit::Role, pos2, text::{LayoutJob, TextWrapping}, vec2,
};

use super::{Extension, Offer, installing, package::{Kind, Package}};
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
                Err(e) => self.problems.push(format!("Could not install {}: {e}", path.file_name().unwrap_or_default().to_string_lossy())),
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
            let more = if more > 0 { format!(" and {more} more") } else { String::new() };
            ui.label(format!("{}: {}{more}", kind.label(), names.join(", ")));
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
        ui.colored_label(theme::colors().muted, format!("By {}", package.author));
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
            response.widget_info(|| WidgetInfo::selected(Role::CheckBox, true, on, format!("Use {}", package.title)));
            response.on_hover_text(if extension.on { "Turn off" } else { "Turn on" });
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
            ui.colored_label(theme::colors().muted, "None are installed.");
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
        if ui.button("Manage Extensions…").on_hover_text("To add and remove them, and to see what is in them").clicked() {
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
            None => (format!("Install {}?", title(package)), "Install"),
            Some(before) => match scripts::compare_versions(before, &package.version) {
                std::cmp::Ordering::Less => (format!("Update {}?", package.title), "Update"),
                std::cmp::Ordering::Equal => (format!("Install {} again?", title(package)), "Install"),
                std::cmp::Ordering::Greater => (format!("Go back to an older version of {}?", package.title), "Go Back"),
            },
        };
        let enter = enter_pressed(ui.ctx());
        ui.heading(question);
        ui.add_space(8.0);
        if let Some(before) = there {
            let name = |version: &str| if version.is_empty() { "one without a number".to_owned() } else { version.to_owned() };
            ui.label(format!("Version {} is installed, and this is {}.", name(&before), name(&package.version)));
            ui.add_space(4.0);
        }
        about(ui, package);
        if package.parts(Kind::Scripts).next().is_some() {
            ui.add_space(4.0);
            ui.colored_label(theme::colors().muted, "Only install scripts from people that you trust.");
        }
        ui.add_space(12.0);
        let (install, cancel) = dialog_buttons(ui, action, enter);
        if install {
            let done = self.install_extension(offer);
            return Some(done.map_err(|e| format!("Could not install {}: {e}", package.title)));
        }
        cancel.then_some(Ok(()))
    }

    fn ask_to_remove(&mut self, ui: &mut Ui, name: &str) -> Option<Result<(), String>> {
        let Some(extension) = self.extensions.get(name) else {
            return Some(Ok(()));
        };
        let title = extension.package.title.clone();
        let enter = enter_pressed(ui.ctx());
        ui.heading(format!("Remove {title}?"));
        ui.add_space(8.0);
        ui.label("Its files and what it remembers will be deleted.");
        ui.add_space(12.0);
        let (remove, cancel) = dialog_buttons(ui, "Remove", enter);
        if remove {
            return Some(self.remove_extension(name).map_err(|e| format!("Could not remove {title}: {e}")));
        }
        cancel.then_some(Ok(()))
    }

    fn extension_list(&mut self, ui: &mut Ui, dialog: &mut ExtensionsDialog) -> bool {
        ui.heading("Extensions");
        ui.add_space(8.0);
        let muted = theme::colors().muted;
        let extensions = &self.extensions;
        if extensions.list.is_empty() {
            ui.colored_label(muted, "None are installed. Add one from a file, or drop it on the window.");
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
            if ui.add_sized(size, Button::new("Add…")).clicked() {
                let picked = rfd::FileDialog::new().set_title("Add extensions").add_filter("Extensions", &[super::ENDING, "zip"]).pick_files();
                dialog.offer(picked.unwrap_or_default());
            }
            let remove = ui.add_enabled_ui(removable, |ui| ui.add_sized(size, Button::new("Remove…"))).inner;
            let remove = if chosen.is_some() { remove.on_disabled_hover_text("It was put there by hand. Take its folder away yourself.") } else { remove.on_disabled_hover_text("Click one first") };
            if let Some((name, _)) = chosen.as_ref().filter(|_| remove.clicked()) {
                dialog.problems.clear();
                dialog.question = Some(Question::Remove(name.clone()));
            }
            if ui.add_sized(size, Button::new("Open Folder")).clicked() {
                let folder = chosen.map(|(_, folder)| folder).or_else(|| self.extensions.folder.clone());
                if let Some(folder) = folder {
                    // There is none yet before the first one is installed.
                    let made = std::fs::create_dir_all(&folder);
                    match made {
                        Ok(()) => self.open_with(&folder, With::Default),
                        Err(e) => dialog.problems.push(e.to_string()),
                    }
                }
            }
            primary_button_sized(ui, "Done", size).clicked()
        })
        .inner
    }
}
