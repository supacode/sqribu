//! Which options there are, and taking the arguments apart.

use std::{ffi::OsString, path::PathBuf};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Flag {
    Help,
    Version,
    Batch,
    Preview,
    Verbose,
    SaveAs,
    FilenameFormat,
    IgnoreEmpty,
    OneFrame,
    Overwrite,
    Scale,
    ShrinkTo,
    Crop,
    Palette,
    ColorMode,
    DitheringAlgorithm,
    DitheringMatrix,
    Sheet,
    Data,
    Format,
    SheetType,
    SheetPack,
    SheetWidth,
    SheetHeight,
    SheetColumns,
    SheetRows,
    SplitLayers,
    SplitTags,
    ExportTileset,
    SplitSlices,
    SplitGrid,
    Layer,
    IgnoreLayer,
    AllLayers,
    Tag,
    PlaySubtags,
    FrameRange,
    Slice,
    MergeDuplicates,
    BorderPadding,
    ShapePadding,
    InnerPadding,
    Trim,
    TrimSprite,
    TrimByGrid,
    Extrude,
    PowerOfTwoSize,
    TagnameFormat,
    ListTags,
    ListLayers,
    ListLayerHierarchy,
    ListSlices,
    Script,
    ScriptParam,
    Shell,
}

/// What there is to say about an option.
pub(super) struct Description {
    flag: Flag,
    pub(super) name: &'static str,
    pub(super) short: Option<char>,
    /// What its value is called. Empty if it has none.
    pub(super) value: &'static str,
    pub(super) help: &'static str,
    /// The title above it, if it is the first of its kind.
    pub(super) section: &'static str,
}

const fn option(flag: Flag, name: &'static str, value: &'static str, help: &'static str) -> Description {
    Description { flag, name, short: None, value, help, section: "" }
}

const fn short(letter: char, option: Description) -> Description {
    Description { short: Some(letter), ..option }
}

const fn section(section: &'static str, option: Description) -> Description {
    Description { section, ..option }
}

pub(super) const OPTIONS: &[Description] = &[
    section("General", short('?', option(Flag::Help, "help", "", "Show this and exit"))),
    option(Flag::Version, "version", "", "Show the version and exit"),
    short('b', option(Flag::Batch, "batch", "", "Do what the other options say, without a window")),
    short('p', option(Flag::Preview, "preview", "", "Say what --batch would do, but write nothing")),
    short('v', option(Flag::Verbose, "verbose", "", "Say what is being done")),
    section("Opening, before the files it is for", option(Flag::OneFrame, "oneframe", "", "Read only the first frame")),
    option(Flag::AllLayers, "all-layers", "", "Show all layers, also hidden ones"),
    section("Choosing, before --save-as, or before the files\nif it is for a sheet", option(Flag::Layer, "layer", "<name>",
        "Take only this layer or group. Can be given several\ntimes, and be a path such as arm/hand or arm/*")),
    option(Flag::IgnoreLayer, "ignore-layer", "<name>", "Leave out a layer or group"),
    option(Flag::Tag, "tag", "<name>", "Take only the frames of a tag"),
    option(Flag::FrameRange, "frame-range", "<from>,<to>", "Take only these frames, counted from 0 or from the\nstart of the --tag"),
    option(Flag::PlaySubtags, "play-subtags", "", "Take the frames in the order that tags play them"),
    option(Flag::Slice, "slice", "<name>", "Save only what is in a slice"),
    option(Flag::SplitLayers, "split-layers", "", "Take each visible layer on its own"),
    option(Flag::SplitTags, "split-tags", "", "Take each tag on its own"),
    option(Flag::ExportTileset, "export-tileset", "", "Take the tiles of visible tilemaps, for sheets"),
    option(Flag::SplitGrid, "split-grid", "", "Take each cell of the grid on its own, for sheets"),
    option(Flag::SplitSlices, "split-slices", "", "Save each slice on its own"),
    section("Saving, after the files", option(Flag::SaveAs, "save-as", "<file>",
        "Save the last file, or all with a pattern such as\n{title}_{frame1}.png. With {layer}, {group}, {tag}\nor {slice}, each of them is saved on its own")),
    option(Flag::FilenameFormat, "filename-format", "<pattern>",
        "Names of images. Can have {path}, {title}, {name},\n{extension}, {frame}, {tagframe} and {duration}.\n{frame001} counts from 1 with three digits"),
    option(Flag::IgnoreEmpty, "ignore-empty", "", "Leave out empty frames"),
    option(Flag::Crop, "crop", "<x>,<y>,<width>,<height>", "Save only a part, but not in sheets"),
    option(Flag::Trim, "trim", "", "Cut off the empty borders"),
    option(Flag::TrimSprite, "trim-sprite", "", "The same, but alike for all frames of a sprite"),
    option(Flag::TrimByGrid, "trim-by-grid", "", "Cut off only whole cells of the grid"),
    option(Flag::Overwrite, "overwrite", "", "Allow patterns to replace the opened files"),
    section("Changing the opened sprites", option(Flag::Scale, "scale", "<factor>", "Resize them, such as 2 or 0.5")),
    option(Flag::ShrinkTo, "shrink-to", "<width>,<height>", "Make those smaller that are larger than this"),
    option(Flag::Palette, "palette", "<file>", "Give the last file another palette"),
    option(Flag::DitheringAlgorithm, "dithering-algorithm", "<name>", "For --color-mode after it: none, ordered, old\nor error-diffusion"),
    option(Flag::DitheringMatrix, "dithering-matrix", "<name>", "For ordered and old: bayer2x2, bayer4x4,\nbayer8x8 or an image file"),
    option(Flag::ColorMode, "color-mode", "<mode>", "Convert them to rgb, grayscale or indexed"),
    section("Sprite sheets, of all files", option(Flag::Sheet, "sheet", "<file>", "Put all frames in one image")),
    option(Flag::Data, "data", "<file>", "Say where each frame is. Printed if there is\nonly a --sheet"),
    option(Flag::Format, "format", "<format>", "Of the data: json-hash or json-array"),
    option(Flag::SheetType, "sheet-type", "<type>", "rows, columns, horizontal, vertical or packed"),
    option(Flag::SheetPack, "sheet-pack", "", "The same as --sheet-type packed"),
    option(Flag::SheetWidth, "sheet-width", "<pixels>", "How wide the sheet is"),
    option(Flag::SheetHeight, "sheet-height", "<pixels>", "How high the sheet is"),
    option(Flag::SheetColumns, "sheet-columns", "<number>", "Frames in each row"),
    option(Flag::SheetRows, "sheet-rows", "<number>", "Frames in each column, for --sheet-type columns"),
    option(Flag::BorderPadding, "border-padding", "<pixels>", "Space around all frames"),
    option(Flag::ShapePadding, "shape-padding", "<pixels>", "Space between frames"),
    option(Flag::InnerPadding, "inner-padding", "<pixels>", "Space inside of each frame"),
    option(Flag::Extrude, "extrude", "", "Repeat the outermost pixels of each frame"),
    option(Flag::MergeDuplicates, "merge-duplicates", "", "Let equal frames share their place"),
    option(Flag::PowerOfTwoSize, "power-of-two-size", "", "Round the size up, such as to 256 × 512"),
    option(Flag::TagnameFormat, "tagname-format", "<pattern>", "Names of tags in the data, such as {title}-{tag}"),
    section("Lists, before the files, or in the data of a sheet", option(Flag::ListTags, "list-tags", "", "List the tags")),
    option(Flag::ListLayers, "list-layers", "", "List the visible layers"),
    option(Flag::ListLayerHierarchy, "list-layer-hierarchy", "", "List them with the groups they are in"),
    option(Flag::ListSlices, "list-slices", "", "List the slices"),
    section("Scripts, for the files before them", option(Flag::Script, "script", "<file>", "Run a script in Lua")),
    option(Flag::ScriptParam, "script-param", "<name>=<value>", "Give the scripts after it something in app.params"),
    option(Flag::Shell, "shell", "", "Run Lua line by line from the standard input,\nafter everything else"),
];

/// Other names of options.
const ALIASES: [(&str, &str); 3] = [("h", "help"), ("import-layer", "layer"), ("frame-tag", "tag")];

/// Those that some may be used to, but do not work here, and why.
const UNSUPPORTED: [(&[&str], &str); 2] = [
    (&["debug"], "Use --verbose to see what is being done."),
    (&["noinapp", "disable-wintab"], "Leave it out."),
];

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Argument {
    File(PathBuf),
    /// The value is empty for those without one.
    Option(Flag, String),
}

impl Flag {
    pub(super) fn name(self) -> &'static str {
        OPTIONS.iter().find(|option| option.flag == self).map_or("", |option| option.name)
    }

    /// Whether `--save-as` goes by it.
    pub(super) fn is_for_saving(self) -> bool {
        let chooses = matches!(
            self,
            Self::Layer | Self::IgnoreLayer | Self::Tag | Self::FrameRange | Self::PlaySubtags | Self::Slice
        );
        let splits = matches!(self, Self::SplitLayers | Self::SplitTags | Self::SplitSlices);
        chooses || splits || matches!(self, Self::Crop) || self.is_for_all_saving()
    }

    /// Whether a sheet goes by it too, no matter where it is.
    pub(super) fn is_for_all_saving(self) -> bool {
        matches!(
            self,
            Self::Trim | Self::TrimSprite | Self::TrimByGrid | Self::IgnoreEmpty | Self::FilenameFormat | Self::Overwrite
        )
    }
}

impl Argument {
    pub(super) fn flag(&self) -> Option<Flag> {
        match self {
            Self::File(_) => None,
            Self::Option(flag, _) => Some(*flag),
        }
    }
}

/// Everything in the order it was given, as that matters. Options can start with
/// one or two dashes, and have their value behind a space or a `=`.
pub(super) fn parse(arguments: impl IntoIterator<Item = OsString>) -> Result<Vec<Argument>, String> {
    let mut arguments = arguments.into_iter();
    let mut found = Vec::new();
    let mut only_files = false;
    while let Some(argument) = arguments.next() {
        let text = argument.to_str().unwrap_or_default();
        // macOS may add a number for the process of its own accord.
        if text.starts_with("-psn_") {
            continue;
        }
        let Some(rest) = text.strip_prefix('-').filter(|rest| !only_files && !rest.is_empty()) else {
            found.push(Argument::File(argument.into()));
            continue;
        };
        if rest == "-" {
            only_files = true;
            continue;
        }
        let name = rest.strip_prefix('-').unwrap_or(rest);
        let (name, value) = name.split_once('=').map_or((name, None), |(name, value)| (name, Some(value.to_owned())));
        let name = ALIASES.iter().find(|(alias, _)| *alias == name).map_or(name, |(_, name)| name);
        let is_short = |option: &&Description| option.short.is_some_and(|short| name.chars().eq([short]));
        let known = OPTIONS.iter().find(|option| option.name == name).or_else(|| OPTIONS.iter().find(is_short));
        let Some(option) = known else {
            return Err(match UNSUPPORTED.iter().find(|(names, _)| names.contains(&name)) {
                Some((_, reason)) => format!("--{name} is not supported. {reason}"),
                None => format!("There is no option --{name}."),
            });
        };
        let value = match (value, option.value.is_empty()) {
            (Some(_), true) => return Err(format!("--{} takes no value.", option.name)),
            (Some(value), false) => value,
            (None, true) => String::new(),
            (None, false) => {
                let next = arguments.next().ok_or_else(|| format!("--{} needs a value: {}", option.name, option.value))?;
                next.into_string().map_err(|_| format!("The value of --{} is not readable text.", option.name))?
            }
        };
        found.push(Argument::Option(option.flag, value));
    }
    Ok(found)
}
