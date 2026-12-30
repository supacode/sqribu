//! Changing a value, such as the size of the brush, by dragging on the canvas
//! with some keys held. Sideways and up or down can be for different ones.

use eframe::egui::{Align, Align2, Area, CursorIcon, Id, Label, Layout, Modifiers, Order, Painter, Pos2, Role, Ui, WidgetInfo, vec2};
use serde::{Deserialize, Serialize};

use super::{
    App, Drag, GAP,
    menu::Menu,
    theme,
    wheel::{COMBINATIONS, WheelAction, combination},
};
use crate::platform::is_mac;

/// How far to drag for twice the zoom.
const DOUBLE: f32 = 100.0;

/// The keys of each combination but the first, which is none.
fn keys() -> [&'static str; COMBINATIONS - 1] {
    if is_mac() {
        [t!("value_drag.shift"), t!("value_drag.cmd"), t!("value_drag.shift_cmd"), t!("value_drag.alt"), t!("value_drag.shift_alt"), t!("value_drag.alt_cmd"), t!("value_drag.shift_alt_cmd")]
    } else {
        [t!("value_drag.shift"), t!("value_drag.ctrl"), t!("value_drag.ctrl_shift"), t!("value_drag.alt"), t!("value_drag.shift_alt"), t!("value_drag.ctrl_alt"), t!("value_drag.ctrl_shift_alt")]
    }
}

/// The same for the list of shortcuts.
fn drags() -> [&'static str; COMBINATIONS - 1] {
    if is_mac() {
        [t!("value_drag.shift_drag"), t!("value_drag.cmd_drag"), t!("value_drag.shift_cmd_drag"), t!("value_drag.alt_drag"), t!("value_drag.shift_alt_drag"), t!("value_drag.alt_cmd_drag"), t!("value_drag.shift_alt_cmd_drag")]
    } else {
        [t!("value_drag.shift_drag"), t!("value_drag.ctrl_drag"), t!("value_drag.ctrl_shift_drag"), t!("value_drag.alt_drag"), t!("value_drag.shift_alt_drag"), t!("value_drag.ctrl_alt_drag"), t!("value_drag.ctrl_shift_alt_drag")]
    }
}

/// What changes with each combination of keys, sideways and up or down. If it
/// is nothing both ways, they do what they do for the tool.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct DragSettings([[WheelAction; 2]; COMBINATIONS - 1]);

impl Default for DragSettings {
    fn default() -> Self {
        let mut chosen = [[WheelAction::Nothing; 2]; COMBINATIONS - 1];
        // Alt and Cmd.
        chosen[5][0] = WheelAction::BrushSize;
        Self(chosen)
    }
}

impl DragSettings {
    /// For the list of shortcuts.
    pub(super) fn rows(self) -> impl Iterator<Item = (&'static str, &'static str)> {
        let rows = self.0.into_iter().zip(drags());
        let rows = rows.flat_map(|(actions, keys)| actions.map(|action| (action, keys)));
        rows.filter(|(action, _)| *action != WheelAction::Nothing).map(|(action, keys)| (action.name(), keys))
    }
}

pub(super) struct ValueDrag {
    from: Pos2,
    last: Pos2,
    /// For dragging sideways, and up or down.
    actions: [WheelAction; 2],
    /// The steps that were taken.
    steps: [i32; 2],
}

impl App {
    /// What dragging with these keys would change, if anything.
    fn dragged_values(&self, modifiers: Modifiers) -> Option<[WheelAction; 2]> {
        // On macOS this is a right-click.
        let menu = is_mac() && modifiers.ctrl;
        if menu || self.brushes.taking || self.project.typing.is_some() {
            return None;
        }
        let actions = self.value_drags.0[combination(modifiers).checked_sub(1)?];
        // Without a brush, the keys can be for the tool.
        let useful = |action: WheelAction| match action {
            WheelAction::Nothing => false,
            WheelAction::BrushSize | WheelAction::BrushAngle => self.uses_brush(),
            _ => true,
        };
        actions.into_iter().any(useful).then_some(actions)
    }

    pub(super) fn start_value_drag(&self, pos: Pos2, modifiers: Modifiers) -> Option<Drag> {
        let actions = self.dragged_values(modifiers)?;
        Some(Drag::Value(ValueDrag { from: pos, last: pos, actions, steps: [0; 2] }))
    }

    pub(super) fn drag_value(&mut self, drag: &mut ValueDrag, pos: Pos2) {
        let along = |to: Pos2| [to.x - drag.from.x, drag.from.y - to.y];
        let (now, before) = (along(pos), along(drag.last));
        drag.last = pos;
        for (way, action) in drag.actions.into_iter().enumerate() {
            if action == WheelAction::Zoom {
                let factor = ((now[way] - before[way]) / DOUBLE).exp2();
                self.project.canvas.zoom_by(factor, self.canvas_rect, drag.from);
                continue;
            }
            let steps = (now[way] / self.step_length(action)).trunc() as i32;
            let more = steps - drag.steps[way];
            drag.steps[way] = steps;
            // To the right is down in a list.
            let up = (more > 0) != (way == 0 && action.goes_through_list());
            for _ in 0..more.abs() {
                self.fine_step(action, up, drag.from);
            }
        }
    }

    /// How far to drag for a step.
    fn step_length(&self, action: WheelAction) -> f32 {
        match action {
            // These double.
            WheelAction::BrushSize if self.custom_brush().is_some() => 32.0,
            WheelAction::BrushSize => 4.0,
            WheelAction::BrushAngle => 8.0,
            WheelAction::LeftColor | WheelAction::RightColor | WheelAction::Frame => 12.0,
            WheelAction::Layer | WheelAction::Ink | WheelAction::SameTools | WheelAction::OtherTools => 32.0,
            _ => 2.0,
        }
    }

    pub(super) fn value_drag_cursor(&self, modifiers: Modifiers) -> Option<CursorIcon> {
        let actions = match &self.drag {
            Some(Drag::Value(drag)) => drag.actions,
            Some(_) => return None,
            None => self.dragged_values(modifiers)?,
        };
        Some(match actions {
            [_, WheelAction::Nothing] => CursorIcon::ResizeHorizontal,
            [WheelAction::Nothing, _] => CursorIcon::ResizeVertical,
            _ => CursorIcon::Move,
        })
    }

    /// Shows the values next to where the drag began, and the brush there.
    pub(super) fn paint_value_drag(&self, ui: &Ui, painter: &Painter) {
        let Some(Drag::Value(drag)) = &self.drag else {
            return;
        };
        if self.uses_brush() {
            let outline = self.project.doc.dab_outline(self.dab(self.cell_at(drag.from), 0.0));
            self.project.canvas.paint_brush(painter, self.canvas_rect, &outline, self.display.cursor.color());
        }
        let shown = drag.actions.iter().filter(|action| **action != WheelAction::Nothing);
        let lines: Vec<_> = shown.map(|action| format!("{}: {}", action.name(), self.value_text(*action))).collect();
        Area::new(Id::unique("dragged value"))
            .order(Order::Tooltip)
            .interactable(false)
            .fade_in(false)
            .pivot(Align2::CENTER_TOP)
            .fixed_pos(self.canvas_rect.center_top() + vec2(0.0, GAP))
            .show(ui.ctx(), |ui| {
                theme::floating(theme::CARD_RADIUS, 10).show(ui, |ui| {
                    ui.add(Label::new(lines.join("\n")).extend());
                });
            });
    }

    fn value_text(&self, action: WheelAction) -> String {
        let doc = &self.project.doc;
        let layer = &doc.sprite().layers()[doc.active_layer()];
        let percent = |opacity: u8| format!("{}%", (u32::from(opacity) * 100 + 127) / 255);
        let entry = |ink: super::Ink| ink.index.map_or_else(|| t!("value_drag.not_in_the_palette").to_owned(), |i| i.to_string());
        if let Some(part) = action.part() {
            return self.picker.part_text(self.primary.color, part);
        }
        match action {
            WheelAction::Zoom => format!("{:.0}%", self.project.canvas.zoom() * 100.0),
            WheelAction::BrushSize => self.brush_width().to_string(),
            WheelAction::BrushAngle if self.can_turn_brush() => format!("{}°", self.brush_look().1),
            WheelAction::LeftColor | WheelAction::RightColor if doc.places_tiles() => {
                t!("value_drag.tile_index", index = self.current_tile().index)
            }
            WheelAction::LeftColor => entry(self.primary),
            WheelAction::RightColor => entry(self.secondary),
            WheelAction::Frame => (doc.active_frame() + 1).to_string(),
            WheelAction::Layer => layer.name.clone(),
            WheelAction::LayerOpacity => percent(layer.opacity),
            WheelAction::CelOpacity => percent(layer.cel_opacity(doc.active_frame())),
            WheelAction::SameTools | WheelAction::OtherTools => self.tool.name().to_owned(),
            WheelAction::Ink => self.ink_kind().name().to_owned(),
            WheelAction::InkOpacity => format!("{}%", self.ink.opacity),
            _ => t!("value_drag.none").to_owned(),
        }
    }

    pub(super) fn value_drag_rows(&mut self, ui: &mut Ui) {
        ui.colored_label(theme::colors().muted, t!("value_drag.drag_on_the_canvas_with_these_keys"));
        for (way, direction) in [t!("value_drag.sideways"), t!("value_drag.up_or_down")].into_iter().enumerate() {
            ui.add_space(6.0);
            ui.colored_label(theme::colors().muted, direction);
            for (index, keys) in keys().iter().enumerate() {
                let mut menu = Menu::default();
                // There are other ways to pan by dragging.
                let actions = || WheelAction::ALL.into_iter().filter(|action| !action.pans());
                for (place, action) in actions().enumerate() {
                    let name = if action == WheelAction::Nothing { t!("value_drag.as_the_tool_does") } else { action.name() };
                    menu.choice(name, action == self.value_drags.0[index][way], place);
                }
                let chosen = ui.horizontal(|ui| {
                    let name = format!("{keys}, {}", direction.to_lowercase());
                    let label = ui.label(*keys);
                    // The list would have the same name both ways.
                    label.widget_info(|| WidgetInfo::labeled(Role::Label, true, &name));
                    let right = Layout::right_to_left(Align::Center);
                    ui.with_layout(right, |ui| self.drop_down(ui, &name, 180.0, label.id, menu)).inner
                });
                if let Some(action) = chosen.inner.and_then(|place| actions().nth(place)) {
                    self.value_drags.0[index][way] = action;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::Tool;
    use eframe::egui::{Context, pos2};

    fn drag(app: &mut App, actions: [WheelAction; 2], places: &[(f32, f32)]) {
        let mut drag = ValueDrag { from: Pos2::ZERO, last: Pos2::ZERO, actions, steps: [0; 2] };
        for (x, y) in places {
            app.drag_value(&mut drag, pos2(*x, *y));
        }
    }

    #[test]
    fn values_follow_the_pointer_both_ways() {
        let mut app = App::new(&Context::default());
        let size = app.brush_size;
        let both = [WheelAction::BrushSize, WheelAction::LayerOpacity];
        drag(&mut app, both, &[(10.0, 3.0), (41.0, 20.0)]);
        assert_eq!(app.brush_size, size + 10);
        let opacity = |app: &App| app.project.doc.sprite().layers()[0].opacity;
        assert_eq!(opacity(&app), 230);
        // And back, in one step for undo.
        drag(&mut app, both, &[(-39.0, 0.0), (-39.0, 80.0)]);
        assert_eq!((app.brush_size, opacity(&app)), (size + 1, 128));
        app.project.doc.commit();
        assert_eq!(app.project.doc.steps().collect::<Vec<_>>(), ["Layer Opacity"]);
    }

    #[test]
    fn to_the_right_is_the_next_one() {
        let mut app = App::new(&Context::default());
        drag(&mut app, [WheelAction::OtherTools, WheelAction::Nothing], &[(40.0, 0.0)]);
        assert_eq!(app.tool, Tool::Eraser);
        drag(&mut app, [WheelAction::Nothing, WheelAction::OtherTools], &[(0.0, -40.0)]);
        assert_eq!(app.tool, Tool::Pencil);
        app.use_palette_color(3, false);
        drag(&mut app, [WheelAction::LeftColor, WheelAction::Nothing], &[(30.0, 0.0)]);
        assert_eq!(app.primary.index, Some(5));
    }

    #[test]
    fn the_brush_only_matters_to_tools_that_have_one() {
        let mut app = App::new(&Context::default());
        let keys = Modifiers::ALT | Modifiers::COMMAND;
        assert!(app.dragged_values(keys).is_some());
        assert!(app.dragged_values(Modifiers::NONE).is_none());
        assert!(app.dragged_values(Modifiers::ALT).is_none());
        app.tool = Tool::Marquee;
        assert!(app.dragged_values(keys).is_none());
    }
}
