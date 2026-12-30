//! Choosing the shape of pixels, in the dialogs for sprites.

use eframe::egui::{DragValue, Painter, Rect, Ui, Vec2, vec2};
use serde::{Deserialize, Serialize};
use sprite_core::PixelShape;

use super::{dialog_fields, theme};
use crate::{canvas::shape_size, widgets::picture_choices};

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

/// For what is above the fields.
pub(super) const HINT: &str = key!("pixel_shapes.only_how_pixels_are_shown_exported_images");

pub(super) fn shape_fields(ui: &mut Ui, choice: &mut ShapeChoice) {
    let named = ShapeChoice::NAMED.iter().position(|shape| *shape == choice.shape());
    let selected = if choice.other { ShapeChoice::NAMED.len() } else { named.unwrap_or(0) };
    let own = choice.shape();
    let labels = [t!("pixel_shapes.square"), t!("pixel_shapes.double_wide"), t!("pixel_shapes.double_high"), t!("pixel_shapes.other")];
    let chosen = picture_choices(ui, &labels, Some(selected), |place, painter, room| {
        let shape = ShapeChoice::NAMED.get(place).copied().unwrap_or(if choice.other { own } else { PixelShape::of(3, 2) });
        paint_pixels(painter, room, shape_size(shape), place == ShapeChoice::NAMED.len() && !choice.other);
    });
    if let Some(chosen) = chosen {
        match ShapeChoice::NAMED.get(chosen) {
            Some(shape) => *choice = ShapeChoice::of(*shape),
            None => choice.other = true,
        }
    }
    if choice.other {
        ui.add_space(4.0);
        dialog_fields(ui, [
            (t!("pixel_shapes.pixel_width"), DragValue::new(&mut choice.width).range(1..=u8::MAX).speed(0.05)),
            (t!("pixel_shapes.pixel_height"), DragValue::new(&mut choice.height).range(1..=u8::MAX).speed(0.05)),
        ]);
    }
}

/// A few pixels of a shape, like stairs. `open` is without filling them.
fn paint_pixels(painter: &Painter, room: Rect, shape: Vec2, open: bool) {
    let colors = theme::colors();
    let scale = (room.width() * 0.6 / shape.x).min(room.height() / shape.y) / 2.0;
    let size = (shape * scale).max(Vec2::splat(1.0));
    let corner = room.center() - size;
    for (x, y) in [(0.0, 0.0), (1.0, 0.0), (0.0, 1.0), (1.0, 1.0)] {
        let pixel = Rect::from_min_size(corner + vec2(x, y) * size, size).shrink(0.75);
        if open || (x, y) == (1.0, 0.0) {
            painter.rect_filled(pixel, 1.0, colors.muted.gamma_multiply(0.45));
        } else {
            painter.rect_filled(pixel, 1.0, colors.accent);
        }
    }
}
