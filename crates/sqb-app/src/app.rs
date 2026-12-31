mod about;
mod asking;
mod backups;
pub(crate) mod batch;
mod branches;
mod brush_preview;
mod brushes;
mod cel_pictures;
mod cels;
mod checkerboard;
mod color_profiles;
mod color_settings;
mod color_range;
mod commands;
mod console;
mod converting;
mod copies;
mod corners;
mod cursor;
mod debugger;
mod dimming;
mod display;
pub(crate) mod dither_patterns;
mod dock;
mod dropping;
mod dynamics;
mod effects;
mod elements;
mod extensions;
mod export;
mod eyedropper;
mod files;
mod flash;
mod frame_palettes;
mod frame_selection;
mod freehand;
mod gradient;
mod grid;
mod guides;
mod handles;
mod history;
pub(crate) mod images;
mod import;
mod inks;
mod interface_font;
mod keymap;
mod layer_selection;
mod layers;
mod layout;
mod masks;
mod menu;
mod menus;
mod mixing;
mod moving;
mod new_sprite;
mod neighbors;
pub(crate) mod numbered;
mod onion;
#[cfg_attr(target_arch = "wasm32", path = "app/open_with_web.rs")]
mod open_with;
mod outside;
pub(crate) mod palettes;
mod picks;
mod pixel_shapes;
#[cfg(target_arch = "wasm32")]
mod places;
mod playback;
mod projects;
mod recent;
mod right_button;
mod run_command;
mod scale;
mod references;
mod resize;
mod screen;
mod scrolling;
mod screenshot;
mod script_files;
mod scripts;
mod select;
mod selection_numbers;
mod selection_settings;
mod settings;
mod shelf;
mod shapes;
mod shortcuts;
mod slice_picks;
mod second_view;
mod slices;
mod spray;
mod sprite_properties;
mod stabilizer;
mod stamps;
mod start_page;
mod status;
mod swatches;
mod symmetry;
#[cfg_attr(not(target_os = "macos"), path = "app/system_menu_none.rs")]
mod system_menu;
mod tags;
mod text;
mod tiled;
mod tile_picks;
mod tiles;
mod tilesets;
mod timeline;
mod timeline_clipboard;
mod timeline_settings;
mod user_data;
mod value_drag;
mod view_tools;
mod viewer;
mod wheel;
mod work;
mod writing;

use std::{cell::Cell, path::{Path, PathBuf}, rc::Rc};

use eframe::egui::{
    self, Align, Align2, Id, Key, PointerButton, Popup, PopupCloseBehavior, Pos2, Rect, Sense, Vec2,
    ViewportCommand, pos2, vec2,
};
use egui_phosphor::regular as icon;
use sqb_core::{
    Bounds, Brush, Channels, Clip, Color, ColorMode, ColorNames, Combine, Dab, Document, Effect, FillOptions, Loaded, MAX_BRUSH, MAX_INDEXED, Paint, Pattern, PickSource, Picking, Pixel, Reshape, Selection, Shape, TRANSPARENT, Tag, Tile, TileFlips, TilesetMode, brand::APP_NAME,
};

use crate::disk::{self, FileDialog, Wanted};
use crate::{
    platform::is_mac,
    color_picker::ColorPicker,
    shown::sprite_color,
    theme,
    widgets::{
        checker, choices, icon_button, paint_icon, primary_button, primary_button_sized, slider, switch_row, toggle_button, tolerance_field, with_math,
    },
};
use backups::Backups;
use brushes::Brushes;
use checkerboard::CheckerboardDialog;
use commands::Command;
use converting::{ConversionDialog, ConversionSettings};
use extensions::Look;
use export::{GifPreview, Replacing, SheetPreview, StillPreview};
use files::{Files, FolderColors, MoveFiles, RenameSeveral};
use freehand::Freehand;
use gradient::{GradientDrag, GradientOptions};
use grid::GridView;
use handles::{HandleDrag, Turning};
use references::ReferenceDrag;
use keymap::Keymap;
use layers::Rename;
use elements::ElementDrag;
use moving::MoveTarget;
use layout::{Layout, Layouts, Moving, Resizing, Section};
use menu::Menu;
use menus::Opening;
use onion::Onion;
use timeline_clipboard::TimelineClipboard;
use timeline_settings::TimelineSettings;
use outside::{Known, Outside};
use palettes::{OwnPreset, PaletteChoice};
use swatches::{SwatchSize, Swatches};
use playback::{FrameField, PlaybackSettings};
use projects::{Closed, Preview, Project};
use recent::Recent;
use color_range::{ColorRange, RangeSettings};
use effects::{EffectDialog, EffectKind};
use resize::{CanvasSize, SpriteSize};
use right_button::{Borrowed, RightButton};
pub use scale::SMALLEST;
use corners::CORNERS_HINT;
use dimming::Dimming;
use display::Display;
use viewer::ViewerSettings;
use value_drag::{DragSettings, ValueDrag};
use view_tools::ZoomDrag;
use wheel::WheelSettings;
use dock::Dock;
use dynamics::Dynamics;
use guides::Guides;
use import::SheetImport;
use inks::InkSettings;
use mixing::Strengths;
use moving::ShiftDrag;
use new_sprite::NewSettings;
use color_settings::{ColorSettings, ProfileQuestion};
use numbered::Numbered;
use select::{EdgeSettings, MoveDrag, SelectDrag};
use selection_settings::SelectionSettings;
use settings::{Options, SettingsDialog, UndoSettings};
use shapes::{Held, RADIUS_WIDTH, ShapeDrag, shape_hint};
use shortcuts::ShortcutsDialog;
use slices::SliceDrag;
use spray::SpraySettings;
use text::TextTool;
use tile_picks::TilePicks;
use tilesets::TilesetDialog;
use stabilizer::Stabilizer;
use status::Fact;
use symmetry::Axis;
use system_menu::SystemMenu;
use sprite_properties::SpriteDialog;
use user_data::{Notes, UserDataDialog};

const GAP: f32 = theme::GAP;
/// How wide the field for the angle of the brush is.
const ANGLE_WIDTH: f32 = 46.0;
/// Room for what is next to the menus in the bar.
const BAR_BUTTONS: f32 = 130.0;
/// Room for the window buttons, which macOS draws on top of our bar.
const WINDOW_BUTTONS: f32 = if cfg!(target_os = "macos") { 84.0 } else { 0.0 };
/// How far from the edge the first one is.
const BUTTONS_START: f32 = if cfg!(target_os = "macos") { 18.0 } else { 0.0 };

const ASEPRITE: &[&str] = &["aseprite", "ase"];
const PNG: &[&str] = &["png"];

/// Where the arrangement of the sections is kept between runs.
const LAYOUT_KEY: &str = "sections";
/// The same for those with a name.
const LAYOUTS_KEY: &str = "layouts";
/// Whether light mode is on.
const LIGHT_KEY: &str = "light mode";
/// Whether right-clicking the canvas and the palette opens menus.
const RIGHT_CLICK_KEY: &str = "right-click menus";
const ONION_KEY: &str = "onion skin";
const TIMELINE_KEY: &str = "timeline";
const MOVE_TARGET_KEY: &str = "what the move tool goes for";
/// Older versions only had this for it.
const AUTO_SELECT_KEY: &str = "auto-select layer";
const PLAYBACK_KEY: &str = "playback";
const VIEWER_KEY: &str = "preview";
const DIMMING_KEY: &str = "dim other layers";
const GRID_KEY: &str = "grid";
const DISPLAY_KEY: &str = "display";
const PICKER_KEY: &str = "color picker";
/// The palettes that the user has kept.
const PRESETS_KEY: &str = "palette presets";
const DEFAULT_PALETTE_KEY: &str = "default palette";
const SWATCH_SIZE_KEY: &str = "swatch size";
const TILESET_MODE_KEY: &str = "tileset mode";
const SHELF_KEY: &str = "tile shelf";
const SLICE_ART_KEY: &str = "slices with artwork";
const KEEPS_ARTWORK_KEY: &str = "keep artwork when moving colors";
/// The lists of colors for shading that the user has kept.
const SHADES_KEY: &str = "shades";
const BRUSHES_KEY: &str = "brushes";
const SELECTION_KEY: &str = "moving what is selected";
/// What was opened last.
const RECENT_KEY: &str = "recent";
const FOLDER_COLORS_KEY: &str = "folder colors";
const MOVING_KEY: &str = "move files without asking";
const TEXT_KEY: &str = "text";
const CONVERSION_KEY: &str = "conversion";
const NEW_KEY: &str = "new sprite";
const BACKUPS_KEY: &str = "backups";
const UNDO_KEY: &str = "undo";
const OPTIONS_KEY: &str = "options";
const COLORS_KEY: &str = "color profiles";
const START_PAGE_KEY: &str = "start page";
const SHORTCUTS_KEY: &str = "shortcuts";
const THEME_KEY: &str = "theme";
const EXTENSIONS_KEY: &str = "extensions turned off";
const WHEEL_KEY: &str = "mouse wheel";
const SCALE_KEY: &str = "interface size";
const FONT_KEY: &str = "interface font";
const RIGHT_BUTTON_KEY: &str = "right mouse button";
const VALUE_DRAGS_KEY: &str = "value drags";
const SCRIPT_ACCESS_KEY: &str = "trusted scripts";
/// The open folder and its tabs.
const FOLDER_KEY: &str = "folder";
#[cfg(target_arch = "wasm32")]
const SCRIPTS_FOLDER_KEY: &str = "scripts folder";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Tool {
    Pencil,
    Spray,
    Eraser,
    Line,
    Curve,
    Rectangle,
    FilledRectangle,
    Ellipse,
    FilledEllipse,
    Contour,
    Polygon,
    Fill,
    Gradient,
    Blur,
    Jumble,
    Eyedropper,
    Marquee,
    EllipseMarquee,
    Lasso,
    PolygonLasso,
    Wand,
    Move,
    Text,
    Slice,
    Zoom,
    Hand,
}

impl Tool {
    const ALL: [(Self, &str); 26] = [
        (Self::Pencil, icon::PENCIL_SIMPLE),
        (Self::Spray, icon::SPRAY_BOTTLE),
        (Self::Eraser, icon::ERASER),
        (Self::Line, icon::LINE_SEGMENT),
        (Self::Curve, icon::BEZIER_CURVE),
        (Self::Rectangle, icon::RECTANGLE),
        (Self::FilledRectangle, icon::RECTANGLE),
        (Self::Ellipse, icon::CIRCLE),
        (Self::FilledEllipse, icon::CIRCLE),
        (Self::Contour, icon::SCRIBBLE_LOOP),
        (Self::Polygon, icon::PENTAGON),
        (Self::Fill, icon::PAINT_BUCKET),
        (Self::Gradient, icon::GRADIENT),
        (Self::Blur, icon::DROP),
        (Self::Jumble, icon::SHUFFLE),
        (Self::Text, icon::TEXT_T),
        (Self::Eyedropper, icon::EYEDROPPER),
        (Self::Marquee, icon::SELECTION),
        (Self::EllipseMarquee, icon::CIRCLE_DASHED),
        (Self::Lasso, icon::LASSO),
        (Self::PolygonLasso, icon::POLYGON),
        (Self::Wand, icon::MAGIC_WAND),
        (Self::Move, icon::ARROWS_OUT_CARDINAL),
        (Self::Slice, icon::BOUNDING_BOX),
        (Self::Zoom, icon::MAGNIFYING_GLASS),
        (Self::Hand, icon::HAND),
    ];

    fn icon(self) -> &'static str {
        let found = Self::ALL.iter().find(|(tool, _)| *tool == self);
        found.map_or("", |(_, icon)| icon)
    }

    fn name(self) -> &'static str {
        match self {
            Self::Pencil => t!("tools.pencil"),
            Self::Spray => t!("tools.spray"),
            Self::Eraser => t!("tools.eraser"),
            Self::Line => t!("tools.line"),
            Self::Curve => t!("tools.curve"),
            Self::Rectangle => t!("tools.rectangle"),
            Self::FilledRectangle => t!("tools.filled_rectangle"),
            Self::Ellipse => t!("tools.ellipse"),
            Self::FilledEllipse => t!("tools.filled_ellipse"),
            Self::Contour => t!("tools.contour"),
            Self::Polygon => t!("tools.polygon"),
            Self::Fill => t!("tools.fill"),
            Self::Gradient => t!("tools.gradient"),
            Self::Blur => t!("tools.blur"),
            Self::Jumble => t!("tools.jumble"),
            Self::Eyedropper => t!("tools.eyedropper"),
            Self::Marquee => t!("tools.marquee"),
            Self::EllipseMarquee => t!("tools.oval_marquee"),
            Self::Lasso => t!("tools.lasso"),
            Self::PolygonLasso => t!("tools.polygon_lasso"),
            Self::Wand => t!("tools.magic_wand"),
            Self::Move => t!("tools.move"),
            Self::Text => t!("tools.text"),
            Self::Slice => t!("tools.slice"),
            Self::Zoom => t!("tools.zoom"),
            Self::Hand => t!("tools.hand"),
        }
    }

    /// What it draws between two points, if it does.
    fn shape(self) -> Option<Shape> {
        match self {
            Self::Line => Some(Shape::Line),
            Self::Rectangle | Self::FilledRectangle => Some(Shape::Rectangle),
            Self::Ellipse | Self::FilledEllipse => Some(Shape::Ellipse),
            _ => None,
        }
    }

    /// Whether it draws a shape without an outline.
    fn is_filled(self) -> bool {
        matches!(self, Self::FilledRectangle | Self::FilledEllipse)
    }

    /// The same shape filled, or with an outline, or a similar tool. The two share
    /// a key.
    fn counterpart(self) -> Option<Self> {
        match self {
            Self::Rectangle => Some(Self::FilledRectangle),
            Self::FilledRectangle => Some(Self::Rectangle),
            Self::Ellipse => Some(Self::FilledEllipse),
            Self::FilledEllipse => Some(Self::Ellipse),
            Self::Blur => Some(Self::Jumble),
            Self::Jumble => Some(Self::Blur),
            _ => None,
        }
    }

    /// Whether it changes pixels by what is around them, without any color.
    fn mixes(self) -> bool {
        matches!(self, Self::Blur | Self::Jumble)
    }

    /// Whether the brush follows the pointer.
    fn is_freehand(self) -> bool {
        matches!(self, Self::Pencil | Self::Eraser) || self.mixes()
    }

    /// Whether it only changes the view of the sprite.
    fn views(self) -> bool {
        matches!(self, Self::Zoom | Self::Hand)
    }

    /// Whether it selects pixels, which needs Alt for something else.
    fn selects(self) -> bool {
        matches!(
            self,
            Self::Marquee | Self::EllipseMarquee | Self::Lasso | Self::PolygonLasso | Self::Wand
        )
    }
}

/// Which list has something being dragged to a new position.
#[derive(Clone, Copy, PartialEq)]
enum Reorder {
    /// Where the pointer was and how deep the layer was at the start. Moving
    /// sideways changes how deep it goes.
    Layer {
        start_x: f32,
        level: u16,
    },
    /// The active one.
    Frame,
    /// Selecting several, rather, from the one where it started.
    Frames { from: usize },
    /// All that are selected.
    MoveFrames {
        grabbed: usize,
        /// Whether the pointer has been on another one since.
        moved: bool,
    },
    /// Selecting several, too.
    Cels,
    /// Those selected, by the one that was grabbed: its layer and frame.
    MoveCels {
        grabbed: (usize, usize),
        /// Whether the pointer has been on another one since.
        moved: bool,
    },
    Project,
}

/// What to do once unsaved changes have been dealt with.
#[derive(Clone, Copy)]
enum Pending {
    Close,
    /// Tabs before this one have been asked about already.
    Quit { from: usize },
}

enum Dialog {
    /// It is saved in the folder right away, if there is one.
    New { width: u32, height: u32, folder: Option<PathBuf> },
    /// Whether to move files or folders to the trash.
    Trash { paths: Vec<PathBuf>, has_folder: bool },
    RenameFiles(Box<RenameSeveral>),
    MoveFiles(MoveFiles),
    SpriteSize(SpriteSize),
    CanvasSize(CanvasSize),
    Effect(Box<EffectDialog>),
    InsertText(Box<text::TextDialog>),
    Palette(PaletteChoice),
    Gif(GifPreview),
    Sheet(SheetPreview),
    Still(StillPreview),
    /// Before an export takes the place of other files.
    Replace(Box<Replacing>),
    ImportSheet(Box<SheetImport>),
    /// Whether an image is part of an animation.
    Numbered(Numbered),
    /// What to do about the color profile of a file.
    ColorProfile(ProfileQuestion),
    /// The name for the palette.
    SavePreset(String),
    /// The name for the layout.
    SaveLayout(String),
    /// The current one.
    DeleteLayout,
    /// Its place in the palette and the name so far.
    ColorName(usize, String),
    /// How many colors to use at most.
    PaletteFromSprite(usize),
    /// How many colors the palette is to have.
    PaletteSize(usize),
    ReshapeSelection(Reshape),
    ColorRange(Box<ColorRange>),
    Conversion(ConversionDialog),
    Checkerboard(Box<CheckerboardDialog>),
    /// Settings for a tilemap layer, a new one or the active layer turned into
    /// one. The size is for a new tileset.
    Tilemap {
        convert: bool,
        tileset: Option<usize>,
        width: u32,
        height: u32,
        flips: TileFlips,
    },
    /// A tag and its position, or `None` for a new one.
    Tag {
        index: Option<usize>,
        tag: Tag,
        notes: Box<Notes>,
    },
    GoToFrame(FrameField),
    /// The color, text and custom properties of layers, cels or a slice.
    UserData(Box<UserDataDialog>),
    Sprite(Box<SpriteDialog>),
    Tileset(Box<TilesetDialog>),
    Tilesets,
    /// Something still goes on in the background while quitting.
    Working,
    /// What a script asks, or that it is running.
    Script,
    Unsaved(Pending),
    /// The showing sprite's file was changed by something else.
    Outside(Outside),
    Shortcuts(ShortcutsDialog),
    About(Box<about::AboutDialog>),
    Extensions(Box<extensions::ExtensionsDialog>),
    Settings(Box<SettingsDialog>),
    RunCommand(run_command::CommandSearch),
    /// What a run of the app has left that crashed.
    Recovery(backups::Recovery),
    Message(String),
}

/// What the held mouse button is doing on the canvas.
enum Drag {
    /// The right button was pressed here. A click is for the menu; anything
    /// longer is for the tool.
    Undecided(Pos2),
    Pan,
    Zoom(ZoomDrag),
    /// `drawn` says whether the last place is.
    Draw { paint: Paint, last: Dab, drawn: bool },
    Shape(ShapeDrag),
    Artwork(ShiftDrag),
    Gradient(GradientDrag),
    Pick { secondary: bool },
    Select(SelectDrag),
    /// The last of the clicked points being put into place.
    Corner,
    Contour(ContourDrag),
    Spray {
        pixel: Pixel,
        last: (i32, i32),
    },
    Move(MoveDrag),
    /// Picking up connected artwork.
    Element(ElementDrag),
    /// Scaling or turning what is selected.
    Handle(HandleDrag),
    /// Scaling a reference picture.
    Reference(ReferenceDrag),
    Slice(SliceDrag),
    /// Marking what to make a brush of, in pixels.
    TakeBrush {
        from: (i32, i32),
        to: (i32, i32),
        /// Whether to take it away from the sprite.
        cuts: bool,
    },
    /// One of the lines that drawing is mirrored at.
    Axis(Axis),
    /// Changing the size of the brush, or something else.
    Value(ValueDrag),
}

/// A shape being drawn by going around it. It is always closed, and drawn anew
/// whenever the pointer moves.
struct ContourDrag {
    path: Vec<(i32, i32)>,
    pixel: Pixel,
    /// The layer and frame it is on.
    cel: (usize, usize),
}

/// What a mouse button draws with.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Ink {
    color: Color,
    /// The palette entry it was taken from, if any.
    index: Option<usize>,
}

impl Ink {
    fn from_palette(index: usize) -> Self {
        Self {
            color: sqb_core::palette::DEFAULT[index],
            index: Some(index),
        }
    }
}

pub struct App {
    ctx: egui::Context,
    /// The sprite that is showing.
    project: Project,
    /// The other open ones, in the order of their tabs, and where the showing
    /// one goes among them.
    others: Vec<Project>,
    /// Those closed last, to be opened again. The last one is at the end.
    closed: Vec<Closed>,
    /// The project whose file was last looked at for changes by others.
    looked_outside: Option<u64>,
    position: usize,
    last_id: u64,
    dragged_tab: Option<Id>,
    scroll_to_tab: bool,
    /// Where the tabs are, and all of the bar they are in.
    tab_places: Vec<Rect>,
    tab_bar: Rect,
    files: Files,
    folder_colors: FolderColors,
    /// Whether files that are dragged to a folder move right away.
    moves_without_asking: bool,
    recent: Recent,
    other_apps: open_with::OtherApps,
    start_page: start_page::StartPage,
    layout: Layout,
    layouts: Layouts,
    moving: Option<Moving>,
    /// The gutter being dragged.
    resizing: Option<Resizing>,
    /// The section that went with the tool last time.
    tool_section: Section,
    /// The one that was showing in its place, to go back to.
    covered: Option<Section>,
    /// Asked for by a section, for once they have all been shown.
    command: Option<Command>,
    system_menu: Option<SystemMenu>,
    /// Whether the menus are those of the system, instead of in the top bar.
    slim: bool,
    /// To be opened with the next frame, and where.
    opening: Option<(Opening, Option<Pos2>)>,
    /// What was chosen in the drop-down list with that id.
    picked: Option<(Id, usize)>,
    /// Whether right-clicking the canvas and the palette opens menus. Otherwise
    /// it is for the second color, as dragging always is.
    right_click_menus: bool,
    right_button: RightButton,
    borrowed: Option<Borrowed>,
    /// The position on the sprite that the canvas menu is about.
    menu_at: (f64, f64),
    /// Whether the left button counts as the right one until released.
    ctrl_click: bool,
    /// Tabs that are being closed, by the id of their project.
    closing: Vec<u64>,
    /// Images to ask about, the next one last.
    numbered: Vec<Numbered>,
    /// All of the space for views of the sprite, and where the one in use is.
    canvas_space: Rect,
    canvas_rect: Rect,
    tool: Tool,
    brush: Brush,
    /// In degrees, counterclockwise. Squares have one of their own, as they are
    /// mostly upright.
    square_angle: i32,
    line_angle: i32,
    brush_size: i32,
    brushes: Brushes,
    freehand: Freehand,
    /// How round the corners of rectangles are, in pixels.
    corner_radius: i32,
    dynamics: Dynamics,
    stabilizer: Stabilizer,
    /// Settings to start with the next time.
    used_effects: Vec<(EffectKind, Effect, Channels)>,
    move_target: MoveTarget,
    /// Whether dragging slices moves the artwork as well.
    move_slice_art: bool,
    onion: Onion,
    timeline_settings: TimelineSettings,
    playback: PlaybackSettings,
    /// The same for the preview.
    viewer: ViewerSettings,
    /// When everything but the canvas was hidden, if it is.
    only_canvas: Option<f64>,
    dimming: Dimming,
    display: Display,
    grid_view: GridView,
    /// Whether shapes with any number of corners are filled, instead of outlined.
    fill_polygons: bool,
    dock: Dock,
    ink: InkSettings,
    spray: SpraySettings,
    strengths: Strengths,
    text: TextTool,
    /// What selecting does with the selection there is.
    combine: Combine,
    edge: EdgeSettings,
    color_range: RangeSettings,
    conversion: ConversionSettings,
    /// For the next new sprite.
    new_sprite: NewSettings,
    /// How different colors the magic wand takes for the same.
    tolerance: u8,
    turning: Turning,
    selection_settings: SelectionSettings,
    /// Whether some numbers for the selection had no room in the bar.
    numbers_left_out: bool,
    /// Whether it only takes what is connected.
    connected: bool,
    /// What the paint bucket fills.
    fill: FillOptions,
    gradient: GradientOptions,
    /// What the eyedropper takes, also with Alt and from the menu.
    picking: Picking,
    /// Where it looks.
    pick_source: PickSource,
    /// What was copied or pasted last.
    clip: Option<Clip>,
    timeline_clipboard: TimelineClipboard,
    /// What the clipboard was asked for last, and when.
    pasting: Option<(Command, f64)>,
    primary: Ink,
    secondary: Ink,
    /// Whether the picker edits the right mouse button's colour.
    editing_secondary: bool,
    picker: ColorPicker,
    /// The same for the crosshair.
    cursor_picker: ColorPicker,
    guides: Guides,
    /// Whether the picker changes the selected palette entry too.
    editing_palette: bool,
    /// The sprite pixel under the pointer, if any.
    hover: Option<(i32, i32)>,
    drag: Option<Drag>,
    reorder: Option<Reorder>,
    rename: Option<Rename>,
    /// Palettes that the user has kept.
    presets: Vec<OwnPreset>,
    /// What new sprites start with.
    default_palette: Vec<Color>,
    swatches: Swatches,
    tile_picks: TilePicks,
    swatch_size: SwatchSize,
    /// What drawing on a tilemap does to its tiles.
    tileset_mode: TilesetMode,
    /// Whether there is a shelf above the tiles of a tileset.
    shows_shelf: bool,
    /// What several tiles leave behind when a stroke goes on.
    stamp_pattern: Pattern,
    /// Whether indexed artwork looks the same after moving colors, rather than
    /// keeping its positions in the palette.
    keeps_artwork: bool,
    dialog: Option<Dialog>,
    backups: Backups,
    undo_settings: UndoSettings,
    options: Options,
    colors: ColorSettings,
    /// About the color profiles of sprites that were opened.
    profile_questions: Vec<ProfileQuestion>,
    keymap: Keymap,
    scale: scale::Scale,
    interface_font: interface_font::InterfaceFont,
    used_font: interface_font::UsedFont,
    /// The one that the size of the window was last adapted to.
    scale_of_window: f32,
    wheel: WheelSettings,
    value_drags: DragSettings,
    screenshot: Option<screenshot::Wanted>,
    /// What two fingers have moved since the last step.
    wheel_rest: f32,
    /// What goes on in the background.
    works: work::Works,
    scripts: scripts::Scripts,
    script_files: script_files::ScriptFiles,
    extensions: extensions::Extensions,
    /// What the user has answered, to be done before the next picture.
    answers: Vec<asking::Answer>,
    /// What the last run has left, until that is opened again.
    left: Option<files::Session>,
    /// Whether the app was started to open a file, so that the last folder stays closed.
    #[cfg(not(target_arch = "wasm32"))]
    has_given: bool,
    /// Whether the Files section would be there if the last folder was open.
    files_wait: bool,
    /// The one that was chosen, instead of the app's own.
    #[cfg(target_arch = "wasm32")]
    scripts_folder: Option<PathBuf>,
    quitting: bool,
    title: String,
}

impl App {
    pub fn new(ctx: &egui::Context) -> Self {
        theme::install(ctx);
        // Cmd +/-/0 zoom the canvas, not the interface.
        ctx.options_mut(|options| options.zoom_with_keyboard = false);
        Self {
            ctx: ctx.clone(),
            project: Project::placeholder(ctx, 0, &sqb_core::palette::DEFAULT),
            others: Vec::new(),
            closed: Vec::new(),
            looked_outside: None,
            position: 0,
            last_id: 0,
            dragged_tab: None,
            scroll_to_tab: false,
            tab_places: Vec::new(),
            tab_bar: Rect::NOTHING,
            files: Files::default(),
            folder_colors: FolderColors::default(),
            moves_without_asking: false,
            recent: Recent::default(),
            other_apps: Default::default(),
            start_page: Default::default(),
            layout: Layout::default(),
            layouts: Layouts::default(),
            moving: None,
            resizing: None,
            tool_section: Section::Color,
            covered: None,
            command: None,
            system_menu: None,
            slim: false,
            opening: None,
            picked: None,
            right_click_menus: true,
            right_button: RightButton::default(),
            borrowed: None,
            menu_at: (0.0, 0.0),
            ctrl_click: false,
            closing: Vec::new(),
            numbered: Vec::new(),
            canvas_space: Rect::ZERO,
            canvas_rect: Rect::ZERO,
            tool: Tool::Pencil,
            brush: Brush::Square,
            square_angle: 0,
            line_angle: 45,
            brush_size: 1,
            brushes: Brushes::default(),
            freehand: Freehand::default(),
            corner_radius: 0,
            dynamics: Dynamics::default(),
            stabilizer: Stabilizer::default(),
            used_effects: Vec::new(),
            move_target: MoveTarget::default(),
            move_slice_art: false,
            onion: Onion::default(),
            timeline_settings: TimelineSettings::default(),
            playback: PlaybackSettings::default(),
            viewer: ViewerSettings::default(),
            only_canvas: None,
            dimming: Dimming::default(),
            display: Display::default(),
            grid_view: GridView::default(),
            fill_polygons: true,
            dock: Dock::default(),
            ink: InkSettings::default(),
            spray: SpraySettings::default(),
            strengths: Strengths::default(),
            text: TextTool::default(),
            combine: Combine::Replace,
            edge: EdgeSettings::default(),
            color_range: RangeSettings::default(),
            conversion: ConversionSettings::default(),
            new_sprite: NewSettings::default(),
            tolerance: 0,
            turning: Turning::default(),
            selection_settings: SelectionSettings::default(),
            numbers_left_out: false,
            connected: true,
            fill: FillOptions::default(),
            gradient: GradientOptions::default(),
            picking: Picking::default(),
            pick_source: PickSource::default(),
            clip: None,
            timeline_clipboard: TimelineClipboard::default(),
            pasting: None,
            primary: Ink::from_palette(10),
            secondary: Ink::from_palette(6),
            editing_secondary: false,
            picker: ColorPicker::default(),
            cursor_picker: ColorPicker::default(),
            guides: Guides::default(),
            editing_palette: false,
            hover: None,
            drag: None,
            reorder: None,
            rename: None,
            presets: Vec::new(),
            default_palette: sqb_core::palette::DEFAULT.to_vec(),
            swatches: Swatches::default(),
            tile_picks: TilePicks::default(),
            swatch_size: SwatchSize::default(),
            tileset_mode: TilesetMode::default(),
            shows_shelf: false,
            stamp_pattern: stamps::USUAL_PATTERN,
            keeps_artwork: true,
            dialog: None,
            backups: Backups::default(),
            undo_settings: UndoSettings::default(),
            options: Options::default(),
            colors: ColorSettings::default(),
            profile_questions: Vec::new(),
            keymap: Keymap::default(),
            scale: scale::Scale::default(),
            interface_font: Default::default(),
            used_font: Default::default(),
            scale_of_window: 1.0,
            wheel: WheelSettings::default(),
            value_drags: DragSettings::default(),
            screenshot: None,
            wheel_rest: 0.0,
            works: Default::default(),
            scripts: Default::default(),
            script_files: Default::default(),
            extensions: Default::default(),
            answers: Vec::new(),
            left: None,
            #[cfg(not(target_arch = "wasm32"))]
            has_given: false,
            files_wait: false,
            #[cfg(target_arch = "wasm32")]
            scripts_folder: None,
            quitting: false,
            title: String::new(),
        }
    }

    /// Brings back what [`eframe::App::save`] has kept.
    pub fn restore(&mut self, storage: &dyn eframe::Storage) {
        let layout: Option<Layout> = eframe::get_value(storage, LAYOUT_KEY);
        if let Some(layout) = layout.map(Layout::updated).filter(Layout::is_complete) {
            self.layout = layout;
        }
        if let Some(layouts) = eframe::get_value::<Layouts>(storage, LAYOUTS_KEY) {
            self.layouts = layouts.updated();
        }
        if let Some(light) = eframe::get_value(storage, LIGHT_KEY) {
            theme::set_light(&self.ctx, light);
        }
        if let Some(menus) = eframe::get_value(storage, RIGHT_CLICK_KEY) {
            self.right_click_menus = menus;
        }
        if let Some(onion) = eframe::get_value(storage, ONION_KEY) {
            self.onion = onion;
        }
        if let Some(settings) = eframe::get_value(storage, TIMELINE_KEY) {
            self.timeline_settings = settings;
        }
        if let Some(target) = eframe::get_value(storage, MOVE_TARGET_KEY) {
            self.move_target = target;
        } else if eframe::get_value(storage, AUTO_SELECT_KEY) == Some(true) {
            self.move_target = MoveTarget::ClickedLayer;
        }
        if let Some(playback) = eframe::get_value(storage, PLAYBACK_KEY) {
            self.playback = playback;
        }
        if let Some(viewer) = eframe::get_value(storage, VIEWER_KEY) {
            self.viewer = viewer;
        }
        if let Some(dimming) = eframe::get_value(storage, DIMMING_KEY) {
            self.dimming = dimming;
        }
        if let Some(grid) = eframe::get_value(storage, GRID_KEY) {
            self.grid_view = grid;
        }
        if let Some(display) = eframe::get_value(storage, DISPLAY_KEY) {
            self.display = display;
        }
        if let Some(view) = eframe::get_value(storage, PICKER_KEY) {
            self.picker.view = view;
        }
        if let Some(settings) = eframe::get_value(storage, TEXT_KEY) {
            self.text.settings = settings;
        }
        if let Some(settings) = eframe::get_value(storage, CONVERSION_KEY) {
            self.conversion = settings;
        }
        if let Some(settings) = eframe::get_value(storage, NEW_KEY) {
            self.new_sprite = settings;
        }
        if let Some(presets) = eframe::get_value(storage, PRESETS_KEY) {
            self.presets = presets;
        }
        if let Some(palette) = eframe::get_value(storage, DEFAULT_PALETTE_KEY) {
            self.default_palette = palette;
            self.start_with_default_palette();
        }
        if let Some(size) = eframe::get_value(storage, SWATCH_SIZE_KEY) {
            self.swatch_size = size;
        }
        if let Some(moves) = eframe::get_value(storage, SLICE_ART_KEY) {
            self.move_slice_art = moves;
        }
        if let Some(mode) = eframe::get_value(storage, TILESET_MODE_KEY) {
            self.tileset_mode = TilesetMode::ALL.get::<usize>(mode).copied().unwrap_or_default();
        }
        if let Some(shows) = eframe::get_value(storage, SHELF_KEY) {
            self.shows_shelf = shows;
        }
        if let Some(keeps) = eframe::get_value(storage, KEEPS_ARTWORK_KEY) {
            self.keeps_artwork = keeps;
        }
        if let Some(shades) = eframe::get_value(storage, SHADES_KEY) {
            self.ink.saved = shades;
        }
        if let Some(settings) = eframe::get_value(storage, SELECTION_KEY) {
            self.selection_settings = settings;
        }
        if let Some(brushes) = eframe::get_value(storage, BRUSHES_KEY) {
            self.brushes.saved = brushes;
        }
        if let Some(colors) = eframe::get_value(storage, FOLDER_COLORS_KEY) {
            self.folder_colors = colors;
        }
        if let Some(moves) = eframe::get_value(storage, MOVING_KEY) {
            self.moves_without_asking = moves;
        }
        if let Some(settings) = eframe::get_value(storage, BACKUPS_KEY) {
            self.backups.settings = settings;
        }
        if let Some(settings) = eframe::get_value(storage, UNDO_KEY) {
            self.undo_settings = settings;
        }
        if let Some(options) = eframe::get_value(storage, OPTIONS_KEY) {
            self.options = options;
        }
        if let Some(settings) = eframe::get_value(storage, COLORS_KEY) {
            self.use_color_settings(settings);
        }
        if let Some(on) = eframe::get_value(storage, START_PAGE_KEY) {
            self.start_page.on = on;
        }
        if let Some(changes) = eframe::get_value(storage, SHORTCUTS_KEY) {
            self.restore_shortcuts(changes);
        }
        if let Some(theme) = eframe::get_value(storage, THEME_KEY) {
            self.extensions.theme = theme;
        }
        if let Some(off) = eframe::get_value(storage, EXTENSIONS_KEY) {
            self.extensions.off = off;
        }
        if let Some(font) = eframe::get_value(storage, FONT_KEY) {
            self.interface_font = font;
            self.follow_font();
        }
        if let Some(scale) = eframe::get_value(storage, SCALE_KEY) {
            self.scale = scale;
        }
        if let Some(wheel) = eframe::get_value(storage, WHEEL_KEY) {
            self.wheel = wheel;
        }
        if let Some(drags) = eframe::get_value(storage, VALUE_DRAGS_KEY) {
            self.value_drags = drags;
        }
        if let Some(trusted) = eframe::get_value(storage, SCRIPT_ACCESS_KEY) {
            self.scripts.access.trusted = trusted;
        }
        if let Some(button) = eframe::get_value(storage, RIGHT_BUTTON_KEY) {
            self.right_button = button;
        }
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(session) = eframe::get_value(storage, FOLDER_KEY) {
            if self.has_given {
                self.leave_folder(session);
            } else {
                self.restore_folder(session);
            }
        }
        // The browser has to be asked for them first.
        #[cfg(target_arch = "wasm32")]
        {
            self.left = eframe::get_value(storage, FOLDER_KEY);
            self.scripts_folder = eframe::get_value(storage, SCRIPTS_FOLDER_KEY).flatten();
        }
        // Last, as opening the tabs has changed the order.
        if let Some(recent) = eframe::get_value(storage, RECENT_KEY) {
            self.recent = recent;
        }
    }

    pub fn document(&self) -> &Document {
        &self.project.doc
    }

    pub fn tool(&self) -> Tool {
        self.tool
    }

    pub fn is_playing(&self) -> bool {
        self.project.playback.is_some()
    }

    pub fn onion_skin(&self) -> bool {
        self.onion.on
    }

    pub fn dims_other_layers(&self) -> bool {
        self.dimming.on
    }

    pub fn primary(&self) -> Color {
        self.primary.color
    }

    /// The colour the picker is showing.
    fn edited_ink(&mut self) -> &mut Ink {
        if self.editing_secondary {
            &mut self.secondary
        } else {
            &mut self.primary
        }
    }

    /// What a mouse button puts on the canvas.
    fn pixel(&self, secondary: bool) -> Pixel {
        if self.project.doc.places_tiles() {
            // There is only one tile, so the other button takes away.
            return if secondary {
                TRANSPARENT
            } else {
                self.current_tile().to_pixel()
            };
        }
        let ink = if secondary { self.secondary } else { self.primary };
        self.project.doc.pixel_for(ink.color, ink.index)
    }

    /// Where the sprite is on screen, in points.
    pub fn sprite_rect(&self) -> Rect {
        self.project.canvas.sprite_rect(self.canvas_rect)
    }

    pub fn show(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        // Sampled first: the click that closes a menu must not also paint.
        let popup_open = egui::Popup::is_any_open(&ctx);
        self.project.doc.set_background_color(self.secondary.color);
        self.project.doc.set_chosen_cels(self.selected_cels());
        self.project.doc.set_opaque(self.selection_settings.opaque());
        let (matching, rough) = self.conversion.matching();
        sqb_core::match_colors_by(matching, rough);
        self.project.doc.set_tileset_mode(self.tileset_mode);
        self.settle_step_name();
        self.limit_undo();
        self.follow_answers();
        self.follow_scale(&ctx);
        self.follow_font();
        self.follow_tip_delay(&ctx);
        self.follow_screenshot(&ctx);
        self.follow_work(&ctx);
        self.follow_script_files(&ctx);
        self.follow_scripts(&ctx);
        self.follow_extensions(&ctx);

        if ctx.input(|i| i.viewport().close_requested()) && !self.quitting {
            // Asking about unsaved changes may lead to closing after all.
            ctx.send_viewport_cmd(ViewportCommand::CancelClose);
            self.end_drag();
            self.proceed(Pending::Quit { from: 0 }, &ctx);
        }

        self.take_drops(&ctx);
        self.take_script_keys(&ctx);
        self.follow_file_keys(&ctx, popup_open);
        self.follow_swatch_keys(&ctx, popup_open);
        self.follow_timeline_keys(&ctx, popup_open);
        self.follow_tile_keys(&ctx, popup_open);
        let mut command = self.system_choice();
        if self.shows_only_preview() {
            if self.dialog.is_none() {
                self.command = self.only_preview(ui, command);
                self.update_title(&ctx);
                self.update_system_menu();
                return;
            }
            self.toggle_only_preview(&ctx);
        }
        if self.dialog.is_none() && command.is_none() {
            self.cancel_point(&ctx);
            if self.brushes.taking && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Escape)) {
                self.brushes.taking = false;
                self.drag = None;
            }
            if matches!(self.drag, Some(Drag::Artwork(_)))
                && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Escape))
            {
                self.project.doc.cancel_shift();
                self.drag = None;
            }
            self.cancel_moving(&ctx);
            if self.files.is_dragging() && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Escape)) {
                self.files.end_drag();
            }
            self.corner_keys(&ctx);
            self.text_keys(&ctx);
            self.shape_keys(&ctx);
            self.follow_escape(&ctx, popup_open);
            command = self.shortcuts(&ctx);
        }
        // For all of this pass, whatever the menus say.
        let only_canvas = self.shows_only_canvas();
        if !only_canvas {
            egui::Panel::top("bar")
                .exact_size(theme::BAR_HEIGHT)
                .frame(
                    egui::Frame::new()
                        .fill(theme::colors().window)
                        .inner_margin(vec2(GAP, 0.0)),
                )
                .show_separator_line(false)
                .show(ui, |ui| self.top_bar(ui, &mut command));
        }
        self.advance_playback(&ctx);
        self.follow_files(&ctx);
        let busy = self.drag.is_some() || ctx.input(|i| i.pointer.any_down());
        self.look_outside(busy);
        // Nobody wants to lose sight of what they have changed.
        if !busy && self.dialog.is_none() && self.project.doc.is_modified() {
            self.keep_open();
        }
        self.follow_backups(&ctx);
        self.redraw(&ctx);
        if !only_canvas {
            self.around_sections(ui, &mut command);
        }
        let gutter = theme::GUTTER as i8;
        // The bars above and below bring their own space.
        let around = egui::Margin::symmetric(if only_canvas { 0 } else { gutter }, 0);
        egui::CentralPanel::no_frame()
            .frame(egui::Frame::new().fill(theme::colors().window).inner_margin(around))
            .show(ui, |ui| if only_canvas { self.canvas_area(ui, popup_open) } else { self.sections(ui, popup_open) });

        let command = command.or(self.command.take());
        if let Some(command) = command {
            self.run_told(command, &ctx);
        }
        self.run_allowed(&ctx);
        self.ask_about_numbered();
        self.ask_about_profiles();
        self.show_script_windows(&ctx);
        self.console(&ctx);
        self.debugger(&ctx);
        self.show_dialog(&ctx);
        self.show_script_tip(&ctx);
        self.paint_drop_hint(&ctx);
        self.tidy_layer_selection();
        self.tidy_frame_selection();
        self.follow_tool();
        if !ctx.input(|i| i.pointer.any_down()) {
            self.reorder = None;
            self.files.end_drag();
        }
        if self.redraw(&ctx) {
            // The panels were drawn before this change; draw them again.
            ctx.request_repaint();
        }
        self.update_title(&ctx);
        self.update_system_menu();
    }

    /// Brings the showing sprite's textures up to date. Returns whether anything had changed.
    fn redraw(&mut self, ctx: &egui::Context) -> bool {
        let window = self.window_profile();
        let recolored = self.project.follow_profiles(&window);
        let mut changes = self.project.doc.take_changes();
        if recolored {
            changes.region = Some(self.project.doc.sprite().full_region());
            changes.all_frames = true;
        }
        let dim = self.dim();
        let mut dim_changed = self.project.canvas.set_dim(dim) || recolored;
        if self.project.canvas.set_smooth(self.display.smooth) {
            dim_changed = true;
            self.project.onion = None;
        }
        let (sprite, frame) = (self.project.doc.sprite(), self.project.doc.active_frame());
        if changes.region.is_some() || changes.all_frames {
            self.project.edges = None;
            self.guides.forget();
        }
        if let Some(region) = if dim_changed { Some(sprite.full_region()) } else { changes.region } {
            self.project.canvas.upload(ctx, sprite, frame, region);
        }
        if changes.all_frames {
            self.project.thumbnails.update_all(ctx, sprite);
            self.project.viewer.film.forget();
        } else if changes.region.is_some() {
            for frame in sprite.layers()[self.project.doc.active_layer()].links(frame) {
                self.project.thumbnails.update(ctx, sprite, frame);
                self.project.viewer.film.has_changed(frame);
            }
        }
        let linked = sprite.layers()[self.project.doc.active_layer()].is_linked(frame);
        let others = changes.all_frames || (linked && changes.region.is_some());
        let tileset = self.project.doc.active_tileset();
        if changes.region.is_some() || tileset != self.project.atlas.tileset {
            self.project.atlas.update(ctx, sprite, tileset);
        }
        self.redraw_onion(ctx, others || dim_changed) || dim_changed || changes.region.is_some()
    }

    fn top_bar(&mut self, ui: &mut egui::Ui, command: &mut Option<Command>) {
        let bar = ui.max_rect();
        self.window_drag(ui, bar);

        let fullscreen = ui.input(|i| i.viewport().fullscreen.unwrap_or(false));
        // The buttons themselves are always equally large.
        let left = if fullscreen { 0.0 } else { BUTTONS_START + (WINDOW_BUTTONS - BUTTONS_START) / ui.ctx().zoom_factor() };
        ui.horizontal_centered(|ui| {
            if self.slim {
                ui.add_space(left);
                ui.spacing_mut().item_spacing.x = 4.0;
                self.undo_buttons(ui, command);
                return;
            }
            // Inside a menu bar, hovering switches between open menus.
            let menu_bar = egui::MenuBar::new().style(egui::style::StyleModifier::default());
            menu_bar.ui(ui, |ui| {
                ui.add_space(left);
                ui.spacing_mut().item_spacing.x = 4.0;
                self.menus(ui, command);
                ui.add_space(8.0);
                self.undo_buttons(ui, command);
            });
        });
    }

    fn undo_buttons(&self, ui: &mut egui::Ui, command: &mut Option<Command>) {
        for value in [Command::Undo, Command::Redo, Command::ToggleSection(Section::History)] {
            let hint = self.hint(ui.ctx(), value);
            let enabled = self.can_run(value);
            let label = if matches!(value, Command::ToggleSection(_)) { t!("app.undo_history") } else { value.label() };
            if icon_button(ui, value.icon(), label, &hint, enabled).clicked() {
                *command = Some(value);
            }
        }
    }

    /// On macOS our bar is the title bar, so it has to move the window.
    fn window_drag(&self, ui: &egui::Ui, bar: Rect) {
        if !cfg!(target_os = "macos") {
            return;
        }
        let response = ui.interact(bar, Id::unique("window drag"), Sense::click_and_drag());
        if response.double_clicked() {
            let maximized = ui.input(|i| i.viewport().maximized.unwrap_or(false));
            ui.ctx()
                .send_viewport_cmd(ViewportCommand::Maximized(!maximized));
        } else if response.drag_started_by(PointerButton::Primary) {
            ui.ctx().send_viewport_cmd(ViewportCommand::StartDrag);
        }
    }

    fn menus(&self, ui: &mut egui::Ui, command: &mut Option<Command>) {
        ui.scope(|ui| {
            ui.visuals_mut().widgets.inactive.weak_bg_fill = egui::Color32::TRANSPARENT;
            ui.spacing_mut().button_padding.x = 8.0;
            ui.spacing_mut().item_spacing.x = 0.0;
            let menus = self.bar_menus();
            let font = egui::TextStyle::Button.resolve(ui.style());
            let width = |title: &str| ui.painter().layout_no_wrap(title.to_owned(), font.clone(), egui::Color32::PLACEHOLDER).size().x + 16.0;
            if menus.iter().map(|(title, _)| width(title)).sum::<f32>() + BAR_BUTTONS > ui.available_width() {
                let mut all = Menu::default();
                for (title, menu) in menus {
                    all.submenu("", title, menu);
                }
                let button = ui.menu_button("       ", |ui| all.show_below(ui, theme::BAR_HEIGHT));
                paint_icon(ui.painter(), button.response.rect, icon::LIST, 18.0, theme::colors().text);
                button.response.widget_info(|| egui::WidgetInfo::labeled(egui::accesskit::Role::Button, true, t!("app.menu")));
                *command = button.inner.flatten().or(*command);
                return;
            }
            for (title, menu) in menus {
                ui.menu_button(title, |ui| {
                    if let Some(chosen) = menu.show_below(ui, theme::BAR_HEIGHT) {
                        *command = Some(chosen);
                    }
                });
            }
        });
    }

    /// Zooming out and in around how large the sprite is shown, and fitting it.
    /// Goes from right to left.
    fn zoom_buttons(&mut self, ui: &mut egui::Ui, command: &mut Option<Command>) {
        let mut button = |ui: &mut egui::Ui, action: Command| {
            let hint = self.hint(ui.ctx(), action);
            if icon_button(ui, action.icon(), action.label(), &hint, true).clicked() {
                *command = Some(action);
            }
        };
        button(ui, Command::Fit);
        button(ui, Command::ZoomIn);
        let zoom = (self.project.canvas.zoom() * 100.0).round();
        let text = egui::RichText::new(format!("{zoom}%")).size(12.0).color(theme::colors().text);
        // Always as wide, so that the buttons stay under the pointer.
        ui.add_sized(vec2(44.0, 30.0), egui::Label::new(text));
        button(ui, Command::ZoomOut);
    }

    /// What stays in place around the sections: the settings of the tool above
    /// them, and what is only for reading below.
    fn around_sections(&mut self, ui: &mut egui::Ui, command: &mut Option<Command>) {
        let gutter = theme::GUTTER as i8;
        let window = egui::Frame::new().fill(theme::colors().window);
        let card = egui::Frame::new()
            .fill(theme::colors().panel)
            .corner_radius(theme::CARD_RADIUS);

        let margin = egui::Margin {
            left: gutter,
            right: gutter,
            top: 0,
            bottom: gutter,
        };
        egui::Panel::top("tool options")
            .exact_size(theme::OPTIONS_HEIGHT + theme::GUTTER)
            .frame(window.inner_margin(margin))
            .show_separator_line(false)
            .show(ui, |ui| {
                card.inner_margin(vec2(GAP, 0.0)).show(ui, |ui| {
                    ui.set_min_size(ui.available_size());
                    ui.horizontal_centered(|ui| self.tool_options(ui));
                });
            });
        egui::Panel::bottom("status")
            .exact_size(theme::STATUS_HEIGHT)
            .frame(window.inner_margin(vec2(GAP, 0.0)))
            .show_separator_line(false)
            .show(ui, |ui| {
                ui.horizontal_centered(|ui| self.status(ui, command));
            });
    }

    /// How the current tool works. Everything about it belongs here, so that
    /// there is one place to look.
    fn tool_options(&mut self, ui: &mut egui::Ui) {
        let tool = self.tool;
        // As wide for every tool, so that what follows stays in place.
        let layout = egui::Layout::left_to_right(Align::Center);
        ui.allocate_ui_with_layout(vec2(84.0, ui.available_height()), layout, |ui| {
            ui.set_min_width(84.0);
            let name = egui::RichText::new(tool.name()).font(theme::semibold(13.0));
            ui.add(egui::Label::new(name).extend());
        });
        if let Some(hint) = self.point_hint() {
            tool_hint(ui, &hint);
            return;
        }
        if self.brushes.taking {
            tool_hint(ui, t!("brushes.pick.hint"));
            return;
        }
        if !matches!(tool, Tool::Move | Tool::Slice) && !tool.views() && self.project.doc.active_tileset().is_some() {
            ui.allocate_ui_with_layout(vec2(136.0, 30.0), layout, |ui| {
                ui.set_width(136.0);
                self.tile_mode_switch(ui);
            });
            self.tileset_mode_button(ui);
            ui.add_space(GAP);
        }
        let hint = match (tool, self.project.doc.places_tiles()) {
            (Tool::Pencil | Tool::Eraser, _) => {
                self.ink_button(ui);
                self.brush_size_field(ui);
                ui.add_space(GAP);
                self.freehand_buttons(ui);
                self.stabilizer_button(ui);
                self.dynamics_button(ui);
                ui.add_space(GAP);
                if tool == Tool::Eraser && !self.project.doc.places_tiles() {
                    t!("tools.eraser.hint")
                } else {
                    t!("tools.pencil.hint")
                }
            }
            (
                Tool::Line
                | Tool::Curve
                | Tool::Rectangle
                | Tool::FilledRectangle
                | Tool::Ellipse
                | Tool::FilledEllipse
                | Tool::Contour
                | Tool::Polygon,
                _,
            ) => return self.shape_options(ui),
            (Tool::Spray, _) => return self.spray_options(ui),
            (
                Tool::Marquee
                | Tool::EllipseMarquee
                | Tool::Lasso
                | Tool::PolygonLasso
                | Tool::Wand,
                _,
            ) => return self.selection_options(ui),
            (Tool::Fill, _) => return self.fill_options(ui),
            (Tool::Gradient, _) => return self.gradient_options(ui),
            (Tool::Blur | Tool::Jumble, _) => return self.mixing_options(ui),
            (Tool::Eyedropper, _) => return self.eyedropper_options(ui),
            (Tool::Move, _) => return self.move_options(ui),
            (Tool::Text, _) => return self.text_options(ui),
            (Tool::Slice, _) => return self.slice_options(ui),
            (Tool::Zoom | Tool::Hand, _) => return self.view_options(ui),
        };
        tool_hint(ui, hint);
    }

    /// Whether the current tool draws with the brush.
    fn uses_brush(&self) -> bool {
        match self.tool {
            Tool::Pencil | Tool::Spray | Tool::Eraser | Tool::Blur | Tool::Jumble | Tool::Line | Tool::Curve => true,
            Tool::Rectangle | Tool::Ellipse => true,
            Tool::Contour | Tool::Polygon => !self.fill_polygons,
            _ => false,
        }
    }

    fn shape_options(&mut self, ui: &mut egui::Ui) {
        self.ink_button(ui);
        if matches!(self.tool, Tool::Contour | Tool::Polygon) {
            let layout = egui::Layout::left_to_right(Align::Center);
            ui.allocate_ui_with_layout(vec2(156.0, 30.0), layout, |ui| {
                ui.set_width(156.0);
                let selected = usize::from(self.fill_polygons);
                if let Some(choice) = choices(ui, &[t!("tools.outline"), t!("tools.filled")], Some(selected), 6.0) {
                    self.fill_polygons = choice == 1;
                }
            });
            ui.add_space(GAP);
        }
        if self.uses_brush() {
            self.brush_size_field(ui);
            ui.add_space(GAP);
        } else if self.custom_brush().is_some() || self.drawn_stamp().is_some() {
            self.brush_button(ui);
            ui.add_space(GAP);
        }
        if self.tool == Tool::Contour {
            self.stabilizer_button(ui);
            ui.add_space(GAP);
        }
        if self.tool.shape() == Some(Shape::Rectangle) {
            self.radius_field(ui);
            ui.add_space(GAP);
        }
        let hint = match self.tool {
            Tool::Contour => t!("tools.contour.hint"),
            Tool::Polygon if self.project.corners.is_some() => t!(CORNERS_HINT),
            Tool::Polygon => t!("tools.polygon.hint"),
            Tool::Curve => self.curve_hint(),
            tool => &shape_hint(tool),
        };
        tool_hint(ui, hint);
    }

    fn fill_options(&mut self, ui: &mut egui::Ui) {
        self.ink_button(ui);
        // It fills with repetitions of a picture.
        if self.custom_brush().is_some() || self.drawn_stamp().is_some() {
            self.brush_button(ui);
        }
        ui.spacing_mut().item_spacing.x = 8.0;
        // Tiles are either the same or not.
        let tiles = self.project.doc.places_tiles();
        if !tiles {
            tolerance_field(ui, &mut self.fill.tolerance);
        }
        crate::widgets::check_box(ui, &mut self.fill.connected, t!("tools.connected"))
            .on_hover_text(t!("tools.connected.hint"));
        let settings = icon_button(ui, icon::SLIDERS_HORIZONTAL, t!("tools.fill.more"), "", true);
        Popup::from_toggle_button_response(&settings)
            .frame(theme::floating(12, 12))
            .close_behavior(PopupCloseBehavior::CloseOnClickOutside)
            .show(|ui| {
                ui.set_width(236.0);
                if tiles {
                    corners_switch(ui, &mut self.fill);
                } else {
                    fill_switches(ui, &mut self.fill);
                }
            });
        tool_hint(ui, t!("tools.fill.hint"));
    }

    fn brush_size_field(&mut self, ui: &mut egui::Ui) {
        for (brush, icon, label) in [
            (Brush::Square, icon::SQUARE, t!("tools.square_brush")),
            (Brush::Round, icon::CIRCLE, t!("tools.round_brush")),
            (Brush::Line, icon::LINE_SEGMENT, t!("tools.line_brush")),
        ] {
            ui.spacing_mut().item_spacing.x = 2.0;
            if toggle_button(ui, icon, label, "", self.brush == brush && self.custom_brush().is_none() && self.drawn_stamp().is_none(), true).clicked() {
                self.use_brush(brush);
            }
        }
        self.brush_button(ui);
        ui.add_space(4.0);
        ui.spacing_mut().item_spacing.x = 8.0;
        // Several tiles are as large as they are.
        if self.drawn_stamp().is_some() {
            return;
        }
        let label = ui.colored_label(theme::colors().muted, t!("tools.size")).id;
        let hint = t!("tools.size.hint", smaller = self.hint(ui.ctx(), Command::SmallerBrush), larger = self.hint(ui.ctx(), Command::LargerBrush));
        let mut width = self.brush_width();
        let range = 1..=self.custom_brush().map_or(MAX_BRUSH, |custom| custom.max_width());
        // In small windows there may only be room for the number, and for what
        // comes next.
        let next = match self.tool {
            Tool::Spray => 270.0,
            Tool::Pencil | Tool::Eraser => 266.0,
            Tool::Blur | Tool::Jumble => 380.0,
            Tool::Contour => 114.0,
            Tool::Rectangle => 144.0 + RADIUS_WIDTH,
            _ => 76.0,
        };
        let turns = self.brush_angle().is_some();
        let next = if turns { next + ANGLE_WIDTH + 8.0 } else { next };
        // Shorter if there is little room for it and what comes next.
        let room = ui.available_width() - f32::max(next + 10.0, 240.0);
        ui.spacing_mut().slider_width = room.clamp(60.0, 140.0);
        if ui.available_width() > next + 60.0 {
            slider(ui, egui::Slider::new(&mut width, range.clone()).show_value(false))
                .labelled_by(label)
                .on_hover_text(hint);
        }
        let unit = match (self.project.doc.places_tiles(), width) {
            (false, _) => " px",
            (true, 1) => t!("tools.size.tile"),
            (true, _) => t!("tools.size.tiles"),
        };
        let value = egui::DragValue::new(&mut width)
            .range(range)
            .suffix(unit);
        ui.add_sized(vec2(60.0, 28.0), value).labelled_by(label);
        if width != self.brush_width() {
            self.set_brush_width(width);
        }
        let hint = t!("tools.brush_angle.hint", left = self.hint(ui.ctx(), Command::TurnBrush { clockwise: false }), right = self.hint(ui.ctx(), Command::TurnBrush { clockwise: true }));
        if let Some(angle) = self.brush_angle() {
            let value = egui::DragValue::new(angle).range(-90..=90).speed(0.5).suffix("°");
            let field = ui.add_sized(vec2(ANGLE_WIDTH, 28.0), value).on_hover_text(hint);
            field.widget_info(|| egui::WidgetInfo::labeled(egui::Role::SpinButton, true, t!("tools.brush_angle")));
        }
    }

    /// Facts about the sprite and the view of it.
    fn status(&mut self, ui: &mut egui::Ui, command: &mut Option<Command>) {
        let doc = &self.project.doc;
        let sprite = doc.sprite();
        ui.spacing_mut().item_spacing.x = 20.0;
        let color = match sprite.color_mode() {
            ColorMode::Rgb => "RGB",
            ColorMode::Gray => t!("app.grayscale"),
            ColorMode::Indexed { .. } => t!("app.indexed"),
        };
        let mut facts = vec![
            Fact::new(2, format!("{} × {} px", sprite.width(), sprite.height())),
            Fact::new(1, color.to_owned()),
            Fact::new(3, t!("playback.position", frame = self.frame_number(doc.active_frame()), last = self.frame_number(sprite.frames().len() - 1))),
        ];
        self.more_facts(&mut facts);
        let work = if self.works.is_running() { work::WIDTH } else { 0.0 };
        Self::show_facts(ui, facts, status::BUTTONS + work);
        // With an id of its own, or the popups would close whenever the number of
        // facts changes.
        let buttons = egui::UiBuilder::new()
            .scope_id(Id::unique("status buttons"))
            .layout(egui::Layout::right_to_left(Align::Center));
        ui.scope_builder(buttons, |ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            self.zoom_buttons(ui, command);
            let open = self.layout.is_open(Section::Timeline);
            let hint = self.hint(ui.ctx(), Command::ToggleTimeline);
            if toggle_button(ui, icon::FILM_STRIP, t!("app.timeline"), &hint, open, true).clicked() {
                *command = Some(Command::ToggleTimeline);
            }
            self.grid_button(ui);
            self.tiled_button(ui);
            self.symmetry_button(ui);
            self.work_status(ui);
        });
    }

    fn show_timeline(&mut self, open: bool) {
        if self.layout.is_open(Section::Timeline) != open {
            self.layout.set_open(Section::Timeline, open);
        }
        self.project.scroll_to_frame |= open;
    }

    fn color_section(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            let width = (ui.available_width() - 30.0 - 2.0 * 4.0) / 2.0;
            for (secondary, label, color) in [
                (false, t!("app.mouse_button.left"), self.primary.color),
                (true, t!("app.mouse_button.right"), self.secondary.color),
            ] {
                let selected = self.editing_secondary == secondary;
                let hint = t!("app.mouse_button", label = label);
                let chip = color_chip(ui, label, color, width, selected).on_hover_text(hint);
                if chip.clicked() {
                    self.editing_secondary = secondary;
                }
                self.context_menu(&chip, |app, menu| app.color_menu(menu, color));
            }
            let hint = self.hint(ui.ctx(), Command::SwapColors);
            if icon_button(ui, icon::ARROWS_LEFT_RIGHT, t!("app.swap_colors"), &hint, true).clicked() {
                std::mem::swap(&mut self.primary, &mut self.secondary);
            }
        });
        let mut ink = *self.edited_ink();
        let before = ink.color;
        let harmony = self.picker.ui(ui, &mut ink.color);
        if ink.color != before {
            let fixed = |i: &usize| self.project.doc.sprite().is_transparent_index(*i);
            ink.index = ink
                .index
                .filter(|i| self.editing_palette && !fixed(i));
            if let Some(index) = ink.index {
                self.project.doc.set_palette_color(index, ink.color);
            }
            *self.edited_ink() = ink;
        }
        for (response, color) in harmony {
            if response.clicked() {
                self.use_color(color, false);
            }
            if self.right_click_menus {
                self.context_menu(&response, |app, menu| app.harmony_menu(menu, color));
            } else if response.secondary_clicked() {
                self.use_color(color, true);
            }
        }
    }

    /// Draws with a color from now on, wherever it is from.
    fn use_color(&mut self, color: Color, secondary: bool) {
        self.editing_secondary = secondary;
        *self.edited_ink() = Ink { color, index: None };
    }

    /// The canvas below the tabs of the open sprites.
    fn canvas_card(&mut self, ui: &mut egui::Ui, popup_open: bool) {
        let card = ui.max_rect();
        let (strip, body) = card.split_top_bottom_at_y(card.top() + theme::TITLE_HEIGHT);
        let mut command = None;
        ui.scope_builder(egui::UiBuilder::new().max_rect(strip), |ui| {
            self.tab_strip(ui, &mut command);
        });
        self.command = self.command.or(command);
        ui.scope_builder(egui::UiBuilder::new().max_rect(body), |ui| {
            self.canvas_area(ui, popup_open);
        });
        // Rounds the corners by covering them.
        let mut corners = egui::CornerRadius::same(theme::CARD_RADIUS);
        if self.position == 0 && self.project.views.selected() == 0 && !self.shows_start_page() {
            corners.nw = 0;
        }
        let width = theme::GUTTER / 2.0;
        let line = egui::Stroke::new(width, theme::colors().window);
        let sides = body.expand(width).with_min_y(body.top());
        ui.painter()
            .with_clip_rect(sides)
            .rect_stroke(body, corners, line, egui::StrokeKind::Outside);
    }

    fn canvas_area(&mut self, ui: &mut egui::Ui, popup_open: bool) {
        if self.shows_start_page() {
            return self.start_page(ui);
        }
        self.start_page.stays = false;
        self.canvas_space = ui.available_rect_before_wrap();
        let rect = self.choose_view(ui, popup_open);
        self.canvas_rect = rect;
        self.prepare_brush(None);
        self.fit_view(ui);

        // Not reachable with Tab, as it needs the pointer.
        let response = ui.allocate_rect(rect, Sense::CLICK | Sense::DRAG);
        // The lines for resizing sections reach over the edges of the canvas.
        let hovered =
            response.hovered() && response.contains_pointer() && self.dialog.is_none();
        if hovered {
            self.navigate(ui);
        }
        let asks = self.asks_for_point();
        let taking = self.brushes.taking || asks;
        if asks {
            self.ask_for_point(ui, hovered && !popup_open);
        } else if self.project.typing.is_some() {
            self.drag_text(ui, hovered && !popup_open);
        } else {
            self.drag_canvas(ui, hovered && !popup_open);
        }
        self.type_text(ui);
        let alt_picks = self.alt_picks();
        let tool_wanted =
            ui.input(|i| (alt_picks && i.modifiers.alt) || i.key_down(Key::Space));
        self.canvas_context_menu(&response, tool_wanted || taking);

        let painter = ui.painter().with_clip_rect(rect);
        self.prepare_view(&painter);
        let frame = self.project.doc.active_frame();
        let trial = ui.input(|i| i.pointer.hover_pos()).filter(|_| hovered && !popup_open && !tool_wanted && !asks);
        let trial = trial.and_then(|pos| self.brush_trial(pos, ui.input(|i| i.modifiers)));
        let tried = trial.is_some();
        self.project.canvas.set_trial(ui.ctx(), self.project.doc.sprite(), frame, trial.as_ref());
        self.paint_view(ui, &painter);
        self.paint_handles(ui, &painter, hovered);
        self.paint_reference_handles(&painter);
        self.paint_corners(ui, &painter, hovered);
        self.paint_text(ui, &painter);
        self.paint_value_drag(ui, &painter);

        self.hover = None;
        let pointer = ui.input(|i| i.pointer.hover_pos());
        if let Some(pos) = pointer.filter(|_| hovered) {
            let axis = match &self.drag {
                Some(Drag::Axis(axis)) => Some(*axis),
                Some(_) => None,
                None => self.axis_at(pos).filter(|_| !tool_wanted),
            };
            let (space, held) = ui.input(|i| (i.key_down(Key::Space), i.modifiers));
            let changes = self.value_drag_cursor(held).filter(|_| !space);
            if matches!(self.drag, Some(Drag::Pan)) {
                ui.set_cursor_icon(egui::CursorIcon::Grabbing);
            } else if asks {
                self.hover = self.pixel_on_sprite(pos);
            } else if let Some(cursor) = changes {
                ui.set_cursor_icon(cursor);
            } else if let Some(cursor) = self.view_cursor(ui.input(|i| i.modifiers)) {
                ui.set_cursor_icon(cursor);
                self.hover = self.pixel_on_sprite(pos);
            } else if let Some(axis) = axis {
                ui.set_cursor_icon(Self::axis_cursor(axis));
            } else {
                let pixel = self.project.canvas.pixel_at(pos, rect);
                let modifiers = ui.input(|i| i.modifiers);
                // Alt turns a shape that is being drawn.
                let shaping = matches!(self.drag, Some(Drag::Shape(_)));
                let picking = self.tool == Tool::Eyedropper || (alt_picks && modifiers.alt && !shaping);
                let useless = (matches!(self.tool, Tool::Gradient | Tool::Text) || self.tool.mixes()) && self.project.doc.places_tiles();
                if self.project.typing.is_some() {
                    ui.set_cursor_icon(self.text_cursor(pos));
                } else if self.brushes.taking {
                    ui.set_cursor_icon(egui::CursorIcon::Crosshair);
                    self.paint_taking(&painter, pixel);
                } else if let Some(cursor) = self.reference_cursor(pos).or_else(|| self.move_cursor(pos, modifiers)) {
                    ui.set_cursor_icon(cursor);
                } else if self.tool.selects() {
                    ui.set_cursor_icon(self.select_cursor(pos, modifiers));
                } else if self.picks_elements() && (!modifiers.alt || self.drag.is_some() || self.handle_cursor(pos).is_some()) {
                    ui.set_cursor_icon(self.element_cursor(pos, modifiers));
                    self.paint_element(&painter, pos, modifiers);
                } else if self.tool == Tool::Slice && !picking {
                    let cursor = match &self.drag {
                        Some(_) => egui::CursorIcon::Crosshair,
                        None => self.slice_cursor(pos),
                    };
                    ui.set_cursor_icon(cursor);
                } else if picking || (self.project.doc.can_draw() && !useless) {
                    let writes = self.tool == Tool::Text && !picking;
                    ui.set_cursor_icon(if writes { egui::CursorIcon::Text } else { egui::CursorIcon::Crosshair });
                    let cell = self.cell_at(pos);
                    let line = self.line_to(cell, modifiers);
                    if let Some(line) = line.filter(|_| !picking && self.drag.is_none()) {
                        self.paint_line_preview(&painter, line, pixel);
                    }
                    // A stroke may be behind the pointer.
                    let pen = self.pen_behind();
                    if let Some(pen) = pen {
                        Self::paint_pull(&painter, pen, pos);
                    }
                    let cell = pen.map_or(cell, |pen| self.cell_at(pen));
                    let outline = if picking {
                        let (width, height) = self.project.doc.cell_size();
                        let (x, y) = (pixel.0.div_euclid(width) * width, pixel.1.div_euclid(height) * height);
                        let bounds = Bounds { x, y, width, height };
                        Selection::rect(bounds).map_or_else(Vec::new, |cell| cell.outline())
                    } else if self.uses_brush() {
                        let dab = match self.drag {
                            Some(Drag::Draw { last, .. }) => Dab { at: cell, ..last },
                            // As a click would leave it.
                            _ => self.dab(cell, if line.is_some() { 1.0 } else { 0.0 }),
                        };
                        self.project.doc.dab_outline(dab)
                    } else if writes {
                        Vec::new()
                    } else {
                        self.project.doc.cell_outline(cell)
                    };
                    if picking || self.shows_brush_edges(tried) {
                        self.project.canvas.paint_brush(&painter, rect, &outline, self.display.cursor.color());
                    }
                    if self.tool == Tool::Spray && !picking {
                        self.paint_spray(&painter, cell);
                    }
                } else {
                    // The layer is hidden or locked.
                    ui.set_cursor_icon(egui::CursorIcon::NotAllowed);
                }
                self.hover = self.pixel_on_sprite(pos);
            }
            self.paint_crosshair(ui, &painter, pos);
        }
        self.paint_point(ui, &painter, hovered && self.drag.is_none());
        self.paint_guides(&painter, pointer.filter(|_| hovered), ui.input(|i| i.modifiers));
        self.scroll_bars(ui);
        self.other_view(ui);
        if self.shows_only_canvas() {
            self.only_canvas_hint(ui);
        } else {
            self.dock(ui);
        }
    }

    /// Fits the sprite into the view if that is wanted.
    fn fit_view(&mut self, ui: &egui::Ui) {
        let (rect, clear) = (self.canvas_rect, self.clear_part(self.canvas_rect));
        // Changing the zoom while something is being resized would be jumpy.
        let settled = !ui.input(|i| i.pointer.any_down());
        let dt = ui.input(|i| i.stable_dt);
        if self.project.canvas.apply_fit(rect, clear, settled, dt) {
            ui.ctx().request_repaint();
        }
    }

    /// Has a picture ready that suits the zoom.
    fn prepare_view(&mut self, painter: &egui::Painter) {
        let scale = self.project.canvas.zoom() * painter.pixels_per_point();
        let (sprite, frame) = (self.project.doc.sprite(), self.project.doc.active_frame());
        self.project.canvas.prepare(painter.ctx(), sprite, frame, scale);
    }

    /// The sprite and what belongs to it, but nothing about the pointer.
    fn paint_view(&mut self, ui: &egui::Ui, painter: &egui::Painter) {
        let rect = self.canvas_rect;
        painter.rect_filled(rect, 0.0, theme::colors().canvas);
        let (pixels, lines) = (self.pixel_lines(), self.grid_lines());
        let board = self.canvas_board(self.project.canvas.scale());
        self.project.canvas.paint(painter, rect, board, pixels, lines, self.project.doc.tiled());
        if self.tool == Tool::Slice || self.display.slices {
            self.paint_slices(painter);
        }
        self.paint_tile_numbers(painter);
        self.paint_artwork_edges(painter);
        self.paint_flash(painter);
        self.paint_symmetry(painter);
        if let Some(Drag::Gradient(drag)) = &self.drag {
            self.paint_gradient(painter, drag);
        }
        self.paint_selection(ui, painter);
    }

    /// The pixel of the sprite, or of a repetition, at a screen position.
    fn pixel_on_sprite(&self, pos: Pos2) -> Option<(i32, i32)> {
        let doc = &self.project.doc;
        let (x, y) = doc.wrap_pixel(self.project.canvas.pixel_at(pos, self.canvas_rect));
        doc.sprite().contains(x, y).then_some((x, y))
    }

    /// Mouse wheel and pinch zoom; trackpad scrolling pans.
    fn navigate(&mut self, ui: &egui::Ui) {
        // Not the pinch that a wheel with Cmd would be.
        let pinch = |i: &egui::InputState| {
            let zoom = |event: &egui::Event| if let egui::Event::Zoom(by) = event { Some(*by) } else { None };
            i.multi_touch().map_or_else(|| i.events.iter().filter_map(zoom).product(), |touch| touch.zoom_delta)
        };
        let (events, pinch, pointer) = ui.input(|i| (i.events.clone(), pinch(i), i.pointer.hover_pos()));
        let anchor = pointer.unwrap_or(self.canvas_rect.center());
        if pinch != 1.0 {
            self.project.canvas.zoom_by(pinch, self.canvas_rect, anchor);
            return;
        }
        for event in events {
            if let egui::Event::MouseWheel { unit, delta, modifiers, .. } = event {
                self.turn_wheel(unit, delta, modifiers, anchor);
            }
        }
    }

    fn drag_canvas(&mut self, ui: &egui::Ui, may_start: bool) {
        let alt_picks = self.alt_picks();
        let (pressed, any_down, dragging, tool_wanted, pointer, delta) = ui.input(|i| {
            let pressed = [
                PointerButton::Primary,
                PointerButton::Secondary,
                PointerButton::Middle,
            ]
            .into_iter()
            .find(|button| i.pointer.button_pressed(*button));
            (
                pressed,
                i.pointer.any_down(),
                i.pointer.is_decidedly_dragging(),
                (alt_picks && i.modifiers.alt) || i.key_down(Key::Space),
                i.pointer.interact_pos(),
                i.pointer.delta(),
            )
        });
        let Some(pos) = pointer else {
            self.end_drag();
            return;
        };
        self.scroll_along(ui);
        let position = self.project.canvas.pixel_at(pos, self.canvas_rect);
        let cell = self.cell_at(pos);

        let mut started = false;
        if let Some(button) = pressed.filter(|_| may_start && self.drag.is_none()) {
            let menu = !tool_wanted && !self.brushes.taking && self.opens_menu(pos);
            if button == PointerButton::Secondary && menu {
                self.drag = Some(Drag::Undecided(pos));
            } else {
                started = true;
                self.start_drag(ui, button, pos);
            }
        }
        if let Some(Drag::Undecided(from)) = self.drag {
            if dragging {
                started = true;
                self.drag = None;
                self.start_drag(ui, PointerButton::Secondary, from);
                if matches!(self.drag, Some(Drag::Pan)) {
                    self.project.canvas.pan_by(pos - from);
                }
            } else {
                // Holding still for long enough counts as dragging too.
                ui.ctx().request_repaint_after(std::time::Duration::from_millis(50));
            }
        }

        self.drag_element(pos);
        // Taken out so that the arms can use the rest of the app.
        let mut drag = self.drag.take();
        match &mut drag {
            Some(Drag::Pan) => {
                if !started {
                    self.project.canvas.pan_by(delta);
                }
            }
            Some(Drag::Zoom(zoom)) => self.drag_zoom(zoom, pos),
            Some(Drag::Pick { secondary }) => {
                self.pick(self.exact_position(pos), *secondary);
            }
            Some(Drag::Draw { paint, last, drawn }) => {
                // Letting go does not count as moving fast.
                let pos = self.steady_position(ui, pos, !any_down);
                if any_down {
                    self.dynamics.follow(pos, ui.input(|i| i.unstable_dt));
                }
                let cell = self.cell_at(pos);
                if !*drawn || last.at != cell {
                    let dab = self.dab(cell, self.dynamics.level());
                    let doc = &mut self.project.doc;
                    let from = if self.freehand == Freehand::Dots { dab } else { *last };
                    doc.stroke(from, dab, paint, self.freehand == Freehand::PixelPerfect);
                    (*last, *drawn) = (dab, true);
                    self.project.last_point = Some((cell, doc.places_tiles()));
                }
            }
            Some(Drag::Shape(shape)) => {
                self.drag_shape(shape, cell, Held::now(ui, self.snap_grid()));
            }
            Some(Drag::Artwork(artwork)) => {
                let shift = ui.input(|i| i.modifiers.shift);
                self.drag_artwork(artwork, position, shift);
            }
            Some(Drag::Contour(contour)) => {
                let pos = self.steady_position(ui, pos, !any_down);
                self.drag_contour(contour, self.cell_at(pos));
            }
            Some(Drag::Spray { pixel, last }) => {
                let time = if started { 0.0 } else { ui.input(|i| i.unstable_dt) };
                self.spray_along(*last, cell, *pixel, time);
                *last = cell;
                ui.ctx().request_repaint();
            }
            Some(Drag::Gradient(gradient)) => {
                let shift = ui.input(|i| i.modifiers.shift);
                self.drag_gradient(gradient, cell, shift);
            }
            Some(Drag::Select(select)) => {
                let shift = ui.input(|i| i.modifiers.shift);
                self.drag_selection(select, cell, shift);
            }
            Some(Drag::Corner) => {
                let shift = ui.input(|i| i.modifiers.shift);
                self.drag_corner(cell, shift);
            }
            Some(Drag::Move(moving)) => {
                let shift = ui.input(|i| i.modifiers.shift);
                // It may have gone to a layer with tiles.
                self.drag_selected(moving, self.cell_at(pos), shift);
            }
            Some(Drag::Handle(handle)) => {
                let modifiers = ui.input(|i| i.modifiers);
                self.drag_handle(handle, pos, modifiers);
            }
            Some(Drag::Reference(reference)) => {
                let modifiers = ui.input(|i| i.modifiers);
                self.drag_reference(reference, pos, modifiers);
            }
            Some(Drag::Slice(slice)) => self.drag_slice(slice, position),
            Some(Drag::TakeBrush { to, .. }) => *to = position,
            Some(Drag::Axis(axis)) => self.drag_axis(*axis, pos),
            Some(Drag::Value(value)) => self.drag_value(value, pos),
            None | Some(Drag::Undecided(_) | Drag::Element(_)) => {}
        }
        self.drag = drag;
        if !any_down {
            self.finish_zooming();
            if !self.finish_element(ui) {
                self.finish_selecting(ui, pos);
            }
            self.finish_taking();
            self.finish_moving();
            self.end_drag();
        }
    }

    /// The line that a click with Shift draws: from the end of the last stroke.
    fn line_to(&self, cell: (i32, i32), modifiers: egui::Modifiers) -> Option<((i32, i32), (i32, i32))> {
        let freehand = self.tool.is_freehand();
        let (from, tiles) = self.project.last_point.filter(|_| freehand && modifiers.shift)?;
        if tiles != self.project.doc.places_tiles() {
            return None;
        }
        let even = modifiers.command;
        Some((from, if even { Shape::Line.constrain(from, cell) } else { cell }))
    }

    /// Shows the line that a click would draw.
    fn paint_line_preview(
        &self,
        painter: &egui::Painter,
        (from, to): ((i32, i32), (i32, i32)),
        pointer: (i32, i32),
    ) {
        let doc = &self.project.doc;
        let color = self.preview_color(false);
        self.paint_cells(painter, &doc.line_preview(from, to, self.brush_size), pointer, color);
    }

    /// For showing what would be drawn with a button.
    fn preview_color(&self, secondary: bool) -> egui::Color32 {
        let doc = &self.project.doc;
        if self.tool == Tool::Eraser && doc.sprite().is_background(doc.active_layer()) {
            return sprite_color(doc.background_color());
        }
        if self.tool == Tool::Eraser || self.tool.mixes() || doc.places_tiles() || self.has_own_colors(secondary) {
            egui::Color32::from_white_alpha(90)
        } else {
            let color = doc.sprite().resolve(self.pixel(secondary));
            self.inked_preview(color).unwrap_or(egui::Color32::from_white_alpha(90))
        }
    }

    /// Shows cells in a color, around a position in pixels.
    fn paint_cells(
        &self,
        painter: &egui::Painter,
        parts: &[Bounds],
        pointer: (i32, i32),
        color: egui::Color32,
    ) {
        let doc = &self.project.doc;
        let unit = doc.cell_size();
        // On the repetition that the pointer is on, and on those around it.
        let (tiled, sprite) = (doc.tiled(), doc.sprite());
        let near = |at: i32, size: u32, on| {
            let size = size as i32;
            let middle = at.div_euclid(size);
            let near = if on { middle - 1..=middle + 1 } else { 0..=0 };
            near.map(move |i| i * size)
        };
        let shifts: Vec<_> = near(pointer.0, sprite.width(), tiled.x)
            .flat_map(|x| near(pointer.1, sprite.height(), tiled.y).map(move |y| (x, y)))
            .collect();
        let sprite = Bounds {
            x: 0,
            y: 0,
            width: sprite.width() as i32,
            height: sprite.height() as i32,
        };
        for part in parts {
            let bounds = Bounds {
                x: part.x * unit.0,
                y: part.y * unit.1,
                width: part.width * unit.0,
                height: part.height * unit.1,
            };
            // Tiles at the edge may reach past the sprite.
            let bounds = bounds.intersection(sprite);
            for (x, y) in &shifts {
                let bounds = Bounds { x: bounds.x + x, y: bounds.y + y, ..bounds };
                let rect = self.project.canvas.screen_rect(bounds, self.canvas_rect);
                painter.rect_filled(rect, 0.0, color);
            }
        }
    }

    fn drag_contour(&mut self, drag: &mut ContourDrag, cell: (i32, i32)) {
        let doc = &mut self.project.doc;
        // A key may have gone to another frame meanwhile.
        if drag.path.last() == Some(&cell) || drag.cel != (doc.active_layer(), doc.active_frame()) {
            return;
        }
        drag.path.push(cell);
        doc.cancel_stroke();
        doc.draw_polygon(&drag.path, self.brush_size, self.fill_polygons, drag.pixel);
    }

    /// Begins what a button does at a screen position.
    fn start_drag(&mut self, ui: &egui::Ui, button: PointerButton, pos: Pos2) {
        let (space, modifiers) = ui.input(|i| (i.key_down(Key::Space), i.modifiers));
        let mut secondary = button == PointerButton::Secondary;
        if secondary && !space {
            let drag;
            (secondary, drag) = self.start_right_drag(modifiers);
            if drag.is_some() {
                self.drag = drag;
                return;
            }
        }
        if button == PointerButton::Primary && !space {
            self.drag = self.start_value_drag(pos, modifiers);
            if self.drag.is_some() {
                return;
            }
        }
        let pixel = self.pixel(secondary);
        let cell = self.cell_at(pos);
        self.dip_ink(secondary);
        self.start_steady(pos);
        self.name_steps_after_drag();
        if button == PointerButton::Middle || space {
            self.drag = Some(Drag::Pan);
        } else if let Some(drag) = self.start_viewing(pos, secondary, modifiers) {
            self.drag = Some(drag);
        } else if self.brushes.taking {
            let at = self.project.canvas.pixel_at(pos, self.canvas_rect);
            self.drag = Some(Drag::TakeBrush { from: at, to: at, cuts: secondary });
        } else if let Some(axis) = self.axis_at(pos).filter(|_| button == PointerButton::Primary && !modifiers.alt) {
            self.drag = Some(Drag::Axis(axis));
        } else if let Some(drag) = self.grab_reference(pos) {
            self.drag = Some(drag);
        } else if self.start_moving(pos, modifiers) {
            // It is all set.
        } else if self.tool.selects() {
            self.project.playback = None;
            self.drag = self.start_selecting(pos, modifiers);
        } else if self.picks_elements() && (!modifiers.alt || self.handle_cursor(pos).is_some()) {
            self.drag = Some(self.start_element(pos, modifiers));
        } else if modifiers.alt || self.tool == Tool::Eyedropper {
            self.drag = Some(Drag::Pick { secondary });
        } else if self.tool == Tool::Slice {
            self.project.playback = None;
            self.drag = Some(Drag::Slice(self.grab_slice(pos, modifiers)));
        } else if let Some(shape) = self.tool.shape() {
            self.project.playback = None;
            self.drag = Some(Drag::Shape(self.start_shape(shape, cell, pixel)));
        } else if self.tool == Tool::Contour {
            self.project.playback = None;
            let doc = &mut self.project.doc;
            doc.commit();
            self.drag = Some(Drag::Contour(ContourDrag {
                path: Vec::new(),
                pixel,
                cel: (doc.active_layer(), doc.active_frame()),
            }));
        } else if matches!(self.tool, Tool::Curve | Tool::Polygon) {
            self.project.playback = None;
            self.drag = self.click_corner(pos, cell, Combine::Replace, modifiers.shift, secondary);
        } else if self.tool == Tool::Spray {
            self.project.playback = None;
            self.project.doc.commit();
            self.spray.start();
            self.drag = Some(Drag::Spray { pixel, last: cell });
        } else if self.tool == Tool::Text {
            if !secondary {
                self.start_typing(ui, cell);
            }
        } else if self.tool == Tool::Gradient {
            self.project.playback = None;
            self.project.doc.commit();
            self.drag = self.start_gradient(cell, secondary).map(Drag::Gradient);
        } else if self.tool == Tool::Fill {
            self.project.playback = None;
            let fill = self.stopping(&self.fill);
            self.project.doc.fill_similar(cell, pixel, &fill);
            self.project.doc.commit();
        } else {
            self.project.playback = None;
            let pixel = if self.tool == Tool::Eraser && !self.replaces_color(secondary) {
                TRANSPARENT
            } else {
                pixel
            };
            let line = self.line_to(cell, modifiers);
            if let Some((from, to)) = line {
                let doc = &mut self.project.doc;
                doc.line(from, to, self.brush_size, pixel);
                self.project.last_point = Some((to, doc.places_tiles()));
            }
            // If the line does not end at the pointer, there is no going on.
            if line.is_none_or(|(_, to)| to == cell) {
                self.dynamics.start();
                // The line has the usual brush, so that is what it goes on from.
                let drawn = line.is_some();
                let last = self.dab(cell, if drawn { 1.0 } else { 0.0 });
                self.drag = Some(Drag::Draw { paint: self.paint(pixel, secondary), last, drawn });
            } else {
                self.project.doc.commit();
            }
        }
        self.name_steps_after_drag();
    }

    /// Clears what is selected, or the cel. That is one step, whatever else it does.
    fn clear(&mut self) {
        let doc = &mut self.project.doc;
        if !self.options.clear_deselects || doc.selection().is_none() || !doc.can_clear() {
            return doc.clear();
        }
        let group = doc.start_group();
        doc.clear();
        doc.select(None);
        doc.end_group(group, t!("app.clear"));
    }

    /// Takes the colour, or tile, at a position on the sprite.
    fn pick(&mut self, at: (f64, f64), secondary: bool) {
        let (layer, frame) = (self.project.doc.active_layer(), self.project.doc.active_frame());
        let sprite = self.project.doc.sprite();
        if self.project.doc.places_tiles() {
            let tile = sprite.tile_at(layer, frame, at.0.floor() as i32, at.1.floor() as i32);
            if let Some(tile) = tile.filter(|tile| *tile != Tile::EMPTY) {
                self.use_tile(tile);
            }
            return;
        }
        if let Some(found) = sprite.find_color(self.pick_source, layer, frame, at) {
            let current = if secondary { self.secondary } else { self.primary };
            let current = (current.color, current.index);
            let (color, index) = sprite.picked(self.picking, found, current);
            self.editing_secondary = secondary;
            *self.edited_ink() = Ink { color, index };
            if self.options.picking_drops_brush {
                self.brushes.put_away();
            }
        }
    }

    fn end_drag(&mut self) {
        if let Some(Drag::Slice(slice)) = self.drag.take() {
            self.drop_slice(&slice);
        }
        self.project.doc.commit();
        self.give_tool_back();
    }

    fn run(&mut self, command: Command, ctx: &egui::Context) {
        if self.run_for_files(command) || self.run_for_swatches(command) || self.run_for_tiles(command) {
            return;
        }
        let command = self.as_part_command(command);
        if self.type_before(command) || self.bring_back_for(command) {
            return;
        }
        self.project.doc.set_chosen_cels(self.selected_cels());
        if !command.is_instant() {
            self.end_drag();
            self.rename = None;
        }
        self.name_steps_after(command);
        let pointer = ctx.pointer_latest_pos().filter(|pos| self.options.keys_zoom_pointer && self.canvas_rect.contains(*pos));
        let center = pointer.unwrap_or(self.canvas_rect.center());
        let layer = self.project.doc.active_layer();
        let layers = self.selected_layers();
        match command {
            Command::New => self.ask_for_new_sprite(None),
            Command::Open => {
                let dialog = FileDialog::new()
                    .add_filter(t!("app.sprites_and_images"), &images::extensions())
                    .add_filter(t!("app.extensions"), &[extensions::ENDING]);
                self.ask_for_files(dialog, Wanted::Files, Self::open_given);
            }
            Command::OpenFolder => {
                self.ask_for_file(FileDialog::new(), Wanted::Folder, Self::open_folder);
            }
            Command::CloseFolder => self.close_folder(),
            Command::OpenRecent(place) => self.open_recent(place),
            Command::OpenRecentFolder(place) => self.open_recent_folder(place),
            Command::ClearRecent => self.recent.clear(),
            Command::OpenWith(with) => {
                if let Some(file) = self.project.path.clone() {
                    self.open_with(&file, with);
                }
            }
            Command::ReopenTab => self.reopen_tab(),
            Command::ImportSheet => self.ask_about_import(),
            Command::RunScript(_)
            | Command::RunScriptFile
            | Command::RunLastScript
            | Command::OpenScriptsFolder
            | Command::RescanScripts => self.run_for_scripts(command),
            Command::RunExtension(place) => self.run_extension_command(place),
            Command::Extensions => self.dialog = Some(Dialog::Extensions(Box::default())),
            Command::ToggleConsole => self.scripts.console.open ^= true,
            Command::ToggleDebugger => self.toggle_debugger(),
            Command::CloseTab => self.close_view(self.position, self.project.views.selected()),
            Command::CloseAllTabs => self.close_tabs(0..self.project_count()),
            Command::NextTab => self.step_project(true),
            Command::PreviousTab => self.step_project(false),
            Command::Quit => self.proceed(Pending::Quit { from: 0 }, ctx),
            Command::Save => {
                self.save_own(None);
            }
            Command::SaveAs => {
                self.save(None);
            }
            Command::Undo if self.project.corners.is_some() => self.remove_corner(),
            Command::Undo => self.project.doc.undo(),
            Command::Redo => self.project.doc.redo(),
            Command::GoToStep(step) => self.project.doc.go_to_step(step),
            Command::Cut => self.cut(),
            Command::Copy => self.copy(),
            Command::CopyMerged => self.copy_merged(),
            Command::CopyPart(part) => self.copy_part(part, false),
            Command::CutPart(part) => self.copy_part(part, true),
            Command::Paste | Command::PasteAsSprite | Command::PasteAsLayer | Command::PasteAsReference => {
                self.request_paste_for(command);
            }
            Command::InsertText => self.ask_for_text(),
            Command::FillSelection | Command::StrokeSelection => {
                self.project.playback = None;
                let pixel = self.pixel(false);
                if command == Command::FillSelection {
                    self.project.doc.fill_selection(pixel);
                } else {
                    self.project.doc.stroke_selection(pixel);
                }
            }
            Command::Clear => self.clear(),
            Command::SelectAll => self.project.doc.select_all(),
            Command::Reselect => self.project.doc.reselect(),
            Command::InvertSelection => self.project.doc.invert_selection(),
            Command::ReshapeSelection(reshape) => {
                self.dialog = Some(Dialog::ReshapeSelection(reshape));
            }
            Command::SelectColorRange => self.start_color_range(),
            Command::SelectArtwork => self.select_artwork(&layers, false),
            Command::Nudge { x, y } => {
                self.project.playback = None;
                if self.tool == Tool::Move && !self.picks_elements() {
                    self.nudge_artwork((x, y));
                } else if self.moves_only_edges() {
                    self.project.doc.nudge_edges((x, y));
                } else {
                    self.project.doc.nudge((x, y));
                }
            }
            Command::Transform(transform) => {
                self.project.playback = None;
                self.project.doc.transform(transform);
            }
            Command::ShiftAround { x, y } => {
                self.project.playback = None;
                self.project.doc.shift_around((x, y));
            }
            Command::Deselect => {
                self.project.doc.select(None);
                self.project.doc.commit();
            }
            Command::ToggleRightClickMenus => self.right_click_menus = !self.right_click_menus,
            Command::Tool(tool) => {
                self.tool = self.tool_for_key(tool);
                self.brushes.taking = false;
            }
            Command::SmallerBrush => self.step_brush_width(false),
            Command::LargerBrush => self.step_brush_width(true),
            Command::TurnBrush { clockwise } => self.turn_brush(clockwise),
            Command::NewBrush => self.new_brush(),
            Command::UseBrush(place) => self.use_saved_brush(place),
            Command::TransformBrush(_) if self.project.doc.places_tiles() => self.turn_tiles(command),
            Command::TransformBrush(transform) => self.transform_brush(transform),
            Command::Pick { secondary } => self.pick(self.menu_at, secondary),
            Command::SwapColors => std::mem::swap(&mut self.primary, &mut self.secondary),
            Command::CopyHex([r, g, b, _]) => ctx.copy_text(format!("#{r:02X}{g:02X}{b:02X}")),
            Command::AddToPalette(color) => {
                self.add_to_palette(color);
            }
            Command::UsePaletteColor { index, secondary } => {
                self.use_palette_color(index, secondary);
            }
            Command::UseColor { color, secondary } => self.use_color(color, secondary),
            Command::EditPaletteColor(index) => {
                self.use_palette_color(index, false);
                self.editing_palette = true;
                self.layout.set_open(Section::Color, true);
            }
            Command::DeletePaletteColor(index) => self.remove_palette_color(index),
            Command::DeleteColors => self.delete_colors(),
            Command::CutColors => self.cut_colors(),
            Command::CopyColors => self.copy_colors(),
            Command::PasteColors { .. } => self.request_paste_for(command),
            Command::RemapArtwork => self.project.doc.remap_artwork(),
            Command::ToggleKeepArtwork => self.keeps_artwork = !self.keeps_artwork,
            Command::ColorGradient { by_hue } => self.make_gradient(by_hue),
            Command::SwatchSize(size) => self.swatch_size = size,
            Command::SelectColors { used } => self.select_used_colors(used),
            Command::ZoomIn => self.project.canvas.zoom_step(true, self.canvas_rect, center),
            Command::ZoomOut => self.project.canvas.zoom_step(false, self.canvas_rect, center),
            Command::Fit => self.project.canvas.fit(),
            Command::ExportFrame => self.ask_about_frame(),
            Command::ExportFrames => self.ask_about_frames(),
            Command::ExportGif => self.ask_about_gif(),
            Command::ExportSheet => self.ask_about_sheet(),
            Command::RepeatExport => self.repeat_export(),
            Command::ExportTileset => self.ask_about_tileset(),
            Command::NewLayer => self.project.doc.add_layer(),
            Command::NewTilemap => self.tilemap_settings(false),
            Command::NewReference => self.ask_for_reference(),
            Command::FitReference => self.project.doc.fit_reference(),
            Command::RenameLayer => self.rename_layer(),
            Command::LayerProperties => self.edit_user_data(),
            Command::DuplicateLayer => {
                let copies = self.project.doc.duplicate_layers(&layers);
                self.keep_layers(copies);
            }
            Command::LayerFromSelection { cut } => {
                let cels = self.selected_cels();
                self.project.doc.layer_from_selection(&layers, &cels, cut);
            }
            Command::MergeLayers => self.project.doc.merge_layers(&layers),
            Command::FlattenLayers { visible_only } => self.project.doc.flatten_layers(visible_only),
            Command::SoloLayer => self.project.doc.solo_layers(&layers),
            Command::MakeBackground => self.project.doc.make_background(layer),
            Command::MakeTilemap => self.tilemap_settings(true),
            Command::MakePlain if self.project.doc.sprite().is_background(layer) => {
                self.project.doc.free_background();
            }
            Command::MakePlain => {
                if let Err(error) = self.project.doc.convert_to_plain(layer) {
                    self.message(error.to_string());
                }
            }
            Command::ToggleLayerVisible => {
                let visible = self.layers_are(|layer| layer.visible);
                self.project.doc.set_layers_visible(&layers, !visible);
            }
            Command::ToggleLayerContinuous => {
                let continuous = self.layers_are(|layer| layer.continuous);
                self.project.doc.set_layers_continuous(&layers, !continuous);
            }
            Command::ToggleLayerLocked => {
                let locked = self.layers_are(|layer| layer.locked);
                self.project.doc.set_layers_locked(&layers, !locked);
            }
            Command::ToggleGroupCollapsed => self.project.doc.toggle_group_collapsed(layer),
            Command::LayerAbove => self.step_layer(true),
            Command::LayerBelow => self.step_layer(false),
            Command::SelectLayer(layer) => self.go_to_layer(layer),
            Command::Group => self.project.doc.group_layers(&layers),
            Command::Ungroup => self.project.doc.ungroup(),
            Command::DeleteLayer => self.project.doc.remove_layers(&layers),
            Command::PalettePresets => self.choose_palette(),
            Command::SavePreset => self.save_preset(),
            Command::NameColor(place) => self.ask_for_color_name(place),
            Command::SaveDefaultPalette => self.save_default_palette(),
            Command::LoadDefaultPalette => {
                let colors = self.default_palette.clone();
                self.offer_palette(t!("app.default_palette").into(), colors, &ColorNames::default());
            },
            Command::LoadSelection => self.ask_for_selection(),
            Command::SaveSelection => self.ask_where_to_save_selection(),
            Command::LoadPalette => self.ask_for_palette(),
            Command::SavePalette => self.ask_where_to_save_palette(),
            Command::PaletteFromSprite => {
                let most = MAX_INDEXED - usize::from(self.project.doc.sprite().is_indexed());
                self.dialog = Some(Dialog::PaletteFromSprite(most));
            }
            Command::PaletteSize => {
                self.dialog = Some(Dialog::PaletteSize(self.project.doc.sprite().palette().len()));
            }
            Command::SeparatePalette | Command::JoinPalette => self.change_frame_palettes(command),
            Command::SortPalette(order) => {
                self.project.doc.sort_palette(order);
                self.palette_moved();
            }
            Command::ReversePalette => {
                self.project.doc.reverse_palette();
                self.palette_moved();
            }
            Command::DuplicateSprite { merged } => self.duplicate_sprite(merged),
            Command::SpriteFromSelection => self.sprite_from_selection(),
            Command::ResizeSprite => self.resize_sprite(),
            Command::ResizeCanvas => self.resize_canvas(),
            Command::Effect(kind) => self.start_effect(kind),
            Command::CropToSelection => {
                let result = self.project.doc.crop_to_selection();
                self.reshaped(result);
            }
            Command::Trim => {
                let result = self.project.doc.trim();
                self.reshaped(result);
            }
            Command::TrimToGrid => {
                let result = self.project.doc.trim_to_grid();
                self.reshaped(result);
            }
            Command::TransformSprite(transform) => {
                let result = self.project.doc.transform_sprite(transform);
                self.reshaped(result);
            }
            Command::ToggleLayerIds => {
                let on = self.project.doc.sprite().has_layer_ids();
                self.project.doc.set_layer_ids(!on);
            }
            Command::ConvertToIndexed => self.start_conversion(),
            Command::ConvertToRgb => self.project.doc.convert_to_rgb(),
            Command::ConvertToGray => self.start_gray_conversion(),
            Command::MatchColorsBy(matching) => self.conversion.match_by(matching),
            Command::ToggleRoughMatching => self.conversion.rough ^= true,
            Command::NewFrame => self.add_frame(true),
            Command::NewEmptyFrame => self.add_frame(false),
            Command::DeleteFrame => self.delete_frames(),
            Command::DuplicateCels { linked } => self.duplicate_cels(linked),
            Command::LinkCels => {
                let cels = self.selected_cels();
                self.project.doc.link_cels(&cels);
            }
            Command::UnlinkCels => {
                let cels = self.selected_cels();
                self.project.doc.unlink_cels(&cels);
            }
            Command::ClearCels => {
                let cels = self.selected_cels();
                self.project.doc.clear_cels(&cels);
            },
            Command::CelForward | Command::CelBackward => {
                let cels = self.selected_cels();
                let by = if command == Command::CelForward { 1 } else { -1 };
                self.project.doc.shift_cel_order(&cels, by);
            }
            Command::CelProperties => self.edit_cel_user_data(),
            Command::ResetCelOrder => {
                let cels = self.selected_cels();
                self.project.doc.reset_cel_order(&cels);
            }
            Command::ReverseFrames | Command::ReverseCels => {
                let cels = self.selected_cels();
                self.project.playback = None;
                if command == Command::ReverseFrames {
                    self.project.doc.reverse_order(&self.selected_frames());
                } else {
                    self.project.doc.reverse_cels(&cels);
                }
            }
            Command::UseDurationForAll => self.project.doc.use_duration_for_all(),
            Command::PreviousFrame => self.step_frame(false),
            Command::NextFrame => self.step_frame(true),
            Command::FirstFrame => self.go_to_frame(0),
            Command::LastFrame => self.go_to_frame(usize::MAX),
            Command::GoToFrame(frame) => self.go_to_frame(frame),
            Command::AskForFrame => self.ask_for_frame(),
            Command::NewTag => self.new_tag(),
            Command::EditTag(index) => self.edit_tag(index),
            Command::DeleteTag(index) => self.project.doc.remove_tag(index),
            Command::SelectSlices => self.select_all_slices(),
            Command::DeselectSlices => self.select_slices([]),
            Command::RenameSlice => self.rename_slice(),
            Command::DuplicateSlice => self.duplicate_slice(),
            Command::ToggleNineSlice => self.toggle_nine_slice(),
            Command::TogglePivot => self.toggle_pivot(),
            Command::ChangeSliceFromHere => self.change_slice_from_here(),
            Command::ExportSlice => self.export_slice(),
            Command::SliceProperties => self.edit_slice_user_data(),
            Command::SpriteProperties => self.edit_sprite_properties(),
            Command::DeleteSlice => self.delete_slice(),
            Command::FlipTileX | Command::FlipTileY | Command::SwapTileAxes => self.turn_tiles(command),
            Command::ToggleShelf => self.toggle_shelf(),
            Command::PutOnShelf => self.put_down_on_shelf(),
            Command::FitShelf => self.fit_shelf(),
            Command::CutTiles => self.cut_tiles(),
            Command::CopyTiles => self.copy_tiles(),
            Command::PasteTiles => self.request_paste_for(command),
            Command::DeleteTiles => self.delete_tiles(),
            Command::TileProperties => self.edit_tile_user_data(),
            Command::SelectTiles { used } => self.select_used_tiles(used),
            Command::TilesetMode(mode) => self.tileset_mode = mode,
            Command::TilesetProperties | Command::DuplicateTileset | Command::DeleteTileset => {
                self.run_on_tileset(command);
            }
            Command::Tilesets => self.dialog = Some(Dialog::Tilesets),
            Command::Play => self.toggle_playback(ctx, false),
            Command::PlayOnce => self.toggle_playback(ctx, true),
            Command::LoopFrames => self.loop_frames(),
            Command::PlaybackSpeed(_)
            | Command::TogglePlayAllFrames
            | Command::TogglePlayInnerTags
            | Command::ToggleReturnOnStop => self.set_up_playback(command),
            Command::PlayPreview => self.toggle_preview_playback(ctx),
            Command::SetUpPreview(setting) => self.set_up_preview(setting, ctx),
            Command::ZoomPreview { closer } => self.zoom_preview(closer),
            Command::FitPreview => self.fit_preview(),
            Command::ToggleFullScreen => self.toggle_full_screen(ctx),
            Command::ToggleOnlyCanvas => self.toggle_only_canvas(ctx),
            Command::ToggleOnlyPreview => self.toggle_only_preview(ctx),
            Command::Screenshot(purpose) => self.ask_for_screenshot(purpose),
            Command::ToggleTimeline => {
                self.show_timeline(!self.layout.is_open(Section::Timeline));
            }
            Command::ToggleDimming => self.dimming.on = !self.dimming.on,
            Command::ToggleOnionSkin => self.onion.on = !self.onion.on,
            Command::ToggleTiled { across } => self.toggle_tiled(across),
            Command::ToggleGrid => self.grid_view.grid.on = !self.grid_view.grid.on,
            Command::TogglePixelGrid => self.grid_view.pixels.on = !self.grid_view.pixels.on,
            Command::ToggleGuides => self.display.guides = !self.display.guides,
            Command::ToggleSecondView(side) => self.toggle_second_view(side),
            Command::DuplicateView => self.duplicate_view(),
            Command::ToggleArtworkEdges => self.display.artwork = !self.display.artwork,
            Command::ToggleSelectionEdges => self.display.selection = !self.display.selection,
            Command::ToggleSlices => self.display.slices = !self.display.slices,
            Command::ToggleTileNumbers => self.display.tile_numbers = !self.display.tile_numbers,
            Command::Checkerboard => self.set_up_checkerboard(),
            Command::ToggleFlash => self.display.flash = !self.display.flash,
            Command::ToggleSmooth => self.display.smooth = !self.display.smooth,
            Command::ToggleSnap => self.grid_view.snap = !self.grid_view.snap,
            Command::SelectionAsGrid => self.use_selection_as_grid(),
            Command::ToggleMirror(axis) => self.toggle_mirror(axis),
            Command::ToggleSection(section) => {
                self.layout.set_open(section, !self.layout.is_open(section));
            }
            Command::UseLayout(_)
            | Command::SaveLayout
            | Command::DeleteLayout
            | Command::MirrorLayout
            | Command::ResetLayout => self.change_layout(command),
            Command::ToggleLightMode => self.use_look(if theme::is_light() { Look::Dark } else { Look::Light }),
            Command::UseLook(look) => self.use_look(look),
            Command::Shortcuts => self.dialog = Some(Dialog::Shortcuts(self.open_shortcuts())),
            Command::UserGuide => self.open_user_guide(),
            Command::ReleaseNotes => self.open_release_notes(),
            Command::About => self.dialog = Some(Dialog::About(Box::default())),
            Command::RunByName => self.search_commands(),
            Command::Settings => self.dialog = Some(Dialog::Settings(Box::default())),
            Command::RecoverWork => self.offer_recovery(),
        }
        ctx.request_repaint();
    }

    /// Goes on after the showing sprite's changes have been dealt with.
    fn proceed(&mut self, pending: Pending, ctx: &egui::Context) {
        match pending {
            Pending::Close => {
                self.close_project();
                self.close_next_tab();
            }
            Pending::Quit { from } => {
                let mut left = from..self.project_count();
                match left.find(|i| self.project_at(*i).doc.is_modified()) {
                    Some(index) => {
                        // Shows what the question is about.
                        self.select_project(index);
                        let from = index + 1;
                        self.dialog = Some(Dialog::Unsaved(Pending::Quit { from }));
                    }
                    None if self.works.is_busy() => self.dialog = Some(Dialog::Working),
                    None => {
                        self.quitting = true;
                        ctx.send_viewport_cmd(ViewportCommand::Close);
                    }
                }
            }
        }
    }

    /// Opens a file in a new tab, or goes to the one that has it. It stays open.
    pub fn open(&mut self, path: PathBuf) {
        self.open_as(path, false);
    }

    /// Opens a file for a look at it, in place of the one before. If it has a tab
    /// already, that stays the way it is.
    pub fn preview(&mut self, path: PathBuf) {
        self.open_as(path, true);
    }

    fn open_as(&mut self, path: PathBuf, preview: bool) {
        if let Some(index) = self.tab_of(&path) {
            self.select_project(index);
            if !preview {
                self.keep_open();
            }
            return;
        }
        let read = read_file(&path);
        self.take_in(path, preview, read);
    }

    /// The same as [`Self::open`] or [`Self::preview`], but large files are read in
    /// the background and come when they are ready.
    fn open_later(&mut self, path: PathBuf, preview: bool) {
        // Only the last one is worth a look.
        self.works.stop_reading();
        let is_large = disk::fs::metadata(&path).is_ok_and(|about| about.len() > work::LARGE_FILE);
        if !is_large || self.tab_of(&path).is_some() {
            return self.open_as(path, preview);
        }
        self.work(work::Task {
            doing: if preview { work::READING } else { work::OPENING },
            place: path.clone(),
            size: u64::MAX,
            run: Box::new(move |progress| {
                let read = read_file(&path);
                let stopped = progress.is_stopped();
                Box::new(move |app| {
                    if !stopped {
                        app.take_in(path, preview, read);
                    }
                })
            }),
        });
    }

    /// Shows what was read from a file.
    fn take_in(&mut self, path: PathBuf, preview: bool, read: Result<ReadFile, FileFailure>) {
        // It may have been opened while it was read.
        if let Some(index) = self.tab_of(&path) {
            self.select_project(index);
            if !preview {
                self.keep_open();
            }
            return;
        }
        let ReadFile { loaded: Loaded { mut sprite, unsupported, has_profile }, known } = match read {
            Ok(read) => read,
            Err(FileFailure { error, missing }) => {
                if missing {
                    self.recent.forget(&path);
                }
                return self.fail(key!("could_not.open"), &path, &error);
            }
        };
        let (asks, problem) = self.colors.settle(&mut sprite, has_profile);
        // Without a path, saving cannot overwrite the original.
        let copy = !unsupported.is_empty();
        let (own, name) = if copy { (None, Some(copy_name(&path))) } else { (Some(path.clone()), None) };
        if preview {
            self.show_preview(sprite, own, name, Preview { file: path, unsupported, asks: asks.then_some(has_profile) });
        } else {
            self.recent.add_file(&path);
            if copy {
                self.explain_copy(&path, &unsupported);
            }
            self.add_project(sprite, own, name);
            self.explain_missing_tiles();
        }
        self.project.known = (!copy).then_some(known);
        if asks && !preview {
            self.ask_about_profile(has_profile);
        }
        if let Some(problem) = problem {
            self.message(problem);
        }
    }

    fn explain_copy(&mut self, path: &Path, unsupported: &[&'static str]) {
        self.message(t!("app.opened_as_copy", file_name = path.file_name().unwrap_or_default().to_string_lossy(), app_name = APP_NAME, unsupported = unsupported.join(", ")));
    }

    /// Says why tiles are empty that are only in another file.
    fn explain_missing_tiles(&mut self) {
        let files = self.project.doc.sprite().files_with_tiles();
        if files.is_empty() {
            return;
        }
        let list: Vec<String> = files.iter().take(5).map(|file| tilesets::shown_link(file)).collect();
        self.message(t!("app.external_tiles", file_name = self.project.file_name(), app_name = APP_NAME, list = list.join("\n")));
    }

    /// Saves to `path`, or asks where if `None`. Returns whether it was saved.
    pub fn save(&mut self, path: Option<PathBuf>) -> bool {
        self.save_then(path, None)
    }

    /// Saves, and goes on with what is `pending` once that is done. In browsers it may
    /// not be done yet if it had to ask where.
    fn save_then(&mut self, path: Option<PathBuf>, pending: Option<Pending>) -> bool {
        // What is still being moved may not be on all frames yet.
        self.project.doc.commit();
        let sprite = self.project.doc.sprite();
        // A PNG that has gained layers or frames needs a new home, and so does
        // everything from a file that can only be read.
        let path = path.filter(|path| images::fits(sprite, path));
        let Some(path) = path else {
            return self.ask_where_to_save(pending);
        };
        let saved = self.write_sprite(path);
        if let (true, Some(pending)) = (saved, pending) {
            self.proceed(pending, &self.ctx.clone());
        }
        saved
    }

    fn ask_where_to_save(&mut self, pending: Option<Pending>) -> bool {
        let sprite = self.project.doc.sprite();
        let mut name = self.project.file_name();
        if !images::fits(sprite, Path::new(&name)) {
            name = format!("{}.aseprite", stem(Path::new(&name)));
        }
        let mut dialog = FileDialog::new().set_title(t!("app.save_sprite")).set_file_name(name).add_filter(t!("app.aseprite_file"), ASEPRITE);
        for (name, extensions) in images::formats_for(sprite) {
            dialog = dialog.add_filter(name, extensions);
        }
        if let (None, Some(folder)) = (&self.project.path, self.files.folder()) {
            dialog = dialog.set_directory(folder);
        }
        let id = self.project.id();
        let saved = Rc::new(Cell::new(false));
        let done = Rc::clone(&saved);
        self.ask_for_file(dialog, Wanted::Save, move |app, path| {
            // Another tab may be showing by now.
            let Some(tab) = (0..app.project_count()).find(|tab| app.project_at(*tab).id() == id) else {
                return;
            };
            app.select_project(tab);
            app.project.doc.commit();
            done.set(app.write_sprite(path));
            if let (true, Some(pending)) = (done.get(), pending) {
                app.proceed(pending, &app.ctx.clone());
            }
        });
        saved.get()
    }

    /// Writes the sprite to a file, which is its own from then on.
    fn write_sprite(&mut self, path: PathBuf) -> bool {
        if self.tab_of(&path).is_some_and(|tab| tab != self.position) {
            self.fail(key!("could_not.save"), &path, t!("files.already_open"));
            return false;
        }

        let written = images::encode(self.project.doc.sprite(), &path).and_then(|bytes| {
            let known = Known::new(&bytes);
            writing::replace(&path, bytes).map_err(|e| e.to_string())?;
            Ok(known)
        });
        match written {
            Ok(known) => {
                self.project.known = Some(known);
                self.project.doc.mark_saved();
                self.scripts.saved(self.project.id());
                self.recent.add_file(&path);
                self.wrote(&path);
                if self.project.path.as_ref() != Some(&path) {
                    self.files.reveal_showing();
                }
                self.project.path = Some(path);
                self.project.preview = None;
                true
            }
            Err(e) => {
                self.fail(key!("could_not.save"), &path, &e);
                false
            }
        }
    }

    /// `problem` is the key of a text.
    fn fail(&mut self, problem: &'static str, path: &Path, error: &str) {
        let message = format!("{}\n\n{error}", t!(problem, path = path.display()));
        self.message(message);
    }

    /// Shows a message, below any others from opening several files at once.
    fn message(&mut self, text: String) {
        let text = match self.dialog.take() {
            Some(Dialog::Message(before)) => format!("{before}\n\n{text}"),
            _ => text,
        };
        self.dialog = Some(Dialog::Message(text));
    }

    fn show_dialog(&mut self, ctx: &egui::Context) {
        self.end_previews();
        let Some(mut dialog) = self.dialog.take() else {
            return;
        };
        if matches!(dialog, Dialog::Script) && self.scripts.modal().is_some() {
            // The script has made its own.
            self.dialog = Some(dialog);
            return;
        }
        let mut modal = egui::Modal::new(egui::Id::unique("dialog")).frame(theme::floating(16, 20));
        if matches!(dialog, Dialog::Effect(_) | Dialog::ColorRange(_) | Dialog::Conversion(_)) {
            // At the side, where the canvas can be seen.
            modal.area = modal.area.anchor(egui::Align2::RIGHT_CENTER, vec2(-GAP, 0.0));
            modal = modal.backdrop_color(egui::Color32::TRANSPARENT);
        }
        if matches!(dialog, Dialog::Checkerboard(_)) {
            // On the other side, as it is about the preview too.
            modal.area = modal.area.anchor(egui::Align2::LEFT_CENTER, vec2(GAP, 0.0));
            modal = modal.backdrop_color(egui::Color32::TRANSPARENT);
        }
        let modal = modal.show(ctx, |ui| {
                let wide = matches!(dialog, Dialog::Shortcuts(_) | Dialog::Sheet(_) | Dialog::ImportSheet(_));
                let list = matches!(dialog, Dialog::Palette(_) | Dialog::Recovery(_) | Dialog::RunCommand(_) | Dialog::Extensions(_));
                let data = matches!(dialog, Dialog::UserData(_) | Dialog::Sprite(_) | Dialog::Tileset(_) | Dialog::Tag { .. });
                let settings = matches!(dialog, Dialog::Settings(_));
                let width = if data { user_data::WIDTH } else if settings { settings::WIDTH } else { 300.0 };
                ui.set_width(if wide { 640.0 } else if list { 440.0 } else { width });
                let kind = egui::Id::unique(("dialog height", std::mem::discriminant(&dialog)));
                scale::fitted(ui, kind, |ui| match &mut dialog {
                    Dialog::New { width, height, folder } => self.new_dialog(ui, width, height, folder.as_deref()),
                    Dialog::Trash { paths, has_folder } => self.trash_dialog(ui, paths, *has_folder),
                    Dialog::RenameFiles(about) => self.rename_files_dialog(ui, about),
                    Dialog::MoveFiles(about) => self.move_files_dialog(ui, about),
                    Dialog::SpriteSize(size) => self.sprite_size_dialog(ui, size),
                    Dialog::CanvasSize(size) => self.canvas_size_dialog(ui, size),
                    Dialog::Effect(effect) => self.effect_dialog(ui, effect),
                    Dialog::InsertText(about) => self.insert_text_dialog(ui, about),
                    Dialog::Palette(choice) => self.palette_dialog(ui, choice),
                    Dialog::Gif(preview) => self.gif_dialog(ui, preview),
                    Dialog::Sheet(preview) => self.sheet_dialog(ui, preview),
                    Dialog::Still(preview) => self.still_dialog(ui, preview),
                    Dialog::Replace(about) => self.replace_dialog(ui, about),
                    Dialog::ImportSheet(import) => self.import_dialog(ui, import),
                    Dialog::Numbered(images) => self.numbered_dialog(ui, images),
                    Dialog::ColorProfile(question) => self.color_profile_dialog(ui, question),
                    Dialog::SavePreset(name) => self.save_preset_dialog(ui, name),
                    Dialog::SaveLayout(name) => self.save_layout_dialog(ui, name),
                    Dialog::DeleteLayout => self.delete_layout_dialog(ui),
                    Dialog::ColorName(place, name) => self.color_name_dialog(ui, *place, name),
                    Dialog::PaletteFromSprite(limit) => self.palette_from_sprite_dialog(ui, limit),
                    Dialog::PaletteSize(count) => self.palette_size_dialog(ui, count),
                    Dialog::ReshapeSelection(reshape) => self.reshape_dialog(ui, *reshape),
                    Dialog::ColorRange(range) => self.color_range_dialog(ui, range),
                    Dialog::Conversion(about) => self.conversion_dialog(ui, about),
                    Dialog::Checkerboard(dialog) => self.checkerboard_dialog(ui, dialog),
                    Dialog::Tilemap {
                        convert,
                        tileset,
                        width,
                        height,
                        flips,
                    } => self.tilemap_dialog(ui, *convert, tileset, width, height, flips),
                    Dialog::Tag { index, tag, notes } => self.tag_dialog(ui, *index, tag, notes),
                    Dialog::GoToFrame(field) => self.go_to_frame_dialog(ui, field),
                    Dialog::UserData(data) => self.user_data_dialog(ui, data),
                    Dialog::Tilesets => self.tilesets_dialog(ui),
                    Dialog::Tileset(about) => self.tileset_dialog(ui, about),
                    Dialog::Sprite(about) => self.sprite_properties_dialog(ui, about),
                    Dialog::Working => self.working_dialog(ui),
                    Dialog::Script => self.script_dialog(ui),
                    Dialog::Unsaved(pending) => self.unsaved_dialog(ui, *pending),
                    Dialog::Outside(about) => self.outside_dialog(ui, *about),
                    Dialog::Shortcuts(dialog) => self.shortcuts_dialog(ui, dialog),
                    Dialog::About(about) => self.about_dialog(ui, about),
                    Dialog::Extensions(about) => self.extensions_dialog(ui, about),
                    Dialog::Settings(about) => self.settings_dialog(ui, about),
                    Dialog::RunCommand(search) => self.run_command_dialog(ui, search),
                    Dialog::Recovery(recovery) => self.recovery_dialog(ui, recovery),
                    Dialog::Message(message) => {
                        ui.label(message.as_str());
                        ui.add_space(12.0);
                        ui.button(t!("common.ok")).clicked()
                    }
                })
            });
        let mut close = modal.should_close();
        if let Dialog::Effect(effect) = &mut dialog {
            // The canvas is there to be looked at, and clicked by accident.
            close &= !modal.backdrop_response.clicked();
            self.pick_for_effect(effect, &modal.backdrop_response);
        }
        if let Dialog::ColorRange(range) = &mut dialog {
            close &= !modal.backdrop_response.clicked();
            self.pick_for_range(range, &modal.backdrop_response);
        }
        if let Dialog::Conversion(_) = &dialog {
            close &= !modal.backdrop_response.clicked();
        }
        if let Dialog::Script = &dialog {
            close &= !modal.backdrop_response.clicked();
            if close && !modal.inner {
                self.close_script_dialog();
            }
        }
        // A button may have opened a follow-up dialog; that one wins.
        if !modal.inner && !close && self.dialog.is_none() {
            self.dialog = Some(dialog);
        } else {
            self.end_previews();
            ctx.request_repaint();
        }
    }

    /// Dialog bodies return whether the dialog is finished.
    fn unsaved_dialog(&mut self, ui: &mut egui::Ui, pending: Pending) -> bool {
        ui.heading(t!("app.save_changes.title"));
        ui.add_space(8.0);
        ui.label(t!("app.unsaved_changes", file_name = self.project.file_name()));
        ui.add_space(12.0);
        ui.horizontal(|ui| {
            if primary_button(ui, t!("app.save_changes.confirm")).clicked() {
                self.save_own(Some(pending));
                return true;
            }
            if ui.button(t!("app.dont_save")).clicked() {
                self.proceed(pending, ui.ctx());
                return true;
            }
            ui.button(t!("common.cancel")).clicked()
        })
        .inner
    }

    fn map_ctrl_click(&mut self, events: &mut [egui::Event]) {
        for event in events {
            if let egui::Event::PointerButton {
                button: button @ PointerButton::Primary,
                pressed,
                modifiers,
                ..
            } = event
            {
                if *pressed {
                    self.ctrl_click = modifiers.ctrl;
                }
                if self.ctrl_click {
                    *button = PointerButton::Secondary;
                }
            }
        }
    }

    fn update_title(&mut self, ctx: &egui::Context) {
        let marker = if self.project.doc.is_modified() { "• " } else { "" };
        let title = if self.shows_start_page() {
            APP_NAME.to_owned()
        } else {
            format!("{marker}{} — {APP_NAME}", self.project.file_name())
        };
        if title != self.title {
            ctx.send_viewport_cmd(ViewportCommand::Title(title.clone()));
            self.title = title;
        }
    }
}

impl App {
    /// Once the window has closed.
    fn end(&mut self) {
        self.stop_extensions();
        self.works.end();
        self.end_backups();
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        let bar = egui::Rangef::new(0.0, theme::BAR_HEIGHT);
        frame.set_traffic_lights_position(ui.ctx(), bar, BUTTONS_START);
        self.show(ui);
    }

    /// Clicking with Ctrl held is a right-click on macOS.
    fn raw_input_hook(&mut self, _: &egui::Context, input: &mut egui::RawInput) {
        #[cfg(target_arch = "wasm32")]
        crate::web::add_input(input);
        if is_mac() {
            self.map_ctrl_click(&mut input.events);
        }
    }

    #[cfg(target_arch = "wasm32")]
    fn output_hook(&mut self, ctx: &egui::Context, output: &mut egui::FullOutput) {
        crate::web::follow_commands(ctx, output);
    }

    fn save(&mut self, storage: &mut dyn eframe::Storage) {
        self.save_preferences();
        eframe::set_value(storage, LAYOUT_KEY, &self.layout_to_keep());
        eframe::set_value(storage, LAYOUTS_KEY, &self.layouts);
        eframe::set_value(storage, SLICE_ART_KEY, &self.move_slice_art);
        eframe::set_value(storage, LIGHT_KEY, &theme::light_mode());
        eframe::set_value(storage, THEME_KEY, &self.extensions.theme);
        eframe::set_value(storage, RIGHT_CLICK_KEY, &self.right_click_menus);
        eframe::set_value(storage, ONION_KEY, &self.onion);
        eframe::set_value(storage, TIMELINE_KEY, &self.timeline_settings);
        eframe::set_value(storage, MOVE_TARGET_KEY, &self.move_target);
        eframe::set_value(storage, PLAYBACK_KEY, &self.playback);
        eframe::set_value(storage, VIEWER_KEY, &self.viewer);
        eframe::set_value(storage, DIMMING_KEY, &self.dimming);
        eframe::set_value(storage, GRID_KEY, &self.grid_view);
        eframe::set_value(storage, DISPLAY_KEY, &self.display);
        eframe::set_value(storage, PICKER_KEY, &self.picker.view);
        eframe::set_value(storage, TEXT_KEY, &self.text.settings);
        eframe::set_value(storage, CONVERSION_KEY, &self.conversion);
        eframe::set_value(storage, NEW_KEY, &self.new_sprite);
        eframe::set_value(storage, PRESETS_KEY, &self.presets);
        eframe::set_value(storage, DEFAULT_PALETTE_KEY, &self.default_palette);
        eframe::set_value(storage, SWATCH_SIZE_KEY, &self.swatch_size);
        eframe::set_value(storage, TILESET_MODE_KEY, &tilesets::mode_number(self.tileset_mode));
        eframe::set_value(storage, SHELF_KEY, &self.shows_shelf);
        eframe::set_value(storage, KEEPS_ARTWORK_KEY, &self.keeps_artwork);
        eframe::set_value(storage, SHADES_KEY, &self.ink.saved);
        eframe::set_value(storage, BRUSHES_KEY, &self.brushes.saved);
        eframe::set_value(storage, SELECTION_KEY, &self.selection_settings);
        eframe::set_value(storage, RECENT_KEY, &self.recent);
        eframe::set_value(storage, FOLDER_COLORS_KEY, &self.folder_colors);
        eframe::set_value(storage, MOVING_KEY, &self.moves_without_asking);
        eframe::set_value(storage, BACKUPS_KEY, &self.backups.settings);
        eframe::set_value(storage, UNDO_KEY, &self.undo_settings);
        eframe::set_value(storage, OPTIONS_KEY, &self.options);
        eframe::set_value(storage, COLORS_KEY, &self.colors);
        eframe::set_value(storage, START_PAGE_KEY, &self.start_page.on);
        eframe::set_value(storage, SHORTCUTS_KEY, self.changed_shortcuts());
        eframe::set_value(storage, EXTENSIONS_KEY, &self.extensions.off);
        eframe::set_value(storage, SCALE_KEY, &self.scale);
        eframe::set_value(storage, FONT_KEY, &self.interface_font);
        eframe::set_value(storage, WHEEL_KEY, &self.wheel);
        eframe::set_value(storage, VALUE_DRAGS_KEY, &self.value_drags);
        eframe::set_value(storage, SCRIPT_ACCESS_KEY, &self.scripts.access.trusted);
        eframe::set_value(storage, RIGHT_BUTTON_KEY, &self.right_button);
        eframe::set_value(storage, FOLDER_KEY, &self.session());
        #[cfg(target_arch = "wasm32")]
        eframe::set_value(storage, SCRIPTS_FOLDER_KEY, &self.scripts_folder);
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn on_exit(&mut self) {
        self.end();
    }

    #[cfg(target_arch = "wasm32")]
    fn on_exit(&mut self, _: Option<&eframe::glow::Context>) {
        self.end();
    }

    /// Only what is saved above and the window are worth remembering.
    fn persist_egui_memory(&self) -> bool {
        false
    }
}

fn corners_switch(ui: &mut egui::Ui, fill: &mut FillOptions) {
    switch_row(ui, &mut fill.corners, t!("tools.diagonal"))
        .on_hover_text(t!("tools.diagonal.hint"));
}

/// What was read from a file.
struct ReadFile {
    loaded: Loaded,
    known: Known,
}

struct FileFailure {
    error: String,
    missing: bool,
}

fn read_file(path: &Path) -> Result<ReadFile, FileFailure> {
    let bytes = disk::fs::read(path)
        .map_err(|e| FileFailure { error: e.to_string(), missing: e.kind() == std::io::ErrorKind::NotFound })?;
    let loaded = images::read(path, &bytes).map_err(|error| FileFailure { error, missing: false })?;
    Ok(ReadFile { loaded, known: Known::new(&bytes) })
}

/// The settings for filling pixels that are needed less often.
fn fill_switches(ui: &mut egui::Ui, fill: &mut FillOptions) {
    corners_switch(ui, fill);
    switch_row(ui, &mut fill.all_layers, t!("tools.all_layers"))
        .on_hover_text(t!("tools.all_layers.hint"));
    switch_row(ui, &mut fill.stop_at_grid, t!("tools.stop_at_grid"))
        .on_hover_text(t!("tools.stop_at_grid.hint"));
}

/// Explains a tool, as far as there is room.
fn tool_hint(ui: &mut egui::Ui, hint: &str) {
    // A few letters would not help anyone.
    if ui.available_width() < 100.0 {
        return;
    }
    let text = egui::RichText::new(hint).color(theme::colors().muted);
    ui.add(egui::Label::new(text).truncate());
}

fn has_extension(path: &Path, extensions: &[&str]) -> bool {
    path.extension()
        .is_some_and(|e| extensions.iter().any(|known| e.eq_ignore_ascii_case(known)))
}

/// For what cannot be saved to its own file.
fn copy_name(path: &Path) -> String {
    t!("app.copy_name", name = stem(path))
}

fn stem(path: &Path) -> String {
    let stem = path.file_stem().unwrap_or(path.as_os_str());
    stem.to_string_lossy().into_owned()
}

/// Whether Enter confirms a dialog, rather than pressing a focused button.
fn enter_pressed(ctx: &egui::Context) -> bool {
    let free = ctx.text_edit_focused() || ctx.memory(|m| m.focused().is_none());
    free && ctx.input(|i| i.key_pressed(Key::Enter))
}

/// Gap between the two columns that a dialog's fields and buttons share.
const DIALOG_GAP: f32 = 12.0;

fn size_fields(ui: &mut egui::Ui, fields: [(&str, &mut u32); 2], max: u32) {
    let field = |value| egui::DragValue::new(value).range(1..=max).suffix(" px");
    dialog_fields(ui, fields.map(|(label, value)| (label, field(value))));
}

/// Two number fields next to each other, with their labels above.
fn dialog_fields(ui: &mut egui::Ui, fields: [(&str, egui::DragValue<'_>); 2]) {
    let column = (ui.available_width() - DIALOG_GAP) / 2.0;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = DIALOG_GAP;
        for (label, field) in fields {
            ui.vertical(|ui| {
                ui.set_width(column);
                ui.spacing_mut().item_spacing.y = 4.0;
                let label = ui.colored_label(theme::colors().muted, label).id;
                ui.add_sized(vec2(column, 32.0), with_math(field)).labelled_by(label);
            });
        }
    });
}

/// Returns whether to go ahead, and whether to cancel.
fn dialog_buttons(ui: &mut egui::Ui, action: &str, enter: bool) -> (bool, bool) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = DIALOG_GAP;
        let size = vec2((ui.available_width() - DIALOG_GAP) / 2.0, 34.0);
        let cancel = ui.add_sized(size, egui::Button::new(t!("common.cancel"))).clicked();
        let confirm = primary_button_sized(ui, action, size).clicked() || enter;
        (confirm && !cancel, cancel)
    })
    .inner
}

/// The look of every menu. Rows stay flat until hovered.
fn menu_style(ui: &mut egui::Ui) {
    ui.spacing_mut().button_padding = vec2(10.0, 4.0);
    ui.visuals_mut().widgets.inactive.weak_bg_fill = egui::Color32::TRANSPARENT;
    ui.spacing_mut().item_spacing.y = 2.0;
    ui.set_min_width(ui.available_width().clamp(0.0, 200.0));
}

/// The shape of a sprite that size, drawn as an empty canvas. Returns where that
/// is. `pixel` is how large its pixels are in relation to each other's sides.
fn size_preview(ui: &mut egui::Ui, width: u32, height: u32, pixel: Vec2) -> Rect {
    let (rect, response) =
        ui.allocate_exact_size(vec2(ui.available_width(), 156.0), Sense::hover());
    let painter = ui.painter();
    painter.rect_filled(rect, 10.0, theme::colors().canvas);

    let caption = 28.0;
    let mut room = rect.shrink(14.0);
    room.max.y = rect.bottom() - caption;
    let size = vec2(width as f32, height as f32) * pixel;
    let scale = (room.width() / size.x).min(room.height() / size.y);
    let canvas = Rect::from_center_size(room.center(), (size * scale).max(Vec2::splat(1.0)));
    // One square per pixel, or per 2, 4, 8… pixels once those get too small.
    let mut cell = scale;
    while cell < 3.0 {
        cell *= 2.0;
    }
    checker(painter, canvas, cell);

    let label = format!("{width} × {height} px");
    let pos = pos2(rect.center().x, rect.bottom() - caption / 2.0);
    let font = egui::FontId::proportional(12.0);
    painter.text(pos, Align2::CENTER_CENTER, &label, font, theme::colors().muted);
    response.widget_info(|| {
        let role = egui::accesskit::Role::Label;
        egui::WidgetInfo::labeled(role, true, t!("app.preview", label = label))
    });
    canvas
}

/// Shows one mouse button's colour and selects it for editing.
fn color_chip(
    ui: &mut egui::Ui,
    label: &str,
    color: Color,
    width: f32,
    selected: bool,
) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(vec2(width, 30.0), Sense::click());
    let painter = ui.painter();
    if selected || response.hovered() {
        painter.rect_filled(rect, theme::RADIUS, theme::colors().raised);
    }
    let square = Rect::from_center_size(rect.left_center() + vec2(16.0, 0.0), Vec2::splat(18.0));
    checker(painter, square.shrink(1.0), 4.0);
    painter.rect_filled(square, 4.0, sprite_color(color));
    let text = if selected { theme::colors().text } else { theme::colors().muted };
    let pos = rect.left_center() + vec2(32.0, 0.0);
    let font = egui::FontId::proportional(13.0);
    painter.text(pos, Align2::LEFT_CENTER, label, font, text);
    response.widget_info(|| {
        let role = egui::accesskit::Role::Button;
        egui::WidgetInfo::selected(role, true, selected, t!("app.mouse_button.color", label = label))
    });
    response
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::accesskit::Role;

    #[test]
    fn ctrl_click_is_a_right_click_until_released() {
        let mut app = App::new(&egui::Context::default());
        let mut button = |pressed, modifiers| {
            let mut events = [egui::Event::PointerButton {
                pos: Pos2::ZERO,
                button: PointerButton::Primary,
                pressed,
                modifiers,
            }];
            app.map_ctrl_click(&mut events);
            let [egui::Event::PointerButton { button, .. }] = events else {
                unreachable!()
            };
            button
        };
        let (ctrl, none) = (egui::Modifiers::CTRL, egui::Modifiers::NONE);
        assert_eq!(button(true, ctrl), PointerButton::Secondary);
        assert_eq!(button(false, none), PointerButton::Secondary);
        assert_eq!(button(true, none), PointerButton::Primary);
        assert_eq!(button(false, ctrl), PointerButton::Primary);
    }

    /// With the menus at the top of the screen, as on macOS.
    #[test]
    fn the_settings_of_every_tool_fit_in_their_bar() {
        use egui_kittest::kittest::Queryable as _;
        let mut harness = egui_kittest::Harness::builder()
            // The smallest window the app allows.
            .with_size(vec2(860.0, 640.0))
            .build_ui_state(
                |ui, app: &mut Option<App>| {
                    let ctx = ui.ctx().clone();
                    let new = || {
                        let mut app = App::new(&ctx);
                        app.slim = true;
                        // Has a switch of its own in front of the settings.
                        app.project.doc.add_tilemap(None, 8, 8);
                        // And something to change the size of.
                        app.project.doc.set_tile_mode(false);
                        app.project.doc.select_all();
                        app
                    };
                    app.get_or_insert_with(new).show(ui);
                },
                None,
            );
        harness.run();
        assert!(harness.query_by_label("File").is_none());
        for (tool, _) in Tool::ALL {
            harness.state_mut().as_mut().unwrap().tool = tool;
            // With as many settings as there can be.
            harness.state_mut().as_mut().unwrap().brush = Brush::Line;
            harness.state_mut().as_mut().unwrap().brush_size = 8;
            harness.run();
            let name = harness.get_all_by_label(tool.name()).next().unwrap().rect();
            let bar = theme::BAR_HEIGHT..theme::BAR_HEIGHT + theme::OPTIONS_HEIGHT;
            assert!(bar.contains(&name.top()), "{tool:?} {name}");
            let fields = [Role::Button, Role::CheckBox, Role::SpinButton, Role::Slider];
            for field in fields.into_iter().flat_map(|role| harness.query_all_by_role(role)) {
                let rect = field.rect();
                // The bar has a margin inside and outside.
                let end = if bar.contains(&rect.center().y) { 860.0 - theme::GUTTER - GAP } else { 852.0 };
                assert!(rect.right() <= end + 0.5, "{tool:?} {rect}");
            }
            if let Some(folder) = std::env::var_os("SQB_SCREENSHOTS") {
                let image = harness.render().unwrap();
                let name = format!("slim-{}.png", tool.name());
                image.save(Path::new(&folder).join(name)).unwrap();
            }
        }
    }
}
