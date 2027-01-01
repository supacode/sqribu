//! What the mouse wheel does on the canvas, which depends on the keys that are
//! held. Two fingers on a trackpad always pan if there are none.

use eframe::egui::{Modifiers, MouseWheelUnit, Pos2, Ui, Vec2, vec2};
use serde::{Deserialize, Serialize};
use sqb_core::Tile;

use super::{App, Command, menu::Menu};
use crate::platform::is_mac;
use crate::color_picker::Part;

/// How far a step of the wheel pans.
const PAN: f32 = 40.0;
/// How far two fingers have to move for a step.
const STEP: f32 = 24.0;
/// How much a step changes an opacity, in percent.
const FADE: i32 = 5;
/// The same when dragging.
const FINE_FADE: i32 = 1;
/// How much a step changes a hue, in degrees.
const TURN: f64 = 10.0;
const FINE_TURN: f64 = 2.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(super) enum WheelAction {
    Nothing,
    Zoom,
    PanVertically,
    PanHorizontally,
    BrushSize,
    BrushAngle,
    Frame,
    Layer,
    LeftColor,
    RightColor,
    LayerOpacity,
    CelOpacity,
    SameTools,
    OtherTools,
    Ink,
    InkOpacity,
    Hue,
    Saturation,
    Value,
    /// Of HSL, where it means something else.
    LightSaturation,
    Lightness,
    ColorOpacity,
}

impl WheelAction {
    pub(super) const ALL: [Self; 22] = [
        Self::Zoom,
        Self::PanVertically,
        Self::PanHorizontally,
        Self::BrushSize,
        Self::BrushAngle,
        Self::LeftColor,
        Self::RightColor,
        Self::Frame,
        Self::Layer,
        Self::LayerOpacity,
        Self::CelOpacity,
        Self::OtherTools,
        Self::SameTools,
        Self::Ink,
        Self::InkOpacity,
        Self::Hue,
        Self::Saturation,
        Self::Value,
        Self::LightSaturation,
        Self::Lightness,
        Self::ColorOpacity,
        Self::Nothing,
    ];

    pub(super) fn name(self) -> &'static str {
        match self {
            Self::Nothing => t!("wheel.nothing"),
            Self::Zoom => t!("wheel.zoom"),
            Self::PanVertically => t!("wheel.pan_vertically"),
            Self::PanHorizontally => t!("wheel.pan_horizontally"),
            Self::BrushSize => t!("wheel.brush_size"),
            Self::BrushAngle => t!("wheel.brush_angle"),
            Self::Frame => t!("wheel.frame"),
            Self::Layer => t!("wheel.layer"),
            Self::LeftColor => t!("wheel.left_color"),
            Self::RightColor => t!("wheel.right_color"),
            Self::LayerOpacity => t!("wheel.layer_opacity"),
            Self::CelOpacity => t!("wheel.cel_opacity"),
            Self::OtherTools => t!("wheel.tool"),
            Self::SameTools => t!("wheel.similar_tool"),
            Self::Ink => t!("wheel.ink"),
            Self::InkOpacity => t!("wheel.ink_opacity"),
            Self::Hue => t!("wheel.hue"),
            Self::Saturation => t!("wheel.saturation_hsv"),
            Self::Value => t!("wheel.value_hsv"),
            Self::LightSaturation => t!("wheel.saturation_hsl"),
            Self::Lightness => t!("wheel.lightness_hsl"),
            Self::ColorOpacity => t!("wheel.color_opacity"),
        }
    }

    pub(super) fn pans(self) -> bool {
        matches!(self, Self::PanVertically | Self::PanHorizontally)
    }

    /// Whether turning the wheel down goes to the next one of a list.
    pub(super) fn goes_through_list(self) -> bool {
        matches!(self, Self::LeftColor | Self::RightColor | Self::SameTools | Self::OtherTools | Self::Ink)
    }

    /// The part of the left color that it changes.
    pub(super) fn part(self) -> Option<Part> {
        match self {
            Self::Hue => Some(Part::Hue),
            Self::Saturation => Some(Part::Saturation),
            Self::Value => Some(Part::Value),
            Self::LightSaturation => Some(Part::LightSaturation),
            Self::Lightness => Some(Part::Lightness),
            Self::ColorOpacity => Some(Part::Opacity),
            _ => None,
        }
    }
}

pub(super) const COMBINATIONS: usize = 8;

/// The keys of each combination, see [`combination`].
fn keys() -> [&'static str; COMBINATIONS] {
    if is_mac() {
        [
            t!("wheel.plain_wheel"),
            t!("wheel.shift_wheel"),
            t!("wheel.cmd_wheel"),
            t!("wheel.shift_cmd_wheel"),
            t!("wheel.alt_wheel"),
            t!("wheel.shift_alt_wheel"),
            t!("wheel.alt_cmd_wheel"),
            t!("wheel.shift_alt_cmd_wheel"),
        ]
    } else {
        [
            t!("wheel.plain_wheel"),
            t!("wheel.shift_wheel"),
            t!("wheel.ctrl_wheel"),
            t!("wheel.ctrl_shift_wheel"),
            t!("wheel.alt_wheel"),
            t!("wheel.shift_alt_wheel"),
            t!("wheel.ctrl_alt_wheel"),
            t!("wheel.ctrl_shift_alt_wheel"),
        ]
    }
}

pub(super) fn combination(modifiers: Modifiers) -> usize {
    let command = modifiers.command || modifiers.ctrl || modifiers.mac_cmd;
    usize::from(modifiers.shift) + 2 * usize::from(command) + 4 * usize::from(modifiers.alt)
}

/// What the wheel does with each combination of keys.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct WheelSettings([WheelAction; COMBINATIONS]);

impl Default for WheelSettings {
    fn default() -> Self {
        Self([
            WheelAction::Zoom,
            WheelAction::PanHorizontally,
            WheelAction::BrushSize,
            WheelAction::Frame,
            WheelAction::LeftColor,
            WheelAction::RightColor,
            WheelAction::Nothing,
            WheelAction::Nothing,
        ])
    }
}

impl WheelSettings {
    /// For the list of shortcuts.
    pub(super) fn rows(self) -> impl Iterator<Item = (&'static str, &'static str)> {
        let rows = self.0.into_iter().zip(keys());
        rows.filter(|(action, _)| *action != WheelAction::Nothing).map(|(action, keys)| (action.name(), keys))
    }
}

impl App {
    /// Follows a wheel, or two fingers on a trackpad.
    pub(super) fn turn_wheel(&mut self, unit: MouseWheelUnit, delta: Vec2, modifiers: Modifiers, anchor: Pos2) {
        let action = self.wheel.0[combination(modifiers)];
        let pans = action.pans();
        if unit == MouseWheelUnit::Point {
            if modifiers.is_none() || pans {
                self.project.canvas.pan_by(delta);
                return;
            }
            // Turning around counts right away.
            let along = if delta.y.abs() >= delta.x.abs() { delta.y } else { delta.x };
            if along * self.wheel_rest < 0.0 {
                self.wheel_rest = 0.0;
            }
            self.wheel_rest += along;
            let steps = (self.wheel_rest / STEP).trunc();
            self.wheel_rest -= steps * STEP;
            for _ in 0..steps.abs() as usize {
                self.wheel_step(action, steps > 0.0, anchor);
            }
            return;
        }
        // Trackpads on Windows pinch with this, in fractions of a step.
        if cfg!(windows) && modifiers.ctrl && delta.y.fract() != 0.0 {
            self.project.canvas.zoom_by(delta.y.exp2(), self.canvas_rect, anchor);
            return;
        }
        if delta.y == 0.0 && !modifiers.shift {
            // Some wheels can be pushed to the sides.
            self.project.canvas.pan_by(vec2(delta.x * PAN, 0.0));
            return;
        }
        // Shift makes some systems turn it.
        let along = if delta.y == 0.0 { delta.x } else { delta.y };
        match action {
            _ if along == 0.0 => {}
            WheelAction::PanVertically => self.project.canvas.pan_by(vec2(0.0, along * PAN)),
            WheelAction::PanHorizontally => self.project.canvas.pan_by(vec2(along * PAN, 0.0)),
            action => self.wheel_step(action, along > 0.0, anchor),
        }
    }

    fn wheel_step(&mut self, action: WheelAction, up: bool, anchor: Pos2) {
        self.change_value(action, up, anchor, (FADE, TURN));
    }

    /// The same in smaller steps, if there are any.
    pub(super) fn fine_step(&mut self, action: WheelAction, up: bool, anchor: Pos2) {
        self.change_value(action, up, anchor, (FINE_FADE, FINE_TURN));
    }

    /// Changes something by a step, which has a size in percent and in degrees.
    fn change_value(&mut self, action: WheelAction, up: bool, anchor: Pos2, (fade, turn): (i32, f64)) {
        let fade = if up { fade } else { -fade };
        if let Some(part) = action.part() {
            let share = if part == Part::Hue { turn.copysign(fade.into()) / 360.0 } else { f64::from(fade) / 100.0 };
            return self.change_color_part(part, share);
        }
        let command = match action {
            WheelAction::Nothing | WheelAction::PanVertically | WheelAction::PanHorizontally => return,
            WheelAction::Zoom => {
                let anchor = if self.options.wheel_zooms_center { self.canvas_rect.center() } else { anchor };
                return self.project.canvas.zoom_step(up, self.canvas_rect, anchor);
            }
            WheelAction::LeftColor => return self.step_color(!up, false),
            WheelAction::RightColor => return self.step_color(!up, true),
            WheelAction::LayerOpacity | WheelAction::CelOpacity => {
                // Not in the middle of a stroke.
                if self.drag.is_none() {
                    self.step_opacity(fade, action == WheelAction::CelOpacity);
                }
                return;
            }
            WheelAction::SameTools | WheelAction::OtherTools => {
                if self.drag.is_none() {
                    self.step_tool(!up, action == WheelAction::SameTools);
                }
                return;
            }
            WheelAction::Ink => return self.step_ink(!up),
            WheelAction::InkOpacity => return self.change_ink_opacity(fade),
            WheelAction::BrushSize if up => Command::LargerBrush,
            WheelAction::BrushSize => Command::SmallerBrush,
            WheelAction::BrushAngle => Command::TurnBrush { clockwise: !up },
            WheelAction::Frame if up => Command::NextFrame,
            WheelAction::Frame => Command::PreviousFrame,
            WheelAction::Layer if up => Command::LayerAbove,
            WheelAction::Layer => Command::LayerBelow,
            // Parts of the color, see above.
            _ => return,
        };
        if self.can_run(command) {
            let ctx = self.ctx.clone();
            self.run(command, &ctx);
        }
    }

    /// Goes through the palette, or through the tiles when placing those.
    fn step_color(&mut self, forward: bool, secondary: bool) {
        let next = |at: Option<usize>, count: usize| match at {
            _ if count == 0 => None,
            None => Some(0),
            Some(at) => Some((at + if forward { 1 } else { count - 1 }) % count),
        };
        let doc = &self.project.doc;
        if doc.places_tiles() {
            let count = doc.active_tileset().map_or(0, |i| doc.sprite().tilesets()[i].tiles().len());
            // The first one is empty.
            let at = usize::from(self.current_tile().index).checked_sub(1);
            if let Some(next) = next(at, count.saturating_sub(1)) {
                self.use_tile(Tile { index: next as u16 + 1, ..self.current_tile() });
            }
            return;
        }
        let ink = if secondary { self.secondary } else { self.primary };
        let palette = doc.sprite().palette();
        let index = ink.index.filter(|index| *index < palette.len());
        let at = index.or_else(|| palette.iter().position(|color| *color == ink.color));
        if let Some(next) = next(at, palette.len()) {
            self.use_palette_color(next, secondary);
        }
    }

    /// Changes a part of the left color.
    fn change_color_part(&mut self, part: Part, by: f64) {
        if self.project.doc.places_tiles() {
            return;
        }
        let mut color = self.primary.color;
        self.picker.change_part(&mut color, part, by);
        if color != self.primary.color {
            self.use_color(color, false);
        }
    }

    fn step_opacity(&mut self, by: i32, cel: bool) {
        let doc = &self.project.doc;
        let layer = &doc.sprite().layers()[doc.active_layer()];
        let opacity = if cel { layer.cel_opacity(doc.active_frame()) } else { layer.opacity };
        let percent = (i32::from(opacity) * 100 + 127) / 255;
        let next = (percent + by).clamp(0, 100);
        let next = ((next * 255 + 50) / 100) as u8;
        if cel {
            let cels = self.selected_cels();
            if self.project.doc.can_arrange_cels(&cels) {
                self.project.doc.set_cel_opacity(&cels, next);
            }
        } else {
            let layers = self.selected_layers();
            self.project.doc.set_layers_opacity(&layers, next);
        }
    }

    pub(super) fn wheel_rows(&mut self, ui: &mut Ui) {
        for (index, keys) in keys().iter().enumerate() {
            let mut menu = Menu::default();
            for (place, action) in WheelAction::ALL.iter().enumerate() {
                menu.choice(action.name(), *action == self.wheel.0[index], place);
            }
            if let Some(place) = self.choice_row(ui, keys, menu) {
                self.wheel.0[index] = WheelAction::ALL[place];
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::{Tool, inks::Kind};
    use eframe::egui::Context;

    fn turn(app: &mut App, action: WheelAction, steps: i32) {
        app.wheel.0[0] = action;
        for _ in 0..steps.abs() {
            let delta = vec2(0.0, steps.signum() as f32);
            app.turn_wheel(MouseWheelUnit::Line, delta, Modifiers::NONE, Pos2::ZERO);
        }
    }

    #[test]
    fn every_action_can_be_chosen_once() {
        let names: std::collections::BTreeSet<_> = WheelAction::ALL.iter().map(|action| action.name()).collect();
        assert_eq!(names.len(), WheelAction::ALL.len());
        let keys = [Modifiers::NONE, Modifiers::SHIFT, Modifiers::COMMAND, Modifiers::ALT];
        assert_eq!(keys.map(combination), [0, 1, 2, 4]);
        assert_eq!(combination(Modifiers::CTRL), 2);
    }

    #[test]
    fn colors_go_around_the_palette() {
        let mut app = App::new(&Context::default());
        let count = app.project.doc.sprite().palette().len();
        app.use_palette_color(count - 1, false);
        turn(&mut app, WheelAction::LeftColor, -1);
        assert_eq!(app.primary.index, Some(0));
        turn(&mut app, WheelAction::LeftColor, 2);
        assert_eq!(app.primary.index, Some(count - 2));
        // One that is not in there goes to the first.
        app.use_color([1, 2, 3, 255], true);
        turn(&mut app, WheelAction::RightColor, -1);
        assert_eq!(app.secondary.index, Some(0));
        assert_eq!(app.primary.index, Some(count - 2));
    }

    #[test]
    fn tiles_instead_of_colors() {
        let mut app = App::new(&Context::default());
        app.project.doc.add_tilemap(None, 8, 8);
        for x in 0..2 {
            app.project.doc.stamp(x * 8 + x, 0, 1, [255, 0, 0, 255]);
            app.project.doc.commit();
        }
        app.project.doc.set_tile_mode(true);
        let color = app.primary.index;
        app.project.tile.index = 2;
        turn(&mut app, WheelAction::LeftColor, -1);
        // Without the empty one.
        assert_eq!((app.project.tile.index, app.primary.index), (1, color));
        turn(&mut app, WheelAction::LeftColor, 1);
        assert_eq!(app.project.tile.index, 2);
    }

    #[test]
    fn opacity_stays_between_its_ends() {
        let mut app = App::new(&Context::default());
        let opacity = |app: &App| app.project.doc.sprite().layers()[0].opacity;
        turn(&mut app, WheelAction::LayerOpacity, 3);
        assert!(!app.project.doc.is_modified());
        turn(&mut app, WheelAction::LayerOpacity, -10);
        assert_eq!(opacity(&app), 128);
        turn(&mut app, WheelAction::LayerOpacity, -20);
        assert_eq!(opacity(&app), 0);
        turn(&mut app, WheelAction::CelOpacity, -20);
        assert_eq!(app.project.doc.sprite().layers()[0].cel_opacity(0), 0);
        turn(&mut app, WheelAction::LayerOpacity, 20);
        assert_eq!(opacity(&app), 255);
    }

    #[test]
    fn tools_go_around() {
        let mut app = App::new(&Context::default());
        app.tool = Tool::Rectangle;
        turn(&mut app, WheelAction::SameTools, -1);
        assert_eq!(app.tool, Tool::FilledRectangle);
        turn(&mut app, WheelAction::OtherTools, -1);
        assert_eq!(app.tool, Tool::Ellipse);
        // Each button remembers the one it had.
        turn(&mut app, WheelAction::OtherTools, 1);
        assert_eq!(app.tool, Tool::FilledRectangle);
        turn(&mut app, WheelAction::SameTools, -1);
        assert_eq!(app.tool, Tool::IsometricBox);
        turn(&mut app, WheelAction::SameTools, -1);
        assert_eq!(app.tool, Tool::Rectangle);
        app.tool = Tool::Pencil;
        turn(&mut app, WheelAction::OtherTools, 1);
        assert_eq!(app.tool, Tool::Zoom);
        turn(&mut app, WheelAction::OtherTools, 1);
        assert_eq!(app.tool, Tool::Slice);
        turn(&mut app, WheelAction::SameTools, 1);
        assert_eq!(app.tool, Tool::Slice);
    }

    #[test]
    fn inks_end_and_only_change_for_tools_that_use_them() {
        let mut app = App::new(&Context::default());
        turn(&mut app, WheelAction::Ink, 1);
        assert_eq!(app.ink.kind, Kind::Simple);
        turn(&mut app, WheelAction::Ink, -2);
        assert_eq!(app.ink.kind, Kind::Copy);
        turn(&mut app, WheelAction::InkOpacity, -3);
        assert_eq!(app.ink.opacity, 85);
        app.tool = Tool::Marquee;
        turn(&mut app, WheelAction::Ink, 1);
        turn(&mut app, WheelAction::InkOpacity, -3);
        assert_eq!((app.ink.kind, app.ink.opacity), (Kind::Copy, 85));
        app.tool = Tool::Pencil;
        turn(&mut app, WheelAction::Ink, -9);
        turn(&mut app, WheelAction::InkOpacity, -99);
        assert_eq!((app.ink.kind, app.ink.opacity), (Kind::Shade, 1));
    }

    #[test]
    fn parts_of_the_left_color() {
        let mut app = App::new(&Context::default());
        app.use_color([255, 0, 0, 255], false);
        let right = app.secondary.color;
        turn(&mut app, WheelAction::Hue, 6);
        assert_eq!(app.primary.color, [255, 255, 0, 255]);
        // Black, and back.
        turn(&mut app, WheelAction::Value, -30);
        assert_eq!(app.primary.color, [0, 0, 0, 255]);
        turn(&mut app, WheelAction::Value, 30);
        assert_eq!(app.primary.color, [255, 255, 0, 255]);
        turn(&mut app, WheelAction::ColorOpacity, -10);
        assert_eq!(app.primary.color, [255, 255, 0, 128]);
        assert_eq!((app.primary.index, app.secondary.color), (None, right));
        // What is chosen already stays that of the palette.
        app.use_palette_color(1, false);
        turn(&mut app, WheelAction::ColorOpacity, 1);
        assert_eq!(app.primary.index, Some(1));
    }

    #[test]
    fn two_fingers_take_steps_with_keys() {
        let mut app = App::new(&Context::default());
        let size = app.brush_size;
        let move_by = |app: &mut App, y: f32| {
            app.turn_wheel(MouseWheelUnit::Point, vec2(0.0, y), Modifiers::COMMAND, Pos2::ZERO);
            app.brush_size - size
        };
        assert_eq!(move_by(&mut app, 20.0), 0);
        assert_eq!(move_by(&mut app, 10.0), 1);
        assert_eq!(move_by(&mut app, 50.0), 3);
        // Going back starts over.
        assert_eq!(move_by(&mut app, -23.0), 3);
        assert_eq!(move_by(&mut app, -2.0), 2);
        // Without keys they pan, whatever the wheel does.
        app.wheel.0[0] = WheelAction::BrushSize;
        app.turn_wheel(MouseWheelUnit::Point, vec2(0.0, 90.0), Modifiers::NONE, Pos2::ZERO);
        assert_eq!(app.brush_size - size, 2);
    }
}
