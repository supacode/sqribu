//! What is there instead of the canvas while nothing is open.

use std::path::{Path, PathBuf};

use eframe::egui::{
    Align, Button, Color32, FontId, Layout, Rect, RichText, ScrollArea, Sense, Ui, UiBuilder, WidgetInfo,
    accesskit::Role, pos2, text::LayoutJob, text::TextWrapping, vec2,
};
use egui_phosphor::regular as icon;

use super::{App, Command, files, recent, theme};
use crate::widgets::{check_box, paint_icon, primary_button_sized};

const WIDTH: f32 = 640.0;
/// With less room, the folders go below the files.
const TWO_COLUMNS: f32 = 460.0;
const MARGIN: f32 = 24.0;
const ROW: f32 = 44.0;
const PICTURE: f32 = 32.0;
const BUTTON: f32 = 32.0;
/// The line with the check box, which stays at the bottom.
const FOOTER: f32 = 48.0;

pub(super) struct StartPage {
    /// Without this, the empty sprite is always ready to draw on.
    used: bool,
    /// Whether the user wants it.
    pub(super) on: bool,
    /// Whether it was turned off on the page itself. It stays until something is
    /// opened then, so that a wrong click can be taken back.
    pub(super) stays: bool,
}

impl Default for StartPage {
    fn default() -> Self {
        Self { used: false, on: true, stays: false }
    }
}

impl App {
    /// Has a page to start from while nothing is open.
    pub fn use_start_page(&mut self) {
        self.start_page.used = true;
    }

    pub fn shows_start_page(&self) -> bool {
        let nothing = self.others.is_empty() && self.project.is_unused() && self.project.views.count() == 1;
        self.start_page.used && (self.start_page.on || self.start_page.stays) && nothing
    }

    pub(super) fn start_page(&mut self, ui: &mut Ui) {
        let area = ui.available_rect_before_wrap();
        // Commands about the view and what is dropped go by these.
        (self.canvas_space, self.canvas_rect) = (area, area);
        self.hover = None;
        ui.painter().rect_filled(area, 0.0, theme::colors().panel);
        ui.allocate_rect(area, Sense::hover());
        let ctx = ui.ctx().clone();
        let files = self.recent.files().to_vec();
        self.look_at_files(&ctx, &files);

        let width = WIDTH.min(area.width() - 2.0 * MARGIN).max(0.0);
        let (lists, footer) = area.split_top_bottom_at_y((area.bottom() - FOOTER).max(area.top()));
        ui.scope_builder(UiBuilder::new().max_rect(lists), |ui| {
            ScrollArea::vertical().id_salt("start page").auto_shrink(false).show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 0.0;
                    ui.add_space((area.width() - width) / 2.0);
                    ui.allocate_ui_with_layout(vec2(width, 0.0), Layout::top_down(Align::Min), |ui| {
                        ui.set_width(width);
                        ui.spacing_mut().item_spacing = vec2(8.0, 8.0);
                        ui.add_space((area.height() / 10.0).clamp(MARGIN, 64.0));
                        self.start_buttons(ui);
                        ui.add_space(16.0);
                        self.recent_lists(ui, &files);
                        ui.add_space(MARGIN);
                    });
                });
            });
        });
        ui.scope_builder(UiBuilder::new().max_rect(footer).layout(Layout::top_down(Align::Center)), |ui| {
            ui.add_space((FOOTER - 28.0) / 2.0);
            let page = &mut self.start_page;
            let shown = check_box(ui, &mut page.on, t!("start_page.show_this_page_when_nothing_is_open"))
                .on_hover_text(t!("start_page.if_not_there_is_an_empty_sprite"));
            if shown.changed() {
                page.stays = !page.on;
            }
        });
        if self.shows_only_canvas() {
            self.only_canvas_hint(ui);
        }
    }

    fn start_buttons(&mut self, ui: &mut Ui) {
        ui.label(RichText::new(t!("start_page.start")).font(theme::semibold(20.0)));
        let mut chosen = None;
        ui.horizontal_wrapped(|ui| {
            let size = vec2(0.0, BUTTON);
            let hint = |command| self.hint(ui.ctx(), command);
            let (new, open, folder) = (hint(Command::New), hint(Command::Open), hint(Command::OpenFolder));
            if primary_button_sized(ui, t!("start_page.new_sprite"), size).on_hover_text(new).clicked() {
                chosen = Some(Command::New);
            }
            for (label, hint, command) in
                [(t!("start_page.open_file"), open, Command::Open), (t!("start_page.open_folder"), folder, Command::OpenFolder)]
            {
                if ui.add(Button::new(label).min_size(size)).on_hover_text(hint).clicked() {
                    chosen = Some(command);
                }
            }
            #[cfg(target_arch = "wasm32")]
            if let Some(name) = self.left_folder().map(files::name)
                && ui.add(Button::new(t!("start_page.continue_in_name", name = name)).min_size(size)).on_hover_text(t!("start_page.opens_the_folder_and_the_tabs_of")).clicked()
            {
                self.open_left();
            }
            if self.can_recover() {
                let button = ui.add(Button::new(Command::RecoverWork.label()).min_size(size));
                if button.on_hover_text(t!("start_page.sprites_with_changes_that_were_not_saved")).clicked() {
                    chosen = Some(Command::RecoverWork);
                }
            }
        });
        self.command = self.command.or(chosen);
    }

    fn recent_lists(&mut self, ui: &mut Ui, files: &[PathBuf]) {
        let folders = self.recent.folders().to_vec();
        if files.is_empty() && folders.is_empty() {
            ui.colored_label(theme::colors().muted, t!("start_page.the_files_and_folders_you_open_are"));
            return;
        }
        let both = !files.is_empty() && !folders.is_empty();
        if both && ui.available_width() >= TWO_COLUMNS {
            ui.columns(2, |columns| {
                self.recent_list(&mut columns[0], t!("start_page.recent_files"), files, Command::OpenRecent);
                self.recent_list(&mut columns[1], t!("start_page.recent_folders"), &folders, Command::OpenRecentFolder);
            });
            return;
        }
        for (title, paths, command) in [
            (t!("start_page.recent_files"), files, Command::OpenRecent as fn(usize) -> Command),
            (t!("start_page.recent_folders"), &folders, Command::OpenRecentFolder),
        ] {
            if !paths.is_empty() {
                self.recent_list(ui, title, paths, command);
                ui.add_space(8.0);
            }
        }
    }

    fn recent_list(&mut self, ui: &mut Ui, title: &str, paths: &[PathBuf], command: fn(usize) -> Command) {
        ui.label(RichText::new(title).font(theme::semibold(13.0)));
        ui.spacing_mut().item_spacing.y = 2.0;
        for (place, (path, label)) in paths.iter().zip(recent::names(paths)).enumerate() {
            let command = command(place);
            if self.recent_row(ui, path, &label, matches!(command, Command::OpenRecentFolder(_))) {
                self.command = self.command.or(Some(command));
            }
        }
    }

    /// Returns whether it was clicked.
    fn recent_row(&mut self, ui: &mut Ui, path: &Path, label: &str, is_folder: bool) -> bool {
        let colors = theme::colors();
        let (rect, row) = ui.allocate_exact_size(vec2(ui.available_width(), ROW), Sense::click());
        row.widget_info(|| WidgetInfo::labeled(Role::Button, true, label));
        if ui.is_rect_visible(rect) {
            if row.hovered() || row.has_focus() {
                ui.painter().rect_filled(rect, theme::RADIUS, colors.raised);
            }
            let center = pos2(rect.left() + 6.0 + PICTURE / 2.0, rect.center().y);
            let picture = Rect::from_center_size(center, vec2(PICTURE, PICTURE));
            if is_folder {
                paint_icon(ui.painter(), picture, icon::FOLDER, 22.0, colors.muted);
            } else {
                self.paint_picture_of(ui, picture, path);
            }
            let left = picture.right() + 10.0;
            let line = |text: String, size: f32, color: Color32, y: f32| {
                let mut job = LayoutJob::simple_singleline(text, FontId::proportional(size), color);
                job.wrap = TextWrapping::truncate_at_width((rect.right() - 6.0 - left).max(0.0));
                let galley = ui.painter().layout_job(job);
                let pos = pos2(left, y - galley.size().y / 2.0);
                ui.painter().galley(pos, galley, color);
            };
            line(files::name(path), 13.0, colors.text, center.y - 8.0);
            let place = path.parent().map(|parent| parent.display().to_string());
            line(place.unwrap_or_default(), 11.0, colors.muted, center.y + 9.0);
        }
        row.on_hover_text(path.display().to_string()).clicked()
    }
}
