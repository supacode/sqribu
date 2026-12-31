//! All hues from light to dark, with the saturation below.

use eframe::egui::{Mesh, Rect, Shape, Ui, lerp, pos2};

use super::{
    ColorPicker, area_picks, opaque, paint_knob, round_corners, shade::from_hsl, strip_picks, track,
};

/// Colours change nearly evenly within the fields between these.
const COLUMNS: u32 = 24;
const ROWS: u32 = 16;

impl ColorPicker {
    pub(super) fn spectrum(&mut self, ui: &mut Ui) -> bool {
        let (rect, picked) = area_picks(ui, t!("color_picker.spectrum.hue_and_lightness"));
        if let Some((hue, lightness)) = picked {
            self.set_hsl([hue * 360.0, self.shade.hsl()[1], lightness]);
        }
        let [hue, saturation, lightness] = self.shade.hsl();
        paint(ui, rect, saturation);
        let knob = pos2(
            lerp(rect.x_range(), (hue / 360.0) as f32),
            lerp(rect.y_range(), 1.0 - lightness as f32),
        );
        paint_knob(ui, knob, opaque(self.shade.rgb()));
        picked.is_some()
    }

    /// From gray to the purest.
    pub(super) fn saturation_strip(&mut self, ui: &mut Ui) -> bool {
        let [hue, saturation, lightness] = self.shade.hsl();
        let width = ui.available_width();
        let (response, share) = strip_picks(ui, t!("color_picker.spectrum.saturation"), width, |share| {
            from_hsl([hue, share, lightness])
        });
        if let Some(saturation) = share {
            self.set_hsl([hue, saturation, lightness]);
        }
        let x = lerp(track(response.rect), share.unwrap_or(saturation) as f32);
        paint_knob(ui, pos2(x, response.rect.center().y), opaque(self.shade.rgb()));
        share.is_some()
    }
}

fn paint(ui: &Ui, rect: Rect, saturation: f64) {
    let mut mesh = Mesh::default();
    for row in 0..=ROWS {
        for column in 0..=COLUMNS {
            let (x, y) = (f64::from(column) / f64::from(COLUMNS), f64::from(row) / f64::from(ROWS));
            let pos = pos2(lerp(rect.x_range(), x as f32), lerp(rect.y_range(), y as f32));
            mesh.colored_vertex(pos, opaque(from_hsl([x * 360.0, saturation, 1.0 - y])));
        }
    }
    let width = COLUMNS + 1;
    for row in 0..ROWS {
        for first in row * width..row * width + COLUMNS {
            mesh.add_triangle(first, first + 1, first + width);
            mesh.add_triangle(first + 1, first + width, first + width + 1);
        }
    }
    ui.painter().add(Shape::mesh(mesh));
    round_corners(ui, rect);
}
