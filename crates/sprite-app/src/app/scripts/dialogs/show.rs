//! Shows the dialogs of scripts: next to each other while the user goes on working,
//! or in front of everything if a script waits for one.

use std::rc::Rc;

use eframe::egui::{
    self, Area, Atom, Button, Context, CursorIcon, DragValue, Id, Key as Named, Label, Order, Popup, PopupCloseBehavior, Rect, Response,
    Sense, Slider, Stroke, StrokeKind, TextEdit, Ui, UiBuilder, Vec2, WidgetInfo, accesskit::Role, pos2, vec2,
};
use egui_phosphor::regular as icon;

use super::{
    BOTTOM, Color, Fact, Facts, File, Key, Kind, MOST_LETTERS, Open, Press, Widget, Window,
    arrange::{self, Plan, body_font, label_side, title_font},
    canvas::button_number,
    host, typed, written,
};
use crate::disk::{self, FileDialog, Wanted};
use crate::{
    app::{App, asking::{answer_for, ask_for_field}, enter_pressed, menu::Menu},
    shown::sprite_color,
    theme,
    widgets::{check_box, checker, hex_code, icon_button, paint_icon, primary_button_sized, radio_button, slider, with_math},
};

/// How far from its edges a dialog can be grabbed to resize it.
const EDGE: f32 = 6.0;
const CORNER: f32 = 14.0;
/// The space for scroll bars next to the contents.
const BARS: f32 = 12.0;
const SMALLEST: Vec2 = vec2(80.0, 60.0);

/// What a script has to know about after its dialog was shown.
#[derive(Default)]
pub(in crate::app) struct Told {
    pub(super) events: Vec<(String, Facts, Option<Key>)>,
    /// Whether some canvas has to be drawn.
    pub(super) paints: bool,
    pub(super) resizes: bool,
    pub(super) closes: bool,
    /// The canvas that wants the keys.
    pub(super) key_canvas: Option<(Id, usize)>,
}

impl Told {
    pub(super) fn event(&mut self, index: usize, name: &str, facts: Facts) {
        self.events.push((format!("{index}.{name}"), facts, None));
    }

    /// If there is a function for it.
    fn event_of(&mut self, widget: &Widget, index: usize, name: &'static str, facts: Facts) {
        if widget.handles.contains(&name) {
            self.event(index, name, facts);
        }
    }
}

impl App {
    /// Shows all dialogs of scripts that are open, the ones opened last on top.
    pub(in crate::app) fn show_script_windows(&mut self, ctx: &Context) {
        if self.scripts.windows.is_empty() {
            return;
        }
        let modal = self.scripts.modal();
        self.scripts.key_canvas = None;
        for open in self.scripts.windows.clone() {
            // One before it may have closed it.
            let is_open = |window: &Window| window.open.is_some();
            if !open.window.try_borrow().is_ok_and(|window| is_open(&window)) {
                continue;
            }
            let is_waited_for = modal.as_ref().is_some_and(|modal| Rc::ptr_eq(modal, &open.window));
            let mut told = Told::default();
            self.show_window(ctx, &open, is_waited_for, &mut told);
            self.scripts.key_canvas = told.key_canvas.or(self.scripts.key_canvas);
            self.tell_scripts(&open, told);
        }
    }

    fn show_window(&mut self, ctx: &Context, open: &Open, is_waited_for: bool, told: &mut Told) {
        let mut window = open.window.borrow_mut();
        let window = &mut *window;
        let Some(opened) = window.open else {
            return;
        };
        let rect = window.rect(ctx);
        if window.shown_size.is_none() {
            // Those that are not to follow the contents stay like this.
            let sides = [rect.width(), rect.height()];
            let may_fit = window.may_fit();
            for ((size, may), side) in window.size.iter_mut().zip(may_fit).zip(sides) {
                if !may && size.is_none() {
                    *size = Some(side);
                }
            }
        }
        window.corner = Some(rect.min);
        told.resizes = window.shown_size.replace(rect.size()) != Some(rect.size());

        let id = Id::unique(("script dialog", window.number));
        // While a script has stopped, its dialogs are there to be looked at.
        let holds = self.scripts.debugger.stopped.is_some();
        let order = if holds { Order::Middle } else { Order::Foreground };
        let area = Area::new(id).order(order).fixed_pos(rect.min).constrain(false).fade_in(false).sense(Sense::hover());
        let is_modal = (opened.is_modal || is_waited_for) && !holds;
        if is_modal {
            ctx.memory_mut(|memory| memory.set_modal_layer(area.layer()));
        }
        let any_popup = Popup::is_any_open(ctx);
        // Before anything in it takes that key itself.
        let has_keys = (is_waited_for || window.has_focus) && !holds;
        let enters = has_keys && !any_popup && !opened.is_menu && enter_pressed(ctx) || std::mem::take(&mut window.entered);
        area.show(ctx, |ui| {
            ui.set_clip_rect(ctx.content_rect());
            if holds {
                ui.disable();
            }
            if is_modal {
                self.behind_window(ui, opened.moves_canvas, opened.is_menu, told);
            }
            // Clicks must not go through to what is below.
            ui.allocate_rect(rect, Sense::CLICK | Sense::DRAG);
            ui.painter().add(theme::floating(if opened.is_menu { 10 } else { 12 }, 0).paint(rect));
            if window.has_title && !opened.is_menu {
                title_bar(ui, window, rect, id, told);
            }
            self.contents(ui, window, rect, id, told);
            if window.resizeable && !opened.is_menu {
                resize_edges(ui, window, rect, id);
            }
        });
        let focused = ctx.memory(|memory| memory.focused());
        window.has_focus = focused.is_some_and(|focused| (0..window.widgets.len()).any(|index| window.widget_id(index) == focused));
        if let Some(index) = window.wants_focus.take() {
            let is_shown = ctx.memory(|memory| memory.areas().visible_last_frame(&egui::LayerId::new(order, id)));
            match is_shown {
                true => ctx.memory_mut(|memory| memory.request_focus(window.widget_id(index))),
                // It can't have it before it is there.
                false => window.wants_focus = Some(index),
            }
        }
        if enters {
            let is_first = |index: &usize| {
                let widget = &window.widgets[*index];
                widget.focus && window.is_usable(*index) && matches!(widget.kind, Kind::Press { style: Press::Button, .. })
            };
            if let Some(index) = (0..window.widgets.len()).find(is_first) {
                press(window, index, told);
            }
        }
        if has_keys {
            press_by_letter(ctx, window, told);
        }
        if is_waited_for && !any_popup && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Named::Escape)) {
            told.closes = true;
        }
    }

    /// Everything around a dialog that the script waits for.
    fn behind_window(&mut self, ui: &mut Ui, moves_canvas: bool, is_menu: bool, told: &mut Told) {
        let all = ui.ctx().content_rect();
        let response = ui.interact(all, ui.unique_id().with("behind"), Sense::CLICK | Sense::DRAG);
        if is_menu && response.is_pointer_button_down_on() {
            told.closes = true;
        }
        if moves_canvas && response.contains_pointer() && self.canvas_rect.contains(ui.input(|i| i.pointer.latest_pos()).unwrap_or_default()) {
            ui.set_cursor_icon(if response.dragged() { CursorIcon::Grabbing } else { CursorIcon::Grab });
            if response.dragged() {
                self.project.canvas.pan_by(response.drag_delta());
            }
            self.navigate(ui);
        }
    }

    /// The widgets, which can be scrolled if there is not enough room.
    fn contents(&mut self, ui: &mut Ui, window: &mut Window, rect: Rect, id: Id, told: &mut Told) {
        let (before, around) = arrange::around(window);
        let room = Rect::from_min_size(rect.min + before, (rect.size() - around).max(Vec2::splat(1.0)));
        let needed = arrange::contents(ui.ctx(), window);
        let mut inside = ui.new_child(UiBuilder::new().id_salt(id.with("contents")).max_rect(room));
        if needed.x <= room.width() + 0.5 && needed.y <= room.height() + 0.5 {
            let plan = arrange::plan(ui.ctx(), window, room);
            return self.widgets(&mut inside, window, &plan, told);
        }
        // The bars are in the space around it.
        inside.set_max_size(room.size() + Vec2::splat(BARS));
        egui::ScrollArea::both().id_salt(id).auto_shrink([false, false]).max_height(room.height() + BARS).show(&mut inside, |ui| {
            let (all, _) = ui.allocate_exact_size(needed.max(room.size()), Sense::hover());
            let plan = arrange::plan(ui.ctx(), window, all);
            self.widgets(ui, window, &plan, told);
        });
    }

    fn widgets(&mut self, ui: &mut Ui, window: &mut Window, plan: &Plan, told: &mut Told) {
        for (index, rect) in &plan.labels {
            let widget = &window.widgets[*index];
            let Some((text, align)) = widget.label.as_ref().filter(|(text, _)| !text.is_empty()) else {
                continue;
            };
            let color = theme::colors().muted.gamma_multiply(if widget.enabled { 1.0 } else { 0.5 });
            let side = label_side(*align);
            ui.painter().text(side.pos_in_rect(rect), side, text, body_font(), color);
            let response = ui.interact(*rect, window.widget_id(*index).with("label"), Sense::hover());
            response.widget_info(|| WidgetInfo::labeled(Role::Label, true, text));
        }
        for (index, place, rect) in &plan.tabs {
            tab_button(ui, window, *index, *place, *rect, told);
        }
        for (index, rect) in &plan.widgets {
            // It may have been hidden with another tab.
            let mut place = ui.new_child(
                UiBuilder::new().id_salt(("widget", *index)).max_rect(*rect).layout(egui::Layout::left_to_right(egui::Align::Center)),
            );
            if !window.widgets[*index].enabled {
                place.disable();
            }
            self.widget(&mut place, window, *index, rect.size(), told);
        }
    }

    fn widget(&mut self, ui: &mut Ui, window: &mut Window, index: usize, size: Vec2, told: &mut Told) {
        let id = window.widget_id(index);
        let is_menu = window.open.is_some_and(|open| open.is_menu);
        let widget = &mut window.widgets[index];
        let has_label = widget.label.as_ref().is_some_and(|(text, _)| !text.is_empty()) && !is_menu;
        let name = widget.name().to_owned();
        let named = |response: Response| {
            if has_label {
                return response.labelled_by(id.with("label"));
            }
            response.ctx.accesskit_node_builder(response.id, |node| node.set_label(name.as_str()));
            response
        };
        let handles = widget.handles.clone();
        let mut changed = false;
        match &mut widget.kind {
            Kind::Separator(text) => separator(ui, text),
            Kind::Label(text) => {
                ui.add(Label::new(text.as_str()).extend());
            }
            Kind::Press { style, text, on, .. } => {
                let response = match style {
                    Press::Button if widget.focus => primary_button_sized(ui, text, size),
                    Press::Button => ui.add_sized(size, Button::new(text.as_str())),
                    Press::Check => check_box(ui, &mut { *on }, text),
                    Press::Radio(_) => radio_button(ui, *on, text),
                    Press::Item => {
                        let text = (text.as_str(), Atom::grow());
                        ui.add_sized(size, Button::selectable(false, text).frame_when_inactive(!is_menu))
                    }
                };
                if text.is_empty() {
                    response.ctx.accesskit_node_builder(response.id, |node| node.set_label(name.as_str()));
                }
                if response.clicked() {
                    press(window, index, told);
                }
            }
            Kind::Entry { text, hint } => {
                let field = TextEdit::singleline(text).id(id).hint_text(hint.as_str()).char_limit(MOST_LETTERS);
                changed = named(ui.add_sized(size, field)).changed();
            }
            Kind::Number { text, decimals } => {
                let response = named(ui.add_sized(size, TextEdit::singleline(text).id(id).char_limit(MOST_LETTERS)));
                changed = response.changed();
                if response.lost_focus() {
                    *text = written(typed(text), *decimals);
                }
            }
            Kind::Slider { least, most, value, moved } => {
                let range = (*least).min(*most)..=(*least).max(*most);
                let before = *value;
                ui.spacing_mut().slider_width = size.x - arrange::SLIDER_NUMBER - ui.spacing().item_spacing.x;
                let rail = named(slider(ui, Slider::new(value, range.clone()).show_value(false)));
                let number = with_math(DragValue::new(value).range(range));
                let number = named(ui.add_sized(vec2(ui.available_width(), size.y), number));
                changed = *value != before;
                *moved |= changed;
                let is_down = ui.input(|i| i.pointer.any_down());
                let is_let_go = rail.drag_stopped() || rail.clicked() || number.drag_stopped() || (*moved && !is_down);
                if changed && handles.contains(&"onchange") {
                    told.event(index, "onchange", Vec::new());
                }
                changed = false;
                if is_let_go {
                    *moved = false;
                    if handles.contains(&"onrelease") {
                        told.event(index, "onrelease", Vec::new());
                    }
                }
            }
            Kind::List { options, chosen } => {
                let mut menu = Menu::default();
                for (place, option) in options.iter().enumerate() {
                    menu.choice(option, *chosen == Some(place), place);
                }
                let label = id.with("label");
                if !has_label {
                    // The name is there for those who can't see that there is none.
                    let nowhere = ui.interact(Rect::from_min_size(ui.max_rect().min, Vec2::ZERO), label, Sense::hover());
                    nowhere.widget_info(|| WidgetInfo::labeled(Role::Label, true, &name));
                }
                if let Some(place) = self.drop_down(ui, &name, size.x, label, menu) {
                    changed = *chosen != Some(place);
                    *chosen = Some(place);
                }
            }
            Kind::Color { color, picker } => {
                let mut seen = self.seen(*color);
                let button = named(color_button(ui, seen, size, &name));
                let before = seen;
                let popup = Popup::menu(&button).close_behavior(PopupCloseBehavior::CloseOnClickOutside).width(220.0);
                popup.show(|ui| {
                    ui.set_width(220.0);
                    picker.square_ui(ui, &mut seen);
                });
                if seen != before {
                    *color = Color::Rgb(seen);
                    if handles.contains(&"onchange") {
                        told.event(index, "onchange", vec![("color", Fact::Color(*color))]);
                    }
                }
            }
            Kind::Shades { colors, sorts, hot, held } => {
                let seen: Vec<_> = colors.iter().map(|color| self.seen(*color)).collect();
                if let Some((button, place)) = shades(ui, size, (&seen, *sorts), (hot, held), &name) {
                    let mut facts = vec![("button", Fact::Whole(button_number(Some(button))))];
                    if let (true, Some(from)) = (*sorts, held.take()) {
                        let color = colors.remove(from.min(colors.len().saturating_sub(1)));
                        // Dropped somewhere else, it is gone.
                        if let Some(to) = place {
                            colors.insert(to.min(colors.len()), color);
                        }
                    }
                    facts.extend(place.and_then(|place| colors.get(place)).map(|color| ("color", Fact::Color(*color))));
                    if handles.contains(&"onclick") {
                        told.event(index, "onclick", facts);
                    }
                }
            }
            Kind::File(file) => changed = file_field(ui, file, id, size, &name, &named),
            Kind::Canvas(canvas) => {
                canvas.show(ui, id, index, &name, &handles, told);
            }
            Kind::Tabs { .. } => {}
        }
        if changed {
            told.event_of(&window.widgets[index], index, "onchange", Vec::new());
        }
    }

    /// What a color of a script looks like.
    fn seen(&mut self, color: Color) -> sprite_core::Color {
        host::lend(self, || color.rgba()).unwrap_or_default()
    }
}

impl Window {
    /// The same for as long as the dialog exists.
    pub(super) fn widget_id(&self, index: usize) -> Id {
        Id::unique(("script widget", self.number, index))
    }
}

/// Does what a click on a button and the like does.
fn press(window: &mut Window, index: usize, told: &mut Told) {
    let Kind::Press { style, on, .. } = window.widgets[index].kind else {
        return;
    };
    let handles = window.widgets[index].handles.contains(&"onclick");
    match style {
        Press::Check => window.select(index, !on),
        Press::Radio(_) => window.select(index, true),
        Press::Button | Press::Item => window.last_button = Some(index),
    }
    told.event_of(&window.widgets[index], index, "onclick", Vec::new());
    told.closes |= (style == Press::Button && !handles) || window.open.is_some_and(|open| open.is_menu);
}

/// Presses what has a letter that is held together with Alt.
fn press_by_letter(ctx: &Context, window: &mut Window, told: &mut Told) {
    let plan = arrange::plan(ctx, window, Rect::ZERO);
    // Those in other tabs are not there.
    for (index, _) in plan.widgets {
        let Kind::Press { key: Some(letter), .. } = window.widgets[index].kind else {
            continue;
        };
        let Some(key) = Named::from_name(&letter.to_uppercase().to_string()) else {
            continue;
        };
        if window.is_usable(index) && ctx.input_mut(|i| i.consume_key(egui::Modifiers::ALT, key)) {
            press(window, index, told);
        }
    }
}

/// Where a dialog was when it was grabbed, and how far the pointer has moved since.
struct Moved {
    from: Rect,
    by: Vec2,
}

/// Only while something of a dialog is dragged. Going from where it was at first keeps
/// it below the pointer, as it is only at whole points itself.
fn moved_by(ui: &Ui, response: &Response, rect: Rect) -> Option<Moved> {
    if response.drag_stopped() {
        ui.data_mut(|data| data.remove::<Rect>(response.id));
    }
    let by = response.total_drag_delta().filter(|_| response.dragged())?;
    Some(Moved { from: ui.data_mut(|data| *data.get_temp_mut_or(response.id, rect)), by })
}

fn title_bar(ui: &mut Ui, window: &mut Window, rect: Rect, id: Id, told: &mut Told) {
    let bar = rect.with_max_y(rect.top() + arrange::TITLE);
    let close = Rect::from_center_size(pos2(bar.right() - 22.0, bar.center().y), Vec2::splat(30.0));
    let response = ui.interact(bar.with_max_x(close.left()), id.with("title"), Sense::drag());
    if let Some(moved) = moved_by(ui, &response, rect) {
        let corner = (moved.from.min + moved.by).round();
        window.corner = Some(corner);
        if corner != rect.min && response.drag_delta() != Vec2::ZERO {
            ui.ctx().request_repaint();
        }
    }
    response.widget_info(|| WidgetInfo::labeled(Role::Heading, true, &window.title));
    let painter = ui.painter().with_clip_rect(bar.with_max_x(close.left()).intersect(ui.clip_rect()));
    let left = bar.left_center() + vec2(arrange::PADDING, 1.0);
    painter.text(left, egui::Align2::LEFT_CENTER, &window.title, title_font(), theme::colors().text);
    let mut corner = ui.new_child(UiBuilder::new().id_salt("close").max_rect(close));
    told.closes |= icon_button(&mut corner, icon::X, t!("scripts.dialogs.show.close_dialog"), "", true).clicked();
}

/// Has the edges at the right and at the bottom change the size.
fn resize_edges(ui: &mut Ui, window: &mut Window, rect: Rect, id: Id) {
    let edges = [
        ("right", rect.with_min_x(rect.right() - EDGE / 2.0).with_min_y(rect.top() + arrange::TITLE), vec2(1.0, 0.0), CursorIcon::ResizeHorizontal),
        ("bottom", rect.with_min_y(rect.bottom() - EDGE / 2.0), vec2(0.0, 1.0), CursorIcon::ResizeVertical),
        ("corner", Rect::from_min_max(rect.max - Vec2::splat(CORNER), rect.max), vec2(1.0, 1.0), CursorIcon::ResizeNwSe),
    ];
    for (name, edge, ways, cursor) in edges {
        let response = ui.interact(edge.expand2(ways.yx() * -1.0), id.with(name), Sense::DRAG);
        if response.hovered() || response.dragged() {
            ui.set_cursor_icon(cursor);
        }
        let Some(moved) = moved_by(ui, &response, rect) else {
            continue;
        };
        let size = (moved.from.size() + moved.by).max(SMALLEST).round();
        for (side, way) in [ways.x, ways.y].into_iter().enumerate() {
            if way > 0.0 && size[side] != rect.size()[side] {
                window.size[side] = Some(size[side]);
                if response.drag_delta() != Vec2::ZERO {
                    ui.ctx().request_repaint();
                }
            }
        }
    }
}

fn separator(ui: &Ui, text: &str) {
    let (rect, colors) = (ui.max_rect(), theme::colors());
    let line = Stroke::new(1.0, colors.line);
    if text.is_empty() {
        ui.painter().hline(rect.x_range(), rect.center().y.round(), line);
        return;
    }
    let shown = ui.painter().text(rect.left_center(), egui::Align2::LEFT_CENTER, text, theme::semibold(12.0), colors.muted);
    ui.painter().hline(shown.right() + 8.0..=rect.right(), rect.center().y.round(), line);
    let response = ui.interact(shown, ui.unique_id(), Sense::hover());
    response.widget_info(|| WidgetInfo::labeled(Role::Label, true, text));
}

/// The buttons of tabs are next to each other on one strip.
fn tab_button(ui: &mut Ui, window: &mut Window, index: usize, place: usize, rect: Rect, told: &mut Told) {
    let id = window.widget_id(index).with(place);
    let is_usable = window.widgets[index].enabled;
    let Kind::Tabs { tabs, chosen, align } = &mut window.widgets[index].kind else {
        return;
    };
    let tab = &tabs[place];
    let enabled = is_usable && tab.enabled;
    let response = ui.interact(rect, id, if enabled { Sense::click() } else { Sense::hover() });
    let (colors, painter) = (theme::colors(), ui.painter());
    let is_chosen = *chosen == place;
    let color = if !enabled {
        colors.muted.gamma_multiply(0.5)
    } else if is_chosen || response.hovered() || response.has_focus() {
        colors.text
    } else {
        colors.muted
    };
    painter.text(rect.center(), egui::Align2::CENTER_CENTER, &tab.text, body_font(), color);
    // At the side of the page.
    let at_bottom = *align & BOTTOM != 0;
    let y = if at_bottom { rect.top() + 0.5 } else { rect.bottom() - 0.5 };
    painter.hline(rect.x_range(), y, Stroke::new(1.0, colors.line));
    if is_chosen {
        let y = if at_bottom { rect.top() + 1.0 } else { rect.bottom() - 1.0 };
        painter.hline(rect.x_range(), y, Stroke::new(2.0, theme::colors().accent));
    }
    let label = [&tab.text, &tab.id].into_iter().find(|text| !text.is_empty()).map_or(t!("scripts.dialogs.show.tab"), String::as_str);
    response.widget_info(|| WidgetInfo::selected(Role::Tab, enabled, is_chosen, label));
    if !response.clicked() {
        return;
    }
    let name = vec![("tab", Fact::Text(tab.id.clone()))];
    if tab.handles {
        told.event(index, &format!("onclick.{place}"), name.clone());
    }
    if !is_chosen {
        *chosen = place;
        told.event_of(&window.widgets[index], index, "onchange", name);
    }
}

/// A color with its code, which opens the picker.
fn color_button(ui: &mut Ui, color: sprite_core::Color, size: Vec2, name: &str) -> Response {
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    let (colors, painter) = (theme::colors(), ui.painter());
    let is_hot = response.hovered() || response.has_focus();
    painter.rect_filled(rect, theme::RADIUS, if is_hot { colors.hover } else { colors.raised });
    let square = Rect::from_center_size(rect.left_center() + vec2(15.0, 0.0), Vec2::splat(18.0));
    if color[3] < 255 {
        checker(painter, square.shrink(1.0), 4.0);
    }
    painter.rect_filled(square, 4.0, sprite_color(color));
    painter.rect_stroke(square, 4.0, Stroke::new(1.0, colors.edge), StrokeKind::Inside);
    let code = hex_code(color);
    let text = painter.with_clip_rect(rect.shrink2(vec2(4.0, 0.0)).intersect(ui.clip_rect()));
    text.text(rect.left_center() + vec2(31.0, 0.0), egui::Align2::LEFT_CENTER, &code, body_font(), colors.text);
    response.widget_info(|| WidgetInfo::labeled(Role::Button, ui.is_enabled(), name));
    response
}

/// Colors next to each other. Returns the button that one was clicked with, or let go
/// after it was moved, and which one the pointer is on then.
fn shades(
    ui: &mut Ui,
    size: Vec2,
    (colors, sorts): (&[sprite_core::Color], bool),
    (hot, held): (&mut Option<usize>, &mut Option<usize>),
    name: &str,
) -> Option<(egui::PointerButton, Option<usize>)> {
    let (rect, response) = ui.allocate_exact_size(size, Sense::CLICK | Sense::DRAG);
    let painter = ui.painter();
    let count = colors.len().max(1) as f32;
    let one = |place: usize| {
        let x = |place: usize| (rect.left() + rect.width() * place as f32 / count).round();
        Rect::from_min_max(pos2(x(place), rect.top()), pos2(x(place + 1), rect.bottom()))
    };
    if colors.iter().any(|color| color[3] < 255) {
        checker(painter, rect, 7.0);
    }
    for (place, color) in colors.iter().enumerate() {
        painter.rect_filled(one(place), 0.0, sprite_color(*color));
    }
    painter.rect_stroke(rect, 0.0, Stroke::new(1.0, theme::colors().edge), StrokeKind::Outside);
    response.widget_info(|| WidgetInfo::labeled(Role::ListBox, ui.is_enabled(), name));

    let pointer = ui.input(|i| i.pointer.latest_pos()).filter(|at| rect.contains(*at) && (response.contains_pointer() || held.is_some()));
    *hot = pointer.filter(|_| ui.is_enabled()).and_then(|at| (0..colors.len()).find(|place| one(*place).contains(at)));
    if let Some(place) = held.or(*hot) {
        let ring = Stroke::new(2.0, theme::colors().text);
        painter.rect_stroke(one(place), 0.0, ring, StrokeKind::Inside);
        painter.rect_stroke(one(place).shrink(2.0), 0.0, Stroke::new(1.0, theme::colors().panel), StrokeKind::Inside);
    }
    let pressed = |i: &egui::InputState| {
        const ALL: [egui::PointerButton; 5] = [
            egui::PointerButton::Primary,
            egui::PointerButton::Secondary,
            egui::PointerButton::Middle,
            egui::PointerButton::Extra1,
            egui::PointerButton::Extra2,
        ];
        ALL.into_iter().find(|button| if held.is_some() { i.pointer.button_released(*button) } else { i.pointer.button_pressed(*button) })
    };
    let button = ui.input(pressed).filter(|_| ui.is_enabled())?;
    if let Some(from) = *held {
        // A drop in the place of another one.
        if let Some(to) = *hot {
            let color = colors[from.min(colors.len() - 1)];
            painter.rect_filled(one(to).shrink(3.0), 0.0, sprite_color(color));
        }
        return Some((button, *hot));
    }
    let place = (*hot)?;
    if sorts {
        *held = Some(place);
        return None;
    }
    Some((button, Some(place)))
}

/// A button for choosing a file, with a field for its path if that is wanted. Returns
/// whether there is another one.
fn file_field(ui: &mut Ui, file: &mut File, id: Id, size: Vec2, name: &str, named: &dyn Fn(Response) -> Response) -> bool {
    let mut changed = false;
    let chosen = if file.has_entry {
        let field = TextEdit::singleline(&mut file.path).id(id).char_limit(MOST_LETTERS);
        changed = named(ui.add_sized(vec2(size.x - 38.0, size.y), field)).changed();
        icon_button(ui, icon::FOLDER_OPEN, t!("scripts.dialogs.show.choose_a_file"), "", true).clicked()
    } else {
        let text = if file.name().is_empty() { t!("scripts.dialogs.show.select_file") } else { file.name() }.to_owned();
        let button = ui.add_sized(size, Button::new(&text).truncate());
        paint_icon(ui.painter(), button.rect.with_max_x(button.rect.left() + 28.0), icon::FILE, 14.0, theme::colors().muted);
        let label = format!("{name}, {text}");
        button.widget_info(|| WidgetInfo::labeled(Role::Button, ui.is_enabled(), &label));
        button.on_hover_text(&file.path).clicked()
    };
    if chosen {
        file.ask(ui.ctx(), id);
    }
    if let Some(path) = answer_for(ui.ctx(), id) {
        let path = path.to_string_lossy().into_owned();
        changed |= path != file.path;
        file.path = path;
    }
    changed
}

impl File {
    /// Has the user choose a file.
    fn ask(&self, ctx: &Context, field: Id) {
        let mut dialog = FileDialog::new().set_title(&self.title);
        if !self.types.is_empty() {
            dialog = dialog.add_filter(self.types.join(", "), &self.types);
        }
        let folder = std::path::Path::new(&self.path).parent().filter(|folder| disk::is_dir(&folder));
        if let Some(folder) = folder {
            dialog = dialog.set_directory(folder);
        }
        if self.saves && !self.name().is_empty() {
            dialog = dialog.set_file_name(self.name());
        }
        ask_for_field(ctx, field, dialog, if self.saves { Wanted::Save } else { Wanted::File });
    }
}
