//! Selecting several files, and what can be done with them together.

use std::path::{Path, PathBuf};

use eframe::egui::{
    self, Align2, CursorIcon, Id, LayerId, Order, Rect, ScrollArea, Stroke, StrokeKind, Ui, WidgetInfo,
    accesskit::Role, vec2,
};
use egui_phosphor::regular as icon;

use super::{
    App, Command, Dialog, FileAction, Item, Kind, Listing, ROW,
    changes::{numbered, outermost, without_ending},
    dialog_buttons, enter_pressed, free_path, name, paint_name,
    theme,
};
use crate::disk;
use crate::platform::IS_WEB;
use crate::{
    app::menu::{Entry, Menu},
    widgets::check_box,
};

/// Names to list in a dialog before the rest is summed up.
const MOST_NAMES: usize = 5;
/// How close to the end of the list something is dragged for it to scroll.
const EDGE: f32 = 24.0;

/// Those of the files that can be opened in tabs.
fn sprites_in(listing: &Listing, paths: &[PathBuf]) -> Vec<PathBuf> {
    let sprites = listing.items.iter().filter(|item| item.kind == Kind::Sprite);
    let sprites: std::collections::HashSet<&Path> = sprites.map(|item| item.path.as_path()).collect();
    paths.iter().filter(|path| sprites.contains(path.as_path())).cloned().collect()
}

/// How something in the list was clicked, to select it.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Click {
    /// Only this one.
    Alone,
    /// This one as well, or not any more.
    Toggle,
    /// All from the one clicked before to this one.
    Range { add: bool },
}

impl Click {
    pub(super) fn new(modifiers: egui::Modifiers) -> Self {
        match modifiers {
            m if m.shift => Self::Range { add: m.command },
            m if m.command => Self::Toggle,
            _ => Self::Alone,
        }
    }
}

/// What to do with everything that is selected.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::app) enum Together {
    Open,
    NewFolder,
    Copy,
    Duplicate,
    CopyPaths,
    Rename,
    Trash,
}

/// New names being typed for several files.
pub(in crate::app) struct RenameSeveral {
    paths: Vec<PathBuf>,
    text: String,
    focused: bool,
    /// What the text leads to.
    pairs: Result<Vec<(PathBuf, PathBuf)>, &'static str>,
}

/// Moving files to a folder, before that is confirmed.
pub(in crate::app) struct MoveFiles {
    paths: Vec<PathBuf>,
    folder: PathBuf,
    stop_asking: bool,
}

/// "hero.png" or "3 items".
fn count(paths: &[PathBuf]) -> String {
    match paths {
        [path] => name(path),
        _ => t!("files.choosing.paths_items", paths = paths.len()),
    }
}

/// The names of the first ones, and how many more there are.
fn name_list(ui: &mut Ui, paths: &[PathBuf]) {
    for path in paths.iter().take(MOST_NAMES) {
        ui.add(egui::Label::new(name(path)).truncate());
    }
    if let more @ 1.. = paths.len().saturating_sub(MOST_NAMES) {
        ui.colored_label(theme::colors().muted, t!("files.choosing.and_more_more", more = more));
    }
}

/// The text on the clipboard for copied files.
fn as_text(paths: &[PathBuf]) -> String {
    let paths: Vec<_> = paths.iter().map(|path| path.display().to_string()).collect();
    paths.join("\n")
}

impl App {
    /// What is selected in the Files section, from top to bottom.
    pub fn selected_files(&self) -> &[PathBuf] {
        &self.files.chosen
    }

    pub(super) fn click_file(&mut self, path: &Path, click: Click, shown: &[&Path]) {
        let files = &mut self.files;
        // A click alone opens it, and what is typed next is for the sprite.
        files.has_keys = click != Click::Alone;
        let place = |path: &Path| shown.iter().position(|other| *other == path);
        match click {
            Click::Alone => files.selected = [path.to_owned()].into(),
            Click::Toggle => {
                if !files.selected.remove(path) {
                    files.selected.insert(path.to_owned());
                }
            }
            Click::Range { add } => {
                let open = self.project.file().and_then(|file| place(file));
                let from = files.anchor.as_deref().and_then(place).or(open);
                let Some(to) = place(path) else {
                    return;
                };
                let from = from.unwrap_or(to);
                if !add {
                    files.selected.clear();
                }
                let range = &shown[from.min(to)..=from.max(to)];
                files.selected.extend(range.iter().map(|path| (*path).to_owned()));
                // The next one starts at the same place.
                files.anchor = Some(shown[from].to_owned());
                return;
            }
        }
        files.anchor = Some(path.to_owned());
    }

    /// Forgets what is not in view any more, so that nothing unseen is changed.
    pub(super) fn tidy_file_selection(&mut self, shown: &[&Path]) {
        let files = &mut self.files;
        files.chosen.clear();
        if !files.selected.is_empty() {
            let chosen = shown.iter().filter(|path| files.selected.contains(**path));
            files.chosen = chosen.map(|path| (*path).to_owned()).collect();
            files.selected = files.chosen.iter().cloned().collect();
        }
    }

    /// The keys are for the files until something else is clicked.
    pub(in crate::app) fn follow_file_keys(&mut self, ctx: &egui::Context, popup_open: bool) {
        if !self.files.has_keys || popup_open || self.dialog.is_some() {
            return;
        }
        let pressed = ctx.input(|i| i.pointer.any_pressed().then(|| i.pointer.interact_pos()).flatten());
        // The bar at the top has the menus, and buttons to undo.
        if pressed.is_some_and(|pos| pos.y > theme::BAR_HEIGHT && !self.files.area.contains(pos)) {
            self.files.has_keys = false;
        }
    }

    /// Whether a command would do anything for the files, if it is for them.
    pub(in crate::app) fn can_run_on_files(&self, command: Command) -> Option<bool> {
        if !self.files.has_keys {
            return None;
        }
        let any = !self.files.chosen.is_empty();
        Some(match command {
            Command::Undo => self.files.history.undo_label().is_some(),
            Command::Redo => self.files.history.redo_label().is_some(),
            Command::Paste => !self.files.copied.is_empty(),
            Command::SelectAll => true,
            Command::Copy | Command::Clear | Command::DeleteLayer | Command::Deselect => any,
            Command::RenameLayer | Command::DuplicateLayer => any,
            // Would be about the artwork, which is not what is selected.
            Command::Cut => false,
            _ => return None,
        })
    }

    /// Runs a command for the files if they have the keys. Any other one is about
    /// the sprite, and so is what comes after it.
    pub(in crate::app) fn run_for_files(&mut self, command: Command) -> bool {
        match self.can_run_on_files(command) {
            Some(true) => {}
            Some(false) => return true,
            None => {
                self.files.has_keys = false;
                return false;
            }
        }
        match command {
            Command::Undo | Command::Redo => self.step_files(command == Command::Undo),
            Command::Paste => self.request_paste_for(command),
            Command::SelectAll => {
                if let Some(Ok(listing)) = &self.files.listing {
                    let shown = listing.visible(&self.files.expanded, &self.files.filter);
                    let shown = shown.iter().map(|index| listing.items[*index].path.clone());
                    self.files.selected = shown.collect();
                }
            }
            Command::Copy => self.run_together(Together::Copy),
            Command::DuplicateLayer => self.run_together(Together::Duplicate),
            Command::RenameLayer => self.run_together(Together::Rename),
            Command::Clear | Command::DeleteLayer => self.run_together(Together::Trash),
            _ => self.files.selected.clear(),
        }
        self.ctx.request_repaint();
        true
    }

    /// Takes what is on the clipboard if files were copied last. Returns whether
    /// it is for them at all.
    pub(in crate::app) fn paste_files(&mut self, text: Option<&str>) -> bool {
        if !self.files.has_keys {
            return false;
        }
        self.pasting = None;
        let copied = as_text(&self.files.copied);
        if !copied.is_empty() && text.is_some_and(|text| text.lines().eq(copied.lines())) {
            let folder = self.paste_folder();
            self.paste_files_into(&folder);
        }
        true
    }

    /// The selected folder, or the one that has what is selected.
    fn paste_folder(&self) -> PathBuf {
        let root = self.files.folder.clone().unwrap_or_default();
        match self.files.chosen.as_slice() {
            [path] if disk::is_dir(path) && !self.files.copied.contains(path) => path.clone(),
            [path, ..] => path.parent().map_or(root, Path::to_owned),
            [] => root,
        }
    }

    pub(super) fn paste_files_into(&mut self, folder: &Path) {
        let copied = self.files.copied.clone();
        self.copy_files(&copied, Some(folder));
    }

    /// Opens a folder in the list, along with those around it.
    pub(super) fn reveal_inside(&mut self, folder: &Path) {
        let root = self.files.folder.clone().unwrap_or_default();
        let around = folder.ancestors().take_while(|folder| *folder != root);
        self.files.expanded.extend(around.map(Path::to_owned));
    }

    pub(super) fn run_together(&mut self, action: Together) {
        let all = self.files.chosen.clone();
        let paths = outermost(&all);
        if paths.is_empty() {
            return;
        }
        match action {
            Together::Open => {
                let sprites = self.sprites_among(&all);
                self.open_files(sprites);
            }
            Together::NewFolder => self.move_to_new_folder(&paths),
            Together::Copy => {
                self.ctx.copy_text(as_text(&paths));
                self.files.copied = paths;
            }
            Together::Duplicate => self.copy_files(&paths, None),
            Together::CopyPaths => self.ctx.copy_text(as_text(&all)),
            Together::Rename => match all.as_slice() {
                [path] => self.start_rename(path.clone()),
                _ => {
                    self.dialog = Some(Dialog::RenameFiles(Box::new(RenameSeveral {
                        paths: all,
                        text: String::new(),
                        focused: false,
                        pairs: Ok(Vec::new()),
                    })));
                }
            },
            Together::Trash => {
                let has_folder = paths.iter().any(|path| disk::is_dir(path));
                self.dialog = Some(Dialog::Trash { paths, has_folder });
            }
        }
    }

    fn sprites_among(&self, paths: &[PathBuf]) -> Vec<PathBuf> {
        match &self.files.listing {
            Some(Ok(listing)) => sprites_in(listing, paths),
            _ => Vec::new(),
        }
    }

    /// The menu of several files.
    pub(super) fn together_menu(&self, listing: &Listing) -> Menu<FileAction> {
        let count = self.files.chosen.len();
        let sprites = listing.items.iter().any(|item| {
            item.kind == Kind::Sprite && self.files.selected.contains(&item.path)
        });
        let mut menu = Menu::default();
        let mut add = |icon, label: &str, enabled, action| {
            menu.add(Entry::new(icon, label, enabled, FileAction::Together(action)));
        };
        add(icon::FOLDER_OPEN, t!("files.choosing.open"), sprites, Together::Open);
        add(icon::FOLDER_PLUS, t!("files.choosing.new_folder_with_selection"), true, Together::NewFolder);
        add(icon::COPY, t!("files.choosing.copy"), true, Together::Copy);
        add(icon::COPY, t!("files.choosing.duplicate"), true, Together::Duplicate);
        add(icon::COPY, t!("files.choosing.copy_paths"), true, Together::CopyPaths);
        add(icon::TEXTBOX, &t!("files.choosing.rename_count_items", count = count), true, Together::Rename);
        add(icon::TRASH, &if IS_WEB { t!("files.choosing.delete_count_items", count = count) } else { t!("files.choosing.move_count_items_to_trash", count = count) }, true, Together::Trash);
        menu
    }

    /// What there is to undo, and whether moving asks first.
    pub(super) fn add_history_entries(&self, menu: &mut Menu<FileAction>) {
        let history = &self.files.history;
        for (what, icon, label, back) in [
            (t!("files.choosing.undo"), icon::ARROW_COUNTER_CLOCKWISE, history.undo_label(), true),
            (t!("files.choosing.redo"), icon::ARROW_CLOCKWISE, history.redo_label(), false),
        ] {
            let text = label.map_or_else(|| what.to_owned(), |label| format!("{what} {label}"));
            menu.add(Entry::new(icon, &text, label.is_some(), FileAction::Step { back }));
        }
        menu.separator();
        let asks = !self.moves_without_asking;
        let entry = Entry::new("", t!("files.choosing.ask_before_moving"), true, FileAction::ToggleAsking);
        menu.add(Entry { checked: Some(asks), ..entry });
    }

    /// Shows where dragged files would go, and moves them when they are let go.
    /// Among the tabs, they are opened instead.
    /// `header` is the row of the open folder.
    pub(super) fn drag_files(&mut self, ui: &mut Ui, header: Rect, area: Rect, listing: &Listing, shown: &[usize]) {
        let Some(paths) = &self.files.dragged else {
            return;
        };
        let Some(pos) = ui.input(|i| i.pointer.interact_pos()) else {
            return;
        };
        let clip = ui.clip_rect();
        let root = self.files.folder.clone().unwrap_or_default();
        let folder = clip.contains(pos).then(|| {
            let place = ((pos.y - area.top()) / ROW).floor();
            let item = (place >= 0.0).then(|| shown.get(place as usize)).flatten();
            match item.map(|index| &listing.items[*index]) {
                Some(Item { kind: Kind::Folder, path, .. }) => path.clone(),
                Some(item) => item.path.parent().map_or(root.clone(), Path::to_owned),
                None => root.clone(),
            }
        });
        let moving = folder.as_ref().and_then(|folder| Self::movable(paths, folder));
        let tab = self.tab_place_at(pos).map(|(place, line)| (sprites_in(listing, &self.files.chosen), place, line));
        let tab = tab.filter(|(sprites, ..)| !sprites.is_empty());

        // Goes on to what is not in view.
        let speed = 600.0 * ui.input(|i| i.stable_dt.min(0.1));
        let near = |edge: f32| clip.x_range().contains(pos.x) && (pos.y - edge).abs() < EDGE;
        let scroll = f32::from(near(clip.top())) - f32::from(near(clip.bottom()));
        if scroll != 0.0 {
            ui.scroll_with_delta(vec2(0.0, scroll * speed));
            ui.ctx().request_repaint();
        }

        if let (Some(folder), Some(_)) = (&folder, &moving) {
            let place = shown.iter().position(|index| listing.items[*index].path == *folder);
            let target = place.map_or(header, |place| {
                Rect::from_min_size(area.min + vec2(0.0, ROW * place as f32), vec2(area.width(), ROW))
            });
            let line = Stroke::new(1.5, theme::colors().accent);
            ui.painter().rect_stroke(target, theme::RADIUS, line, StrokeKind::Inside);
        }
        ui.set_cursor_icon(if moving.is_some() || tab.is_some() { CursorIcon::Grabbing } else { CursorIcon::NotAllowed });
        let painter = ui.ctx().layer_painter(LayerId::new(Order::Tooltip, Id::unique("dragged files")));
        if let Some((_, _, line)) = &tab {
            painter.rect_filled(*line, 1.0, theme::colors().accent);
        }
        let font = egui::FontId::proportional(13.0);
        let text = painter.layout_no_wrap(count(tab.as_ref().map_or(paths, |(sprites, ..)| sprites)), font, theme::colors().on_accent);
        let label = Align2::LEFT_CENTER.anchor_size(pos + vec2(14.0, 14.0), text.size() + vec2(16.0, 10.0));
        painter.rect_filled(label, theme::RADIUS, theme::colors().accent);
        painter.galley(label.min + vec2(8.0, 5.0), text, theme::colors().on_accent);

        if ui.input(|i| i.pointer.any_released()) {
            self.files.dragged = None;
            if let Some((sprites, place, _)) = tab {
                self.open_at(sprites, place);
            } else if let (Some(folder), Some(paths)) = (folder, moving) {
                if self.moves_without_asking {
                    self.move_files(&paths, &folder);
                } else {
                    self.dialog = Some(Dialog::MoveFiles(MoveFiles { paths, folder, stop_asking: false }));
                }
            }
        }
    }

    pub(in crate::app) fn move_files_dialog(&mut self, ui: &mut Ui, about: &mut MoveFiles) -> bool {
        let enter = enter_pressed(ui.ctx());
        let folder = name(&about.folder);
        ui.heading(t!("files.choosing.move_to_folder", folder = folder));
        ui.add_space(8.0);
        name_list(ui, &about.paths);
        let taken = |path: &PathBuf| free_path(&about.folder, &name(path), "") != about.folder.join(name(path));
        if about.paths.iter().any(taken) {
            ui.add_space(4.0);
            ui.label(t!("files.choosing.names_that_are_taken_there_get_a"));
        }
        ui.add_space(8.0);
        check_box(ui, &mut about.stop_asking, t!("files.choosing.dont_ask_again"));
        ui.add_space(12.0);
        let (moves, cancel) = dialog_buttons(ui, t!("files.choosing.move"), enter);
        if moves {
            self.moves_without_asking |= about.stop_asking;
            self.move_files(&about.paths, &about.folder);
        }
        moves || cancel
    }

    pub(in crate::app) fn rename_files_dialog(&mut self, ui: &mut Ui, about: &mut RenameSeveral) -> bool {
        let enter = enter_pressed(ui.ctx());
        ui.heading(t!("files.choosing.rename_paths_items", paths = about.paths.len()));
        ui.add_space(8.0);
        let label = ui.colored_label(theme::colors().muted, t!("files.choosing.new_name")).id;
        let field = egui::TextEdit::singleline(&mut about.text).char_limit(200).desired_width(f32::INFINITY);
        let field = ui.add(field).labelled_by(label);
        if !about.focused {
            field.request_focus();
            about.focused = true;
        }
        let typed = !without_ending(&about.text, &about.paths).is_empty();
        if field.changed() {
            about.pairs = if typed { numbered(&about.paths, &about.text) } else { Ok(Vec::new()) };
        }
        ui.add_space(6.0);
        match &about.pairs {
            Err(e) => {
                ui.label(*e);
            }
            Ok(pairs) if pairs.is_empty() => {
                ui.colored_label(theme::colors().muted, t!("files.choosing.each_one_gets_a_number_and_keeps"));
            }
            Ok(pairs) => {
                const LINE: f32 = 20.0;
                let list = ScrollArea::vertical().max_height(LINE * 8.0).auto_shrink([false, true]);
                ui.spacing_mut().item_spacing.y = 0.0;
                list.show_rows(ui, LINE, pairs.len(), |ui, rows| {
                    for (from, to) in &pairs[rows] {
                        let (rect, line) = ui.allocate_exact_size(vec2(ui.available_width(), LINE), egui::Sense::hover());
                        let (from, to) = (name(from), name(to));
                        line.widget_info(|| WidgetInfo::labeled(Role::Label, true, format!("{from} → {to}")));
                        let (left, right) = rect.split_left_right_at_fraction(0.5);
                        paint_name(ui, left.with_max_x(left.right() - 8.0), &from, theme::colors().muted);
                        paint_name(ui, right, &to, theme::colors().text);
                    }
                });
            }
        }
        ui.add_space(12.0);
        let (rename, cancel) = dialog_buttons(ui, t!("files.choosing.rename"), enter);
        let pairs = about.pairs.as_ref().ok().filter(|pairs| rename && !pairs.is_empty());
        if let Some(pairs) = pairs {
            self.rename_files(pairs.clone());
            return true;
        }
        cancel
    }

    pub(in crate::app) fn trash_dialog(&mut self, ui: &mut Ui, paths: &[PathBuf], has_folder: bool) -> bool {
        let enter = enter_pressed(ui.ctx());
        let button = if IS_WEB { t!("files.choosing.delete") } else { t!("files.choosing.move_to_trash") };
        match (paths.len(), IS_WEB) {
            (1, true) => ui.heading(t!("files.choosing.delete_2")),
            (1, false) => ui.heading(t!("files.choosing.move_to_the_trash")),
            (count, true) => ui.heading(t!("files.choosing.delete_count_items_2", count = count)),
            (count, false) => ui.heading(t!("files.choosing.move_count_items_to_the_trash", count = count)),
        };
        ui.add_space(8.0);
        name_list(ui, paths);
        if has_folder {
            ui.add_space(4.0);
            ui.label(t!("files.choosing.folders_go_with_everything_in_them_also"));
        }
        let unsaved = |path: &PathBuf| self.tabs_inside(path).iter().any(|(id, _)| self.is_changed(*id));
        if paths.iter().any(unsaved) {
            ui.add_space(4.0);
            ui.label(t!("files.choosing.sprites_with_unsaved_changes_stay_open"));
        }
        if IS_WEB {
            ui.add_space(4.0);
            ui.label(t!("files.choosing.browsers_have_no_trash_you_can_undo"));
        }
        ui.add_space(12.0);
        let (discard, cancel) = dialog_buttons(ui, button, enter);
        if discard {
            self.discard_files(paths);
        }
        discard || cancel
    }
}
