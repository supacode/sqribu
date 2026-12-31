//! The open folder: a list of the sprites, images and palettes in it.
//!
//! Any folder will do, and nothing is added to it. It is read again whenever
//! the window comes back to the front, as other programs may have changed it.

use std::{
    collections::{HashMap, HashSet},
    io::{self, Write as _},
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::{Receiver, TryRecvError, channel},
    },
};
use crate::platform::IS_WEB;
use crate::{background, disk};

use eframe::egui::{
    self, Align2, Color32, Context, CornerRadius, FontId, Id, Key, Popup, Rect, Response, Sense, Stroke, Ui, Vec2,
    WidgetInfo, accesskit::Role, pos2, text::LayoutJob, text::TextWrapping, vec2,
};
use egui_phosphor::regular as icon;
use serde::{Deserialize, Serialize};
use sprite_core::{Sprite, encode_aseprite};

use super::{
    App, Command, Dialog, Section, dialog_buttons, enter_pressed,
    menu::{Entry, Menu},
    menus::{self, Opening},
    open_with::With,
    recent, second_view::Views, theme,
};
use crate::{shown, widgets::{checker, clicked_twice, icon_button, paint_folder, paint_icon, primary_button}};

mod changes;
mod choosing;
mod colors;
mod listing;
mod pictures;
mod thumbs;
mod trash;
pub(super) use colors::FolderColors;
use changes::History;
use choosing::{Click, Together};
pub(super) use choosing::{MoveFiles, RenameSeveral};
use colors::FolderColor;
use listing::{Item, Kind, Listing};
use thumbs::{Thumb, Thumbs};

const ROW: f32 = 32.0;
const THUMB: f32 = 24.0;
/// How much further right things inside of a folder are.
const INDENT: f32 = 14.0;
const CARET: f32 = 16.0;
/// How much of its color is behind a folder, and behind what is in it.
const TINT: f32 = 0.2;
const TINT_INSIDE: f32 = 0.11;

/// Reading a folder in the background.
struct Reading {
    cancelled: Arc<AtomicBool>,
    done: Receiver<io::Result<Option<Listing>>>,
}

impl Drop for Reading {
    fn drop(&mut self) {
        self.cancelled.store(true, Ordering::Relaxed);
    }
}

/// A new name being typed.
struct Rename {
    path: PathBuf,
    /// Without the extension, which stays.
    text: String,
    focused: bool,
}

pub(super) struct Files {
    folder: Option<PathBuf>,
    /// The folders that show what is in them.
    expanded: HashSet<PathBuf>,
    /// One to open with all that are in it, once the list is not being drawn.
    expanding: Option<PathBuf>,
    /// Whether to bring the file of the showing sprite into view, once the list
    /// has it.
    revealing: bool,
    filter: String,
    listing: Option<Result<Listing, String>>,
    reading: Option<Reading>,
    thumbs: Thumbs,
    /// The files on the start page.
    looked: pictures::Looked,
    rename: Option<Rename>,
    /// Something just made, to be named as soon as it is in the list.
    made: Option<PathBuf>,
    /// Whether the window was in front.
    in_front: bool,
    /// What is selected, and the same from top to bottom, as it was last shown.
    selected: HashSet<PathBuf>,
    chosen: Vec<PathBuf>,
    /// Where selecting a range starts.
    anchor: Option<PathBuf>,
    /// To be selected once they are in the list.
    arriving: Vec<PathBuf>,
    /// Whether keys such as those to copy and undo are for the files.
    pub(super) has_keys: bool,
    /// Where the section is.
    area: Rect,
    /// To be pasted.
    copied: Vec<PathBuf>,
    dragged: Option<Vec<PathBuf>>,
    history: History,
    /// Moves something to the trash. Returns where it is now, if that is known.
    discard: fn(&Path) -> io::Result<Option<PathBuf>>,
}

impl Default for Files {
    fn default() -> Self {
        Self {
            folder: None,
            expanded: HashSet::new(),
            expanding: None,
            revealing: false,
            filter: String::new(),
            listing: None,
            reading: None,
            thumbs: Thumbs::default(),
            looked: Default::default(),
            rename: None,
            made: None,
            in_front: true,
            selected: HashSet::new(),
            chosen: Vec::new(),
            anchor: None,
            arriving: Vec::new(),
            has_keys: false,
            area: Rect::NOTHING,
            copied: Vec::new(),
            dragged: None,
            history: History::default(),
            discard: trash::discard,
        }
    }
}

impl Files {
    /// Has the pictures of files made again, for another window profile.
    pub(super) fn forget_pictures(&mut self) {
        self.thumbs.forget();
    }

    /// Has the start page look at its files again.
    #[cfg(target_arch = "wasm32")]
    pub(super) fn forget_looked(&mut self) {
        self.looked.forget();
    }

    pub(super) fn folder(&self) -> Option<&Path> {
        self.folder.as_deref()
    }

    pub(super) fn is_dragging(&self) -> bool {
        self.dragged.is_some()
    }

    pub(super) fn end_drag(&mut self) {
        self.dragged = None;
    }

    /// Has the list open the folders around the file of the showing sprite and
    /// scroll to it. If the list is hidden, it does so when it is shown.
    pub(super) fn reveal_showing(&mut self) {
        self.revealing = true;
    }

    /// Something else was copied since.
    pub(super) fn forget_copied(&mut self) {
        self.copied.clear();
    }

    /// Opens the folder that was asked for along with those inside of it, at any
    /// depth.
    fn expand_all(&mut self) {
        if let Some(Ok(listing)) = &self.listing
            && let Some(path) = self.expanding.take()
        {
            let folders = listing.items.iter().filter(|item| item.kind == Kind::Folder);
            let inside = folders.filter(|item| item.path.starts_with(&path));
            self.expanded.extend(inside.map(|item| item.path.clone()));
        }
    }

    /// Whether folders are open that can be closed. A filter looks into all.
    fn can_collapse(&self) -> bool {
        !self.expanded.is_empty() && self.filter.trim().is_empty()
    }
}

/// What to bring back in the next run.
#[derive(Clone, Default, Serialize, Deserialize)]
pub(super) struct Session {
    folder: Option<PathBuf>,
    expanded: Vec<PathBuf>,
    tabs: Vec<PathBuf>,
    /// The one of them that is a preview.
    #[serde(default)]
    preview: Option<PathBuf>,
    active: Option<PathBuf>,
    /// Of tabs that have several.
    #[serde(default)]
    views: Vec<(PathBuf, Views)>,
}

impl Session {
    pub(super) fn folder(&self) -> Option<&Path> {
        self.folder.as_deref()
    }

    /// All that is needed to go on.
    #[cfg(target_arch = "wasm32")]
    pub(super) fn paths(&self) -> Vec<PathBuf> {
        self.folder.iter().chain(&self.tabs).cloned().collect()
    }
}

/// What was chosen for something in the list.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum FileAction {
    /// In a tab that stays.
    Open(PathBuf),
    /// In the tab for looking at files.
    Preview(PathBuf),
    UsePalette(PathBuf),
    Toggle(PathBuf),
    /// Opens a folder and all that are in it.
    ExpandAll(PathBuf),
    /// Closes them again.
    CollapseInside(PathBuf),
    /// Gives a folder a color, or takes it away.
    Color(PathBuf, Option<FolderColor>),
    /// Closes all folders in the list.
    CollapseAll,
    /// In a folder.
    NewSprite(PathBuf),
    NewFolder(PathBuf),
    Rename(PathBuf),
    Trash(PathBuf),
    CopyPath(PathBuf),
    Reveal(PathBuf),
    OpenWith(PathBuf, With),
    Refresh,
    /// Something for all that are selected.
    Together(Together),
    PasteInto(PathBuf),
    /// Undoes or redoes what was done to files.
    Step { back: bool },
    /// Whether to ask before moving what was dragged.
    ToggleAsking,
    Run(Command),
}

/// The last part of a path.
pub(super) fn name(path: &Path) -> String {
    let name = path.file_name().unwrap_or(path.as_os_str());
    name.to_string_lossy().into_owned()
}

/// Like [`Path::join`], but adds nothing for an empty path.
pub(super) fn join(folder: &Path, rest: &Path) -> PathBuf {
    if rest.as_os_str().is_empty() { folder.to_owned() } else { folder.join(rest) }
}

/// A name in the folder that is still free: "Name", "Name 2" and so on.
fn free_path(folder: &Path, name: &str, extension: &str) -> PathBuf {
    let numbered = (2..).map(|n| format!("{name} {n}{extension}"));
    std::iter::once(format!("{name}{extension}"))
        .chain(numbered)
        .map(|name| folder.join(name))
        .find(|path| disk::fs::symlink_metadata(path).is_err())
        .unwrap_or_default()
}

/// The extension with its dot, if it is a file that has one.
fn ending(path: &Path) -> String {
    let extension = path.extension().filter(|_| !disk::is_dir(path));
    extension.map_or_else(String::new, |e| format!(".{}", e.to_string_lossy()))
}

/// What is wrong with a name for a file or folder.
fn check_name(name: &str) -> Result<(), &'static str> {
    if name.starts_with('.') {
        return Err(t!("files.hidden_names"));
    }
    // Not allowed on Windows, where the project may go one day.
    if name.contains(['/', '\\', ':', '*', '?', '"', '<', '>', '|']) || name.contains(char::is_control) {
        return Err(t!("files.name_not_allowed"));
    }
    Ok(())
}

impl App {
    /// The folder shown in the Files section.
    pub fn folder(&self) -> Option<&Path> {
        self.files.folder()
    }

    /// Shows what is in a folder, instead of the one before.
    pub fn open_folder(&mut self, path: PathBuf) {
        let path = disk::absolute(&path);
        if let Err(e) = disk::fs::read_dir(&path) {
            if e.kind() == io::ErrorKind::NotFound {
                self.recent.forget(&path);
            }
            return self.fail(key!("could_not.open"), &path, &e.to_string());
        }
        self.recent.add_folder(&path);
        self.layout.set_open(Section::Files, true);
        if self.files.folder() != Some(&path) {
            self.show_folder(path);
        }
    }

    fn show_folder(&mut self, path: PathBuf) {
        self.files = Files {
            folder: Some(path),
            revealing: true,
            in_front: self.files.in_front,
            discard: self.files.discard,
            ..Files::default()
        };
        self.read_folder();
    }

    /// The tabs stay.
    pub(super) fn close_folder(&mut self) {
        self.files = Files {
            in_front: self.files.in_front,
            discard: self.files.discard,
            ..Files::default()
        };
        self.layout.set_open(Section::Files, false);
        // Nor does the one from before come back in the next run.
        (self.left, self.files_wait) = (None, false);
    }

    /// Reads the folder again. The list stays as it is until that is done.
    fn read_folder(&mut self) {
        let Some(folder) = self.files.folder.clone() else {
            return;
        };
        let cancelled = Arc::new(AtomicBool::new(false));
        let (sender, done) = channel();
        self.files.reading = Some(Reading { cancelled: cancelled.clone(), done });
        let ctx = self.ctx.clone();
        background::start(move || {
            // Nobody may be waiting for it any more.
            let _ = sender.send(Listing::read(&folder, &cancelled));
            ctx.request_repaint();
        });
    }

    /// Finds out what other programs have done to the files.
    fn look_again(&mut self) {
        let look = |app: &mut Self| {
            app.read_folder();
            app.looked_outside = None;
            app.files.looked.forget();
        };
        #[cfg(not(target_arch = "wasm32"))]
        look(self);
        #[cfg(target_arch = "wasm32")]
        disk::look(look);
    }

    /// Has the list include a file that was just written.
    pub(super) fn wrote(&mut self, path: &Path) {
        if self.files.folder().is_some_and(|folder| path.starts_with(folder)) {
            self.read_folder();
        }
    }

    /// Takes in what was done in the background, and looks for changes when the
    /// window comes to the front.
    pub(super) fn follow_files(&mut self, ctx: &Context) {
        let in_front = ctx.input(|i| i.focused);
        if in_front && !std::mem::replace(&mut self.files.in_front, in_front) {
            self.other_apps.forget();
            self.look_again();
        }
        self.files.in_front = in_front;
        self.files.thumbs.update(ctx);
        let Some(reading) = &self.files.reading else {
            return;
        };
        let listing = match reading.done.try_recv() {
            Ok(Ok(Some(listing))) => Ok(listing),
            Ok(Err(e)) => Err(e.to_string()),
            Err(TryRecvError::Empty) => return,
            Ok(Ok(None)) | Err(TryRecvError::Disconnected) => {
                self.files.reading = None;
                return;
            }
        };
        self.files.reading = None;
        if let Some(path) = self.files.made.take()
            && let Ok(listing) = &listing
            && listing.items.iter().any(|item| item.path == path)
        {
            self.start_rename(path);
        }
        let arriving = std::mem::take(&mut self.files.arriving);
        if !arriving.is_empty() {
            self.files.anchor = arriving.first().cloned();
            self.files.selected = arriving.into_iter().collect();
        }
        self.files.listing = Some(listing);
    }

    pub(super) fn session(&self) -> Session {
        // Without a folder, the app starts empty.
        let Some(folder) = self.files.folder.clone() else {
            return self.left.clone().unwrap_or_default();
        };
        let tabs = (0..self.project_count()).filter_map(|i| self.project_at(i).path.clone());
        let views = (0..self.project_count()).filter_map(|i| {
            let project = self.project_at(i);
            Some((project.path.clone()?, project.views_to_keep()?))
        });
        // The settings are text, so other names cannot be in there.
        let is_text = |path: &PathBuf| path.to_str().is_some();
        Session {
            folder: Some(folder).filter(is_text),
            expanded: self.files.expanded.iter().filter(|p| is_text(p)).cloned().collect(),
            tabs: tabs.filter(is_text).collect(),
            preview: self.preview_tab().and_then(|i| self.project_at(i).path.clone()).filter(is_text),
            active: self.project.path.clone().filter(is_text),
            views: views.filter(|(path, _)| is_text(path)).collect(),
        }
    }

    /// Goes on where the last run ended, as far as it is still there.
    pub(super) fn restore_folder(&mut self, session: Session) {
        let Some(folder) = session.folder.filter(|folder| disk::is_dir(&folder)) else {
            return;
        };
        self.show_folder(folder);
        self.files.expanded = session.expanded.into_iter().collect();
        for path in session.tabs {
            if !disk::is_file(&path) {
                continue;
            }
            if session.preview.as_ref() == Some(&path) {
                self.preview(path);
            } else {
                self.open(path);
            }
        }
        for (path, views) in session.views {
            if let Some(tab) = self.tab_of(&path) {
                self.select_project(tab);
                self.project.restore_views(views);
            }
        }
        if let Some(tab) = session.active.and_then(|path| self.tab_of(&path)) {
            self.select_project(tab);
        }
    }

    /// Says what the app was started with. For a file to work on, the folder of the last
    /// run stays closed. Has to come before [`App::restore`].
    #[cfg(not(target_arch = "wasm32"))]
    pub fn expect(&mut self, given: &[PathBuf]) {
        self.has_given = given.iter().any(|path| super::dropping::is_to_edit(path));
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(super) fn leave_folder(&mut self, session: Session) {
        if session.folder().is_some_and(disk::is_dir) {
            self.files_wait = self.layout.is_open(Section::Files);
            self.layout.set_open(Section::Files, false);
            self.left = Some(session);
        }
    }

    /// The folder of the last run, as long as it waits to be opened again.
    pub(super) fn left_folder(&self) -> Option<&Path> {
        self.left.as_ref().filter(|_| self.files.folder().is_none())?.folder()
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(super) fn open_left(&mut self) {
        // The sections can't change while they are being shown.
        self.answers.push(Box::new(Self::take_up));
        self.ctx.request_repaint();
    }

    /// Goes on with what the last run has left.
    pub(super) fn take_up(&mut self) {
        let Some(left) = self.left.take_if(|left| left.folder().is_some_and(disk::is_dir)) else {
            return;
        };
        if self.files.folder().is_none() {
            // Opening the tabs changes the order.
            let recent = self.recent.clone();
            self.restore_folder(left);
            self.recent = recent;
            if self.files_wait {
                self.layout.set_open(Section::Files, true);
            }
        }
        self.files_wait = false;
    }

    /// The layout for the next run, which has the folder again.
    pub(super) fn layout_to_keep(&self) -> super::layout::Layout {
        let mut layout = self.layout.clone();
        if self.files_wait && self.left_folder().is_some() {
            layout.set_open(Section::Files, true);
        }
        layout
    }

    pub(super) fn run_on_file(&mut self, action: FileAction) {
        match action {
            FileAction::Open(path) => self.open_files(vec![path]),
            FileAction::Preview(path) => self.open_later(path, true),
            FileAction::UsePalette(path) => self.load_palette(&path),
            FileAction::Toggle(path) => {
                if !self.files.expanded.remove(&path) {
                    self.files.expanded.insert(path);
                }
            }
            FileAction::NewSprite(folder) => self.ask_for_new_sprite(Some(folder)),
            FileAction::NewFolder(folder) => {
                let path = free_path(&folder, t!("files.new_folder"), "");
                match disk::fs::create_dir(&path) {
                    Ok(()) => self.name_new(path),
                    Err(e) => self.fail(key!("could_not.make"), &path, &e.to_string()),
                }
            }
            FileAction::Rename(path) => self.start_rename(path),
            FileAction::Trash(path) => {
                let has_folder = disk::is_dir(&path);
                self.dialog = Some(Dialog::Trash { paths: vec![path], has_folder });
            }
            FileAction::CopyPath(path) => self.ctx.copy_text(path.display().to_string()),
            FileAction::Reveal(path) => {
                if let Err(e) = menus::reveal(&path) {
                    self.fail(key!("could_not.show"), &path, &e.to_string());
                }
            }
            FileAction::OpenWith(path, with) => self.open_with(&path, with),
            FileAction::ExpandAll(path) => self.files.expanding = Some(path),
            FileAction::CollapseInside(path) => {
                self.files.expanded.retain(|folder| !folder.starts_with(&path));
            }
            FileAction::Color(path, color) => self.folder_colors.set(path, color),
            FileAction::CollapseAll => self.files.expanded.clear(),
            FileAction::Refresh => self.look_again(),
            FileAction::Together(action) => self.run_together(action),
            FileAction::PasteInto(folder) => self.paste_files_into(&folder),
            FileAction::Step { back } => self.step_files(back),
            FileAction::ToggleAsking => self.moves_without_asking = !self.moves_without_asking,
            FileAction::Run(command) => self.command = Some(command),
        }
        self.ctx.request_repaint();
    }

    /// Saves a new sprite in the folder and opens it.
    pub(super) fn new_file(&mut self, folder: &Path, sprite: &Sprite) {
        let path = free_path(folder, t!("files.untitled"), ".aseprite");
        let written = disk::fs::File::create_new(&path)
            .and_then(|mut file| file.write_all(&encode_aseprite(sprite)));
        if let Err(e) = written {
            return self.fail(key!("could_not.make"), &path, &e.to_string());
        }
        self.open(path.clone());
        self.name_new(path);
    }

    /// Lets something new be named once it is in the list.
    fn name_new(&mut self, path: PathBuf) {
        self.files.filter.clear();
        // Has to be on screen for that.
        if let Some(parent) = path.parent() {
            self.reveal_inside(parent);
        }
        self.files.made = Some(path);
        self.read_folder();
    }

    fn start_rename(&mut self, path: PathBuf) {
        let mut text = name(&path);
        text.truncate(text.len() - ending(&path).len());
        self.files.rename = Some(Rename { path, text, focused: false });
    }

    /// What is above the list: a filter, and buttons for something new.
    pub(super) fn files_buttons(&mut self, ui: &mut Ui) {
        let Some(folder) = self.files.folder.clone() else {
            return;
        };
        ui.add_space(6.0);
        let width = ui.available_width() - 3.0 * 30.0 - 6.0;
        let field = egui::TextEdit::singleline(&mut self.files.filter)
            .id(Id::unique("filter files"))
            .hint_text(t!("files.filter"));
        let field = ui.add_sized(vec2(width, 26.0), field);
        field.widget_info(|| WidgetInfo::labeled(Role::TextInput, true, t!("files.filter_files")));
        if field.has_focus() && ui.input(|i| i.key_pressed(Key::Escape)) {
            self.files.filter.clear();
        }
        ui.add_space(6.0);
        if icon_button(ui, icon::FILE_PLUS, t!("files.new_sprite.in_folder"), "", true).clicked() {
            self.run_on_file(FileAction::NewSprite(folder.clone()));
        }
        if icon_button(ui, icon::FOLDER_PLUS, t!("files.new_folder.title"), "", true).clicked() {
            self.run_on_file(FileAction::NewFolder(folder));
        }
        let can = self.files.can_collapse();
        if icon_button(ui, icon::ARROWS_IN_LINE_VERTICAL, t!("files.collapse_all_folders"), "", can).clicked() {
            self.run_on_file(FileAction::CollapseAll);
        }
    }

    pub(super) fn files_section(&mut self, ui: &mut Ui) {
        let Some(folder) = self.files.folder.clone() else {
            return self.no_folder(ui);
        };
        ui.spacing_mut().item_spacing.y = 0.0;
        self.files.area = ui.clip_rect();
        let header = self.folder_row(ui, &folder);
        // Taken out, as showing it needs the rest of the app.
        let listing = self.files.listing.take();
        let muted = theme::colors().muted;
        match &listing {
            None => {
                ui.add_space(6.0);
                ui.colored_label(muted, t!("files.reading_folder"));
            }
            Some(Err(e)) => {
                ui.add_space(6.0);
                ui.colored_label(muted, t!("files.folder_not_read", error = e));
            }
            Some(Ok(listing)) => {
                let revealed = self.reveal_file(listing);
                self.file_rows(ui, header, listing, revealed.as_deref());
                if listing.partial {
                    ui.add_space(6.0);
                    ui.colored_label(muted, t!("files.too_many_files"));
                }
            }
        }
        self.files.listing = listing;
        self.files.expand_all();
    }

    /// Opens the folders around the file of the showing sprite, if that was asked
    /// for. Returns where it is.
    fn reveal_file(&mut self, listing: &Listing) -> Option<PathBuf> {
        if !self.files.revealing {
            return None;
        }
        let file = self.project.file().and_then(|file| {
            let has = |path: &Path| listing.items.iter().any(|item| item.path == path);
            if has(file) {
                return Some(file.clone());
            }
            // The same place may have been written in another way.
            let root = self.files.folder()?;
            let rest = disk::fs::canonicalize(file).ok()?;
            let path = root.join(rest.strip_prefix(disk::fs::canonicalize(root).ok()?).ok()?);
            has(&path).then_some(path)
        });
        // One that was just saved may only be in the list after reading it again.
        self.files.revealing = file.is_none() && self.files.reading.is_some();
        let file = file?;
        if let Some(parent) = file.parent() {
            self.reveal_inside(parent);
        }
        let shown = listing.visible(&self.files.expanded, &self.files.filter);
        if !shown.iter().any(|index| listing.items[*index].path == file) {
            self.files.filter.clear();
        }
        Some(file)
    }

    fn no_folder(&mut self, ui: &mut Ui) {
        ui.colored_label(theme::colors().muted, t!("files.no_folder"));
        if primary_button(ui, Command::OpenFolder.label()).clicked() {
            self.command = Some(Command::OpenFolder);
        }
        ui.add_space(4.0);
        let names = recent::names(self.recent.folders());
        for (place, name) in names.iter().enumerate() {
            let (rect, row) = ui.allocate_exact_size(vec2(ui.available_width(), 28.0), Sense::click());
            row.widget_info(|| WidgetInfo::labeled(Role::Button, true, name));
            paint_row(ui, rect, &row, false);
            let left = Rect::from_min_size(rect.min + vec2(4.0, 0.0), vec2(20.0, rect.height()));
            paint_icon(ui.painter(), left, icon::FOLDER, 16.0, theme::colors().muted);
            paint_name(ui, rect.with_min_x(left.right() + 6.0), name, theme::colors().text);
            if row.clicked() {
                self.command = Some(Command::OpenRecentFolder(place));
            }
        }
    }

    /// The open folder itself.
    fn folder_row(&mut self, ui: &mut Ui, folder: &Path) -> Rect {
        let (rect, row) = ui.allocate_exact_size(vec2(ui.available_width(), 28.0), Sense::click());
        let name = name(folder);
        let label = t!("files.folder_label", name = name);
        row.widget_info(|| WidgetInfo::labeled(Role::Button, true, &label));
        paint_row(ui, rect, &row, false);
        let color = theme::colors().text;
        let font = theme::semibold(13.0);
        let arrow = Rect::from_center_size(rect.right_center() - vec2(12.0, 0.0), Vec2::splat(16.0));
        let text = Rect::from_min_max(rect.min + vec2(4.0, 0.0), pos2(arrow.left(), rect.bottom()));
        let clip = ui.painter().with_clip_rect(text);
        clip.text(text.left_center(), Align2::LEFT_CENTER, name, font, color);
        paint_icon(ui.painter(), arrow, icon::CARET_DOWN, 12.0, theme::colors().muted);

        let mut menu = Menu::default();
        let (new_sprite, new_folder) = new_entries(folder);
        menu.add(new_sprite);
        menu.add(new_folder);
        menu.separator();
        add_place_entries(&mut menu, folder);
        let filtered = !self.files.filter.trim().is_empty();
        menu.add(expand_entry(folder, !filtered));
        let can = self.files.can_collapse();
        menu.add(Entry::new(icon::ARROWS_IN_LINE_VERTICAL, t!("files.collapse_all_folders.menu"), can, FileAction::CollapseAll));
        menu.add(Entry::new(icon::ARROWS_CLOCKWISE, t!("files.refresh"), true, FileAction::Refresh));
        menu.separator();
        menu.add(paste_entry(folder, !self.files.copied.is_empty()));
        self.add_history_entries(&mut menu);
        menu.separator();
        for command in [Command::OpenFolder, Command::CloseFolder] {
            menu.add(self.entry(command).map(FileAction::Run));
        }
        // It is all about the folder, whichever button was used.
        let opens = row.clicked() || row.secondary_clicked();
        self.show_file_menu(Popup::menu(&row), opens, menu);
        row.on_hover_text(folder.display().to_string());
        rect
    }

    fn show_file_menu(&mut self, popup: Popup<'_>, opens: bool, menu: Menu<FileAction>) {
        if self.has_system_menus() {
            if opens {
                self.open_system_menu(Opening::File(menu), None);
            }
            return;
        }
        if let Some(action) = popup.show(|ui| menu.show(ui)).and_then(|chosen| chosen.inner) {
            self.run_on_file(action);
        }
    }

    /// Scrolls to the one that is `revealed`.
    fn file_rows(&mut self, ui: &mut Ui, header: Rect, listing: &Listing, revealed: Option<&Path>) {
        let shown = listing.visible(&self.files.expanded, &self.files.filter);
        let paths: Vec<&Path> = shown.iter().map(|index| listing.items[*index].path.as_path()).collect();
        self.tidy_file_selection(&paths);
        if shown.is_empty() {
            ui.add_space(6.0);
            let text = if listing.items.is_empty() {
                t!("files.folder_empty")
            } else {
                t!("files.nothing_found")
            };
            ui.colored_label(theme::colors().muted, text);
            self.files.rename = None;
            return;
        }
        // The files with a tab, and whether they have unsaved changes.
        let tabs = (0..self.project_count()).map(|index| self.project_at(index));
        let tabs = tabs.filter_map(|p| Some((p.file()?.clone(), p.doc.is_modified())));
        let tabs: HashMap<PathBuf, bool> = tabs.collect();

        let size = vec2(ui.available_width(), ROW * shown.len() as f32);
        let (_, area) = ui.allocate_space(size);
        let row_at = |place: usize| {
            let corner = area.min + vec2(0.0, ROW * place as f32);
            Rect::from_min_size(corner, vec2(area.width(), ROW))
        };
        // Brings what is being named into view.
        let renamed = self.files.rename.as_ref();
        let renamed = renamed.and_then(|rename| {
            shown.iter().position(|index| listing.items[*index].path == rename.path)
        });
        match (&self.files.rename, renamed) {
            (Some(rename), Some(place)) if !rename.focused => {
                ui.scroll_to_rect(row_at(place), None);
            }
            (Some(_), None) => self.files.rename = None,
            _ => {}
        }

        // Folders may have thousands of files, so only what is seen is drawn.
        let clip = ui.clip_rect();
        // Rows that can be seen stay where they are, as they may just be clicked.
        let revealed = revealed.and_then(|file| paths.iter().position(|path| *path == file));
        if let Some(row) = revealed.map(row_at).filter(|row| !clip.y_range().contains(row.center().y)) {
            ui.scroll_to_rect(row, Some(egui::Align::Center));
        }
        let first = ((clip.top() - area.top()) / ROW).floor().max(0.0) as usize;
        let end = ((clip.bottom() - area.top()) / ROW).ceil().max(0.0) as usize;
        let end = end.min(shown.len());
        let lines = listing.lines(&shown);
        let root = self.files.folder.clone().unwrap_or_default();
        let mut on_screen = HashSet::new();
        let mut clicked = None;
        for place in 0..shown.len() {
            // The field for a name stays, or it would lose what was typed.
            if (first..end).contains(&place) || Some(place) == renamed {
                let item = &listing.items[shown[place]];
                on_screen.insert(item.path.as_path());
                let color = |colors: &FolderColors, place: Option<usize>| {
                    colors.of(&listing.items[*shown.get(place?)?].path, &root)
                };
                // Round where the color starts and ends.
                let round = |place| match color(&self.folder_colors, place) {
                    Some(_) => 0,
                    None => theme::RADIUS,
                };
                let (top, bottom) = (round(place.checked_sub(1)), round(Some(place + 1)));
                let look = Look {
                    color: color(&self.folder_colors, Some(place)),
                    corners: CornerRadius { nw: top, ne: top, sw: bottom, se: bottom },
                    lines: lines[place],
                };
                let click = self.file_row(ui, row_at(place), item, look, tabs.get(&item.path).copied(), listing);
                clicked = click.map(|click| (paths[place], click)).or(clicked);
            }
        }
        self.files.thumbs.tidy(&on_screen);
        if let Some((path, click)) = clicked {
            self.click_file(path, click, &paths);
        }
        // Clicking below all of them selects none.
        let below = area.with_min_y(area.bottom()).with_max_y(clip.bottom());
        if below.is_positive() && ui.interact(below, Id::unique("below the files"), Sense::click()).clicked() {
            self.files.selected.clear();
        }
        self.drag_files(ui, header, area, listing, &shown);
    }

    /// `tab` is whether it has unsaved changes, if it is open. Returns how it was
    /// clicked.
    fn file_row(
        &mut self,
        ui: &mut Ui,
        rect: Rect,
        item: &Item,
        look: Look,
        tab: Option<bool>,
        listing: &Listing,
    ) -> Option<Click> {
        let colors = theme::colors();
        let row = ui.interact(rect, Id::unique(("file", &item.path)), Sense::click_and_drag());
        let is_folder = item.kind == Kind::Folder;
        let showing = tab.is_some() && self.project.file() == Some(&item.path);
        let selected = self.files.selected.contains(&item.path);
        row.widget_info(|| WidgetInfo::selected(Role::TreeItem, true, selected || showing, &item.name));
        paint_row(ui, rect, &row, selected || showing);
        if let Some((color, own)) = look.color {
            let tint = color.color().gamma_multiply(if own { TINT } else { TINT_INSIDE });
            ui.painter().rect_filled(rect, look.corners, tint);
        }
        // In gray, as above, while the keys are for something else.
        if selected && self.files.has_keys {
            ui.painter().rect_filled(rect, theme::RADIUS, theme::colors().accent.gamma_multiply(0.4));
        }
        paint_lines(ui, rect, item, look.lines);

        let mut left = rect.left() + INDENT * item.depth as f32;
        let expanded = self.files.expanded.contains(&item.path) || !self.files.filter.trim().is_empty();
        if is_folder {
            let caret = Rect::from_min_size(pos2(left, rect.top()), vec2(CARET, ROW));
            let icon = if expanded { icon::CARET_DOWN } else { icon::CARET_RIGHT };
            paint_icon(ui.painter(), caret, icon, 12.0, colors.muted);
        }
        left += CARET;
        let picture = Rect::from_center_size(
            pos2(left + THUMB / 2.0, rect.center().y),
            Vec2::splat(THUMB),
        );
        if is_folder {
            if let Some((color, _)) = look.color {
                paint_folder(ui.painter(), picture, 18.0, expanded, color.color());
            } else {
                let icon = if expanded { icon::FOLDER_OPEN } else { icon::FOLDER };
                paint_icon(ui.painter(), picture, icon, 18.0, colors.muted);
            }
        } else {
            self.paint_thumb(ui, picture, item);
        }

        let mut text = rect.with_min_x(picture.right() + 8.0);
        text.max.x -= 6.0;
        if tab == Some(true) {
            let center = pos2(text.right() - 4.0, rect.center().y);
            ui.painter().circle_filled(center, 3.5, theme::colors().accent);
            text.max.x -= 14.0;
        }
        if self.files.rename.as_ref().is_some_and(|rename| rename.path == item.path) {
            self.file_name_field(ui, text);
            return None;
        }
        paint_name(ui, text, &item.name, colors.text);

        let path = item.path.clone();
        let main = match item.kind {
            Kind::Folder => FileAction::Toggle(path),
            Kind::Sprite => FileAction::Preview(path),
            Kind::Palette => FileAction::UsePalette(path),
        };
        let click = row.clicked().then(|| Click::new(ui.input(|i| i.modifiers)));
        if click == Some(Click::Alone) {
            // The first click has opened it already.
            let keep = item.kind == Kind::Sprite && clicked_twice(&row);
            self.run_on_file(if keep { FileAction::Open(item.path.clone()) } else { main.clone() });
        }
        if row.drag_started_by(egui::PointerButton::Primary) || (row.secondary_clicked() && !selected) {
            // What is not selected is dragged alone, and its menu is only about it.
            if !selected {
                self.files.selected = [item.path.clone()].into();
                self.files.chosen = vec![item.path.clone()];
                self.files.anchor = Some(item.path.clone());
            }
            if !row.secondary_clicked() {
                self.files.dragged = Some(changes::outermost(&self.files.chosen));
            }
        }
        if self.files.chosen.len() > 1 && self.files.selected.contains(&item.path) {
            // Only made when it is needed, as it looks at all files.
            let popup = Popup::context_menu(&row);
            if popup.is_open() || row.secondary_clicked() {
                let menu = self.together_menu(listing);
                self.show_file_menu(popup, row.secondary_clicked(), menu);
            }
            return click;
        }
        let mut menu = Menu::default();
        match item.kind {
            Kind::Folder => {
                let (new_sprite, new_folder) = new_entries(&item.path);
                menu.add(new_sprite);
                menu.add(new_folder);
                menu.separator();
                let filtered = !self.files.filter.trim().is_empty();
                menu.add(expand_entry(&item.path, !filtered));
                // Also if only folders inside of it are still open.
                if self.files.expanded.iter().any(|folder| folder.starts_with(&item.path)) {
                    let collapse = FileAction::CollapseInside(item.path.clone());
                    menu.add(Entry::new(icon::ARROWS_IN_LINE_VERTICAL, t!("files.collapse_all"), !filtered, collapse));
                }
                menu.separator();
                let choices = self.folder_colors.menu(&item.path);
                menu.submenu(icon::PAINT_BRUSH, t!("files.folder_color"), choices);
            }
            Kind::Sprite => {
                let open = FileAction::Open(item.path.clone());
                menu.add(Entry::new(icon::FOLDER_OPEN, t!("files.open"), true, open));
            }
            Kind::Palette => menu.add(Entry::new(icon::PALETTE, t!("files.use_palette"), true, main)),
        }
        menu.separator();
        add_place_entries(&mut menu, &item.path);
        if !is_folder {
            let others = self.open_with_menu(Some(&item.path), |with| FileAction::OpenWith(item.path.clone(), with));
            menu.submenu(icon::ARROW_SQUARE_OUT, t!(super::open_with::TITLE), others);
        }
        menu.separator();
        let rename = FileAction::Rename(item.path.clone());
        menu.add(Entry::new(icon::TEXTBOX, t!("files.rename"), true, rename));
        for (label, action) in [(t!("files.copy"), Together::Copy), (t!("files.duplicate"), Together::Duplicate)] {
            menu.add(Entry::new(icon::COPY, label, true, FileAction::Together(action)));
        }
        if is_folder {
            menu.add(paste_entry(&item.path, !self.files.copied.is_empty()));
        }
        let trash = FileAction::Trash(item.path.clone());
        menu.add(Entry::new(icon::TRASH, if IS_WEB { t!("files.delete") } else { t!("files.move_to_trash") }, true, trash));
        self.show_file_menu(Popup::context_menu(&row), row.secondary_clicked(), menu);
        row.on_hover_ui(|ui| {
            ui.label(&item.name);
            if item.kind == Kind::Palette {
                ui.colored_label(colors.muted, t!("files.use_palette.hint"));
            }
        });
        click
    }

    fn paint_thumb(&mut self, ui: &Ui, rect: Rect, item: &Item) {
        let (painter, side) = (ui.painter(), rect.width());
        match self.files.thumbs.get(ui.ctx(), item) {
            Some(Thumb::Picture(texture)) => {
                let size = texture.resolution_vec2();
                let size = size * (side / size.max_elem());
                let rect = Rect::from_center_size(rect.center(), size);
                checker(painter, rect, 4.0);
                let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
                painter.image(texture.id(), rect, uv, Color32::WHITE);
            }
            Some(Thumb::Palette(colors)) => {
                let across = (colors.len() as f32).sqrt().ceil().max(1.0);
                let size = side / across;
                for (index, color) in colors.iter().enumerate() {
                    let index = index as f32;
                    let place = vec2(index % across, (index / across).floor());
                    let square = Rect::from_min_size(rect.min + place * size, Vec2::splat(size));
                    painter.rect_filled(square, 0.0, shown::srgb_color(*color));
                }
            }
            None => {
                let palette = item.kind == Kind::Palette;
                let icon = if palette { icon::PALETTE } else { icon::FILE_IMAGE };
                paint_icon(painter, rect, icon, 18.0, theme::colors().muted);
            }
        }
    }

    fn file_name_field(&mut self, ui: &mut Ui, rect: Rect) {
        let Some(rename) = &mut self.files.rename else {
            return;
        };
        let edit = egui::TextEdit::singleline(&mut rename.text)
            .id(Id::unique("rename file"))
            .char_limit(200)
            .desired_width(rect.width());
        let response = ui.put(rect.shrink2(vec2(0.0, 3.0)), edit);
        response.widget_info(|| WidgetInfo::labeled(Role::TextInput, true, t!("files.file_name")));
        if !rename.focused {
            response.request_focus();
            rename.focused = true;
        } else if !response.has_focus() {
            let cancelled = ui.input(|i| i.key_pressed(Key::Escape));
            if let Some(rename) = self.files.rename.take()
                && !cancelled
            {
                self.rename_file(&rename.path, &rename.text);
                // Not after clicking somewhere else.
                self.files.has_keys |= ui.input(|i| i.key_pressed(Key::Enter));
            }
        }
    }
}

fn new_entries(folder: &Path) -> (Entry<FileAction>, Entry<FileAction>) {
    let sprite = FileAction::NewSprite(folder.to_owned());
    let inner = FileAction::NewFolder(folder.to_owned());
    (
        Entry::new(icon::FILE_PLUS, t!("files.new_sprite"), true, sprite),
        Entry::new(icon::FOLDER_PLUS, t!("files.new_folder"), true, inner),
    )
}

fn paste_entry(folder: &Path, enabled: bool) -> Entry<FileAction> {
    Entry::new(icon::CLIPBOARD, t!("files.paste"), enabled, FileAction::PasteInto(folder.to_owned()))
}

/// A filter looks into all folders already.
fn expand_entry(folder: &Path, enabled: bool) -> Entry<FileAction> {
    let expand = FileAction::ExpandAll(folder.to_owned());
    Entry::new(icon::ARROWS_OUT_LINE_VERTICAL, t!("files.expand_recursively"), enabled, expand)
}

fn add_place_entries(menu: &mut Menu<FileAction>, path: &Path) {
    let copy = FileAction::CopyPath(path.to_owned());
    menu.add(Entry::new(icon::COPY, t!("files.copy_path"), true, copy));
    let reveal = FileAction::Reveal(path.to_owned());
    // Browsers do not say where it is.
    if !IS_WEB {
        menu.add(Entry::new(icon::FOLDER_OPEN, t!(menus::REVEAL), true, reveal));
    }
}

/// How a row looks because of what is around it.
struct Look {
    /// Whether the color is its own.
    color: Option<(FolderColor, bool)>,
    corners: CornerRadius,
    /// See [`Listing::lines`].
    lines: u64,
}

/// The lines from a folder to everything in it.
fn paint_lines(ui: &Ui, rect: Rect, item: &Item, lines: u64) {
    let stroke = Stroke::new(1.0, theme::colors().edge);
    let painter = ui.painter();
    let goes_on = |depth: usize| lines >> depth & 1 == 1;
    // Below the arrow of the folder.
    let line = |depth: usize| rect.left() + INDENT * (depth - 1) as f32 + CARET / 2.0;
    let middle = rect.center().y;
    for depth in 1..=item.depth {
        if goes_on(depth) {
            painter.vline(line(depth), rect.y_range(), stroke);
        } else if depth == item.depth {
            painter.vline(line(depth), rect.top()..=middle, stroke);
        }
    }
    if item.depth > 0 {
        let start = rect.left() + INDENT * item.depth as f32;
        let end = start + if item.kind == Kind::Folder { 2.0 } else { CARET - 3.0 };
        painter.hline(line(item.depth)..=end, middle, stroke);
    }
    if goes_on(item.depth + 1) {
        painter.vline(line(item.depth + 1), middle + 8.0..=rect.bottom(), stroke);
    }
}

fn paint_row(ui: &Ui, rect: Rect, row: &Response, selected: bool) {
    let colors = theme::colors();
    let fill = if selected {
        colors.hover
    } else if row.hovered() || row.has_focus() {
        colors.raised
    } else {
        return;
    };
    ui.painter().rect_filled(rect, theme::RADIUS, fill);
}

/// Cut off where it ends if there is not enough room.
fn paint_name(ui: &Ui, rect: Rect, name: &str, color: Color32) {
    let font = FontId::proportional(13.0);
    let mut job = LayoutJob::simple_singleline(name.to_owned(), font, color);
    job.wrap = TextWrapping::truncate_at_width(rect.width().max(0.0));
    let galley = ui.painter().layout_job(job);
    let pos = pos2(rect.left(), rect.center().y - galley.size().y / 2.0);
    ui.painter().galley(pos, galley, color);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder(test: &str) -> PathBuf {
        let folder = std::env::temp_dir().join(format!("sprite-{test}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(folder.join("enemies")).unwrap();
        for file in ["hero.aseprite", "enemies/bat.aseprite", "enemies/slime.aseprite"] {
            std::fs::write(folder.join(file), encode_aseprite(&Sprite::new(8, 8))).unwrap();
        }
        folder
    }

    /// Keeps a single value.
    #[derive(Default)]
    struct Memory(String);

    impl eframe::Storage for Memory {
        fn get_string(&self, _: &str) -> Option<String> {
            Some(self.0.clone())
        }

        fn set_string(&mut self, _: &str, value: String) {
            self.0 = value;
        }

        fn remove_string(&mut self, _: &str) {}

        fn flush(&mut self) {}
    }

    fn paths(app: &App) -> Vec<Option<PathBuf>> {
        (0..app.project_count()).map(|i| app.project_at(i).path.clone()).collect()
    }

    fn draw(app: &mut App) {
        let layer = app.project.doc.active_layer();
        app.project.doc.duplicate_layers(&[layer]);
        assert!(app.project.doc.is_modified());
    }

    #[test]
    fn views_come_back_in_the_next_run() {
        let folder = folder("views");
        let mut app = App::new(&Context::default());
        app.open_folder(folder.clone());
        app.open(folder.join("hero.aseprite"));
        app.open(folder.join("enemies/bat.aseprite"));
        app.project.doc.add_frame(false);
        app.duplicate_view();
        app.project.doc.select_frame(0);
        app.duplicate_view();
        app.toggle_second_view(crate::app::second_view::ViewSide::Below);
        app.select_project(0);
        assert!(app.session().views.len() == 1);
        let mut storage = Memory::default();
        eframe::set_value(&mut storage, "session", &app.session());
        let text = storage.0;

        let bring_back = |text: &str| {
            let mut app = App::new(&Context::default());
            app.restore_folder(eframe::get_value(&Memory(text.to_owned()), "session").unwrap());
            app.select_project(1);
            app
        };
        let mut app = bring_back(&text);
        assert_eq!((app.project_count(), app.project.views.count(), app.project.views.selected()), (2, 3, 2));
        assert!(app.has_second_view(crate::app::second_view::ViewSide::Below) && !app.project.doc.is_modified());
        // The file has fewer frames than there were.
        (0..3).for_each(|view| app.project.select_view(view));
        assert_eq!(app.project.doc.active_frame(), 0);
        // What makes no sense is left out.
        let app = bring_back(&text.replace("used:2", "used:9"));
        assert_eq!(app.project.views.count(), 1);
        std::fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn tabs_follow_what_is_renamed() {
        let folder = folder("renaming");
        let mut app = App::new(&Context::default());
        app.open_folder(folder.clone());
        app.open(folder.join("hero.aseprite"));
        app.open(folder.join("enemies/bat.aseprite"));
        draw(&mut app);
        app.files.expanded.insert(folder.join("enemies"));

        app.rename_file(&folder.join("enemies"), "monsters");
        app.rename_file(&folder.join("hero.aseprite"), " Hero ");
        let moved = [folder.join("Hero.aseprite"), folder.join("monsters/bat.aseprite")];
        assert_eq!(paths(&app), moved.clone().map(Some));
        assert!(app.project.doc.is_modified());
        assert!(app.files.expanded.contains(&folder.join("monsters")));
        assert!(app.dialog.is_none() && app.save(app.project.path.clone()));

        // Nothing is ever replaced, and bad names are refused.
        for name in ["slime", "a/b", ".bat"] {
            app.rename_file(&moved[1], name);
            assert!(matches!(app.dialog.take(), Some(Dialog::Message(_))), "{name}");
        }
        app.rename_file(&moved[1], "  ");
        assert!(app.dialog.is_none());
        assert_eq!(paths(&app), moved.map(Some));
        std::fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn unsaved_changes_outlive_their_file() {
        let folder = folder("discarding");
        let mut app = App::new(&Context::default());
        app.open_folder(folder.clone());
        // Not the real trash.
        app.files.discard = |path| std::fs::remove_dir_all(path).map(|()| None);
        for file in ["enemies/bat.aseprite", "hero.aseprite", "enemies/slime.aseprite"] {
            app.open(folder.join(file));
        }
        draw(&mut app);
        app.discard_files(&[folder.join("enemies")]);
        assert_eq!(paths(&app), [Some(folder.join("hero.aseprite")), None]);
        assert_eq!(app.project.file_name(), "slime.aseprite");
        assert!(app.project.doc.is_modified());

        app.files.discard = |_| Err(io::Error::other("no trash"));
        app.discard_files(&[folder.join("hero.aseprite")]);
        assert!(matches!(app.dialog, Some(Dialog::Message(_))));
        assert_eq!(app.project_count(), 2);
        std::fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn previews_make_way_unless_they_are_changed() {
        let folder = folder("previews");
        // Its layer has a blend mode that nobody knows.
        let mut bytes = encode_aseprite(&Sprite::new(8, 8));
        let layer = bytes.windows(2).position(|part| part == [0x04, 0x20]).unwrap();
        bytes[layer + 12] = 99;
        std::fs::write(folder.join("odd.aseprite"), bytes).unwrap();
        let mut app = App::new(&Context::default());
        let (odd, hero) = (folder.join("odd.aseprite"), folder.join("hero.aseprite"));
        // Copies are only explained when they stay.
        app.preview(odd.clone());
        app.preview(odd.clone());
        assert!(app.dialog.is_none() && app.project.path.is_none());
        assert_eq!((app.project_count(), app.project.file()), (1, Some(&odd)));
        app.preview(hero.clone());
        assert_eq!(paths(&app), [Some(hero.clone())]);
        app.preview(odd.clone());
        app.open(odd);
        assert!(matches!(app.dialog.take(), Some(Dialog::Message(_))));
        assert_eq!((app.preview_tab(), paths(&app)), (None, vec![None]));

        // One that can't be read leaves the one before.
        app.preview(hero.clone());
        std::fs::write(folder.join("broken.aseprite"), "x").unwrap();
        app.preview(folder.join("broken.aseprite"));
        assert!(matches!(app.dialog.take(), Some(Dialog::Message(_))));
        assert_eq!((app.preview_tab(), app.project.path.as_ref()), (Some(1), Some(&hero)));
        app.rename_file(&hero, "Hero");
        assert_eq!(app.project.file(), Some(&folder.join("Hero.aseprite")));

        draw(&mut app);
        app.preview(folder.join("enemies/bat.aseprite"));
        assert_eq!((app.project_count(), app.preview_tab()), (3, Some(2)));
        assert!(app.project_at(1).doc.is_modified());
        std::fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn new_names_are_free() {
        let folder = folder("naming");
        std::fs::create_dir(folder.join("New Folder")).unwrap();
        assert_eq!(free_path(&folder, "New Folder", ""), folder.join("New Folder 2"));
        assert_eq!(free_path(&folder, "Untitled", ".png"), folder.join("Untitled.png"));
        // Folders have no extension, whatever their name looks like.
        std::fs::create_dir(folder.join("v1.2")).unwrap();
        assert_eq!(ending(&folder.join("v1.2")), "");
        assert_eq!(ending(&folder.join("hero.aseprite")), ".aseprite");
        std::fs::remove_dir_all(&folder).unwrap();
    }
}
