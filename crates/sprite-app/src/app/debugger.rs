//! The window of the debugger: the text of a script with its breakpoints, and where a
//! script has stopped, with its variables.

use std::path::Path;

use eframe::egui::{
    self, Align2, Context, FontId, Id, Key, Rect, RichText, ScrollArea, Sense, Ui, UiBuilder, Vec2, WidgetInfo, accesskit::Role, pos2, vec2,
};
use egui_phosphor::regular as icon;

use super::{
    App, GAP,
    menu::Menu,
    scripts::{Next, Row, Why, short_name},
    theme,
};
use crate::widgets::{icon_button, paint_icon, toggle_button};

const TITLE: &str = key!("debugger.debugger");
const FIELD: f32 = 28.0;
/// Of rows in lists.
const ROW: f32 = 20.0;
/// Around what is in the parts.
const INSIDE: f32 = 6.0;
/// Longer lines are cut.
const LONGEST: usize = 400;

/// A part of the window with a background of its own.
fn part(ui: &mut Ui, name: &str, rect: Rect, add: impl FnOnce(&mut Ui)) {
    ui.painter().rect_filled(rect, theme::RADIUS, theme::colors().window);
    let mut inside = ui.new_child(UiBuilder::new().id_salt(name).max_rect(rect.shrink(INSIDE)));
    inside.set_clip_rect(rect.intersect(ui.clip_rect()));
    inside.spacing_mut().item_spacing = Vec2::ZERO;
    add(&mut inside);
}

fn heading(ui: &Ui, at: egui::Pos2, text: &str) {
    ui.painter().text(at, Align2::LEFT_CENTER, text, theme::semibold(12.0), theme::colors().muted);
}

/// Cuts a text to a width, with a sign for that.
fn fitted(ui: &Ui, text: &str, font: &FontId, color: egui::Color32, width: f32) -> std::sync::Arc<egui::Galley> {
    let mut job = egui::text::LayoutJob::simple_singleline(text.to_owned(), font.clone(), color);
    job.wrap = egui::text::TextWrapping::truncate_at_width(width.max(0.0));
    ui.painter().layout_job(job)
}

impl App {
    /// Shows it if it is open.
    pub(super) fn debugger(&mut self, ctx: &Context) {
        if !self.scripts.debugger.open {
            return;
        }
        self.follow_source();
        let area = ctx.content_rect();
        let most = area.size() - vec2(2.0 * GAP, 2.0 * GAP);
        let size = vec2(820.0, 480.0).min(most);
        let blocked = self.dialog.is_some();
        let shown = egui::Window::new(t!(TITLE))
            .id(Id::unique("debugger"))
            .title_bar(false)
            .frame(theme::floating(12, 10))
            .default_pos(pos2(area.center().x - size.x / 2.0, area.bottom() - size.y - 64.0))
            .default_size(size)
            .min_size(vec2(520.0, 320.0).min(most))
            .max_size(most)
            .resizable(true)
            .enabled(!blocked)
            .show(ctx, |ui| self.debugger_content(ui));
        let comes_up = &mut self.scripts.debugger.comes_up;
        if *comes_up > 0
            && let Some(shown) = shown
        {
            *comes_up -= 1;
            ctx.move_to_top(shown.response.layer_id);
            ctx.request_repaint();
        }
    }

    fn debugger_content(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            ui.heading(t!(TITLE));
            ui.add_space(8.0);
            ui.spacing_mut().item_spacing.x = 2.0;
            self.debugger_buttons(ui);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if icon_button(ui, icon::X, t!("debugger.close_debugger"), "", true).clicked() {
                    self.toggle_debugger();
                }
                ui.add_space(8.0);
                self.choose_source(ui);
            });
        });
        self.debugger_state(ui);
        let area = ui.available_rect_before_wrap();
        let side = (area.width() * 0.42).clamp(220.0, 420.0);
        let (left, right) = area.split_left_right_at_x(area.right() - side - 8.0);
        let right = right.with_min_x(right.left() + 8.0);
        part(ui, "source", left, |ui| self.source_view(ui));

        const HEADING: f32 = 22.0;
        let said = if self.scripts.debugger.said.is_empty() { 0.0 } else { (area.height() * 0.2).clamp(3.0 * ROW, 6.0 * ROW) };
        let stack = (area.height() * 0.24).clamp(3.0 * ROW, 8.0 * ROW);
        let row = |top: f32, height: f32| Rect::from_min_size(pos2(right.left(), top), vec2(right.width(), height));
        let stack = row(right.top() + HEADING, stack);
        heading(ui, pos2(right.left() + 2.0, right.top() + HEADING / 2.0 - 1.0), t!("debugger.stack"));
        part(ui, "stack", stack, |ui| self.stack_view(ui));
        let field = row(right.bottom() - FIELD, FIELD);
        let said = row(field.top() - said - 4.0, said);
        let top = stack.bottom() + HEADING + 2.0;
        heading(ui, pos2(right.left() + 2.0, top - HEADING / 2.0 - 1.0), t!("debugger.variables"));
        let bottom = if said.height() > 0.0 { said.top() } else { field.top() } - 4.0;
        part(ui, "variables", row(top, (bottom - top).max(ROW)), |ui| self.variables_view(ui));
        if said.height() > 0.0 {
            part(ui, "said", said, |ui| self.said_view(ui));
        }
        let mut inside = ui.new_child(UiBuilder::new().id_salt("field").max_rect(field));
        self.evaluation_field(&mut inside, field.size());
        ui.allocate_rect(area, Sense::hover());
    }

    fn debugger_buttons(&mut self, ui: &mut Ui) {
        let on = self.is_debugging();
        if toggle_button(ui, icon::BUG, t!("debugger.debug_scripts"), t!("debugger.scripts_stop_at_their_first_line_at"), on, true).clicked() {
            self.set_debugging(!on);
        }
        ui.add_space(6.0);
        let stopped = self.scripts.debugger.stopped.as_ref();
        let (stops, is_over) = (stopped.is_some(), stopped.is_some_and(|stopped| matches!(stopped.why, Why::Error(_))));
        let mut next = None;
        if stops {
            if icon_button(ui, icon::PLAY, t!("debugger.continue"), "", true).clicked() {
                next = Some(Next::Continue);
            }
        } else if icon_button(ui, icon::PAUSE, t!("debugger.pause"), "", on && self.is_script_busy()).clicked() {
            self.pause_script();
        }
        for (icon, label, step) in [
            (icon::ARROW_ELBOW_RIGHT_DOWN, t!("debugger.step_into"), Next::Into),
            (icon::ARROW_BEND_UP_RIGHT, t!("debugger.step_over"), Next::Over),
            (icon::ARROW_ELBOW_RIGHT_UP, t!("debugger.step_out"), Next::Out),
            (icon::STOP, t!("debugger.stop_script"), Next::Stop),
        ] {
            if icon_button(ui, icon, label, "", stops && !is_over).clicked() {
                next = Some(step);
            }
        }
        if let Some(next) = next {
            self.go_on_debugging(next);
        }
    }

    /// A list of all scripts that there are, to set breakpoints before one runs.
    fn choose_source(&mut self, ui: &mut Ui) {
        let mut chunks = self.scripts.debugger.known_files();
        chunks.extend(self.script_files.paths().map(|path| format!("@{}", path.display())));
        chunks.extend(self.scripts.debugger.shown.clone());
        chunks.sort_by_cached_key(|chunk| (short_name(chunk).to_lowercase(), chunk.clone()));
        chunks.dedup();
        if chunks.is_empty() {
            return;
        }
        let mut menu = Menu::default();
        for (index, chunk) in chunks.iter().enumerate() {
            let is_shown = self.scripts.debugger.shown.as_ref() == Some(chunk);
            // Those with the same name also say where they are.
            let is_only = chunks.iter().filter(|other| short_name(other) == short_name(chunk)).count() == 1;
            let folder = || Path::new(chunk.trim_start_matches('@')).parent().map_or_else(String::new, |folder| format!("  –  {}", folder.display()));
            let name = short_name(chunk) + &if is_only { String::new() } else { folder() };
            menu.choice(&name, is_shown, index);
        }
        const LABEL: f32 = 46.0;
        let room = ui.available_rect_before_wrap();
        let width = (room.width() - LABEL - 8.0).clamp(60.0, 220.0);
        let place = UiBuilder::new().max_rect(room.with_min_x(room.right() - width - LABEL)).layout(egui::Layout::left_to_right(egui::Align::Center));
        let mut inside = ui.new_child(place);
        let label = inside.colored_label(theme::colors().muted, t!("debugger.script")).id;
        inside.add_space(room.right() - width - inside.cursor().left());
        if let Some(chunk) = self.drop_down(&mut inside, "debugger script", width, label, menu).and_then(|index| chunks.get(index)) {
            self.scripts.debugger.show(chunk, None);
        }
    }

    /// Says what is going on.
    fn debugger_state(&self, ui: &mut Ui) {
        let colors = theme::colors();
        let debugger = &self.scripts.debugger;
        let (text, color) = match &debugger.stopped {
            Some(stopped) => {
                let place = stopped.frames.first().map_or_else(String::new, |frame| format!("{}:{}", short_name(&frame.chunk), frame.line));
                match &stopped.why {
                    Why::Error(text) => {
                        // The folder would take up all the room.
                        let from = text.find(&format!("{place}:")).unwrap_or(0);
                        let text = &text[from..];
                        (t!("debugger.error_text", text = text), colors.error)
                    }
                    Why::Breakpoint => (t!("debugger.stopped_at_a_breakpoint_place", place = place), colors.text),
                    Why::Pause => (t!("debugger.paused_at_place", place = place), colors.text),
                    Why::Start | Why::Step => (t!("debugger.stopped_at_place", place = place), colors.text),
                }
            }
            None if !self.is_debugging() => (t!("debugger.scripts_run_without_stopping").to_owned(), colors.muted),
            None if self.is_script_busy() => (t!("debugger.a_script_is_running").to_owned(), colors.muted),
            None => (t!("debugger.the_next_script_stops_at_its_first").to_owned(), colors.muted),
        };
        let has_changed = debugger.source().is_some_and(|source| source.has_changed);
        ui.horizontal(|ui| {
            if has_changed {
                let about = ui.label(RichText::new(t!("debugger.the_file_has_changed")).color(colors.error));
                about.on_hover_text(t!("debugger.this_is_the_text_that_the_script"));
            }
            ui.add(egui::Label::new(RichText::new(text.replace('\n', "  ")).color(color)).truncate()).on_hover_text(text);
        });
        ui.add_space(2.0);
    }

    fn source_view(&mut self, ui: &mut Ui) {
        let colors = theme::colors();
        let debugger = &mut self.scripts.debugger;
        let Some(chunk) = debugger.shown.clone() else {
            ui.colored_label(colors.muted, t!("debugger.run_a_script_or_choose_one_above"));
            return;
        };
        let looks_for = debugger.looks_for.take();
        let is_error = debugger.stopped.as_ref().is_some_and(|stopped| matches!(stopped.why, Why::Error(_)));
        let here = debugger.frame().filter(|frame| frame.chunk == chunk).map(|frame| (frame.line, debugger.level == 0));
        let breakpoints = self.breakpoints(&chunk);
        let Some(source) = self.scripts.debugger.source() else {
            ui.colored_label(colors.muted, t!("debugger.there_is_no_text_for_this_one"));
            return;
        };
        let font = egui::TextStyle::Monospace.resolve(ui.style());
        let (height, letter) = ui.fonts_mut(|fonts| (fonts.row_height(&font) + 3.0, fonts.glyph_width(&font, '0')));
        let digits = source.lines.len().to_string().len().max(2) as f32;
        let gutter = 16.0 + digits * letter + 20.0;
        let longest = source.lines.iter().map(|line| line.chars().count().min(LONGEST)).max().unwrap_or(0) as f32;
        let mut list = ScrollArea::both().id_salt(("source", &chunk)).auto_shrink(false);
        let room = ui.available_height();
        if let Some(line) = looks_for {
            // Only if it is out of sight, so that the text stays where it is.
            let top = ui.data(|data| data.get_temp::<(f32, f32)>(Id::unique("debugger source"))).filter(|(shown, _)| *shown > 0.0).map(|(_, top)| top);
            let at = (line as f32 - 1.0) * height;
            if top.is_none_or(|top| at < top + height || at + 2.0 * height > top + room) || self.scripts.debugger.level > 0 {
                list = list.vertical_scroll_offset((at - room / 2.0).max(0.0));
            }
        }
        let mut clicked = None;
        let lines = &source.lines;
        let shown = list.show_rows(ui, height, lines.len(), |ui, range| {
            let width = (gutter + longest * letter + 8.0).max(ui.available_width());
            for index in range {
                let number = index as u32 + 1;
                let (rect, _) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
                let is_here = here.filter(|(line, _)| *line == number).map(|(_, is_innermost)| is_innermost);
                if source_line(ui, rect, gutter, number, &lines[index], &font, breakpoints.contains(&number), is_here, is_error) {
                    clicked = Some(number);
                }
            }
        });
        let id = Id::unique("debugger source");
        ui.data_mut(|data| data.insert_temp(id, (room, shown.state.clamped_offset().y)));
        if let Some(line) = clicked {
            self.toggle_breakpoint(line);
        }
    }

    fn stack_view(&mut self, ui: &mut Ui) {
        let debugger = &self.scripts.debugger;
        let Some(stopped) = &debugger.stopped else {
            ui.colored_label(theme::colors().muted, t!("debugger.nothing_has_stopped"));
            return;
        };
        let mut chosen = None;
        ScrollArea::vertical().id_salt("stack").auto_shrink(false).show_rows(ui, ROW, stopped.frames.len(), |ui, range| {
            for index in range {
                let frame = &stopped.frames[index];
                let place = format!("{}:{}", short_name(&frame.chunk), frame.line);
                let is_chosen = debugger.level == index;
                let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), ROW), Sense::click());
                let colors = theme::colors();
                if is_chosen || response.hovered() {
                    ui.painter().rect_filled(rect, 4.0, if is_chosen { colors.hover } else { colors.raised });
                }
                let font = FontId::proportional(13.0);
                let place = fitted(ui, &place, &font, colors.muted, rect.width() * 0.5);
                let at = pos2(rect.right() - 6.0 - place.size().x, rect.center().y - place.size().y / 2.0);
                let name = fitted(ui, &frame.name, &font, colors.text, at.x - rect.left() - 14.0);
                let top = rect.center().y - name.size().y / 2.0;
                ui.painter().galley(at, place, colors.muted);
                ui.painter().galley(pos2(rect.left() + 6.0, top), name, colors.text);
                let label = format!("{} {}:{}", frame.name, short_name(&frame.chunk), frame.line);
                response.widget_info(|| WidgetInfo::selected(Role::Button, true, is_chosen, &label));
                if response.clicked() {
                    chosen = Some(index);
                }
            }
        });
        if let Some(index) = chosen {
            self.scripts.debugger.look_at(index);
        }
    }

    fn variables_view(&mut self, ui: &mut Ui) {
        if self.scripts.debugger.stopped.is_none() {
            return;
        }
        let rows = self.variables();
        let mut opened = None;
        ScrollArea::vertical().id_salt("variables").auto_shrink(false).show_rows(ui, ROW, rows.len(), |ui, range| {
            for row in &rows[range] {
                if variable_row(ui, row) {
                    opened = Some(row.path.clone());
                }
            }
        });
        if let Some(path) = opened {
            self.scripts.debugger.open_row(&path);
        }
    }

    fn said_view(&self, ui: &mut Ui) {
        let colors = theme::colors();
        let font = egui::TextStyle::Monospace.resolve(ui.style());
        ScrollArea::vertical().id_salt("said").auto_shrink(false).stick_to_bottom(true).show(ui, |ui| {
            for line in &self.scripts.debugger.said {
                let text: String = line.text.chars().take(2_000).collect();
                let color = if line.is_error { colors.error } else { colors.text };
                ui.add(egui::Label::new(RichText::new(text).font(font.clone()).color(color)).wrap().selectable(true));
            }
        });
    }

    fn evaluation_field(&mut self, ui: &mut Ui, size: Vec2) {
        let id = Id::unique("debugger line");
        let hint = if self.scripts.debugger.stopped.is_some() { t!("debugger.evaluate_lua_here") } else { t!("debugger.evaluate_lua") };
        let field = egui::TextEdit::singleline(&mut self.scripts.debugger.typed).id(id).hint_text(hint).code_editor();
        let field = ui.add_sized(size, field.desired_width(size.x).align(Align2::LEFT_CENTER));
        field.widget_info(|| WidgetInfo::labeled(Role::TextInput, true, t!("debugger.evaluate_lua")));
        if field.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
            field.request_focus();
            let line = std::mem::take(&mut self.scripts.debugger.typed);
            if !line.trim().is_empty() {
                self.evaluate(&line);
            }
        }
    }
}

/// A line with its number. `here` is whether the innermost function is there, if one
/// is. Returns whether the space beside it was clicked.
#[expect(clippy::too_many_arguments)]
fn source_line(ui: &Ui, rect: Rect, gutter: f32, number: u32, text: &str, font: &FontId, has_breakpoint: bool, here: Option<bool>, is_error: bool) -> bool {
    let colors = theme::colors();
    let painter = ui.painter();
    let mark = if is_error { colors.error } else { colors.accent };
    if let Some(is_innermost) = here {
        painter.rect_filled(rect, 3.0, mark.gamma_multiply(if is_innermost { 0.3 } else { 0.15 }));
    }
    let beside = rect.with_max_x(rect.left() + gutter - 4.0);
    let response = ui.interact(beside, ui.scope_id().with(("breakpoint", number)), Sense::click());
    response.widget_info(|| WidgetInfo::selected(Role::CheckBox, true, has_breakpoint, t!("debugger.breakpoint_at_line_number", number = number)));
    let dot = pos2(rect.left() + 8.0, rect.center().y);
    if has_breakpoint {
        painter.circle_filled(dot, 4.5, colors.error);
    } else if response.hovered() || response.has_focus() {
        painter.circle_filled(dot, 4.5, colors.error.gamma_multiply(0.35));
    }
    let color = if here.is_some() { colors.text } else { colors.muted };
    painter.text(pos2(beside.right() - 14.0, rect.center().y), Align2::RIGHT_CENTER, number, font.clone(), color);
    if here.is_some() {
        let arrow = Rect::from_center_size(pos2(beside.right() - 5.0, rect.center().y), Vec2::splat(12.0));
        paint_icon(painter, arrow, icon::CARET_RIGHT, 12.0, colors.text);
    }
    let shown: String = text.chars().take(LONGEST).collect();
    let line = ui.interact(rect.with_min_x(beside.right()), ui.scope_id().with(("line", number)), Sense::hover());
    let label = if here.is_some() { t!("debugger.stopped_here_shown", shown = shown.trim()) } else { shown.trim().to_owned() };
    line.widget_info(|| WidgetInfo::labeled(Role::Label, true, &label));
    painter.text(pos2(rect.left() + gutter, rect.center().y), Align2::LEFT_CENTER, shown, font.clone(), colors.text);
    response.clicked()
}

/// Returns whether it was clicked to open or close it.
fn variable_row(ui: &mut Ui, row: &Row) -> bool {
    let colors = theme::colors();
    let sense = if row.open.is_some() { Sense::click() } else { Sense::hover() };
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), ROW), sense);
    if row.open.is_some() && (response.hovered() || response.has_focus()) {
        ui.painter().rect_filled(rect, 4.0, colors.raised);
    }
    let left = rect.left() + row.depth.min(12) as f32 * 14.0;
    if let Some(open) = row.open {
        let icon = if open { icon::CARET_DOWN } else { icon::CARET_RIGHT };
        paint_icon(ui.painter(), Rect::from_min_size(pos2(left, rect.top()), Vec2::splat(ROW)), icon, 12.0, colors.muted);
    }
    let is_part = row.depth == 0;
    let font = if is_part { theme::semibold(13.0) } else { FontId::proportional(13.0) };
    let left = left + ROW;
    let name = fitted(ui, &row.name, &font, colors.text, (rect.right() - left) * if row.value.is_empty() { 1.0 } else { 0.6 });
    let after = left + name.size().x + 10.0;
    let top = rect.center().y - name.size().y / 2.0;
    ui.painter().galley(pos2(left, top), name, colors.text);
    let value = fitted(ui, &row.value, &FontId::proportional(13.0), colors.muted, rect.right() - after - 4.0);
    let top = rect.center().y - value.size().y / 2.0;
    ui.painter().galley(pos2(after, top), value, colors.muted);
    let label = if row.value.is_empty() { row.name.clone() } else { format!("{} = {}", row.name, row.value) };
    response.widget_info(|| match row.open {
        Some(open) => WidgetInfo::selected(Role::Button, true, open, &label),
        None => WidgetInfo::labeled(Role::Label, true, &label),
    });
    let clicked = response.clicked();
    if !row.value.is_empty() {
        response.on_hover_text(label);
    }
    clicked
}
