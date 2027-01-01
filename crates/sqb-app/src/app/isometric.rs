//! Drawing boxes by dragging, as seen from above one of their edges.

use eframe::egui::{DragValue, Role, Ui, WidgetInfo, vec2};
use egui_phosphor::regular as icon;
use sqb_core::{Document, Grid, IsometricBox, Pixel, Sides, USUAL_SLOPE};

use super::{App, GAP, shapes::{Held, RADIUS_WIDTH}, theme};
use crate::{platform::is_mac, widgets::toggle_button};

/// The highest that boxes can be set to.
const MAX_HEIGHT: i32 = 1024;

/// How boxes are drawn.
#[derive(Clone, Copy, PartialEq)]
pub(super) struct BoxSettings {
    pub(super) filled: bool,
    /// In pixels.
    pub(super) height: i32,
}

impl Default for BoxSettings {
    fn default() -> Self {
        Self { filled: false, height: 16 }
    }
}

/// A box being drawn. It is drawn anew whenever it changes.
pub(super) struct BoxDrag {
    /// The corners across from each other on the ground, wherever the pointer was.
    start: (i32, i32),
    to: (i32, i32),
    height: i32,
    slope: (i32, i32),
    pixel: Pixel,
    /// The layer and frame it is on.
    cel: (usize, usize),
    /// Where the pointer was last.
    last: (i32, i32),
    handling: Handling,
    /// What it was drawn as, and with which size and angle of the brush.
    drawn: Option<(IsometricBox, (i32, i32))>,
}

/// What the pointer is changing.
#[derive(Clone, Copy)]
enum Handling {
    Size,
    Position,
    /// Where the pointer was at first, and the height then.
    Height { from: i32, height: i32 },
}

impl BoxDrag {
    fn follow(&mut self, at: (i32, i32), held: &Held) {
        let wanted = if held.space {
            Handling::Position
        } else if held.modifiers.alt {
            Handling::Height { from: self.last.1, height: self.height }
        } else {
            Handling::Size
        };
        if std::mem::discriminant(&wanted) != std::mem::discriminant(&self.handling) {
            self.handling = wanted;
        }
        let by = (at.0 - self.last.0, at.1 - self.last.1);
        let moved = |point: (i32, i32)| (point.0 + by.0, point.1 + by.1);
        match self.handling {
            Handling::Size => self.to = moved(self.to),
            Handling::Position => (self.start, self.to) = (moved(self.start), moved(self.to)),
            Handling::Height { from, height } => {
                let height = height + from - at.1;
                // Half of a cell is as high as its corners are apart.
                let step = held.grid.filter(|grid| grid.isometric).map_or(1, |grid| (grid.height / 2).max(1));
                let height = (2 * height + step).div_euclid(2 * step) * step;
                self.height = height.clamp(0, MAX_HEIGHT);
            }
        }
        self.last = at;
    }

    fn shape(&self, held: &Held) -> IsometricBox {
        let corner = |at| held.grid.map_or(at, |grid: Grid| grid.closest(at));
        let from = corner(self.start);
        let shape = IsometricBox { from, to: corner(self.to), height: self.height, slope: self.slope };
        let shape = if held.modifiers.shift { shape.even() } else { shape.whole() };
        if held.modifiers.command {
            let opposite = (2 * from.0 - shape.to.0, 2 * from.1 - shape.to.1);
            return IsometricBox { from: opposite, ..shape };
        }
        shape
    }

    /// What there is to know about it, for the line at the bottom.
    pub(super) fn facts(&self) -> String {
        let (right, left) = self.drawn.map_or((0, 0), |(shape, _)| shape.lengths());
        t!("isometric.size", right = right, left = left, height = self.height)
    }
}

/// Lighter at the top and darker on the right, as if the light came from the left.
fn sides(doc: &Document, pixel: Pixel) -> Sides {
    let [r, g, b, alpha] = doc.sprite().resolve(pixel);
    if doc.places_tiles() || alpha == 0 {
        return Sides { top: pixel, left: pixel, right: pixel };
    }
    let mixed = |with: u32, percent: u32| {
        let mix = |value: u8| ((u32::from(value) * (100 - percent) + with * percent + 50) / 100) as u8;
        doc.pixel_for([mix(r), mix(g), mix(b), alpha], None)
    };
    Sides { top: mixed(255, 25), left: pixel, right: mixed(0, 30) }
}

pub(super) fn draw_box(doc: &mut Document, shape: &IsometricBox, size: i32, filled: bool, pixel: Pixel) {
    if !filled {
        return doc.draw_isometric(shape, size, pixel);
    }
    // Something flat is just in the color.
    let sides = if shape.height > 0 { sides(doc, pixel) } else { Sides { top: pixel, left: pixel, right: pixel } };
    doc.fill_isometric(shape, &sides);
}

impl App {
    /// Which way the edges of boxes go: along the lines of the grid, if they do so
    /// as well and matter.
    pub(super) fn box_slope(&self) -> (i32, i32) {
        let grid = self.project.doc.layer_grid();
        let matters = self.grid_view.grid.on || self.grid_view.snap;
        if grid.isometric && matters { grid.slope() } else { USUAL_SLOPE }
    }

    pub(super) fn start_box(&mut self, cell: (i32, i32), pixel: Pixel) -> BoxDrag {
        let slope = self.box_slope();
        let doc = &mut self.project.doc;
        doc.commit();
        BoxDrag {
            start: cell,
            to: cell,
            height: self.boxes.height,
            slope,
            pixel,
            cel: (doc.active_layer(), doc.active_frame()),
            last: cell,
            handling: Handling::Size,
            drawn: None,
        }
    }

    pub(super) fn drag_box(&mut self, drag: &mut BoxDrag, cell: (i32, i32), held: &Held) {
        // A key may have gone to another frame meanwhile.
        if drag.cel != (self.project.doc.active_layer(), self.project.doc.active_frame()) {
            return;
        }
        drag.follow(cell, held);
        self.boxes.height = drag.height;
        let new = Some((drag.shape(held), self.brush_look()));
        if drag.drawn != new
            && let Some((shape, _)) = new
        {
            drag.drawn = new;
            let doc = &mut self.project.doc;
            doc.cancel_stroke();
            draw_box(doc, &shape, self.brush_size, self.boxes.filled, drag.pixel);
        }
    }

    /// Whether boxes are filled.
    pub(super) fn box_choice(&mut self, ui: &mut Ui) {
        let button = toggle_button(ui, icon::PAINT_BUCKET, t!("tools.filled"), t!("isometric.filled.hint"), self.boxes.filled, true);
        if button.clicked() {
            self.boxes.filled = !self.boxes.filled;
        }
        ui.add_space(GAP);
    }

    pub(super) fn box_height_field(&mut self, ui: &mut Ui) {
        ui.spacing_mut().item_spacing.x = 8.0;
        // In the smallest windows, there is only room for the number.
        if ui.available_width() > 220.0 {
            ui.colored_label(theme::colors().muted, t!("isometric.height"));
        }
        let value = DragValue::new(&mut self.boxes.height).range(0..=MAX_HEIGHT).speed(0.2);
        let field = ui.add_sized(vec2(RADIUS_WIDTH, 28.0), value).on_hover_text(t!("isometric.height.hint"));
        field.widget_info(|| WidgetInfo::labeled(Role::SpinButton, true, t!("isometric.height")));
        ui.add_space(GAP);
    }
}

/// What the keys do, in few words.
pub(super) fn box_hint() -> String {
    let command = if is_mac() { t!("shapes.cmd") } else { t!("shapes.ctrl") };
    t!("isometric.hint", command = command)
}
