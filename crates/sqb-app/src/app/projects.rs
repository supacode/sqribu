//! The open sprites, and the tabs for switching between them.

use std::{
    path::{Path, PathBuf},
    sync::Arc,
};

use eframe::egui::{
    self, Context, CursorIcon, FontId, Id, Rect, Sense, Ui, Vec2, WidgetInfo,
    accesskit::Role, pos2, scroll_area::ScrollBarVisibility, text::LayoutJob, vec2,
};
use egui_phosphor::regular as icon;
use sqb_core::{Color, Document, Selection, SheetCells, Sprite, Tile};

use super::{
    App, Command, Dialog, Pending, Reorder, menus, theme,
    cels::CelSelection,
    layer_selection::LayerSelection,
    corners::Corners,
    frame_selection::FrameSelection,
    display::ArtworkEdges,
    second_view::Views,
    text::Typing,
    export::{GifSettings, LastExport, SheetSettings, StillSettings},
    menu::{Entry, Menu},
    onion::OnionKey,
    open_with::With,
    outside::Known,
    select::Outline,
    slice_picks::MoreSlices,
    tiles::Atlas,
    playback::Playback,
    timeline::Thumbnails,
    viewer::Viewer,
};
use crate::disk;
use crate::platform::IS_WEB;
use crate::{
    canvas::Canvas,
    shown::Look,
    widgets::{clicked_twice, icon_button, paint_icon},
};

const UNTITLED: &str = key!("projects.untitled");
/// Longer names are cut off.
const NAME_WIDTH: f32 = 180.0;
const TAB_PADDING: f32 = 12.0;
const CLOSE_SIZE: f32 = 20.0;
/// How many closed tabs can be opened again.
const MOST_CLOSED: usize = 10;

/// A file that is only being looked at. The next one takes its place.
pub(super) struct Preview {
    pub(super) file: PathBuf,
    /// What it uses that would not be kept, which makes the sprite a copy. That
    /// is explained once it is more than a preview.
    pub(super) unsupported: Vec<&'static str>,
    /// The same for asking about its color profile, with whether it has one.
    pub(super) asks: Option<bool>,
}

/// An open sprite, with everything that is remembered while another one shows.
pub(super) struct Project {
    /// Tells the tabs apart while they move around.
    id: u64,
    pub(super) doc: Document,
    pub(super) path: Option<PathBuf>,
    /// What is in that file, as far as this app knows.
    pub(super) known: Option<Known>,
    /// Suggested file name while there is no path.
    pub(super) name: String,
    /// Whether it was only made because there has to be one. Opening something
    /// else takes its place, unless it has been drawn on.
    placeholder: bool,
    /// Until it is kept open.
    pub(super) preview: Option<Preview>,
    pub(super) canvas: Canvas,
    /// The color profiles that the pictures were made for.
    pub(super) look: Option<Look>,
    pub(super) views: Views,
    pub(super) flash: Option<super::flash::Flash>,
    pub(super) cel_pictures: super::cel_pictures::CelPictures,
    pub(super) thumbnails: Thumbnails,
    /// The tile that gets placed on tilemaps.
    pub(super) tile: Tile,
    /// Several that get placed together, instead of that one.
    pub(super) stamp: Option<super::stamps::Stamp>,
    pub(super) shelf: super::shelf::ShelfView,
    pub(super) atlas: Atlas,
    pub(super) outline: Outline,
    pub(super) edges: Option<ArtworkEdges>,
    pub(super) pointed: Option<super::elements::Pointed>,
    /// The point to turn what is selected around, within its box, and the
    /// selection that it was last shown for.
    pub(super) pivot: (f64, f64),
    pub(super) pivot_for: Option<Arc<Selection>>,
    /// What is being made by clicking points for it.
    pub(super) corners: Option<Corners>,
    /// Text that is not finished yet.
    pub(super) typing: Option<Typing>,
    /// What the onion skin that is showing was made for.
    pub(super) onion: Option<OnionKey>,
    /// Where the last stroke ended, and whether it was made of tiles.
    pub(super) last_point: Option<((i32, i32), bool)>,
    /// The active slice, and its name while that is being typed.
    pub(super) slice: Option<usize>,
    pub(super) more_slices: MoreSlices,
    pub(super) slice_name: Option<(usize, String)>,
    /// Whether to start typing the name.
    pub(super) focus_slice_name: bool,
    pub(super) playback: Option<Playback>,
    pub(super) viewer: Viewer,
    pub(super) gif: GifSettings,
    pub(super) sheet: SheetSettings,
    pub(super) tile_sheet: SheetSettings,
    pub(super) stills: StillSettings,
    pub(super) last_export: Option<LastExport>,
    /// Those that were cut from it as a sheet last time.
    pub(super) cells: Option<SheetCells>,
    pub(super) scroll_to_frame: bool,
    pub(super) cels: Option<CelSelection>,
    pub(super) layers: Option<LayerSelection>,
    pub(super) frames: Option<FrameSelection>,
    /// The active layer when the grid of cels was last drawn.
    pub(super) shown_layer: Option<usize>,
}

impl Project {
    fn new(ctx: &Context, id: u64, sprite: Sprite, path: Option<PathBuf>, name: String) -> Self {
        let doc = Document::from_sprite(sprite);
        Self {
            id,
            canvas: Canvas::new(ctx, doc.sprite()),
            look: None,
            views: Views::default(),
            doc,
            path,
            known: None,
            name,
            placeholder: false,
            preview: None,
            flash: None,
            cel_pictures: Default::default(),
            thumbnails: Thumbnails::default(),
            tile: Tile::EMPTY,
            stamp: None,
            shelf: Default::default(),
            atlas: Atlas::default(),
            outline: Outline::default(),
            edges: None,
            pointed: None,
            pivot: (0.0, 0.0),
            pivot_for: None,
            corners: None,
            typing: None,
            onion: None,
            last_point: None,
            slice: None,
            more_slices: MoreSlices::default(),
            slice_name: None,
            focus_slice_name: false,
            playback: None,
            viewer: Viewer::default(),
            gif: GifSettings::default(),
            sheet: SheetSettings::default(),
            tile_sheet: SheetSettings::default(),
            stills: StillSettings::default(),
            last_export: None,
            cells: None,
            scroll_to_frame: false,
            cels: None,
            layers: None,
            frames: None,
            shown_layer: None,
        }
    }

    /// The empty sprite that is there when nothing else is open.
    pub(super) fn placeholder(ctx: &Context, id: u64, palette: &[Color]) -> Self {
        let name = format!("{}.aseprite", t!(UNTITLED));
        Self {
            placeholder: true,
            ..Self::new(ctx, id, Sprite::new(32, 32).with_palette(palette), None, name)
        }
    }

    pub(super) fn file_name(&self) -> String {
        let name = self.path.as_deref().and_then(Path::file_name);
        name.map_or(self.name.clone(), |n| n.to_string_lossy().into_owned())
    }

    /// The file that it shows. Unlike the path, copies in a preview have one too.
    pub(super) fn file(&self) -> Option<&PathBuf> {
        self.path.as_ref().or(self.preview.as_ref().map(|preview| &preview.file))
    }

    pub(super) fn id(&self) -> u64 {
        self.id
    }

    /// Lets go of what points into the sprite, before another one replaces it.
    pub(super) fn forget_places(&mut self) {
        self.corners = None;
        self.last_point = None;
        self.slice = None;
        self.cels = None;
        self.layers = None;
    }

    pub(super) fn is_unused(&self) -> bool {
        self.placeholder
            && self.path.is_none()
            && !self.doc.is_modified()
            && !self.doc.can_undo()
            && !self.doc.can_redo()
    }
}

/// A tab that was closed. It keeps its undo history, and changes that were not
/// saved, in case that was a mistake.
pub(super) struct Closed {
    project: Project,
    /// Where it was among the tabs.
    place: usize,
}

/// What was done with the tabs.
#[derive(Clone)]
pub(super) enum TabAction {
    /// A view of a sprite.
    Select(usize, usize),
    KeepOpen(usize),
    Close(usize, usize),
    CloseOthers(usize, usize),
    CloseAfter(usize, usize),
    /// Selects the tab first.
    Run(usize, usize, Command),
    CopyPath(PathBuf),
    Reveal(PathBuf),
    OpenWith(PathBuf, With),
}

/// Goes on to tabs that are not in view while something is dragged to them.
fn scroll_at_ends(ui: &Ui, bar: Rect) {
    const END: f32 = 24.0;
    let Some(pos) = ui.input(|i| i.pointer.interact_pos()).filter(|pos| bar.contains(*pos)) else {
        return;
    };
    let speed = 600.0 * ui.input(|i| i.stable_dt.min(0.1));
    let near = |end: f32| (pos.x - end).abs() < END;
    let all = ui.min_rect();
    let left = near(bar.left()) && all.left() < bar.left() - 0.5;
    let right = near(bar.right()) && all.right() > bar.right() + 0.5;
    let scroll = f32::from(left) - f32::from(right);
    if scroll != 0.0 {
        ui.scroll_with_delta(vec2(scroll * speed, 0.0));
        ui.ctx().request_repaint();
    }
}

impl App {
    /// How many sprites are open. Never zero.
    pub fn project_count(&self) -> usize {
        self.others.len() + 1
    }

    /// The position of the showing sprite's tab.
    pub fn active_project(&self) -> usize {
        self.position
    }

    /// The position of the tab that the next file from the list would replace.
    pub fn preview_tab(&self) -> Option<usize> {
        (0..self.project_count()).find(|index| self.project_at(*index).preview.is_some())
    }

    /// Makes the showing sprite's tab one that stays.
    pub(super) fn keep_open(&mut self) {
        let Some(preview) = self.project.preview.take() else {
            return;
        };
        self.recent.add_file(&preview.file);
        if !preview.unsupported.is_empty() {
            self.explain_copy(&preview.file, &preview.unsupported);
        }
        self.explain_missing_tiles();
        if let Some(has_profile) = preview.asks {
            self.ask_about_profile(has_profile);
        }
    }

    /// Puts a preview where the one before was, or in a new tab.
    pub(super) fn show_preview(&mut self, sprite: Sprite, path: Option<PathBuf>, name: Option<String>, preview: Preview) {
        // Changes are never replaced.
        for project in self.projects_mut().filter(|project| project.doc.is_modified()) {
            project.preview = None;
        }
        if let Some(index) = self.preview_tab() {
            self.select_project(index);
            // The new one goes to the end, and from there to where this was.
            self.add_project(sprite, path, name);
            self.others.remove(index);
            self.position = index;
        } else {
            self.add_project(sprite, path, name);
        }
        self.project.preview = Some(preview);
    }

    /// The project of a tab.
    pub(super) fn project_at(&self, index: usize) -> &Project {
        match index.cmp(&self.position) {
            std::cmp::Ordering::Less => &self.others[index],
            std::cmp::Ordering::Equal => &self.project,
            std::cmp::Ordering::Greater => &self.others[index - 1],
        }
    }

    fn next_id(&mut self) -> u64 {
        self.last_id += 1;
        self.last_id
    }

    /// A name for a new sprite that no open one has.
    fn untitled(&self) -> String {
        let numbered = (2..).map(|n| format!("{} {n}.aseprite", t!(UNTITLED)));
        std::iter::once(format!("{}.aseprite", t!(UNTITLED)))
            .chain(numbered)
            .find(|name| !self.is_name_taken(name))
            .unwrap_or_default()
    }

    /// Whether an open sprite has that name.
    pub(super) fn is_name_taken(&self, name: &str) -> bool {
        let mut all = self.others.iter().chain([&self.project]);
        all.any(|p| !p.is_unused() && p.file_name() == name)
    }

    /// Opens a sprite in a new tab. Without a `name` it gets a free one.
    pub(super) fn add_project(
        &mut self,
        sprite: Sprite,
        path: Option<PathBuf>,
        name: Option<String>,
    ) {
        let name = name.unwrap_or_else(|| self.untitled());
        let animated = sprite.frames().len() > 1;
        let id = self.next_id();
        let sprite = self.sprite_with_preferences(sprite);
        let mut project = Project::new(&self.ctx, id, sprite, path, name);
        self.recall_preferences(&mut project);
        self.leave_project();
        let old = std::mem::replace(&mut self.project, project);
        if !old.is_unused() {
            self.others.insert(self.position, old);
            self.position = self.others.len();
        }
        self.show_tab();
        if animated && self.options.shows_timeline {
            self.show_timeline(true);
        }
    }

    /// Finishes what only makes sense while the current sprite is showing.
    pub(super) fn leave_project(&mut self) {
        self.end_drag();
        self.rename = None;
        self.reorder = None;
        self.hover = None;
        self.project.playback = None;
        self.project.slice_name = None;
        // Other sprites have other palettes.
        self.primary.index = None;
        self.secondary.index = None;
        self.deselect_swatches();
        self.tile_picks.picks.deselect();
        // Closes fields that are being typed in, as they belong to the sprite.
        self.ctx.memory_mut(|m| {
            if let Some(id) = m.focused() {
                m.surrender_focus(id);
            }
        });
    }

    /// Brings the tab of the showing sprite into view, and its file in the list.
    fn show_tab(&mut self) {
        self.scroll_to_tab = true;
        self.files.reveal_showing();
    }

    pub(super) fn select_project(&mut self, index: usize) {
        if index >= self.project_count() {
            return;
        }
        if index == self.position {
            return self.show_tab();
        }
        self.leave_project();
        // Where both are among the others, which lack the showing one.
        let before = index < self.position;
        let next = self.others.remove(if before { index } else { index - 1 });
        let old = std::mem::replace(&mut self.project, next);
        let place = if before { self.position - 1 } else { self.position };
        self.others.insert(place, old);
        self.position = index;
        self.show_tab();
    }

    /// Goes to a view of a sprite, which has a tab of its own.
    fn select_view(&mut self, index: usize, view: usize) {
        self.select_project(index);
        if view != self.project.views.selected() {
            self.end_drag();
            self.project.select_view(view);
        }
    }

    /// Closes the tab of a view. The sprite goes with the last one.
    pub(super) fn close_view(&mut self, index: usize, view: usize) {
        if self.project_at(index).views.count() == 1 {
            return self.close_tabs([index]);
        }
        if index == self.position {
            self.end_drag();
        }
        let id = self.project_at(index).id;
        if let Some(project) = self.project_with(id) {
            project.close_view(view);
        }
    }

    /// Goes to the next or previous tab, wrapping around.
    pub(super) fn step_project(&mut self, forward: bool) {
        let view = self.project.views.selected();
        let next = if forward { Some(view + 1) } else { view.checked_sub(1) };
        if let Some(next) = next.filter(|next| *next < self.project.views.count()) {
            return self.select_view(self.position, next);
        }
        let count = self.project_count();
        let step = if forward { 1 } else { count - 1 };
        let index = (self.position + step) % count;
        let last = self.project_at(index).views.count() - 1;
        self.select_view(index, if forward { 0 } else { last });
    }

    /// Closes tabs, asking about each one that has unsaved changes. Cancelling
    /// keeps that one and those that have not had their turn.
    pub(super) fn close_tabs(&mut self, tabs: impl IntoIterator<Item = usize>) {
        self.closing = tabs.into_iter().map(|tab| self.project_at(tab).id).collect();
        self.closing.reverse();
        self.close_next_tab();
    }

    /// Goes on with closing tabs, until there is something to ask.
    pub(super) fn close_next_tab(&mut self) {
        while self.dialog.is_none()
            && let Some(id) = self.closing.pop()
        {
            let mut tabs = 0..self.project_count();
            if let Some(index) = tabs.find(|tab| self.project_at(*tab).id == id) {
                self.request_close(index);
            }
        }
    }

    /// Closes a tab, or asks first if that would lose changes.
    fn request_close(&mut self, index: usize) {
        if self.project_at(index).doc.is_modified() {
            self.select_project(index);
            self.dialog = Some(Dialog::Unsaved(Pending::Close));
        } else if index == self.position {
            self.close_project();
        } else {
            self.close_other(index);
        }
    }

    /// Closes a sprite even if it has unsaved changes. It can be opened again.
    pub(super) fn close_without_asking(&mut self, id: u64) {
        let mut tabs = 0..self.project_count();
        let Some(index) = tabs.find(|tab| self.project_at(*tab).id == id) else {
            return;
        };
        if index == self.position {
            self.close_project();
        } else {
            self.close_other(index);
        }
    }

    /// Closes a tab that is not showing.
    fn close_other(&mut self, index: usize) {
        let place = if index < self.position { index } else { index - 1 };
        let project = self.others.remove(place);
        self.position -= usize::from(index < self.position);
        self.keep_closed(project, index);
    }

    fn keep_closed(&mut self, project: Project, place: usize) {
        if project.is_unused() {
            return;
        }
        self.remember_preferences(&project);
        if self.closed.len() == MOST_CLOSED {
            self.closed.remove(0);
        }
        self.closed.push(Closed { project, place });
    }

    pub(super) fn can_reopen_tab(&self) -> bool {
        !self.closed.is_empty()
    }

    /// Brings back the tab that was closed last, to where it was.
    pub(super) fn reopen_tab(&mut self) {
        let Some(Closed { mut project, place }) = self.closed.pop() else {
            return;
        };
        if let Some(file) = project.file().cloned() {
            let tab = self.tab_of(&file);
            if let Some(tab) = tab.filter(|_| !project.doc.is_modified()) {
                // It was opened again in another way.
                return self.select_project(tab);
            }
            if tab.is_some() || !disk::exists(&file) {
                project.name = project.file_name();
                (project.path, project.known, project.preview) = (None, None, None);
                project.doc.mark_unsaved();
            }
        }
        self.leave_project();
        let old = std::mem::replace(&mut self.project, project);
        if !old.is_unused() {
            self.others.insert(self.position, old);
        }
        self.position = place.min(self.others.len());
        // The file may have changed in the meantime.
        self.looked_outside = None;
        self.keep_open();
        self.show_tab();
    }

    /// Has closed tabs follow what was moved.
    pub(super) fn move_closed(&mut self, from: &Path, to: &Path) {
        for Closed { project, .. } in &mut self.closed {
            let preview = project.preview.as_mut().map(|preview| &mut preview.file);
            for path in project.path.iter_mut().chain(preview) {
                if let Ok(rest) = path.strip_prefix(from) {
                    *path = super::files::join(to, rest);
                }
            }
        }
    }

    /// Closes the showing sprite without asking.
    pub(super) fn close_project(&mut self) {
        self.leave_project();
        let place = self.position;
        let next = if self.others.is_empty() {
            let id = self.next_id();
            let mut project = Project::placeholder(&self.ctx, id, &self.default_palette);
            project.doc.start_with_color_profile(self.colors.working().clone());
            project
        } else {
            // The one after it takes over, or the one before if it was the last.
            self.position = self.position.min(self.others.len() - 1);
            self.others.remove(self.position)
        };
        let closed = std::mem::replace(&mut self.project, next);
        self.keep_closed(closed, place);
        self.show_tab();
    }

    /// The tab that has a file open.
    pub(super) fn tab_of(&self, path: &Path) -> Option<usize> {
        let same = |other: &PathBuf| {
            other == path
                || matches!((disk::fs::canonicalize(other), disk::fs::canonicalize(path)), (Ok(a), Ok(b)) if a == b)
        };
        (0..self.project_count()).find(|i| self.project_at(*i).file().is_some_and(same))
    }

    /// The tabs of a file or of everything in a folder, with where in it.
    pub(super) fn tabs_inside(&self, path: &Path) -> Vec<(u64, PathBuf)> {
        let real = disk::fs::canonicalize(path).ok();
        let inside = |file: &Path| {
            if let Ok(rest) = file.strip_prefix(path) {
                return Some(rest.to_owned());
            }
            // The same place may have been written in another way.
            let rest = disk::fs::canonicalize(file).ok()?;
            Some(rest.strip_prefix(real.as_ref()?).ok()?.to_owned())
        };
        let all = (0..self.project_count()).map(|index| self.project_at(index));
        all.filter_map(|p| Some((p.id, inside(p.file()?)?))).collect()
    }

    pub(super) fn projects_mut(&mut self) -> impl Iterator<Item = &mut Project> {
        std::iter::once(&mut self.project).chain(&mut self.others)
    }

    /// Has every sprite keep to the settings for its undo steps.
    pub(super) fn limit_undo(&mut self) {
        let branches = self.undo_settings.branches;
        self.projects_mut().for_each(|project| project.doc.keep_branches(branches));
        // While it is being typed, it may be a small one for a moment.
        if matches!(self.dialog, Some(Dialog::Settings(_))) {
            return;
        }
        let limit = self.undo_settings.limit();
        self.projects_mut().for_each(|project| project.doc.set_undo_limit(limit));
    }

    /// Has tabs from [`Self::tabs_inside`] follow what was moved.
    pub(super) fn move_tabs(&mut self, tabs: &[(u64, PathBuf)], to: &Path) {
        for project in self.projects_mut() {
            if let Some((_, rest)) = tabs.iter().find(|(id, _)| *id == project.id) {
                let path = super::files::join(to, rest);
                if let Some(preview) = &mut project.preview {
                    preview.file.clone_from(&path);
                }
                // Copies stay without one.
                if project.path.is_some() {
                    project.path = Some(path);
                }
            }
        }
    }

    /// Whether the project with that id has unsaved changes.
    pub(super) fn is_changed(&self, id: u64) -> bool {
        let mut all = self.others.iter().chain([&self.project]);
        all.any(|project| project.id == id && project.doc.is_modified())
    }

    /// For tabs whose files are gone. Those with unsaved changes stay, as
    /// sprites without a file.
    pub(super) fn drop_tabs(&mut self, tabs: &[(u64, PathBuf)]) {
        let gone = |project: &Project| tabs.iter().any(|(id, _)| *id == project.id);
        for project in self.projects_mut() {
            if gone(project) && project.doc.is_modified() {
                project.name = project.file_name();
                project.path = None;
                project.preview = None;
            }
        }
        let all = 0..self.project_count();
        let unchanged = all.filter(|index| {
            let project = self.project_at(*index);
            gone(project) && project.file().is_some()
        });
        self.close_tabs(unchanged.collect::<Vec<_>>());
    }

    pub(super) fn tab_strip(&mut self, ui: &mut Ui, command: &mut Option<Command>) {
        let mut action = None;
        self.tab_bar = ui.max_rect();
        egui::ScrollArea::horizontal()
            .id_salt("projects")
            .auto_shrink(false)
            .scroll_bar_visibility(ScrollBarVisibility::AlwaysHidden)
            .show(ui, |ui| {
                ui.horizontal_centered(|ui| {
                    ui.spacing_mut().item_spacing.x = 2.0;
                    let mut rects = Vec::new();
                    let count = if self.shows_start_page() { 0 } else { self.project_count() };
                    for index in 0..count {
                        // The views of a sprite stay together.
                        let views = 0..self.project_at(index).views.count();
                        let tabs = views.map(|view| self.tab(ui, index, view, &mut action));
                        rects.push(tabs.reduce(Rect::union).unwrap_or(Rect::NOTHING));
                    }
                    self.drag_tab(ui, &rects);
                    self.tab_places = rects;
                    if self.files.is_dragging() {
                        scroll_at_ends(ui, self.tab_bar);
                    }
                    let hint = self.hint(ui.ctx(), Command::New);
                    if icon_button(ui, icon::PLUS, t!("projects.new_sprite"), &hint, true).clicked() {
                        *command = Some(Command::New);
                    }
                });
            });
        if let Some(action) = action {
            *command = self.run_on_tab(action).or(*command);
        }
    }

    /// Returns the command that is left to run, if any.
    pub(super) fn run_on_tab(&mut self, action: TabAction) -> Option<Command> {
        match action {
            TabAction::Select(index, view) => self.select_view(index, view),
            TabAction::KeepOpen(index) => {
                self.select_project(index);
                self.keep_open();
            }
            TabAction::Close(index, view) => self.close_view(index, view),
            TabAction::CloseOthers(index, view) => {
                self.select_view(index, view);
                self.project.keep_only_view(view);
                self.close_tabs((0..self.project_count()).filter(|tab| *tab != index));
            }
            TabAction::CloseAfter(index, view) => {
                (view + 1..self.project_at(index).views.count()).rev().for_each(|view| self.close_view(index, view));
                self.close_tabs(index + 1..self.project_count());
            }
            TabAction::Run(index, view, chosen) => {
                self.select_view(index, view);
                return Some(chosen);
            }
            TabAction::CopyPath(path) => self.ctx.copy_text(path.display().to_string()),
            TabAction::Reveal(path) => {
                if let Err(e) = menus::reveal(&path) {
                    self.fail(key!("could_not.show"), &path, &e.to_string());
                }
            }
            TabAction::OpenWith(path, with) => self.open_with(&path, with),
        }
        None
    }

    fn tab(&mut self, ui: &mut Ui, index: usize, view: usize, action: &mut Option<TabAction>) -> Rect {
        let project = self.project_at(index);
        let selected = index == self.position && view == project.views.selected();
        let mut name = project.file_name();
        if view > 0 {
            name += &format!(":{}", view + 1);
        }
        let modified = project.doc.is_modified();
        let path = project.path.clone();
        let preview = project.preview.is_some();
        let project_id = Id::unique(("project", project.id));
        let id = if view == 0 { project_id } else { project_id.with(view) };

        let color = if selected { theme::colors().text } else { theme::colors().muted };
        let mut job = LayoutJob::simple_singleline(name.clone(), FontId::proportional(13.0), color);
        job.wrap = egui::text::TextWrapping::truncate_at_width(NAME_WIDTH);
        job.sections.iter_mut().for_each(|section| section.format.italics = preview);
        let galley = ui.painter().layout_job(job);

        let width = TAB_PADDING + galley.size().x + 6.0 + CLOSE_SIZE + 6.0;
        let (_, rect) = ui.allocate_space(vec2(width, ui.available_height()));
        let response = ui.interact(rect, id, Sense::click_and_drag());
        response.widget_info(|| WidgetInfo::selected(Role::Tab, true, selected, &name));

        let corners = theme::TAB_CORNERS;
        let hovered = response.contains_pointer();
        if selected {
            ui.painter().rect_filled(rect, corners, theme::colors().canvas);
        } else if hovered {
            let fill = theme::colors().canvas.gamma_multiply(0.6);
            ui.painter().rect_filled(rect, corners, fill);
        }
        let middle = rect.center().y;
        let text = pos2(rect.left() + TAB_PADDING, middle - galley.size().y / 2.0);
        ui.painter().galley(text, galley, color);

        // A dot for unsaved changes, which makes way for the close button.
        let center = pos2(rect.right() - 6.0 - CLOSE_SIZE / 2.0, middle);
        let square = Rect::from_center_size(center, Vec2::splat(CLOSE_SIZE));
        let close = ui.interact(square, id.with("close"), Sense::click());
        close.widget_info(|| WidgetInfo::labeled(Role::Button, true, t!("projects.close", name = name)));
        if close.hovered() {
            ui.painter().rect_filled(square, 4.0, theme::colors().hover);
        }
        if hovered || close.hovered() || (selected && !modified) {
            let strong = close.hovered();
            let color = if strong { theme::colors().text } else { theme::colors().muted };
            paint_icon(ui.painter(), square, icon::X, 13.0, color);
        } else if modified {
            ui.painter().circle_filled(center, 3.5, theme::colors().accent);
        }

        if close.clicked() || response.middle_clicked() {
            *action = Some(TabAction::Close(index, view));
        } else if preview && clicked_twice(&response) {
            *action = Some(TabAction::KeepOpen(index));
        } else if response.clicked() {
            *action = Some(TabAction::Select(index, view));
        }
        if response.drag_started_by(egui::PointerButton::Primary) {
            *action = Some(TabAction::Select(index, view));
            self.dragged_tab = Some(project_id);
        }
        if selected && std::mem::take(&mut self.scroll_to_tab) {
            ui.scroll_to_rect(rect, None);
        }
        let whole = response.union(close);
        if self.has_system_menus() {
            if whole.secondary_clicked() {
                let menu = self.tab_menu(index, view, path.as_deref());
                self.open_system_menu(menus::Opening::Tab(menu), None);
            }
        } else {
            whole.context_menu(|ui| {
                if let Some(chosen) = self.tab_menu(index, view, path.as_deref()).show(ui) {
                    *action = Some(chosen);
                }
            });
        }
        let mut hint = path.map_or(String::new(), |path| path.display().to_string());
        if preview {
            hint += t!("projects.keep_open.hint");
        }
        if !hint.is_empty() {
            response.on_hover_text(hint.trim_start());
        }
        rect
    }

    fn tab_menu(&self, index: usize, view: usize, path: Option<&Path>) -> Menu<TabAction> {
        let mut menu = Menu::default();
        let run = |command| self.entry(command).map(|command| TabAction::Run(index, view, command));
        menu.add(run(Command::Save));
        menu.add(run(Command::SaveAs));
        menu.add(run(Command::DuplicateSprite { merged: false }));
        menu.add(run(Command::DuplicateView));
        menu.separator();
        // Only for sprites that have a file.
        let others = self.open_with_menu(path, |with| TabAction::OpenWith(path.unwrap_or(Path::new("")).to_owned(), with));
        let (saved, path) = (path.is_some(), path.unwrap_or(Path::new("")).to_owned());
        let copy = TabAction::CopyPath(path.clone());
        menu.add(Entry::new(icon::COPY, t!("projects.copy_path"), saved, copy));
        let reveal = TabAction::Reveal(path);
        if !IS_WEB {
            menu.add(Entry::new(icon::FOLDER_OPEN, t!(menus::REVEAL), saved, reveal));
        }
        menu.submenu(icon::ARROW_SQUARE_OUT, t!(super::open_with::TITLE), others);
        menu.separator();
        if self.project_at(index).preview.is_some() {
            menu.add(Entry::new(icon::PUSH_PIN, t!("projects.keep_open"), true, TabAction::KeepOpen(index)));
        }
        let (count, views) = (self.project_count(), self.project_at(index).views.count());
        menu.add(self.entry(Command::CloseTab).map(|_| TabAction::Close(index, view)));
        let others = TabAction::CloseOthers(index, view);
        menu.add(Entry::new(icon::X_CIRCLE, t!("projects.close_others"), count > 1 || views > 1, others));
        let (label, after) = (t!("projects.close_tabs_to_right"), TabAction::CloseAfter(index, view));
        menu.add(Entry::new(icon::ARROW_LINE_RIGHT, label, index + 1 < count || view + 1 < views, after));
        menu.add(run(Command::CloseAllTabs));
        menu
    }

    /// Where a tab would go that is dropped there, if that is among the tabs, and
    /// the line that shows it.
    pub(super) fn tab_place_at(&self, pos: egui::Pos2) -> Option<(usize, Rect)> {
        if !self.tab_bar.contains(pos) {
            return None;
        }
        let tabs = &self.tab_places;
        let place = tabs.iter().position(|tab| pos.x < tab.center().x).unwrap_or(tabs.len());
        let x = match (tabs.get(place), tabs.last()) {
            (Some(tab), _) => tab.left() - 1.0,
            (None, Some(last)) => last.right() + 1.0,
            (None, None) => self.tab_bar.left() + 1.0,
        };
        let x = x.clamp(self.tab_bar.left() + 1.0, self.tab_bar.right() - 1.0);
        Some((place, Rect::from_x_y_ranges(x - 1.0..=x + 1.0, self.tab_bar.y_range())))
    }

    pub(super) fn project_with(&mut self, id: u64) -> Option<&mut Project> {
        std::iter::once(&mut self.project).chain(&mut self.others).find(|project| project.id == id)
    }

    /// Opens files in tabs that stay, next to each other from `place` on. Those
    /// that have a tab already are moved there.
    pub(super) fn open_at(&mut self, paths: Vec<PathBuf>, place: usize) {
        let after: Vec<u64> = (place..self.project_count()).map(|index| self.project_at(index).id).collect();
        let mut opened = Vec::new();
        for path in paths {
            let last = self.last_id;
            self.open(path.clone());
            // It stays as it was if the file could not be read.
            let is_there = self.last_id > last || self.tab_of(&path) == Some(self.position);
            if is_there && !opened.contains(&self.project.id) {
                opened.push(self.project.id);
            }
        }
        if opened.is_empty() {
            return;
        }
        let count = self.project_count();
        let mut order: Vec<u64> = (0..count).map(|index| self.project_at(index).id).collect();
        order.retain(|id| !opened.contains(id));
        let next = after.iter().find_map(|id| order.iter().position(|other| other == id));
        let next = next.unwrap_or(order.len());
        order.splice(next..next, opened);
        let place_of = |id: u64| order.iter().position(|other| *other == id).unwrap_or(count);
        self.others.sort_by_key(|project| place_of(project.id));
        self.position = place_of(self.project.id);
    }

    /// While a tab is being dragged, keeps it under the pointer. That tab is
    /// always the selected one.
    fn drag_tab(&mut self, ui: &Ui, rects: &[Rect]) {
        let Some(dragged) = self.dragged_tab else {
            return;
        };
        let is_showing = Id::unique(("project", self.project.id)) == dragged;
        let pointer = ui.input(|i| i.pointer.interact_pos());
        if !ui.input(|i| i.pointer.any_down()) {
            self.dragged_tab = None;
            if let Some(pos) = pointer.filter(|_| is_showing) {
                self.drag_view(ui, pos, true);
            }
            return;
        }
        // Selecting it happens after the tabs have been drawn.
        if !is_showing {
            return;
        }
        self.reorder = Some(Reorder::Project);
        ui.set_cursor_icon(CursorIcon::Grabbing);
        let Some(pos) = pointer.filter(|pos| !self.drag_view(ui, *pos, false)) else {
            return;
        };
        // Only as far that it still is under the pointer afterwards.
        let width = rects[self.position].width();
        let next = rects.get(self.position + 1);
        let previous = self.position.checked_sub(1).map(|i| rects[i]);
        if next.is_some_and(|next| pos.x > next.right() - width.min(next.width())) {
            self.position += 1;
        } else if previous.is_some_and(|rect| pos.x < rect.left() + width.min(rect.width())) {
            self.position -= 1;
        } else {
            return;
        }
        // Whoever gives it a place wants it to stay.
        self.keep_open();
    }
}
