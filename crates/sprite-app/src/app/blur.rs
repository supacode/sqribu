//! The blur tool.

use eframe::egui::{self, Ui, vec2};

use super::{App, GAP, theme, tool_hint};

impl App {
    pub(super) fn blur_options(&mut self, ui: &mut Ui) {
        if self.project.doc.places_tiles() {
            return tool_hint(ui, "Only pixels can be blurred, not tiles");
        }
        self.brush_size_field(ui);
        ui.spacing_mut().item_spacing.x = 5.0;
        // In the smallest windows, there is only room for the number.
        if ui.available_width() > 310.0 {
            ui.colored_label(theme::colors().muted, "Strength");
        }
        let value = egui::DragValue::new(&mut self.blur_strength).range(1..=100).speed(0.5).suffix("%");
        let field = ui.add_sized(vec2(48.0, 28.0), value)
            .on_hover_text("Strength: how much of the colors around each pixel to mix in");
        field.widget_info(|| egui::WidgetInfo::labeled(egui::Role::SpinButton, true, "Strength"));
        ui.add_space(GAP);
        self.freehand_buttons(ui);
        self.stabilizer_button(ui);
        self.dynamics_button(ui);
        ui.add_space(GAP);
        tool_hint(ui, "Each stroke makes it softer. Shift-click for a line");
    }
}
