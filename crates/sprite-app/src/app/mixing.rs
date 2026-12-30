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
            let hint = if jumbles { t!("mixing.only_pixels_can_be_jumbled_not_tiles") } else { t!("mixing.only_pixels_can_be_blurred_not_tiles") };
            return tool_hint(ui, hint);
        }
        self.brush_size_field(ui);
        ui.spacing_mut().item_spacing.x = 5.0;
        // In the smallest windows, there is only room for the number.
        if ui.available_width() > 310.0 {
            ui.colored_label(theme::colors().muted, t!("mixing.strength"));
        }
        let (strength, about, hint) = if jumbles {
            (
                &mut self.strengths.jumble,
                t!("mixing.strength_how_many_of_the_pixels_move"),
                t!("mixing.go_over_pixels_to_mix_them_up"),
            )
        } else {
            (
                &mut self.strengths.blur,
                t!("mixing.strength_how_much_of_the_colors_around"),
                t!("mixing.each_stroke_makes_it_softer_shift_click"),
            )
        };
        let value = egui::DragValue::new(strength).range(1..=100).speed(0.5).suffix("%");
        let field = ui.add_sized(vec2(48.0, 28.0), value).on_hover_text(about);
        field.widget_info(|| egui::WidgetInfo::labeled(egui::Role::SpinButton, true, t!("mixing.strength")));
        ui.add_space(GAP);
        self.freehand_buttons(ui);
        self.stabilizer_button(ui);
        self.dynamics_button(ui);
        ui.add_space(GAP);
        tool_hint(ui, hint);
    }
}
