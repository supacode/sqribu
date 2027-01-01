//! Drawing lines, rectangles and ellipses by dragging, and what keys change on
//! the way.

use eframe::egui::{self, Event, Key, Modifiers, Ui, vec2};
use sqb_core::{Figure, Grid, Pixel, Placement, Shape};

use super::{App, Drag, Tool, theme};
use crate::platform::is_mac;

pub(super) const RADIUS_WIDTH: f32 = 46.0;
/// The roundest that corners can be set to.
const MAX_RADIUS: i32 = 256;

/// A shape being drawn. It is drawn anew whenever it changes.
pub(super) struct ShapeDrag {
    figure: Figure,
    filled: bool,
    pixel: Pixel,
    /// The layer and frame it is on.
    cel: (usize, usize),
    /// Where it was begun. It moves along with the shape.
    start: (i32, i32),
    /// From the pointer to the corner that it pulls. They come apart when it is
    /// used for something other than the size.
    grip: (f64, f64),
    /// Where the pointer was last.
    last: (i32, i32),
    handling: Handling,
    /// From then on, the size changes around the middle.
    turned: bool,
    /// What it was drawn as, and with which size and angle of the brush.
    drawn: Option<(Figure, (i32, i32))>,
}

/// What the pointer is changing.
#[derive(Clone, Copy)]
enum Handling {
    Size,
    Position,
    /// Where the pointer was at first, and the angle then.
    Angle { from: (i32, i32), angle: f64 },
    /// The same for the corners.
    Radius { from: (i32, i32), radius: i32 },
}

/// The keys that are held while dragging.
#[derive(Clone, Copy)]
pub(super) struct Held {
    pub(super) modifiers: Modifiers,
    pub(super) space: bool,
    corners: bool,
    /// What to keep to, if anything.
    pub(super) grid: Option<Grid>,
}

impl Held {
    pub(super) fn now(ui: &Ui, grid: Option<Grid>) -> Self {
        ui.input(|i| Self {
            modifiers: i.modifiers,
            space: i.key_down(Key::Space),
            corners: i.key_down(Key::C),
            grid,
        })
    }
}

impl ShapeDrag {
    /// Whether its corners can be round.
    pub(super) fn has_corners(&self) -> bool {
        self.figure.shape == Shape::Rectangle
    }

    /// Goes on to another place with the pointer.
    fn follow(&mut self, cell: (i32, i32), held: Held) {
        let wanted = if held.space {
            Handling::Position
        } else if held.corners && self.has_corners() {
            let radius = self.figure.radius.min(self.figure.max_radius());
            Handling::Radius { from: self.last, radius }
        } else if held.modifiers.alt && self.figure.shape != Shape::Line {
            Handling::Angle { from: self.last, angle: self.figure.angle }
        } else {
            Handling::Size
        };
        if std::mem::discriminant(&wanted) != std::mem::discriminant(&self.handling) {
            let (Handling::Angle { from, .. } | Handling::Radius { from, .. }) = self.handling else {
                self.handling = wanted;
                return self.change(cell, held);
            };
            if from != self.last {
                let corner = self.figure.corner();
                self.grip = (corner.0 - f64::from(self.last.0), corner.1 - f64::from(self.last.1));
            }
            self.handling = wanted;
        }
        self.change(cell, held);
    }

    fn change(&mut self, cell: (i32, i32), held: Held) {
        let moved = |from: (i32, i32)| (cell.0 - from.0, cell.1 - from.1);
        match self.handling {
            Handling::Size => self.resize(cell, held),
            Handling::Position => {
                let by = moved(self.last);
                for point in [&mut self.start, &mut self.figure.from, &mut self.figure.to] {
                    *point = (point.0 + by.0, point.1 + by.1);
                }
            }
            Handling::Angle { from, angle } => {
                if from != cell {
                    self.turn(from, angle, cell, held.modifiers.shift);
                }
            }
            Handling::Radius { from, radius } => {
                let by = moved(from);
                let by = self.figure.turned_back((by.0.into(), by.1.into()));
                // Away from the corner makes it rounder.
                let inwards = |by: f64, from: i32, to: i32| if to < from { by } else { -by };
                let across = inwards(by.0, self.figure.from.0, self.figure.to.0);
                let down = inwards(by.1, self.figure.from.1, self.figure.to.1);
                let by = if across.abs() < down.abs() { down } else { across };
                self.figure.radius = (radius + by.round() as i32).clamp(0, self.figure.max_radius());
            }
        }
        self.last = cell;
    }

    fn resize(&mut self, cell: (i32, i32), Held { modifiers, grid, .. }: Held) {
        let corner = (f64::from(cell.0) + self.grip.0, f64::from(cell.1) + self.grip.1);
        let figure = &mut self.figure;
        if self.turned {
            return figure.pull_corner(corner, modifiers.shift);
        }
        let to = (corner.0.round() as i32, corner.1.round() as i32);
        figure.to = if modifiers.shift { figure.shape.constrain(self.start, to) } else { to };
        figure.from = if modifiers.command {
            figure.shape.opposite(self.start, figure.to, modifiers.shift)
        } else {
            self.start
        };
        // The ends of lines are on the grid already.
        if let Some(grid) = grid.filter(|_| figure.shape != Shape::Line) {
            (figure.from, figure.to) = grid.snap_box(figure.from, figure.to);
        }
    }

    /// Turns it as far as the pointer has gone around its middle.
    fn turn(&mut self, from: (i32, i32), angle: f64, cell: (i32, i32), even: bool) {
        let middle = self.figure.middle();
        let around = |at: (i32, i32)| {
            let (x, y) = (f64::from(at.0) - middle.0, f64::from(at.1) - middle.1);
            // There is no direction in the middle.
            (x != 0.0 || y != 0.0).then(|| y.atan2(x).to_degrees())
        };
        let Some(now) = around(cell) else {
            return;
        };
        let angle = angle + around(from).unwrap_or(now) - now;
        let angle = if even {
            let even = Placement::even_angle(angle.to_radians()).to_degrees();
            (even * 1000.0).round() / 1000.0
        } else {
            angle.round()
        };
        // From -180 to 180, to be read easily.
        self.figure.angle = 180.0 - (180.0 - angle).rem_euclid(360.0);
        self.turned = true;
    }

    /// From where to where a line goes.
    pub(super) fn ends(&self) -> ((i32, i32), (i32, i32)) {
        (self.figure.from, self.figure.to)
    }

    /// What there is to know about it, for the line at the bottom.
    pub(super) fn facts(&self) -> String {
        let bounds = self.figure.bounds();
        let mut facts = t!("shapes.size", width = bounds.width, height = bounds.height);
        if self.figure.angle != 0.0 {
            facts += &format!("  {:.0}°", self.figure.angle);
        }
        let radius = self.figure.radius.min(self.figure.max_radius());
        if self.has_corners() && radius > 0 {
            facts += &t!("shapes.size.corner_radius", radius = radius);
        }
        facts
    }
}

impl App {
    pub(super) fn start_shape(&mut self, shape: Shape, cell: (i32, i32), pixel: Pixel) -> ShapeDrag {
        let doc = &mut self.project.doc;
        doc.commit();
        let radius = if shape == Shape::Rectangle { self.corner_radius } else { 0 };
        ShapeDrag {
            figure: Figure { radius, ..Figure::new(shape, cell, cell) },
            filled: self.tool.is_filled(),
            pixel,
            cel: (doc.active_layer(), doc.active_frame()),
            start: cell,
            grip: (0.0, 0.0),
            last: cell,
            handling: Handling::Size,
            turned: false,
            drawn: None,
        }
    }

    pub(super) fn drag_shape(&mut self, drag: &mut ShapeDrag, cell: (i32, i32), held: Held) {
        // A key may have gone to another frame meanwhile.
        if drag.cel != (self.project.doc.active_layer(), self.project.doc.active_frame()) {
            return;
        }
        drag.follow(cell, held);
        if matches!(drag.handling, Handling::Radius { .. }) {
            self.corner_radius = drag.figure.radius;
        }
        let new = Some((drag.figure, self.brush_look()));
        if drag.drawn != new {
            drag.drawn = new;
            let doc = &mut self.project.doc;
            doc.cancel_stroke();
            doc.draw_figure(&drag.figure, self.brush_size, drag.filled, drag.pixel);
        }
    }

    /// Keeps a key that is for the corners of the shape from doing what it does
    /// otherwise.
    pub(super) fn shape_keys(&self, ctx: &egui::Context) {
        if matches!(&self.drag, Some(Drag::Shape(drag)) if drag.has_corners()) {
            ctx.input_mut(|i| {
                i.events.retain(|event| !matches!(event, Event::Key { key: Key::C, pressed: true, .. }));
            });
        }
    }

    /// How round the corners of rectangles are.
    pub(super) fn radius_field(&mut self, ui: &mut Ui) {
        if !matches!(self.tool, Tool::Rectangle | Tool::FilledRectangle) {
            return;
        }
        ui.spacing_mut().item_spacing.x = 8.0;
        let label = ui.colored_label(theme::colors().muted, t!("shapes.corner_radius")).id;
        let value = egui::DragValue::new(&mut self.corner_radius).range(0..=MAX_RADIUS).speed(0.1);
        ui.add_sized(vec2(RADIUS_WIDTH, 28.0), value)
            .labelled_by(label)
            .on_hover_text(t!("shapes.corner_radius.hint"));
    }
}

/// What the keys do, in few words.
pub(super) fn shape_hint(tool: Tool) -> String {
    let command = if is_mac() { t!("shapes.cmd") } else { t!("shapes.ctrl") };
    match tool {
        Tool::Line => t!("shapes.line.hint", command = command),
        Tool::Rectangle | Tool::FilledRectangle => t!("shapes.rectangle.hint", command = command),
        _ => t!("shapes.ellipse.hint", command = command),
    }
}
