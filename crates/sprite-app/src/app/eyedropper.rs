//! The settings of the eyedropper.

use eframe::egui::{Pos2, Ui};
use sprite_core::{PickSource, Picking};

use super::{App, GAP, menu::Menu, theme, tool_hint};

impl App {
    /// Where on the sprite a screen position is, with fractions of a pixel.
    /// Repetitions count as the sprite itself.
    pub(super) fn exact_position(&self, pos: Pos2) -> (f64, f64) {
        let pixel = self.project.canvas.pixel_at(pos, self.canvas_rect);
        let wrapped = self.project.doc.wrap_pixel(pixel);
        let (x, y) = self.project.canvas.position_at(pos, self.canvas_rect);
        (x + f64::from(wrapped.0 - pixel.0), y + f64::from(wrapped.1 - pixel.1))
    }

    pub(super) fn eyedropper_options(&mut self, ui: &mut Ui) {
        if self.project.doc.places_tiles() {
            return tool_hint(ui, t!("eyedropper.picks_a_tile_with_other_tools_hold"));
        }
        ui.spacing_mut().item_spacing.x = 8.0;
        let label = ui.colored_label(theme::colors().muted, t!("eyedropper.pick")).id;
        let mut menu = Menu::default();
        for (index, picking) in Picking::ALL.into_iter().enumerate() {
            menu.choice(picking.name(), picking == self.picking, index);
        }
        if let Some(chosen) = self.drop_down(ui, "picking", 190.0, label, menu) {
            self.picking = Picking::ALL[chosen];
        }
        let label = ui.colored_label(theme::colors().muted, t!("eyedropper.from")).id;
        let mut menu = Menu::default();
        for (index, source) in PickSource::ALL.into_iter().enumerate() {
            menu.choice(source.name(), source == self.pick_source, index);
        }
        if let Some(chosen) = self.drop_down(ui, "source", 170.0, label, menu) {
            self.pick_source = PickSource::ALL[chosen];
        }
        ui.add_space(GAP);
        tool_hint(ui, t!("eyedropper.click_a_color_with_other_tools_hold"));
    }
}
