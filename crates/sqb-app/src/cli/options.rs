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
    ApplyClipping,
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
    section(key!("cli.options.sections.general"), short('?', option(Flag::Help, "help", "", key!("cli.options.help")))),
    option(Flag::Version, "version", "", key!("cli.options.version")),
    short('b', option(Flag::Batch, "batch", "", key!("cli.options.batch"))),
    short('p', option(Flag::Preview, "preview", "", key!("cli.options.preview"))),
    short('v', option(Flag::Verbose, "verbose", "", key!("cli.options.verbose"))),
    section(key!("cli.options.sections.opening"), option(Flag::OneFrame, "oneframe", "", key!("cli.options.oneframe"))),
    option(Flag::AllLayers, "all-layers", "", key!("cli.options.all_layers")),
    section(key!("cli.options.sections.choosing"), option(Flag::Layer, "layer", "<name>",
        key!("cli.options.layer"))),
    option(Flag::IgnoreLayer, "ignore-layer", "<name>", key!("cli.options.ignore_layer")),
    option(Flag::Tag, "tag", "<name>", key!("cli.options.tag")),
    option(Flag::FrameRange, "frame-range", "<from>,<to>", key!("cli.options.frame_range")),
    option(Flag::PlaySubtags, "play-subtags", "", key!("cli.options.play_subtags")),
    option(Flag::Slice, "slice", "<name>", key!("cli.options.slice")),
    option(Flag::SplitLayers, "split-layers", "", key!("cli.options.split_layers")),
    option(Flag::SplitTags, "split-tags", "", key!("cli.options.split_tags")),
    option(Flag::ExportTileset, "export-tileset", "", key!("cli.options.export_tileset")),
    option(Flag::SplitGrid, "split-grid", "", key!("cli.options.split_grid")),
    option(Flag::SplitSlices, "split-slices", "", key!("cli.options.split_slices")),
    section(key!("cli.options.sections.saving"), option(Flag::SaveAs, "save-as", "<file>",
        key!("cli.options.save_as"))),
    option(Flag::FilenameFormat, "filename-format", "<pattern>",
        key!("cli.options.filename_format")),
    option(Flag::ApplyClipping, "apply-clipping", "", key!("cli.options.apply_clipping")),
    option(Flag::IgnoreEmpty, "ignore-empty", "", key!("cli.options.ignore_empty")),
    option(Flag::Crop, "crop", "<x>,<y>,<width>,<height>", key!("cli.options.crop")),
    option(Flag::Trim, "trim", "", key!("cli.options.trim")),
    option(Flag::TrimSprite, "trim-sprite", "", key!("cli.options.trim_sprite")),
    option(Flag::TrimByGrid, "trim-by-grid", "", key!("cli.options.trim_by_grid")),
    option(Flag::Overwrite, "overwrite", "", key!("cli.options.overwrite")),
    section(key!("cli.options.sections.changing"), option(Flag::Scale, "scale", "<factor>", key!("cli.options.scale"))),
    option(Flag::ShrinkTo, "shrink-to", "<width>,<height>", key!("cli.options.shrink_to")),
    option(Flag::Palette, "palette", "<file>", key!("cli.options.palette")),
    option(Flag::DitheringAlgorithm, "dithering-algorithm", "<name>", key!("cli.options.dithering_algorithm")),
    option(Flag::DitheringMatrix, "dithering-matrix", "<name>", key!("cli.options.dithering_matrix")),
    option(Flag::ColorMode, "color-mode", "<mode>", key!("cli.options.color_mode")),
    section(key!("cli.options.sections.sheets"), option(Flag::Sheet, "sheet", "<file>", key!("cli.options.sheet"))),
    option(Flag::Data, "data", "<file>", key!("cli.options.data")),
    option(Flag::Format, "format", "<format>", key!("cli.options.format")),
    option(Flag::SheetType, "sheet-type", "<type>", key!("cli.options.sheet_type")),
    option(Flag::SheetPack, "sheet-pack", "", key!("cli.options.sheet_pack")),
    option(Flag::SheetWidth, "sheet-width", "<pixels>", key!("cli.options.sheet_width")),
    option(Flag::SheetHeight, "sheet-height", "<pixels>", key!("cli.options.sheet_height")),
    option(Flag::SheetColumns, "sheet-columns", "<number>", key!("cli.options.sheet_columns")),
    option(Flag::SheetRows, "sheet-rows", "<number>", key!("cli.options.sheet_rows")),
    option(Flag::BorderPadding, "border-padding", "<pixels>", key!("cli.options.border_padding")),
    option(Flag::ShapePadding, "shape-padding", "<pixels>", key!("cli.options.shape_padding")),
    option(Flag::InnerPadding, "inner-padding", "<pixels>", key!("cli.options.inner_padding")),
    option(Flag::Extrude, "extrude", "", key!("cli.options.extrude")),
    option(Flag::MergeDuplicates, "merge-duplicates", "", key!("cli.options.merge_duplicates")),
    option(Flag::PowerOfTwoSize, "power-of-two-size", "", key!("cli.options.power_of_two_size")),
    option(Flag::TagnameFormat, "tagname-format", "<pattern>", key!("cli.options.tagname_format")),
    section(key!("cli.options.sections.lists"), option(Flag::ListTags, "list-tags", "", key!("cli.options.list_tags"))),
    option(Flag::ListLayers, "list-layers", "", key!("cli.options.list_layers")),
    option(Flag::ListLayerHierarchy, "list-layer-hierarchy", "", key!("cli.options.list_layer_hierarchy")),
    option(Flag::ListSlices, "list-slices", "", key!("cli.options.list_slices")),
    section(key!("cli.options.sections.scripts"), option(Flag::Script, "script", "<file>", key!("cli.options.script"))),
    option(Flag::ScriptParam, "script-param", "<name>=<value>", key!("cli.options.script_param")),
    option(Flag::Shell, "shell", "", key!("cli.options.shell")),
];

/// Other names of options.
const ALIASES: [(&str, &str); 3] = [("h", "help"), ("import-layer", "layer"), ("frame-tag", "tag")];

/// Those that some may be used to, but do not work here, and why.
const UNSUPPORTED: [(&[&str], &str); 2] = [
    (&["debug"], key!("cli.options.unsupported.debug")),
    (&["noinapp", "disable-wintab"], key!("cli.options.unsupported.unneeded")),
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
        chooses || splits || matches!(self, Self::Crop | Self::ApplyClipping) || self.is_for_all_saving()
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
                Some((_, reason)) => t!("cli.options.unsupported", name = name, reason = t!(*reason)),
                None => t!("cli.options.unknown", name = name),
            });
        };
        let value = match (value, option.value.is_empty()) {
            (Some(_), true) => return Err(t!("cli.options.takes_no_value", name = option.name)),
            (Some(value), false) => value,
            (None, true) => String::new(),
            (None, false) => {
                let next = arguments.next().ok_or_else(|| t!("cli.options.needs_value", name = option.name, example = option.value))?;
                next.into_string().map_err(|_| t!("cli.options.unreadable_value", name = option.name))?
            }
        };
        found.push(Argument::Option(option.flag, value));
    }
    Ok(found)
}
