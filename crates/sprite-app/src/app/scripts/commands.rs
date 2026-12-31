//! `app.command`: what the app can do, by the names that scripts have for it.
//!
//! [`COMMANDS`] is all there is. A new one takes a line there, and a function if it
//! is not just a command of the app.

mod changing;
mod effects;
mod files;
#[cfg(test)]
mod tests;
mod viewing;

use mlua::{Lua, MultiValue, Table, Value};
use sprite_core::Bounds;

use super::{
    super::{App, Command, Dialog, Ink, effects::EffectKind, layout::Section},
    Request,
    access::guard,
    color::Color,
    geometry::{Point, Rectangle, Size},
    host,
    parts::SpriteRef,
};

/// How a command is done.
#[derive(Clone, Copy)]
enum Does {
    /// A command of the app.
    Is(Command),
    /// The same, for what only matters with a window.
    Shows(Command),
    /// Returns whether it was possible.
    Calls(fn(&mut App, &Params) -> bool),
    ShowsBy(fn(&mut App, &Params) -> bool),
    /// Scripts may ask for it, but it is never possible.
    Missing,
}

use Does::{Calls, Is, Missing, Shows, ShowsBy};

/// By their names, in order.
const COMMANDS: &[(&str, Does)] = &[
    ("About", Shows(Command::About)),
    ("AddColor", Calls(changing::add_color)),
    ("AdvancedMode", Shows(Command::ToggleOnlyCanvas)),
    ("Apply", Calls(changing::apply)),
    ("AutocropSprite", Calls(changing::trim)),
    ("BackgroundFromLayer", Calls(changing::background)),
    ("BrightnessContrast", Calls(effects::brightness_contrast)),
    ("Cancel", Calls(changing::cancel)),
    ("CanvasSize", Calls(changing::canvas_size)),
    ("CelOpacity", Calls(changing::cel_opacity)),
    ("CelProperties", Shows(Command::CelProperties)),
    ("ChangeBrush", ShowsBy(viewing::change_brush)),
    ("ChangeColor", Calls(changing::change_color)),
    ("ChangePixelFormat", Calls(changing::color_mode)),
    ("Clear", Calls(changing::clear)),
    ("ClearCel", Is(Command::ClearCels)),
    ("ClearRecentFiles", Is(Command::ClearRecent)),
    ("CloseAllFiles", Calls(files::close_all)),
    ("CloseFile", Calls(files::close)),
    ("ColorCurve", Calls(effects::curve)),
    ("ColorQuantization", Calls(changing::quantize)),
    ("ContiguousFill", ShowsBy(viewing::contiguous)),
    ("ConvertLayer", Calls(changing::convert_layer)),
    ("ConvolutionMatrix", Calls(effects::matrix)),
    ("Copy", Calls(changing::copy)),
    ("CopyCel", Missing),
    ("CopyColors", Calls(changing::copy_colors)),
    ("CopyMerged", Calls(changing::copy_merged)),
    ("CopyPath", ShowsBy(files::copy_path)),
    ("CopyTiles", Calls(changing::copy_tiles)),
    ("CropSprite", Calls(changing::crop)),
    ("Cut", Calls(changing::cut)),
    ("Debugger", Shows(Command::ToggleDebugger)),
    ("DeselectMask", Is(Command::Deselect)),
    ("Despeckle", Calls(effects::despeckle)),
    ("DeveloperConsole", Shows(Command::ToggleConsole)),
    ("DiscardBrush", ShowsBy(viewing::discard_brush)),
    ("DuplicateLayer", Is(Command::DuplicateLayer)),
    ("DuplicateSlice", Calls(changing::duplicate_slice)),
    ("DuplicateSprite", Calls(files::duplicate)),
    ("DuplicateView", Shows(Command::DuplicateView)),
    ("Exit", Calls(files::exit)),
    ("ExportSpriteSheet", Calls(files::export_sheet)),
    ("ExportTileset", Calls(files::export_tileset)),
    ("Eyedropper", ShowsBy(viewing::eyedropper)),
    ("Fill", Is(Command::FillSelection)),
    ("FitScreen", Shows(Command::Fit)),
    ("FlattenLayers", Calls(changing::flatten)),
    ("Flip", Calls(changing::flip)),
    ("FrameProperties", Missing),
    ("FrameTagProperties", ShowsBy(changing::tag_properties)),
    ("FullscreenMode", Shows(Command::ToggleFullScreen)),
    ("FullscreenPreview", Shows(Command::ToggleOnlyPreview)),
    ("GotoFirstFrame", Is(Command::FirstFrame)),
    ("GotoFirstFrameInTag", Calls(changing::first_in_tag)),
    ("GotoFrame", Calls(changing::go_to_frame)),
    ("GotoLastFrame", Is(Command::LastFrame)),
    ("GotoLastFrameInTag", Calls(changing::last_in_tag)),
    ("GotoNextFrame", Is(Command::NextFrame)),
    ("GotoNextFrameWithSameTag", Calls(changing::next_in_tag)),
    ("GotoNextLayer", Is(Command::LayerAbove)),
    ("GotoNextTab", Is(Command::NextTab)),
    ("GotoPreviousFrame", Is(Command::PreviousFrame)),
    ("GotoPreviousFrameWithSameTag", Calls(changing::previous_in_tag)),
    ("GotoPreviousLayer", Is(Command::LayerBelow)),
    ("GotoPreviousTab", Is(Command::PreviousTab)),
    ("GridSettings", Missing),
    ("Home", Missing),
    ("HueSaturation", Calls(effects::hue_saturation)),
    ("ImportSpriteSheet", Calls(files::import_sheet)),
    ("InvertColor", Calls(effects::invert)),
    ("InvertMask", Is(Command::InvertSelection)),
    ("KeyboardShortcuts", Shows(Command::Shortcuts)),
    ("Launch", Missing),
    ("LayerFromBackground", Calls(changing::layer_from_background)),
    ("LayerLock", Is(Command::ToggleLayerLocked)),
    ("LayerOpacity", Calls(changing::layer_opacity)),
    ("LayerProperties", Shows(Command::LayerProperties)),
    ("LayerVisibility", Is(Command::ToggleLayerVisible)),
    ("LinkCels", Is(Command::LinkCels)),
    ("LoadMask", Calls(files::load_mask)),
    ("LoadPalette", Calls(files::load_palette)),
    ("MaskAll", Is(Command::SelectAll)),
    ("MaskByColor", Calls(changing::select_color)),
    ("MaskContent", Is(Command::SelectArtwork)),
    ("MergeDownLayer", Calls(changing::merge_down)),
    ("ModifySelection", Calls(changing::modify_selection)),
    ("MoveCel", Missing),
    ("MoveColors", Calls(changing::move_colors)),
    ("MoveMask", Calls(changing::move_selection)),
    ("MoveTiles", Calls(changing::move_tiles)),
    ("NewBrush", Shows(Command::NewBrush)),
    ("NewFile", Calls(files::new)),
    ("NewFrame", Calls(changing::new_frame)),
    ("NewFrameTag", Shows(Command::NewTag)),
    ("NewLayer", Calls(changing::new_layer)),
    ("NewSpriteFromSelection", Is(Command::SpriteFromSelection)),
    ("OpenBrowser", Missing),
    ("OpenFile", Calls(files::open)),
    ("OpenGroup", Is(Command::ToggleGroupCollapsed)),
    ("OpenInFolder", ShowsBy(files::reveal)),
    ("OpenScriptFolder", Shows(Command::OpenScriptsFolder)),
    ("OpenWithApp", Missing),
    ("Options", Shows(Command::Settings)),
    ("Outline", Calls(effects::outline)),
    ("PaletteEditor", Missing),
    ("PaletteSize", Calls(changing::palette_size)),
    ("Paste", Calls(changing::paste)),
    ("PasteText", Shows(Command::InsertText)),
    ("PixelPerfectMode", ShowsBy(viewing::pixel_perfect)),
    ("PlayAnimation", Shows(Command::Play)),
    ("PlayPreviewAnimation", Shows(Command::PlayPreview)),
    ("Redo", Is(Command::Redo)),
    ("Refresh", Calls(viewing::refresh)),
    ("Register", Missing),
    ("RemoveFrame", Is(Command::DeleteFrame)),
    ("RemoveFrameTag", Calls(changing::remove_tag)),
    ("RemoveLayer", Is(Command::DeleteLayer)),
    ("RemoveSlice", Calls(changing::remove_slice)),
    ("ReopenClosedFile", Is(Command::ReopenTab)),
    ("RepeatLastExport", Shows(Command::RepeatExport)),
    ("ReplaceColor", Calls(effects::replace_color)),
    ("ReselectMask", Is(Command::Reselect)),
    ("ReverseFrames", Is(Command::ReverseFrames)),
    ("Rotate", Calls(changing::rotate)),
    ("RunCommand", Shows(Command::RunByName)),
    ("RunScript", Calls(files::run_script)),
    ("SaveFile", Calls(files::save)),
    ("SaveFileAs", Calls(files::save_as)),
    ("SaveFileCopyAs", Calls(files::save_copy)),
    ("SaveMask", Calls(files::save_mask)),
    ("SavePalette", Calls(files::save_palette)),
    ("Screenshot", Missing),
    ("Scroll", ShowsBy(viewing::scroll)),
    ("ScrollCenter", ShowsBy(viewing::center)),
    ("SelectPaletteColors", Calls(changing::select_palette_colors)),
    ("SelectTile", Missing),
    ("SelectionAsGrid", Is(Command::SelectionAsGrid)),
    ("SetColorSelector", ShowsBy(viewing::color_selector)),
    ("SetInkType", ShowsBy(viewing::ink)),
    ("SetLoopSection", Calls(changing::loop_section)),
    ("SetPalette", Missing),
    ("SetPaletteEntrySize", ShowsBy(viewing::swatch_size)),
    ("SetPlaybackSpeed", ShowsBy(viewing::playback_speed)),
    ("SetSameInk", Missing),
    ("ShowAutoGuides", Shows(Command::ToggleGuides)),
    ("ShowBrushPreview", Missing),
    ("ShowBrushPreviewInPreview", Missing),
    ("ShowExtras", Missing),
    ("ShowGrid", Is(Command::ToggleGrid)),
    ("ShowLayerEdges", Shows(Command::ToggleArtworkEdges)),
    ("ShowMenu", Missing),
    ("ShowOnionSkin", Shows(Command::ToggleOnionSkin)),
    ("ShowPixelGrid", Shows(Command::TogglePixelGrid)),
    ("ShowSelectionEdges", Shows(Command::ToggleSelectionEdges)),
    ("ShowSlices", Shows(Command::ToggleSlices)),
    ("ShowTileNumbers", Shows(Command::ToggleTileNumbers)),
    ("SliceProperties", Shows(Command::SliceProperties)),
    ("SnapToGrid", Is(Command::ToggleSnap)),
    ("SoloLayer", Is(Command::SoloLayer)),
    ("SpriteProperties", Shows(Command::SpriteProperties)),
    ("SpriteSize", Calls(changing::sprite_size)),
    ("Stroke", Is(Command::StrokeSelection)),
    ("SwapCheckerboardColors", ShowsBy(viewing::swap_checkerboard)),
    ("SwitchColors", Is(Command::SwapColors)),
    ("SymmetryMode", ShowsBy(viewing::symmetry)),
    ("TiledMode", Calls(viewing::tiled)),
    ("TilesetMode", ShowsBy(viewing::tileset_mode)),
    ("Timeline", ShowsBy(viewing::timeline)),
    ("ToggleOtherLayersOpacity", Shows(Command::ToggleDimming)),
    ("TogglePlayAll", Shows(Command::TogglePlayAllFrames)),
    ("TogglePlayOnce", Missing),
    ("TogglePlaySubtags", Shows(Command::TogglePlayInnerTags)),
    ("TogglePreview", Shows(Command::ToggleSection(Section::Preview))),
    ("ToggleRewindOnStop", Shows(Command::ToggleReturnOnStop)),
    ("ToggleTilesMode", Calls(viewing::tiles_mode)),
    ("ToggleTimelineThumbnails", Missing),
    ("ToggleWorkspaceLayout", Missing),
    ("Undo", Is(Command::Undo)),
    ("UndoHistory", Shows(Command::ToggleSection(Section::History))),
    ("UnlinkCel", Is(Command::UnlinkCels)),
    ("WidgetZoo", Missing),
    ("Zoom", ShowsBy(viewing::zoom)),
];

/// Those that there needs to be no sprite for.
const WITHOUT_SPRITE: &[&str] = &[
    "AdvancedMode", "ChangeBrush", "ChangeColor", "ClearRecentFiles", "ContiguousFill", "Debugger", "DeveloperConsole", "DiscardBrush",
    "Exit", "FullscreenMode", "KeyboardShortcuts", "NewFile", "OpenFile", "OpenScriptFolder", "Options", "PixelPerfectMode",
    "Refresh", "ReopenClosedFile", "RunCommand", "RunScript", "SetColorSelector", "SetInkType", "SetPaletteEntrySize",
    "SwapCheckerboardColors", "SwitchColors", "Timeline",
];

/// Something that a command was told.
#[derive(Clone)]
enum Given {
    Flag(bool),
    Number(f64),
    Text(String),
    Color(Ink),
    Point(Point),
    Size(Size),
    Area(Bounds),
    /// With names, if they have any.
    Table(Vec<(Option<String>, Given)>),
}

/// How deep tables may be in each other.
const DEEPEST: usize = 4;
const MOST: usize = 10_000;

impl Given {
    /// Takes it out of Lua, as that can't be used while a command is run.
    fn of(value: Value, depth: usize) -> mlua::Result<Option<Self>> {
        Ok(Some(match value {
            Value::Boolean(flag) => Self::Flag(flag),
            Value::Integer(number) => Self::Number(number as f64),
            Value::Number(number) => Self::Number(number),
            Value::String(text) => Self::Text(text.to_string_lossy()),
            Value::UserData(data) if data.is::<Point>() => Self::Point(*data.borrow()?),
            Value::UserData(data) if data.is::<Size>() => Self::Size(*data.borrow()?),
            Value::UserData(data) if data.is::<Rectangle>() => Self::Area(data.borrow::<Rectangle>()?.0),
            Value::UserData(data) if data.is::<Color>() => Self::Color(ink(*data.borrow::<Color>()?)?),
            Value::Table(table) if depth < DEEPEST => {
                let mut parts = Vec::new();
                for pair in table.pairs::<Value, Value>().take(MOST) {
                    let (name, value) = pair?;
                    let name = name.as_string().map(|name| name.to_string_lossy());
                    parts.extend(Self::of(value, depth + 1)?.map(|value| (name, value)));
                }
                Self::Table(parts)
            }
            _ => return Ok(None),
        }))
    }

    fn number(&self) -> Option<f64> {
        let number = match self {
            Self::Number(number) => *number,
            Self::Text(text) => text.trim().parse().ok()?,
            Self::Flag(flag) => f64::from(u8::from(*flag)),
            _ => return None,
        };
        number.is_finite().then_some(number)
    }

    /// The numbers in a table, by name or by place.
    fn numbers<const N: usize>(&self, names: [&[&str]; N]) -> Option<[i32; N]> {
        let Self::Table(parts) = self else {
            return None;
        };
        let mut found = [0; N];
        let mut place = 0;
        for (name, value) in parts {
            let index = match name {
                Some(name) => names.iter().position(|names| names.contains(&name.as_str())),
                None => Some(place).filter(|place| *place < N),
            };
            place += usize::from(name.is_none());
            if let Some((index, number)) = index.zip(value.number()) {
                found[index] = number as i32;
            }
        }
        Some(found)
    }
}

/// The color with its place in the palette, if it was given by that.
pub(super) fn ink(color: Color) -> mlua::Result<Ink> {
    let index = match color {
        Color::Index(index) => Some(index),
        _ => None,
    };
    let color = color.rgba()?;
    host::with(|app| {
        let is_nothing = index.is_some_and(|index| app.document().sprite().is_transparent_index(index));
        Ok(Ink { color: if is_nothing { sprite_core::TRANSPARENT } else { color }, index })
    })
}

/// What a command was told, by name.
pub(super) struct Params {
    given: Vec<(String, Given)>,
    /// Whether there is a window to ask in.
    window: bool,
}

impl Params {
    fn of(value: Value) -> mlua::Result<Self> {
        let window = host::with(|app| Ok(!app.scripts.headless))?;
        let given = match Given::of(value, 0)? {
            Some(Given::Table(parts)) => parts.into_iter().filter_map(|(name, value)| Some((name?, value))).collect(),
            _ => Vec::new(),
        };
        Ok(Self { given, window })
    }

    fn get(&self, name: &str) -> Option<&Given> {
        self.given.iter().find(|(other, _)| other == name).map(|(_, value)| value)
    }

    fn has(&self, name: &str) -> bool {
        self.get(name).is_some()
    }

    /// Whether to open a dialog, which is what most commands do unless told not to.
    fn asks(&self) -> bool {
        self.window && self.flag("ui").unwrap_or(true)
    }

    fn flag(&self, name: &str) -> Option<bool> {
        match self.get(name)? {
            Given::Flag(flag) => Some(*flag),
            Given::Number(number) => Some(*number != 0.0),
            Given::Text(text) => Some(text == "1" || text == "true"),
            _ => Some(true),
        }
    }

    fn is_on(&self, name: &str) -> bool {
        self.flag(name).unwrap_or(false)
    }

    fn number(&self, name: &str) -> Option<f64> {
        self.get(name)?.number()
    }

    fn whole(&self, name: &str) -> Option<i32> {
        self.number(name).map(|number| number as i32)
    }

    /// Text that is not empty.
    fn text(&self, name: &str) -> Option<String> {
        let text = match self.get(name)? {
            Given::Text(text) => text.clone(),
            Given::Number(number) => number.to_string(),
            _ => return None,
        };
        Some(text).filter(|text| !text.is_empty())
    }

    /// Which one of several it is, by name or by number.
    fn choice(&self, name: &str, names: &[&str]) -> Option<usize> {
        match self.get(name)? {
            Given::Number(number) => Some(*number as usize).filter(|place| *place < names.len()),
            Given::Text(text) => names.iter().position(|name| name == text),
            _ => None,
        }
    }

    fn ink(&self, name: &str) -> Option<Ink> {
        let given = self.get(name)?;
        match given {
            Given::Color(ink) => Some(*ink),
            _ => {
                let [r, g, b, a] = given.numbers([&["r", "red"], &["g", "green"], &["b", "blue"], &["a", "alpha"]])?;
                let Given::Table(parts) = given else { return None };
                let has_alpha = parts.len() > 3 || parts.iter().any(|(name, _)| matches!(name.as_deref(), Some("a" | "alpha")));
                let color = [r, g, b, if has_alpha { a } else { 255 }].map(|part| part.clamp(0, 255) as u8);
                Some(Ink { color, index: None })
            }
        }
    }

    fn area(&self, name: &str) -> Option<Bounds> {
        if let Given::Area(bounds) = self.get(name)? {
            return Some(*bounds);
        }
        let [x, y, width, height] = self.get(name)?.numbers([&["x"], &["y"], &["width", "w"], &["height", "h"]])?;
        Some(Bounds { x, y, width, height })
    }

    fn size(&self, name: &str) -> Option<(i32, i32)> {
        match self.get(name)? {
            Given::Size(Size { width, height }) => Some((*width, *height)),
            Given::Point(Point { x, y }) => Some((*x, *y)),
            other => other.numbers([&["width", "w"], &["height", "h"]]).map(|[width, height]| (width, height)),
        }
    }
}

fn find(name: &str) -> Option<Does> {
    COMMANDS.binary_search_by_key(&name, |(name, _)| name).ok().map(|place| COMMANDS[place].1)
}

impl App {
    /// Brings what drawing and commands go by up to date, which is otherwise done
    /// for each frame.
    pub(super) fn settle_for_scripts(&mut self) {
        let cels = self.selected_cels();
        let doc = &mut self.project.doc;
        doc.set_background_color(self.secondary.color);
        doc.set_chosen_cels(cels);
        doc.set_opaque(self.selection_settings.opaque());
        doc.set_tileset_mode(self.tileset_mode);
        let (matching, rough) = self.conversion.matching();
        sprite_core::match_colors_by(matching, rough);
    }

    fn can_do(&self, name: &str) -> bool {
        let has_window = !self.scripts.headless;
        let has_sprite = SpriteRef::active(self).is_some() || WITHOUT_SPRITE.contains(&name);
        has_sprite && match find(name) {
            Some(Is(command)) => self.can_run(command),
            Some(Shows(command)) => has_window && self.can_run(command),
            Some(Calls(_)) => true,
            Some(ShowsBy(_)) => has_window,
            Some(Missing) | None => false,
        }
    }

    /// Returns whether it worked, and what to wait for if the app asks something.
    fn do_for_script(&mut self, name: &str, params: &Params) -> (bool, Option<Request>) {
        if !self.can_do(name) {
            return (false, None);
        }
        // The keys may be for a list, but scripts are about the sprite.
        self.files.has_keys = false;
        self.swatches.drop_keys();
        self.tile_picks.picks.has_keys = false;
        // While a script runs there may be the dialog that says so.
        let running = self.dialog.take();
        self.settle_for_scripts();
        let mut worked = true;
        match find(name) {
            Some(Is(command) | Shows(command)) => {
                let ctx = self.ctx.clone();
                self.run(command, &ctx);
            }
            Some(Calls(run) | ShowsBy(run)) => worked = run(self, params),
            Some(Missing) | None => worked = false,
        }
        if let Some(Dialog::Message(_)) = &self.dialog
            && let Some(Dialog::Message(text)) = self.dialog.take()
        {
            self.scripts.print(text, true);
            worked = false;
        }
        if self.scripts.headless {
            self.dialog = None;
        }
        if self.asks_something() || self.asked_to_paste() {
            return (worked, Some(Request::Dialog));
        }
        self.project.doc.commit();
        self.project.doc.set_step_name("");
        self.dialog = running;
        (worked, None)
    }
}

/// What scripts call a command of the app, if they know it.
pub(super) fn name_of(command: Command) -> Option<&'static str> {
    names().find(|(other, _)| *other == command).map(|(_, name)| name)
}

/// The command of the app that they call something.
pub(super) fn named(name: &str) -> Option<Command> {
    names().find(|(_, other)| *other == name).map(|(command, _)| command)
}

fn names() -> impl Iterator<Item = (Command, &'static str)> {
    // Those that do more for scripts than for the user.
    let others = [
        (Command::Save, "SaveFile"),
        (Command::SaveAs, "SaveFileAs"),
        (Command::CloseTab, "CloseFile"),
        (Command::CloseAllTabs, "CloseAllFiles"),
        (Command::New, "NewFile"),
        (Command::Open, "OpenFile"),
        (Command::Undo, "Undo"),
        (Command::Cut, "Cut"),
        (Command::Copy, "Copy"),
        (Command::CopyMerged, "CopyMerged"),
        (Command::Paste, "Paste"),
        (Command::Clear, "Clear"),
        (Command::ResizeSprite, "SpriteSize"),
        (Command::ResizeCanvas, "CanvasSize"),
        (Command::CropToSelection, "CropSprite"),
        (Command::NewLayer, "NewLayer"),
        (Command::NewFrame, "NewFrame"),
        (Command::Quit, "Exit"),
    ];
    let own = COMMANDS.iter().filter_map(|(name, does)| match does {
        Is(other) | Shows(other) => Some((*other, *name)),
        _ => None,
    });
    others.into_iter().chain(own)
}

pub(super) fn install(lua: &Lua, host: &Table) -> mlua::Result<()> {
    host.set("has_command", lua.create_function(|_, name: String| Ok(find(&name).is_some()))?)?;
    host.set("can_command", lua.create_function(|_, name: String| host::with(|app| Ok(app.can_do(&name))))?)?;
    host.set("run_command", lua.create_function(|lua, (name, params): (String, Value)| {
        let params = Params::of(params)?;
        let need = host::with(|app| {
            // Without a window all is allowed.
            if app.scripts.headless || !app.can_do(&name) {
                return Ok(None);
            }
            app.project.doc.commit();
            files::reach(app, &name, &params)
        })?;
        let run = || {
            let (worked, request) = host::with(|app| Ok(app.do_for_script(&name, &params)))?;
            let request = request.map_or(Ok(Value::Nil), |request| lua.create_userdata(request).map(Value::UserData))?;
            Ok(MultiValue::from_vec(vec![Value::Boolean(worked), request]))
        };
        match need {
            Some(need) => guard(lua, need, run),
            None => run(),
        }
    })?)
}
