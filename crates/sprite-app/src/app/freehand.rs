//! How the pencil and the eraser get from one place to the next.

use eframe::egui::Ui;
use egui_phosphor::regular as icon;

use super::App;
use crate::widgets::toggle_button;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum Freehand {
    #[default]
    Connected,
    /// Without the corners of steps.
    PixelPerfect,
    /// Only where the pointer has been seen, with gaps when it is fast.
    Dots,
}

impl App {
    pub(super) fn freehand_buttons(&mut self, ui: &mut Ui) {
        ui.spacing_mut().item_spacing.x = 2.0;
        for (freehand, icon, label, hint) in [
            (Freehand::Connected, icon::SCRIBBLE, t!("freehand.connected_line"), ""),
            (Freehand::PixelPerfect, icon::STEPS, t!("freehand.pixel_perfect"), t!("freehand.leaves_out_the_corners_of_steps")),
            (Freehand::Dots, icon::DOTS_THREE_OUTLINE, t!("freehand.dots"), t!("freehand.leaves_gaps_where_the_pointer_is_fast")),
        ] {
            if toggle_button(ui, icon, label, hint, self.freehand == freehand, true).clicked() {
                self.freehand = freehand;
            }
        }
        ui.spacing_mut().item_spacing.x = 8.0;
    }
}
