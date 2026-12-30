//! How the pointer looks while drawing, and the lines around the brush.

use eframe::egui::{Color32, CursorIcon, Painter, Pos2, Rect, Ui, vec2};
use serde::{Deserialize, Serialize};
use sprite_core::{Bounds, Color};

use super::{App, menu::Menu, theme};
use crate::widgets::{color32, switch_row};

/// Pixels smaller than that are too small for drawing a crosshair on them.
const ON_PIXELS_FROM: f32 = 4.0;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
enum Crosshair {
    /// The one of the system, which has a size and color of its own.
    #[default]
    System,
    Small,
    Large,
    /// Made of pixels as large as those of the sprite.
    OnPixels,
}

impl Crosshair {
    const ALL: [Self; 4] = [Self::System, Self::Small, Self::Large, Self::OnPixels];

    fn name(self) -> &'static str {
        match self {
            Self::System => t!("cursor.system"),
            Self::Small => t!("cursor.small"),
            Self::Large => t!("cursor.large"),
            Self::OnPixels => t!("cursor.on_the_pixels"),
        }
    }
}

/// The settings, in a form that is kept between runs.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub(super) struct Cursor {
    crosshair: Crosshair,
    /// Whether there is one color, instead of black and white, which can be seen
    /// on everything.
    one_color: bool,
    color: Color,
}

impl Default for Cursor {
    fn default() -> Self {
        Self { crosshair: Crosshair::default(), one_color: false, color: [255, 0, 255, 255] }
    }
}

impl Cursor {
    pub(super) fn color(self) -> Option<Color32> {
        self.one_color.then(|| color32(self.color))
    }
}

impl App {
    /// Takes the place of the crosshair of the system, if that is what the pointer
    /// is at the moment.
    pub(super) fn paint_crosshair(&self, ui: &Ui, painter: &Painter, pos: Pos2) {
        let cursor = self.display.cursor;
        let size = match cursor.crosshair {
            Crosshair::System => return,
            Crosshair::Large => 14.0,
            Crosshair::Small | Crosshair::OnPixels => 7.0,
        };
        if ui.output(|o| o.cursor_icon) != CursorIcon::Crosshair {
            return;
        }
        ui.set_cursor_icon(CursorIcon::None);
        let scale = self.project.canvas.scale();
        if cursor.crosshair == Crosshair::OnPixels && scale.min_elem() >= ON_PIXELS_FROM {
            return self.paint_pixel_crosshair(painter, pos);
        }
        // With a gap, so that the pixel that it is about can be seen.
        let center = pos.floor() + vec2(0.5, 0.5);
        let parts = |grow: f32| {
            [vec2(1.0, 0.0), vec2(-1.0, 0.0), vec2(0.0, 1.0), vec2(0.0, -1.0)]
                .map(|way| Rect::from_two_pos(center + way * 3.0, center + way * size).expand(grow))
        };
        if cursor.color().is_none() {
            for part in parts(1.5) {
                painter.rect_filled(part, 0.0, Color32::BLACK);
            }
        }
        for part in parts(0.5) {
            painter.rect_filled(part, 0.0, cursor.color().unwrap_or(Color32::WHITE));
        }
    }

    fn paint_pixel_crosshair(&self, painter: &Painter, pos: Pos2) {
        let doc = &self.project.doc;
        let (x, y) = self.project.canvas.pixel_at(pos, self.canvas_rect);
        for (across, down) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
            for far in 2..=3 {
                let (x, y) = (x + across * far, y + down * far);
                let color = self.display.cursor.color().unwrap_or_else(|| {
                    let at = doc.wrap_pixel((x, y));
                    let below = doc.sprite().color_at(doc.active_frame(), at.0, at.1);
                    contrast(below.unwrap_or_default(), theme::colors().canvas)
                });
                let bounds = Bounds { x, y, width: 1, height: 1 };
                painter.rect_filled(self.project.canvas.screen_rect(bounds, self.canvas_rect), 0.0, color);
            }
        }
    }

    /// The color picker is not wider than `width`.
    pub(super) fn cursor_rows(&mut self, ui: &mut Ui, width: f32) {
        let mut menu = Menu::default();
        for (place, choice) in Crosshair::ALL.iter().enumerate() {
            menu.choice(choice.name(), *choice == self.display.cursor.crosshair, place);
        }
        if let Some(place) = self.choice_row(ui, t!("cursor.crosshair"), menu) {
            self.display.cursor.crosshair = Crosshair::ALL[place];
        }
        let cursor = &mut self.display.cursor;
        switch_row(ui, &mut cursor.one_color, t!("cursor.one_color_for_crosshair_and_edges"))
            .on_hover_text(t!("cursor.if_not_they_are_black_and_white"));
        if cursor.one_color {
            ui.scope(|ui| {
                ui.set_max_width(width);
                self.cursor_picker.opaque_ui(ui, &mut cursor.color);
            });
        }
    }
}

/// Black or white, whichever can be seen better on a color. That may be on top of
/// something else.
fn contrast([r, g, b, a]: Color, behind: Color32) -> Color32 {
    let part = f32::from(a) / 255.0;
    let light = |r: u8, g: u8, b: u8| 0.299 * f32::from(r) + 0.587 * f32::from(g) + 0.114 * f32::from(b);
    let below = light(behind.r(), behind.g(), behind.b());
    if below + (light(r, g, b) - below) * part > 127.0 { Color32::BLACK } else { Color32::WHITE }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_can_be_seen_on_everything() {
        let dark = Color32::from_gray(30);
        assert_eq!(contrast([0, 0, 0, 0], dark), Color32::WHITE);
        assert_eq!(contrast([255, 255, 255, 40], dark), Color32::WHITE);
        assert_eq!(contrast([255, 255, 0, 255], dark), Color32::BLACK);
        assert_eq!(contrast([0, 0, 0, 255], Color32::WHITE), Color32::WHITE);
    }
}
