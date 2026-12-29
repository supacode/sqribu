//! The tools that change pixels by what is around them: blur and jumble.

use eframe::egui::{self, Ui, vec2};

use super::{App, GAP, Tool, theme, tool_hint};

/// How strong each tool is, in percent.
pub(super) struct Strengths {
    pub(super) blur: u8,
    pub(super) jumble: u8,
}

impl Default for Strengths {
    fn default() -> Self {
        Self { blur: 100, jumble: 100 }
    }
}

impl App {
    pub(super) fn mixing_options(&mut self, ui: &mut Ui) {
        let jumbles = self.tool == Tool::Jumble;
        if self.project.doc.places_tiles() {
            let hint = if jumbles { "Only pixels can be jumbled, not tiles" } else { "Only pixels can be blurred, not tiles" };
            return tool_hint(ui, hint);
        }
        self.brush_size_field(ui);
        ui.spacing_mut().item_spacing.x = 5.0;
        // In the smallest windows, there is only room for the number.
        if ui.available_width() > 310.0 {
            ui.colored_label(theme::colors().muted, "Strength");
        }
        let (strength, about, hint) = if jumbles {
            (
                &mut self.strengths.jumble,
                "Strength: how many of the pixels move at a time",
                "Go over pixels to mix them up. Shift-click for a line",
            )
        } else {
            (
                &mut self.strengths.blur,
                "Strength: how much of the colors around each pixel to mix in",
                "Each stroke makes it softer. Shift-click for a line",
            )
        };
        let value = egui::DragValue::new(strength).range(1..=100).speed(0.5).suffix("%");
        let field = ui.add_sized(vec2(48.0, 28.0), value).on_hover_text(about);
        field.widget_info(|| egui::WidgetInfo::labeled(egui::Role::SpinButton, true, "Strength"));
        ui.add_space(GAP);
        self.freehand_buttons(ui);
        self.stabilizer_button(ui);
        self.dynamics_button(ui);
        ui.add_space(GAP);
        tool_hint(ui, hint);
    }
}
