//! Opening images with numbers in their names as an animation.

use std::path::{Path, PathBuf};

use eframe::egui::{DragValue, Ui};
use sqb_core::{ImageFormat, ImageSeries, Loaded, Sprite, numbered_series, series_title};

use super::{App, Dialog, dialog_fields, enter_pressed, images, settings::Series, theme};
use crate::disk;
use crate::widgets::primary_button;

/// How long a frame can show, in milliseconds.
const DURATIONS: std::ops::RangeInclusive<u16> = 1..=u16::MAX;

/// An image that was opened, with those that its number goes on to.
pub(super) struct Numbered {
    /// Those that were chosen, to open them on their own.
    chosen: Vec<PathBuf>,
    /// All of them with their numbers, which have no gaps.
    files: Vec<(u32, PathBuf)>,
    from: u32,
    to: u32,
    duration: u16,
}

/// The images that go on from this one, with itself. `None` if there are no
/// others, or if it is animated on its own.
pub(crate) fn series_of(path: &Path) -> Option<Vec<(u32, PathBuf)>> {
    let format = images::format(path).filter(|_| disk::is_file(path))?;
    let (name, folder) = (path.file_name()?.to_str()?, path.parent()?);
    let here = if folder.as_os_str().is_empty() { Path::new(".") } else { folder };
    let names = disk::fs::read_dir(here).ok()?.filter_map(|entry| entry.ok()?.file_name().into_string().ok());
    let names: Vec<String> = names.collect();
    let series = numbered_series(name, names.iter().map(String::as_str));
    if series.len() < 2 {
        return None;
    }
    let may_move = matches!(format, ImageFormat::Png | ImageFormat::Apng | ImageFormat::Gif | ImageFormat::WebP | ImageFormat::Ico | ImageFormat::Flic);
    if may_move && read(path).is_ok_and(|(sprite, _)| sprite.frames().len() > 1) {
        return None;
    }
    Some(series.into_iter().map(|(number, name)| (number, folder.join(name))).collect())
}

fn load(path: &Path) -> Result<Loaded, String> {
    let bytes = disk::fs::read(path).map_err(|e| e.to_string())?;
    Ok(images::decode_other(path, &bytes)?.1)
}

pub(crate) fn read(path: &Path) -> Result<(Sprite, Vec<&'static str>), String> {
    load(path).map(|loaded| (loaded.sprite, loaded.unsupported))
}

impl App {
    /// Opens files that were chosen just now. For images with numbers it asks
    /// first whether they are an animation, once for all of the same series.
    pub fn open_files(&mut self, paths: Vec<PathBuf>) {
        let mut waiting: Vec<Numbered> = Vec::new();
        for path in paths {
            let known = waiting.iter_mut().find_map(|images| {
                let number = images.files.iter().find(|(_, file)| *file == path)?.0;
                Some((images, number))
            });
            if let Some((images, number)) = known {
                if images.chosen.len() == 1 {
                    // With several, it is about those.
                    (images.from, images.to) = (images.own_number(), images.own_number());
                }
                images.chosen.push(path);
                (images.from, images.to) = (images.from.min(number), images.to.max(number));
                continue;
            }
            match series_of(&path).filter(|_| self.tab_of(&path).is_none()) {
                Some(files) => {
                    let (from, to) = (files[0].0, files[files.len() - 1].0);
                    waiting.push(Numbered { chosen: vec![path], files, from, to, duration: 100 });
                }
                None => self.open_later(path, false),
            }
        }
        match self.options.series {
            Series::Ask => {}
            Series::Always => return waiting.iter().for_each(|images| self.open_animation(images)),
            Series::Never => {
                let alone = waiting.into_iter().flat_map(|images| images.chosen);
                return alone.for_each(|path| self.open_later(path, false));
            }
        }
        waiting.reverse();
        self.numbered.splice(0..0, waiting);
    }

    /// Asks about the next one, once nothing else is in the way.
    pub(super) fn ask_about_numbered(&mut self) {
        if self.dialog.is_none() {
            self.dialog = self.numbered.pop().map(Dialog::Numbered);
        }
    }

    pub(super) fn numbered_dialog(&mut self, ui: &mut Ui, images: &mut Numbered) -> bool {
        let enter = enter_pressed(ui.ctx());
        ui.heading(t!("numbered_images.title"));
        ui.add_space(8.0);
        let (first, last) = (images.files[0].0, images.files[images.files.len() - 1].0);
        ui.label(images.summary());
        ui.add_space(8.0);
        // Neither can go past the other.
        let from = DragValue::new(&mut images.from).range(first..=images.to).speed(0.1);
        dialog_fields(ui, [(t!("numbered_images.from_number"), from), (t!("numbered_images.to_number"), DragValue::new(&mut images.to).range(first..=last).speed(0.1))]);
        images.to = images.to.max(images.from);
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            let label = ui.colored_label(theme::colors().muted, t!("numbered_images.frame_duration")).id;
            let field = DragValue::new(&mut images.duration).range(DURATIONS).suffix(" ms");
            ui.add_sized([80.0, 28.0], field).labelled_by(label);
        });
        ui.add_space(12.0);
        let (mut animate, mut alone, mut cancel) = (enter, false, false);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            animate |= primary_button(ui, t!("numbered_images.open_animation")).clicked();
            let label = if images.chosen.len() == 1 { t!("numbered_images.open_one") } else { t!("numbered_images.open_separately") };
            alone = ui.button(label).clicked();
            cancel = ui.button(t!("common.cancel")).clicked();
        });
        if alone {
            std::mem::take(&mut images.chosen).into_iter().for_each(|path| self.open_later(path, false));
        } else if animate && !cancel {
            self.open_animation(images);
        }
        alone || animate || cancel
    }

    /// Opens a file with all images that go on from it, without asking.
    pub(super) fn open_series(&mut self, path: PathBuf) {
        let files = series_of(&path).filter(|_| self.tab_of(&path).is_none());
        let Some(files) = files else {
            return self.open(path);
        };
        let to = files[files.len() - 1].0;
        let mut images = Numbered { chosen: vec![path], files, from: 0, to, duration: 100 };
        images.from = images.own_number();
        if images.from == to { self.open(images.chosen.remove(0)) } else { self.open_animation(&images) }
    }

    fn open_animation(&mut self, images: &Numbered) {
        let mut series = ImageSeries::default();
        let mut has_profile = false;
        let mut missing: Vec<&str> = Vec::new();
        for (_, path) in images.range() {
            let added = load(path).and_then(|loaded| {
                let Loaded { sprite, unsupported, has_profile: has } = loaded;
                has_profile |= has;
                missing.extend(unsupported);
                series.add(sprite).map_err(|e| e.to_string())
            });
            if let Err(e) = added {
                return self.fail(key!("could_not.open"), path, &e);
            }
        }
        let Some(mut sprite) = series.sprite(images.duration) else {
            return;
        };
        let (asks, problem) = self.colors.settle(&mut sprite, has_profile);
        let opened = &images.chosen[0];
        self.recent.add_file(opened);
        let name = self.free_name(&series_title(&opened.file_name().unwrap_or_default().to_string_lossy()));
        self.add_unsaved(sprite, Some(name));
        if asks {
            self.ask_about_profile(has_profile);
        }
        if let Some(problem) = problem {
            self.message(problem);
        }
        if !missing.is_empty() {
            missing.sort_unstable();
            missing.dedup();
            self.message(t!("numbered_images.missing_parts", missing = missing.join(", ")));
        }
    }
}

impl Numbered {
    /// Of the image that was chosen first.
    fn own_number(&self) -> u32 {
        let own = self.files.iter().find(|(_, file)| *file == self.chosen[0]);
        own.map_or(self.from, |(number, _)| *number)
    }

    /// Those that become frames.
    fn range(&self) -> impl Iterator<Item = &(u32, PathBuf)> {
        self.files.iter().filter(|(number, _)| (self.from..=self.to).contains(number))
    }

    fn summary(&self) -> String {
        let name = |path: &Path| path.file_name().unwrap_or_default().to_string_lossy().into_owned();
        let mut names = self.range().map(|(_, path)| name(path));
        let (first, count) = (names.next().unwrap_or_default(), self.to - self.from + 1);
        match names.last() {
            Some(last) => t!("numbered_images.count_and_range", count = count, first = first, last = last),
            None => t!("numbered_images.one_image", first = first),
        }
    }
}
