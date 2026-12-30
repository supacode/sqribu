//! The gradient tool.

use eframe::egui::{
    self, Color32, Painter, Popup, PopupCloseBehavior, Shape as Drawing, Stroke, Ui, vec2,
};
use egui_phosphor::regular as icon;
use sprite_core::{
    Bounds, DITHER_SIZES, FillOptions, Gradient, GradientArea, GradientKind, Pixel, Shape,
};

use super::{App, theme};
use crate::widgets::{choices, icon_button, switch_row, toggle_button, tolerance_field};

/// How the tool works.
#[derive(Default)]
pub(super) struct GradientOptions {
    pub(super) kind: GradientKind,
    pub(super) dither: Option<u32>,
    pub(super) fill: FillOptions,
}

/// A gradient being drawn. It is drawn anew whenever the pointer moves.
pub(super) struct GradientDrag {
    area: GradientArea,
    pixels: [Pixel; 2],
    from: (i32, i32),
    /// The layer and frame it is on.
    cel: (usize, usize),
    to: (i32, i32),
}

impl GradientDrag {
    pub(super) fn ends(&self) -> ((i32, i32), (i32, i32)) {
        (self.from, self.to)
    }
}

impl App {
    pub(super) fn start_gradient(&self, from: (i32, i32), secondary: bool) -> Option<GradientDrag> {
        let doc = &self.project.doc;
        Some(GradientDrag {
            area: doc.gradient_area(from, &self.stopping(&self.gradient.fill))?,
            pixels: [self.pixel(secondary), self.pixel(!secondary)],
            from,
            cel: (doc.active_layer(), doc.active_frame()),
            to: from,
        })
    }

    pub(super) fn drag_gradient(&mut self, drag: &mut GradientDrag, to: (i32, i32), constrain: bool) {
        let doc = &mut self.project.doc;
        // A key may have gone to another frame meanwhile.
        if drag.cel != (doc.active_layer(), doc.active_frame()) {
            return;
        }
        let shape = match self.gradient.kind {
            GradientKind::Linear => Shape::Line,
            GradientKind::Radial => Shape::Ellipse,
        };
        let to = if constrain { shape.constrain(drag.from, to) } else { to };
        if to != drag.to {
            drag.to = to;
            doc.cancel_stroke();
            let GradientOptions { kind, dither, .. } = self.gradient;
            let gradient = Gradient { kind, dither, pixels: drag.pixels };
            doc.draw_gradient(&drag.area, to, &gradient);
        }
    }

    /// Shows where the gradient starts and ends.
    pub(super) fn paint_gradient(&self, painter: &Painter, drag: &GradientDrag) {
        let pixel = |(x, y): (i32, i32)| {
            let bounds = Bounds { x, y, width: 1, height: 1 };
            self.project.canvas.screen_rect(bounds, self.canvas_rect).center()
        };
        let ends = [pixel(drag.from), pixel(drag.to)];
        for (width, color) in [(3.0, Color32::from_black_alpha(160)), (1.0, Color32::WHITE)] {
            let line = Stroke::new(width, color);
            painter.add(match self.gradient.kind {
                GradientKind::Linear => Drawing::line_segment(ends, line),
                GradientKind::Radial => {
                    let area = egui::Rect::from_two_pos(ends[0], ends[1]);
                    Drawing::ellipse_stroke(area.center(), area.size() / 2.0, line)
                }
            });
        }
        for end in ends {
            painter.circle(end, 3.5, Color32::WHITE, Stroke::new(1.0, Color32::BLACK));
        }
    }

    pub(super) fn gradient_options(&mut self, ui: &mut Ui) {
        if self.project.doc.places_tiles() {
            return super::tool_hint(ui, t!("gradient.gradients_are_made_of_pixels_not_tiles"));
        }
        self.ink_button(ui);
        let options = &mut self.gradient;
        ui.spacing_mut().item_spacing.x = 2.0;
        for (kind, icon, label) in [
            (GradientKind::Linear, icon::GRADIENT, t!("gradient.linear_gradient")),
            (GradientKind::Radial, icon::SUN_DIM, t!("gradient.radial_gradient")),
        ] {
            if toggle_button(ui, icon, label, "", options.kind == kind, true).clicked() {
                options.kind = kind;
            }
        }
        ui.add_space(6.0);
        ui.spacing_mut().item_spacing.x = 8.0;
        ui.colored_label(theme::colors().muted, t!("gradient.dither"));
        let layout = egui::Layout::left_to_right(egui::Align::Center);
        ui.allocate_ui_with_layout(vec2(196.0, 30.0), layout, |ui| {
            ui.set_width(196.0);
            let sizes: Vec<_> = std::iter::once(None).chain(DITHER_SIZES.map(Some)).collect();
            let selected = sizes.iter().position(|size| *size == options.dither);
            if let Some(choice) = choices(ui, &[t!("gradient.off"), "2×2", "4×4", "8×8"], selected, 4.0) {
                options.dither = sizes[choice];
            }
        });
        let button = icon_button(ui, icon::SLIDERS_HORIZONTAL, t!("gradient.what_to_fill"), "", true);
        fill_popup(&button, &mut options.fill);
        super::tool_hint(ui, t!("gradient.drag_from_the_left_color_to_the"));
    }
}

fn fill_popup(button: &egui::Response, fill: &mut FillOptions) {
    Popup::from_toggle_button_response(button)
        .frame(theme::floating(12, 12))
        .close_behavior(PopupCloseBehavior::CloseOnClickOutside)
        .show(|ui| {
            ui.set_width(236.0);
            ui.horizontal(|ui| tolerance_field(ui, &mut fill.tolerance));
            switch_row(ui, &mut fill.connected, t!("gradient.connected"))
                .on_hover_text(t!("gradient.only_what_touches_instead_of_everything_that"));
            super::fill_switches(ui, fill);
        });
}
