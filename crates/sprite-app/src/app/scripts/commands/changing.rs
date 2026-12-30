//! Commands that change the sprite or what is selected in it.

use sprite_core::{
    Bounds, CanvasError, Combine, Conversion, DitherMatrix, Dithering, Document, Image, LayerPlace, Matching, NewLayer, NewTileset,
    Reshape, Scaling, Selection, TileFlips, ToGray, Transform, Clip,
};

use super::{App, Command, Dialog, Params, viewing::is_boundary};
use crate::app::dither_patterns::read_pattern;

/// Names of [`Combine`], in the order of their numbers.
const COMBINE: [&str; 4] = ["replace", "add", "subtract", "intersect"];

impl App {
    /// Runs one of the commands of the app if it would do something.
    pub(super) fn try_command(&mut self, command: Command) -> bool {
        let can = self.can_run(command);
        if can {
            let ctx = self.ctx.clone();
            self.run(command, &ctx);
        }
        can
    }

    /// Whether no sprite can have that size, and says so.
    pub(super) fn is_too_large(&mut self, width: i32, height: i32) -> bool {
        let limit = sprite_core::MAX_SIZE;
        let is_too_large = width.max(height) > limit as i32;
        if is_too_large {
            self.message(format!("A sprite can't be larger than {limit} × {limit} px."));
        }
        is_too_large
    }

    /// Goes on after a change of the size. Returns whether it worked.
    fn did_reshape(&mut self, result: Result<(), CanvasError>) -> bool {
        let worked = result.is_ok();
        self.reshaped(result);
        worked
    }
}

/// The color to draw with, or another one.
fn ink(app: &App, secondary: bool) -> super::Ink {
    if secondary { app.secondary } else { app.primary }
}

pub(super) fn add_color(app: &mut App, params: &Params) -> bool {
    let color = match params.text("source").as_deref() {
        Some("fg" | "foreground") => ink(app, false).color,
        Some("bg" | "background") => ink(app, true).color,
        _ => params.ink("color").unwrap_or(app.primary).color,
    };
    app.project.doc.sprite().palette().contains(&color) || app.project.doc.add_palette_color(color).is_some()
}

pub(super) fn apply(app: &mut App, _: &Params) -> bool {
    app.project.doc.commit();
    true
}

pub(super) fn cancel(app: &mut App, params: &Params) -> bool {
    if params.text("type").as_deref() != Some("noop") {
        app.try_command(Command::Deselect);
    }
    true
}

pub(super) fn trim(app: &mut App, params: &Params) -> bool {
    app.try_command(if params.is_on("byGrid") { Command::TrimToGrid } else { Command::Trim })
}

pub(super) fn crop(app: &mut App, params: &Params) -> bool {
    if !["x", "y", "width", "height"].iter().any(|name| params.has(name)) {
        return app.try_command(Command::CropToSelection);
    }
    let whole = app.whole_canvas();
    let bounds = Bounds {
        x: params.whole("x").unwrap_or(0),
        y: params.whole("y").unwrap_or(0),
        width: params.whole("width").unwrap_or(whole.width),
        height: params.whole("height").unwrap_or(whole.height),
    };
    if app.is_too_large(bounds.width, bounds.height) {
        return false;
    }
    let result = app.project.doc.set_canvas(bounds);
    app.did_reshape(result)
}

pub(super) fn canvas_size(app: &mut App, params: &Params) -> bool {
    let whole = app.whole_canvas();
    let side = |name| params.whole(name).unwrap_or(0);
    let (left, right, top, bottom) = (side("left"), side("right"), side("top"), side("bottom"));
    let bounds = params.area("bounds").filter(|bounds| !bounds.is_empty()).unwrap_or(Bounds {
        x: left.saturating_neg(),
        y: top.saturating_neg(),
        width: whole.width.saturating_add(left).saturating_add(right).max(1),
        height: whole.height.saturating_add(top).saturating_add(bottom).max(1),
    });
    if app.is_too_large(bounds.width, bounds.height) {
        return false;
    }
    let cut = params.is_on("trimOutside");
    if params.asks() {
        app.open_canvas_size(bounds, cut);
        return true;
    }
    let doc = &mut app.project.doc;
    let result = if cut { doc.cut_canvas(bounds) } else { doc.set_canvas(bounds) };
    app.did_reshape(result)
}

pub(super) fn sprite_size(app: &mut App, params: &Params) -> bool {
    let whole = app.whole_canvas();
    let old = (f64::from(whole.width), f64::from(whole.height));
    let keep_ratio = params.is_on("lockRatio");
    let scale = params.number("scale");
    let side = |name: &str, factor: &str, old: f64| {
        let factor = params.number(factor).or(scale);
        params.number(name).filter(|side| *side > 0.0).or(factor.map(|factor| old * factor))
    };
    let (width, height) = match (side("width", "scaleX", old.0), side("height", "scaleY", old.1)) {
        (Some(width), None) if keep_ratio => (width, old.1 * width / old.0),
        (None, Some(height)) if keep_ratio => (old.0 * height / old.1, height),
        (width, height) => (width.unwrap_or(old.0), height.unwrap_or(old.1)),
    };
    let [width, height] = [width, height].map(|side| side.clamp(1.0, 1e6) as i32);
    if app.is_too_large(width, height) {
        return false;
    }
    let (width, height) = (width as u32, height as u32);
    let how = match params.choice("method", &["nearest", "nearest-neighbor", "bilinear", "rotsprite"]) {
        Some(2) => Scaling::Bilinear,
        Some(3) => Scaling::RotSprite,
        _ => Scaling::Nearest,
    };
    if params.asks() {
        app.open_sprite_size((width, height), keep_ratio, how);
        return true;
    }
    let result = app.project.doc.resize_sprite(width, height, how);
    app.did_reshape(result)
}

pub(super) fn flip(app: &mut App, params: &Params) -> bool {
    let vertical = params.text("orientation").as_deref() == Some("vertical");
    turn(app, params, if vertical { Transform::FlipY } else { Transform::FlipX })
}

pub(super) fn rotate(app: &mut App, params: &Params) -> bool {
    let transform = match params.whole("angle").unwrap_or(0).rem_euclid(360) {
        90 => Transform::Clockwise,
        180 => Transform::HalfTurn,
        270 => Transform::Counterclockwise,
        _ => return false,
    };
    turn(app, params, transform)
}

fn turn(app: &mut App, params: &Params, transform: Transform) -> bool {
    app.project.playback = None;
    let doc = &mut app.project.doc;
    if params.text("target").as_deref() == Some("mask") {
        let can = doc.can_transform(transform);
        doc.transform(transform);
        return can;
    }
    let result = doc.transform_sprite(transform);
    app.did_reshape(result)
}

pub(super) fn color_mode(app: &mut App, params: &Params) -> bool {
    let format = params.choice("format", &["rgb", "gray", "grayscale", "indexed"]);
    if params.window && params.is_on("ui") && format.is_none_or(|format| format > 0) {
        return app.try_command(if format == Some(3) { Command::ConvertToIndexed } else { Command::ConvertToGray });
    }
    app.project.playback = None;
    let doc = &mut app.project.doc;
    match format {
        Some(0) => doc.convert_to_rgb(),
        Some(1 | 2) => doc.convert_to_gray(match params.choice("toGray", &["luma", "hsv", "hsl"]) {
            Some(1) => ToGray::Value,
            Some(2) => ToGray::Lightness,
            _ => ToGray::Luminance,
        }),
        Some(_) if !doc.sprite().is_indexed() => {
            let matrix = || {
                let name = params.text("dithering-matrix").or_else(|| params.text("ditheringMatrix"));
                Ok(match name.as_deref() {
                    None | Some("bayer8x8") => DitherMatrix::bayer(8),
                    Some("bayer4x4") => DitherMatrix::bayer(4),
                    Some("bayer2x2") => DitherMatrix::bayer(2),
                    Some(name) => match app.extensions.matrix(name) {
                        Some(matrix) => matrix.clone(),
                        None => read_pattern(name.as_ref())?,
                    },
                })
            };
            let dithering = match params.text("dithering").as_deref() {
                Some("ordered") => matrix().map(Dithering::Ordered),
                Some("old") => matrix().map(Dithering::Opposite),
                Some("error-diffusion") => Ok(Dithering::Diffusion(100)),
                _ => Ok(Dithering::None),
            };
            let dithering = match dithering {
                Ok(dithering) => dithering,
                Err(error) => {
                    let error: String = error;
                    app.message(error);
                    return false;
                }
            };
            let (matching, rough) = app.conversion.matching();
            let matching = match params.text("fitCriteria").as_deref() {
                Some("rgb") => Matching::Rgb,
                Some("linearizedRGB") => Matching::Linear,
                Some("ciexyz") => Matching::Xyz,
                Some("cielab") => Matching::Lab,
                Some("default") => Matching::Weighted,
                _ => matching,
            };
            let rough = params.text("rgbmap").map_or(rough, |map| map == "rgb5a3");
            app.project.doc.convert_to_indexed_with(&Conversion { dithering, matching, rough, add_colors: false });
        }
        Some(_) => {}
        None => return false,
    }
    true
}

pub(super) fn quantize(app: &mut App, params: &Params) -> bool {
    if params.asks() {
        return app.try_command(Command::PaletteFromSprite);
    }
    let limit = params.whole("maxColors").unwrap_or(256).max(1) as usize;
    let only = if params.is_on("useRange") { app.selected_colors() } else { Vec::new() };
    app.project.doc.palette_from_view(limit, params.flag("withAlpha").unwrap_or(true), &only);
    app.palette_moved();
    true
}

pub(super) fn palette_size(app: &mut App, params: &Params) -> bool {
    let size = params.whole("size").filter(|size| *size > 0);
    match size.filter(|_| !(params.window && params.is_on("ui"))) {
        Some(size) => app.resize_palette((size as usize).min(256)),
        None => return params.window && app.try_command(Command::PaletteSize),
    }
    true
}

pub(super) fn change_color(app: &mut App, params: &Params) -> bool {
    let secondary = params.text("target").as_deref() == Some("background");
    let count = app.project.doc.sprite().palette().len();
    if count == 0 {
        return false;
    }
    let index = ink(app, secondary).index.map(|index| index.min(count - 1));
    let index = match (params.text("change").as_deref(), index) {
        (Some("increment-index"), Some(index)) => (index + 1) % count,
        (Some("decrement-index"), Some(index)) => (index + count - 1) % count,
        (Some("increment-index" | "decrement-index"), None) => 0,
        _ => return false,
    };
    app.use_palette_color(index, secondary);
    true
}

pub(super) fn select_palette_colors(app: &mut App, params: &Params) -> bool {
    let command = match params.text("modifier").as_deref() {
        Some("unused_colors") => Command::SelectColors { used: false },
        Some("used_tiles") => Command::SelectTiles { used: true },
        Some("unused_tiles") => Command::SelectTiles { used: false },
        _ => Command::SelectColors { used: true },
    };
    app.try_command(command)
}

/// Where something from a list is to go.
fn before(params: &Params) -> Option<usize> {
    params.whole("before").and_then(|before| usize::try_from(before).ok())
}

pub(super) fn move_colors(app: &mut App, params: &Params) -> bool {
    place_colors(app, params, false)
}

pub(super) fn copy_colors(app: &mut App, params: &Params) -> bool {
    if params.has("before") { place_colors(app, params, true) } else { app.try_command(Command::CopyColors) }
}

fn place_colors(app: &mut App, params: &Params, copy: bool) -> bool {
    let count = app.project.doc.sprite().palette().len();
    let before = before(params).filter(|_| !app.selected_colors().is_empty());
    before.inspect(|before| app.place_colors((*before).min(count), copy)).is_some()
}

pub(super) fn move_tiles(app: &mut App, params: &Params) -> bool {
    place_tiles(app, params, false)
}

pub(super) fn copy_tiles(app: &mut App, params: &Params) -> bool {
    if params.has("before") { place_tiles(app, params, true) } else { app.try_command(Command::CopyTiles) }
}

fn place_tiles(app: &mut App, params: &Params, copy: bool) -> bool {
    let doc = &app.project.doc;
    let count = doc.active_tileset().map_or(0, |tileset| doc.sprite().tilesets()[tileset].tiles().len());
    let before = before(params).filter(|_| count > 0 && !app.selected_tiles().is_empty());
    before.inspect(|before| app.place_tiles((*before).clamp(1, count), copy)).is_some()
}

// What is selected, and the clipboard.

pub(super) fn select_color(app: &mut App, params: &Params) -> bool {
    if params.asks() {
        return app.try_command(Command::SelectColorRange);
    }
    let color = params.ink("color").unwrap_or(app.primary).color;
    let tolerance = params.whole("tolerance").unwrap_or(0).clamp(0, 255) as u8;
    let how = match params.choice("mode", &COMBINE) {
        Some(1) => Combine::Add,
        Some(2) => Combine::Subtract,
        Some(3) => Combine::Intersect,
        _ => Combine::Replace,
    };
    let doc = &mut app.project.doc;
    let new = doc.color_range(color, tolerance, false);
    doc.select(Selection::combine(doc.selection().map(AsRef::as_ref), new, how));
    true
}

pub(super) fn modify_selection(app: &mut App, params: &Params) -> bool {
    let how = match params.text("modifier").as_deref() {
        Some("border") => Reshape::Border,
        Some("contract") => Reshape::Contract,
        _ => Reshape::Expand,
    };
    if app.project.doc.selection().is_none() {
        return false;
    }
    if params.asks() {
        return app.try_command(Command::ReshapeSelection(how));
    }
    let by = params.whole("quantity").unwrap_or(1).clamp(0, sprite_core::MAX_RESHAPE as i32) as u32;
    let round = params.choice("brush", &["circle", "square"]) != Some(1);
    if by > 0 {
        app.project.doc.reshape_selection(how, by, round);
    }
    true
}

pub(super) fn move_selection(app: &mut App, params: &Params) -> bool {
    if app.project.doc.selection().is_none() {
        return false;
    }
    let by = app.distance(params);
    let doc = &mut app.project.doc;
    if is_boundary(params) {
        doc.nudge_edges(by);
        return true;
    }
    let can = doc.can_draw();
    if params.is_on("wrap") {
        doc.shift_around(by);
    } else {
        doc.nudge(by);
    }
    can
}

pub(super) fn clear(app: &mut App, _: &Params) -> bool {
    if app.project.doc.selection().is_none() {
        return app.try_command(Command::ClearCels);
    }
    then_deselect(app, t!("scripts.commands.changing.clear"), |app| app.try_command(Command::Clear))
}

/// Scripts go on without a selection after what empties it.
fn then_deselect(app: &mut App, name: &'static str, change: impl FnOnce(&mut App) -> bool) -> bool {
    let group = app.project.doc.start_group();
    let worked = change(app);
    if worked {
        let doc = &mut app.project.doc;
        doc.select(None);
        if !doc.sprite().layers()[doc.active_layer()].is_group() {
            doc.trim_cel_box(doc.active_layer(), doc.active_frame());
        }
    }
    app.project.doc.end_group(group, name);
    worked
}

pub(super) fn cut(app: &mut App, _: &Params) -> bool {
    let copied = has_part(app, Command::Cut) && then_deselect(app, t!("scripts.commands.changing.cut"), |app| app.try_command(Command::Cut));
    app.scripts.copied |= copied;
    copied
}

pub(super) fn copy(app: &mut App, _: &Params) -> bool {
    let copied = has_part(app, Command::Copy) && app.try_command(Command::Copy);
    app.scripts.copied |= copied;
    copied
}

pub(super) fn copy_merged(app: &mut App, _: &Params) -> bool {
    let copied = app.try_command(Command::CopyMerged);
    app.scripts.copied |= copied;
    copied
}

/// Whether anything is selected, on the canvas or in the timeline.
fn has_part(app: &App, command: Command) -> bool {
    app.project.doc.selection().is_some() || app.as_part_command(command) != command
}

pub(super) fn paste(app: &mut App, params: &Params) -> bool {
    if !app.can_run(Command::Paste) {
        return false;
    }
    if app.timeline_clipboard.has_copied() {
        return app.paste_part();
    }
    let to = params.whole("x").zip(params.whole("y"));
    if params.window && !app.scripts.copied {
        // Something else may have been copied since. The script waits for it.
        app.request_paste_for(Command::Paste);
        app.scripts.pastes_to = to;
        return true;
    }
    let Some(clip) = app.clip.take() else {
        return false;
    };
    let can = app.project.doc.can_draw();
    if can {
        app.project.playback = None;
        let view = if params.window { app.pixels_in_view() } else { app.whole_canvas() };
        paste_at(&mut app.project.doc, &clip, view, to);
    }
    app.clip = Some(clip);
    can
}

fn paste_at(doc: &mut Document, clip: &Clip, view: Bounds, to: Option<(i32, i32)>) {
    let group = doc.start_group();
    doc.paste(clip, view);
    if let Some(to) = to {
        doc.move_selected(to);
    }
    doc.end_group(group, t!("scripts.commands.changing.paste"));
}

// Layers.

pub(super) fn new_layer(app: &mut App, params: &Params) -> bool {
    app.project.playback = None;
    let layers = app.selected_layers();
    let kind = params.text("type").unwrap_or_default();
    let is = |name: &str| params.is_on(name) || kind == name;
    let name = params.text("name");
    if params.is_on("viaCut") || params.is_on("viaCopy") {
        return app.try_command(Command::LayerFromSelection { cut: params.is_on("viaCut") });
    }
    let doc = &mut app.project.doc;
    let count = doc.sprite().layers().len();
    if is("reference") {
        if params.window && params.is_on("fromFile") {
            return app.try_command(Command::NewReference);
        }
        let clip = app.clip.as_ref().filter(|_| params.is_on("fromClipboard"));
        let picture = match clip {
            Some(clip) => clip.image_for(doc.sprite()).into_owned(),
            None => Image::new(doc.sprite().width(), doc.sprite().height()),
        };
        doc.add_reference(name.as_deref().unwrap_or_default(), &picture);
        return doc.sprite().layers().len() > count;
    }
    if params.is_on("fromClipboard") {
        let Some(clip) = &app.clip else {
            return false;
        };
        let view = if params.window { app.pixels_in_view() } else { app.whole_canvas() };
        app.project.doc.paste_as_layer(clip, view);
        return true;
    }
    let grid = params.area("gridBounds").map_or_else(
        || (doc.sprite().grid().width, doc.sprite().grid().height),
        |bounds| (bounds.width, bounds.height),
    );
    let new = if is("group") {
        NewLayer::Group
    } else if is("tilemap") {
        if params.window && params.is_on("ask") {
            return app.try_command(Command::NewTilemap);
        }
        let side = |side: i32| side.clamp(1, sprite_core::MAX_TILE_SIZE as i32) as u32;
        NewLayer::Tilemap(NewTileset { tile_width: side(grid.0), tile_height: side(grid.1), flips: TileFlips::default() })
    } else {
        NewLayer::Image
    };
    let is_group = matches!(new, NewLayer::Group);
    if is_group && layers.len() > 1 {
        // It is for those, as in the timeline.
        let group = doc.start_group();
        doc.group_layers(&layers);
        if let Some(name) = &name {
            doc.rename_layer(doc.active_layer(), name);
        }
        doc.end_group(group, t!("scripts.commands.changing.group"));
        return doc.sprite().layers().len() > count;
    }
    let active = doc.active_layer();
    let place = if params.is_on("top") {
        LayerPlace::Top
    } else if params.is_on("before") {
        LayerPlace::Below(active)
    } else {
        let layer = &doc.sprite().layers()[active];
        // An open group is where it goes, but groups go next to each other.
        if layer.is_group() && !layer.collapsed && !is_group { LayerPlace::Within(active) } else { LayerPlace::Above(active) }
    };
    doc.add_layer_at(new, name.as_deref(), place).is_some()
}

pub(super) fn merge_down(app: &mut App, _: &Params) -> bool {
    let doc = &mut app.project.doc;
    let active = doc.active_layer();
    let layers = doc.sprite().layers();
    let below = (0..active).rev().take_while(|below| layers[*below].level >= layers[active].level);
    let Some(below) = below.into_iter().find(|below| layers[*below].level == layers[active].level) else {
        return false;
    };
    let plain = |layer: usize| !layers[layer].is_group();
    if !plain(below) || !plain(active) || !doc.can_merge_layers(&[below, active]) {
        return false;
    }
    doc.merge_layers(&[below, active]);
    true
}

pub(super) fn flatten(app: &mut App, params: &Params) -> bool {
    app.try_command(Command::FlattenLayers { visible_only: params.is_on("visibleOnly") })
}

/// With the palette entry of the secondary color, or the first that looks like it.
pub(super) fn background(app: &mut App, _: &Params) -> bool {
    let secondary = app.secondary;
    let doc = &mut app.project.doc;
    let same = || doc.sprite().palette().iter().position(|color| color[..3] == secondary.color[..3]);
    let entry = secondary.index.or_else(same).and_then(|index| u8::try_from(index).ok());
    let entry = entry.filter(|entry| usize::from(*entry) < doc.sprite().palette().len());
    let layer = doc.active_layer();
    let can = doc.can_make_background(layer);
    doc.make_background_with(layer, entry);
    can
}

pub(super) fn layer_from_background(app: &mut App, _: &Params) -> bool {
    let doc = &app.project.doc;
    doc.sprite().is_background(doc.active_layer()) && app.try_command(Command::MakePlain)
}

pub(super) fn convert_layer(app: &mut App, params: &Params) -> bool {
    match params.text("to").as_deref() {
        Some("background") => background(app, params),
        Some("layer") => app.try_command(Command::MakePlain),
        Some("tilemap") if params.window && params.is_on("ui") => app.try_command(Command::MakeTilemap),
        Some("tilemap") => {
            let doc = &mut app.project.doc;
            let layer = doc.active_layer();
            let side = |side: i32| side.clamp(1, sprite_core::MAX_TILE_SIZE as i32) as u32;
            let (width, height) = (side(doc.sprite().grid().width), side(doc.sprite().grid().height));
            if !doc.can_convert_to_tilemap(layer) {
                return false;
            }
            let result = doc.convert_to_tilemap(layer, None, width, height);
            result.inspect_err(|error| app.message(error.to_string())).is_ok()
        }
        _ => false,
    }
}

fn opacity(params: &Params) -> u8 {
    params.whole("opacity").unwrap_or(255).clamp(0, 255) as u8
}

pub(super) fn layer_opacity(app: &mut App, params: &Params) -> bool {
    let layers = app.selected_layers();
    app.project.doc.set_layers_opacity(&layers, opacity(params));
    true
}

pub(super) fn cel_opacity(app: &mut App, params: &Params) -> bool {
    let cels = app.selected_cels();
    let can = app.project.doc.can_change_cels(&cels);
    app.project.doc.set_cel_opacity(&cels, opacity(params));
    can
}

// Frames.

pub(super) fn new_frame(app: &mut App, params: &Params) -> bool {
    match params.text("content").as_deref() {
        Some("empty") => app.try_command(Command::NewEmptyFrame),
        Some("cel" | "celblock" | "celcopies") => app.try_command(Command::DuplicateCels { linked: false }),
        Some("cellinked") => app.try_command(Command::DuplicateCels { linked: true }),
        _ => app.try_command(Command::NewFrame),
    }
}

pub(super) fn go_to_frame(app: &mut App, params: &Params) -> bool {
    match params.whole("frame") {
        Some(frame) => app.go_to_frame(frame.max(1) as usize - 1),
        None => return params.window && app.try_command(Command::AskForFrame),
    }
    true
}

/// The smallest tag that the frame is in.
fn tag_here(app: &App) -> Option<usize> {
    let doc = &app.project.doc;
    let tags = doc.sprite().tags().iter().enumerate();
    let here = tags.filter(|(_, tag)| (tag.from..=tag.to).contains(&doc.active_frame()));
    here.min_by_key(|(_, tag)| tag.to - tag.from).map(|(index, _)| index)
}

/// The frames of that, or else all.
fn frames_here(app: &App) -> (usize, usize) {
    let sprite = app.project.doc.sprite();
    tag_here(app).map_or((0, sprite.frames().len() - 1), |tag| (sprite.tags()[tag].from, sprite.tags()[tag].to))
}

pub(super) fn first_in_tag(app: &mut App, _: &Params) -> bool {
    app.go_to_frame(frames_here(app).0);
    true
}

pub(super) fn last_in_tag(app: &mut App, _: &Params) -> bool {
    app.go_to_frame(frames_here(app).1);
    true
}

pub(super) fn next_in_tag(app: &mut App, _: &Params) -> bool {
    let ((first, last), frame) = (frames_here(app), app.project.doc.active_frame());
    app.go_to_frame(if frame < last { frame + 1 } else { first });
    true
}

pub(super) fn previous_in_tag(app: &mut App, _: &Params) -> bool {
    let ((first, last), frame) = (frames_here(app), app.project.doc.active_frame());
    app.go_to_frame(if frame > first { frame - 1 } else { last });
    true
}

fn tag_meant(app: &App, params: &Params) -> Option<usize> {
    let tags = app.project.doc.sprite().tags();
    if let Some(id) = params.whole("id").filter(|id| *id > 0) {
        return tags.iter().position(|tag| tag.key.number() == id as u64);
    }
    match params.text("name") {
        Some(name) => tags.iter().position(|tag| tag.name == name),
        None => tag_here(app),
    }
}

pub(super) fn remove_tag(app: &mut App, params: &Params) -> bool {
    tag_meant(app, params).is_some_and(|tag| app.try_command(Command::DeleteTag(tag)))
}

pub(super) fn tag_properties(app: &mut App, params: &Params) -> bool {
    tag_meant(app, params).is_some_and(|tag| app.try_command(Command::EditTag(tag)))
}

pub(super) fn loop_section(app: &mut App, params: &Params) -> bool {
    let place = |name| params.whole(name).unwrap_or(0).max(0) as usize;
    match params.text("action").as_deref() {
        Some("on") => {
            let last = app.project.doc.sprite().frames().len() - 1;
            let (from, to) = (place("begin").min(last), place("end").min(last));
            app.project.doc.set_loop_section(Some((from.min(to), from.max(to))));
        }
        Some("off") => app.project.doc.set_loop_section(None),
        _ => return app.try_command(Command::LoopFrames),
    }
    app.replan_playback();
    true
}

// Slices.

fn slices_meant(app: &App, params: &Params) -> Vec<usize> {
    let slices = app.project.doc.sprite().slices();
    if let Some(id) = params.whole("id").filter(|id| *id > 0) {
        return slices.iter().position(|slice| slice.key.number() == id as u64).into_iter().collect();
    }
    match params.text("name") {
        Some(name) => slices.iter().position(|slice| slice.name == name).into_iter().collect(),
        None => app.selected_slices(),
    }
}

pub(super) fn remove_slice(app: &mut App, params: &Params) -> bool {
    let slices = slices_meant(app, params);
    if !slices.is_empty() {
        app.project.doc.remove_slices(&slices);
    }
    !slices.is_empty()
}

pub(super) fn duplicate_slice(app: &mut App, params: &Params) -> bool {
    let slices = slices_meant(app, params);
    if !slices.is_empty() {
        app.project.doc.duplicate_slices(&slices);
    }
    !slices.is_empty()
}

impl App {
    /// Whether a dialog of the app itself is open.
    pub(super) fn asks_something(&self) -> bool {
        !matches!(self.dialog, None | Some(Dialog::Script))
    }
}
