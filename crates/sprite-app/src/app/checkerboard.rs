//! How the checkerboards behind the sprite look, on the canvas and in the preview.

use eframe::egui::{Button, Color32, Ui, Vec2, vec2};
use serde::{Deserialize, Serialize};
use sprite_core::Color;

use super::{
    App, DIALOG_GAP, Dialog,
    effects::{amount, two_colors},
    enter_pressed, theme,
};
use crate::{
    canvas::Checkerboard,
    color_picker::ColorPicker,
    widgets::{choices, color32, primary_button_sized, switch_row},
};

const MAX_CELL: i32 = 64;
/// Smaller ones would be no more than noise.
const SMALLEST: f32 = 2.0;

/// The look of a checkerboard, in a form that is kept between runs.
#[derive(Clone, Copy, PartialEq, Serialize, Deserialize)]
pub(super) struct Board {
    /// Of a cell. In pixels of the sprite if it zooms, or else in points.
    size: i32,
    zooms: bool,
    /// In dark and in light mode, if not the usual ones.
    colors: [Option<[Color; 2]>; 2],
}

impl Board {
    pub(super) const CANVAS: Self = Self { size: 8, zooms: false, colors: [None; 2] };
    pub(super) const PREVIEW: Self = Self { size: 6, ..Self::CANVAS };

    /// How it looks now, with the colors it has unless there are others.
    fn colors(&self, usual: [Color32; 2]) -> [Color; 2] {
        self.colors[usize::from(theme::is_light())].unwrap_or_else(|| usual.map(|color| color.to_array()))
    }

    /// What to paint, with a sprite on top. `scale` is the size of its pixels.
    fn at(&self, scale: Vec2, usual: [Color32; 2]) -> Checkerboard {
        let mut cell = Vec2::splat(self.size as f32);
        if self.zooms {
            cell = cell * scale;
            while cell.min_elem() < SMALLEST {
                cell *= 2.0;
            }
        }
        Checkerboard { cell, zooms: self.zooms, colors: self.colors(usual).map(color32) }
    }
}

/// The settings on their way.
#[derive(Default)]
pub(super) struct CheckerboardDialog {
    /// Whether it is about the one in the preview.
    preview: bool,
    second: bool,
    picker: ColorPicker,
}

impl App {
    pub(super) fn canvas_board(&self, scale: Vec2) -> Checkerboard {
        self.display.canvas.at(scale, theme::colors().canvas_checker)
    }

    pub(super) fn preview_board(&self, scale: Vec2) -> Checkerboard {
        self.display.preview.at(scale, theme::colors().checker)
    }

    /// Exchanges the two colors on the canvas.
    pub(super) fn swap_checkerboard(&mut self) {
        let board = &mut self.display.canvas;
        let [one, other] = board.colors(theme::colors().canvas_checker);
        board.colors[usize::from(theme::is_light())] = Some([other, one]);
    }

    /// Everything shows right away.
    pub(super) fn checkerboard_dialog(&mut self, ui: &mut Ui, dialog: &mut CheckerboardDialog) -> bool {
        let enter = enter_pressed(ui.ctx());
        ui.heading(t!("checkerboard.checkerboard"));
        ui.add_space(8.0);
        self.checkerboard_rows(ui, dialog);
        ui.add_space(12.0);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = DIALOG_GAP;
            let size = vec2((ui.available_width() - DIALOG_GAP) / 2.0, 34.0);
            self.reset_checkerboard_button(ui, dialog, size);
            primary_button_sized(ui, t!("common.done"), size).clicked() || enter
        })
        .inner
    }

    /// Goes back to the usual one, on the canvas or in the preview.
    pub(super) fn reset_checkerboard_button(&mut self, ui: &mut Ui, dialog: &CheckerboardDialog, size: Vec2) {
        let (board, first) = if dialog.preview {
            (&mut self.display.preview, Board::PREVIEW)
        } else {
            (&mut self.display.canvas, Board::CANVAS)
        };
        if ui.add_enabled_ui(*board != first, |ui| ui.add_sized(size, Button::new(t!("checkerboard.reset")))).inner.clicked() {
            *board = first;
        }
    }

    pub(super) fn checkerboard_rows(&mut self, ui: &mut Ui, dialog: &mut CheckerboardDialog) {
        if let Some(choice) = choices(ui, &[t!("checkerboard.canvas"), t!("checkerboard.preview")], Some(dialog.preview.into()), 6.0) {
            dialog.preview = choice == 1;
        }
        let (board, usual) = if dialog.preview {
            (&mut self.display.preview, theme::colors().checker)
        } else {
            (&mut self.display.canvas, theme::colors().canvas_checker)
        };
        ui.add_space(8.0);
        amount(ui, t!("checkerboard.cell_size"), &mut board.size, 1..=MAX_CELL, " px");
        switch_row(ui, &mut board.zooms, t!("checkerboard.zoom_with_the_sprite"))
            .on_hover_text(t!("checkerboard.the_size_is_in_pixels_of_the"));
        ui.add_space(8.0);

        let before = board.colors(usual);
        let mut colors = before;
        ui.horizontal(|ui| {
            let named = [(t!("checkerboard.first"), t!("checkerboard.first_color"), colors[0]), (t!("checkerboard.second"), t!("checkerboard.second_color"), colors[1])];
            two_colors(ui, named, &mut dialog.second);
        });
        ui.add_space(4.0);
        dialog.picker.opaque_ui(ui, &mut colors[usize::from(dialog.second)]);
        if colors != before {
            board.colors[usize::from(theme::is_light())] = Some(colors);
        }
        ui.add_space(4.0);
        let about = if theme::is_light() { t!("checkerboard.colors_for_light_mode_dark_mode_has") } else { t!("checkerboard.colors_for_dark_mode_light_mode_has") };
        ui.colored_label(theme::colors().muted, about);
    }

    pub(super) fn set_up_checkerboard(&mut self) {
        self.dialog = Some(Dialog::Checkerboard(Box::default()));
    }
}
