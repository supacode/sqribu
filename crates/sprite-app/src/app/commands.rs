//! What can be done from menus and with keys. The menu bar, the context menus,
//! the hints on buttons and the list of shortcuts all take it from here.

use eframe::egui::{
    self, Event, Key, KeyboardShortcut, Modifiers, Popup,
};
use egui_phosphor::regular as icon;
use sprite_core::{Color, Matching, PaletteOrder, Tile, Reshape, TilesetMode, Transform};

use super::{
    App, Section, Tool,
    effects::EffectKind,
    menu::{Entry, Menu},
    playback::speed_label,
    open_with::With,
    second_view::ViewSide,
    screenshot::Screenshot,
    extensions::Look,
    viewer::ViewerSetting,
    symmetry::Axis,
    swatches::SwatchSize, tilesets,
    timeline_clipboard::Part,
};

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Command {
    New,
    Open,
    /// To work on what is in it, in the Files section.
    OpenFolder,
    CloseFolder,
    /// One of those opened last, by its place.
    OpenRecent(usize),
    OpenRecentFolder(usize),
    ClearRecent,
    /// The file of the sprite, in another program.
    OpenWith(With),
    ReopenTab,
    /// Makes frames of the cells of a sprite sheet.
    ImportSheet,
    Save,
    SaveAs,
    ExportFrame,
    /// As a series of images.
    ExportFrames,
    ExportGif,
    ExportSheet,
    ExportTileset,
    /// With the same settings and files.
    RepeatExport,
    /// One of the user's folder, by its place.
    RunScript(usize),
    /// One that an extension has added, by its place.
    RunExtension(usize),
    RunScriptFile,
    RunLastScript,
    OpenScriptsFolder,
    RescanScripts,
    Extensions,
    /// What scripts print, and a field to run a line.
    ToggleConsole,
    /// Goes through scripts line by line.
    ToggleDebugger,
    CloseTab,
    CloseAllTabs,
    NextTab,
    PreviousTab,
    Quit,

    Undo,
    Redo,
    Cut,
    Copy,
    /// Of all visible layers.
    CopyMerged,
    /// Whole cels, frames or layers that are selected.
    CopyPart(Part),
    CutPart(Part),
    Paste,
    PasteAsSprite,
    PasteAsLayer,
    PasteAsReference,
    /// As pixels to be put into place.
    InsertText,
    Clear,
    /// With the left color, or the tile to place.
    FillSelection,
    /// The same for its edge.
    StrokeSelection,
    SelectAll,
    Deselect,
    Reselect,
    InvertSelection,
    ReshapeSelection(Reshape),
    LoadSelection,
    SaveSelection,
    SelectColorRange,
    /// All that is not transparent on the selected layers.
    SelectArtwork,
    /// Moves what is selected, by pixels or tiles.
    Nudge {
        x: i32,
        y: i32,
    },
    /// Of what is selected, or the active layer.
    Transform(Transform),
    /// The same. What goes over an edge comes in at the opposite one.
    ShiftAround { x: i32, y: i32 },
    ToggleRightClickMenus,

    Tool(Tool),
    SmallerBrush,
    LargerBrush,
    /// By a few degrees.
    TurnBrush { clockwise: bool },
    /// Of what is selected, or dragged over next.
    NewBrush,
    /// A saved one, by its place.
    UseBrush(usize),
    /// Of a brush made of pixels.
    TransformBrush(Transform),

    /// Takes the colour or tile that the canvas menu is about.
    Pick {
        secondary: bool,
    },
    SwapColors,
    CopyHex(Color),
    AddToPalette(Color),
    /// Draws with a palette entry.
    UsePaletteColor {
        index: usize,
        secondary: bool,
    },
    /// Draws with a color that need not be in the palette.
    UseColor {
        color: Color,
        secondary: bool,
    },
    EditPaletteColor(usize),
    /// Without a place, it is for the chosen one.
    NameColor(Option<usize>),
    DeletePaletteColor(usize),
    /// All that are selected, or the one to draw with.
    DeleteColors,
    CutColors,
    CopyColors,
    /// After a color, or else after what is selected or at the end.
    PasteColors { after: Option<usize> },
    /// Whether indexed artwork looks the same after moving colors.
    ToggleKeepArtwork,
    /// Gives the artwork the entries that look like the former ones.
    RemapArtwork,
    /// Changes the colors between the first and the last selected one.
    ColorGradient { by_hue: bool },
    SwatchSize(SwatchSize),
    /// Those that the artwork has, or all others.
    SelectColors { used: bool },
    /// Whether every layer has an ID that is saved with it.
    ToggleLayerIds,
    ConvertToIndexed,
    ConvertToRgb,
    ConvertToGray,
    MatchColorsBy(Matching),
    ToggleRoughMatching,
    PalettePresets,
    SavePreset,
    /// Has new sprites start with the palette.
    SaveDefaultPalette,
    LoadDefaultPalette,
    LoadPalette,
    SavePalette,
    PaletteFromSprite,
    PaletteSize,
    /// Gives the selected frames a palette of their own.
    SeparatePalette,
    /// Has them share the one of the frame before.
    JoinPalette,
    SortPalette(PaletteOrder),
    ReversePalette,

    Effect(EffectKind),

    /// Into a new tab.
    DuplicateSprite { merged: bool },
    SpriteFromSelection,
    SpriteProperties,
    ResizeSprite,
    ResizeCanvas,
    CropToSelection,
    Trim,
    /// The same, but by whole cells of the grid.
    TrimToGrid,
    /// Of everything, along with the canvas.
    TransformSprite(Transform),

    // These are about the selected layers, or the active one.
    NewLayer,
    NewTilemap,
    /// With a picture from a file.
    NewReference,
    FitReference,
    RenameLayer,
    /// Its color, text and custom properties.
    LayerProperties,
    DuplicateLayer,
    /// With what is selected of the artwork.
    LayerFromSelection { cut: bool },
    MergeLayers,
    FlattenLayers { visible_only: bool },
    SoloLayer,
    MakeBackground,
    /// Cuts the layer into tiles.
    MakeTilemap,
    /// Makes the background or a tilemap a layer like the others.
    MakePlain,
    ToggleLayerVisible,
    ToggleLayerLocked,
    ToggleLayerContinuous,
    ToggleGroupCollapsed,
    Group,
    Ungroup,
    DeleteLayer,
    LayerAbove,
    LayerBelow,
    SelectLayer(usize),

    // These are about the active frame.
    NewFrame,
    NewEmptyFrame,
    UseDurationForAll,
    DeleteFrame,
    // About the selected cels.
    DuplicateCels { linked: bool },
    LinkCels,
    UnlinkCels,
    ClearCels,
    CelForward,
    CelBackward,
    ResetCelOrder,
    CelProperties,
    /// On all layers.
    ReverseFrames,
    ReverseCels,
    PreviousFrame,
    NextFrame,
    FirstFrame,
    LastFrame,
    GoToFrame(usize),
    /// Which one to go to.
    AskForFrame,
    Play,
    PlayOnce,
    /// Those that are selected, without a tag for them. Or ends that.
    LoopFrames,
    /// In percent.
    PlaybackSpeed(u16),
    TogglePlayAllFrames,
    TogglePlayInnerTags,
    ToggleReturnOnStop,
    PlayPreview,
    SetUpPreview(ViewerSetting),
    ZoomPreview { closer: bool },
    FitPreview,
    ToggleFullScreen,
    ToggleOnlyCanvas,
    ToggleOnlyPreview,
    Screenshot(Screenshot),
    NewTag,
    EditTag(usize),
    DeleteTag(usize),

    SelectSlices,
    DeselectSlices,
    // These are about the selected slices.
    RenameSlice,
    DuplicateSlice,
    ToggleNineSlice,
    TogglePivot,
    ChangeSliceFromHere,
    ExportSlice,
    SliceProperties,
    DeleteSlice,

    // These are about the tile to place, or several that are selected.
    FlipTileX,
    FlipTileY,
    SwapTileAxes,
    CutTiles,
    CopyTiles,
    /// After what is selected, or at the end.
    PasteTiles,
    DeleteTiles,
    TileProperties,
    /// Those that the tilemaps have, or all others.
    SelectTiles { used: bool },
    /// What drawing pixels does to the tiles.
    TilesetMode(TilesetMode),
    TilesetProperties,
    DuplicateTileset,
    DeleteTileset,
    /// All of them, whether they are used or not.
    Tilesets,

    ZoomIn,
    ZoomOut,
    Fit,
    ToggleTimeline,
    /// Whether the layers that are not selected are fainter.
    ToggleDimming,
    ToggleOnionSkin,
    ToggleMirror(Axis),
    /// Repeats the sprite left and right, or up and down.
    ToggleTiled { across: bool },
    ToggleGrid,
    TogglePixelGrid,
    ToggleSnap,
    /// Whether pixels are mixed when zoomed out.
    ToggleSmooth,
    ToggleFlash,
    /// How it looks behind the sprite.
    Checkerboard,
    /// Whether there is a line around the artwork of the active cel.
    ToggleArtworkEdges,
    ToggleSecondView(ViewSide),
    DuplicateView,
    ToggleGuides,
    ToggleSelectionEdges,
    /// Whether they show with every tool.
    ToggleSlices,
    ToggleTileNumbers,
    SelectionAsGrid,
    ToggleSection(Section),
    /// Undoes or redoes until so many steps are left.
    GoToStep(usize),
    /// One that has a name, by its place.
    UseLayout(usize),
    SaveLayout,
    DeleteLayout,
    /// Puts what is on the left to the right.
    MirrorLayout,
    ResetLayout,
    ToggleLightMode,
    UseLook(Look),
    Shortcuts,
    /// Asks which one, by its name.
    RunByName,
    Settings,
    RecoverWork,
}

/// In the order that menus have them.
pub(super) const TRANSFORMS: [Transform; 5] = [
    Transform::FlipX,
    Transform::FlipY,
    Transform::Clockwise,
    Transform::Counterclockwise,
    Transform::HalfTurn,
];

/// How far the arrow keys move the selection with Shift.
const FAR: i32 = 8;

const fn key(key: Key) -> KeyboardShortcut {
    KeyboardShortcut::new(Modifiers::NONE, key)
}

const fn shift(key: Key) -> KeyboardShortcut {
    KeyboardShortcut::new(Modifiers::SHIFT, key)
}

const fn alt(key: Key) -> KeyboardShortcut {
    KeyboardShortcut::new(Modifiers::ALT, key)
}

const fn ctrl(key: Key) -> KeyboardShortcut {
    KeyboardShortcut::new(Modifiers::CTRL, key)
}

const fn command(key: Key) -> KeyboardShortcut {
    KeyboardShortcut::new(Modifiers::COMMAND, key)
}

const fn command_shift(key: Key) -> KeyboardShortcut {
    KeyboardShortcut::new(Modifiers::COMMAND.plus(Modifiers::SHIFT), key)
}

const fn command_alt(key: Key) -> KeyboardShortcut {
    KeyboardShortcut::new(Modifiers::COMMAND.plus(Modifiers::ALT), key)
}

/// The key that people expect to delete with, and the other one. What says
/// "delete" on Apple's keyboards is Backspace.
const DELETE: [Key; 2] = if cfg!(target_os = "macos") {
    [Key::Backspace, Key::Delete]
} else {
    [Key::Delete, Key::Backspace]
};

pub(super) type Binding = (Command, &'static [KeyboardShortcut]);

/// Every shortcut, in the groups that the list of them has. Menus show the
/// first one of each command.
const BINDINGS: &[(&str, &[Binding])] = &[
    (
        "File",
        &[
            (Command::New, &[command(Key::N)]),
            (Command::Open, &[command(Key::O)]),
            (Command::OpenFolder, &[command_shift(Key::O)]),
            (Command::ReopenTab, &[command_shift(Key::T)]),
            (Command::Save, &[command(Key::S)]),
            (Command::SaveAs, &[command_shift(Key::S)]),
            (Command::ExportFrame, &[command_shift(Key::E)]),
            (Command::ExportGif, &[command_alt(Key::E)]),
            (Command::ExportSheet, &[command(Key::E)]),
            (Command::RepeatExport, &[command_shift(Key::X)]),
            (Command::CloseTab, &[command(Key::W)]),
            (Command::CloseAllTabs, &[command_shift(Key::W)]),
            (Command::NextTab, &[ctrl(Key::Tab)]),
            (
                Command::PreviousTab,
                &[KeyboardShortcut::new(
                    Modifiers::CTRL.plus(Modifiers::SHIFT),
                    Key::Tab,
                )],
            ),
            (Command::Settings, &[command(Key::Comma)]),
            (Command::Quit, &[command(Key::Q)]),
        ],
    ),
    (
        "Edit",
        &[
            (Command::Undo, &[command(Key::Z)]),
            (Command::Redo, &[command_shift(Key::Z), command(Key::Y)]),
            (Command::Cut, &[command(Key::X)]),
            (Command::Copy, &[command(Key::C)]),
            (Command::CopyMerged, &[command_shift(Key::C)]),
            (Command::Paste, &[command(Key::V)]),
            (Command::PasteAsSprite, &[command_shift(Key::V)]),
            (Command::Clear, &[key(DELETE[0]), key(DELETE[1])]),
            (Command::FillSelection, &[key(Key::F)]),
            (Command::SelectAll, &[command(Key::A)]),
            (Command::Deselect, &[command(Key::D)]),
            (Command::Reselect, &[command_shift(Key::D)]),
            (Command::InvertSelection, &[command_shift(Key::I)]),
            (Command::Transform(Transform::FlipX), &[shift(Key::H)]),
            (Command::Transform(Transform::FlipY), &[shift(Key::V)]),
        ],
    ),
    (
        "Tools",
        &[
            (Command::Tool(Tool::Pencil), &[key(Key::B)]),
            (Command::Tool(Tool::Spray), &[shift(Key::B)]),
            (Command::Tool(Tool::Eraser), &[key(Key::E)]),
            (Command::Tool(Tool::Line), &[key(Key::L)]),
            (Command::Tool(Tool::Curve), &[key(Key::K)]),
            (Command::Tool(Tool::Rectangle), &[key(Key::U)]),
            (Command::Tool(Tool::Ellipse), &[shift(Key::U)]),
            (Command::Tool(Tool::Contour), &[key(Key::D)]),
            (Command::Tool(Tool::Polygon), &[shift(Key::D)]),
            (Command::Tool(Tool::Fill), &[key(Key::G)]),
            (Command::Tool(Tool::Gradient), &[shift(Key::G)]),
            (Command::Tool(Tool::Blur), &[key(Key::R)]),
            (Command::Tool(Tool::Text), &[key(Key::T)]),
            (Command::Tool(Tool::Eyedropper), &[key(Key::I)]),
            (Command::Tool(Tool::Marquee), &[key(Key::M)]),
            (Command::Tool(Tool::EllipseMarquee), &[shift(Key::M)]),
            (Command::Tool(Tool::Lasso), &[key(Key::Q)]),
            (Command::Tool(Tool::PolygonLasso), &[shift(Key::Q)]),
            (Command::Tool(Tool::Wand), &[key(Key::W)]),
            (Command::Tool(Tool::Move), &[key(Key::V)]),
            (Command::Tool(Tool::Slice), &[key(Key::S)]),
            (Command::Tool(Tool::Zoom), &[key(Key::Z)]),
            (Command::Tool(Tool::Hand), &[key(Key::H)]),
            (Command::SmallerBrush, &[key(Key::OpenBracket)]),
            (Command::LargerBrush, &[key(Key::CloseBracket)]),
            (Command::TurnBrush { clockwise: false }, &[alt(Key::OpenBracket)]),
            (Command::TurnBrush { clockwise: true }, &[alt(Key::CloseBracket)]),
            (Command::NewBrush, &[command(Key::B)]),
            (Command::TransformBrush(Transform::Clockwise), &[shift(Key::R)]),
            (Command::SwapColors, &[key(Key::X)]),
        ],
    ),
    (
        "Sprite",
        &[
            (Command::SpriteFromSelection, &[command_alt(Key::N)]),
            (Command::SpriteProperties, &[command(Key::P)]),
            (Command::ResizeSprite, &[command_alt(Key::I)]),
            (Command::ResizeCanvas, &[key(Key::C)]),
        ],
    ),
    (
        "Effects",
        &[
            (Command::Effect(EffectKind::ReplaceColor), &[command(Key::R)]),
            (Command::Effect(EffectKind::Invert), &[command(Key::I)]),
            (Command::Effect(EffectKind::HueSaturation), &[command(Key::U)]),
            (Command::Effect(EffectKind::Curve), &[key(Key::F10)]),
            (Command::Effect(EffectKind::Outline), &[shift(Key::O)]),
            (Command::Effect(EffectKind::Matrix), &[key(Key::F9)]),
        ],
    ),
    (
        "Layers",
        &[
            (Command::NewLayer, &[shift(Key::N)]),
            (Command::NewTilemap, &[shift(Key::T)]),
            (Command::RenameLayer, &[key(Key::F2)]),
            (Command::LayerProperties, &[shift(Key::F2)]),
            (Command::DuplicateLayer, &[command(Key::J)]),
            (Command::LayerFromSelection { cut: true }, &[command_shift(Key::J)]),
            (Command::MergeLayers, &[alt(Key::E)]),
            (Command::SoloLayer, &[alt(Key::X)]),
            (Command::ToggleDimming, &[shift(Key::F7)]),
            (Command::ToggleLayerVisible, &[shift(Key::X)]),
            (Command::ToggleLayerLocked, &[shift(Key::L)]),
            (Command::Group, &[command(Key::G)]),
            (Command::Ungroup, &[command_shift(Key::G)]),
            (
                Command::DeleteLayer,
                &[command(DELETE[0]), command(DELETE[1])],
            ),
            (Command::LayerAbove, &[key(Key::ArrowUp)]),
            (Command::LayerBelow, &[key(Key::ArrowDown)]),
        ],
    ),
    (
        "Animation",
        &[
            (Command::Play, &[key(Key::Enter)]),
            (Command::PlayOnce, &[shift(Key::Enter)]),
            (Command::PlayPreview, &[key(Key::F7)]),
            (Command::PreviousFrame, &[key(Key::ArrowLeft)]),
            (Command::NextFrame, &[key(Key::ArrowRight)]),
            (Command::FirstFrame, &[key(Key::Home)]),
            (Command::LastFrame, &[key(Key::End)]),
            (Command::AskForFrame, &[alt(Key::G)]),
            (Command::NewFrame, &[alt(Key::N)]),
            (Command::NewEmptyFrame, &[alt(Key::B)]),
            (Command::DeleteFrame, &[alt(Key::C)]),
            (Command::DuplicateCels { linked: false }, &[alt(Key::D)]),
            (Command::DuplicateCels { linked: true }, &[alt(Key::M)]),
            (Command::CelForward, &[alt(Key::ArrowUp)]),
            (Command::CelBackward, &[alt(Key::ArrowDown)]),
            (Command::NewTag, &[alt(Key::T)]),
        ],
    ),
    (
        "View",
        &[
            // Plus often is on the key of the equals sign, with Shift.
            (Command::ZoomIn, &[command(Key::Equals), command(Key::Plus)]),
            (Command::ZoomOut, &[command(Key::Minus)]),
            (Command::Fit, &[command(Key::Num0)]),
            // There the system has Ctrl Cmd F for it.
            #[cfg(not(target_os = "macos"))]
            (Command::ToggleFullScreen, &[key(Key::F11)]),
            (Command::ToggleOnlyCanvas, &[command(Key::F)]),
            (Command::ToggleOnlyPreview, &[key(Key::F8)]),
            (Command::ToggleTimeline, &[command(Key::T)]),
            (Command::ToggleOnionSkin, &[key(Key::F3)]),
            (Command::ToggleGrid, &[command(Key::Quote)]),
            (Command::TogglePixelGrid, &[command_shift(Key::Quote)]),
            (Command::ToggleSnap, &[shift(Key::S)]),
            (Command::RunByName, &[ctrl(Key::Space)]),
            (Command::Shortcuts, &[command(Key::Slash), key(Key::F1)]),
        ],
    ),
];

/// Moving the selection or a layer, which the list of shortcuts sums up. Without Shift,
/// see [`App::in_context`].
pub(super) const NUDGES: &[Binding] = &[
    (Command::Nudge { x: -FAR, y: 0 }, &[shift(Key::ArrowLeft)]),
    (Command::Nudge { x: FAR, y: 0 }, &[shift(Key::ArrowRight)]),
    (Command::Nudge { x: 0, y: -FAR }, &[shift(Key::ArrowUp)]),
    (Command::Nudge { x: 0, y: FAR }, &[shift(Key::ArrowDown)]),
];

/// Bringing back saved brushes, also summed up.
pub(super) const BRUSHES: &[Binding] = &[
    (Command::UseBrush(0), &[alt(Key::Num1)]),
    (Command::UseBrush(1), &[alt(Key::Num2)]),
    (Command::UseBrush(2), &[alt(Key::Num3)]),
    (Command::UseBrush(3), &[alt(Key::Num4)]),
    (Command::UseBrush(4), &[alt(Key::Num5)]),
    (Command::UseBrush(5), &[alt(Key::Num6)]),
    (Command::UseBrush(6), &[alt(Key::Num7)]),
    (Command::UseBrush(7), &[alt(Key::Num8)]),
    (Command::UseBrush(8), &[alt(Key::Num9)]),
];
pub(super) const SAVED_BRUSHES: &[(&str, &str)] = &[("Use a saved brush", "Alt 1 to 9")];

pub(super) const SELECTED_FRAMES: &[(&str, &str)] = &[("Loop them", "F2"), ("Delete them", "Delete")];

pub(super) const SELECTION_TOOLS: &[(&str, &str)] = &[
    ("Move selection by 1", "Arrow keys"),
    ("Move by 8", "Shift arrow keys"),
];

const EVEN_LINE: &str = if cfg!(target_os = "macos") {
    "Shift Cmd click"
} else {
    "Shift Ctrl click"
};

const SEVERAL: &str = if cfg!(target_os = "macos") {
    "Shift click, Cmd click"
} else {
    "Shift click, Ctrl click"
};

const ARTWORK: &str = if cfg!(target_os = "macos") {
    "Alt Cmd click"
} else {
    "Ctrl Alt click"
};

/// What the mouse does, for the list of shortcuts.
pub(super) const MOUSE: &[(&str, &str)] = &[
    ("Paint with the left color", "Left drag"),
    ("Open a menu", "Right-click"),
    ("Pick a color while drawing", "Alt click"),
    ("Draw a line from the last point", "Shift click"),
    ("The same with even steps", EVEN_LINE),
    ("Draw a square, circle or even line", "Shift drag"),
    ("Draw a shape from the middle", if cfg!(target_os = "macos") { "Cmd while dragging" } else { "Ctrl while dragging" }),
    ("Turn a shape", "Alt while dragging"),
    ("Move a shape", "Space while dragging"),
    ("Round the corners of a rectangle", "C while dragging"),
    ("Replace the left color with the right one", "Right drag with the eraser"),
    ("Add to / subtract from selection", "Shift / Alt drag"),
    ("Pick up a stroke or shape", "Click with the move tool on Element"),
    ("Add a stroke or shape / take it away", "Shift click"),
    ("Pick up only one color of it", "Double-click"),
    ("Select a cell of the grid", "Double-click with a marquee or lasso"),
    ("Pan", "Space drag, middle drag"),
    ("Zoom", "Pinch"),
    ("Zoom in / out with the zoom tool", "Click / Alt click"),
    ("Close a tab", "Middle-click"),
    ("Rename a layer", "Double-click"),
    ("Keep a file from the list open", "Double-click it or its tab"),
    ("Select several layers, frames, files or colors", SEVERAL),
    ("Select frames in a row", "Drag over their numbers"),
    ("Copy selected frames, cels or colors", "Alt while dragging"),
    ("Show only one layer", "Alt click its eye"),
    ("Select the artwork of a layer", ARTWORK),
    ("Select a layer by its artwork", if cfg!(target_os = "macos") { "Cmd click" } else { "Ctrl click" }),
];

/// The commands with a shortcut, in the groups of the list.
pub(super) fn groups() -> impl Iterator<Item = (&'static str, impl Iterator<Item = Command>)> {
    BINDINGS.iter().map(|(title, bindings)| (*title, bindings.iter().map(|(command, _)| *command)))
}

pub(super) fn bindings() -> impl Iterator<Item = &'static Binding> {
    BINDINGS.iter().flat_map(|(_, bindings)| *bindings).chain(NUDGES).chain(BRUSHES)
}

fn pressed_keys(ctx: &egui::Context) -> Vec<(Key, Modifiers)> {
    ctx.input(|i| {
        let keys = i.events.iter().filter_map(|event| match event {
            Event::Key {
                key,
                pressed: true,
                modifiers,
                ..
            } => Some((*key, *modifiers)),
            _ => None,
        });
        keys.collect()
    })
}

impl Command {
    /// The name in menus and in the list of shortcuts.
    pub(super) fn label(self) -> &'static str {
        match self {
            Self::New => "New…",
            Self::Open => "Open…",
            Self::OpenFolder => "Open Folder…",
            Self::CloseFolder => "Close Folder",
            // Menus have the names instead.
            Self::OpenRecent(_) => "Open Recent File",
            Self::OpenRecentFolder(_) => "Open Recent Folder",
            Self::ClearRecent => "Clear List",
            Self::OpenWith(With::Default) => "Open in Default App",
            Self::OpenWith(With::Known(_)) => "Open in App",
            Self::OpenWith(With::Other) => "Open in Other App…",
            Self::ReopenTab => "Reopen Closed Tab",
            Self::ImportSheet => "Import Sprite Sheet…",
            Self::Save => "Save",
            Self::SaveAs => "Save As…",
            Self::ExportFrame => "Export Frame…",
            Self::ExportFrames => "Export Frames as Images…",
            Self::ExportGif => "Export Animated GIF or WebP…",
            Self::ExportSheet => "Export Sprite Sheet…",
            Self::RepeatExport => "Repeat Last Export",
            Self::ExportTileset => "Export Tileset…",
            // Menus have the names instead.
            Self::RunScript(_) => "Run Script",
            Self::RunExtension(_) => "Command of an Extension",
            Self::RunScriptFile => "Run Script File…",
            Self::RunLastScript => "Run Last Script",
            Self::OpenScriptsFolder => "Open Scripts Folder",
            Self::RescanScripts => "Rescan Scripts Folder",
            Self::Extensions => "Extensions…",
            Self::ToggleConsole => "Console",
            Self::ToggleDebugger => "Debugger",
            Self::CloseTab => "Close",
            Self::CloseAllTabs => "Close All",
            Self::NextTab => "Next Tab",
            Self::PreviousTab => "Previous Tab",
            Self::Quit => "Quit",
            Self::RunByName => "Run Command…",
            Self::Settings => "Settings…",
            Self::RecoverWork => "Recover Unsaved Work…",
            Self::Undo => "Undo",
            Self::Redo => "Redo",
            Self::Cut => "Cut",
            Self::Copy => "Copy",
            Self::CopyMerged => "Copy Merged",
            Self::CopyPart(Part::Cels) => "Copy Cel",
            Self::CopyPart(Part::Frames) => "Copy Frame",
            Self::CopyPart(Part::Layers) => "Copy Layer",
            Self::CutPart(Part::Cels) => "Cut Cel",
            Self::CutPart(Part::Frames) => "Cut Frame",
            Self::CutPart(Part::Layers) => "Cut Layer",
            Self::Paste => "Paste",
            Self::PasteAsSprite => "Paste as New Sprite",
            Self::PasteAsLayer => "Paste as New Layer",
            Self::PasteAsReference => "Paste as Reference Layer",
            Self::InsertText => "Insert Text…",
            Self::FillSelection => "Fill Selection",
            Self::StrokeSelection => "Stroke Selection",
            Self::SelectColorRange => "Select Color Range…",
            Self::SelectArtwork => "Select Artwork",
            Self::ShiftAround { x: ..=-1, .. } => "Shift Left",
            Self::ShiftAround { x: 1.., .. } => "Shift Right",
            Self::ShiftAround { y: ..=-1, .. } => "Shift Up",
            Self::ShiftAround { .. } => "Shift Down",
            Self::Clear => "Clear Artwork",
            Self::SelectAll => "Select All",
            Self::Deselect => "Deselect",
            Self::Reselect => "Reselect",
            Self::InvertSelection => "Invert Selection",
            Self::ReshapeSelection(reshape) => match reshape {
                Reshape::Expand => "Expand Selection…",
                Reshape::Contract => "Contract Selection…",
                Reshape::Border => "Border of Selection…",
            },
            Self::Nudge { .. } => "Move Selection",
            Self::Transform(transform) => match transform {
                Transform::FlipX => "Flip Horizontally",
                Transform::FlipY => "Flip Vertically",
                Transform::Clockwise => "Rotate 90° Clockwise",
                Transform::Counterclockwise => "Rotate 90° Counterclockwise",
                Transform::HalfTurn => "Rotate 180°",
            },
            Self::ToggleRightClickMenus => "Right-Click Opens Menus",
            Self::Tool(tool) => tool.name(),
            Self::SmallerBrush => "Smaller Brush",
            Self::LargerBrush => "Larger Brush",
            Self::TurnBrush { clockwise: false } => "Turn Brush Left",
            Self::TurnBrush { clockwise: true } => "Turn Brush Right",
            Self::NewBrush => "New Brush",
            Self::UseBrush(_) => "Use Saved Brush",
            Self::TransformBrush(transform) => match transform {
                Transform::FlipX => "Flip Brush Horizontally",
                Transform::FlipY => "Flip Brush Vertically",
                Transform::Clockwise => "Rotate Brush 90° Clockwise",
                Transform::Counterclockwise => "Rotate Brush 90° Counterclockwise",
                Transform::HalfTurn => "Rotate Brush 180°",
            },
            Self::Pick { secondary } => {
                if secondary {
                    "Pick as Right Color"
                } else {
                    "Pick as Left Color"
                }
            }
            Self::SwapColors => "Swap Colors",
            Self::CopyHex(_) => "Copy Hex Code",
            Self::AddToPalette(_) => "Add to Palette",
            Self::UsePaletteColor { secondary, .. } | Self::UseColor { secondary, .. } => {
                if secondary {
                    "Use as Right Color"
                } else {
                    "Use as Left Color"
                }
            }
            Self::EditPaletteColor(_) => "Edit Color",
            Self::NameColor(_) => "Name Color…",
            Self::DeletePaletteColor(_) => "Delete Color",
            Self::DeleteColors => "Delete Colors",
            Self::CutColors => "Cut Colors",
            Self::CopyColors => "Copy Colors",
            Self::PasteColors { .. } => "Paste Colors",
            Self::ToggleKeepArtwork => "Keep Artwork When Moving Colors",
            Self::RemapArtwork => "Remap Artwork to Its Former Colors",
            Self::ColorGradient { by_hue: false } => "Make Gradient",
            Self::ColorGradient { by_hue: true } => "Make Hue Gradient",
            Self::SwatchSize(SwatchSize::Small) => "Small Swatches",
            Self::SwatchSize(SwatchSize::Medium) => "Medium Swatches",
            Self::SwatchSize(SwatchSize::Large) => "Large Swatches",
            Self::SelectColors { used: true } => "Select Used Colors",
            Self::SelectColors { used: false } => "Select Unused Colors",
            Self::ToggleLayerIds => "Unique Layer IDs",
            Self::ConvertToIndexed => "Convert to Indexed Color…",
            Self::ConvertToRgb => "Convert to RGB Color",
            Self::ConvertToGray => "Convert to Grayscale…",
            Self::MatchColorsBy(Matching::Weighted) => "Compare Colors by Weighted RGB",
            Self::MatchColorsBy(Matching::Rgb) => "Compare Colors by RGB",
            Self::MatchColorsBy(Matching::Linear) => "Compare Colors by Light",
            Self::MatchColorsBy(Matching::Xyz) => "Compare Colors by CIEXYZ",
            Self::MatchColorsBy(Matching::Lab) => "Compare Colors by CIELAB",
            Self::ToggleRoughMatching => "Treat Similar Colors Alike",
            Self::PalettePresets => "Palette Presets…",
            Self::SavePreset => "Save as Preset…",
            Self::SaveDefaultPalette => "Save as Default Palette",
            Self::LoadDefaultPalette => "Load Default Palette",
            Self::LoadSelection => "Load Selection…",
            Self::SaveSelection => "Save Selection…",
            Self::LoadPalette => "Load Palette…",
            Self::SavePalette => "Save Palette…",
            Self::PaletteFromSprite => "Palette from Sprite…",
            Self::PaletteSize => "Number of Colors…",
            Self::SeparatePalette => "Own Palette for This Frame",
            Self::JoinPalette => "Same Palette as the Frame Before",
            Self::SortPalette(order) => match order {
                PaletteOrder::Hue => "Sort by Hue",
                PaletteOrder::Saturation => "Sort by Saturation",
                PaletteOrder::Brightness => "Sort by Brightness",
                PaletteOrder::Luminance => "Sort by Luminance",
                PaletteOrder::Red => "Sort by Red",
                PaletteOrder::Green => "Sort by Green",
                PaletteOrder::Blue => "Sort by Blue",
                PaletteOrder::Alpha => "Sort by Alpha",
            },
            Self::ReversePalette => "Reverse Colors",
            Self::Effect(kind) => kind.label(),
            Self::DuplicateSprite { merged: false } => "Duplicate Sprite",
            Self::DuplicateSprite { merged: true } => "Duplicate Merged",
            Self::SpriteFromSelection => "New Sprite from Selection",
            Self::SpriteProperties => "Sprite Properties…",
            Self::ResizeSprite => "Resize Sprite…",
            Self::ResizeCanvas => "Resize Canvas…",
            Self::CropToSelection => "Crop to Selection",
            Self::Trim => "Trim to Content",
            Self::TrimToGrid => "Trim to Grid Cells",
            Self::TransformSprite(transform) => match transform {
                Transform::FlipX => "Flip Canvas Horizontally",
                Transform::FlipY => "Flip Canvas Vertically",
                Transform::Clockwise => "Rotate Canvas 90° Clockwise",
                Transform::Counterclockwise => "Rotate Canvas 90° Counterclockwise",
                Transform::HalfTurn => "Rotate Canvas 180°",
            },
            Self::NewLayer => "New Layer",
            Self::NewTilemap => "New Tilemap Layer…",
            Self::NewReference => "New Reference Layer…",
            Self::FitReference => "Fit Reference to Canvas",
            Self::RenameLayer => "Rename Layer",
            Self::LayerProperties => "Layer Properties…",
            Self::DuplicateLayer => "Duplicate Layer",
            Self::LayerFromSelection { cut: false } => "New Layer via Copy",
            Self::LayerFromSelection { cut: true } => "New Layer via Cut",
            Self::MergeLayers => "Merge Down",
            Self::FlattenLayers { visible_only: false } => "Flatten Layers",
            Self::FlattenLayers { visible_only: true } => "Flatten Visible Layers",
            Self::SoloLayer => "Show Only This Layer",
            Self::MakeBackground => "Convert to Background",
            Self::MakeTilemap => "Convert to Tilemap…",
            Self::MakePlain => "Convert to Normal Layer",
            Self::ToggleLayerVisible => "Show / Hide Layer",
            Self::ToggleLayerLocked => "Lock / Unlock Layer",
            Self::ToggleLayerContinuous => "Link Cels in New Frames",
            Self::ToggleGroupCollapsed => "Collapse / Expand Group",
            Self::Group => "Group Layer",
            Self::Ungroup => "Ungroup",
            Self::DeleteLayer => "Delete Layer",
            Self::LayerAbove => "Select Layer Above",
            Self::LayerBelow => "Select Layer Below",
            Self::SelectLayer(_) => "Go to Layer",
            Self::NewFrame => "New Frame",
            Self::NewEmptyFrame => "New Empty Frame",
            Self::UseDurationForAll => "Use Duration for All Frames",
            Self::DeleteFrame => "Delete Frame",
            Self::DuplicateCels { linked: false } => "Duplicate Cel to Next Frame",
            Self::DuplicateCels { linked: true } => "Duplicate as Linked Cel",
            Self::LinkCels => "Link Cels",
            Self::UnlinkCels => "Unlink Cel",
            Self::ClearCels => "Clear Cel",
            Self::CelForward => "Bring Cel Forward",
            Self::CelBackward => "Send Cel Backward",
            Self::ResetCelOrder => "Reset Cel Order",
            Self::CelProperties => "Cel Properties…",
            Self::ReverseFrames => "Reverse Frames",
            Self::ReverseCels => "Reverse Cels",
            Self::PreviousFrame => "Previous Frame",
            Self::NextFrame => "Next Frame",
            Self::FirstFrame => "First Frame",
            Self::LastFrame => "Last Frame",
            Self::GoToFrame(_) => "Go to Frame",
            Self::AskForFrame => "Go to Frame…",
            Self::Play => "Play / Pause",
            Self::PlayOnce => "Play Once",
            Self::LoopFrames => "Loop Selected Frames",
            Self::PlaybackSpeed(percent) => speed_label(percent),
            Self::TogglePlayAllFrames => "Ignore Tags and Loop All Frames",
            Self::TogglePlayInnerTags => "Follow Tags Inside and Repeats",
            Self::ToggleReturnOnStop => "Return to Starting Frame on Stop",
            Self::PlayPreview => "Play / Pause the Preview",
            Self::SetUpPreview(setting) => match setting {
                ViewerSetting::Speed(percent) => speed_label(percent),
                ViewerSetting::AllFrames => Self::TogglePlayAllFrames.label(),
                ViewerSetting::InnerTags => Self::TogglePlayInnerTags.label(),
                ViewerSetting::Once => "Stop at the End",
            },
            Self::ZoomPreview { closer: true } => "Zoom In",
            Self::ZoomPreview { closer: false } => "Zoom Out",
            Self::FitPreview => "Fit to Preview",
            Self::ToggleFullScreen => "Full Screen",
            Self::ToggleOnlyCanvas => "Only the Canvas",
            Self::ToggleOnlyPreview => "Only the Preview",
            Self::Screenshot(Screenshot::Save) => "Save Screenshot…",
            Self::Screenshot(Screenshot::Copy) => "Copy Screenshot",
            Self::Screenshot(Screenshot::Open) => "Open Screenshot as Sprite",
            Self::NewTag => "New Tag…",
            Self::EditTag(_) => "Edit Tag…",
            Self::DeleteTag(_) => "Delete Tag",
            Self::SelectSlices => "Select All Slices",
            Self::DeselectSlices => "Deselect Slices",
            Self::RenameSlice => "Rename Slice",
            Self::DuplicateSlice => "Duplicate Slice",
            Self::ToggleNineSlice => "Add / Remove 9-Slice",
            Self::TogglePivot => "Add / Remove Pivot",
            Self::ChangeSliceFromHere => "Change From This Frame On",
            Self::ExportSlice => "Export Slice as PNG…",
            Self::SliceProperties => "Slice Properties…",
            Self::DeleteSlice => "Delete Slice",
            Self::FlipTileX => "Flip Tile Horizontally",
            Self::FlipTileY => "Flip Tile Vertically",
            Self::SwapTileAxes => "Swap Tile Rows and Columns",
            Self::CutTiles => "Cut Tiles",
            Self::CopyTiles => "Copy Tiles",
            Self::PasteTiles => "Paste Tiles",
            Self::DeleteTiles => "Delete Tiles",
            Self::TileProperties => "Tile Properties…",
            Self::SelectTiles { used: true } => "Select Used Tiles",
            Self::SelectTiles { used: false } => "Select Unused Tiles",
            Self::TilesetMode(mode) => tilesets::mode_name(mode),
            Self::TilesetProperties => "Tileset Properties…",
            Self::DuplicateTileset => "Duplicate Tileset for This Layer",
            Self::DeleteTileset => "Delete Tileset",
            Self::Tilesets => "Tilesets…",
            Self::ZoomIn => "Zoom In",
            Self::ZoomOut => "Zoom Out",
            Self::Fit => "Fit to Window",
            Self::ToggleTimeline => "Timeline",
            Self::ToggleDimming => "Dim Other Layers",
            Self::ToggleOnionSkin => "Onion Skin",
            Self::ToggleMirror(axis) => axis.label(),
            Self::ToggleTiled { across: true } => "Repeat Left and Right",
            Self::ToggleTiled { across: false } => "Repeat Up and Down",
            Self::ToggleGrid => "Show Grid",
            Self::TogglePixelGrid => "Show Pixel Grid",
            Self::ToggleSnap => "Snap to Grid",
            Self::ToggleSmooth => "Smooth When Zoomed Out",
            Self::ToggleFlash => "Flash Selected Layer",
            Self::Checkerboard => "Checkerboard…",
            Self::ToggleArtworkEdges => "Edges of the Artwork",
            Self::ToggleSecondView(ViewSide::Beside) => "Second View Beside",
            Self::ToggleSecondView(ViewSide::Below) => "Second View Below",
            Self::DuplicateView => "Duplicate View",
            Self::ToggleGuides => "Guides While Moving",
            Self::ToggleSelectionEdges => "Edges of the Selection",
            Self::ToggleSlices => "Slices with Every Tool",
            Self::ToggleTileNumbers => "Tile Numbers",
            Self::SelectionAsGrid => "Use Selection as Grid",
            Self::GoToStep(_) => "Go to Step",
            Self::ToggleSection(section) => section.title(),
            Self::UseLayout(_) => "Use Layout",
            Self::SaveLayout => "Save Layout…",
            Self::DeleteLayout => "Delete Layout…",
            Self::MirrorLayout => "Mirror Layout",
            Self::ResetLayout => "Reset Layout",
            Self::ToggleLightMode => "Light Mode",
            Self::UseLook(_) => "Use Theme",
            Self::Shortcuts => "Keyboard Shortcuts",
        }
    }

    /// What stands for it in menus: the same as on its button, if it has one.
    pub(super) fn icon(self) -> &'static str {
        match self {
            Self::New => icon::FILE_PLUS,
            Self::Open => icon::FOLDER_OPEN,
            Self::OpenFolder => icon::FOLDERS,
            Self::CloseFolder => icon::FOLDER_MINUS,
            Self::OpenRecent(_) => icon::FILE,
            Self::OpenRecentFolder(_) => icon::FOLDER,
            Self::ClearRecent => icon::BROOM,
            Self::OpenWith(_) => icon::ARROW_SQUARE_OUT,
            Self::ReopenTab => icon::ARROW_COUNTER_CLOCKWISE,
            Self::ImportSheet => icon::GRID_FOUR,
            Self::Save => icon::FLOPPY_DISK,
            Self::SaveAs => icon::FLOPPY_DISK_BACK,
            Self::ExportFrame | Self::ExportSlice => icon::FILE_IMAGE,
            Self::ExportFrames => icon::IMAGES,
            Self::ExportGif => icon::GIF,
            Self::ExportSheet => icon::SQUARES_FOUR,
            Self::RepeatExport => icon::REPEAT,
            Self::ExportTileset => icon::GRID_FOUR,
            Self::RunScript(_) => icon::SCROLL,
            Self::RunScriptFile => icon::PLAY,
            Self::RunLastScript => icon::REPEAT,
            Self::OpenScriptsFolder => icon::FOLDER_OPEN,
            Self::RescanScripts => icon::ARROWS_CLOCKWISE,
            Self::Extensions | Self::RunExtension(_) => icon::PUZZLE_PIECE,
            Self::ToggleConsole => icon::TERMINAL_WINDOW,
            Self::ToggleDebugger => icon::BUG,
            Self::CloseTab => icon::X,
            Self::CloseAllTabs => icon::X_SQUARE,
            Self::Quit => icon::SIGN_OUT,
            Self::RunByName => icon::MAGNIFYING_GLASS,
            Self::Settings => icon::GEAR,
            Self::RecoverWork => icon::LIFEBUOY,
            Self::Undo => icon::ARROW_U_UP_LEFT,
            Self::Redo => icon::ARROW_U_UP_RIGHT,
            Self::Cut | Self::CutPart(_) => icon::SCISSORS,
            Self::Copy | Self::CopyPart(_) => icon::COPY,
            Self::CopyMerged => icon::COPY_SIMPLE,
            Self::Paste => icon::CLIPBOARD,
            Self::PasteAsSprite | Self::SpriteFromSelection => icon::FILE_PLUS,
            Self::PasteAsLayer => icon::STACK_PLUS,
            Self::FillSelection => icon::PAINT_BUCKET,
            Self::StrokeSelection => icon::SQUARE,
            Self::SelectColorRange => icon::EYEDROPPER,
            Self::SelectArtwork => icon::SELECTION_FOREGROUND,
            Self::ShiftAround { x: ..=-1, .. } => icon::ARROW_LEFT,
            Self::ShiftAround { x: 1.., .. } => icon::ARROW_RIGHT,
            Self::ShiftAround { y: ..=-1, .. } => icon::ARROW_UP,
            Self::ShiftAround { .. } => icon::ARROW_DOWN,
            Self::DuplicateSprite { merged: false } => icon::COPY,
            Self::DuplicateSprite { merged: true } => icon::STACK_SIMPLE,
            Self::Clear => icon::ERASER,
            Self::SelectAll | Self::SelectSlices => icon::SELECTION_ALL,
            Self::Deselect | Self::DeselectSlices => icon::SELECTION_SLASH,
            Self::Reselect => icon::SELECTION,
            Self::InvertSelection => icon::SELECTION_INVERSE,
            Self::ReshapeSelection(reshape) => match reshape {
                Reshape::Expand => icon::ARROWS_OUT_SIMPLE,
                Reshape::Contract => icon::ARROWS_IN_SIMPLE,
                Reshape::Border => icon::SELECTION_BACKGROUND,
            },
            Self::Nudge { .. } => icon::ARROWS_OUT_CARDINAL,
            Self::Transform(transform)
            | Self::TransformSprite(transform)
            | Self::TransformBrush(transform) => match transform {
                Transform::FlipX => icon::FLIP_HORIZONTAL,
                Transform::FlipY => icon::FLIP_VERTICAL,
                Transform::Clockwise => icon::ARROW_CLOCKWISE,
                Transform::Counterclockwise => icon::ARROW_COUNTER_CLOCKWISE,
                Transform::HalfTurn => icon::ARROWS_CLOCKWISE,
            },
            Self::ToggleRightClickMenus => icon::MOUSE_RIGHT_CLICK,
            Self::Tool(tool) => tool.icon(),
            Self::SmallerBrush => icon::MINUS,
            Self::LargerBrush => icon::PLUS,
            Self::TurnBrush { clockwise: false } => icon::ARROW_COUNTER_CLOCKWISE,
            Self::TurnBrush { clockwise: true } => icon::ARROW_CLOCKWISE,
            Self::NewBrush | Self::UseBrush(_) => icon::PAINT_BRUSH,
            Self::Pick { secondary }
            | Self::UsePaletteColor { secondary, .. }
            | Self::UseColor { secondary, .. } => {
                if secondary {
                    icon::MOUSE_RIGHT_CLICK
                } else {
                    icon::MOUSE_LEFT_CLICK
                }
            }
            Self::SwapColors => icon::ARROWS_LEFT_RIGHT,
            Self::CopyHex(_) | Self::ToggleLayerIds => icon::HASH,
            Self::AddToPalette(_) => icon::PLUS,
            Self::EditPaletteColor(_) | Self::EditTag(_) => icon::PENCIL_SIMPLE,
            Self::NameColor(_) => icon::TEXTBOX,
            Self::ConvertToIndexed => icon::PALETTE,
            Self::PalettePresets => icon::SWATCHES,
            Self::SavePreset => icon::BOOKMARK_SIMPLE,
            Self::SaveDefaultPalette => icon::PUSH_PIN,
            Self::LoadDefaultPalette => icon::ARROW_COUNTER_CLOCKWISE,
            Self::LoadPalette | Self::LoadSelection => icon::FOLDER_OPEN,
            Self::SavePalette | Self::SaveSelection => icon::FLOPPY_DISK,
            Self::PaletteFromSprite => icon::IMAGE_SQUARE,
            Self::PaletteSize => icon::HASH_STRAIGHT,
            Self::SeparatePalette => icon::LINK_SIMPLE_BREAK,
            Self::JoinPalette => icon::LINK_SIMPLE,
            Self::CutColors | Self::CutTiles => icon::SCISSORS,
            Self::CopyColors | Self::CopyTiles => icon::COPY,
            Self::PasteColors { .. } | Self::PasteTiles => icon::CLIPBOARD,
            Self::ToggleKeepArtwork => icon::LINK_SIMPLE,
            Self::RemapArtwork => icon::PAINT_ROLLER,
            Self::ColorGradient { by_hue: false } => icon::GRADIENT,
            Self::ColorGradient { by_hue: true } => icon::RAINBOW,
            Self::SwatchSize(SwatchSize::Small) => icon::GRID_NINE,
            Self::SwatchSize(SwatchSize::Medium) => icon::GRID_FOUR,
            Self::SwatchSize(SwatchSize::Large) => icon::SQUARE,
            Self::SelectColors { used: true } | Self::SelectTiles { used: true } => icon::SELECTION_ALL,
            Self::SelectColors { used: false } | Self::SelectTiles { used: false } => icon::SELECTION,
            Self::SortPalette(_) => icon::SORT_ASCENDING,
            Self::ReversePalette => icon::ARROWS_DOWN_UP,
            Self::Effect(kind) => kind.icon(),
            Self::ResizeSprite => icon::RESIZE,
            Self::ResizeCanvas => icon::FRAME_CORNERS,
            Self::CropToSelection => icon::CROP,
            Self::Trim | Self::TrimToGrid => icon::ARROWS_IN,
            Self::ConvertToRgb => icon::DROP_HALF,
            Self::ConvertToGray => icon::CIRCLE_HALF,
            Self::MatchColorsBy(_) => icon::PALETTE,
            Self::ToggleRoughMatching => icon::GRID_FOUR,
            Self::NewLayer | Self::NewEmptyFrame => icon::PLUS,
            Self::NewTilemap => icon::GRID_FOUR,
            Self::NewReference | Self::PasteAsReference => icon::IMAGE,
            Self::InsertText => icon::TEXT_T,
            Self::FitReference => icon::ARROWS_IN,
            Self::RenameLayer | Self::RenameSlice => icon::TEXTBOX,
            Self::LayerProperties | Self::CelProperties | Self::SliceProperties | Self::SpriteProperties => icon::SLIDERS_HORIZONTAL,
            // A new frame starts as a copy of the active one.
            Self::DuplicateLayer | Self::DuplicateSlice | Self::NewFrame => icon::COPY,
            Self::ToggleLayerVisible => icon::EYE,
            Self::LayerFromSelection { cut: false } => icon::COPY_SIMPLE,
            Self::LayerFromSelection { cut: true } => icon::SCISSORS,
            Self::MergeLayers => icon::ARROWS_MERGE,
            Self::FlattenLayers { .. } => icon::STACK_SIMPLE,
            Self::SoloLayer => icon::EYEGLASSES,
            Self::MakeBackground => icon::SELECTION_BACKGROUND,
            Self::MakeTilemap => icon::GRID_FOUR,
            Self::MakePlain => icon::STACK_PLUS,
            Self::ToggleLayerLocked => icon::LOCK_SIMPLE,
            Self::ToggleLayerContinuous | Self::LinkCels => icon::LINK_SIMPLE,
            Self::DuplicateCels { linked: false } => icon::COPY_SIMPLE,
            Self::DuplicateCels { linked: true } => icon::LINK,
            Self::UnlinkCels => icon::LINK_SIMPLE_BREAK,
            Self::ClearCels => icon::ERASER,
            Self::CelForward => icon::ARROW_LINE_UP,
            Self::CelBackward => icon::ARROW_LINE_DOWN,
            Self::ResetCelOrder => icon::ARROW_COUNTER_CLOCKWISE,
            Self::ReverseFrames | Self::ReverseCels => icon::ARROWS_LEFT_RIGHT,
            Self::ToggleGroupCollapsed => icon::ARROWS_IN_LINE_VERTICAL,
            Self::Group => icon::FOLDER_PLUS,
            Self::Ungroup => icon::FOLDER_MINUS,
            Self::LayerAbove => icon::ARROW_UP,
            Self::LayerBelow => icon::ARROW_DOWN,
            Self::SelectLayer(_) => icon::STACK,
            Self::UseDurationForAll => icon::TIMER,
            Self::PreviousFrame | Self::PreviousTab => icon::CARET_LEFT,
            Self::NextFrame | Self::NextTab => icon::CARET_RIGHT,
            Self::FirstFrame => icon::SKIP_BACK,
            Self::LastFrame => icon::SKIP_FORWARD,
            Self::GoToFrame(_) | Self::AskForFrame => icon::FILM_STRIP,
            Self::Play => icon::PLAY,
            Self::PlayOnce => icon::MONITOR_PLAY,
            Self::LoopFrames => icon::REPEAT,
            Self::PlaybackSpeed(_) => icon::TIMER,
            Self::TogglePlayAllFrames => icon::ARROWS_CLOCKWISE,
            Self::TogglePlayInnerTags => icon::TAG,
            Self::ToggleReturnOnStop => icon::ARROW_U_UP_LEFT,
            Self::PlayPreview => icon::PLAY,
            Self::SetUpPreview(setting) => match setting {
                ViewerSetting::Speed(_) => icon::TIMER,
                ViewerSetting::AllFrames => Self::TogglePlayAllFrames.icon(),
                ViewerSetting::InnerTags => Self::TogglePlayInnerTags.icon(),
                ViewerSetting::Once => Self::PlayOnce.icon(),
            },
            Self::ZoomPreview { closer: true } => Self::ZoomIn.icon(),
            Self::ZoomPreview { closer: false } => Self::ZoomOut.icon(),
            Self::FitPreview => Self::Fit.icon(),
            Self::ToggleFullScreen => icon::FRAME_CORNERS,
            Self::ToggleOnlyCanvas => icon::RESIZE,
            Self::ToggleOnlyPreview => icon::MONITOR_PLAY,
            Self::Screenshot(Screenshot::Save) => icon::FLOPPY_DISK,
            Self::Screenshot(Screenshot::Copy) => icon::COPY,
            Self::Screenshot(Screenshot::Open) => icon::FILE_PLUS,
            Self::NewTag => icon::TAG,
            Self::ToggleNineSlice => icon::GRID_NINE,
            Self::TogglePivot => icon::CROSSHAIR_SIMPLE,
            Self::ChangeSliceFromHere => icon::ARROW_LINE_RIGHT,
            Self::FlipTileX => icon::FLIP_HORIZONTAL,
            Self::FlipTileY => icon::FLIP_VERTICAL,
            Self::SwapTileAxes => icon::SWAP,
            Self::TilesetMode(mode) => tilesets::mode_icon(mode),
            Self::TilesetProperties | Self::TileProperties => icon::SLIDERS_HORIZONTAL,
            Self::DuplicateTileset => icon::COPY_SIMPLE,
            Self::Tilesets => icon::GRID_FOUR,
            Self::DeletePaletteColor(_)
            | Self::DeleteColors
            | Self::DeleteLayer
            | Self::DeleteFrame
            | Self::DeleteTag(_)
            | Self::DeleteSlice
            | Self::DeleteTiles
            | Self::DeleteTileset => icon::TRASH,
            Self::ZoomIn => icon::MAGNIFYING_GLASS_PLUS,
            Self::ZoomOut => icon::MAGNIFYING_GLASS_MINUS,
            Self::Fit => icon::CORNERS_OUT,
            Self::ToggleTimeline => Section::Timeline.icon(),
            Self::ToggleDimming => icon::FLASHLIGHT,
            Self::ToggleOnionSkin => icon::CARDS,
            Self::ToggleMirror(axis) => axis.icon(),
            Self::ToggleTiled { across: true } => icon::DOTS_THREE_OUTLINE,
            Self::ToggleTiled { across: false } => icon::DOTS_THREE_OUTLINE_VERTICAL,
            Self::ToggleGrid => icon::HASH_STRAIGHT,
            Self::TogglePixelGrid => icon::GRID_NINE,
            Self::ToggleSnap => icon::MAGNET_STRAIGHT,
            Self::ToggleSmooth => icon::CIRCLE_HALF,
            Self::ToggleFlash => icon::LIGHTNING,
            Self::Checkerboard => icon::CHECKERBOARD,
            Self::ToggleArtworkEdges => icon::RECTANGLE_DASHED,
            Self::ToggleSecondView(ViewSide::Beside) => icon::COLUMNS,
            Self::ToggleSecondView(ViewSide::Below) => icon::ROWS,
            Self::DuplicateView => icon::BROWSERS,
            Self::ToggleGuides => icon::RULER,
            Self::ToggleSelectionEdges => icon::SELECTION,
            Self::ToggleSlices => icon::BOUNDING_BOX,
            Self::ToggleTileNumbers => icon::HASH,
            Self::SelectionAsGrid => icon::SELECTION,
            Self::GoToStep(_) => icon::CLOCK_COUNTER_CLOCKWISE,
            Self::ToggleSection(section) => section.icon(),
            Self::UseLayout(_) | Self::ResetLayout => icon::LAYOUT,
            Self::SaveLayout => icon::BOOKMARK_SIMPLE,
            Self::DeleteLayout => icon::TRASH,
            Self::MirrorLayout => icon::ARROWS_LEFT_RIGHT,
            Self::ToggleLightMode | Self::UseLook(_) => icon::SUN,
            Self::Shortcuts => icon::KEYBOARD,
        }
    }

    /// Whether it works in the middle of a stroke, without ending it.
    pub(super) fn is_instant(self) -> bool {
        matches!(
            self,
            Self::Tool(_)
                | Self::SmallerBrush
                | Self::LargerBrush
                | Self::TurnBrush { .. }
                | Self::SwapColors
                | Self::LayerAbove
                | Self::LayerBelow
                | Self::PreviousFrame
                | Self::NextFrame
                | Self::FirstFrame
                | Self::LastFrame
        )
    }

    /// Whether its shortcut means something else in a text field.
    fn is_for_typing(self, shortcut: KeyboardShortcut) -> bool {
        let modifiers = shortcut.modifiers;
        let edits = match shortcut.logical_key {
            Key::ArrowLeft | Key::ArrowRight | Key::ArrowUp | Key::ArrowDown => true,
            Key::Home | Key::End | Key::Backspace | Key::Delete | Key::Z => true,
            Key::A | Key::C | Key::V | Key::X | Key::Y => !modifiers.shift,
            _ => false,
        };
        !(modifiers.command || modifiers.ctrl)
            || edits
            || matches!(
                self,
                Self::Undo
                    | Self::Redo
                    | Self::DeleteLayer
                    | Self::Cut
                    | Self::Copy
                    | Self::CopyMerged
                    | Self::Paste
                    | Self::PasteAsSprite
                    | Self::SelectAll
            )
    }
}

impl App {
    /// The commands for the keys that were pressed, whatever else is going on.
    pub(super) fn pressed_commands(&self, ctx: &egui::Context) -> Vec<Command> {
        let pressed = pressed_keys(ctx).into_iter();
        let commands = pressed.filter_map(|(key, modifiers)| self.keymap.find(key, modifiers));
        commands.map(|(command, _)| command).collect()
    }

    /// Runs what the pressed keys stand for. What has to wait until everything
    /// has been shown is returned instead.
    pub(super) fn shortcuts(&mut self, ctx: &egui::Context) -> Option<Command> {
        if !ctx.text_edit_focused()
            && let Some(command) = self.clipboard_events(ctx)
        {
            return Some(command);
        }
        let pressed = pressed_keys(ctx);
        let typing = ctx.text_edit_focused();
        let focused = ctx.memory(|m| m.focused().is_some());
        for (pressed, modifiers) in pressed {
            let Some((command, shortcut)) = self.keymap.find(pressed, modifiers) else {
                continue;
            };
            // Sliders and buttons use these themselves.
            let theirs = matches!(
                pressed,
                Key::Enter
                    | Key::ArrowLeft
                    | Key::ArrowRight
                    | Key::ArrowUp
                    | Key::ArrowDown
                    | Key::Home
                    | Key::End
            );
            if (typing && command.is_for_typing(shortcut)) || (focused && theirs) {
                continue;
            }
            ctx.input_mut(|i| i.consume_shortcut(&shortcut));
            // An open menu is about what was there before.
            Popup::close_all(ctx);
            let command = self.in_context(command);
            if !self.can_run(command) {
                continue;
            }
            if !command.is_instant() {
                return Some(command);
            }
            self.run(command, ctx);
        }
        None
    }

    /// The system reports these instead of the keys that were pressed for them.
    fn clipboard_events(&mut self, ctx: &egui::Context) -> Option<Command> {
        let events = ctx.input(|i| i.events.clone());
        for event in events {
            // Other commands can have these keys. A paste that was asked for has none.
            let keys = match event {
                Event::Cut => Key::X,
                Event::Copy => Key::C,
                Event::Paste(_) | Event::PasteImage(_) => Key::V,
                _ => continue,
            };
            let bound = self.keymap.find(keys, Modifiers::COMMAND).map(|(command, _)| command);
            let bound = if keys == Key::V && self.asked_to_paste() { Some(Command::Paste) } else { bound };
            let command = match event {
                Event::Paste(_) | Event::PasteImage(_) if bound == Some(Command::Paste) => {
                    Popup::close_all(ctx);
                    let image = match &event {
                        Event::PasteImage(image) => Some(&**image),
                        _ => None,
                    };
                    let text = match &event {
                        Event::Paste(text) => Some(text.as_str()),
                        _ => None,
                    };
                    if self.paste_files(text) || self.paste_colors(text) {
                        continue;
                    }
                    self.paste(image);
                    continue;
                }
                _ => match bound {
                    Some(command) => self.in_context(command),
                    None => continue,
                },
            };
            Popup::close_all(ctx);
            if self.can_run(command) {
                return Some(command);
            }
        }
        None
    }

    /// Whether a command would do anything for the section that has the keys, if any.
    fn can_run_on_lists(&self, command: Command) -> Option<bool> {
        let files = self.can_run_on_files(command);
        files.or_else(|| self.can_run_on_swatches(command)).or_else(|| self.can_run_on_tiles(command))
    }

    /// Some keys depend on the tool. With the slice tool they are for the slices
    /// instead of the layers.
    pub(super) fn in_context(&self, command: Command) -> Command {
        if self.can_run_on_lists(command).is_some() {
            return command;
        }
        let any_selected = self.project.doc.selection().is_some();
        if any_selected && command == Command::DuplicateLayer && self.tool != Tool::Slice {
            return Command::LayerFromSelection { cut: false };
        }
        // Renaming a layer has no use for several frames.
        if command == Command::RenameLayer && self.has_several_frames() {
            return Command::LoopFrames;
        }
        let selecting = self.uses_selection() && any_selected;
        if selecting || self.tool == Tool::Move && !self.picks_elements() {
            return match command {
                Command::PreviousFrame => Command::Nudge { x: -1, y: 0 },
                Command::NextFrame => Command::Nudge { x: 1, y: 0 },
                Command::LayerAbove => Command::Nudge { x: 0, y: -1 },
                Command::LayerBelow => Command::Nudge { x: 0, y: 1 },
                _ => command,
            };
        }
        // Before a tile is placed, that is what can be flipped.
        if self.project.doc.places_tiles() && !self.tool.selects() {
            match command {
                Command::Transform(Transform::FlipX) => return Command::FlipTileX,
                Command::Transform(Transform::FlipY) => return Command::FlipTileY,
                _ => {}
            }
        }
        // The same goes for a picture to draw with.
        if self.custom_brush().is_some() {
            match command {
                Command::Transform(transform @ (Transform::FlipX | Transform::FlipY)) => {
                    return Command::TransformBrush(transform);
                }
                _ => {}
            }
        }
        if self.tool != Tool::Slice {
            let several = !self.selected_cels().is_single();
            if command == Command::Clear && !any_selected && self.has_several_frames() {
                return Command::DeleteFrame;
            }
            if several && command == Command::Clear && !any_selected {
                return Command::ClearCels;
            }
            return command;
        }
        let selected = self.selected_slice().is_some();
        match command {
            Command::Clear => Command::DeleteSlice,
            Command::SelectAll if self.can_run(Command::SelectSlices) => Command::SelectSlices,
            Command::Deselect if selected => Command::DeselectSlices,
            Command::RenameLayer if selected => Command::RenameSlice,
            Command::DuplicateLayer if selected => Command::DuplicateSlice,
            Command::LayerProperties if selected => Command::SliceProperties,
            _ => command,
        }
    }

    /// Whether a command would do anything.
    pub(super) fn can_run(&self, command: Command) -> bool {
        if let Some(can) = self.can_run_on_lists(command) {
            return can;
        }
        let doc = &self.project.doc;
        let sprite = doc.sprite();
        match command {
            Command::CloseFolder => self.files.folder().is_some(),
            Command::RecoverWork => self.can_recover(),
            Command::ReopenTab => self.can_reopen_tab(),
            Command::OpenWith(_) => self.can_open_with(),
            Command::RepeatExport => self.project.last_export.is_some(),
            Command::DeleteLayout => self.has_named_layout(),
            Command::Extensions => self.has_extensions(),
            Command::RunExtension(place) => self.extensions.scripted.command(place).is_some_and(|command| command.enabled),
            Command::RunScript(_) | Command::RunLastScript | Command::OpenScriptsFolder | Command::RescanScripts => {
                self.can_run_on_scripts(command)
            }
            Command::ExportTileset => !sprite.tilesets().is_empty(),
            Command::Undo => {
                doc.can_undo() || self.project.corners.is_some() || self.project.typing.is_some()
            }
            Command::Redo => doc.can_redo(),
            Command::Copy | Command::Cut if self.as_part_command(command) != command => true,
            Command::GoToStep(step) => step <= doc.step_count(),
            Command::Copy => doc.has_artwork(),
            Command::Cut => doc.can_draw() && doc.has_artwork(),
            Command::Clear => doc.can_clear(),
            Command::CopyPart(part) => self.can_copy_part(part, false),
            Command::CutPart(part) => self.can_copy_part(part, true),
            Command::CopyMerged => doc.can_copy_merged(),
            Command::Paste => doc.can_draw() || self.timeline_clipboard.has_copied(),
            Command::PasteAsLayer => doc.can_add_layer(),
            Command::PasteAsReference => doc.can_add_reference(),
            Command::InsertText => doc.can_draw(),
            Command::FillSelection | Command::StrokeSelection => doc.can_fill_selection(),
            Command::SelectArtwork => doc.has_artwork_on(&self.selected_layers()),
            Command::ShiftAround { .. } => doc.can_shift_around(),
            Command::SpriteFromSelection => doc.can_make_sprite(),
            // Otherwise it would be no different.
            Command::DuplicateSprite { merged: true } => doc.can_flatten(false),
            Command::Deselect | Command::ReshapeSelection(_) | Command::SaveSelection | Command::SelectionAsGrid => doc.selection().is_some(),
            Command::Reselect => doc.can_reselect(),
            Command::Nudge { .. } if self.tool == Tool::Move && !self.picks_elements() => doc.can_shift(&self.selected_cels()),
            Command::Nudge { .. } => {
                let possible = doc.can_draw() || self.moves_only_edges();
                self.uses_selection() && doc.selection().is_some() && possible
            }
            Command::Transform(transform) => doc.can_transform(transform),
            Command::TurnBrush { .. } => self.uses_brush() && self.can_turn_brush(),
            Command::UseBrush(place) => self.has_saved_brush(place),
            Command::TransformBrush(_) => self.custom_brush().is_some(),
            Command::Effect(_) => doc.can_adjust(None),
            Command::CropToSelection => doc.can_crop(),
            // Both need any artwork at all.
            Command::Trim | Command::TrimToGrid | Command::PaletteFromSprite => doc.can_trim(),
            Command::AddToPalette(color) => {
                doc.can_add_palette_color() && !doc.sprite().palette().contains(&color)
            }
            Command::NameColor(place) => place.is_some() || self.chosen_colors().len() == 1,
            Command::EditPaletteColor(index) => !sprite.is_transparent_index(index),
            Command::DeletePaletteColor(index) => doc.can_remove_palette_color(index),
            Command::DeleteColors => doc.can_remove_palette_colors(&self.chosen_colors()),
            Command::CutColors => self.can_run(Command::CopyColors) && self.can_run(Command::DeleteColors),
            Command::CopyColors => !self.chosen_colors().is_empty(),
            Command::PasteColors { .. } => doc.can_add_palette_color(),
            Command::ColorGradient { .. } => doc.can_make_gradient(&self.selected_colors()),
            Command::RemapArtwork => doc.can_remap_artwork(),
            Command::SeparatePalette => doc.can_separate_palette(&self.selected_frames()),
            Command::JoinPalette => doc.can_join_palette(&self.selected_frames()),
            Command::DuplicateLayer => doc.can_duplicate_layers(&self.selected_layers()),
            Command::LayerFromSelection { cut } => doc.can_make_layer(&self.selected_layers(), cut),
            Command::MergeLayers => doc.can_merge_layers(&self.selected_layers()),
            Command::FlattenLayers { visible_only } => doc.can_flatten(visible_only),
            Command::SoloLayer => sprite.layers().len() > 1,
            Command::NewReference => doc.can_add_reference(),
            Command::FitReference => doc.reference_area().is_some(),
            Command::MakeBackground => doc.can_make_background(doc.active_layer()),
            Command::MakeTilemap => doc.can_convert_to_tilemap(doc.active_layer()),
            Command::MakePlain => {
                let layer = doc.active_layer();
                doc.can_convert_to_plain(layer) || sprite.is_background(layer) && !sprite.is_locked(layer)
            }
            Command::Group => doc.can_group_layers(&self.selected_layers()),
            Command::Ungroup => doc.can_ungroup(),
            Command::DeleteLayer => doc.can_remove_layers(&self.selected_layers()),
            Command::ToggleLayerContinuous => self.layers_are(|layer| !layer.is_group()),
            Command::DuplicateCels { .. } => doc.can_duplicate_cels(&self.selected_cels()),
            Command::LinkCels => doc.can_link_cels(&self.selected_cels()),
            Command::LoopFrames => self.can_loop_frames(),
            Command::UnlinkCels => doc.can_unlink_cels(&self.selected_cels()),
            Command::ClearCels => doc.can_clear_cels(&self.selected_cels()),
            Command::CelForward | Command::CelBackward => doc.can_arrange_cels(&self.selected_cels()),
            Command::ResetCelOrder => doc.can_reset_cel_order(&self.selected_cels()),
            Command::CelProperties => self.selected_cels().layers().any(|layer| !sprite.layers()[layer].is_group()),
            Command::ReverseFrames => self.selected_frames().len() > 1,
            Command::NewFrame => !self.has_several_frames() || doc.can_duplicate_frames(&self.selected_frames()),
            Command::DeleteFrame => doc.can_remove_frames(&self.selected_frames()),
            Command::ReverseCels => doc.can_reverse_cels(&self.selected_cels()),
            // Without them there is nothing inside.
            Command::TogglePlayInnerTags => !self.playback.all_frames,
            Command::SetUpPreview(setting) => self.can_set_up_preview(setting),
            Command::Play | Command::PlayOnce | Command::PlayPreview | Command::AskForFrame | Command::UseDurationForAll => {
                sprite.frames().len() > 1
            }
            Command::EditTag(index) | Command::DeleteTag(index) => index < sprite.tags().len(),
            Command::SelectSlices => !sprite.slices().is_empty(),
            Command::RenameSlice => self.selected_slices().len() == 1,
            Command::DeselectSlices
            | Command::DuplicateSlice
            | Command::SliceProperties
            | Command::DeleteSlice => {
                self.selected_slice().is_some()
            }
            Command::ToggleNineSlice | Command::TogglePivot => self.slice_key().is_some(),
            Command::ChangeSliceFromHere => {
                self.selected_slice_keys().iter().any(|(_, key)| key.frame != doc.active_frame())
            }
            Command::ExportSlice => self.selected_slices().len() == 1 && self.slice_region().is_some(),
            Command::FlipTileX | Command::FlipTileY => self.current_tile() != Tile::EMPTY,
            Command::CutTiles | Command::CopyTiles | Command::DeleteTiles | Command::TileProperties => !self.chosen_tiles().is_empty(),
            Command::PasteTiles => self.has_room_for_tiles(),
            Command::SelectTiles { .. } => doc.active_tileset().is_some_and(|i| sprite.tilesets()[i].tiles().len() > 1),
            Command::TilesetMode(_) | Command::TilesetProperties => doc.active_tileset().is_some(),
            Command::DuplicateTileset => doc.active_tileset().is_some() && !sprite.is_locked(doc.active_layer()),
            Command::DeleteTileset => doc.active_tileset().is_some_and(|tileset| doc.can_remove_tileset(tileset)),
            Command::Tilesets => !sprite.tilesets().is_empty(),
            Command::SwapTileAxes => {
                let square = doc.active_tileset().is_some_and(|i| {
                    let tileset = &sprite.tilesets()[i];
                    tileset.tile_width() == tileset.tile_height()
                });
                square && self.current_tile() != Tile::EMPTY
            }
            _ => true,
        }
    }

    /// The shortcut that runs a command at the moment.
    fn shortcut(&self, command: Command) -> Option<KeyboardShortcut> {
        let own = self.keymap.keys(command).first().filter(|_| self.in_context(command) == command);
        own.copied().or_else(|| {
            let mut bindings = self.keymap.bindings();
            bindings.find(|(bound, _)| self.in_context(*bound) == command).map(|(_, keys)| keys[0])
        })
    }

    /// The same as text. Empty if there is none.
    pub(super) fn hint(&self, ctx: &egui::Context, command: Command) -> String {
        let shortcut = self.shortcut(command).or_else(|| match command {
            Command::Tool(tool) => self.shortcut(Command::Tool(tool.counterpart()?)),
            _ => None,
        });
        shortcut.map_or_else(String::new, |shortcut| shortcut_text(ctx, &shortcut))
    }

    /// The menu entry for a command.
    pub(super) fn entry(&self, command: Command) -> Entry<Command> {
        let enabled = self.can_run(command);
        let mut entry = Entry::new(command.icon(), command.label(), enabled, command);
        entry.shortcut = self.shortcut(command);
        if let Command::RunScript(place) = command {
            entry.label = self.script_files.title(place);
        }
        if let Command::RunExtension(place) = command
            && let Some(added) = self.extensions.scripted.command(place)
        {
            entry.label.clone_from(&added.title);
            entry.checked = added.checked;
        }
        if let Command::UseLook(look) = command {
            entry.label = self.look_name(look);
        }
        entry
    }

    pub(super) fn item(&self, menu: &mut Menu, command: Command) {
        menu.add(self.entry(command));
    }

    /// A menu entry with a more fitting name than the usual one.
    pub(super) fn item_as(&self, menu: &mut Menu, label: &str, command: Command) {
        self.item_with(menu, command.icon(), label, command);
    }

    /// A menu entry that looks different depending on what it would do.
    pub(super) fn item_with(
        &self,
        menu: &mut Menu,
        icon: &'static str,
        label: &str,
        command: Command,
    ) {
        let label = label.to_owned();
        menu.add(Entry { icon, label, ..self.entry(command) });
    }

    /// A menu entry for something that is on or off.
    pub(super) fn check_item(&self, menu: &mut Menu, on: bool, command: Command) {
        let checked = Some(on);
        menu.add(Entry { checked, ..self.entry(command) });
    }
}

/// A shortcut for showing. egui spells out some keys, and has symbols for others
/// that do not match our font.
pub(super) fn shortcut_text(ctx: &egui::Context, shortcut: &KeyboardShortcut) -> String {
    let mut text = ctx.format_shortcut(shortcut);
    for (from, to) in [
        ("Equals", "="),
        ("Minus", "-"),
        ("Slash", "/"),
        ("Quote", "'"),
        ("OpenBracket", "["),
        ("CloseBracket", "]"),
        ("OpenCurlyBracket", "{"),
        ("CloseCurlyBracket", "}"),
        ("Comma", ","),
        ("Period", "."),
        ("Semicolon", ";"),
        ("Colon", ":"),
        ("Backslash", "\\"),
        ("Backtick", "`"),
        ("Questionmark", "?"),
        ("Exclamationmark", "!"),
        ("Pipe", "|"),
        ("⏴", "←"),
        ("⏵", "→"),
        ("⏶", "↑"),
        ("⏷", "↓"),
        ("Left", "←"),
        ("Right", "→"),
        ("Up", "↑"),
        ("Down", "↓"),
    ] {
        text = text.replace(from, to);
    }
    if cfg!(target_os = "macos") {
        text = text.replace("Backspace", "Delete");
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;
    use super::super::keymap::Keymap;

    fn command_for(pressed: Key, modifiers: Modifiers) -> Option<(Command, KeyboardShortcut)> {
        Keymap::default().find(pressed, modifiers)
    }

    #[test]
    fn shortcuts_are_unambiguous() {
        let mut seen: Vec<KeyboardShortcut> = Vec::new();
        for (command, keys) in bindings() {
            assert!(!keys.is_empty(), "{command:?}");
            for key in *keys {
                assert!(!seen.contains(key), "{command:?} shares {key:?}");
                seen.push(*key);
                let found = command_for(key.logical_key, key.modifiers);
                assert_eq!(found.map(|(command, _)| command), Some(*command));
            }
        }
    }

    #[test]
    fn extra_modifiers_only_matter_where_they_should() {
        let command = |key, modifiers| command_for(key, modifiers).map(|(command, _)| command);
        let both = Modifiers::COMMAND | Modifiers::SHIFT;
        assert_eq!(command(Key::S, both), Some(Command::SaveAs));
        assert_eq!(command(Key::Plus, both), Some(Command::ZoomIn));
        assert_eq!(command(Key::E, Modifiers::SHIFT), None);
        assert_eq!(command(Key::B, Modifiers::COMMAND), Some(Command::NewBrush));
        assert_eq!(command(Key::B, Modifiers::ALT), Some(Command::NewEmptyFrame));
    }
}
