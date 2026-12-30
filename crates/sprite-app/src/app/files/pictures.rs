//! Small pictures of files that are not from the list.

use std::{
    path::{Path, PathBuf},
    sync::mpsc::{Receiver, channel},
};

use eframe::egui::{Context, Rect, Ui};
use egui_phosphor::regular as icon;

use super::listing::Item;
use crate::{app::App, app::theme, background, widgets::paint_icon};

#[derive(Default)]
pub(super) struct Looked {
    paths: Vec<PathBuf>,
    /// Those that are there.
    items: Vec<Item>,
    /// Finding that out may take a while, such as over a network.
    looking: Option<Receiver<Vec<Item>>>,
}

impl Looked {
    /// They may have changed.
    pub(super) fn forget(&mut self) {
        self.paths.clear();
    }

    fn follow(&mut self, ctx: &Context, paths: &[PathBuf]) {
        if self.paths != paths {
            self.paths = paths.to_vec();
            let (found, looking) = channel();
            self.looking = Some(looking);
            let (ctx, paths) = (ctx.clone(), self.paths.clone());
            background::start(move || {
                let _ = found.send(paths.iter().filter_map(|path| Item::of_file(path)).collect());
                ctx.request_repaint();
            });
        }
        if let Some(items) = self.looking.as_ref().and_then(|looking| looking.try_recv().ok()) {
            self.items = items;
            self.looking = None;
        }
    }
}

impl App {
    /// Has pictures made of the files that are about to be shown.
    pub(in crate::app) fn look_at_files(&mut self, ctx: &Context, paths: &[PathBuf]) {
        self.files.looked.follow(ctx, paths);
    }

    /// The picture of one of them, or an icon as long as there is none.
    pub(in crate::app) fn paint_picture_of(&mut self, ui: &Ui, rect: Rect, path: &Path) {
        let items = std::mem::take(&mut self.files.looked.items);
        match items.iter().find(|item| item.path == path) {
            Some(item) => self.paint_thumb(ui, rect, item),
            None => paint_icon(ui.painter(), rect, icon::FILE_IMAGE, 18.0, theme::colors().muted),
        }
        self.files.looked.items = items;
    }
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use sprite_core::{Sprite, encode_aseprite};

    use super::*;

    #[test]
    fn only_files_that_are_there_have_pictures() {
        let folder = std::env::temp_dir().join(format!("sprite-looked-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let names = ["hero.aseprite", "gone.aseprite", "notes.txt"];
        let paths = names.map(|name| folder.join(name));
        std::fs::write(&paths[0], encode_aseprite(&Sprite::new(8, 8))).unwrap();
        std::fs::write(&paths[2], "x").unwrap();
        let ctx = Context::default();
        let mut app = App::new(&ctx);
        let start = Instant::now();
        loop {
            app.look_at_files(&ctx, &paths);
            app.files.thumbs.update(&ctx);
            if let [item] = &app.files.looked.items[..]
                && app.files.thumbs.get(&ctx, item).is_some()
            {
                assert_eq!(item.path, paths[0]);
                break;
            }
            assert!(start.elapsed() < Duration::from_secs(20));
            std::thread::sleep(Duration::from_millis(5));
        }
        std::fs::remove_dir_all(&folder).unwrap();
    }
}
