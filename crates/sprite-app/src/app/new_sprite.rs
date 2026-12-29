//! The dialog for a new sprite.

use std::path::{Path, PathBuf};

use eframe::egui::Ui;
use serde::{Deserialize, Serialize};
use sprite_core::{Color, Document, MAX_SIZE, PixelShape, Sprite, SpriteProperties, ToGray};

use super::{App, Dialog, dialog_buttons, enter_pressed, pixel_shapes::{ShapeChoice, shape_fields}, size_fields, size_preview, theme};
use crate::{canvas::shape_size, shown::sprite_color, widgets::{choices}};

/// Square sizes offered for a new sprite.
const SIZE_PRESETS: [u32; 5] = [16, 32, 64, 128, 256];

/// Room for all shapes of pixels next to each other.
const WIDTH: f32 = 420.0;

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub(super) enum Mode {
    #[default]
    Rgb,
    Gray,
    Indexed,
}

/// What a new sprite is filled with.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
enum Background {
    #[default]
    Transparent,
    White,
    Black,
    /// The one that is drawn with.
    Current,
}

/// What stays the same until the next time.
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub(super) struct NewSettings {
    /// That of the last one, if there was any.
    pub(super) size: Option<[u32; 2]>,
    pub(super) mode: Mode,
    background: Background,
    pixels: ShapeChoice,
}

fn new_sprite(size: [u32; 2], palette: &[Color], mode: Mode, background: Option<Color>, pixel_shape: PixelShape) -> Sprite {
    let mut doc = Document::from_sprite(Sprite::new(size[0], size[1]).with_palette(palette));
    if let Some(color) = background {
        doc.set_background_color(color);
        doc.make_background(0);
    }
    match mode {
        Mode::Rgb => {}
        Mode::Gray => doc.convert_to_gray(ToGray::default()),
        Mode::Indexed => doc.convert_to_indexed(),
    }
    doc.set_sprite_properties(SpriteProperties { pixel_shape, ..doc.sprite().properties() });
    doc.sprite().clone()
}

impl App {
    /// Opens the dialog, for a file in that folder or a sprite without one.
    pub(super) fn ask_for_new_sprite(&mut self, folder: Option<PathBuf>) {
        let sprite = self.project.doc.sprite();
        let size = self.new_sprite.size.unwrap_or([sprite.width(), sprite.height()]);
        let [width, height] = size.map(|side| side.clamp(1, MAX_SIZE));
        self.dialog = Some(Dialog::New { width, height, folder });
    }

    /// What the background is filled with, if there is one.
    fn new_background(&self) -> Option<Color> {
        match self.new_sprite.background {
            Background::Transparent => None,
            Background::White => Some([255; 4]),
            Background::Black => Some([0, 0, 0, 255]),
            Background::Current => {
                let [r, g, b, a] = self.primary();
                (a != 0).then_some([r, g, b, 255])
            }
        }
    }

    pub(super) fn new_dialog(&mut self, ui: &mut Ui, width: &mut u32, height: &mut u32, folder: Option<&Path>) -> bool {
        let enter = enter_pressed(ui.ctx());
        let muted = theme::colors().muted;
        ui.set_width(WIDTH);
        ui.heading("New sprite");
        ui.add_space(4.0);
        let canvas = size_preview(ui, *width, *height, shape_size(self.new_sprite.pixels.shape()));
        if let Some(color) = self.new_background() {
            ui.painter().rect_filled(canvas, 0.0, sprite_color(color));
        }
        ui.add_space(4.0);

        let labels = SIZE_PRESETS.map(|size| size.to_string());
        let labels = labels.each_ref().map(String::as_str);
        let selected = SIZE_PRESETS.iter().position(|size| (*width, *height) == (*size, *size));
        if let Some(choice) = choices(ui, &labels, selected, 6.0) {
            (*width, *height) = (SIZE_PRESETS[choice], SIZE_PRESETS[choice]);
        }
        ui.add_space(4.0);
        let fields = [("Width", &mut *width), ("Height", &mut *height)];
        size_fields(ui, fields, MAX_SIZE);
        ui.add_space(8.0);

        let settings = &mut self.new_sprite;
        ui.colored_label(muted, "Color mode");
        let modes = [Mode::Rgb, Mode::Gray, Mode::Indexed];
        let selected = modes.iter().position(|mode| *mode == settings.mode);
        if let Some(choice) = choices(ui, &["RGB", "Grayscale", "Indexed"], selected, 6.0) {
            settings.mode = modes[choice];
        }
        ui.add_space(4.0);
        ui.colored_label(muted, "Background");
        let kinds = [Background::Transparent, Background::White, Background::Black, Background::Current];
        let selected = kinds.iter().position(|kind| *kind == settings.background);
        if let Some(choice) = choices(ui, &["None", "White", "Black", "Current"], selected, 6.0) {
            settings.background = kinds[choice];
        }
        ui.add_space(4.0);
        shape_fields(ui, &mut settings.pixels);
        ui.add_space(12.0);

        let (create, cancel) = dialog_buttons(ui, "Create", enter);
        if create {
            let size = [*width, *height];
            self.new_sprite.size = Some(size);
            let mut sprite = new_sprite(size, &self.default_palette, self.new_sprite.mode, self.new_background(), self.new_sprite.pixels.shape()).with_whole_cels();
            sprite.set_color_profile(self.colors.working().clone());
            match folder {
                Some(folder) => self.new_file(folder, &sprite),
                None => self.add_project(sprite, None, None),
            }
        }
        create || cancel
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn new_sprites_are_as_asked_for() {
        let palette = Sprite::new(1, 1).palette().to_vec();
        assert_eq!(new_sprite([3, 5], &palette, Mode::Rgb, None, PixelShape::Square), Sprite::new(3, 5));
        let color = [12, 34, 56, 255];
        for mode in [Mode::Rgb, Mode::Indexed] {
            let sprite = new_sprite([3, 5], &palette, mode, Some(color), PixelShape::of(5, 6));
            assert_eq!(sprite.pixel_shape(), PixelShape::Other(5, 6));
            assert_eq!((sprite.width(), sprite.height(), sprite.is_indexed()), (3, 5, mode == Mode::Indexed));
            assert!(sprite.has_background());
            assert!(sprite.flatten(0).pixels().iter().all(|pixel| *pixel == color));
        }
        assert!(new_sprite([3, 5], &palette, Mode::Indexed, None, PixelShape::Square).flatten(0).is_blank());

        // Indexed ones have an entry for what is transparent as well.
        let sprite = new_sprite([3, 5], &[color], Mode::Indexed, None, PixelShape::Square);
        assert_eq!(sprite.palette(), [[0; 4], color]);
        assert!(sprite.is_transparent_index(0));

        let sprite = new_sprite([3, 5], &palette, Mode::Gray, Some(color), PixelShape::Square);
        assert!(sprite.is_gray() && sprite.has_background());
        assert!(sprite.flatten(0).pixels().iter().all(|pixel| *pixel == [30, 30, 30, 255]));
    }
}
