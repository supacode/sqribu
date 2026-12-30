//! One sheet with the frames of all open sprites, and data about it. Most
//! options for that can be anywhere, as it is made at the very end.

use std::path::{Path, PathBuf};

use sprite_core::{Sheet, SheetData, SheetLayout, SheetLists, SheetOptions, SheetPart, SheetTrim, Sprite};

use super::{Failure, choosing::Chosen, job::{Done, Job, Settings, failure}, options::Flag, values::{choice, number}, writing::Target};

#[derive(Default)]
pub(super) struct SheetSettings {
    image: Option<PathBuf>,
    data: Option<PathBuf>,
    format: SheetData,
    options: SheetOptions,
    /// Limits that depend on the layout.
    columns: Option<u32>,
    rows: Option<u32>,
    tag_pattern: Option<String>,
    lists: SheetLists,
    /// What each file adds.
    items: Vec<Item>,
}

/// What to take from an open file.
struct Item {
    /// Its position.
    open: usize,
    /// The options at that time.
    settings: Settings,
}

/// The layers and frames of a file that go in the sheet, or its tiles.
struct Taken {
    open: usize,
    sprite: Sprite,
    tag: Option<usize>,
    split_layers: bool,
    split_tags: bool,
    split_grid: bool,
    tiles: bool,
}

impl Item {
    fn take(&self, sprite: &Sprite) -> Result<Vec<Taken>, String> {
        let settings = &self.settings;
        let Chosen { mut sprite, one_layer, mut tag } = settings.choose(sprite)?;
        if settings.range.is_some() {
            let mut frames = settings.frames(&sprite, tag, true)?;
            frames.sort_unstable();
            frames.dedup();
            // Tags that are not on these frames are gone then.
            let (first, last) = (frames[0], frames[frames.len() - 1]);
            tag = tag.map(|tag| {
                sprite.tags()[..tag].iter().filter(|tag| tag.from <= last && first <= tag.to).count()
            });
            sprite = sprite.with_frames(&frames);
        }
        let taken = |sprite, tiles: bool| Taken {
            open: self.open,
            sprite,
            tag: tag.filter(|_| !tiles),
            // A single one is worth being named.
            split_layers: !tiles && (settings.split_layers || one_layer),
            split_tags: !tiles && settings.split_tags,
            split_grid: !tiles && settings.split_grid,
            tiles,
        };
        if settings.export_tileset {
            return Ok(tiles(&sprite).into_iter().map(|sprite| taken(sprite, true)).collect());
        }
        Ok(vec![taken(sprite, false)])
    }
}

const LAYOUTS: [(&str, SheetLayout); 5] = [
    ("rows", SheetLayout::Rows),
    ("columns", SheetLayout::Columns),
    ("horizontal", SheetLayout::Horizontal),
    ("vertical", SheetLayout::Vertical),
    ("packed", SheetLayout::Packed),
];

const FORMATS: [(&str, SheetData); 2] = [("json-hash", SheetData::Hash), ("json-array", SheetData::Array)];

impl SheetSettings {
    pub(super) fn new() -> Self {
        let options = SheetOptions { layout: SheetLayout::Rows, ..Default::default() };
        Self { options, ..Default::default() }
    }

    /// Takes an option that is about nothing but sheets.
    pub(super) fn follow(&mut self, flag: Flag, value: &str) -> Done {
        let options = &mut self.options;
        match flag {
            Flag::Sheet => {
                let path = PathBuf::from(value);
                Target::of(&path).map_err(|e| failure(t!("cli.sheets.could_not_save_value_error", value = value, error = e)))?;
                self.image = Some(path);
            }
            Flag::Data => self.data = Some(value.into()),
            Flag::Format => self.format = choice(flag, value, &FORMATS)?,
            Flag::SheetType => options.layout = choice(flag, value, &LAYOUTS)?,
            Flag::SheetPack => options.layout = SheetLayout::Packed,
            Flag::SheetWidth => options.width = Some(number(flag, value, 1)?),
            Flag::SheetHeight => options.height = Some(number(flag, value, 1)?),
            Flag::SheetColumns => self.columns = Some(number(flag, value, 1)?),
            Flag::SheetRows => self.rows = Some(number(flag, value, 1)?),
            Flag::BorderPadding => options.border = number(flag, value, 0)?,
            Flag::ShapePadding => options.spacing = number(flag, value, 0)?,
            Flag::InnerPadding => options.padding = number(flag, value, 0)?,
            Flag::Extrude => options.extrude = true,
            Flag::MergeDuplicates => options.merge_duplicates = true,
            Flag::PowerOfTwoSize => options.power_of_two = true,
            Flag::TagnameFormat => self.tag_pattern = Some(value.to_owned()),
            Flag::ListTags => self.lists.tags = true,
            Flag::ListLayers | Flag::ListLayerHierarchy => self.lists.layers = true,
            Flag::ListSlices => self.lists.slices = true,
            _ => {}
        }
        Ok(())
    }
}

/// An unusual border or sizes would overflow otherwise.
const MOST: u32 = 16_384;

impl SheetSettings {
    /// Has the parts of the sheet follow the open files to other places. Those
    /// that were closed are left out.
    pub(super) fn follow_places(&mut self, place: impl Fn(usize) -> Option<usize>) {
        self.items.retain_mut(|item| place(item.open).map(|now| item.open = now).is_some());
    }
}

impl Job<'_> {
    /// Notes what the file that was just opened adds to the sheet.
    pub(super) fn add_to_sheet(&mut self) -> Done {
        let open = self.opened.len() - 1;
        let item = Item { open, settings: self.settings.clone() };
        // Shows mistakes in names before anything is written.
        item.take(self.opened[open].doc.sprite()).map_err(|e| self.opened[open].failed(&e))?;
        self.sheet.items.push(item);
        self.used_settings(|flag| !matches!(flag, Flag::Crop | Flag::Slice | Flag::SplitSlices | Flag::PlaySubtags));
        Ok(())
    }

    /// Makes the sheet, if there is to be one.
    pub(super) fn finish_sheet(&mut self) -> Done {
        if !self.exporting {
            return Ok(());
        }
        let settings = std::mem::take(&mut self.sheet);
        if self.opened.is_empty() {
            return Err(failure(t!("cli.sheets.there_is_no_file_to_make_a")));
        }
        let options = self.sheet_options(&settings);
        let files: Vec<String> = self.opened.iter().map(|open| open.path.to_string_lossy().into_owned()).collect();
        let mut taken = Vec::new();
        for item in &settings.items {
            let open = &self.opened[item.open];
            taken.extend(item.take(open.doc.sprite()).map_err(|e| open.failed(&e))?);
        }
        if options.trim == SheetTrim::Sprite && taken.iter().any(|part| part.split_grid) {
            return Err(Failure::Usage(t!("cli.sheets.split_grid_takes_whole_cells_which_trim").into()));
        }
        let parts: Vec<SheetPart> = taken.iter().map(|part| SheetPart {
            sprite: &part.sprite,
            file: &files[part.open],
            pattern: self.settings.pattern.as_deref().unwrap_or_default(),
            layer: None,
            tag: part.tag,
            split_layers: part.split_layers,
            split_tags: part.split_tags,
            split_grid: part.split_grid,
            tiles: part.tiles,
        }).collect();

        let failed = |error: &dyn ToString| failure(t!("cli.sheets.could_not_make_the_sheet_error", error = error.to_string()));
        if [options.border, options.spacing, options.padding].iter().any(|space| *space > MOST) {
            return Err(failed(&t!("cli.sheets.the_padding_is_too_large")));
        }
        let mut sheet = Sheet::of(&parts, &options).map_err(|e| failed(&e))?;
        // Layouts that do not go by a size still have at least that one.
        for (side, wanted) in [(&mut sheet.width, options.width), (&mut sheet.height, options.height)] {
            let wanted = wanted.unwrap_or(*side);
            if wanted < *side && !options.power_of_two {
                return Err(failed(&t!("cli.sheets.the_frames_do_not_fit_in_a")));
            }
            if wanted > MOST {
                return Err(failed(&t!("cli.sheets.this_gets_too_large_for_a_single")));
            }
            *side = wanted.max(*side);
        }

        let image_name = settings.image.as_ref().map(|path| path.file_name().unwrap_or_default().to_string_lossy());
        let tag_pattern = settings.tag_pattern.as_deref().unwrap_or("{tag}");
        let data = sheet.data_of(&parts, settings.format, image_name.as_deref(), tag_pattern, settings.lists);
        // Everything is checked before anything is written.
        for path in [&settings.image, &settings.data].into_iter().flatten() {
            self.check_place(path, false)?;
        }
        if settings.image == settings.data {
            return Err(failed(&t!("cli.sheets.the_image_and_the_data_need_different")));
        }
        if let Some(path) = &settings.image {
            let bytes = encode(path, &sheet).map_err(|e| failure(t!("cli.sheets.could_not_save_path_error", path = path.display(), error = e)))?;
            self.put(path, &bytes, &t!("cli.sheets.width_height_frames_frames", width = sheet.width, height = sheet.height, frames = sheet.frames.len()))?;
        }
        match &settings.data {
            Some(path) => self.put(path, data.as_bytes(), t!("cli.sheets.the_data_of_the_sheet")),
            None if self.preview => {
                self.say(t!("cli.sheets.would_print_the_data_of_the_sheet"));
                Ok(())
            }
            None => {
                self.print(&data);
                Ok(())
            }
        }
    }

    /// The options with those that can also be for other things.
    fn sheet_options(&mut self, settings: &SheetSettings) -> SheetOptions {
        let mut options = settings.options.clone();
        options.ignore_empty = self.settings.ignore_empty;
        options.trim_to_grid = self.settings.trim_by_grid;
        options.trim = if self.settings.trim {
            SheetTrim::Frames
        } else if self.settings.trim_sprite {
            SheetTrim::Sprite
        } else {
            SheetTrim::None
        };
        options.count = match options.layout {
            SheetLayout::Rows => settings.columns,
            SheetLayout::Columns => settings.rows,
            _ => None,
        };
        for (limit, flag, layout) in [
            (settings.columns, Flag::SheetColumns, SheetLayout::Rows),
            (settings.rows, Flag::SheetRows, SheetLayout::Columns),
        ] {
            if limit.is_some() && options.layout != layout {
                let kind = LAYOUTS.iter().find(|(_, other)| *other == layout).map_or("", |(name, _)| name);
                self.note(&t!("cli.sheets.name_changed_nothing_as_it_is_for", name = flag.name(), kind = kind));
            }
        }
        options
    }
}

fn encode(path: &Path, sheet: &Sheet) -> Result<Vec<u8>, String> {
    Target::of(path)?.encode(&sheet.sprite())
}

/// The tilesets of all visible tilemaps, each one with its tiles as frames.
fn tiles(sprite: &Sprite) -> Vec<Sprite> {
    let mut sets: Vec<usize> = Vec::new();
    for (index, layer) in sprite.layers().iter().enumerate() {
        let set = layer.tileset().filter(|set| sprite.is_visible(index) && !sets.contains(set));
        sets.extend(set);
    }
    sets.into_iter().map(|set| sprite.tiles_as_frames(set)).collect()
}

#[cfg(test)]
mod tests {
    use crate::cli::{Next, testing::{BLUE, Folder, RED, walk}};
    use sprite_core::{Document, Tag};

    /// [`walk`] with a blue dot on another layer, and with two tags.
    fn parts() -> Document {
        let mut doc = walk();
        doc.add_layer();
        doc.stamp(4, 4, 1, BLUE);
        doc.commit();
        for (name, from, to) in [("a", 0, 0), ("b", 1, 2)] {
            doc.add_tag(Tag { name: name.into(), from, to, ..doc.suggest_tag() });
        }
        doc
    }

    /// The names of the frames in the data.
    fn names(data: &str) -> Vec<&str> {
        let names = data.lines().filter_map(|line| line.strip_prefix("   \"")?.strip_suffix("\": {"));
        names.collect()
    }

    #[test]
    fn image_and_data() {
        let folder = Folder::new("sheet");
        folder.add("walk.aseprite", &walk());
        // The data goes to a file, or else is printed.
        let printed = folder.batch("@walk.aseprite --sheet @a/sheet.png");
        assert_eq!(folder.size("a/sheet.png"), (24, 8));
        assert_eq!(names(&printed), ["walk 0.aseprite", "walk 1.aseprite", "walk 2.aseprite"]);
        assert!(printed.contains("\"image\": \"sheet.png\"") && !printed.contains("frameTags"));
        let nothing = folder.batch("-list-tags @walk.aseprite -sheet @a/sheet.png -data @a/sheet.json -format json-array");
        assert_eq!(nothing, "");
        let data = std::fs::read_to_string(folder.path("a/sheet.json")).unwrap();
        assert!(data.contains("\"frames\": [") && data.contains("\"frameTags\""), "{data}");
        // Also only the data. Later changes count.
        let data = folder.batch("@walk.aseprite --data @a/only.json --scale 2 --trim --ignore-empty");
        assert_eq!(data, "");
        let data = std::fs::read_to_string(folder.path("a/only.json")).unwrap();
        assert!(data.contains("\"size\": { \"w\": 4, \"h\": 2 }") && !data.contains("\"image\""), "{data}");
    }

    #[test]
    fn same_as_the_dialog() {
        use sprite_core::{SheetData, SheetLayout, SheetNames, SheetOptions, SheetTrim, encode_png};
        let folder = Folder::new("dialog");
        let doc = parts();
        folder.add("hero.aseprite", &doc);
        folder.batch("--split-layers --split-tags @hero.aseprite --sheet @s.png --data @s.json --list-layers --list-tags \
                      --list-slices --sheet-type columns --sheet-rows 2 --border-padding 1 --shape-padding 2 \
                      --inner-padding 3 --trim-sprite --extrude --merge-duplicates --power-of-two-size");
        let options = SheetOptions {
            split_layers: true,
            split_tags: true,
            layout: SheetLayout::Columns,
            count: Some(2),
            border: 1,
            spacing: 2,
            padding: 3,
            trim: SheetTrim::Sprite,
            extrude: true,
            merge_duplicates: true,
            power_of_two: true,
            ..Default::default()
        };
        let sprite = doc.sprite();
        let sheet = sprite.sheet(&options).unwrap();
        assert_eq!(std::fs::read(folder.path("s.png")).unwrap(), encode_png(&sheet.image()).unwrap());
        let pattern = "{title} ({layer}) #{tag} {frame}.{extension}";
        let names = SheetNames { image: "s.png", sprite: "hero.aseprite", pattern, tags: "{tag}" };
        let data = std::fs::read_to_string(folder.path("s.json")).unwrap();
        // Only the usual names differ for tags of a single frame.
        let expected = sheet.data(sprite, &options, SheetData::Hash, names).replace("#a 0.", "#a.");
        assert_eq!(data, expected);
    }

    #[test]
    fn several_files() {
        let folder = Folder::new("atlas");
        folder.add("one.aseprite", &walk());
        folder.add("two.aseprite", &parts());
        // Splitting is only for the files behind it.
        let data = folder.batch("@one.aseprite --split-tags @two.aseprite --sheet @s.png --list-tags --tagname-format {title}-{tag}");
        assert_eq!(folder.size("s.png"), (24, 24));
        assert_eq!(names(&data)[2..], ["one 2.aseprite", "two #a.aseprite", "two #b 0.aseprite", "two #b 1.aseprite"]);
        assert!(data.contains("\"name\": \"two-a\""));
        let data = folder.batch("@one.aseprite @two.aseprite --sheet @s.png --filename-format {title}{frame1} --sheet-pack --sheet-width 60");
        assert_eq!((names(&data)[3], folder.size("s.png")), ("two1", (60, 8)));
    }

    #[test]
    fn sizes() {
        let folder = Folder::new("sizes");
        folder.add("walk.aseprite", &walk());
        for (options, size) in [
            ("--sheet-type vertical", (8, 24)),
            ("--sheet-type horizontal --sheet-width 30 --sheet-height 9", (30, 9)),
            ("--sheet-width 16", (16, 16)),
            ("--sheet-columns 1 --sheet-type rows", (8, 24)),
            ("--trim-by-grid", (24, 8)),
        ] {
            folder.batch(&format!("@walk.aseprite --sheet @s.png {options}"));
            assert_eq!(folder.size("s.png"), size, "{options}");
        }
        for (options, error) in [
            ("--sheet-width 7", "do not fit"),
            ("--sheet-height 7", "do not fit"),
            ("--shape-padding 4000000000", "padding is too large"),
            ("--data @s.png", "need different names"),
            ("--data @walk.aseprite", "is one of the opened files"),
        ] {
            let found = folder.fails(&format!("@walk.aseprite --sheet @s.png {options}"));
            assert!(found.contains(error), "{found}");
        }
        assert!(folder.fails("--sheet @s.png").contains("There is no file to make a sheet of."));
    }

    #[test]
    fn tiles_of_a_map() {
        let folder = Folder::new("tiles");
        let mut doc = Document::new(4, 2);
        for (x, color) in [(0, RED), (2, BLUE)] {
            doc.stamp(x, 0, 1, color);
        }
        doc.commit();
        doc.convert_to_tilemap(0, None, 2, 2).unwrap();
        folder.add("map.aseprite", &doc);
        let data = folder.batch("--export-tileset @map.aseprite --sheet @s.png --list-layers");
        assert_eq!((folder.size("s.png"), names(&data).len()), ((6, 2), 3));
        assert_eq!(folder.read("s.png").flatten(0).get(4, 0), Some(BLUE));
        folder.add("walk.aseprite", &walk());
        assert!(folder.fails("--export-tileset @walk.aseprite --sheet @s.png").contains("There is nothing to export."));
    }

    #[test]
    fn choosing_parts() {
        let folder = Folder::new("sheet-parts");
        folder.add("hero.aseprite", &parts());
        for (options, expected) in [
            ("--layer Layer*2", ""),
            ("--tag b", "hero #b 0.aseprite|hero #b 1.aseprite"),
            ("--tag b --frame-range 1,9", "hero #b.aseprite"),
            ("--frame-range 2,1", "hero 0.aseprite|hero 1.aseprite"),
            ("--frame-range 0,1 --split-tags", "hero #a.aseprite|hero #b.aseprite"),
            ("--frame-range 2,2 --split-grid", "hero.aseprite|hero.aseprite (2)|hero.aseprite (3)|hero.aseprite (4)"),
        ] {
            if expected.is_empty() {
                assert!(folder.fails(&format!("{options} @hero.aseprite --sheet @s.png")).contains("There is no layer"));
                continue;
            }
            let mut doc = parts();
            doc.set_grid(sprite_core::Grid { x: 0, y: 0, width: 4, height: 4 });
            folder.add("hero.aseprite", &doc);
            let data = folder.batch(&format!("{options} @hero.aseprite --sheet @s.png --list-tags"));
            assert_eq!(names(&data).join("|"), expected, "{options}");
        }
        // Spaces separate arguments in these tests.
        let mut doc = parts();
        doc.rename_layer(1, "top");
        folder.add("hero.aseprite", &doc);
        let data = folder.batch("--layer top --ignore-layer nothing @hero.aseprite --sheet @s.png --trim --list-layers");
        assert_eq!(names(&data)[0], "hero (top) 0.aseprite");
        assert_eq!(data.matches("\"blendMode\"").count(), 1);
        for (options, error) in [
            ("--tag none @hero.aseprite", "@hero.aseprite: There is no tag “none”."),
            ("--frame-range 3,5 @hero.aseprite", "@hero.aseprite: It has none of the frames in --frame-range."),
        ] {
            let found = folder.fails(&format!("{options} --sheet @no.png"));
            assert!(found.contains(error), "{found}");
        }
        let (_, _, err) = folder.run("-b --slice a @hero.aseprite --sheet @s.png");
        assert!(err.contains("--slice changed nothing"), "{err}");
    }

    #[test]
    fn mistakes() {
        let folder = Folder::new("sheet-mistakes");
        folder.add("walk.aseprite", &walk());
        for (options, error) in [
            ("--sheet-type round", "--sheet-type can be rows, columns, horizontal, vertical, packed, but not “round”."),
            ("--format xml", "--format can be json-hash, json-array, but not “xml”."),
            ("--sheet-width -4", "--sheet-width needs a whole number from 1, not “-4”."),
        ] {
            let (next, _, err) = folder.run(&format!("-b @walk.aseprite --sheet @s.png {options}"));
            assert!(next == Next::Exit(2) && err.contains(error), "{err}");
        }
        for (arguments, note) in [
            ("@walk.aseprite --sheet @s.png --split-layers", "--split-layers changed nothing, as it has to come before"),
            ("@walk.aseprite --sheet @s.png --sheet-rows 2", "--sheet-rows changed nothing, as it is for --sheet-type columns."),
            ("@walk.aseprite --extrude", "--extrude changed nothing without --sheet or --data."),
        ] {
            let (next, _, err) = folder.run(&format!("-b {arguments}"));
            assert!(next == Next::Exit(0) && err.contains(note), "{err}");
        }
    }
}
