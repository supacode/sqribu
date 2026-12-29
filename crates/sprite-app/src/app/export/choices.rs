//! What some formats leave a choice about, in the dialogs for exports.

use eframe::egui::{DragValue, Ui};
use sprite_core::{Color, ImageFormat, WriteOptions};

use super::{App, DIALOG_GAP, number_field, theme};
use crate::widgets::{check_box, choices};

/// What goes behind the artwork in files that can't be transparent.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) enum Behind {
    #[default]
    White,
    Black,
    /// The one that the right mouse button draws with.
    Right,
}

impl Behind {
    const ALL: [Self; 3] = [Self::White, Self::Black, Self::Right];

    pub(super) fn color(self, right: Color) -> Color {
        match self {
            // Nothing can't be behind anything.
            Self::Right if right[3] != 0 => right,
            Self::White | Self::Right => [255; 4],
            Self::Black => [0, 0, 0, 255],
        }
    }
}

impl App {
    /// The fields for a format, if it has any.
    pub(super) fn format_fields(&self, ui: &mut Ui, format: ImageFormat, options: &mut WriteOptions, behind: &mut Behind) {
        let column = (ui.available_width() - DIALOG_GAP) / 2.0;
        if format == ImageFormat::WebP {
            ui.add_space(4.0);
            check_box(ui, &mut options.lossless, "Lossless").on_hover_text("Keeps the exact colors. Without it, files with many colors get smaller");
        }
        if format == ImageFormat::Jpeg || format == ImageFormat::WebP && !options.lossless {
            ui.add_space(4.0);
            number_field(ui, column, "Quality", DragValue::new(&mut options.quality).range(1..=100).speed(0.3).suffix(" %"));
        }
        if format.needs_background() {
            ui.add_space(4.0);
            ui.colored_label(theme::colors().muted, "Behind what is transparent");
            let selected = Behind::ALL.iter().position(|known| known == behind);
            if let Some(choice) = choices(ui, &["White", "Black", "As right color"], selected, 6.0) {
                *behind = Behind::ALL[choice];
            }
        }
        options.background = behind.color(self.secondary.color);
    }
}
