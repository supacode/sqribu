//! Scripts for the command line, which has no window. It lends its sprites to an app
//! of their own while a script runs.

use std::{mem, path::{Path, PathBuf}};

use eframe::egui::Context;
use sprite_core::Document;

use super::{App, Ink, scripts::Line};
use crate::disk;

/// A sprite of the command line.
pub(crate) struct Lent {
    pub(crate) path: PathBuf,
    pub(crate) doc: Document,
    /// Its number in the app, once a script has had it.
    pub(crate) id: Option<u64>,
    /// Where it was in the list before a script, unless that has made it.
    pub(crate) place: Option<usize>,
}

/// What a script ended with.
pub(crate) enum Ended {
    /// The number that it returned, or 0.
    Returned(i64),
    /// The error was printed.
    Failed,
}

impl App {
    /// An app without a window, whose scripts share what is global.
    pub(crate) fn without_window() -> Self {
        let mut app = Self::new(&Context::default());
        app.scripts.headless = true;
        // Nobody has chosen any.
        app.primary = Ink { color: [255; 4], index: None };
        app.secondary = Ink { color: [0, 0, 0, 255], index: None };
        app
    }

    /// Runs a script on sprites, the last of which is the active one. Those that it
    /// closes are gone afterwards, and new ones come before the others.
    pub(crate) fn run_script_on(
        &mut self,
        path: &Path,
        parameters: &[(String, String)],
        sprites: &mut Vec<Lent>,
        print: &mut dyn FnMut(&str, bool),
    ) -> Result<Ended, String> {
        let source = disk::fs::read(path).map_err(|e| e.to_string())?;
        self.scripts.failed = false;
        self.scripts.result = 0;
        let places = self.take_sprites(sprites);
        self.run_script(t!("batch.script"), &String::from_utf8_lossy(&source), &format!("@{}", path.display()), parameters);
        self.finish_and_print(print);
        self.give_back(&places, sprites);
        Ok(if self.scripts.failed { Ended::Failed } else { Ended::Returned(self.scripts.result) })
    }

    /// The same with a line that was typed. Returns whether it asked to end.
    pub(crate) fn run_line_on(&mut self, line: &str, sprites: &mut Vec<Lent>, print: &mut dyn FnMut(&str, bool)) -> bool {
        let places = self.take_sprites(sprites);
        self.run_line(line, true);
        self.finish_and_print(print);
        self.give_back(&places, sprites);
        self.scripts.ends
    }

    fn finish_and_print(&mut self, print: &mut dyn FnMut(&str, bool)) {
        let mut going = true;
        while going {
            going = self.go_on_without_window();
            for Line { text, is_error } in self.scripts.lines.drain(..) {
                print(&text, is_error);
            }
        }
    }

    fn take_sprites(&mut self, sprites: &mut Vec<Lent>) -> Vec<(u64, usize)> {
        let mut places = Vec::new();
        for (place, Lent { path, doc, id, .. }) in sprites.drain(..).enumerate() {
            let known = id.and_then(|id| self.project_with(id));
            if let Some(project) = known {
                (project.doc, project.path) = (doc, Some(path));
                places.push((project.id(), place));
            } else {
                self.add_project(doc.sprite().clone(), Some(path), None);
                self.project.doc = doc;
                places.push((self.project.id(), place));
            }
        }
        if let Some((id, _)) = places.last() {
            let last = (0..self.project_count()).find(|index| self.project_at(*index).id() == *id);
            last.into_iter().for_each(|index| self.select_project(index));
        }
        places
    }

    fn give_back(&mut self, places: &[(u64, usize)], sprites: &mut Vec<Lent>) {
        let ids: Vec<u64> = (0..self.project_count()).map(|index| self.project_at(index).id()).collect();
        for id in ids {
            let Some(project) = self.project_with(id).filter(|project| !project.is_unused()) else {
                continue;
            };
            let path = project.path.clone().unwrap_or_else(|| project.file_name().into());
            let doc = mem::replace(&mut project.doc, Document::new(1, 1));
            let place = places.iter().find(|(other, _)| *other == id).map(|(_, place)| *place);
            sprites.push(Lent { path, doc, id: Some(id), place });
        }
        // Without one comes first.
        sprites.sort_by_key(|sprite| sprite.place);
    }
}
