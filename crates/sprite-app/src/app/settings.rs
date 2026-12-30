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
        (Self::General, "General", &["Theme", "Interface size", "Interface font", "Letter size", "Tips appear after", "Start page"]),
        (
            Self::Files,
            "Files",
            &[
                "Recent files and folders",
                "Images with numbers",
                "Ask before moving files",
                "Ask before exports replace files",
                "Back up unsaved changes",
                "Back up every",
            ],
        ),
        (
            Self::Colors,
            "Colors",
            &["Working profile", "Files with a profile", "Files without one", "Window", "Compare colors by", "Compare them roughly"],
        ),
        (
            Self::Canvas,
            "Canvas",
            &[
                "Scroll bars",
                "Scroll at the edges",
                "Smooth when zoomed out",
                "Wheel zooms around the middle",
                "Keys zoom around the pointer",
                "Flash the layer that is chosen",
                "Dim other layers",
            ],
        ),
        (
            Self::Cursor,
            "Cursor",
            &["Crosshair", "Brush preview", "One color for crosshair and edges", "Picking a color puts custom brushes away"],
        ),
        (
            Self::Selection,
            "Selection",
            &[
                "Show the edges",
                "Drag the edges on their own",
                "Cover with empty pixels",
                "Cover with the background color",
                "Deselect after deleting",
                "Double-click selects a grid cell",
            ],
        ),
        (
            Self::Timeline,
            "Timeline",
            &[
                "Show it for animations",
                "Go back when playback stops",
                "Number of the first frame",
                "Show the artwork of cels",
                "Enlarge the one pointed at",
            ],
        ),
        (Self::Checkerboard, "Checkerboard", &["Cell size", "Zoom with the sprite", "First color", "Second color"]),
        (
            Self::Grid,
            "Grid",
            &["Show the grid", "Snap to the grid", "Grid opacity", "Lines between pixels", "Pixel grid opacity"],
        ),
        (Self::Guides, "Guides and Slices", &["Show guides", "Color of guides", "Always show slices", "Color of new slices"]),
        (Self::Undo, "Undo", &["Keep steps that were undone", "Limit the memory for undo"]),
        (
            Self::Mouse,
            "Mouse",
            &["Right-click opens menus", "Right drag", "Wheel", "Shift wheel", "Alt wheel"],
        ),
        (Self::Dragging, "Dragging", &["Sideways", "Up or down"]),
        (Self::Extensions, "Extensions", &["Manage Extensions…"]),
        (Self::Reset, "Reset", &["All settings", "Tools", "Keyboard shortcuts", "Layout of the sections"]),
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
            let longest = ui.painter().layout_no_wrap("minutes".to_owned(), font, Color32::PLACEHOLDER).size().x;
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
    pub fn settings_by_page() -> impl Iterator<Item = (&'static str, &'static [&'static str])> {
        Page::ALL.into_iter().map(|(_, name, settings)| (name, settings))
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
        ui.heading("Settings");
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
            ui.with_layout(Layout::right_to_left(Align::Min), |ui| primary_button(ui, "Done").clicked()).inner
        })
        .inner
            || enter
    }

    fn settings_pages(&mut self, ui: &mut Ui, about: &mut SettingsDialog) {
        let field = TextEdit::singleline(&mut about.search).id(search_id()).hint_text("Search").align(Align2::LEFT_CENTER);
        let field = ui.add_sized(vec2(SIDE, 30.0), field);
        field.widget_info(|| WidgetInfo::labeled(Role::TextInput, true, "Search settings"));
        ui.add_space(4.0);
        ScrollArea::vertical().id_salt("settings pages").auto_shrink(false).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            for (page, name, _) in Page::ALL {
                if page == Page::Reset {
                    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 7.0), Sense::hover());
                    ui.painter().hline(rect.x_range(), rect.center().y, Stroke::new(1.0, theme::colors().line));
                }
                let selected = page == about.page && about.search.trim().is_empty();
                if list_row(ui, Role::Tab, name, "", selected).clicked() {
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
        let all = Page::ALL.into_iter().flat_map(|(page, name, settings)| settings.iter().map(move |setting| (page, name, *setting)));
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
            ui.colored_label(theme::colors().muted, "No setting has that in its name.");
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
                title(ui, "Closest colors in a palette");
                self.matching_rows(ui);
            }
            Page::Canvas => self.canvas_settings(ui),
            Page::Cursor => self.cursor_settings(ui),
            Page::Selection => self.selection_page(ui),
            Page::Timeline => {
                switch_row(ui, &mut self.options.shows_timeline, "Show it for animations")
                    .on_hover_text("When a sprite with more than one frame is opened");
                switch_row(ui, &mut self.playback.returns, "Go back when playback stops")
                    .on_hover_text("To the frame that it was started from");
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
                if ui.add_enabled(changed, Button::new("Reset Wheel")).clicked() {
                    self.wheel = WheelSettings::default();
                }
            }
            Page::Dragging => {
                let changed = self.value_drags != DragSettings::default();
                if ui.add_enabled(changed, Button::new("Reset Dragging")).clicked() {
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
        number_row(ui, "Tips appear after", &mut self.options.tip_delay, 0..=3000, "ms");
        let page = switch_row(ui, &mut self.start_page.on, "Start page")
            .on_hover_text("While nothing is open. Without it there is an empty sprite to draw on");
        if page.changed() {
            self.start_page.stays = false;
        }
        self.trusted_scripts_row(ui);
        if let Some(folder) = self.settings_folder() {
            ui.add_space(8.0);
            if ui.button("Open Settings Folder").on_hover_text(folder.display().to_string()).clicked() {
                self.open_with(&folder, With::Default);
            }
        }
    }

    fn file_settings(&mut self, ui: &mut Ui) {
        let mut most = self.recent.most();
        number_row(ui, "Recent files and folders", &mut most, 0..=recent::MOST, "of each");
        if most != self.recent.most() {
            self.recent.keep(most);
        }
        ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
            let button = Button::new("Clear Recent Files");
            if ui.add_enabled(!self.recent.is_empty(), button).clicked() {
                self.recent.clear();
            }
        });
        title(ui, "Opening and replacing");
        let all = [(Series::Ask, "Ask"), (Series::Always, "Open as an animation"), (Series::Never, "Open on their own")];
        let mut menu = Menu::default();
        for (place, (series, name)) in all.iter().enumerate() {
            menu.choice(name, *series == self.options.series, place);
        }
        if let Some(place) = self.choice_row(ui, "Images with numbers", menu) {
            self.options.series = all[place].0;
        }
        let mut asks = !self.moves_without_asking;
        switch_row(ui, &mut asks, "Ask before moving files").on_hover_text("When they are dragged to a folder in the Files section");
        self.moves_without_asking = !asks;
        switch_row(ui, &mut self.options.asks_to_replace, "Ask before exports replace files");
        title(ui, "Backups");
        let backups = &mut self.backups.settings;
        switch_row(ui, &mut backups.on, "Back up unsaved changes")
            .on_hover_text("After a crash, the next start offers to open them");
        if backups.on {
            number_row(ui, "Back up every", &mut backups.minutes, 1..=60, "minutes");
        }
    }

    fn canvas_settings(&mut self, ui: &mut Ui) {
        let (display, options) = (&mut self.display, &mut self.options);
        switch_row(ui, &mut display.scroll_bars, "Scroll bars")
            .on_hover_text("Only while the sprite is larger than what can be seen of it");
        switch_row(ui, &mut display.edge_scroll, "Scroll at the edges")
            .on_hover_text("While something is drawn, selected or moved past an edge of the canvas");
        switch_row(ui, &mut display.smooth, "Smooth when zoomed out")
            .on_hover_text("Mixes pixels when there are too many of them for the screen");
        title(ui, "Zoom");
        switch_row(ui, &mut options.wheel_zooms_center, "Wheel zooms around the middle")
            .on_hover_text("Of the canvas, instead of around the pointer");
        switch_row(ui, &mut options.keys_zoom_pointer, "Keys zoom around the pointer")
            .on_hover_text("While it is over the canvas, instead of around the middle");
        title(ui, "Layers");
        switch_row(ui, &mut display.flash, "Flash the layer that is chosen");
        switch_row(ui, &mut self.dimming.on, "Dim other layers");
        if self.dimming.on {
            ui.horizontal(|ui| {
                let label = ui.label("Opacity of the others").id;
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
        switch_row(ui, &mut self.options.picking_drops_brush, "Picking a color puts custom brushes away")
            .on_hover_text("The next stroke is with a square or round one then, in that color");
        self.cursor_rows(ui, PICKER);
    }

    fn selection_page(&mut self, ui: &mut Ui) {
        switch_row(ui, &mut self.display.selection, "Show the edges");
        self.selection_rows(ui);
        switch_row(ui, &mut self.options.clear_deselects, "Deselect after deleting")
            .on_hover_text("When what is selected gets deleted");
        switch_row(ui, &mut self.options.double_click_selects, "Double-click selects a grid cell")
            .on_hover_text("With the marquees and the lasso");
    }

    fn guide_settings(&mut self, ui: &mut Ui) {
        let drawing = self.primary();
        switch_row(ui, &mut self.display.guides, "Show guides")
            .on_hover_text("Distances and what something lines up with, while it is moved");
        color_row(ui, "Color of guides", "Usual", &mut self.options.guide_color, drawing);
        ui.add_space(8.0);
        switch_row(ui, &mut self.display.slices, "Always show slices").on_hover_text("If not, only with their own tool");
        color_row(ui, "Color of new slices", "Different", &mut self.options.slice_color, drawing);
    }

    fn undo_settings_rows(&mut self, ui: &mut Ui) {
        let undo = &mut self.undo_settings;
        switch_row(ui, &mut undo.branches, "Keep steps that were undone")
            .on_hover_text("Also when something new is done. The undo history goes back to them");
        switch_row(ui, &mut undo.limited, "Limit the memory for undo")
            .on_hover_text("For each sprite. The oldest steps go first");
        if undo.limited {
            number_row(ui, "Use at most", &mut undo.megabytes, 1..=100_000, "MB");
        }
    }
}
