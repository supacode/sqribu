//! Several views of the same sprite, each with its own tab, place and zoom. Two of
//! them can be next to each other. The one under the pointer is the canvas as the
//! rest of the app knows it, so everything works in both.

use eframe::egui::{
    CursorIcon, Event, Id, LayerId, Order, Pos2, Rect, Sense, Ui, UiBuilder, WidgetInfo, accesskit::Role, vec2,
};
use serde::{Deserialize, Serialize};

use super::{App, GAP, projects::Project, theme};
use crate::canvas::Look;

/// How much of the space the first view can have.
const SHARES: std::ops::RangeInclusive<f32> = 0.15..=0.85;
/// How near to an edge of the canvas a tab goes to that side.
const NEAR: f32 = 0.3;
/// Most views to bring back in the next run.
const MOST: usize = 32;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(super) enum ViewSide {
    Beside,
    Below,
}

#[derive(Clone, Serialize, Deserialize)]
struct View {
    /// Not up to date for the view that is the canvas right now.
    look: Look,
    /// The active frame when its tab was left.
    frame: usize,
}

/// Two views next to each other.
#[derive(Clone, Serialize, Deserialize)]
struct Pair {
    side: ViewSide,
    /// Of the first view, not counting what the tools cover.
    share: f32,
    views: [usize; 2],
    /// Whether one of them was only made for this, and goes away with it.
    made: bool,
}

/// All views of a sprite, in the order of their tabs. Never without any.
#[derive(Clone, Serialize, Deserialize)]
pub(super) struct Views {
    all: Vec<View>,
    /// The one that is the canvas right now.
    current: usize,
    /// The one that was last worked in, whose tab is selected. The canvas goes back
    /// to it when the pointer is somewhere else, for the buttons and shortcuts.
    used: usize,
    /// The one before that.
    before: usize,
    /// They show as long as one of them is selected.
    pair: Option<Pair>,
}

impl Default for Views {
    fn default() -> Self {
        Self { all: vec![View { look: Look::default(), frame: 0 }], current: 0, used: 0, before: 0, pair: None }
    }
}

impl Views {
    pub(super) fn count(&self) -> usize {
        self.all.len()
    }

    /// The one whose tab is selected.
    pub(super) fn selected(&self) -> usize {
        self.used
    }

    /// Two views next to each other, if that is what there is to see.
    fn shown_pair(&self) -> Option<&Pair> {
        self.pair.as_ref().filter(|pair| pair.views.contains(&self.used))
    }

    /// The one to put next to the selected one, if there is another.
    fn partner(&self) -> Option<usize> {
        let shown = self.shown_pair().and_then(|pair| pair.views.into_iter().find(|view| *view != self.used));
        shown.or(Some(self.before).filter(|view| *view != self.used)).or((0..self.count()).find(|view| *view != self.used))
    }

    /// Has everything that points to views follow when some move.
    fn renumber(&mut self, to: impl Fn(usize) -> usize) {
        let pair = self.pair.iter_mut().flat_map(|pair| &mut pair.views);
        for view in [&mut self.current, &mut self.used, &mut self.before].into_iter().chain(pair) {
            *view = to(*view);
        }
    }

    fn is_valid(&self) -> bool {
        let count = self.count();
        let pair = self.pair.as_ref();
        (1..=MOST).contains(&count)
            && [self.current, self.used, self.before].iter().all(|view| *view < count)
            && self.all.iter().all(|view| view.look.is_valid())
            && pair.is_none_or(|pair| {
                pair.views[0] != pair.views[1] && pair.views.iter().all(|view| *view < count) && SHARES.contains(&pair.share)
            })
    }
}

impl Pair {
    /// Where both are, and what is in between.
    fn places(&self, all: Rect, covered: f32) -> ([Rect; 2], Rect) {
        let gap = theme::GUTTER;
        let (first, rest) = match self.side {
            ViewSide::Beside => all.split_left_right_at_x((all.left() + (all.width() - gap) * self.share).round()),
            ViewSide::Below => {
                all.split_top_bottom_at_y((all.top() + (all.height() - gap - covered) * self.share).round())
            }
        };
        let (between, second) = match self.side {
            ViewSide::Beside => rest.split_left_right_at_x(rest.left() + gap),
            ViewSide::Below => rest.split_top_bottom_at_y(rest.top() + gap),
        };
        ([first, second], between)
    }
}

impl Project {
    /// Makes another view the canvas.
    fn turn_to(&mut self, view: usize) {
        let Views { all, current, .. } = &mut self.views;
        if *current != view {
            self.canvas.swap_look(&mut all[*current].look);
            self.canvas.swap_look(&mut all[view].look);
            *current = view;
        }
    }

    /// Goes to a view, which goes on with its frame unless it was in sight already.
    pub(super) fn select_view(&mut self, view: usize) {
        let views = &mut self.views;
        if view >= views.count() || view == views.used {
            return;
        }
        let shown = views.shown_pair().map_or([views.used; 2], |pair| pair.views);
        if !shown.contains(&view) {
            for left in shown {
                views.all[left].frame = self.doc.active_frame();
            }
            let frame = views.all[view].frame.min(self.doc.sprite().frames().len() - 1);
            if frame != self.doc.active_frame() {
                self.playback = None;
                self.doc.select_frame(frame);
            }
        }
        (views.before, views.used) = (views.used, view);
        self.turn_to(view);
    }

    /// Adds a view that looks like the one in use, and goes there.
    pub(super) fn duplicate_view(&mut self) {
        self.turn_to(self.views.used);
        let (place, frame) = (self.views.used + 1, self.doc.active_frame());
        self.views.renumber(|view| view + usize::from(view >= place));
        self.views.all.insert(place, View { look: self.canvas.look(), frame });
        self.select_view(place);
    }

    /// Closes a view, but never the last one.
    pub(super) fn close_view(&mut self, view: usize) {
        let count = self.views.count();
        if view >= count || count == 1 {
            return;
        }
        if view == self.views.used {
            // As with other tabs, the next one takes over, unless there was one at
            // its side.
            let shown = self.views.shown_pair().and_then(|pair| pair.views.into_iter().find(|other| *other != view));
            self.select_view(shown.unwrap_or(if view + 1 < count { view + 1 } else { view - 1 }));
        }
        self.turn_to(self.views.used);
        self.views.pair.take_if(|pair| pair.views.contains(&view));
        if self.views.before == view {
            self.views.before = self.views.used;
        }
        self.views.all.remove(view);
        self.views.renumber(|other| other - usize::from(other > view));
    }

    pub(super) fn keep_only_view(&mut self, view: usize) {
        self.select_view(view);
        while self.views.count() > 1 {
            self.close_view(usize::from(self.views.used == 0));
        }
    }

    /// Puts the view in use at a side of another one.
    fn put_beside(&mut self, side: ViewSide, first: bool) {
        let used = self.views.used;
        if let Some(other) = self.views.partner() {
            let views = if first { [used, other] } else { [other, used] };
            let share = self.views.shown_pair().map_or(0.5, |pair| pair.share);
            self.views.pair = Some(Pair { side, share, views, made: false });
        }
    }

    /// What to keep for the next run, if there is more than one view.
    pub(super) fn views_to_keep(&self) -> Option<Views> {
        let mut views = self.views.clone();
        views.all[views.current] = View { look: self.canvas.look(), frame: self.doc.active_frame() };
        (views.count() > 1).then_some(views)
    }

    pub(super) fn restore_views(&mut self, mut views: Views) {
        if !views.is_valid() {
            return;
        }
        let View { look, frame } = &mut views.all[views.current];
        self.doc.select_frame((*frame).min(self.doc.sprite().frames().len() - 1));
        self.canvas.swap_look(look);
        self.views = views;
        self.turn_to(self.views.used);
    }
}

impl App {
    /// Puts another view next to this one, moves it to the other side, or ends that.
    /// If there is no other view yet, this makes one.
    pub(super) fn toggle_second_view(&mut self, side: ViewSide) {
        let project = &mut self.project;
        let views = &mut project.views;
        let used = views.used;
        if views.shown_pair().is_some()
            && let Some(pair) = &mut views.pair
        {
            if pair.side != side {
                pair.side = side;
                return;
            }
            let other = pair.views.into_iter().find(|view| *view != used).filter(|_| pair.made);
            project.turn_to(used);
            project.views.pair = None;
            if let Some(other) = other {
                project.close_view(other);
            }
            return;
        }
        let made = views.count() == 1;
        if made {
            views.all.push(View { look: Look::default(), frame: project.doc.active_frame() });
        }
        if let Some(other) = views.partner() {
            views.pair = Some(Pair { side, share: 0.5, views: [used.min(other), used.max(other)], made });
        }
    }

    pub(super) fn has_second_view(&self, side: ViewSide) -> bool {
        self.project.views.shown_pair().is_some_and(|pair| pair.side == side)
    }

    /// Whether the canvas is the second one of two views.
    pub(super) fn is_in_second_view(&self) -> bool {
        let views = &self.project.views;
        views.shown_pair().is_some_and(|pair| pair.views[1] == views.current)
    }

    /// Opens another tab for the same sprite.
    pub(super) fn duplicate_view(&mut self) {
        self.end_drag();
        self.keep_open();
        self.project.duplicate_view();
        self.scroll_to_tab = true;
    }

    /// Shows where a tab would go that is held over the canvas, and puts it there
    /// once it is let go. Returns whether it is over the canvas.
    pub(super) fn drag_view(&mut self, ui: &Ui, pos: Pos2, released: bool) -> bool {
        let all = self.canvas_space;
        if self.project.views.count() == 1 || !all.contains(pos) {
            return false;
        }
        let (x, y) = ((pos.x - all.left()) / all.width(), (pos.y - all.top()) / all.height());
        let ways = [
            (x, ViewSide::Beside, true),
            (1.0 - x, ViewSide::Beside, false),
            (y, ViewSide::Below, true),
            (1.0 - y, ViewSide::Below, false),
        ];
        let nearest = ways.into_iter().min_by(|a, b| a.0.total_cmp(&b.0)).filter(|(way, ..)| *way < NEAR);
        let Some((_, side, first)) = nearest else {
            return true;
        };
        if released {
            self.project.put_beside(side, first);
            return true;
        }
        let half = match (side, first) {
            (ViewSide::Beside, true) => all.with_max_x(all.center().x),
            (ViewSide::Beside, false) => all.with_min_x(all.center().x),
            (ViewSide::Below, true) => all.with_max_y(all.center().y),
            (ViewSide::Below, false) => all.with_min_y(all.center().y),
        };
        let painter = ui.ctx().layer_painter(LayerId::new(Order::Tooltip, Id::unique("dragged view")));
        painter.rect_filled(half.shrink(4.0), theme::RADIUS, theme::colors().accent.gamma_multiply(0.3));
        true
    }

    /// What the tools cover at the bottom.
    fn covered(&self) -> f32 {
        if self.shows_only_canvas() { 0.0 } else { self.dock_height() + GAP }
    }

    /// The part of a view that the tools leave.
    pub(super) fn clear_part(&self, view: Rect) -> Rect {
        let mut clear = view.shrink(GAP);
        clear.max.y = clear.max.y.min(self.canvas_space.bottom() - GAP - self.covered());
        clear
    }

    /// Finds out which view the pointer is in, and returns where that is. While
    /// something is dragged it stays the same.
    pub(super) fn choose_view(&mut self, ui: &Ui, popup_open: bool) -> Rect {
        let (all, covered) = (self.canvas_space, self.covered());
        let views = &self.project.views;
        let Some(pair) = views.shown_pair() else {
            return all;
        };
        let (places, _) = pair.places(all, covered);
        let (pointer, down, pressed, turned) = ui.input(|i| {
            let turned = |event: &Event| matches!(event, Event::MouseWheel { .. } | Event::Zoom(_));
            let pointer = i.pointer.hover_pos().or(i.pointer.interact_pos());
            (pointer, i.pointer.any_down(), i.pointer.any_pressed(), i.events.iter().any(turned))
        });
        if self.drag.is_none() && (!down || pressed) && !popup_open {
            // Not through the tools or a window.
            let layer = ui.layer_id();
            let within = |pos: &Pos2| ui.ctx().layer_id_at(*pos).is_none_or(|at| at == layer);
            let over = pointer.filter(within).and_then(|pos| places.iter().position(|place| place.contains(pos)));
            let wanted = over.map_or(views.used, |place| pair.views[place]);
            if over.is_some() && (pressed || turned) {
                self.project.select_view(wanted);
            }
            self.project.turn_to(wanted);
        }
        places[usize::from(self.is_in_second_view())]
    }

    /// Everything about the view that is not the canvas, and what is between them.
    pub(super) fn other_view(&mut self, ui: &mut Ui) {
        let (all, covered) = (self.canvas_space, self.covered());
        let views = &self.project.views;
        let Some(pair) = views.shown_pair() else {
            return;
        };
        let (places, between) = pair.places(all, covered);
        let used = places[usize::from(pair.views[1] == views.used)];
        let second = pair.views[1] == views.current;
        let (current, other) = (views.current, pair.views[usize::from(!second)]);
        let here = std::mem::replace(&mut self.canvas_rect, places[usize::from(!second)]);
        self.project.turn_to(other);
        self.fit_view(ui);
        let painter = ui.painter().with_clip_rect(self.canvas_rect);
        self.prepare_view(&painter);
        self.paint_view(ui, &painter);
        self.scroll_bars(ui);
        self.project.turn_to(current);
        self.canvas_rect = here;
        // Tells which one the buttons for the zoom are about.
        let line = used.with_max_y(used.top() + 2.0);
        ui.painter().rect_filled(line, 0.0, theme::colors().accent);
        self.divider(ui, between, covered);
    }

    fn divider(&mut self, ui: &mut Ui, between: Rect, covered: f32) {
        let all = self.canvas_space;
        let Some(second) = &mut self.project.views.pair else {
            return;
        };
        let place = UiBuilder::new().scope_id(Id::unique("between the views")).max_rect(between);
        let response = ui.scope_builder(place, |ui| ui.allocate_rect(between, Sense::click_and_drag())).inner;
        response.widget_info(|| WidgetInfo::labeled(Role::Splitter, true, t!("second_view.size_of_the_views")));
        let (grip, cursor) = match second.side {
            ViewSide::Beside => (vec2(3.0, 28.0), CursorIcon::ResizeHorizontal),
            ViewSide::Below => (vec2(28.0, 3.0), CursorIcon::ResizeVertical),
        };
        if let Some(pos) = response.interact_pointer_pos().filter(|_| response.dragged()) {
            let half = theme::GUTTER / 2.0;
            let share = match second.side {
                ViewSide::Beside => (pos.x - half - all.left()) / (all.width() - 2.0 * half),
                ViewSide::Below => (pos.y - half - all.top()) / (all.height() - 2.0 * half - covered),
            };
            second.share = share.clamp(*SHARES.start(), *SHARES.end());
        }
        if response.double_clicked() {
            second.share = 0.5;
        }
        let on = response.hovered() || response.dragged();
        let painter = ui.painter();
        painter.rect_filled(between, 0.0, theme::colors().window);
        let color = if on { theme::colors().accent } else { theme::colors().grip };
        painter.rect_filled(Rect::from_center_size(between.center(), grip), 1.5, color);
        response.on_hover_and_drag_cursor(cursor);
    }
}
