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
    section(key!("cli.options.general"), short('?', option(Flag::Help, "help", "", key!("cli.options.show_this_and_exit")))),
    option(Flag::Version, "version", "", key!("cli.options.show_the_version_and_exit")),
    short('b', option(Flag::Batch, "batch", "", key!("cli.options.do_what_the_other_options_say_without"))),
    short('p', option(Flag::Preview, "preview", "", key!("cli.options.say_what_batch_would_do_but_write"))),
    short('v', option(Flag::Verbose, "verbose", "", key!("cli.options.say_what_is_being_done"))),
    section(key!("cli.options.opening_before_the_files_it_is_for"), option(Flag::OneFrame, "oneframe", "", key!("cli.options.read_only_the_first_frame"))),
    option(Flag::AllLayers, "all-layers", "", key!("cli.options.show_all_layers_also_hidden_ones")),
    section(key!("cli.options.choosing_before_save_as_or_before_the"), option(Flag::Layer, "layer", "<name>",
        key!("cli.options.take_only_this_layer_or_group_can"))),
    option(Flag::IgnoreLayer, "ignore-layer", "<name>", key!("cli.options.leave_out_a_layer_or_group")),
    option(Flag::Tag, "tag", "<name>", key!("cli.options.take_only_the_frames_of_a_tag")),
    option(Flag::FrameRange, "frame-range", "<from>,<to>", key!("cli.options.take_only_these_frames_counted_from_0")),
    option(Flag::PlaySubtags, "play-subtags", "", key!("cli.options.take_the_frames_in_the_order_that")),
    option(Flag::Slice, "slice", "<name>", key!("cli.options.save_only_what_is_in_a_slice")),
    option(Flag::SplitLayers, "split-layers", "", key!("cli.options.take_each_visible_layer_on_its_own")),
    option(Flag::SplitTags, "split-tags", "", key!("cli.options.take_each_tag_on_its_own")),
    option(Flag::ExportTileset, "export-tileset", "", key!("cli.options.take_the_tiles_of_visible_tilemaps_for")),
    option(Flag::SplitGrid, "split-grid", "", key!("cli.options.take_each_cell_of_the_grid_on")),
    option(Flag::SplitSlices, "split-slices", "", key!("cli.options.save_each_slice_on_its_own")),
    section(key!("cli.options.saving_after_the_files"), option(Flag::SaveAs, "save-as", "<file>",
        key!("cli.options.save_the_last_file_or_all_with"))),
    option(Flag::FilenameFormat, "filename-format", "<pattern>",
        key!("cli.options.names_of_images_can_have_path_title")),
    option(Flag::IgnoreEmpty, "ignore-empty", "", key!("cli.options.leave_out_empty_frames")),
    option(Flag::Crop, "crop", "<x>,<y>,<width>,<height>", key!("cli.options.save_only_a_part_but_not_in")),
    option(Flag::Trim, "trim", "", key!("cli.options.cut_off_the_empty_borders")),
    option(Flag::TrimSprite, "trim-sprite", "", key!("cli.options.the_same_but_alike_for_all_frames")),
    option(Flag::TrimByGrid, "trim-by-grid", "", key!("cli.options.cut_off_only_whole_cells_of_the")),
    option(Flag::Overwrite, "overwrite", "", key!("cli.options.allow_patterns_to_replace_the_opened_files")),
    section(key!("cli.options.changing_the_opened_sprites"), option(Flag::Scale, "scale", "<factor>", key!("cli.options.resize_them_such_as_2_or_0"))),
    option(Flag::ShrinkTo, "shrink-to", "<width>,<height>", key!("cli.options.make_those_smaller_that_are_larger_than")),
    option(Flag::Palette, "palette", "<file>", key!("cli.options.give_the_last_file_another_palette")),
    option(Flag::DitheringAlgorithm, "dithering-algorithm", "<name>", key!("cli.options.for_color_mode_after_it_none_ordered")),
    option(Flag::DitheringMatrix, "dithering-matrix", "<name>", key!("cli.options.for_ordered_and_old_bayer2x2_bayer4x4_bayer8x8")),
    option(Flag::ColorMode, "color-mode", "<mode>", key!("cli.options.convert_them_to_rgb_grayscale_or_indexed")),
    section(key!("cli.options.sprite_sheets_of_all_files"), option(Flag::Sheet, "sheet", "<file>", key!("cli.options.put_all_frames_in_one_image"))),
    option(Flag::Data, "data", "<file>", key!("cli.options.say_where_each_frame_is_printed_if")),
    option(Flag::Format, "format", "<format>", key!("cli.options.of_the_data_json_hash_or_json")),
    option(Flag::SheetType, "sheet-type", "<type>", key!("cli.options.rows_columns_horizontal_vertical_or_packed")),
    option(Flag::SheetPack, "sheet-pack", "", key!("cli.options.the_same_as_sheet_type_packed")),
    option(Flag::SheetWidth, "sheet-width", "<pixels>", key!("cli.options.how_wide_the_sheet_is")),
    option(Flag::SheetHeight, "sheet-height", "<pixels>", key!("cli.options.how_high_the_sheet_is")),
    option(Flag::SheetColumns, "sheet-columns", "<number>", key!("cli.options.frames_in_each_row")),
    option(Flag::SheetRows, "sheet-rows", "<number>", key!("cli.options.frames_in_each_column_for_sheet_type")),
    option(Flag::BorderPadding, "border-padding", "<pixels>", key!("cli.options.space_around_all_frames")),
    option(Flag::ShapePadding, "shape-padding", "<pixels>", key!("cli.options.space_between_frames")),
    option(Flag::InnerPadding, "inner-padding", "<pixels>", key!("cli.options.space_inside_of_each_frame")),
    option(Flag::Extrude, "extrude", "", key!("cli.options.repeat_the_outermost_pixels_of_each_frame")),
    option(Flag::MergeDuplicates, "merge-duplicates", "", key!("cli.options.let_equal_frames_share_their_place")),
    option(Flag::PowerOfTwoSize, "power-of-two-size", "", key!("cli.options.round_the_size_up_such_as_to")),
    option(Flag::TagnameFormat, "tagname-format", "<pattern>", key!("cli.options.names_of_tags_in_the_data_such")),
    section(key!("cli.options.lists_before_the_files_or_in_the"), option(Flag::ListTags, "list-tags", "", key!("cli.options.list_the_tags"))),
    option(Flag::ListLayers, "list-layers", "", key!("cli.options.list_the_visible_layers")),
    option(Flag::ListLayerHierarchy, "list-layer-hierarchy", "", key!("cli.options.list_them_with_the_groups_they_are")),
    option(Flag::ListSlices, "list-slices", "", key!("cli.options.list_the_slices")),
    section(key!("cli.options.scripts_for_the_files_before_them"), option(Flag::Script, "script", "<file>", key!("cli.options.run_a_script_in_lua"))),
    option(Flag::ScriptParam, "script-param", "<name>=<value>", key!("cli.options.give_the_scripts_after_it_something_in")),
    option(Flag::Shell, "shell", "", key!("cli.options.run_lua_line_by_line_from_the")),
];

/// Other names of options.
const ALIASES: [(&str, &str); 3] = [("h", "help"), ("import-layer", "layer"), ("frame-tag", "tag")];

/// Those that some may be used to, but do not work here, and why.
const UNSUPPORTED: [(&[&str], &str); 2] = [
    (&["debug"], key!("cli.options.use_verbose_to_see_what_is_being")),
    (&["noinapp", "disable-wintab"], key!("cli.options.leave_it_out")),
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
                Some((_, reason)) => t!("cli.options.name_is_not_supported_reason", name = name, reason = t!(*reason)),
                None => t!("cli.options.there_is_no_option_name", name = name),
            });
        };
        let value = match (value, option.value.is_empty()) {
            (Some(_), true) => return Err(t!("cli.options.name_takes_no_value", name = option.name)),
            (Some(value), false) => value,
            (None, true) => String::new(),
            (None, false) => {
                let next = arguments.next().ok_or_else(|| t!("cli.options.name_needs_a_value_example", name = option.name, example = option.value))?;
                next.into_string().map_err(|_| t!("cli.options.the_value_of_name_is_not_readable", name = option.name))?
            }
        };
        found.push(Argument::Option(option.flag, value));
    }
    Ok(found)
}
