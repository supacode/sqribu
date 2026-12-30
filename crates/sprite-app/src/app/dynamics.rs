//! Freehand strokes that change with how fast the pointer moves.

use eframe::egui::{Popup, PopupCloseBehavior, Rect, Sense, Ui, pos2, vec2};
use egui_phosphor::regular as icon;
use sprite_core::{Brush, DITHER_SIZES, Dab, MAX_BRUSH, Paint, Pixel, Speed};

use super::{App, Tool, theme};
use crate::widgets::{choices, numbers, switch_row, toggle_button};

/// Below that, in parts of the highest speed, it counts as standing still.
const STILL: f32 = 0.005;

/// What changes with the speed. The brush is as usual when fast, and has values
/// from here when slow.
pub(super) struct Dynamics {
    pub(super) size: bool,
    pub(super) slow_size: i32,
    pub(super) angle: bool,
    pub(super) slow_angle: i32,
    pub(super) color: bool,
    dither: Option<u32>,
    /// The speeds in percent up to which it is slow, and from which it is fast.
    pub(super) slow: i32,
    pub(super) fast: i32,
    speed: Speed,
}

impl Default for Dynamics {
    fn default() -> Self {
        Self {
            size: false,
            slow_size: 1,
            angle: false,
            slow_angle: 0,
            color: false,
            dither: None,
            slow: 10,
            fast: 90,
            speed: Speed::default(),
        }
    }
}

impl Dynamics {
    pub(super) fn start(&mut self) {
        self.speed.start();
    }

    /// Notices where the pointer is on screen, some seconds after the last time.
    pub(super) fn follow(&mut self, pos: eframe::egui::Pos2, time: f32) {
        self.speed.follow((pos.x, pos.y), time);
    }

    /// From 0 when slow to 1 when fast.
    pub(super) fn level(&self) -> f32 {
        self.speed.between(self.slow as f32 / 100.0, self.fast as f32 / 100.0)
    }
}

impl App {
    /// Whether the tool and the brush can change with the speed.
    fn has_dynamics(&self) -> bool {
        self.tool.is_freehand() && !self.project.doc.places_tiles() && self.custom_brush().is_none()
    }

    /// The brush at some speed, from 0 to 1.
    pub(super) fn dab(&self, at: (i32, i32), level: f32) -> Dab {
        let (size, angle) = (self.brush_size as f32, self.brush_look().1 as f32);
        let mut dab = Dab { at, size, angle, mix: 1.0 };
        if self.has_dynamics() {
            let settings = &self.dynamics;
            let between = |slow: i32, fast: f32| slow as f32 + (fast - slow as f32) * level;
            if settings.size {
                dab.size = between(settings.slow_size, size);
            }
            if settings.angle {
                dab.angle = between(settings.slow_angle, angle);
            }
            if settings.color {
                dab.mix = level;
            }
        }
        dab
    }

    /// What a stroke with one of the buttons is drawn with.
    pub(super) fn paint(&self, pixel: Pixel, secondary: bool) -> Paint {
        if self.tool != Tool::Pencil || !self.dynamics.color || !self.has_dynamics() {
            return pixel.into();
        }
        Paint { pixels: [self.pixel(!secondary), pixel], dither: self.dynamics.dither }
    }

    pub(super) fn dynamics_button(&mut self, ui: &mut Ui) {
        let settings = &self.dynamics;
        let color = settings.color && self.tool == Tool::Pencil;
        let angle = settings.angle && self.brush != Brush::Round;
        let can = self.has_dynamics();
        let on = can && (settings.size || angle || color);
        let button = toggle_button(ui, icon::GAUGE, t!("dynamics.speed"), t!("dynamics.changes_the_brush"), on, can);
        Popup::from_toggle_button_response(&button)
            .frame(theme::floating(12, 12))
            .close_behavior(PopupCloseBehavior::CloseOnClickOutside)
            .show(|ui| {
                ui.set_width(236.0);
                ui.spacing_mut().item_spacing.y = 6.0;
                self.dynamics_settings(ui);
            });
    }

    fn dynamics_settings(&mut self, ui: &mut Ui) {
        let muted = theme::colors().muted;
        ui.colored_label(muted, t!("dynamics.the_speed_of_the_pointer_changes"));
        let settings = &mut self.dynamics;
        switch_row(ui, &mut settings.size, t!("dynamics.size"));
        if settings.size {
            let sizes = 1..=MAX_BRUSH;
            numbers(ui, &mut [
                (t!("dynamics.slow"), &mut settings.slow_size, sizes.clone()),
                (t!("dynamics.fast"), &mut self.brush_size, sizes),
            ]);
        }
        let usual = match self.brush {
            Brush::Square => Some(&mut self.square_angle),
            Brush::Line => Some(&mut self.line_angle),
            // Looks the same at any angle.
            Brush::Round => None,
        };
        if let Some(usual) = usual {
            switch_row(ui, &mut settings.angle, t!("dynamics.angle"));
            if settings.angle {
                numbers(ui, &mut [
                    (t!("dynamics.slow"), &mut settings.slow_angle, -90..=90),
                    (t!("dynamics.fast"), usual, -90..=90),
                ]);
            }
        }
        if self.tool == Tool::Pencil {
            switch_row(ui, &mut settings.color, t!("dynamics.color"))
                .on_hover_text(t!("dynamics.from_the_color_of_the_other_button"));
            if settings.color {
                let kinds: Vec<_> = std::iter::once(None).chain(DITHER_SIZES.map(Some)).collect();
                let selected = kinds.iter().position(|kind| *kind == settings.dither);
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    ui.colored_label(muted, t!("dynamics.dither"));
                    if let Some(choice) = choices(ui, &[t!("dynamics.off"), "2×2", "4×4", "8×8"], selected, 4.0) {
                        settings.dither = kinds[choice];
                    }
                });
            }
        }

        ui.add_space(4.0);
        ui.colored_label(muted, t!("dynamics.what_is_slow_and_fast_in_percent"));
        let (up_to, from) = (0..=settings.fast - 1, settings.slow + 1..=100);
        numbers(ui, &mut [(t!("dynamics.slow"), &mut settings.slow, up_to), (t!("dynamics.fast"), &mut settings.fast, from)]);
        // For trying it out.
        let (pointer, time) = ui.input(|i| (i.pointer.hover_pos(), i.unstable_dt));
        if let Some(pos) = pointer {
            settings.follow(pos, time);
        }
        if settings.speed.level() > STILL {
            ui.ctx().request_repaint();
        }
        settings.meter(ui);
        ui.colored_label(muted, t!("dynamics.move_the_pointer_to_see_how_fast"));
    }
}

impl Dynamics {
    /// Shows the speed, and the part in which the brush changes.
    fn meter(&self, ui: &mut Ui) {
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 8.0), Sense::hover());
        let (colors, painter) = (theme::colors(), ui.painter());
        let part = |from: f32, to: f32| {
            let x = |at: f32| rect.left() + rect.width() * at;
            Rect::from_min_max(pos2(x(from), rect.top()), pos2(x(to), rect.bottom()))
        };
        painter.rect_filled(rect, 4.0, colors.raised);
        let (slow, fast) = (self.slow as f32 / 100.0, self.fast as f32 / 100.0);
        painter.rect_filled(part(slow, fast), 0.0, colors.hover);
        let level = self.speed.level();
        if level > STILL {
            painter.rect_filled(part(0.0, level), 4.0, theme::colors().accent);
        }
    }
}
