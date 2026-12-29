//! Commands about files and tabs.

use std::path::{Path, PathBuf};

use sprite_core::{Bounds, Direction, MAX_SIZE, SheetCells, CellOrder, Sprite, Document, ToGray};

use super::{App, Command, Dialog, Given, Params};
use crate::{
    app::{images, palettes::{keep_places, read_palette}, projects::TabAction},
    cli::from_scripts::export,
};

/// What went wrong is a message by now.
fn went_wrong(app: &App) -> bool {
    matches!(app.dialog, Some(Dialog::Message(_)))
}

fn file(params: &Params) -> Option<PathBuf> {
    params.text("filename").map(PathBuf::from)
}

pub(super) fn new(app: &mut App, params: &Params) -> bool {
    if params.is_on("fromClipboard") {
        let Some(clip) = &app.clip else {
            return false;
        };
        let sprite = clip.to_sprite();
        app.add_unsaved(sprite, None);
        return true;
    }
    let side = |name| params.whole(name).filter(|side| *side > 0);
    if params.asks() {
        app.ask_for_new_sprite(None);
        if let Some(Dialog::New { width, height, .. }) = &mut app.dialog {
            for (field, wanted) in [(width, side("width")), (height, side("height"))] {
                *field = wanted.map_or(*field, |wanted| (wanted as u32).min(MAX_SIZE));
            }
        }
        return true;
    }
    let Some((width, height)) = side("width").zip(side("height")) else {
        return false;
    };
    if app.is_too_large(width, height) {
        return false;
    }
    let mut doc = Document::from_sprite(Sprite::new(width as u32, height as u32).with_palette(&app.default_palette));
    match params.choice("colorMode", &["rgb", "gray", "indexed"]) {
        Some(1) => doc.convert_to_gray(ToGray::default()),
        Some(2) => doc.convert_to_indexed(),
        _ => {}
    }
    doc.start_with_color_profile(app.colors.working().clone());
    app.add_project(doc.sprite().clone(), None, None);
    true
}

pub(super) fn open(app: &mut App, params: &Params) -> bool {
    let Some(path) = file(params) else {
        return params.asks() && app.try_command(Command::Open);
    };
    let path = std::path::absolute(&path).unwrap_or(path);
    let sequence = params.text("sequence");
    let alone = params.is_on("oneframe") || matches!(sequence.as_deref(), Some("skip" | "no"));
    let all = matches!(sequence.as_deref(), Some("agree" | "yes")) || !params.window;
    if alone {
        app.open(path);
    } else if all {
        app.open_series(path);
    } else {
        app.open_files(vec![path]);
        app.ask_about_numbered();
    }
    !went_wrong(app)
}

pub(super) fn close(app: &mut App, params: &Params) -> bool {
    // Without a window nobody can be asked what to do with changes.
    if params.window { app.try_command(Command::CloseTab) } else { close_all_of(app, 1) }
}

pub(super) fn close_all(app: &mut App, params: &Params) -> bool {
    let count = app.project_count();
    if params.window { app.try_command(Command::CloseAllTabs) } else { close_all_of(app, count) }
}

fn close_all_of(app: &mut App, count: usize) -> bool {
    (0..count).for_each(|_| app.close_project());
    true
}

pub(super) fn exit(app: &mut App, params: &Params) -> bool {
    app.scripts.ends = true;
    if params.window {
        // The script ends first.
        app.command = Some(Command::Quit);
    }
    true
}

pub(super) fn duplicate(app: &mut App, params: &Params) -> bool {
    app.duplicate_sprite(params.is_on("flatten"));
    if let Some(name) = params.text("filename") {
        app.project.name = name;
    }
    true
}

pub(super) fn copy_path(app: &mut App, _: &Params) -> bool {
    app.project.path.clone().is_some_and(|path| app.run_on_tab(TabAction::CopyPath(path)).is_none())
}

pub(super) fn reveal(app: &mut App, _: &Params) -> bool {
    app.project.path.clone().is_some_and(|path| app.run_on_tab(TabAction::Reveal(path)).is_none())
}

pub(super) fn run_script(app: &mut App, params: &Params) -> bool {
    match file(params) {
        Some(path) => app.run_script_file(&path),
        None => return params.window && app.try_command(Command::RunScriptFile),
    }
    !went_wrong(app)
}

pub(super) fn save(app: &mut App, params: &Params) -> bool {
    match app.project.path.clone() {
        Some(path) => save_to(app, &path, params, true),
        None => save_as(app, params),
    }
}

pub(super) fn save_as(app: &mut App, params: &Params) -> bool {
    match file(params) {
        Some(path) => save_to(app, &path, params, true),
        None => params.asks() && app.save(None),
    }
}

pub(super) fn save_copy(app: &mut App, params: &Params) -> bool {
    match file(params) {
        // Which kind of file it is says which dialog.
        None if params.window => app.try_command(Command::ExportFrames),
        None => false,
        Some(path) => save_to(app, &path, params, false),
    }
}

/// Names that say more than which file to write.
const PARTS: [&str; 11] = [
    "filenameFormat", "filename-format", "tag", "frame-tag", "aniDir", "slice", "fromFrame", "toFrame", "ignoreEmpty", "scale", "bounds",
];

/// Writes the sprite. It `moves` to the new file unless that is just a copy.
fn save_to(app: &mut App, path: &Path, params: &Params, moves: bool) -> bool {
    let path = std::path::absolute(path).unwrap_or_else(|_| path.to_owned());
    app.project.doc.commit();
    let only_parts = PARTS.iter().any(|name| params.has(name));
    if moves && !only_parts && images::fits(app.project.doc.sprite(), &path) {
        return app.save(Some(path));
    }
    if moves && app.tab_of(&path).is_some_and(|tab| tab != app.position) {
        app.fail("save", &path, "It is open in another tab. Close that first.");
        return false;
    }
    if let Err(error) = write(app, &path, params) {
        app.message(error);
        return false;
    }
    app.wrote(&path);
    if moves {
        app.project.doc.mark_saved();
        app.scripts.heard.saved(app.project.id());
        app.recent.add_file(&path);
        app.project.path = Some(path);
        app.project.known = None;
        app.project.preview = None;
    }
    true
}

fn options<const N: usize>(options: [(&str, Option<String>); N]) -> impl Iterator<Item = String> {
    options.into_iter().filter_map(|(name, value)| value.map(|value| format!("--{name}={value}")))
}

/// Options that are only there or not.
fn switches<const N: usize>(params: &Params, switches: [(&str, &str); N]) -> impl Iterator<Item = String> {
    switches.into_iter().filter(|(name, _)| params.is_on(name)).map(|(_, option)| format!("--{option}"))
}

fn write(app: &App, path: &Path, params: &Params) -> Result<(), String> {
    let mut sprite = app.project.doc.sprite().clone();
    let mut tag = params.text("tag").or_else(|| params.text("frame-tag"));
    let direction = params.choice("aniDir", &["forward", "reverse", "ping-pong", "ping-pong-reverse"]);
    let direction = direction.or_else(|| params.choice("aniDir", &["forward", "reverse", "pingpong", "pingpong_reverse"]));
    if let Some(direction) = direction {
        let place = tag.as_deref().map(|name| sprite.tags().iter().position(|tag| tag.name == name));
        if place == Some(None) {
            return Err(format!("There is no tag “{}”.", tag.unwrap_or_default()));
        }
        let direction = [Direction::Forward, Direction::Reverse, Direction::PingPong, Direction::PingPongReverse][direction];
        let order = sprite.playing_order(place.flatten(), direction, params.is_on("playSubtags"), false);
        sprite = sprite.with_frames(&order.unwrap_or_default());
        tag = None;
    }
    let range = |name| params.whole(name).unwrap_or(0).max(0);
    let has_range = params.has("fromFrame") || params.has("toFrame");
    let bounds = params.area("bounds").filter(|bounds| !bounds.is_empty());
    let bounds = bounds.map(|Bounds { x, y, width, height }| format!("{x},{y},{width},{height}"));
    let scale = params.number("scale").filter(|scale| *scale > 0.0 && *scale != 1.0);
    let after = options([
        ("filename-format", params.text("filenameFormat").or_else(|| params.text("filename-format"))),
        ("tag", tag),
        ("frame-range", has_range.then(|| format!("{},{}", range("fromFrame"), range("toFrame")))),
        ("slice", params.text("slice")),
        ("crop", bounds),
        ("scale", scale.map(|scale| scale.to_string())),
    ]);
    let after = after.chain(switches(params, [("ignoreEmpty", "ignore-empty"), ("playSubtags", "play-subtags")]));
    let after: Vec<String> = after.chain([format!("--save-as={}", path.display())]).collect();
    export(sprite, &app.usual_path(), &[], &after)
}

impl App {
    /// The file of the sprite, or what it would be called.
    fn usual_path(&self) -> PathBuf {
        self.project.path.clone().unwrap_or_else(|| self.project.file_name().into())
    }
}

/// The types of sheets, by number and by name.
const SHEETS: [&str; 6] = ["none", "horizontal", "vertical", "rows", "columns", "packed"];

pub(super) fn export_sheet(app: &mut App, params: &Params) -> bool {
    let wants_dialog = params.flag("ui").unwrap_or(!params.has("type") && !params.has("textureFilename"));
    if params.window && wants_dialog {
        return app.try_command(if params.is_on("fromTilesets") { Command::ExportTileset } else { Command::ExportSheet });
    }
    app.project.doc.commit();
    let kind = params.choice("type", &SHEETS).filter(|kind| *kind > 0);
    let trim = params.is_on("trim");
    let by_grid = trim && params.is_on("trimByGrid");
    let number = |name| params.whole(name).filter(|number| *number > 0).map(|number| number.to_string());
    let (image, data) = (params.text("textureFilename"), params.text("dataFilename"));
    if image.is_none() && data.is_none() {
        return false;
    }
    let format = match params.choice("dataFormat", &["json-hash", "json-array"]) {
        Some(1) => "json-array",
        _ => "json-hash",
    };
    let by_columns = kind == Some(4);
    // In one direction there is nothing to count.
    let counts = matches!(kind, None | Some(3 | 4));
    let before = options([
        ("sheet", image.clone()),
        ("data", data.clone()),
        ("format", data.is_some().then(|| format.into())),
        ("sheet-type", Some(SHEETS[kind.unwrap_or(1)].into())),
        ("sheet-columns", number("columns").filter(|_| counts && !by_columns)),
        ("sheet-rows", number("rows").filter(|_| by_columns)),
        ("sheet-width", number("width")),
        ("sheet-height", number("height")),
        ("filename-format", params.text("filenameFormat")),
        ("tagname-format", params.text("tagnameFormat")),
        ("border-padding", number("borderPadding")),
        ("shape-padding", number("shapePadding")),
        ("inner-padding", number("innerPadding")),
        ("layer", params.text("layer").filter(|layer| !layer.starts_with("**"))),
        ("tag", params.text("tag").filter(|tag| !tag.starts_with("**"))),
        ("list-slices", None),
    ]);
    let flags = switches(params, [
        ("trimSprite", "trim-sprite"),
        ("extrude", "extrude"),
        ("ignoreEmpty", "ignore-empty"),
        ("mergeDuplicates", "merge-duplicates"),
        ("powerOfTwoSize", "power-of-two-size"),
        ("splitLayers", "split-layers"),
        ("splitTags", "split-tags"),
        ("splitGrid", "split-grid"),
        ("listLayers", "list-layers"),
        ("listTags", "list-tags"),
        ("fromTilesets", "export-tileset"),
    ]);
    let more = [
        (trim && !by_grid, "--trim"),
        (by_grid, "--trim-by-grid"),
        (data.is_some() && params.flag("listSlices").unwrap_or(true), "--list-slices"),
    ];
    let more = more.into_iter().filter(|(on, _)| *on).map(|(_, option)| option.to_owned());
    let before: Vec<String> = before.chain(flags).chain(more).collect();
    if let Err(error) = export(app.project.doc.sprite().clone(), &app.usual_path(), &before, &[]) {
        app.message(error);
        return false;
    }
    [image, data].into_iter().flatten().for_each(|path| app.wrote(Path::new(&path)));
    true
}

pub(super) fn export_tileset(app: &mut App, params: &Params) -> bool {
    if params.asks() && !params.has("type") {
        return app.try_command(Command::ExportTileset);
    }
    let mut given = params.given.clone();
    given.push(("fromTilesets".into(), Given::Flag(true)));
    given.push(("ui".into(), Given::Flag(false)));
    export_sheet(app, &Params { given, window: params.window })
}

pub(super) fn import_sheet(app: &mut App, params: &Params) -> bool {
    if params.asks() {
        return app.try_command(Command::ImportSheet);
    }
    let frame = params.area("frameBounds").unwrap_or(Bounds { x: 0, y: 0, width: 16, height: 16 });
    let gaps = params.size("padding").unwrap_or((0, 0));
    let [x, y, width, height, gap_x, gap_y] =
        [frame.x, frame.y, frame.width, frame.height, gaps.0, gaps.1].map(|value| value.max(0) as u32);
    if width == 0 || height == 0 {
        return false;
    }
    let sprite = app.project.doc.sprite();
    let size = (sprite.width(), sprite.height());
    let kind = params.choice("type", &SHEETS).unwrap_or(3);
    let mut cells = SheetCells {
        order: [CellOrder::Rows, CellOrder::Horizontal, CellOrder::Vertical, CellOrder::Rows, CellOrder::Columns, CellOrder::Rows][kind],
        x,
        y,
        gap_x,
        gap_y,
        partial: params.is_on("partialTiles"),
        ..SheetCells::sized(width, height)
    };
    let count = |name| params.whole(name).filter(|count| *count > 0).map(|count| count as u32);
    (cells.columns, cells.rows) = (count("columns"), count("rows"));
    // What is outside of the image is no frame.
    if x >= size.0 || y >= size.1 {
        return false;
    }
    app.project.playback = None;
    match app.project.doc.import_sheet(&cells) {
        Ok(()) => {
            app.project.forget_places();
            app.project.cells = Some(cells);
            true
        }
        Err(error) => {
            app.message(error.to_string());
            false
        }
    }
}

pub(super) fn load_mask(app: &mut App, params: &Params) -> bool {
    match file(params) {
        Some(path) => app.load_selection(&path),
        None => return params.asks() && app.try_command(Command::LoadSelection),
    }
    !went_wrong(app)
}

pub(super) fn save_mask(app: &mut App, params: &Params) -> bool {
    match file(params) {
        Some(path) => app.save_selection(path),
        None => return params.asks() && app.try_command(Command::SaveSelection),
    }
    !went_wrong(app)
}

pub(super) fn load_palette(app: &mut App, params: &Params) -> bool {
    let (mut colors, names) = if let Some(name) = params.text("preset") {
        match app.preset(&name) {
            Some(found) => found,
            None => return false,
        }
    } else if let Some(path) = file(params) {
        match read_palette(&path) {
            Ok(read) => read,
            Err(error) => {
                app.fail("load", &path, &error);
                return false;
            }
        }
    } else {
        return params.asks() && app.try_command(Command::LoadPalette);
    };
    colors.truncate(256);
    if colors.is_empty() {
        return false;
    }
    // Pixels keep their numbers, as nobody is asked what else to do.
    keep_places(app.project.doc.sprite(), &mut colors);
    app.use_palette(&colors, &names, true);
    true
}

pub(super) fn save_palette(app: &mut App, params: &Params) -> bool {
    if let Some(name) = params.text("preset").filter(|_| params.is_on("saveAsPreset")) {
        app.keep_preset(name);
        return true;
    }
    match file(params) {
        Some(path) => app.save_palette(path),
        None => return params.asks() && app.try_command(Command::SavePalette),
    }
    !went_wrong(app)
}
