//! Two views of the same sprite next to each other, each with its own place and
//! zoom. The one under the pointer is the canvas as the rest of the app knows it,
//! so everything works in both.

use eframe::egui::{
    CursorIcon, Event, Id, Pos2, Rect, Sense, Ui, UiBuilder, WidgetInfo, accesskit::Role, vec2,
};

use super::{App, GAP, theme};
use crate::canvas::Look;

/// How much of the space the first view can have.
const SHARES: std::ops::RangeInclusive<f32> = 0.15..=0.85;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum ViewSide {
    Beside,
    Below,
}

pub(super) struct SecondView {
    side: ViewSide,
    /// Of the first view, not counting what the tools cover.
    share: f32,
    /// Of the view that is not the canvas right now.
    look: Look,
    /// Whether the second one is the canvas right now.
    is_second: bool,
    /// The same for the one that was last worked in. The canvas goes back to it when
    /// the pointer is somewhere else, for the buttons and shortcuts.
    used: bool,
}

impl SecondView {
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

impl App {
    /// Adds a view, moves it to the other side, or closes it.
    pub(super) fn toggle_second_view(&mut self, side: ViewSide) {
        match &mut self.project.second {
            Some(second) if second.side == side => {
                self.turn_to_used_view();
                self.project.second = None;
            }
            Some(second) => second.side = side,
            None => {
                let second = SecondView { side, share: 0.5, look: Look::default(), is_second: false, used: false };
                self.project.second = Some(second);
            }
        }
    }

    pub(super) fn has_second_view(&self, side: ViewSide) -> bool {
        self.project.second.as_ref().is_some_and(|second| second.side == side)
    }

    /// Whether the canvas is the second view.
    pub(super) fn is_in_second_view(&self) -> bool {
        self.project.second.as_ref().is_some_and(|second| second.is_second)
    }

    /// Makes the other view the canvas.
    fn turn_view(&mut self) {
        if let Some(second) = &mut self.project.second {
            self.project.canvas.swap_look(&mut second.look);
            second.is_second = !second.is_second;
        }
    }

    fn turn_to_used_view(&mut self) {
        if self.project.second.as_ref().is_some_and(|second| second.is_second != second.used) {
            self.turn_view();
        }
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
        let Some(second) = &self.project.second else {
            return all;
        };
        let (places, _) = second.places(all, covered);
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
            let (is_second, used) = (second.is_second, second.used);
            let wanted = over.map_or(used, |place| place == 1);
            if wanted != is_second {
                self.turn_view();
            }
            if let Some(second) = self.project.second.as_mut().filter(|_| over.is_some() && (pressed || turned)) {
                second.used = wanted;
            }
        }
        places[usize::from(self.is_in_second_view())]
    }

    /// Everything about the view that is not the canvas, and what is between them.
    pub(super) fn other_view(&mut self, ui: &mut Ui) {
        let (all, covered) = (self.canvas_space, self.covered());
        let Some(second) = &self.project.second else {
            return;
        };
        let (places, between) = second.places(all, covered);
        let used = places[usize::from(second.used)];
        let here = std::mem::replace(&mut self.canvas_rect, places[usize::from(!second.is_second)]);
        self.turn_view();
        self.fit_view(ui);
        let painter = ui.painter().with_clip_rect(self.canvas_rect);
        self.prepare_view(&painter);
        self.paint_view(ui, &painter);
        self.scroll_bars(ui);
        self.turn_view();
        self.canvas_rect = here;
        // Tells which one the buttons for the zoom are about.
        let line = used.with_max_y(used.top() + 2.0);
        ui.painter().rect_filled(line, 0.0, theme::ACCENT);
        self.divider(ui, between, covered);
    }

    fn divider(&mut self, ui: &mut Ui, between: Rect, covered: f32) {
        let all = self.canvas_space;
        let Some(second) = &mut self.project.second else {
            return;
        };
        let place = UiBuilder::new().scope_id(Id::unique("between the views")).max_rect(between);
        let response = ui.scope_builder(place, |ui| ui.allocate_rect(between, Sense::click_and_drag())).inner;
        response.widget_info(|| WidgetInfo::labeled(Role::Splitter, true, "Size of the views"));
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
        let color = if on { theme::ACCENT } else { theme::colors().grip };
        painter.rect_filled(Rect::from_center_size(between.center(), grip), 1.5, color);
        response.on_hover_and_drag_cursor(cursor);
    }
}
