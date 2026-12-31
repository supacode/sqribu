//! Where everything in a dialog goes. There are two columns, one for labels and one
//! for the rest, and widgets in a row share its width.

use eframe::egui::{Align2, Context, FontId, Pos2, Rect, Vec2, pos2, vec2};

use super::{BOTTOM, CENTER, Kind, LEFT, Press, RIGHT, Row, TOP, Tab, Window};
use crate::theme;

/// The height of most widgets.
pub(super) const HEIGHT: f32 = 28.0;
pub(super) const BUTTON: f32 = 30.0;
pub(super) const TITLE: f32 = 40.0;
/// Around the contents, and around a menu.
pub(super) const PADDING: f32 = 16.0;
const MENU_PADDING: f32 = 6.0;
const GAP: f32 = 8.0;
/// Between a label and what it is about.
const LABEL_GAP: f32 = 12.0;
/// The number next to a slider.
pub(super) const SLIDER_NUMBER: f32 = 56.0;
/// Nothing makes a dialog wider than this by itself.
const WIDEST: f32 = 1200.0;
/// Between the window and its dialogs.
const MARGIN: f32 = 8.0;

pub(super) fn body_font() -> FontId {
    FontId::proportional(13.0)
}

pub(super) fn title_font() -> FontId {
    theme::semibold(14.0)
}

/// Where things are, for as long as nothing changes.
#[derive(Default)]
pub(super) struct Plan {
    pub(super) widgets: Vec<(usize, Rect)>,
    /// By the widget they belong to.
    pub(super) labels: Vec<(usize, Rect)>,
    /// The widget with the tabs, which one it is, and its button.
    pub(super) tabs: Vec<(usize, usize, Rect)>,
}

/// How large a text is, in whole points.
fn text_size(ctx: &Context, text: &str, font: FontId) -> Vec2 {
    let galley = ctx.fonts_mut(|fonts| fonts.layout_no_wrap(text.to_owned(), font, theme::colors().text));
    vec2(galley.size().x.ceil().min(WIDEST), galley.size().y.ceil())
}

/// What a grid needs: the width of its labels, that of the rest, and its height.
#[derive(Clone, Copy, Default)]
struct Needs {
    labels: f32,
    rest: f32,
    height: f32,
}

impl Needs {
    fn size(self) -> Vec2 {
        vec2(self.labels + self.rest, self.height)
    }
}

struct Arranging<'a> {
    ctx: &'a Context,
    window: &'a Window,
}

impl Arranging<'_> {
    fn text(&self, text: &str) -> Vec2 {
        text_size(self.ctx, text, body_font())
    }

    /// The least size of a widget.
    fn least(&self, index: usize) -> Vec2 {
        match &self.window.widgets[index].kind {
            Kind::Separator(text) if text.is_empty() => vec2(20.0, 9.0),
            Kind::Separator(text) => vec2(self.text(text).x + 40.0, 20.0),
            Kind::Label(text) => {
                let size = self.text(text);
                vec2(size.x, size.y.max(20.0))
            }
            Kind::Press { style: Press::Button, text, .. } => vec2((self.text(text).x + 28.0).max(56.0), BUTTON),
            Kind::Press { style: Press::Item, text, .. } => vec2(self.text(text).x + 24.0, HEIGHT),
            Kind::Press { text, .. } => vec2(self.text(text).x + 24.0, HEIGHT),
            Kind::Entry { .. } => vec2(120.0, HEIGHT),
            Kind::Number { .. } => vec2(64.0, HEIGHT),
            Kind::Slider { .. } => vec2(90.0 + GAP + SLIDER_NUMBER, HEIGHT),
            Kind::List { options, .. } => {
                let widest = options.iter().take(500).map(|option| self.text(option).x).fold(0.0, f32::max);
                vec2((widest + 44.0).clamp(80.0, 320.0), HEIGHT)
            }
            Kind::Color { .. } => vec2(96.0, HEIGHT),
            Kind::Shades { colors, .. } => vec2((colors.len() as f32 * 20.0).clamp(20.0, 400.0), HEIGHT),
            Kind::File(file) => vec2(if file.has_entry { 200.0 } else { 160.0 }, HEIGHT),
            Kind::Canvas(canvas) => canvas.size.max(Vec2::splat(1.0)),
            Kind::Tabs { tabs, .. } => {
                let strip: f32 = tabs.iter().filter(|tab| tab.visible).map(|tab| self.tab_width(tab)).sum();
                let page = |tab: &Tab| self.needs(&tab.rows).size();
                let pages = tabs.iter().map(page).fold(Vec2::ZERO, Vec2::max);
                vec2(pages.x.max(strip), BUTTON + PADDING - 4.0 + pages.y)
            }
        }
    }

    fn tab_width(&self, tab: &Tab) -> f32 {
        self.text(&tab.text).x + 24.0
    }

    /// Those in a row that show, with what they need.
    fn shown(&self, row: &Row) -> Vec<(usize, Vec2)> {
        let shown = row.widgets.iter().filter(|index| self.window.widgets[**index].visible);
        shown.map(|index| (*index, self.least(*index))).collect()
    }

    fn label(&self, row: &Row) -> Option<(usize, &str, i32)> {
        let first = *row.widgets.first()?;
        let widget = &self.window.widgets[first];
        widget.label.as_ref().filter(|_| widget.visible).map(|(text, align)| (first, text.as_str(), *align))
    }

    fn needs(&self, rows: &[Row]) -> Needs {
        let (mut needs, mut whole) = (Needs::default(), 0.0_f32);
        for row in rows {
            let shown = self.shown(row);
            if shown.is_empty() {
                continue;
            }
            let gaps = GAP * (shown.len() - 1) as f32;
            let width = match row.is_even {
                true => shown.iter().map(|(_, size)| size.x).fold(0.0, f32::max) * shown.len() as f32,
                false => shown.iter().map(|(_, size)| size.x).sum(),
            } + gaps;
            if row.is_whole {
                whole = whole.max(width);
            } else {
                needs.rest = needs.rest.max(width);
            }
            if let Some((_, text, _)) = self.label(row) {
                needs.labels = needs.labels.max(self.text(text).x + LABEL_GAP);
            }
            needs.height += if needs.height > 0.0 { GAP } else { 0.0 } + tallest(&shown);
        }
        needs.rest = needs.rest.max(whole - needs.labels);
        needs
    }

    fn place(&self, rows: &[Row], area: Rect, plan: &mut Plan) {
        let needs = self.needs(rows);
        let growing = rows.iter().filter(|row| row.grows && !self.shown(row).is_empty()).count();
        let more = ((area.height() - needs.height) / growing.max(1) as f32).max(0.0).floor();
        let mut y = area.top();
        for row in rows {
            let shown = self.shown(row);
            if shown.is_empty() {
                continue;
            }
            let height = tallest(&shown) + if row.grows { more } else { 0.0 };
            let left = area.left() + if row.is_whole { 0.0 } else { needs.labels };
            if let Some((index, _, align)) = self.label(row) {
                let room = Rect::from_min_max(pos2(area.left(), y), pos2(left - LABEL_GAP, y + height));
                plan.labels.push((index, room.with_max_y(y + label_height(align, height))));
            }
            self.place_row(row, &shown, Rect::from_min_max(pos2(left, y), pos2(area.right(), y + height)), plan);
            y += height + GAP;
        }
    }

    fn place_row(&self, row: &Row, shown: &[(usize, Vec2)], room: Rect, plan: &mut Plan) {
        let gaps = GAP * (shown.len() - 1) as f32;
        let needed: f32 = shown.iter().map(|(_, size)| size.x).sum();
        let growing = shown.iter().filter(|(index, _)| self.window.widgets[*index].grows).count();
        let more = (room.width() - gaps - needed).max(0.0) / growing.max(1) as f32;
        let mut x = room.left();
        for (index, least) in shown {
            let width = match (row.is_even, self.window.widgets[*index].grows) {
                (true, _) => (room.width() - gaps) / shown.len() as f32,
                (false, true) => least.x + more,
                (false, false) => least.x,
            };
            // In the middle of higher ones, if it can't be higher itself.
            let kind = &self.window.widgets[*index].kind;
            let height = if row.grows && matches!(kind, Kind::Canvas(_)) { room.height() } else { least.y };
            let top = if row.grows { room.top() } else { room.top() + ((room.height() - height) / 2.0).floor() };
            let rect = Rect::from_min_size(pos2(x.round(), top), vec2((x + width).round() - x.round(), height));
            plan.widgets.push((*index, rect));
            if let Kind::Tabs { tabs, chosen, align } = kind {
                self.place_tabs(*index, tabs, *chosen, *align, rect, plan);
            }
            x += width + GAP;
        }
    }

    fn place_tabs(&self, index: usize, tabs: &[Tab], chosen: usize, align: i32, rect: Rect, plan: &mut Plan) {
        let shown = || tabs.iter().enumerate().filter(|(_, tab)| tab.visible);
        let strip: f32 = shown().map(|(_, tab)| self.tab_width(tab)).sum();
        let space = BUTTON + PADDING - 4.0;
        let (top, page) = if align & BOTTOM != 0 {
            (rect.bottom() - BUTTON, rect.with_max_y(rect.bottom() - space))
        } else {
            (rect.top(), rect.with_min_y(rect.top() + space))
        };
        let mut x = if align & LEFT != 0 {
            rect.left()
        } else if align & RIGHT != 0 {
            rect.right() - strip
        } else {
            (rect.center().x - strip / 2.0).floor()
        };
        for (place, tab) in shown() {
            let width = self.tab_width(tab);
            plan.tabs.push((index, place, Rect::from_min_size(pos2(x, top), vec2(width, BUTTON))));
            x += width;
        }
        if let Some(tab) = tabs.get(chosen) {
            self.place(&tab.rows, page, plan);
        }
    }

    /// One below the other, whatever row they are in.
    fn menu(&self) -> Vec<(usize, Vec2)> {
        let rows = |rows: &[Row]| rows.iter().flat_map(|row| row.widgets.clone()).collect::<Vec<_>>();
        rows(&self.window.rows).into_iter().filter(|index| self.window.widgets[*index].visible).map(|index| (index, self.least(index))).collect()
    }
}

fn tallest(shown: &[(usize, Vec2)]) -> f32 {
    shown.iter().map(|(_, size)| size.y).fold(0.0, f32::max)
}

/// The part of a high row that a label is in the middle of.
fn label_height(align: i32, height: f32) -> f32 {
    if align & (TOP | CENTER | BOTTOM) == TOP { height.min(HEIGHT) } else { height }
}

/// Where the text of a label goes in its place.
pub(super) fn label_side(align: i32) -> Align2 {
    match (align & RIGHT != 0, align & LEFT != 0, align & BOTTOM != 0) {
        (true, _, true) => Align2::RIGHT_BOTTOM,
        (true, _, false) => Align2::RIGHT_CENTER,
        (false, true, true) => Align2::LEFT_BOTTOM,
        (false, true, false) => Align2::LEFT_CENTER,
        (false, false, true) => Align2::CENTER_BOTTOM,
        (false, false, false) => Align2::CENTER_CENTER,
    }
}

/// How much room the contents need.
pub(super) fn contents(ctx: &Context, window: &Window) -> Vec2 {
    let arranging = Arranging { ctx, window };
    if window.open.is_some_and(|open| open.is_menu) {
        let shown = arranging.menu();
        let width = shown.iter().map(|(_, size)| size.x).fold(120.0, f32::max);
        return vec2(width, shown.iter().map(|(_, size)| size.y).sum());
    }
    arranging.needs(&window.rows).size().ceil()
}

/// What is around the contents: the space at the left and at the top, and all of it.
pub(super) fn around(window: &Window) -> (Vec2, Vec2) {
    if window.open.is_some_and(|open| open.is_menu) {
        return (Vec2::splat(MENU_PADDING), Vec2::splat(2.0 * MENU_PADDING));
    }
    let top = if window.has_title { TITLE } else { PADDING };
    (vec2(PADDING, top), vec2(2.0 * PADDING, top + PADDING))
}

/// How large a dialog has to be for its title and contents.
pub(super) fn outer(ctx: &Context, window: &Window) -> Vec2 {
    let size = contents(ctx, window) + around(window).1;
    let is_menu = window.open.is_some_and(|open| open.is_menu);
    let title = match window.has_title && !is_menu {
        // With the button for closing it.
        true => text_size(ctx, &window.title, title_font()).x + PADDING + TITLE,
        false => 0.0,
    };
    vec2(size.x.max(title), size.y).ceil()
}

pub(super) fn plan(ctx: &Context, window: &Window, area: Rect) -> Plan {
    let (arranging, mut plan) = (Arranging { ctx, window }, Plan::default());
    if window.open.is_some_and(|open| open.is_menu) {
        let mut y = area.top();
        for (index, size) in arranging.menu() {
            plan.widgets.push((index, Rect::from_min_size(pos2(area.left(), y), vec2(area.width(), size.y))));
            y += size.y;
        }
    } else {
        arranging.place(&window.rows, area, &mut plan);
    }
    plan
}

impl Window {
    /// Where it is, or would be if it was open: in the middle at first. It is never
    /// larger than the window of the app, and its title can always be reached.
    pub(super) fn rect(&mut self, ctx: &Context) -> Rect {
        let screen = ctx.content_rect();
        let needed = outer(ctx, self);
        let most = (screen.size() - Vec2::splat(2.0 * MARGIN)).max(Vec2::splat(1.0)).floor();
        let side = |size: Option<f32>, needed: f32, most: f32| size.unwrap_or(needed).max(24.0).min(most);
        let size = vec2(side(self.size[0], needed.x, most.x), side(self.size[1], needed.y, most.y));
        let middle = |screen: f32, size: f32| (screen / 2.0).floor() - (size / 2.0).floor();
        let mut corner = self.corner.unwrap_or_else(|| pos2(middle(screen.width(), size.x), middle(screen.height(), size.y)));
        // Those at the right or the bottom may be the ones that stay.
        if let Some(before) = self.shown_size.filter(|_| self.open.is_some() && self.corner.is_some()) {
            let [may_fit_x, may_fit_y] = self.may_fit();
            if may_fit_x && self.autofit & RIGHT != 0 && self.size[0].is_none() {
                corner.x += before.x - size.x;
            }
            if may_fit_y && self.autofit & BOTTOM != 0 && self.size[1].is_none() {
                corner.y += before.y - size.y;
            }
        }
        let is_menu = self.open.is_some_and(|open| open.is_menu);
        // Something of it, or all of a menu.
        let part = if is_menu { size } else { size.min(vec2(60.0, TITLE)) };
        let least = if is_menu { screen.min } else { screen.min - vec2(size.x - part.x, 0.0) };
        let corner = Pos2::new(
            corner.x.min(screen.max.x - part.x).max(least.x),
            corner.y.min(screen.max.y - part.y).max(least.y),
        );
        Rect::from_min_size(corner.round(), size)
    }
}
