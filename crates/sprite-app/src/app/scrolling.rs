//! Bars for moving the view of the canvas, and moving it along when something is
//! dragged past an edge.

use eframe::egui::{Id, Rect, Sense, Ui, Vec2, WidgetInfo, accesskit::Role, pos2, vec2};

use super::{App, Drag, GAP, theme};

/// How wide the bars are, and how much of the edge is for them.
const BAR: f32 = 6.0;
const ROOM: f32 = 12.0;
const SHORTEST: f32 = 24.0;
/// How far from the edge the canvas starts to move already.
const NEAR: f32 = 4.0;
/// How far the sprite can go inside of the edge that way.
const MARGIN: f32 = 24.0;
/// In points for each second, right at the edge and for every point beyond.
const SLOWEST: f32 = 120.0;
const FASTER: f32 = 12.0;
const FASTEST: f32 = 2400.0;

/// A direction, for what is the same in both.
#[derive(Clone, Copy)]
struct Along {
    /// From start to end, of what can be seen and of the sprite.
    view: [f32; 2],
    sprite: [f32; 2],
}

impl Along {
    /// What the bar goes through: enough to have any part of the sprite in the
    /// middle, and never less than what can be seen.
    fn all(self) -> [f32; 2] {
        let half = (self.view[1] - self.view[0]) / 2.0;
        [(self.sprite[0] - half).min(self.view[0]), (self.sprite[1] + half).max(self.view[1])]
    }

    /// Where the handle of the bar starts and ends, as parts of its length. `None`
    /// if everything can be seen.
    fn handle(self) -> Option<[f32; 2]> {
        let hidden = self.sprite[0] < self.view[0] - 0.5 || self.sprite[1] > self.view[1] + 0.5;
        let all = self.all();
        hidden.then(|| self.view.map(|at| (at - all[0]) / (all[1] - all[0])))
    }

    /// How far to move the sprite in this time if the pointer is at a place.
    fn follow(self, pointer: f32, endless: bool, time: f32) -> f32 {
        let start = self.view[0] + NEAR - pointer;
        let end = pointer - (self.view[1] - NEAR);
        let speed = |beyond: f32| (SLOWEST + beyond * FASTER).min(FASTEST) * time;
        let up_to = |left: f32| if endless { f32::INFINITY } else { left.max(0.0) };
        if start > 0.0 {
            speed(start).min(up_to(self.view[0] + MARGIN - self.sprite[0]))
        } else if end > 0.0 {
            -speed(end).min(up_to(self.sprite[1] - (self.view[1] - MARGIN)))
        } else {
            0.0
        }
    }
}

impl App {
    fn along(&self) -> [Along; 2] {
        let (view, sprite) = (self.canvas_rect, self.sprite_rect());
        [
            Along { view: [view.left(), view.right()], sprite: [sprite.left(), sprite.right()] },
            Along { view: [view.top(), view.bottom()], sprite: [sprite.top(), sprite.bottom()] },
        ]
    }

    /// Along the right and the lower edge of the canvas, as long as the sprite
    /// goes on beyond them.
    pub(super) fn scroll_bars(&mut self, ui: &mut Ui) {
        if !self.display.scroll_bars || self.shows_only_canvas() {
            return;
        }
        let area = self.canvas_rect;
        let names = [t!("scrolling.scroll_left_and_right"), t!("scrolling.scroll_up_and_down")];
        for (index, name) in names.into_iter().enumerate() {
            let along = self.along()[index];
            let Some(handle) = along.handle() else {
                continue;
            };
            // The corner is for neither.
            let track = if index == 0 {
                Rect::from_min_max(pos2(area.left() + GAP, area.bottom() - ROOM), pos2(area.right() - ROOM, area.bottom()))
            } else {
                Rect::from_min_max(pos2(area.right() - ROOM, area.top() + GAP), pos2(area.right(), area.bottom() - ROOM))
            };
            let length = track.size()[index];
            let size = ((handle[1] - handle[0]) * length).max(SHORTEST).min(length);
            let start = (handle[0] / (1.0 - (handle[1] - handle[0])) * (length - size)).clamp(0.0, length - size);
            let mut bar = Rect::from_min_size(track.min, track.size());
            bar.min[index] = track.min[index] + start;
            bar.max[index] = bar.min[index] + size;
            let across = 1 - index;
            bar.min[across] = track.center()[across] - BAR / 2.0;
            bar.max[across] = bar.min[across] + BAR;

            let response = ui.interact(track, Id::unique((name, self.is_in_second_view())), Sense::click_and_drag());
            response.widget_info(|| WidgetInfo::labeled(Role::ScrollBar, true, name));
            let all = along.all();
            let step = (all[1] - all[0] - (along.view[1] - along.view[0])) / (length - size).max(1.0);
            let mut by = 0.0;
            if let Some(pos) = response.interact_pointer_pos() {
                if response.drag_started() || response.clicked() {
                    // Next to the handle, it goes there first.
                    let from = ui.input(|i| i.pointer.press_origin()).unwrap_or(pos);
                    if from[index] < bar.min[index] || from[index] > bar.max[index] {
                        by = pos[index] - bar.center()[index];
                    }
                }
                if response.dragged() && by == 0.0 {
                    by = response.drag_delta()[index];
                }
            }
            if by != 0.0 {
                let mut pan = Vec2::ZERO;
                pan[index] = -by * step;
                self.project.canvas.pan_by(pan);
            }
            let strong = response.hovered() || response.dragged();
            let color = theme::colors().text.gamma_multiply(if strong { 0.55 } else { 0.28 });
            ui.painter().with_clip_rect(area).rect_filled(bar, BAR / 2.0, color);
        }
    }

    /// Moves the view if what is being dragged goes past an edge. What is there
    /// comes in as long as there is more of the sprite.
    pub(super) fn scroll_along(&mut self, ui: &Ui) {
        let fixed = matches!(
            self.drag,
            None | Some(Drag::Undecided(_) | Drag::Pan | Drag::Zoom(_) | Drag::Pick { .. } | Drag::Axis(_) | Drag::Value(_))
        );
        if fixed || !self.display.edge_scroll {
            return;
        }
        let (pointer, time) = ui.input(|i| (i.pointer.interact_pos(), i.stable_dt.min(0.05)));
        let Some(pos) = pointer.filter(|_| ui.input(|i| i.pointer.any_down())) else {
            return;
        };
        let tiled = self.project.doc.tiled();
        let [across, mut down] = self.along();
        if !self.shows_only_canvas() {
            // The tools are in front of what is at the lower edge.
            down.sprite[1] += self.dock_height() + GAP;
        }
        let by = vec2(across.follow(pos.x, tiled.x, time), down.follow(pos.y, tiled.y, time));
        if by != Vec2::ZERO {
            self.project.canvas.pan_by(by);
            ui.ctx().request_repaint();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bars_show_what_can_be_seen() {
        let along = |sprite| Along { view: [0.0, 100.0], sprite };
        assert_eq!(along([10.0, 90.0]).handle(), None);
        // The middle of the sprite is in the middle of the bar.
        let [start, end] = along([-150.0, 250.0]).handle().unwrap();
        assert!((start + end - 1.0).abs() < 1e-5 && (end - start - 0.2).abs() < 1e-5);
        // Its start at the left edge.
        let [start, _] = along([0.0, 400.0]).handle().unwrap();
        assert!((start - 0.1).abs() < 1e-5);
        // Far outside, the bar is at one end.
        assert_eq!(along([400.0, 800.0]).handle().unwrap()[0], 0.0);
    }

    #[test]
    fn it_moves_only_as_long_as_there_is_more() {
        let along = Along { view: [0.0, 100.0], sprite: [-50.0, 100.0] };
        assert_eq!(along.follow(50.0, false, 0.1), 0.0);
        assert!(along.follow(-10.0, false, 0.1) > along.follow(1.0, false, 0.1));
        assert_eq!(along.follow(-1000.0, false, 0.1), 74.0);
        assert_eq!(along.follow(1000.0, false, 0.1), -24.0);
        assert!(along.follow(1000.0, true, 0.1) < -200.0);
        let inside = Along { sprite: [30.0, 60.0], ..along };
        assert_eq!((inside.follow(-9.0, false, 0.1), inside.follow(109.0, false, 0.1)), (0.0, 0.0));
    }
}
