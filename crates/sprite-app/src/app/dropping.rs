//! Files dropped on the window from other programs.

use std::path::PathBuf;

use eframe::egui::{Align2, Context, Id, LayerId, Order, Stroke, StrokeKind};
use sprite_core::PaletteFormat;

use super::{App, Dialog, extensions::is_extension, has_extension, theme};
use crate::disk;
use crate::platform::IS_WEB;

/// Whether opening it gives a sprite, and not a folder, a palette or an extension.
#[cfg(not(target_arch = "wasm32"))]
pub(super) fn is_to_edit(path: &std::path::Path) -> bool {
    let palettes = PaletteFormat::ALL.map(PaletteFormat::extension);
    disk::is_file(path) && !is_extension(path) && !has_extension(path, &palettes)
}

impl App {
    /// Whether files that are dropped now would be opened. Dialogs come first.
    fn takes_drops(&self) -> bool {
        matches!(self.dialog, None | Some(Dialog::Message(_) | Dialog::Extensions(_)))
    }

    /// Opens what was dropped: sprites and images in tabs, folders in the Files
    /// section. The colors of a palette go to the sprite that is showing then.
    pub(super) fn take_drops(&mut self, ctx: &Context) {
        let dropped = ctx.input_mut(|i| std::mem::take(&mut i.raw.dropped_files));
        // In browsers they come in another way, see [`crate::disk`].
        if dropped.is_empty() || IS_WEB {
            return;
        }
        self.take_in_drops(dropped.iter().map(|file| file.path().to_owned()).collect());
        ctx.request_repaint();
    }

    pub(super) fn take_in_drops(&mut self, paths: Vec<PathBuf>) {
        if !self.takes_drops() {
            return;
        }
        match self.dialog {
            // Any zip file is meant to be one there.
            Some(Dialog::Extensions(_)) => self.offer_extensions(paths),
            _ => self.open_given(paths),
        }
    }

    /// Opens what was dropped or is on the command line.
    pub fn open_given(&mut self, paths: Vec<PathBuf>) {
        let palettes = PaletteFormat::ALL.map(PaletteFormat::extension);
        // They have to be found again in the next run.
        let paths = paths.into_iter().map(|path| disk::absolute(&path));
        let (extensions, paths): (Vec<PathBuf>, Vec<PathBuf>) = paths.partition(|path| is_extension(path) && disk::is_file(path));
        let (palettes, others): (Vec<PathBuf>, Vec<PathBuf>) = paths.into_iter().partition(|path| has_extension(path, &palettes));
        let (folders, files): (Vec<PathBuf>, Vec<PathBuf>) = others.into_iter().partition(|path| disk::is_dir(path));
        folders.into_iter().for_each(|path| self.open_folder(path));
        self.open_files(files);
        // Each would replace the one before.
        if let Some(path) = palettes.last() {
            self.load_palette(path);
        }
        self.offer_extensions(extensions);
    }

    /// Shows that files can be dropped while they are held over the window.
    pub(super) fn paint_drop_hint(&self, ctx: &Context) {
        if !self.takes_drops() || ctx.input(|i| i.raw.hovered_files.is_empty()) {
            return;
        }
        let painter = ctx.layer_painter(LayerId::new(Order::Tooltip, Id::unique("drop hint")));
        let rect = self.canvas_space.shrink(4.0);
        painter.rect_stroke(rect, theme::RADIUS, Stroke::new(2.0, theme::colors().accent), StrokeKind::Inside);
        let text = painter.layout_no_wrap(t!("dropping.drop_to_open").to_owned(), theme::semibold(13.0), theme::colors().on_accent);
        let label = Align2::CENTER_CENTER.anchor_size(rect.center(), text.size());
        painter.rect_filled(label.expand2([12.0, 8.0].into()), theme::RADIUS, theme::colors().accent);
        painter.galley(label.min, text, theme::colors().on_accent);
    }
}
