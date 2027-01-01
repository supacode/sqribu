//! Where what is selected is, how large and how far turned, to be typed in.

use eframe::egui::{self, DragValue, RichText, Ui, accesskit::Role, vec2};
use egui_phosphor::regular as icon;
use sqb_core::{MAX_SIZE, MAX_SKEW, Placement, Scaling};

use super::{App, Tool, handles::{Reshaping, is_turned}, theme};
use crate::widgets::{toggle_button, with_math};

/// What there is a number for.
#[derive(Clone, Copy, PartialEq)]
enum Number {
    X,
    Y,
    Width,
    Height,
    Angle,
    Skew,
}

const ALL: [Number; 6] = [Number::X, Number::Y, Number::Width, Number::Height, Number::Angle, Number::Skew];
/// Those that stay in the bar when there is little room.
const FIRST: [Number; 3] = [Number::Width, Number::Height, Number::Angle];
/// The room that all of them take, with the buttons after them.
const ROOM: f32 = 590.0;

impl Number {
    fn name(self) -> &'static str {
        match self {
            Self::X => t!("selection_numbers.x"),
            Self::Y => t!("selection_numbers.y"),
            Self::Width => t!("selection_numbers.width"),
            Self::Height => t!("selection_numbers.height"),
            Self::Angle => t!("selection_numbers.angle"),
            Self::Skew => t!("selection_numbers.skew"),
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::X => "X",
            Self::Y => "Y",
            Self::Width => "W",
            Self::Height => "H",
            Self::Angle => icon::ANGLE,
            Self::Skew => icon::PARALLELOGRAM,
        }
    }

    fn is_position(self) -> bool {
        matches!(self, Self::X | Self::Y)
    }

    fn is_angle(self) -> bool {
        matches!(self, Self::Angle | Self::Skew)
    }
}

fn degrees(angle: f64) -> f64 {
    (angle.to_degrees() * 10.0).round() / 10.0
}

impl App {
    /// The box to scale and turn, if the settings allow that by now.
    fn box_to_change(&self) -> Option<Placement> {
        self.project.doc.placement().filter(|_| !self.moves_only_edges())
    }

    /// Whether there is anything to type numbers for.
    pub(super) fn has_selection_numbers(&self) -> bool {
        let doc = &self.project.doc;
        let changes = doc.can_draw() || self.moves_only_edges();
        doc.selection().is_some() && changes && self.project.corners.is_none()
    }

    /// As many as there is room for in the bar.
    pub(super) fn selection_numbers_in_bar(&mut self, ui: &mut Ui) {
        let all = ui.available_width() >= ROOM || self.box_to_change().is_none();
        self.numbers_left_out = !all;
        self.selection_numbers(ui, if all { &ALL } else { &FIRST });
        if self.box_to_change().is_some() {
            self.turning_buttons(ui);
        }
    }

    /// Those that are not in the bar.
    pub(super) fn selection_numbers_in_popup(&mut self, ui: &mut Ui) {
        let wand = self.tool == Tool::Wand;
        if !self.has_selection_numbers() || !(wand || self.numbers_left_out) {
            return;
        }
        for pair in ALL.chunks(2) {
            let fits = |number: &&Number| {
                (wand || !FIRST.contains(number)) && (number.is_position() || self.box_to_change().is_some())
            };
            let shown: Vec<Number> = pair.iter().filter(fits).copied().collect();
            if !shown.is_empty() {
                ui.horizontal(|ui| self.selection_numbers(ui, &shown));
            }
        }
        if wand && self.box_to_change().is_some() {
            ui.horizontal(|ui| self.turning_buttons(ui));
        }
        ui.add_space(4.0);
    }

    fn selection_numbers(&mut self, ui: &mut Ui, shown: &[Number]) {
        ui.spacing_mut().item_spacing.x = 5.0;
        let mut finished = false;
        for number in shown {
            // One after the other, as each may change what the next one shows.
            let Some(value) = self.selection_number(*number) else {
                continue;
            };
            let range = self.range_of(*number);
            let text = RichText::new(number.label()).color(theme::colors().muted);
            ui.label(if number.is_angle() { text.font(theme::icons(16.0)) } else { text });
            let mut new = value;
            let field = DragValue::new(&mut new).range(range);
            let (width, field) = match number.is_angle() {
                true => (52.0, field.max_decimals(1).suffix("°").speed(1.0)),
                false => (40.0, field.max_decimals(0)),
            };
            let response = ui.add_sized(vec2(width, 28.0), with_math(field)).on_hover_text(number.name());
            response.widget_info(|| egui::WidgetInfo::labeled(Role::SpinButton, true, number.name()));
            ui.add_space(3.0);
            if new != value {
                self.set_selection_number(*number, new);
            }
            finished |= response.drag_stopped() || response.lost_focus();
        }
        if finished {
            self.project.doc.commit();
        }
    }

    fn selection_number(&self, number: Number) -> Option<f64> {
        if number.is_position() {
            let (x, y) = self.project.doc.selected_corner()?;
            return Some(f64::from(if number == Number::X { x } else { y }));
        }
        let placement = self.box_to_change()?;
        Some(match number {
            Number::Width => placement.width.abs().round().max(1.0),
            Number::Height => placement.height.abs().round().max(1.0),
            Number::Angle => degrees(placement.angle),
            _ => degrees(placement.skew),
        })
    }

    fn range_of(&self, number: Number) -> std::ops::RangeInclusive<f64> {
        let most = f64::from(MAX_SIZE);
        match number {
            Number::X | Number::Y => -most..=most,
            Number::Width | Number::Height => 1.0..=most,
            Number::Angle => -180.0..=180.0,
            Number::Skew => -MAX_SKEW.to_degrees()..=MAX_SKEW.to_degrees(),
        }
    }

    fn set_selection_number(&mut self, number: Number, new: f64) {
        self.project.playback = None;
        if number.is_position() {
            let only_edges = self.moves_only_edges();
            let doc = &mut self.project.doc;
            let Some((x, y)) = doc.selected_corner() else {
                return;
            };
            let corner = if number == Number::X { (new as i32, y) } else { (x, new as i32) };
            return match only_edges {
                true => doc.move_edges(corner),
                false => doc.move_selected(corner),
            };
        }
        let Some(placement) = self.box_to_change() else {
            return;
        };
        let (pivot, _) = self.pivot(&placement);
        // The corner at the top left stays, or whatever it was turned into.
        let fixed = (-0.5, -0.5);
        let to = match number {
            Number::Width => placement.resized((new * placement.width.signum(), placement.height), fixed),
            Number::Height => placement.resized((placement.width, new * placement.height.signum()), fixed),
            Number::Angle => placement.turned(pivot, new.to_radians() - placement.angle),
            _ => placement.leaning(new.to_radians(), placement.within(pivot)),
        };
        self.project.doc.set_placement(to, self.turning.how);
    }

    /// Whether to show the pivot, and how to scale and turn.
    fn turning_buttons(&mut self, ui: &mut Ui) {
        let Some(placement) = self.box_to_change() else {
            return;
        };
        let hint = t!("selection_numbers.pivot.show");
        let turned = is_turned(&placement);
        let shown = turned || self.turning.show_pivot;
        if toggle_button(ui, icon::CROSSHAIR_SIMPLE, t!("selection_numbers.pivot"), hint, shown, !turned).clicked() {
            self.turning.show_pivot ^= true;
        }
        for (reshaping, icon, name, hint) in [
            (Reshaping::Distort, icon::PERSPECTIVE, t!("selection_numbers.distort"), t!("selection_numbers.distort.hint")),
            (Reshaping::Warp, icon::WAVES, t!("selection_numbers.warp"), t!("selection_numbers.warp.hint")),
        ] {
            if toggle_button(ui, icon, name, hint, self.turning.reshaping == reshaping, true).clicked() {
                self.toggle_reshaping(reshaping);
            }
        }
        let smooth = self.turning.how == Scaling::RotSprite;
        let hint = t!("selection_numbers.rotsprite.hint");
        if toggle_button(ui, icon::BEZIER_CURVE, t!("selection_numbers.rotsprite"), hint, smooth, true).clicked() {
            self.turning.how = if smooth { Scaling::Nearest } else { Scaling::RotSprite };
            if self.project.doc.is_floating() {
                self.project.doc.set_placement(placement, self.turning.how);
            }
        }
    }
}
