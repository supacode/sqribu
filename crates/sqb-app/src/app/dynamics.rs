//! Freehand strokes that change with how fast the pointer moves, or how hard a pen is
//! pressed.

use eframe::egui::{Popup, PopupCloseBehavior, Rect, Response, Sense, Ui, pos2, vec2};
use egui_phosphor::regular as icon;
use sqb_core::{Brush, DITHER_SIZES, Dab, MAX_BRUSH, Paint, Pixel, Speed};

use super::{App, Tool, theme};
use crate::widgets::{choices, numbers, switch_row, toggle_button};

/// Below that, in parts of the highest speed, it counts as standing still.
const STILL: f32 = 0.005;

/// What something changes with.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum Sensor {
    #[default]
    Nothing,
    Pressure,
    Speed,
}

/// How far the brush is from being slow or light, at 0, to being fast or firm, at 1.
#[derive(Clone, Copy)]
pub(super) struct Levels {
    speed: f32,
    pressure: f32,
}

impl Levels {
    /// With the brush as it is without any of this.
    pub(super) const USUAL: Self = Self { speed: 1.0, pressure: 1.0 };
    /// As a click with a mouse leaves it.
    pub(super) const STILL: Self = Self { speed: 0.0, pressure: 1.0 };

    fn of(self, sensor: Sensor) -> f32 {
        match sensor {
            Sensor::Nothing => 1.0,
            Sensor::Pressure => self.pressure,
            Sensor::Speed => self.speed,
        }
    }
}

/// What changes with the speed or the pressure. The brush is as usual when fast or
/// firm, and has values from here when slow or light.
pub(super) struct Dynamics {
    pub(super) size: Sensor,
    pub(super) slow_size: i32,
    pub(super) angle: Sensor,
    pub(super) slow_angle: i32,
    pub(super) color: Sensor,
    dither: Option<u32>,
    /// The speeds in percent up to which it is slow, and from which it is fast.
    pub(super) speeds: [i32; 2],
    /// The same for how hard a pen is pressed.
    pub(super) pressures: [i32; 2],
    speed: Speed,
}

impl Default for Dynamics {
    fn default() -> Self {
        Self {
            size: Sensor::Nothing,
            slow_size: 1,
            angle: Sensor::Nothing,
            slow_angle: 0,
            color: Sensor::Nothing,
            dither: None,
            speeds: [10, 90],
            pressures: [10, 90],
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

    fn uses(&self, sensor: Sensor) -> bool {
        [self.size, self.angle, self.color].contains(&sensor)
    }
}

/// Where a level is between two others in percent, from 0 to 1.
fn between(level: f32, [from, to]: [i32; 2]) -> f32 {
    let (from, to) = (from as f32 / 100.0, to as f32 / 100.0);
    if level <= from {
        0.0
    } else if level >= to {
        1.0
    } else {
        (level - from) / (to - from)
    }
}

impl App {
    /// How fast and firm it is right now. Without a pen, it is as firm as can be.
    pub(super) fn levels(&self) -> Levels {
        let Dynamics { speed, speeds, pressures, .. } = &self.dynamics;
        Levels {
            speed: between(speed.level(), *speeds),
            pressure: self.pen.pressure().map_or(1.0, |pressure| between(pressure, *pressures)),
        }
    }

    /// Whether the tool and the brush can change on the way.
    fn has_dynamics(&self) -> bool {
        self.tool.is_freehand() && !self.project.doc.places_tiles() && self.custom_brush().is_none()
    }

    /// The brush at a place.
    pub(super) fn dab(&self, at: (i32, i32), levels: Levels) -> Dab {
        let (size, angle) = (self.brush_size as f32, self.brush_look().1 as f32);
        let mut dab = Dab { at, size, angle, mix: 1.0 };
        if self.has_dynamics() {
            let settings = &self.dynamics;
            let between = |sensor, slow: i32, fast: f32| match sensor {
                Sensor::Nothing => fast,
                _ => slow as f32 + (fast - slow as f32) * levels.of(sensor),
            };
            dab.size = between(settings.size, settings.slow_size, size);
            dab.angle = between(settings.angle, settings.slow_angle, angle);
            dab.mix = levels.of(settings.color);
        }
        dab
    }

    /// What a stroke with one of the buttons is drawn with.
    pub(super) fn paint(&self, pixel: Pixel, secondary: bool) -> Paint {
        if self.tool != Tool::Pencil || self.dynamics.color == Sensor::Nothing || !self.has_dynamics() {
            return pixel.into();
        }
        Paint { pixels: [self.pixel(!secondary), pixel], dither: self.dynamics.dither }
    }

    pub(super) fn dynamics_button(&mut self, ui: &mut Ui) {
        let settings = &self.dynamics;
        let color = settings.color != Sensor::Nothing && self.tool == Tool::Pencil;
        let angle = settings.angle != Sensor::Nothing && self.brush != Brush::Round;
        let can = self.has_dynamics();
        let on = can && (settings.size != Sensor::Nothing || angle || color);
        let button = toggle_button(ui, icon::GAUGE, t!("dynamics.title"), t!("dynamics.changes_brush"), on, can);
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
        ui.colored_label(muted, t!("dynamics.hint"));
        // Whoever has a pen most likely means that.
        let usual = if self.pen.is_known() { Sensor::Pressure } else { Sensor::Speed };
        let settings = &mut self.dynamics;
        sensor_rows(ui, &mut settings.size, usual, t!("dynamics.size"));
        if let Some((slow, fast)) = ends(settings.size) {
            let sizes = 1..=MAX_BRUSH;
            numbers(ui, &mut [(slow, &mut settings.slow_size, sizes.clone()), (fast, &mut self.brush_size, sizes)]);
        }
        let usual_angle = match self.brush {
            Brush::Square => Some(&mut self.square_angle),
            Brush::Line => Some(&mut self.line_angle),
            // Looks the same at any angle.
            Brush::Round => None,
        };
        if let Some(usual_angle) = usual_angle {
            sensor_rows(ui, &mut settings.angle, usual, t!("dynamics.angle"));
            if let Some((slow, fast)) = ends(settings.angle) {
                numbers(ui, &mut [(slow, &mut settings.slow_angle, -90..=90), (fast, usual_angle, -90..=90)]);
            }
        }
        if self.tool == Tool::Pencil {
            sensor_rows(ui, &mut settings.color, usual, t!("dynamics.color")).on_hover_text(t!("dynamics.color.hint"));
            if settings.color != Sensor::Nothing {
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

        let pressure = settings.uses(Sensor::Pressure);
        if settings.uses(Sensor::Speed) || !pressure {
            ui.add_space(4.0);
            ui.colored_label(muted, t!("dynamics.speed_range.hint"));
            range(ui, &mut settings.speeds, (t!("dynamics.slow"), t!("dynamics.fast")));
            // For trying it out.
            let (pointer, time) = ui.input(|i| (i.pointer.hover_pos(), i.unstable_dt));
            if let Some(pos) = pointer {
                settings.follow(pos, time);
            }
            let level = settings.speed.level();
            if level > STILL {
                ui.ctx().request_repaint();
            }
            meter(ui, settings.speeds, level);
            ui.colored_label(muted, t!("dynamics.speed_range.try"));
        }
        if pressure {
            ui.add_space(4.0);
            ui.colored_label(muted, t!("dynamics.pressure_range.hint"));
            range(ui, &mut settings.pressures, (t!("dynamics.light"), t!("dynamics.firm")));
            let pressed = ui.input(|i| i.pointer.any_down());
            meter(ui, settings.pressures, self.pen.pressure().filter(|_| pressed).unwrap_or(0.0));
            let known = self.pen.is_known();
            ui.colored_label(muted, if known { t!("dynamics.pressure_range.try") } else { t!("dynamics.pressure_range.no_pen") });
        }
    }
}

/// What to call the values at both ends, if there are any.
fn ends(sensor: Sensor) -> Option<(&'static str, &'static str)> {
    match sensor {
        Sensor::Nothing => None,
        Sensor::Pressure => Some((t!("dynamics.light"), t!("dynamics.firm"))),
        Sensor::Speed => Some((t!("dynamics.slow"), t!("dynamics.fast"))),
    }
}

/// Whether something changes, and with what.
fn sensor_rows(ui: &mut Ui, sensor: &mut Sensor, usual: Sensor, label: &str) -> Response {
    let mut on = *sensor != Sensor::Nothing;
    let row = switch_row(ui, &mut on, label);
    if row.changed() {
        *sensor = if on { usual } else { Sensor::Nothing };
    }
    if on {
        let all = [Sensor::Speed, Sensor::Pressure];
        let selected = all.iter().position(|one| one == sensor);
        let labels = [t!("dynamics.speed"), t!("dynamics.pressure")];
        if let Some(choice) = ui.push_id(label, |ui| choices(ui, &labels, selected, 6.0)).inner {
            *sensor = all[choice];
        }
    }
    row
}

fn range(ui: &mut Ui, [from, to]: &mut [i32; 2], (low, high): (&str, &str)) {
    let (up_to, at_least) = (0..=*to - 1, *from + 1..=100);
    numbers(ui, &mut [(low, from, up_to), (high, to, at_least)]);
}

/// Shows a level, and the part in which the brush changes.
fn meter(ui: &mut Ui, [from, to]: [i32; 2], level: f32) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 8.0), Sense::hover());
    let (colors, painter) = (theme::colors(), ui.painter());
    let part = |from: f32, to: f32| {
        let x = |at: f32| rect.left() + rect.width() * at;
        Rect::from_min_max(pos2(x(from), rect.top()), pos2(x(to), rect.bottom()))
    };
    painter.rect_filled(rect, 4.0, colors.raised);
    painter.rect_filled(part(from as f32 / 100.0, to as f32 / 100.0), 0.0, colors.hover);
    if level > STILL {
        painter.rect_filled(part(0.0, level), 4.0, colors.accent);
    }
}
