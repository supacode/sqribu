//! What an export needs, taken from the sprite, and turning that into files. This
//! can take long, so it does not need the window.

use std::{collections::HashSet, path::{Path, PathBuf}};

use sprite_core::{Color, ImageFormat, Progress, Sprite, Stills, WriteOptions, counted};

use super::{App, GifSettings, SheetSettings, gif_bytes, repeat::{Export, Failure, NewFile}, sheet_files, stills::StillSettings};
use crate::app::{outside::Known, slices::on_canvas, writing::Part};

/// All that is needed for writing something.
pub(super) enum Work {
    Gif(Box<(Sprite, GifSettings)>, Option<Color>),
    /// With the name of the sprite's file, and whether data can be replaced.
    Sheet(Box<(Sprite, SheetSettings)>, String, bool),
    /// `tell` is whether to say so if there is no palette.
    Frame { stills: Box<Stills>, settings: StillSettings, frame: usize, tell: bool },
    Frames { stills: Box<Stills>, settings: StillSettings, first: usize, names: Vec<String>, there: HashSet<PathBuf>, tell: bool },
    Slice(Box<Sprite>),
}

/// How it went.
pub(super) enum Ending {
    Done { files: Vec<(PathBuf, Known)>, note: Option<String> },
    Failed(Failure),
    /// After so many images of a series.
    Stopped { written: usize, count: usize },
}

impl App {
    /// Takes what an export needs, and tells about how many pixels it is about.
    pub(super) fn prepare(&self, export: &Export, there: &HashSet<PathBuf>, again: bool) -> Result<(Work, u64), String> {
        let doc = &self.project.doc;
        let pixels = |sprite: &Sprite| u64::from(sprite.width()) * u64::from(sprite.height());
        // Writing a pixel takes longer than putting it onto another.
        let size = |sprite: &Sprite, frames: usize, scale: u32| {
            let each = sprite.layers().len() as u64 + 4 * u64::from(scale).pow(2);
            pixels(sprite) * frames as u64 * each
        };
        Ok(match export {
            Export::Gif(settings, background) => {
                let sprite = self.gif_sprite(settings)?;
                let count = settings.order(&sprite).map_or(0, |order| order.len());
                let size = size(&sprite, count, settings.options.scale);
                (Work::Gif(Box::new((sprite, settings.clone())), *background), size)
            }
            Export::Sheet(settings) => {
                let sprite = match settings.tileset {
                    Some(tileset) => doc.sprite().tiles_as_frames(tileset),
                    None => self.sprite_part(settings.part)?,
                };
                let size = size(&sprite, sprite.frames().len(), 1);
                (Work::Sheet(Box::new((sprite, settings.clone())), self.project.file_name(), again), size)
            }
            Export::Frame(settings, frame) => {
                let tell = !again && settings.format != self.project.stills.format;
                let stills = Box::new(self.stills(settings)?);
                let size = size(doc.sprite(), 1, settings.times());
                (Work::Frame { stills, settings: settings.clone(), frame: *frame, tell }, size)
            }
            Export::Frames(settings) => {
                let names = self.still_names(settings)?;
                let stills = Box::new(self.stills(settings)?);
                let first = settings.frames.range(doc.sprite()).0;
                let size = size(doc.sprite(), names.len(), settings.times());
                (Work::Frames { stills, settings: settings.clone(), first, names, there: there.clone(), tell: !again }, size)
            }
            Export::Slice { slice, frame } => {
                let sprite = doc.sprite();
                let key = sprite.slices()[*slice].key(*frame);
                let region = key.and_then(|key| on_canvas(key.bounds, sprite)).ok_or("Nothing of the slice is on the canvas.")?;
                (Work::Slice(Box::new(sprite.region_as_sprite(*frame, region))), size(sprite, 1, 1))
            }
        })
    }
}

impl Work {
    pub(super) fn run(self, place: &Path, progress: &Progress) -> Ending {
        if let Self::Frames { .. } = self {
            return self.series(place);
        }
        let mut note = None;
        let files = self.contents(place, &mut note);
        // If it was stopped, that is not all.
        let stopped = || progress.is_stopped();
        if stopped() {
            return Ending::Stopped { written: 0, count: 0 };
        }
        let written = files.and_then(|files| {
            // All of them are complete before the first one is replaced.
            let mut parts = Vec::new();
            for (path, bytes) in files {
                let known = Known::new(&bytes);
                let part = Part::new(&path, bytes).map_err(|e| (path.clone(), e.to_string()))?;
                parts.push((path, known, part));
            }
            if stopped() {
                return Ok(None);
            }
            let mut files = Vec::new();
            for (path, known, part) in parts {
                part.finish(true).map_err(|e| (path.clone(), e.to_string()))?;
                files.push((path, known));
            }
            Ok(Some(files))
        });
        match written {
            Ok(Some(files)) => Ending::Done { files, note },
            Ok(None) => Ending::Stopped { written: 0, count: 0 },
            Err(failure) => Ending::Failed(failure),
        }
    }

    /// The files of everything but a series, which could be too much at once.
    fn contents(self, place: &Path, note: &mut Option<String>) -> Result<Vec<NewFile>, Failure> {
        let failed = |error: String| (place.to_owned(), error);
        let bytes = match self {
            Self::Sheet(about, file, asked) => return sheet_files(&about.0, &file, place, &about.1, asked),
            Self::Gif(about, background) => gif_bytes(&about.0, &about.1, background).map_err(failed)?,
            Self::Frame { stills, settings, frame, tell } => {
                let file = stills.file(frame, settings.scale, settings.format).map_err(|e| failed(e.to_string()))?;
                if tell && file.lost_palette {
                    *note = Some(format!("{} was exported without the palette, which did not fit in that format.", place.display()));
                }
                return Ok([(place.to_owned(), file.bytes)].into_iter().chain(settings.page(place)).collect());
            }
            Self::Slice(sprite) => ImageFormat::Png.export(&sprite, &WriteOptions::default()).map_err(|e| failed(e.to_string()))?,
            Self::Frames { .. } => return Ok(Vec::new()),
        };
        Ok(vec![(place.to_owned(), bytes)])
    }

    /// Writes one image after the other, as all of them together can be large.
    /// Replaces only the files that are known to be there.
    fn series(self, folder: &Path) -> Ending {
        let Self::Frames { stills, settings, first, names, there, tell } = self else {
            return Ending::Done { files: Vec::new(), note: None };
        };
        let write = |path: &Path, bytes: Vec<u8>| {
            Part::new(path, bytes).and_then(|part| part.finish(there.contains(path))).map_err(|e| e.to_string())
        };
        let (mut plain, mut noted) = (0, !tell);
        let mut files = Vec::new();
        let mut written = 0;
        for (index, name) in counted(names.iter().enumerate(), 0.0..1.0) {
            let path = folder.join(name);
            // This only counts whole images.
            let file = Progress::default().watch(|| stills.file(first + index, settings.scale, settings.format));
            let done = file.map_err(|e| e.to_string()).and_then(|file| {
                let known = Known::new(&file.bytes);
                write(&path, file.bytes)?;
                if let Some((page, bytes)) = settings.page(&path) {
                    let known = Known::new(&bytes);
                    write(&page, bytes)?;
                    files.push((page, known));
                }
                Ok((known, file.lost_palette))
            });
            match done {
                Ok((known, lost)) => {
                    plain += usize::from(lost);
                    // The dialog has shown the first one, and told about it.
                    noted |= index == 0 && lost;
                    files.push((path, known));
                    written += 1;
                }
                Err(e) => {
                    let done = format!("{index} of {} images were exported before that.", names.len());
                    return Ending::Failed((path, format!("{e}\n\n{done}")));
                }
            }
        }
        if written < names.len() {
            return Ending::Stopped { written, count: names.len() };
        }
        let note = (plain > 0 && !noted).then(|| {
            format!(
                "{plain} of {} images were exported without the palette, which did not fit in that format or has not all of their colors.",
                names.len(),
            )
        });
        Ending::Done { files, note }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::App;
    use eframe::egui::Context;

    #[test]
    fn stopped_and_failed_exports_leave_files_alone() {
        let folder = std::env::temp_dir().join(format!("sprite-stopped-exports-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let mut app = App::new(&Context::default());
        app.project.doc.add_frame(false);
        let names = || std::fs::read_dir(&folder).unwrap().count();
        let gif = folder.join("a.gif");
        std::fs::write(&gif, "mine").unwrap();
        let export = || Export::Gif(GifSettings::default(), None);
        let run = |app: &App, export: &Export, place: &Path, progress: &Progress| {
            let work = app.prepare(export, &HashSet::new(), false).unwrap().0;
            progress.watch(|| work.run(place, progress))
        };

        let stopped = Progress::default();
        stopped.stop();
        assert!(matches!(run(&app, &export(), &gif, &stopped), Ending::Stopped { .. }));
        let series = Export::Frames(StillSettings::default());
        assert!(matches!(run(&app, &series, &folder, &stopped), Ending::Stopped { written: 0, count: 2 }));
        assert_eq!((std::fs::read(&gif).unwrap(), names()), (b"mine".to_vec(), 1));

        // The data can't be written, so the image stays as it was too.
        let image = folder.join("b.png");
        std::fs::write(&image, "mine").unwrap();
        std::fs::create_dir(folder.join("b.json")).unwrap();
        let sheet = SheetSettings { data: Some(sprite_core::SheetData::Hash), ..SheetSettings::default() };
        assert!(matches!(run(&app, &Export::Sheet(sheet), &image, &Progress::default()), Ending::Failed(_)));
        assert_eq!((std::fs::read(&image).unwrap(), names()), (b"mine".to_vec(), 3));

        assert!(matches!(run(&app, &export(), &gif, &Progress::default()), Ending::Done { .. }));
        assert!(std::fs::read(&gif).unwrap().starts_with(b"GIF89a"));
        assert_eq!(names(), 3);
        std::fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn slices_and_sheets_keep_the_color_profile() {
        let folder = std::env::temp_dir().join(format!("sprite-profile-exports-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let mut app = App::new(&Context::default());
        let profile = sprite_core::ColorProfile::well_known().remove(0);
        app.project.doc.stamp(0, 0, 1, [200, 40, 30, 255]);
        app.project.doc.assign_color_profile(&profile);
        app.project.doc.add_slice(sprite_core::Bounds { x: 0, y: 0, width: 4, height: 4 });
        for (name, export) in [
            ("slice.png", Export::Slice { slice: 0, frame: 0 }),
            ("sheet.png", Export::Sheet(SheetSettings::default())),
            ("frame.png", Export::Frame(StillSettings::default(), 0)),
        ] {
            let path = folder.join(name);
            let work = app.prepare(&export, &HashSet::new(), false).unwrap().0;
            assert!(matches!(work.run(&path, &Progress::default()), Ending::Done { .. }), "{name}");
            let sprite = sprite_core::decode_still(&std::fs::read(&path).unwrap(), "png").unwrap();
            assert_eq!(sprite.color_profile(), &profile, "{name}");
            assert_eq!(sprite.flatten(0).get(0, 0), Some([200, 40, 30, 255]), "{name}");
        }
        std::fs::remove_dir_all(&folder).unwrap();
    }
}
