//! Taking a picture of the whole window.

use std::{
    path::PathBuf,
    sync::{Arc, mpsc},
};

use eframe::egui::{ColorImage, Context};
use egui_phosphor::regular as icon;
use sprite_core::{Image, MAX_SIZE, Sprite, encode_png};

use crate::disk::{self, FileDialog};
use crate::shown;

use super::{App, Command, menu::Menu};

/// How many frames to wait, so that the menu is gone.
const WAIT: u8 = 2;

/// Gets the picture when it is there.
type Taken = mpsc::Receiver<Arc<ColorImage>>;

/// What to do with the picture.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Screenshot {
    Save,
    Copy,
    /// Opens it as a new sprite.
    Open,
}

/// A picture that was asked for.
pub(super) struct Wanted {
    purpose: Screenshot,
    wait: u8,
    taken: Option<Taken>,
}

impl App {
    pub(super) fn screenshot_menu(&self, menu: &mut Menu) {
        let mut inside = Menu::default();
        for purpose in [Screenshot::Save, Screenshot::Copy, Screenshot::Open] {
            self.item(&mut inside, Command::Screenshot(purpose));
        }
        menu.submenu(icon::CAMERA, t!("screenshot.screenshot"), inside);
    }

    pub(super) fn ask_for_screenshot(&mut self, purpose: Screenshot) {
        self.screenshot = Some(Wanted { purpose, wait: WAIT, taken: None });
        self.ctx.request_repaint();
    }

    /// Asks for the picture once the menu is gone, and takes it when it comes.
    pub(super) fn follow_screenshot(&mut self, ctx: &Context) {
        let Some(wanted) = &mut self.screenshot else {
            return;
        };
        if wanted.wait > 0 {
            wanted.wait -= 1;
            return ctx.request_repaint();
        }
        let Some(taken) = &wanted.taken else {
            let (sender, receiver) = mpsc::channel();
            wanted.taken = Some(receiver);
            let again = ctx.clone();
            // It is of the next frame.
            ctx.request_repaint();
            return ctx.request_screenshot(move |image| {
                // Nobody waits for it anymore if another one was asked for.
                let _ = sender.send(image);
                again.request_repaint();
            });
        };
        let Ok(taken) = taken.try_recv() else {
            return;
        };
        let taken = shown::window_in_srgb(&taken);
        let purpose = wanted.purpose;
        self.screenshot = None;
        match purpose {
            Screenshot::Save => self.ask_where_to_save_screenshot(ColorImage::clone(&*taken)),
            Screenshot::Copy => ctx.copy_image(ColorImage::clone(&*taken)),
            Screenshot::Open if taken.width().max(taken.height()) > MAX_SIZE as usize => {
                self.message(t!("screenshot.the_screenshot_is_larger_than_the_max", max_size = MAX_SIZE));
            }
            Screenshot::Open => self.add_unsaved(Sprite::from_image(opaque(&taken)), Some(self.free_name(t!("screenshot.screenshot")))),
        }
    }

    fn ask_where_to_save_screenshot(&mut self, taken: ColorImage) {
        let mut dialog = FileDialog::new()
            .set_title(t!("screenshot.save_screenshot"))
            .set_file_name(t!("screenshot.screenshot_png"))
            .add_filter(t!("screenshot.png_image"), &["png"]);
        if let Some(folder) = self.files.folder() {
            dialog = dialog.set_directory(folder);
        }
        self.ask_for_file(dialog, disk::Wanted::Save, move |app, path| app.save_screenshot(&taken, path));
    }

    fn save_screenshot(&mut self, taken: &ColorImage, mut path: PathBuf) {
        if path.extension().is_none() {
            path.set_extension("png");
        }
        let bytes = encode_png(&opaque(taken)).map_err(|e| e.to_string());
        if let Err(error) = bytes.and_then(|bytes| disk::fs::write(&path, bytes).map_err(|e| e.to_string())) {
            self.fail(key!("could_not.save"), &path, &error);
        }
    }
}

/// The picture without anything that the window lets through.
fn opaque(taken: &ColorImage) -> Image {
    let pixels = taken.pixels().iter().map(|pixel| [pixel.r(), pixel.g(), pixel.b(), 255]);
    Image::from_pixels(taken.width() as u32, taken.height() as u32, pixels.collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::Color32;
    use sprite_core::decode_png;

    #[test]
    fn screenshots_are_written_as_png() {
        let folder = std::env::temp_dir().join(format!("sprite-screenshot-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let mut app = App::new(&Context::default());
        let mut taken = ColorImage::filled([3, 2], Color32::RED);
        taken[(1, 0)] = Color32::from_rgba_premultiplied(0, 40, 0, 100);
        app.save_screenshot(&taken, folder.join("Shot"));
        let read = decode_png(&std::fs::read(folder.join("Shot.png")).unwrap()).unwrap();
        assert_eq!((read.width(), read.height()), (3, 2));
        assert_eq!([0, 1].map(|x| read.get(x, 0)), [Some([255, 0, 0, 255]), Some([0, 40, 0, 255])]);
        assert!(app.dialog.is_none());
        app.save_screenshot(&taken, folder.join("missing").join("Shot.png"));
        assert!(app.dialog.is_some());
        std::fs::remove_dir_all(folder).unwrap();
    }
}
