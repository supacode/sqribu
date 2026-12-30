//! The window with the settings: pages of them on the side, and a field that finds
//! them. What is about a tool is in the bar of that instead.

use eframe::egui::{
    self, Align, Align2, Button, Color32, Context, DragValue, Layout, Popup, Rect, Response, RichText, ScrollArea, Sense,
    Stroke, TextEdit, TextStyle, Ui, UiBuilder, WidgetInfo, accesskit::Role, vec2,
};
use serde::{Deserialize, Serialize};
use sprite_core::{Color, LABEL_COLORS};

use super::{
    App, GAP, checkerboard::CheckerboardDialog, enter_pressed, menu::Menu, open_with::With, recent, theme,
    value_drag::DragSettings, wheel::WheelSettings,
};
use crate::platform::IS_WEB;
use crate::{
    shown,
    widgets::{primary_button, slider, stepper, swatch, switch_row},
};

mod reset;
use reset::Resetting;

pub(super) const WIDTH: f32 = 700.0;
/// Of everything, if the window has room for it.
const HEIGHT: f32 = 600.0;
/// The title and the buttons.
const AROUND: f32 = 88.0;
const SIDE: f32 = 160.0;
const ROW: f32 = 28.0;
/// Color pickers would be huge otherwise.
const PICKER: f32 = 300.0;

/// How much memory the undo steps of a sprite may take, and which of them stay.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub(super) struct UndoSettings {
    pub(super) limited: bool,
    pub(super) megabytes: usize,
    /// Whether steps that were undone stay when something new is done.
    pub(super) branches: bool,
}

impl Default for UndoSettings {
    fn default() -> Self {
        Self { limited: false, megabytes: 200, branches: false }
    }
}

impl UndoSettings {
    pub(super) fn limit(self) -> Option<usize> {
        self.limited.then(|| self.megabytes.max(1).saturating_mul(1 << 20))
    }
}

/// What to do with an image whose name has a number, if there are more like it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(super) enum Series {
    #[default]
    Ask,
    Always,
    Never,
}

/// Settings that belong to nothing else that is kept.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(super) struct Options {
    /// How long the pointer has to stay for a tip, in milliseconds.
    pub(super) tip_delay: usize,
    pub(super) series: Series,
    /// Whether exports ask before they take the place of other files.
    pub(super) asks_to_replace: bool,
    /// Whether the wheel zooms around the middle of the canvas, not the pointer.
    pub(super) wheel_zooms_center: bool,
    /// The other way around for the commands, which keys are for.
    pub(super) keys_zoom_pointer: bool,
    /// Whether taking a color goes back from a brush with a picture.
    pub(super) picking_drops_brush: bool,
    /// Whether deleting what is selected also ends the selection.
    pub(super) clear_deselects: bool,
    /// Whether a double click selects a cell of the grid.
    pub(super) double_click_selects: bool,
    /// Whether opening an animation brings up the timeline.
    pub(super) shows_timeline: bool,
    /// Without one, it is that of the interface.
    pub(super) guide_color: Option<Color>,
    /// Without one, each new slice has another.
    pub(super) slice_color: Option<Color>,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            tip_delay: 500,
            series: Series::Ask,
            asks_to_replace: true,
            wheel_zooms_center: false,
            keys_zoom_pointer: false,
            picking_drops_brush: false,
            clear_deselects: false,
            double_click_selects: true,
            shows_timeline: true,
            guide_color: None,
            slice_color: None,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
enum Page {
    #[default]
    General,
    Files,
    Colors,
    Canvas,
    Cursor,
    Selection,
    Timeline,
    Checkerboard,
    Grid,
    Guides,
    Undo,
    Mouse,
    Dragging,
    Extensions,
    Reset,
}

impl Page {
    /// With what can be found on them. Those that only show at times are left out.
    const ALL: [(Self, &'static str, &'static [&'static str]); 15] = [
        (Self::General, key!("settings.general"), &[key!("extensions.themes.theme"), key!("interface_size.title"), key!("interface_font.title"), key!("interface_font.size"), key!("settings.tooltip_delay"), key!("settings.start_page")]),
        (
            Self::Files,
            key!("settings.files"),
            &[
                key!("settings.recent_files"),
                key!("settings.numbered_images"),
                key!("settings.ask_before_moving"),
                key!("settings.ask_before_replacing"),
                key!("settings.back_up"),
                key!("settings.back_up_every"),
            ],
        ),
        (
            Self::Colors,
            key!("settings.colors"),
            &[key!("color_settings.working_profile"), key!("color_settings.files_with_profile"), key!("color_settings.files_without_profile"), key!("color_settings.window"), key!("settings.compare_colors_by"), key!("settings.compare_roughly")],
        ),
        (
            Self::Canvas,
            key!("settings.canvas"),
            &[
                key!("settings.scroll_bars"),
                key!("settings.scroll_at_edges"),
                key!("settings.smooth_zoom"),
                key!("settings.zoom_wheel_at_middle"),
                key!("settings.zoom_keys_at_pointer"),
                key!("settings.flash_layer"),
                key!("settings.dim_other_layers"),
            ],
        ),
        (
            Self::Cursor,
            key!("settings.cursor"),
            &[key!("cursor.crosshair"), key!("brush_preview.title"), key!("cursor.one_color"), key!("settings.picking_drops_brush")],
        ),
        (
            Self::Selection,
            key!("settings.selection"),
            &[
                key!("settings.show_edges"),
                key!("selection_settings.drag_edges"),
                key!("selection_settings.cover_with_empty_pixels"),
                key!("selection_settings.cover_with_background"),
                key!("settings.deselect_after_deleting"),
                key!("settings.double_click_selects_cell"),
            ],
        ),
        (
            Self::Timeline,
            key!("settings.timeline"),
            &[
                key!("settings.animation_timeline"),
                key!("settings.return_to_start"),
                key!("settings.first_frame_number"),
                key!("timeline_settings.show_artwork"),
                key!("timeline_settings.enlarge_on_hover"),
            ],
        ),
        (Self::Checkerboard, key!("settings.checkerboard"), &[key!("checkerboard.cell_size"), key!("checkerboard.zoom_with_sprite"), key!("settings.first_color"), key!("settings.second_color")]),
        (
            Self::Grid,
            key!("settings.grid"),
            &[key!("grid.show"), key!("grid.snap"), key!("settings.grid_opacity"), key!("grid.pixel_grid.label"), key!("settings.pixel_grid_opacity")],
        ),
        (Self::Guides, key!("settings.guides_and_slices"), &[key!("settings.show_guides"), key!("settings.guide_color"), key!("settings.always_show_slices"), key!("settings.slice_color")]),
        (Self::Undo, key!("settings.undo"), &[key!("settings.keep_undone_steps"), key!("settings.limit_undo")]),
        (
            Self::Mouse,
            key!("settings.mouse"),
            &[key!("right_click.opens_menus"), key!("right_click.right_drag"), key!("wheel.plain_wheel"), key!("wheel.shift_wheel"), key!("wheel.alt_wheel")],
        ),
        (Self::Dragging, key!("settings.dragging"), &[key!("value_drag.sideways"), key!("value_drag.up_or_down")]),
        (Self::Extensions, key!("settings.extensions"), &[key!("extensions.window.manage")]),
        (Self::Reset, key!("settings.reset"), &[key!("settings.reset.all_settings"), key!("settings.reset.tools"), key!("settings.reset.shortcuts"), key!("settings.reset.layout")]),
    ];
}

/// The window while it is open.
#[derive(Default)]
pub(super) struct SettingsDialog {
    page: Page,
    search: String,
    checkerboard: CheckerboardDialog,
    resetting: Resetting,
}

/// A number with a unit behind a label. The buttons are for small numbers.
fn number_row(ui: &mut Ui, label: &str, value: &mut usize, range: std::ops::RangeInclusive<usize>, unit: &str) {
    ui.horizontal(|ui| {
        let text = ui.label(label).id;
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            // As wide as the longest unit in any font, so that the numbers line up.
            let font = TextStyle::Body.resolve(ui.style());
            let longest = ui.painter().layout_no_wrap(t!("settings.minutes").to_owned(), font, Color32::PLACEHOLDER).size().x;
            let width = longest.ceil().max(52.0);
            ui.allocate_ui_with_layout(vec2(width, 28.0), Layout::left_to_right(Align::Center), |ui| {
                ui.set_min_width(width);
                ui.colored_label(theme::colors().muted, unit);
            });
            if *range.end() > 100 {
                ui.add_sized(vec2(92.0, 28.0), DragValue::new(value).range(range)).labelled_by(text);
            } else {
                stepper(ui, value, range, text, &label.to_lowercase());
            }
        });
    });
}

/// A row of a list to choose from. `note` is at its end.
fn list_row(ui: &mut Ui, role: Role, label: &str, note: &str, selected: bool) -> Response {
    let colors = theme::colors();
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), ROW), Sense::click());
    let fill = match (selected, response.hovered() || response.has_focus()) {
        (true, _) => colors.hover,
        (false, true) => colors.raised,
        (false, false) => Color32::TRANSPARENT,
    };
    let painter = ui.painter();
    painter.rect_filled(rect, theme::RADIUS, fill);
    let font = TextStyle::Body.resolve(ui.style());
    painter.text(rect.left_center() + vec2(8.0, 0.0), Align2::LEFT_CENTER, label, font.clone(), colors.text);
    painter.text(rect.right_center() - vec2(8.0, 0.0), Align2::RIGHT_CENTER, note, font, colors.muted);
    response.widget_info(|| WidgetInfo::selected(role, true, selected, label));
    response
}

fn search_id() -> egui::Id {
    egui::Id::unique("search settings")
}

fn title(ui: &mut Ui, text: &str) {
    ui.add_space(8.0);
    ui.label(RichText::new(text).font(theme::semibold(13.0)));
}

/// One of a few colors, or none for what is `usual`. `drawing` is there as well.
fn color_row(ui: &mut Ui, label: &str, usual: &str, color: &mut Option<Color>, drawing: Color) {
    let mut colors = LABEL_COLORS.to_vec();
    colors.extend([[0, 0, 0, 255], [255, 255, 255, 255]]);
    let [r, g, b, _] = drawing;
    for other in color.iter().copied().chain([[r, g, b, 255]]) {
        if !colors.contains(&other) {
            colors.push(other);
        }
    }
    ui.push_id(label, |ui| {
        ui.label(label);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            let stroke = if color.is_none() { Stroke::new(1.5, theme::colors().accent) } else { Stroke::NONE };
            if ui.add(Button::new(usual).stroke(stroke).selected(color.is_none())).clicked() {
                *color = None;
            }
            ui.add_space(4.0);
            for other in colors {
                let chosen = *color == Some(other);
                if shown::as_interface(|| swatch(ui, other, 22.0, chosen, Sense::click())).clicked() {
                    *color = Some(other);
                }
            }
        });
    });
}

impl App {
    /// The names of all settings with those of their pages.
    pub fn settings_by_page() -> impl Iterator<Item = (&'static str, Vec<&'static str>)> {
        Page::ALL.into_iter().map(|(_, name, settings)| (t!(name), settings.iter().map(|setting| t!(*setting)).collect()))
    }

    pub(super) fn follow_tip_delay(&self, ctx: &Context) {
        let delay = self.options.tip_delay as f32 / 1000.0;
        if ctx.global_style().interaction.tooltip_delay != delay {
            ctx.global_style_mut(|style| style.interaction.tooltip_delay = delay);
        }
    }

    /// Changes count right away, except for the limit, see [`Self::limit_undo`].
    pub(super) fn settings_dialog(&mut self, ui: &mut Ui, about: &mut SettingsDialog) -> bool {
        // The list of fonts has a use for Enter itself.
        let mut enter = enter_pressed(ui.ctx()) && !Popup::is_any_open(ui.ctx()) && !about.resetting.asks;
        ui.heading(t!("settings.settings"));
        ui.add_space(8.0);
        let room = ui.ctx().content_rect().height() - 2.0 * (20.0 + GAP);
        // Always as high, so that nothing moves from page to page.
        let size = vec2(ui.available_width(), (room.min(HEIGHT) - AROUND).max(120.0));
        let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
        let side = Rect::from_min_size(rect.min, vec2(SIDE, rect.height()));
        let page = rect.with_min_x(side.right() + 32.0);
        let line = (side.right() + page.left()) / 2.0;
        ui.painter().vline(line, rect.y_range(), Stroke::new(1.0, theme::colors().line));

        ui.scope_builder(UiBuilder::new().max_rect(side), |ui| self.settings_pages(ui, about));
        let words = about.search.to_lowercase();
        let words: Vec<&str> = words.split_whitespace().collect();
        let searches = !words.is_empty();
        ui.scope_builder(UiBuilder::new().max_rect(page), |ui| {
            // Room for the bar.
            let width = page.width() - 14.0;
            ScrollArea::vertical().id_salt(("settings", about.page, searches)).auto_shrink(false).show(ui, |ui| {
                ui.set_width(width);
                ui.spacing_mut().item_spacing.y = 4.0;
                if searches {
                    let first = std::mem::take(&mut enter);
                    self.found_settings(ui, about, &words, first);
                } else {
                    self.settings_page(ui, about);
                }
            });
        });
        ui.add_space(12.0);
        ui.horizontal(|ui| {
            if !searches {
                self.reset_page_button(ui, about);
            }
            ui.with_layout(Layout::right_to_left(Align::Min), |ui| primary_button(ui, t!("common.done")).clicked()).inner
        })
        .inner
            || enter
    }

    fn settings_pages(&mut self, ui: &mut Ui, about: &mut SettingsDialog) {
        let field = TextEdit::singleline(&mut about.search).id(search_id()).hint_text(t!("settings.search")).align(Align2::LEFT_CENTER);
        let field = ui.add_sized(vec2(SIDE, 30.0), field);
        field.widget_info(|| WidgetInfo::labeled(Role::TextInput, true, t!("settings.search.label")));
        ui.add_space(4.0);
        ScrollArea::vertical().id_salt("settings pages").auto_shrink(false).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            for (page, name, _) in Page::ALL {
                if page == Page::Reset {
                    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 7.0), Sense::hover());
                    ui.painter().hline(rect.x_range(), rect.center().y, Stroke::new(1.0, theme::colors().line));
                }
                let selected = page == about.page && about.search.trim().is_empty();
                if list_row(ui, Role::Tab, t!(name), "", selected).clicked() {
                    about.page = page;
                    about.search.clear();
                    about.resetting = Resetting::default();
                }
            }
        });
    }

    /// Everything with all of the words in its name or in that of its page. Clicking
    /// goes there, and so does Enter to the first one.
    fn found_settings(&mut self, ui: &mut Ui, about: &mut SettingsDialog, words: &[&str], enter: bool) {
        let all = Page::ALL.into_iter().flat_map(|(page, name, settings)| settings.iter().map(move |setting| (page, t!(name), t!(*setting))));
        let found = all.filter(|(_, name, setting)| {
            let text = format!("{setting} {name}").to_lowercase();
            words.iter().all(|word| text.contains(word))
        });
        let found: Vec<_> = found.collect();
        if found.is_empty() {
            // Enter has left the field.
            if enter {
                ui.memory_mut(|memory| memory.request_focus(search_id()));
            }
            ui.colored_label(theme::colors().muted, t!("settings.nothing_found"));
        }
        for (place, (page, name, setting)) in found.into_iter().enumerate() {
            let clicked = list_row(ui, Role::Button, setting, name, false).clicked();
            if clicked || (enter && place == 0) {
                about.page = page;
                about.search.clear();
                about.resetting = Resetting::default();
            }
        }
    }

    fn settings_page(&mut self, ui: &mut Ui, about: &mut SettingsDialog) {
        match about.page {
            Page::General => self.general_settings(ui),
            Page::Files => self.file_settings(ui),
            Page::Colors => {
                self.color_settings(ui);
                title(ui, t!("settings.closest_colors"));
                self.matching_rows(ui);
            }
            Page::Canvas => self.canvas_settings(ui),
            Page::Cursor => self.cursor_settings(ui),
            Page::Selection => self.selection_page(ui),
            Page::Timeline => {
                switch_row(ui, &mut self.options.shows_timeline, t!("settings.animation_timeline"))
                    .on_hover_text(t!("settings.animation_timeline.hint"));
                switch_row(ui, &mut self.playback.returns, t!("settings.return_to_start"))
                    .on_hover_text(t!("settings.return_to_start.hint"));
                self.timeline_rows(ui);
            }
            Page::Checkerboard => self.checkerboard_rows(ui, &mut about.checkerboard),
            Page::Grid => self.grid_rows(ui),
            Page::Guides => self.guide_settings(ui),
            Page::Undo => self.undo_settings_rows(ui),
            Page::Mouse => {
                self.right_button_rows(ui);
                ui.add_space(8.0);
                self.wheel_rows(ui);
            }
            Page::Dragging => self.value_drag_rows(ui),
            Page::Extensions => self.extension_rows(ui),
            Page::Reset => self.reset_page(ui, &mut about.resetting),
        }
    }

    /// What some pages have at the bottom.
    fn reset_page_button(&mut self, ui: &mut Ui, about: &SettingsDialog) {
        match about.page {
            Page::General => self.reset_font_button(ui),
            Page::Checkerboard => self.reset_checkerboard_button(ui, &about.checkerboard, vec2(64.0, 28.0)),
            Page::Mouse => {
                let changed = self.wheel != WheelSettings::default();
                if ui.add_enabled(changed, Button::new(t!("settings.reset_wheel"))).clicked() {
                    self.wheel = WheelSettings::default();
                }
            }
            Page::Dragging => {
                let changed = self.value_drags != DragSettings::default();
                if ui.add_enabled(changed, Button::new(t!("settings.reset_dragging"))).clicked() {
                    self.value_drags = DragSettings::default();
                }
            }
            _ => {}
        }
    }

    /// A list to choose from behind a label.
    pub(super) fn choice_row(&mut self, ui: &mut Ui, label: &str, menu: Menu<usize>) -> Option<usize> {
        ui.horizontal(|ui| {
            let text = ui.label(label).id;
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| self.drop_down(ui, label, 160.0, text, menu)).inner
        })
        .inner
    }

    fn general_settings(&mut self, ui: &mut Ui) {
        self.look_row(ui);
        self.scale_row(ui);
        self.font_rows(ui);
        number_row(ui, t!("settings.tooltip_delay"), &mut self.options.tip_delay, 0..=3000, "ms");
        let page = switch_row(ui, &mut self.start_page.on, t!("settings.start_page"))
            .on_hover_text(t!("settings.start_page.hint"));
        if page.changed() {
            self.start_page.stays = false;
        }
        self.trusted_scripts_row(ui);
        if let Some(folder) = self.settings_folder().filter(|_| !IS_WEB) {
            ui.add_space(8.0);
            if ui.button(t!("settings.open_settings_folder")).on_hover_text(folder.display().to_string()).clicked() {
                self.open_with(&folder, With::Default);
            }
        }
    }

    fn file_settings(&mut self, ui: &mut Ui) {
        let mut most = self.recent.most();
        number_row(ui, t!("settings.recent_files"), &mut most, 0..=recent::MOST, t!("settings.backups.kept"));
        if most != self.recent.most() {
            self.recent.keep(most);
        }
        ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
            let button = Button::new(t!("settings.clear_recent_files"));
            if ui.add_enabled(!self.recent.is_empty(), button).clicked() {
                self.recent.clear();
            }
        });
        title(ui, t!("settings.opening_and_replacing"));
        let all = [(Series::Ask, t!("settings.numbered_images.ask")), (Series::Always, t!("settings.numbered_images.open_as_animation")), (Series::Never, t!("settings.numbered_images.open_separately"))];
        let mut menu = Menu::default();
        for (place, (series, name)) in all.iter().enumerate() {
            menu.choice(name, *series == self.options.series, place);
        }
        if let Some(place) = self.choice_row(ui, t!("settings.numbered_images"), menu) {
            self.options.series = all[place].0;
        }
        let mut asks = !self.moves_without_asking;
        switch_row(ui, &mut asks, t!("settings.ask_before_moving")).on_hover_text(t!("settings.ask_before_moving.hint"));
        self.moves_without_asking = !asks;
        switch_row(ui, &mut self.options.asks_to_replace, t!("settings.ask_before_replacing"));
        title(ui, t!("settings.backups"));
        let backups = &mut self.backups.settings;
        switch_row(ui, &mut backups.on, t!("settings.back_up"))
            .on_hover_text(t!("settings.backups.hint"));
        if backups.on {
            number_row(ui, t!("settings.back_up_every"), &mut backups.minutes, 1..=60, t!("settings.minutes"));
        }
    }

    fn canvas_settings(&mut self, ui: &mut Ui) {
        let (display, options) = (&mut self.display, &mut self.options);
        switch_row(ui, &mut display.scroll_bars, t!("settings.scroll_bars"))
            .on_hover_text(t!("settings.scroll_bars.hint"));
        switch_row(ui, &mut display.edge_scroll, t!("settings.scroll_at_edges"))
            .on_hover_text(t!("settings.scroll_at_edges.hint"));
        switch_row(ui, &mut display.smooth, t!("settings.smooth_zoom"))
            .on_hover_text(t!("settings.smooth_zoom.hint"));
        title(ui, t!("settings.zoom"));
        switch_row(ui, &mut options.wheel_zooms_center, t!("settings.zoom_wheel_at_middle"))
            .on_hover_text(t!("settings.zoom_middle.hint"));
        switch_row(ui, &mut options.keys_zoom_pointer, t!("settings.zoom_keys_at_pointer"))
            .on_hover_text(t!("settings.zoom_keys_at_pointer.hint"));
        title(ui, t!("settings.layers"));
        switch_row(ui, &mut display.flash, t!("settings.flash_layer"));
        switch_row(ui, &mut self.dimming.on, t!("settings.dim_other_layers"));
        if self.dimming.on {
            ui.horizontal(|ui| {
                let label = ui.label(t!("settings.dimmed_opacity")).id;
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let percent = &mut self.dimming.percent;
                    ui.add_sized([54.0, 28.0], DragValue::new(percent).range(0..=100).suffix("%")).labelled_by(label);
                    ui.spacing_mut().slider_width = 120.0;
                    slider(ui, egui::Slider::new(percent, 0..=100).show_value(false)).labelled_by(label);
                });
            });
        }
    }

    fn cursor_settings(&mut self, ui: &mut Ui) {
        self.brush_preview_row(ui);
        switch_row(ui, &mut self.options.picking_drops_brush, t!("settings.picking_drops_brush"))
            .on_hover_text(t!("settings.picking_drops_brush.hint"));
        self.cursor_rows(ui, PICKER);
    }

    fn selection_page(&mut self, ui: &mut Ui) {
        switch_row(ui, &mut self.display.selection, t!("settings.show_edges"));
        self.selection_rows(ui);
        switch_row(ui, &mut self.options.clear_deselects, t!("settings.deselect_after_deleting"))
            .on_hover_text(t!("settings.deselect_after_deleting.hint"));
        switch_row(ui, &mut self.options.double_click_selects, t!("settings.double_click_selects_cell"))
            .on_hover_text(t!("settings.double_click_selects_cell.hint"));
    }

    fn guide_settings(&mut self, ui: &mut Ui) {
        let drawing = self.primary();
        switch_row(ui, &mut self.display.guides, t!("settings.show_guides"))
            .on_hover_text(t!("settings.guides.hint"));
        color_row(ui, t!("settings.guide_color"), t!("settings.usual"), &mut self.options.guide_color, drawing);
        ui.add_space(8.0);
        switch_row(ui, &mut self.display.slices, t!("settings.always_show_slices")).on_hover_text(t!("settings.show_edges.hint"));
        color_row(ui, t!("settings.slice_color"), t!("settings.different"), &mut self.options.slice_color, drawing);
    }

    fn undo_settings_rows(&mut self, ui: &mut Ui) {
        let undo = &mut self.undo_settings;
        switch_row(ui, &mut undo.branches, t!("settings.keep_undone_steps"))
            .on_hover_text(t!("settings.keep_undone_steps.hint"));
        switch_row(ui, &mut undo.limited, t!("settings.limit_undo"))
            .on_hover_text(t!("settings.undo_limit.hint"));
        if undo.limited {
            number_row(ui, t!("settings.undo_limit"), &mut undo.megabytes, 1..=100_000, "MB");
        }
    }
}
