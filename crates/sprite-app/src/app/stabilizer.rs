//! Evening out strokes drawn with a shaky hand.

use eframe::egui::{
    self, Color32, Painter, Popup, PopupCloseBehavior, Pos2, Stroke, Ui, vec2,
};
use egui_phosphor::regular as icon;
use sprite_core::Steady;

use super::{App, Drag, theme};
use crate::widgets::{slider, switch_row, toggle_button};

/// How far behind the pen is at full strength, in seconds.
const LONGEST: f64 = 0.5;

pub(super) struct Stabilizer {
    pub(super) on: bool,
    /// In percent.
    pub(super) strength: i32,
    /// In pixels of the sprite, so that the view can move meanwhile.
    steady: Steady,
}

impl Default for Stabilizer {
    fn default() -> Self {
        Self { on: false, strength: 30, steady: Steady::default() }
    }
}

impl App {
    /// Begins a stroke at a screen position.
    pub(super) fn start_steady(&mut self, pos: Pos2) {
        let at = self.project.canvas.position_at(pos, self.canvas_rect);
        self.stabilizer.steady.start(at);
    }

    /// Where on screen the stroke goes, with the pointer at `pos`. Once the
    /// button is `released`, it goes all the way.
    pub(super) fn steady_position(&mut self, ui: &Ui, pos: Pos2, released: bool) -> Pos2 {
        if !self.stabilizer.on {
            return pos;
        }
        if released {
            self.start_steady(pos);
            return pos;
        }
        let hand = self.project.canvas.position_at(pos, self.canvas_rect);
        let Stabilizer { strength, steady, .. } = &mut self.stabilizer;
        // Not the time since the last frame if the pointer has been resting.
        let time = ui.input(|i| i.stable_dt);
        steady.follow(hand, time.into(), f64::from(*strength) / 100.0 * LONGEST);
        if steady.is_behind() {
            ui.ctx().request_repaint();
        }
        self.pen().unwrap_or(pos)
    }

    /// Where on screen the stroke has got to, if that is not at the pointer.
    fn pen(&self) -> Option<Pos2> {
        let Stabilizer { on, steady, .. } = &self.stabilizer;
        let position = |at| self.project.canvas.screen_position(at, self.canvas_rect);
        (*on && steady.is_behind()).then(|| position(steady.pen()))
    }

    /// The same while there is a stroke that it is about.
    pub(super) fn pen_behind(&self) -> Option<Pos2> {
        let steadied = matches!(self.drag, Some(Drag::Draw { .. } | Drag::Contour(_)));
        self.pen().filter(|_| steadied)
    }

    /// Shows what pulls the pen.
    pub(super) fn paint_pull(painter: &Painter, pen: Pos2, pointer: Pos2) {
        for (width, color) in [(3.0, Color32::from_black_alpha(160)), (1.0, Color32::WHITE)] {
            painter.line_segment([pen, pointer], Stroke::new(width, color));
        }
    }

    pub(super) fn stabilizer_button(&mut self, ui: &mut Ui) {
        let Stabilizer { on, strength, .. } = &mut self.stabilizer;
        let button = toggle_button(ui, icon::WAVE_SINE, t!("stabilizer.stabilizer"), t!("stabilizer.evens_out_shaky_lines"), *on, true);
        Popup::from_toggle_button_response(&button)
            .frame(theme::floating(12, 12))
            .close_behavior(PopupCloseBehavior::CloseOnClickOutside)
            .show(|ui| {
                ui.set_width(236.0);
                ui.spacing_mut().item_spacing.y = 6.0;
                let muted = theme::colors().muted;
                switch_row(ui, on, t!("stabilizer.even_out_shaky_lines"));
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    let label = ui.colored_label(muted, t!("stabilizer.strength")).id;
                    ui.spacing_mut().slider_width = 110.0;
                    let changed = slider(ui, egui::Slider::new(strength, 1..=100).show_value(false)).labelled_by(label).changed();
                    let value = egui::DragValue::new(strength).range(1..=100).suffix("%");
                    let changed = ui.add_sized(vec2(48.0, 28.0), value).labelled_by(label).changed() || changed;
                    // Nobody would change it to leave it off.
                    *on |= changed;
                });
                ui.colored_label(muted, t!("stabilizer.the_line_is_pulled_along_behind_the"));
            });
    }
}
