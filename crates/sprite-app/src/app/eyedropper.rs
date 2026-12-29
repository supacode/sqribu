//! The settings of the eyedropper.

use eframe::egui::Ui;
use sprite_core::Picking;

use super::{App, GAP, menu::Menu, theme, tool_hint};

impl App {
    pub(super) fn eyedropper_options(&mut self, ui: &mut Ui) {
        if self.project.doc.places_tiles() {
            return tool_hint(ui, "Picks a tile. With other tools, hold Alt");
        }
        ui.spacing_mut().item_spacing.x = 8.0;
        let label = ui.colored_label(theme::colors().muted, "Pick").id;
        let mut menu = Menu::default();
        for (index, picking) in Picking::ALL.into_iter().enumerate() {
            menu.choice(picking.name(), picking == self.picking, index);
        }
        if let Some(chosen) = self.drop_down(ui, "picking", 190.0, label, menu) {
            self.picking = Picking::ALL[chosen];
        }
        ui.add_space(GAP);
        tool_hint(ui, "Click a color. With other tools, hold Alt");
    }
}
