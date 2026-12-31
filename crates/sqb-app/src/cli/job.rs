//! Goes through the arguments in order. Options for opening and saving are for
//! all files and images after them.

use std::{
    collections::HashSet,
    io::Write,
    path::{Path, PathBuf},
};

use sqb_core::{Bounds, Document, ImageSeries, Sprite, is_aseprite};

use super::{Failure, options::{Argument, Flag}, sheets::SheetSettings, changing::Colors, listing::Lists};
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
    /// Whether its palette was chosen, rather than just being there.
    pub(super) has_palette: bool,
    /// Its number for scripts, once one has had it.
    pub(super) id: Option<u64>,
}

/// What the options so far say about the files and images that come next.
#[derive(Clone, Default)]
pub(super) struct Settings {
    pub(super) pattern: Option<String>,
    pub(super) ignore_empty: bool,
    /// Files that keep the layers have none that are clipped.
    pub(super) apply_clipping: bool,
    pub(super) one_frame: bool,
    pub(super) overwrite: bool,
    pub(super) crop: Option<Bounds>,
    pub(super) trim: bool,
    pub(super) trim_sprite: bool,
    pub(super) trim_by_grid: bool,
    pub(super) split_layers: bool,
    pub(super) split_tags: bool,
    pub(super) export_tileset: bool,
    pub(super) split_slices: bool,
    pub(super) split_grid: bool,
    pub(super) layers: Vec<String>,
    pub(super) ignored_layers: Vec<String>,
    pub(super) all_layers: bool,
    pub(super) tag: Option<String>,
    pub(super) range: Option<(usize, usize)>,
    pub(super) play_subtags: bool,
    pub(super) slice: Option<String>,
    pub(super) colors: Colors,
    pub(super) lists: Lists,
}

pub(super) struct Job<'a> {
    out: &'a mut dyn Write,
    err: &'a mut dyn Write,
    pub(super) opened: Vec<Opened>,
    /// The real places of all that was read.
    pub(super) sources: HashSet<PathBuf>,
    pub(super) settings: Settings,
    /// Whether there will be a sheet or data about one.
    pub(super) exporting: bool,
    pub(super) sheet: SheetSettings,
    /// Options that were not needed for anything yet.
    waiting: Vec<Flag>,
    verbose: bool,
    pub(super) scripts: super::scripts::Scripts,
    /// Nothing is written then.
    pub(super) preview: bool,
    /// All files that were written, or would be.
    pub(super) written: Vec<PathBuf>,
}

/// The same for all ways to write a path. Files that are not there have none.
pub(super) fn real(path: &Path) -> Option<PathBuf> {
    path.canonicalize().ok()
}

impl<'a> Job<'a> {
    pub(super) fn new(arguments: &[Argument], out: &'a mut dyn Write, err: &'a mut dyn Write) -> Self {
        let has = |flag: Flag| arguments.iter().any(|argument| argument.flag() == Some(flag));
        Self {
            out,
            err,
            opened: Vec::new(),
            sources: HashSet::new(),
            settings: Settings::default(),
            exporting: has(Flag::Sheet) || has(Flag::Data),
            sheet: SheetSettings::new(),
            waiting: Vec::new(),
            verbose: has(Flag::Verbose),
            scripts: Default::default(),
            preview: has(Flag::Preview),
            written: Vec::new(),
        }
    }

    pub(super) fn run(&mut self, arguments: Vec<Argument>) -> Done {
        let shell = arguments.iter().any(|argument| argument.flag() == Some(Flag::Shell));
        for argument in arguments {
            match argument {
                Argument::File(path) => self.open(&path)?,
                Argument::Option(flag, value) => self.follow(flag, &value)?,
            }
        }
        self.finish_sheet()?;
        for flag in std::mem::take(&mut self.waiting) {
            let name = flag.name();
            self.note(&t!("cli.job.option_too_late", name = name));
        }
        if shell { self.shell(std::io::stdin().lock()) } else { Ok(()) }
    }

    pub(super) fn follow(&mut self, flag: Flag, value: &str) -> Done {
        let settings = &mut self.settings;
        match flag {
            Flag::Help | Flag::Version | Flag::Batch | Flag::Preview | Flag::Verbose | Flag::Shell => return Ok(()),
            Flag::Script => return self.script(value),
            Flag::ScriptParam => {
                self.scripts.set(value);
                return Ok(());
            }
            Flag::SaveAs => return self.save_as(value),
            Flag::Scale | Flag::ShrinkTo | Flag::Palette | Flag::ColorMode => {
                match flag {
                    Flag::Scale => self.scale(value)?,
                    Flag::ShrinkTo => self.shrink_to(value)?,
                    Flag::Palette => self.use_palette(value)?,
                    _ => self.color_mode(value)?,
                }
                self.say(&t!("cli.job.followed_option", name = flag.name(), value = value));
                return Ok(());
            }
            Flag::DitheringAlgorithm => settings.colors.algorithm = Colors::algorithm(value)?,
            Flag::DitheringMatrix => settings.colors.matrix = Colors::matrix(value)?,
            Flag::Crop => settings.crop = Some(super::saving::cropped_to(value)?),
            Flag::FilenameFormat => settings.pattern = Some(value.to_owned()),
            Flag::SplitLayers => settings.split_layers = true,
            Flag::SplitTags => settings.split_tags = true,
            Flag::ExportTileset => settings.export_tileset = true,
            Flag::SplitSlices => settings.split_slices = true,
            Flag::SplitGrid => settings.split_grid = true,
            Flag::Layer => settings.layers.push(value.to_owned()),
            Flag::IgnoreLayer => settings.ignored_layers.push(value.to_owned()),
            Flag::AllLayers => settings.all_layers = true,
            Flag::Tag => settings.tag = Some(value.to_owned()),
            Flag::FrameRange => settings.range = Some(super::choosing::range(value)?),
            Flag::PlaySubtags => settings.play_subtags = true,
            Flag::Slice => settings.slice = Some(value.to_owned()),
            Flag::Trim => settings.trim = true,
            Flag::TrimSprite => settings.trim_sprite = true,
            Flag::TrimByGrid => (settings.trim, settings.trim_by_grid) = (true, true),
            Flag::ApplyClipping => settings.apply_clipping = true,
            Flag::IgnoreEmpty => settings.ignore_empty = true,
            Flag::OneFrame => settings.one_frame = true,
            Flag::Overwrite => settings.overwrite = true,
            Flag::ListLayers if !self.exporting => settings.lists.layers = true,
            Flag::ListLayerHierarchy if !self.exporting => settings.lists.hierarchy = true,
            Flag::ListTags if !self.exporting => settings.lists.tags = true,
            Flag::ListSlices if !self.exporting => settings.lists.slices = true,
            _ if !self.exporting => {
                self.note(&t!("cli.job.option_without_sheet", name = flag.name()));
                return Ok(());
            }
            _ => return self.sheet.follow(flag, value),
        }
        // Sheets look at these when everything is done.
        if !flag.is_for_all_saving() || !self.exporting {
            self.waiting.push(flag);
        }
        Ok(())
    }

    /// Something that is worth knowing, but no failure.
    pub(super) fn note(&mut self, text: &str) {
        let _ = writeln!(self.err, "{}: {text}", sqb_core::brand::APP_SLUG);
    }

    pub(super) fn print(&mut self, text: &str) {
        let _ = write!(self.out, "{text}");
    }

    pub(super) fn streams(&mut self) -> (&mut dyn Write, &mut dyn Write) {
        (self.out, self.err)
    }

    /// What has been done, or would be.
    pub(super) fn say(&mut self, text: &str) {
        if self.preview {
            let _ = writeln!(self.out, "{text}");
        } else if self.verbose {
            let _ = writeln!(self.err, "{text}");
        }
    }

    /// These options had something to do.
    pub(super) fn used_settings(&mut self, used: impl Fn(Flag) -> bool) {
        self.waiting.retain(|flag| !used(*flag));
    }

    /// All open sprites, for an option that changes them.
    pub(super) fn all(&mut self, option: &str) -> Done<&mut Vec<Opened>> {
        if self.opened.is_empty() {
            return Err(failure(t!("cli.job.option_before_file", option = option)));
        }
        Ok(&mut self.opened)
    }

    fn open(&mut self, path: &Path) -> Done {
        // It may be a frame of the images before it.
        if real(path).is_some_and(|path| self.sources.contains(&path)) && !self.is_open(path) {
            return Ok(());
        }
        let failed = |path: &Path, error: String| failure(t!("cli.job.not_opened", path = path.display(), error = error));
        let (mut sprite, mut has_palette) = (None, false);
        if !self.settings.one_frame {
            sprite = self.read_series(path)?;
        }
        let sprite = match sprite {
            Some(sprite) => sprite,
            None => {
                let bytes = crate::disk::fs::read(path).map_err(|e| failed(path, e.to_string()))?;
                let (sprite, unsupported) = images::decode(path, &bytes).map_err(|e| failed(path, e))?;
                if !unsupported.is_empty() {
                    let missing = unsupported.join(", ");
                    self.note(&t!("cli.job.unsupported_parts", path = path.display(), missing = missing));
                }
                if !sprite.files_with_tiles().is_empty() {
                    self.note(&t!("cli.job.external_tiles", path = path.display()));
                }
                self.sources.extend(real(path));
                has_palette = is_aseprite(&bytes) || sprite.is_indexed();
                sprite
            }
        };
        let sprite = if self.settings.one_frame { sprite.with_frames(&[0]) } else { sprite };
        let sprite = if self.settings.all_layers { with_all_layers(sprite) } else { sprite };
        self.used_settings(|flag| matches!(flag, Flag::OneFrame | Flag::AllLayers));
        let (width, height, frames) = (sprite.width(), sprite.height(), sprite.frames().len());
        self.say(&t!("cli.job.opened", path = path.display(), width = width, height = height, frames = frames));
        self.opened.push(Opened { path: path.to_owned(), doc: Document::from_sprite(sprite), has_palette, id: None });
        if self.exporting {
            self.add_to_sheet()?;
        }
        self.list();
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
            let failed = |e: String| failure(t!("cli.job.palette_not_opened", file = file.display(), error = e));
            let (image, _) = numbered::read(&file).map_err(failed)?;
            series.add(image).map_err(|e| failed(e.to_string()))?;
            self.sources.extend(real(&file));
        }
        Ok(series.sprite(DURATION))
    }
}

fn with_all_layers(mut sprite: Sprite) -> Sprite {
    (0..sprite.layers().len()).for_each(|layer| sprite.show_layer(layer, true));
    sprite
}
