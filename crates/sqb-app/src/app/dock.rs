//! The tools, floating above the lower edge of the canvas. Similar ones share
//! a button, which shows the one that was used last and opens a strip with all
//! of them.

use eframe::egui::{self, Align2, Id, Key, Order, Pos2, Rect, Shape, Stroke, Ui, Vec2, pos2, vec2};

use super::{App, Command, GAP, Tool, theme};
use crate::widgets::tool_button;

/// Between the tools, and around them.
const DOCK_GAP: f32 = 4.0;
const DOCK_PADDING: f32 = 5.0;
/// Between the dock and the strip above it.
const STRIP_GAP: f32 = 6.0;

const GROUPS: [&[Tool]; 14] = [
    &[Tool::Pencil, Tool::Spray],
    &[Tool::Eraser],
    &[Tool::Line, Tool::Curve],
    &[Tool::Rectangle, Tool::FilledRectangle, Tool::IsometricBox],
    &[Tool::Ellipse, Tool::FilledEllipse],
    &[Tool::Contour, Tool::Polygon],
    &[Tool::Fill, Tool::Gradient],
    &[Tool::Blur, Tool::Jumble],
    &[Tool::Text],
    &[Tool::Eyedropper],
    &[
        Tool::Marquee,
        Tool::EllipseMarquee,
        Tool::Lasso,
        Tool::PolygonLasso,
        Tool::Wand,
    ],
    &[Tool::Move],
    &[Tool::Slice],
    &[Tool::Zoom, Tool::Hand],
];

pub(super) struct Dock {
    /// The tool that each group shows.
    shown: [Tool; GROUPS.len()],
    /// The group with an open strip.
    open: Option<usize>,
    /// The group whose button is being held. Its tools can be chosen by letting
    /// go of the button on them.
    held: Option<usize>,
}

impl Default for Dock {
    fn default() -> Self {
        Self {
            shown: GROUPS.map(|tools| tools[0]),
            open: None,
            held: None,
        }
    }
}

impl Dock {
    fn toggle(&mut self, group: usize) {
        let opens = GROUPS[group].len() > 1 && self.open != Some(group);
        self.open = opens.then_some(group);
    }
}

impl App {
    /// What the key of a tool stands for. Those that come outlined and filled
    /// have the same one, and so do blur and jumble: it brings back the last one used, and pressing it again
    /// switches to the other.
    pub(super) fn tool_for_key(&self, tool: Tool) -> Tool {
        let Some(other) = tool.counterpart() else {
            return tool;
        };
        if !self.keymap.keys(Command::Tool(other)).is_empty() {
            return tool;
        }
        if self.tool == tool {
            other
        } else if self.tool != other && self.dock.shown.contains(&other) {
            other
        } else {
            tool
        }
    }

    /// Chooses the next tool, of those that share a button or of the buttons.
    pub(super) fn step_tool(&mut self, forward: bool, same_button: bool) {
        let Some(group) = GROUPS.iter().position(|tools| tools.contains(&self.tool)) else {
            return;
        };
        self.dock.shown[group] = self.tool;
        let tools = if same_button { GROUPS[group] } else { &self.dock.shown[..] };
        let at = tools.iter().position(|tool| *tool == self.tool).unwrap_or(0);
        let by = if forward { 1 } else { tools.len() - 1 };
        self.tool = tools[(at + by) % tools.len()];
        self.brushes.taking = false;
    }

    pub(super) fn dock(&mut self, ui: &Ui) {
        // Keys choose tools too. A borrowed one goes back soon.
        if self.borrowed.is_none()
            && let Some(group) = GROUPS.iter().position(|tools| tools.contains(&self.tool)) {
            self.dock.shown[group] = self.tool;
        }
        let (pointer, moved, pressed, released) = ui.input(|i| {
            let pointer = &i.pointer;
            let moved = pointer.delta() != Vec2::ZERO;
            (pointer.interact_pos(), moved, pointer.primary_pressed(), pointer.primary_released())
        });
        if !ui.input(|i| i.pointer.primary_down()) && !released {
            self.dock.held = None;
        }

        let area = self.canvas_space;
        let in_row = GROUPS.len().div_ceil(self.dock_rows());
        let mut buttons = [Rect::NOTHING; GROUPS.len()];
        let dock = egui::Area::new(Id::unique("dock"))
            .pivot(Align2::CENTER_BOTTOM)
            .fixed_pos(pos2(area.center().x, area.bottom() - GAP))
            .constrain(false)
            .fade_in(false)
            .show(ui.ctx(), |ui| {
                ui.set_clip_rect(area);
                theme::floating(12, DOCK_PADDING as i8).show(ui, |ui| {
                    ui.spacing_mut().item_spacing = Vec2::splat(DOCK_GAP);
                    for row in 0..GROUPS.len().div_ceil(in_row) {
                        ui.horizontal(|ui| {
                            for group in (row * in_row..GROUPS.len()).take(in_row) {
                                buttons[group] = self.group_button(ui, group, pressed);
                            }
                        });
                    }
                })
            })
            .response
            .rect;

        let on_button = |pos: Pos2| buttons.iter().position(|button| button.contains(pos));
        let over = pointer.and_then(on_button);
        // Holding the button, the pointer can go on to other groups.
        if let Some(group) = over.filter(|group| self.dock.held.is_some_and(|held| held != *group)) {
            if released {
                self.tool = self.dock.shown[group];
            } else if moved {
                self.dock.open = Some(group).filter(|group| GROUPS[*group].len() > 1);
            }
        }
        let strip = self.dock.open.map(|group| {
            let above = pos2(buttons[group].center().x, dock.top() - STRIP_GAP);
            self.strip(ui, group, above, pointer.filter(|_| released))
        });
        if released {
            self.dock.held = None;
        }

        // It must not be in the way of drawing, so there is no need to click
        // for closing it.
        let around = |rect: Rect, pos: Pos2| rect.expand(GAP).contains(pos);
        let away = pointer.is_some_and(|pos| {
            !around(dock, pos) && !strip.is_some_and(|strip| around(strip, pos))
        });
        let leaves = away && self.dock.held.is_none() && (moved || pressed);
        if leaves || ui.input(|i| i.key_pressed(Key::Escape)) {
            self.dock.open = None;
        }
    }

    fn group_button(&mut self, ui: &mut Ui, group: usize, pressed: bool) -> Rect {
        let tool = self.dock.shown[group];
        let selected = self.tool == tool;
        // The strip is where the name would be.
        let hint = self.dock.open.is_none().then(|| self.hint(ui.ctx(), Command::Tool(tool)));
        let response = tool_button(ui, tool.icon(), tool.name(), hint.as_deref(), selected, false);
        fill_icon(ui, tool, response.rect, selected);
        let rect = response.rect;
        if GROUPS[group].len() > 1 {
            let corner = rect.max - Vec2::splat(5.0);
            let points = vec![corner, corner - vec2(5.0, 0.0), corner - vec2(0.0, 5.0)];
            let color = if selected { theme::colors().on_accent } else { theme::colors().muted };
            ui.painter().add(Shape::convex_polygon(points, color, Stroke::NONE));
        }
        let pressed = pressed && response.is_pointer_button_down_on();
        // Without having been held, it was a key, or a very short click.
        if pressed || (response.clicked() && self.dock.held != Some(group)) {
            self.dock.toggle(group);
            self.tool = tool;
        }
        if pressed {
            self.dock.held = Some(group);
        }
        rect
    }

    /// All tools of a group, with the middle of the lower edge at a position.
    /// Returns what it covers.
    fn strip(&mut self, ui: &Ui, group: usize, at: Pos2, released: Option<Pos2>) -> Rect {
        let area = self.canvas_space;
        let half = dock_length(GROUPS[group].len()) / 2.0 + GAP;
        let x = at.x.min(area.right() - half).max(area.left() + half);
        let held = self.dock.held.is_some();
        egui::Area::new(Id::unique("tool strip"))
            .order(Order::Foreground)
            .pivot(Align2::CENTER_BOTTOM)
            .fixed_pos(pos2(x, at.y))
            .constrain(false)
            .fade_in(false)
            .show(ui.ctx(), |ui| {
                theme::floating(12, DOCK_PADDING as i8).show(ui, |ui| {
                    ui.spacing_mut().item_spacing = Vec2::splat(DOCK_GAP);
                    ui.horizontal(|ui| {
                        for tool in GROUPS[group] {
                            let hint = self.hint(ui.ctx(), Command::Tool(*tool));
                            let selected = self.tool == *tool;
                            let button = tool_button(ui, tool.icon(), tool.name(), Some(&hint), selected, held);
                            fill_icon(ui, *tool, button.rect, selected);
                            let dropped = held && released.is_some_and(|pos| button.rect.contains(pos));
                            if button.clicked() || dropped {
                                self.tool = *tool;
                                self.dock.open = None;
                            }
                        }
                    });
                });
            })
            .response
            .rect
    }

    /// More than one if the canvas is too narrow for all buttons side by side.
    fn dock_rows(&self) -> usize {
        let fits = |rows: &usize| {
            let width = dock_length(GROUPS.len().div_ceil(*rows));
            width <= self.canvas_space.width() - 2.0 * GAP
        };
        (1..GROUPS.len()).find(fits).unwrap_or(GROUPS.len())
    }

    /// How much of the canvas the dock takes up.
    pub(super) fn dock_height(&self) -> f32 {
        dock_length(self.dock_rows())
    }
}

/// Fills the icon of a tool that draws filled shapes. The font only has outlines.
fn fill_icon(ui: &Ui, tool: Tool, button: Rect, selected: bool) {
    let color = if selected { theme::colors().on_accent } else { theme::colors().text };
    let middle = button.center();
    match tool {
        Tool::FilledRectangle => {
            let inside = Rect::from_center_size(middle, vec2(15.0, 11.5));
            ui.painter().rect_filled(inside, 1.0, color);
        }
        Tool::FilledEllipse => {
            ui.painter().circle_filled(middle, 7.5, color);
        }
        _ => {}
    }
}

/// How long a row or column of tools is, with what is around it.
fn dock_length(tools: usize) -> f32 {
    tools as f32 * (theme::TOOL_SIZE + DOCK_GAP) - DOCK_GAP + 2.0 * DOCK_PADDING
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_tool_is_in_one_group() {
        let grouped: Vec<_> = GROUPS.concat();
        assert_eq!(grouped, Tool::ALL.map(|(tool, _)| tool));
    }
}
