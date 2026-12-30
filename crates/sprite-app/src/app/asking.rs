//! Asking the user for files. On computers, everything waits for the answer. In
//! browsers it comes later, so what is to be done with it is kept until then.

use std::path::PathBuf;

use eframe::egui::{Context, Id};

use super::App;
use crate::disk::{self, FileDialog, Wanted};

/// What is done with an answer.
pub(super) type Answer = Box<dyn FnOnce(&mut App)>;

impl App {
    /// Has the user choose files. `then` only comes if that was not cancelled.
    pub(super) fn ask_for_files(&mut self, dialog: FileDialog, wanted: Wanted, then: impl FnOnce(&mut Self, Vec<PathBuf>) + 'static) {
        #[cfg(not(target_arch = "wasm32"))]
        {
            let paths = disk::choose(dialog, wanted);
            if !paths.is_empty() {
                then(self, paths);
            }
        }
        #[cfg(target_arch = "wasm32")]
        disk::choose(dialog, wanted, then);
    }

    /// The same for a single one.
    pub(super) fn ask_for_file(&mut self, dialog: FileDialog, wanted: Wanted, then: impl FnOnce(&mut Self, PathBuf) + 'static) {
        self.ask_for_files(dialog, wanted, |app, paths| {
            if let Some(path) = paths.into_iter().next() {
                then(app, path);
            }
        });
    }

    /// For dialogs of the app, which are out of its hands while they are drawn. `then`
    /// comes once the dialog is back in its place.
    pub(super) fn ask_from_dialog(&mut self, dialog: FileDialog, wanted: Wanted, then: impl FnOnce(&mut Self, Vec<PathBuf>) + 'static) {
        self.ask_for_files(dialog, wanted, |app, paths| {
            app.answers.push(Box::new(|app| then(app, paths)));
            app.ctx.request_repaint();
        });
    }

    /// Goes on with files that may be from an earlier visit, which browsers have to
    /// ask the user for.
    pub(super) fn with_places(&mut self, paths: &[PathBuf], then: impl FnOnce(&mut Self) + 'static) {
        #[cfg(target_arch = "wasm32")]
        if paths.iter().any(|path| disk::is_sleeping(path)) {
            return disk::wake(paths, true, then);
        }
        #[cfg(not(target_arch = "wasm32"))]
        let _ = paths;
        then(self);
    }

    /// Does what waited for answers.
    pub(super) fn follow_answers(&mut self) {
        #[cfg(target_arch = "wasm32")]
        self.follow_disk();
        for answer in std::mem::take(&mut self.answers) {
            answer(self);
        }
    }
}

/// Has the user choose something for a field, which finds it with [`answer_for`].
pub(super) fn ask_for_field(ctx: &Context, field: Id, dialog: FileDialog, wanted: Wanted) {
    let keep = move |ctx: &Context, paths: Vec<PathBuf>| {
        if let Some(path) = paths.into_iter().next() {
            ctx.data_mut(|data| data.insert_temp(field, Answered(path)));
            ctx.request_repaint();
        }
    };
    #[cfg(not(target_arch = "wasm32"))]
    keep(ctx, disk::choose(dialog, wanted));
    #[cfg(target_arch = "wasm32")]
    {
        let ctx = ctx.clone();
        disk::choose(dialog, wanted, move |_, paths| keep(&ctx, paths));
    }
}

#[derive(Clone, Default)]
struct Answered(PathBuf);

/// What was chosen for a field since the last time.
pub(super) fn answer_for(ctx: &Context, field: Id) -> Option<PathBuf> {
    ctx.data_mut(|data| data.remove_temp::<Answered>(field)).map(|answered| answered.0)
}
