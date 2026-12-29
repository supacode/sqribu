//! Choosing the shape of pixels, in the dialogs for sprites.

use eframe::egui::{DragValue, Ui};
use serde::{Deserialize, Serialize};
use sprite_core::PixelShape;

use super::{dialog_fields, theme};
use crate::widgets::choices;

/// What is chosen. A ratio stays as it was put in, also if it could be shorter.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
#[serde(default)]
pub(super) struct ShapeChoice {
    /// Whether there are fields for the ratio.
    other: bool,
    width: u8,
    height: u8,
}

impl Default for ShapeChoice {
    fn default() -> Self {
        Self::of(PixelShape::Square)
    }
}

impl ShapeChoice {
    const NAMED: [PixelShape; 3] = [PixelShape::Square, PixelShape::Wide, PixelShape::High];

    pub(super) fn of(shape: PixelShape) -> Self {
        let (width, height) = shape.size();
        Self { other: !Self::NAMED.contains(&shape), width: width as u8, height: height as u8 }
    }

    pub(super) fn shape(self) -> PixelShape {
        PixelShape::of(self.width, self.height)
    }
}

pub(super) fn shape_fields(ui: &mut Ui, choice: &mut ShapeChoice) {
    ui.colored_label(theme::colors().muted, "Pixels")
        .on_hover_text("Only how they are shown. Exported images have square ones");
    let named = ShapeChoice::NAMED.iter().position(|shape| *shape == choice.shape());
    let selected = if choice.other { ShapeChoice::NAMED.len() } else { named.unwrap_or(0) };
    if let Some(chosen) = choices(ui, &["Square", "Double-Wide", "Double-High", "Other"], Some(selected), 6.0) {
        match ShapeChoice::NAMED.get(chosen) {
            Some(shape) => *choice = ShapeChoice::of(*shape),
            None => choice.other = true,
        }
    }
    if choice.other {
        ui.add_space(4.0);
        dialog_fields(ui, [
            ("Pixel width", DragValue::new(&mut choice.width).range(1..=u8::MAX).speed(0.05)),
            ("Pixel height", DragValue::new(&mut choice.height).range(1..=u8::MAX).speed(0.05)),
        ]);
    }
}
