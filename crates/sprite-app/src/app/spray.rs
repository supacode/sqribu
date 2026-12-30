//! The spray tool.

use eframe::egui::{self, Color32, Painter, Stroke, Ui, vec2};
use sprite_core::{Pixel, Spray};

use super::{App, GAP, theme, tool_hint};

/// The longest radius, in pixels or tiles.
const MAX_RADIUS: i32 = 64;
/// How many drops land in a second at the highest rate, for a radius of one.
/// Wider ones need more to look as dense.
const DROPS: f32 = 8.0;
/// Longer pauses, in seconds, do not lead to more drops at once.
const MAX_TIME: f32 = 0.1;

pub(super) struct SpraySettings {
    pub(super) radius: i32,
    /// In percent.
    pub(super) rate: u32,
    spray: Spray,
}

impl Default for SpraySettings {
    fn default() -> Self {
        Self {
            radius: 8,
            rate: 32,
            spray: Spray::default(),
        }
    }
}

impl SpraySettings {
    pub(super) fn start(&mut self) {
        self.spray.start();
    }

    /// Where drops land in the longest time that counts at once.
    pub(super) fn drops(&mut self, from: (i32, i32), to: (i32, i32)) -> Vec<(i32, i32)> {
        self.drops_in(from, to, MAX_TIME)
    }

    fn drops_in(&mut self, from: (i32, i32), to: (i32, i32), time: f32) -> Vec<(i32, i32)> {
        let Self { radius, rate, spray } = self;
        let per_second = DROPS * (*radius * *radius) as f32 * *rate as f32 / 100.0;
        spray.drops(from, to, *radius, per_second * time.min(MAX_TIME))
    }
}

impl App {
    /// Sprays while the pointer goes from one position to another, or stays.
    pub(super) fn spray_along(&mut self, from: (i32, i32), to: (i32, i32), pixel: Pixel, time: f32) {
        for (x, y) in self.spray.drops_in(from, to, time) {
            self.project.doc.stamp(x, y, self.brush_size, pixel);
        }
    }

    /// A circle around where drops land.
    pub(super) fn paint_spray(&self, painter: &Painter, cell: (i32, i32)) {
        let center = self.cell_center(cell);
        let edge = self.cell_center((cell.0 + self.spray.radius, cell.1 + self.spray.radius));
        let radius = edge - center;
        for (width, color) in [(3.0, Color32::from_black_alpha(160)), (1.0, Color32::WHITE)] {
            painter.add(egui::Shape::ellipse_stroke(center, radius, Stroke::new(width, color)));
        }
    }

    pub(super) fn spray_options(&mut self, ui: &mut Ui) {
        self.ink_button(ui);
        self.brush_size_field(ui);
        let radius = egui::DragValue::new(&mut self.spray.radius).range(1..=MAX_RADIUS).speed(0.2);
        let rate = egui::DragValue::new(&mut self.spray.rate).range(1..=100).speed(0.5);
        for (name, hint, field) in [
            (t!("spray.radius"), t!("spray.how_far_from_the_pointer_drops_land"), radius),
            (t!("spray.rate"), t!("spray.how_many_drops_there_are_in_percent"), rate),
        ] {
            ui.spacing_mut().item_spacing.x = 5.0;
            let label = ui.colored_label(theme::colors().muted, name).id;
            ui.add_sized(vec2(42.0, 28.0), field).on_hover_text(hint).labelled_by(label);
            ui.add_space(3.0);
        }
        ui.add_space(GAP);
        tool_hint(ui, t!("spray.hold_the_button_for_more"));
    }
}
