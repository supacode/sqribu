//! Goes through the arguments in order. Options for opening and saving are for
//! all files and images after them.

use std::{
    collections::HashSet,
    io::Write,
    path::{Path, PathBuf},
};

use sprite_core::{Document, ImageSeries, Sprite};

use super::{Failure, options::{Argument, Flag}};
use crate::app::{images, numbered};

pub(super) type Done<T = ()> = Result<T, Failure>;

/// How long each image shows that has become a frame, in milliseconds.
const DURATION: u16 = 100;

pub(super) fn failure(text: impl Into<String>) -> Failure {
    Failure::Other(text.into())
}

/// An open file.
pub(super) struct Opened {
    pub(super) path: PathBuf,
    pub(super) doc: Document,
}

/// What the options so far say about the files and images that come next.
#[derive(Clone, Default)]
pub(super) struct Settings {
    pub(super) pattern: Option<String>,
    pub(super) ignore_empty: bool,
    pub(super) one_frame: bool,
    pub(super) overwrite: bool,
}

pub(super) struct Job<'a> {
    pub(super) err: &'a mut dyn Write,
    pub(super) opened: Vec<Opened>,
    /// The real places of all that was read.
    pub(super) sources: HashSet<PathBuf>,
    pub(super) settings: Settings,
    /// Options that were not needed for anything yet.
    waiting: Vec<&'static str>,
    verbose: bool,
}

/// The same for all ways to write a path. Files that are not there have none.
pub(super) fn real(path: &Path) -> Option<PathBuf> {
    path.canonicalize().ok()
}

impl<'a> Job<'a> {
    pub(super) fn new(arguments: &[Argument], err: &'a mut dyn Write) -> Self {
        let has = |flag: Flag| arguments.iter().any(|argument| argument.flag() == Some(flag));
        Self {
            err,
            opened: Vec::new(),
            sources: HashSet::new(),
            settings: Settings::default(),
            waiting: Vec::new(),
            verbose: has(Flag::Verbose),
        }
    }

    pub(super) fn run(&mut self, arguments: Vec<Argument>) -> Done {
        for argument in arguments {
            match argument {
                Argument::File(path) => self.open(&path)?,
                Argument::Option(flag, value) => self.follow(flag, &value)?,
            }
        }
        for name in std::mem::take(&mut self.waiting) {
            self.note(&format!("--{name} changed nothing, as it has to come before what it is for."));
        }
        Ok(())
    }

    fn follow(&mut self, flag: Flag, value: &str) -> Done {
        let settings = &mut self.settings;
        match flag {
            Flag::Help | Flag::Version | Flag::Batch | Flag::Verbose => return Ok(()),
            Flag::SaveAs => return self.save_as(value),
            Flag::Scale => return self.scale(value),
            Flag::FilenameFormat => settings.pattern = Some(value.to_owned()),
            Flag::IgnoreEmpty => settings.ignore_empty = true,
            Flag::OneFrame => settings.one_frame = true,
            Flag::Overwrite => settings.overwrite = true,
        }
        self.waiting.push(flag.name());
        Ok(())
    }

    /// Something that is worth knowing, but no failure.
    pub(super) fn note(&mut self, text: &str) {
        let _ = writeln!(self.err, "{}: {text}", sprite_core::brand::APP_SLUG);
    }

    pub(super) fn say(&mut self, text: &str) {
        if self.verbose {
            let _ = writeln!(self.err, "{text}");
        }
    }

    /// The options so far had something to do.
    pub(super) fn used_settings(&mut self) {
        self.waiting.clear();
    }

    /// All open sprites, for an option that changes them.
    pub(super) fn all(&mut self, option: &str) -> Done<&mut Vec<Opened>> {
        if self.opened.is_empty() {
            return Err(failure(format!("--{option} has to come after a file.")));
        }
        Ok(&mut self.opened)
    }

    fn open(&mut self, path: &Path) -> Done {
        // It may be a frame of the images before it.
        if real(path).is_some_and(|path| self.sources.contains(&path)) && !self.is_open(path) {
            return Ok(());
        }
        let failed = |path: &Path, error: String| failure(format!("Could not open {}: {error}", path.display()));
        let mut sprite = None;
        if !self.settings.one_frame {
            sprite = self.read_series(path)?;
        }
        let sprite = match sprite {
            Some(sprite) => sprite,
            None => {
                let bytes = std::fs::read(path).map_err(|e| failed(path, e.to_string()))?;
                let (sprite, unsupported) = images::decode(path, &bytes).map_err(|e| failed(path, e))?;
                if !unsupported.is_empty() {
                    let missing = unsupported.join(", ");
                    self.note(&format!("{} has something that can't be kept: {missing}.", path.display()));
                }
                self.sources.extend(real(path));
                sprite
            }
        };
        let sprite = if self.settings.one_frame { sprite.with_frames(&[0]) } else { sprite };
        let (width, height, frames) = (sprite.width(), sprite.height(), sprite.frames().len());
        self.say(&format!("Opened {}: {width} × {height}, frames: {frames}", path.display()));
        self.opened.push(Opened { path: path.to_owned(), doc: Document::from_sprite(sprite) });
        Ok(())
    }

    /// Whether the file was opened as such, rather than for a frame.
    fn is_open(&self, path: &Path) -> bool {
        self.opened.iter().any(|open| real(&open.path) == real(path))
    }

    /// Images whose numbers go on from that of the first one are an animation.
    fn read_series(&mut self, path: &Path) -> Done<Option<Sprite>> {
        let Some(files) = numbered::series_of(path) else {
            return Ok(None);
        };
        let mut series = ImageSeries::default();
        let files: Vec<PathBuf> = files.into_iter().map(|(_, file)| file).skip_while(|file| file != path).collect();
        if files.len() < 2 {
            return Ok(None);
        }
        for file in files {
            let failed = |e: String| failure(format!("Could not open {}: {e}", file.display()));
            let (image, _) = numbered::read(&file).map_err(failed)?;
            series.add(image).map_err(|e| failed(e.to_string()))?;
            self.sources.extend(real(&file));
        }
        Ok(series.sprite(DURATION))
    }
}
