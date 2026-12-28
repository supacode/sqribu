mod layers;
mod slices;
mod tags;
mod tiles;
mod timeline;

use std::path::{Path, PathBuf};

use eframe::egui::{
    self, Align, Align2, Area, Id, Key, KeyboardShortcut, Layout, Modifiers, MouseWheelUnit,
    PointerButton, Rect, Sense, Stroke, StrokeKind, Vec2, ViewportCommand, pos2, vec2,
};
use egui_phosphor::regular as icon;
use sprite_core::{
    Color, Document, Image, MAX_SIZE, Pixel, Sprite, TRANSPARENT, Tag, Tile, brand::APP_NAME,
    decode_aseprite, decode_png, encode_aseprite, encode_png, is_aseprite,
};

use crate::{
    canvas::Canvas,
    color_picker::ColorPicker,
    theme,
    widgets::{
        checker, choices, color32, divider, field, heading_with_buttons, icon_button, panel_button,
        primary_button, primary_button_sized, section, swatch, toggle_button, tool_button,
    },
};
use layers::Rename;
use slices::SliceDrag;
use tiles::Atlas;
use timeline::{Playback, Thumbnails};

const MAX_BRUSH: i32 = 32;
const GAP: f32 = theme::GAP;
/// Square sizes offered for a new sprite.
const SIZE_PRESETS: [u32; 5] = [16, 32, 64, 128, 256];

/// Room for the window buttons, which macOS draws on top of our bar.
const WINDOW_BUTTONS: f32 = if cfg!(target_os = "macos") { 84.0 } else { 0.0 };

const NEW: KeyboardShortcut = KeyboardShortcut::new(Modifiers::COMMAND, Key::N);
const OPEN: KeyboardShortcut = KeyboardShortcut::new(Modifiers::COMMAND, Key::O);
const SAVE: KeyboardShortcut = KeyboardShortcut::new(Modifiers::COMMAND, Key::S);
const SAVE_AS: KeyboardShortcut =
    KeyboardShortcut::new(Modifiers::COMMAND.plus(Modifiers::SHIFT), Key::S);
const QUIT: KeyboardShortcut = KeyboardShortcut::new(Modifiers::COMMAND, Key::Q);
const UNDO: KeyboardShortcut = KeyboardShortcut::new(Modifiers::COMMAND, Key::Z);
const REDO: KeyboardShortcut =
    KeyboardShortcut::new(Modifiers::COMMAND.plus(Modifiers::SHIFT), Key::Z);
const REDO_ALT: KeyboardShortcut = KeyboardShortcut::new(Modifiers::COMMAND, Key::Y);
const ZOOM_IN: KeyboardShortcut = KeyboardShortcut::new(Modifiers::COMMAND, Key::Equals);
const ZOOM_IN_PLUS: KeyboardShortcut = KeyboardShortcut::new(Modifiers::COMMAND, Key::Plus);
const ZOOM_OUT: KeyboardShortcut = KeyboardShortcut::new(Modifiers::COMMAND, Key::Minus);
const FIT: KeyboardShortcut = KeyboardShortcut::new(Modifiers::COMMAND, Key::Num0);
const EXPORT_SHEET: KeyboardShortcut = KeyboardShortcut::new(Modifiers::COMMAND, Key::E);
const NEW_LAYER: KeyboardShortcut = KeyboardShortcut::new(Modifiers::SHIFT, Key::N);
const GROUP: KeyboardShortcut = KeyboardShortcut::new(Modifiers::COMMAND, Key::G);
const UNGROUP: KeyboardShortcut =
    KeyboardShortcut::new(Modifiers::COMMAND.plus(Modifiers::SHIFT), Key::G);
const NEW_FRAME: KeyboardShortcut = KeyboardShortcut::new(Modifiers::ALT, Key::N);
const NEW_EMPTY_FRAME: KeyboardShortcut = KeyboardShortcut::new(Modifiers::ALT, Key::B);
const DELETE_FRAME: KeyboardShortcut = KeyboardShortcut::new(Modifiers::ALT, Key::C);
const TIMELINE: KeyboardShortcut = KeyboardShortcut::new(Modifiers::COMMAND, Key::T);
const PLAY: KeyboardShortcut = KeyboardShortcut::new(Modifiers::NONE, Key::Enter);

const ASEPRITE: &[&str] = &["aseprite", "ase"];
const UNTITLED: &str = "Untitled.aseprite";
const PNG: &[&str] = &["png"];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tool {
    Pencil,
    Eraser,
    Fill,
    Eyedropper,
    Slice,
}

impl Tool {
    const ALL: [(Self, &str, &str, Key); 5] = [
        (Self::Pencil, "Pencil", icon::PENCIL_SIMPLE, Key::B),
        (Self::Eraser, "Eraser", icon::ERASER, Key::E),
        (Self::Fill, "Fill", icon::PAINT_BUCKET, Key::G),
        (Self::Eyedropper, "Eyedropper", icon::EYEDROPPER, Key::I),
        (Self::Slice, "Slice", icon::BOUNDING_BOX, Key::S),
    ];
}

#[derive(Clone, Copy)]
enum Command {
    New,
    Open,
    Save,
    SaveAs,
    ExportFrame,
    ExportSheet,
    Quit,
    Undo,
    Redo,
    ZoomIn,
    ZoomOut,
    Fit,
    NewLayer,
    NewTilemap,
    Group,
    Ungroup,
    DeleteLayer,
    ConvertToIndexed,
    ConvertToRgb,
    NewFrame,
    NewEmptyFrame,
    DeleteFrame,
    NewTag,
    Play,
    ToggleTimeline,
}

/// Which list has a row being dragged to a new position.
#[derive(Clone, Copy, PartialEq)]
enum Reorder {
    /// Where the pointer was and how deep the layer was at the start. Moving
    /// sideways changes how deep it goes.
    Layer {
        start_x: f32,
        level: u16,
    },
    Frame,
}

/// What to do once unsaved changes have been dealt with.
#[derive(Clone, Copy)]
enum Pending {
    New,
    Open,
    Quit,
}

enum Dialog {
    New { width: u32, height: u32 },
    /// Settings for a tilemap layer. The size is for a new tileset.
    Tilemap {
        tileset: Option<usize>,
        width: u32,
        height: u32,
    },
    /// A tag and its position, or `None` for a new one.
    Tag {
        index: Option<usize>,
        tag: Tag,
    },
    Unsaved(Pending),
    Message(String),
}

/// What the held mouse button is doing on the canvas.
enum Drag {
    Pan,
    Draw { pixel: Pixel, last: (i32, i32) },
    Pick { secondary: bool },
    Slice(SliceDrag),
}

/// What a mouse button draws with.
#[derive(Clone, Copy)]
struct Ink {
    color: Color,
    /// The palette entry it was taken from, if any.
    index: Option<usize>,
}

impl Ink {
    fn from_palette(index: usize) -> Self {
        Self {
            color: sprite_core::palette::DEFAULT[index],
            index: Some(index),
        }
    }
}

pub struct App {
    doc: Document,
    path: Option<PathBuf>,
    /// Suggested file name while there is no path.
    name: String,
    canvas: Canvas,
    thumbnails: Thumbnails,
    canvas_rect: Rect,
    tool: Tool,
    brush_size: i32,
    primary: Ink,
    secondary: Ink,
    /// Whether the picker edits the right mouse button's colour.
    editing_secondary: bool,
    picker: ColorPicker,
    /// Whether the picker changes the selected palette entry too.
    editing_palette: bool,
    /// The tile that gets placed on tilemaps.
    tile: Tile,
    atlas: Atlas,
    /// The selected slice, and its name while that is being typed.
    slice: Option<usize>,
    slice_name: Option<(usize, String)>,
    /// The sprite pixel under the pointer, if any.
    hover: Option<(i32, i32)>,
    drag: Option<Drag>,
    reorder: Option<Reorder>,
    rename: Option<Rename>,
    playback: Option<Playback>,
    scroll_to_frame: bool,
    timeline_open: bool,
    dialog: Option<Dialog>,
    quitting: bool,
    title: String,
}

impl App {
    pub fn new(ctx: &egui::Context) -> Self {
        theme::install(ctx);
        // Cmd +/-/0 zoom the canvas, not the interface.
        ctx.options_mut(|options| options.zoom_with_keyboard = false);
        let doc = Document::new(32, 32);
        Self {
            canvas: Canvas::new(ctx, doc.sprite()),
            thumbnails: Thumbnails::default(),
            canvas_rect: Rect::ZERO,
            doc,
            path: None,
            name: UNTITLED.into(),
            tool: Tool::Pencil,
            brush_size: 1,
            primary: Ink::from_palette(10),
            secondary: Ink::from_palette(6),
            editing_secondary: false,
            picker: ColorPicker::default(),
            editing_palette: false,
            tile: Tile::EMPTY,
            atlas: Atlas::default(),
            slice: None,
            slice_name: None,
            hover: None,
            drag: None,
            reorder: None,
            rename: None,
            playback: None,
            scroll_to_frame: false,
            timeline_open: false,
            dialog: None,
            quitting: false,
            title: String::new(),
        }
    }

    pub fn document(&self) -> &Document {
        &self.doc
    }

    pub fn tool(&self) -> Tool {
        self.tool
    }

    pub fn is_playing(&self) -> bool {
        self.playback.is_some()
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
        if self.doc.places_tiles() {
            // There is only one tile, so the other button takes away.
            return if secondary {
                TRANSPARENT
            } else {
                self.current_tile().to_pixel()
            };
        }
        let ink = if secondary { self.secondary } else { self.primary };
        self.doc.sprite().pixel_for(ink.color, ink.index)
    }

    /// Where the sprite is on screen, in points.
    pub fn sprite_rect(&self) -> Rect {
        self.canvas.sprite_rect(self.canvas_rect)
    }

    pub fn show(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        // Sampled first: the click that closes a menu must not also paint.
        let popup_open = egui::Popup::is_any_open(&ctx);

        if ctx.input(|i| i.viewport().close_requested()) && !self.quitting {
            if self.doc.is_modified() {
                ctx.send_viewport_cmd(ViewportCommand::CancelClose);
                self.dialog = Some(Dialog::Unsaved(Pending::Quit));
            } else {
                self.quitting = true;
            }
        }

        let mut command = None;
        if self.dialog.is_none() {
            command = self.shortcuts(&ctx);
        }
        egui::Panel::top("bar")
            .exact_size(theme::BAR_HEIGHT)
            .frame(
                egui::Frame::new()
                    .fill(theme::PANEL)
                    .inner_margin(vec2(GAP, 0.0)),
            )
            .show_separator_line(false)
            .show(ui, |ui| self.top_bar(ui, &mut command));
        self.advance_playback(&ctx);
        egui::CentralPanel::no_frame().show(ui, |ui| self.canvas_area(ui, popup_open));
        self.redraw(&ctx);
        self.floating_panels(&ctx);

        if let Some(command) = command {
            self.run(command, &ctx);
        }
        self.show_dialog(&ctx);
        if !ctx.input(|i| i.pointer.any_down()) {
            self.reorder = None;
        }
        if self.redraw(&ctx) {
            // The panels were drawn before this change; draw them again.
            ctx.request_repaint();
        }
        self.update_title(&ctx);
    }

    /// Brings the textures up to date. Returns whether anything had changed.
    fn redraw(&mut self, ctx: &egui::Context) -> bool {
        let changes = self.doc.take_changes();
        let (sprite, frame) = (self.doc.sprite(), self.doc.active_frame());
        if let Some(region) = changes.region {
            self.canvas.upload(sprite, frame, region);
        }
        if changes.all_frames {
            self.thumbnails.update_all(ctx, sprite);
        } else if changes.region.is_some() {
            self.thumbnails.update(ctx, sprite, frame);
        }
        let tileset = self.doc.active_tileset();
        if changes.region.is_some() || tileset != self.atlas.tileset {
            self.atlas.update(ctx, sprite, tileset);
        }
        changes.region.is_some()
    }

    fn shortcuts(&mut self, ctx: &egui::Context) -> Option<Command> {
        // Shortcuts with Shift come first: egui matches Cmd+Shift+S as Cmd+S too.
        let table = [
            (SAVE_AS, Command::SaveAs),
            (SAVE, Command::Save),
            (REDO, Command::Redo),
            (REDO_ALT, Command::Redo),
            (UNDO, Command::Undo),
            (UNGROUP, Command::Ungroup),
            (GROUP, Command::Group),
            (NEW, Command::New),
            (OPEN, Command::Open),
            (QUIT, Command::Quit),
            (ZOOM_IN, Command::ZoomIn),
            (ZOOM_IN_PLUS, Command::ZoomIn),
            (ZOOM_OUT, Command::ZoomOut),
            (FIT, Command::Fit),
            (EXPORT_SHEET, Command::ExportSheet),
            (TIMELINE, Command::ToggleTimeline),
        ];
        // These would get in the way of typing.
        let bare_table = [
            (NEW_LAYER, Command::NewLayer),
            (NEW_FRAME, Command::NewFrame),
            (NEW_EMPTY_FRAME, Command::NewEmptyFrame),
            (DELETE_FRAME, Command::DeleteFrame),
        ];
        let typing = ctx.text_edit_focused();
        let focused = ctx.memory(|m| m.focused().is_some());
        ctx.input_mut(|input| {
            for (shortcut, command) in table {
                // Text fields have their own undo.
                let theirs = typing && matches!(command, Command::Undo | Command::Redo);
                if !theirs && input.consume_shortcut(&shortcut) {
                    return Some(command);
                }
            }
            for (shortcut, command) in bare_table {
                if !typing && input.consume_shortcut(&shortcut) {
                    return Some(command);
                }
            }
            if !focused && input.modifiers.is_none() {
                if input.key_pressed(Key::Enter) {
                    return Some(Command::Play);
                }
                if input.key_pressed(Key::ArrowLeft) {
                    self.step_frame(false);
                }
                if input.key_pressed(Key::ArrowRight) {
                    self.step_frame(true);
                }
                if input.key_pressed(Key::ArrowUp) {
                    self.step_layer(true);
                }
                if input.key_pressed(Key::ArrowDown) {
                    self.step_layer(false);
                }
            }
            if !typing && input.modifiers.is_none() {
                for (tool, _, _, key) in Tool::ALL {
                    if input.key_pressed(key) {
                        self.tool = tool;
                    }
                }
                if input.key_pressed(Key::X) {
                    std::mem::swap(&mut self.primary, &mut self.secondary);
                }
                if input.key_pressed(Key::OpenBracket) {
                    self.brush_size = (self.brush_size - 1).max(1);
                }
                if input.key_pressed(Key::CloseBracket) {
                    self.brush_size = (self.brush_size + 1).min(MAX_BRUSH);
                }
            }
            None
        })
    }

    fn top_bar(&self, ui: &mut egui::Ui, command: &mut Option<Command>) {
        let bar = ui.max_rect();
        self.window_drag(ui, bar);

        let fullscreen = ui.input(|i| i.viewport().fullscreen.unwrap_or(false));
        // The free space between the two groups of buttons.
        let (mut left, mut right) = (bar.left(), bar.right());
        // Inside a menu bar, hovering switches between open menus.
        let menu_bar = egui::MenuBar::new().style(egui::style::StyleModifier::default());
        ui.horizontal_centered(|ui| {
            menu_bar.ui(ui, |ui| {
                if !fullscreen {
                    ui.add_space(WINDOW_BUTTONS);
                }
                ui.spacing_mut().item_spacing.x = 4.0;
                self.menus(ui, command);
                ui.add_space(8.0);
                for (icon, label, shortcut, enabled, value) in [
                    (
                        icon::ARROW_U_UP_LEFT,
                        "Undo",
                        UNDO,
                        self.doc.can_undo(),
                        Command::Undo,
                    ),
                    (
                        icon::ARROW_U_UP_RIGHT,
                        "Redo",
                        REDO,
                        self.doc.can_redo(),
                        Command::Redo,
                    ),
                ] {
                    let hint = ui.ctx().format_shortcut(&shortcut);
                    if icon_button(ui, icon, label, &hint, enabled).clicked() {
                        *command = Some(value);
                    }
                }

                left = ui.cursor().left();
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    let hint = ui.ctx().format_shortcut(&SAVE);
                    if primary_button(ui, "Save").on_hover_text(hint).clicked() {
                        *command = Some(Command::Save);
                    }
                    self.zoom_menu(ui, command);
                    right = ui.cursor().right();
                });
            })
        });

        let name = self.file_name();
        let font = theme::semibold(13.0);
        let galley = ui.painter().layout_no_wrap(name, font, theme::TEXT);
        // Centred in the window if that fits, else in the space that is left.
        let room = Rect::from_x_y_ranges(left + GAP..=right - 2.0 * GAP, bar.y_range());
        let mut title = Align2::CENTER_CENTER.anchor_size(bar.center(), galley.size());
        if !room.x_range().contains(title.left()) || !room.x_range().contains(title.right()) {
            let x = (room.center().x - title.width() / 2.0).max(room.left());
            title = title.translate(vec2(x - title.left(), 0.0));
        }
        if self.doc.is_modified() {
            let x = title.right().min(room.right()) + 10.0;
            let dot = pos2(x, title.center().y);
            ui.painter().circle_filled(dot, 3.0, theme::ACCENT);
        }
        ui.painter()
            .with_clip_rect(room)
            .galley(title.min, galley, theme::TEXT);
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
            ui.menu_button("File", |ui| {
                menu_style(ui);
                item(ui, command, "New…", NEW, true, Command::New);
                item(ui, command, "Open…", OPEN, true, Command::Open);
                ui.separator();
                item(ui, command, "Save", SAVE, true, Command::Save);
                item(ui, command, "Save As…", SAVE_AS, true, Command::SaveAs);
                ui.separator();
                item(
                    ui,
                    command,
                    "Export Frame as PNG…",
                    None,
                    true,
                    Command::ExportFrame,
                );
                item(
                    ui,
                    command,
                    "Export Sprite Sheet…",
                    EXPORT_SHEET,
                    true,
                    Command::ExportSheet,
                );
                ui.separator();
                item(ui, command, "Quit", QUIT, true, Command::Quit);
            });
            ui.menu_button("Edit", |ui| {
                menu_style(ui);
                let (undo, redo) = (self.doc.can_undo(), self.doc.can_redo());
                item(ui, command, "Undo", UNDO, undo, Command::Undo);
                item(ui, command, "Redo", REDO, redo, Command::Redo);
            });
            ui.menu_button("Sprite", |ui| {
                menu_style(ui);
                let (label, value) = if self.doc.sprite().is_indexed() {
                    ("Convert to RGB Color", Command::ConvertToRgb)
                } else {
                    ("Convert to Indexed Color", Command::ConvertToIndexed)
                };
                item(ui, command, label, None, true, value);
            });
            ui.menu_button("Layer", |ui| {
                menu_style(ui);
                let ungroup = self.doc.can_ungroup();
                let delete = self.doc.can_remove_layer();
                for (label, shortcut, enabled, value) in [
                    ("New Layer", Some(NEW_LAYER), true, Command::NewLayer),
                    ("New Tilemap Layer…", None, true, Command::NewTilemap),
                    ("Group Layer", Some(GROUP), true, Command::Group),
                    ("Ungroup", Some(UNGROUP), ungroup, Command::Ungroup),
                    ("Delete Layer", None, delete, Command::DeleteLayer),
                ] {
                    item(ui, command, label, shortcut, enabled, value);
                }
            });
            ui.menu_button("Frame", |ui| {
                menu_style(ui);
                let several = self.doc.sprite().frames().len() > 1;
                for (label, shortcut, enabled, value) in [
                    ("New Frame", Some(NEW_FRAME), true, Command::NewFrame),
                    (
                        "New Empty Frame",
                        Some(NEW_EMPTY_FRAME),
                        true,
                        Command::NewEmptyFrame,
                    ),
                    (
                        "Delete Frame",
                        Some(DELETE_FRAME),
                        several,
                        Command::DeleteFrame,
                    ),
                    ("New Tag…", None, true, Command::NewTag),
                    ("Play / Pause", Some(PLAY), several, Command::Play),
                ] {
                    item(ui, command, label, shortcut, enabled, value);
                }
            });
            ui.menu_button("View", |ui| {
                menu_style(ui);
                zoom_items(ui, command);
                ui.separator();
                let label = if self.timeline_open {
                    "Hide Timeline"
                } else {
                    "Show Timeline"
                };
                item(ui, command, label, TIMELINE, true, Command::ToggleTimeline);
            });
        });
    }

    fn zoom_menu(&self, ui: &mut egui::Ui, command: &mut Option<Command>) {
        let zoom = (self.canvas.zoom() * 100.0).round();
        ui.scope(|ui| {
            ui.visuals_mut().widgets.inactive.weak_bg_fill = egui::Color32::TRANSPARENT;
            let caret = egui::RichText::new(icon::CARET_DOWN).font(theme::icons(12.0));
            ui.menu_button((format!("{zoom}%"), caret), |ui| {
                menu_style(ui);
                zoom_items(ui, command);
            });
        });
    }

    fn floating_panels(&mut self, ctx: &egui::Context) {
        let area = self.canvas_rect;
        let inner = theme::PANEL_WIDTH - 2.0 * f32::from(theme::PANEL_PADDING);
        let panel = |id: &str, x: f32| {
            Area::new(Id::unique(id.to_owned()))
                .fixed_pos(pos2(x, area.top() + GAP))
                .fade_in(false)
        };

        panel("sprite panel", area.left() + GAP).show(ctx, |ui| {
            theme::floating(14, theme::PANEL_PADDING).show(ui, |ui| {
                ui.set_width(inner);
                // Everything in this panel except the list itself.
                const OTHER_CONTENT: f32 = 466.0;
                let list = (area.height() - 2.0 * GAP - OTHER_CONTENT).max(66.0);
                self.layers_section(ui, list);
                self.sprite_sections(ui);
            });
        });
        let right = area.right() - GAP - theme::PANEL_WIDTH;
        panel("color panel", right).show(ctx, |ui| {
            theme::floating(14, theme::PANEL_PADDING).show(ui, |ui| {
                ui.set_width(inner);
                if self.tool == Tool::Slice {
                    self.slices_panel(ui);
                    return;
                }
                let tileset = self.doc.active_tileset();
                if tileset.is_some() {
                    self.tile_mode_switch(ui);
                }
                match tileset.filter(|_| self.doc.places_tiles()) {
                    Some(tileset) => self.tiles_panel(ui, tileset),
                    None => self.color_panel(ui),
                }
                self.brush_section(ui);
            });
        });

        if self.timeline_open {
            let side = 2.0 * GAP + theme::PANEL_WIDTH;
            let width = (area.width() - 2.0 * side).min(760.0);
            let height = theme::TIMELINE_HEIGHT + self.tags_height();
            Area::new(Id::unique("timeline"))
                .anchor(Align2::CENTER_BOTTOM, vec2(0.0, -GAP))
                .fade_in(false)
                .show(ctx, |ui| {
                    theme::floating(14, 10).show(ui, |ui| {
                        ui.set_width(width - 20.0);
                        ui.set_height(height - 20.0);
                        self.timeline(ui);
                    });
                });
        }

        Area::new(Id::unique("dock"))
            .anchor(
                Align2::CENTER_BOTTOM,
                vec2(0.0, -GAP - self.timeline_room()),
            )
            .fade_in(false)
            .show(ctx, |ui| {
                theme::floating(15, 5).show(ui, |ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;
                    ui.horizontal(|ui| {
                        for (tool, name, icon, key) in Tool::ALL {
                            let hint = key.symbol_or_name();
                            if tool_button(ui, icon, name, hint, self.tool == tool).clicked() {
                                self.tool = tool;
                            }
                        }
                        ui.add_space(4.0);
                        let (line, _) = ui.allocate_exact_size(vec2(1.0, 38.0), Sense::hover());
                        ui.painter()
                            .rect_filled(line.shrink2(vec2(0.0, 8.0)), 0.0, theme::HOVER);
                        ui.add_space(4.0);
                        let hint = ui.ctx().format_shortcut(&TIMELINE);
                        let open = self.timeline_open;
                        if panel_button(ui, icon::FILM_STRIP, "Timeline", &hint, open).clicked() {
                            self.show_timeline(!open);
                        }
                    });
                });
            });
    }

    /// Height the open timeline takes from the canvas.
    fn timeline_room(&self) -> f32 {
        if self.timeline_open {
            theme::TIMELINE_HEIGHT + self.tags_height() + GAP
        } else {
            0.0
        }
    }

    fn show_timeline(&mut self, open: bool) {
        if self.timeline_open != open {
            self.timeline_open = open;
            self.scroll_to_frame = open;
            self.canvas.space_changed();
        }
    }

    fn color_panel(&mut self, ui: &mut egui::Ui) {
        section(ui, "Color", true);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            let width = (ui.available_width() - 30.0 - 2.0 * 4.0) / 2.0;
            for (secondary, label, color) in [
                (false, "Left", self.primary.color),
                (true, "Right", self.secondary.color),
            ] {
                let selected = self.editing_secondary == secondary;
                let hint = format!("{label} mouse button");
                if color_chip(ui, label, color, width, selected)
                    .on_hover_text(hint)
                    .clicked()
                {
                    self.editing_secondary = secondary;
                }
            }
            if icon_button(ui, icon::ARROWS_LEFT_RIGHT, "Swap colors", "X", true).clicked() {
                std::mem::swap(&mut self.primary, &mut self.secondary);
            }
        });
        let mut ink = *self.edited_ink();
        let before = ink.color;
        self.picker.ui(ui, &mut ink.color);
        if ink.color != before {
            let fixed = |i: &usize| self.doc.sprite().is_transparent_index(*i);
            ink.index = ink
                .index
                .filter(|i| self.editing_palette && !fixed(i));
            if let Some(index) = ink.index {
                self.doc.set_palette_color(index, ink.color);
            }
            *self.edited_ink() = ink;
        }

        divider(ui);
        let indexed = self.doc.sprite().is_indexed();
        let title = if indexed { "Palette (indexed)" } else { "Palette" };
        heading_with_buttons(ui, title, |ui| self.palette_buttons(ui, ink));
        let palette = self.doc.sprite().palette().to_vec();
        ui.scope(|ui| {
            ui.spacing_mut().item_spacing = Vec2::splat(4.0);
            let size = (ui.available_width() - 7.0 * 4.0) / 8.0;
            // Rows are as tall as the swatches, not as a button.
            ui.spacing_mut().interact_size.y = size;
            egui::ScrollArea::vertical()
                .id_salt("palette")
                .max_height(4.0 * size + 3.0 * 4.0)
                .show(ui, |ui| self.palette_grid(ui, &palette, size));
        });
        if indexed && ink.color[3] != 0 && !palette.contains(&ink.color) {
            ui.colored_label(theme::MUTED, "Draws in the closest palette color.");
        }
    }

    fn palette_buttons(&mut self, ui: &mut egui::Ui, ink: Ink) {
        let removable = ink
            .index
            .filter(|i| self.doc.can_remove_palette_color(*i));
        let label = "Delete palette color";
        if icon_button(ui, icon::TRASH, label, "", removable.is_some()).clicked()
            && let Some(index) = removable
        {
            self.doc.remove_palette_color(index);
            // The entries after it have moved.
            self.primary.index = None;
            self.secondary.index = None;
        }
        let free = self.doc.can_add_palette_color();
        if icon_button(ui, icon::PLUS, "Add color to palette", "", free).clicked() {
            self.edited_ink().index = self.doc.add_palette_color(ink.color);
        }
        let label = "Edit palette colors: the picker changes the selected one";
        let on = self.editing_palette;
        if toggle_button(ui, icon::PENCIL_SIMPLE, label, on, true).clicked() {
            self.editing_palette = !on;
        }
    }

    fn palette_grid(&mut self, ui: &mut egui::Ui, palette: &[Color], size: f32) {
        let current = *self.edited_ink();
        // One of several equal colours can be meant, but does not have to be.
        let index = current.index.filter(|i| palette.get(*i) == Some(&current.color));
        for (row, colors) in palette.chunks(8).enumerate() {
            ui.horizontal(|ui| {
                for (column, color) in colors.iter().enumerate() {
                    let position = row * 8 + column;
                    let selected = index.map_or(*color == current.color, |i| i == position);
                    let transparent = self.doc.sprite().is_transparent_index(position);
                    let color = if transparent { TRANSPARENT } else { *color };
                    let response = swatch(ui, color, size, selected);
                    let ink = Ink {
                        color,
                        index: Some(position),
                    };
                    if response.clicked() {
                        self.primary = ink;
                        self.editing_secondary = false;
                    }
                    if response.secondary_clicked() {
                        self.secondary = ink;
                        self.editing_secondary = true;
                    }
                }
            });
        }
    }

    fn sprite_sections(&mut self, ui: &mut egui::Ui) {
        section(ui, "Preview", false);
        let size = vec2(ui.available_width(), 136.0);
        let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
        let painter = ui.painter().with_clip_rect(rect);
        checker(&painter, rect, 6.0);
        self.canvas.paint_preview(&painter, rect.shrink(4.0));
        let border = Stroke::new(3.0, theme::PANEL);
        ui.painter()
            .rect_stroke(rect, theme::RADIUS, border, StrokeKind::Outside);

        section(ui, "Sprite", false);
        let (width, height) = (self.doc.sprite().width(), self.doc.sprite().height());
        let position = |value: Option<i32>| value.map_or("–".to_owned(), |v| v.to_string());
        let column = (ui.available_width() - 8.0) / 2.0;
        ui.horizontal(|ui| {
            field(ui, "W", &width.to_string(), column);
            field(ui, "H", &height.to_string(), column);
        });
        ui.horizontal(|ui| {
            field(ui, "X", &position(self.hover.map(|p| p.0)), column);
            field(ui, "Y", &position(self.hover.map(|p| p.1)), column);
        });
    }

    fn brush_section(&mut self, ui: &mut egui::Ui) {
        section(ui, "Brush", false);
        ui.horizontal(|ui| {
            let value_width = 56.0;
            ui.spacing_mut().slider_width = ui.available_width() - value_width - 8.0;
            let range = 1..=MAX_BRUSH;
            ui.add(egui::Slider::new(&mut self.brush_size, range.clone()).show_value(false))
                .on_hover_text("Brush size  [  ]");
            let unit = match (self.doc.places_tiles(), self.brush_size) {
                (false, _) => " px",
                (true, 1) => " tile",
                (true, _) => " tiles",
            };
            let value = egui::DragValue::new(&mut self.brush_size)
                .range(range)
                .suffix(unit);
            ui.add_sized(vec2(value_width, 28.0), value);
        });
    }

    fn canvas_area(&mut self, ui: &mut egui::Ui, popup_open: bool) {
        let rect = ui.available_rect_before_wrap();
        self.canvas_rect = rect;
        let side = 2.0 * GAP + theme::PANEL_WIDTH;
        let clear = Rect::from_min_max(
            rect.min + vec2(side, GAP),
            rect.max - vec2(side, 2.0 * GAP + theme::DOCK_HEIGHT + self.timeline_room()),
        );
        self.canvas.apply_pending_fit(rect, clear);

        let response = ui.allocate_rect(rect, Sense::drag());
        let hovered = response.contains_pointer() && self.dialog.is_none();
        if hovered {
            self.navigate(ui);
        }
        self.drag_canvas(ui, hovered && !popup_open);

        let painter = ui.painter().with_clip_rect(rect);
        painter.rect_filled(rect, 0.0, theme::CANVAS);
        let tile = self.doc.active_tileset().map(|index| {
            let tileset = &self.doc.sprite().tilesets()[index];
            (tileset.tile_width(), tileset.tile_height())
        });
        self.canvas.paint(&painter, rect, tile);
        if self.tool == Tool::Slice {
            self.paint_slices(&painter);
        }

        self.hover = None;
        let pointer = ui.input(|i| i.pointer.hover_pos());
        if let Some(pos) = pointer.filter(|_| hovered) {
            if matches!(self.drag, Some(Drag::Pan)) {
                ui.set_cursor_icon(egui::CursorIcon::Grabbing);
            } else {
                let pixel = self.canvas.pixel_at(pos, rect);
                let picking = self.tool == Tool::Eyedropper || ui.input(|i| i.modifiers.alt);
                if self.tool == Tool::Slice && !picking {
                    let cursor = match &self.drag {
                        Some(_) => egui::CursorIcon::Crosshair,
                        None => self.slice_cursor(pos),
                    };
                    ui.set_cursor_icon(cursor);
                } else if picking || self.doc.can_draw() {
                    ui.set_cursor_icon(egui::CursorIcon::Crosshair);
                    let brush = !picking && self.tool != Tool::Fill;
                    let size = if brush { self.brush_size } else { 1 };
                    let unit = self.brush_unit();
                    let cell = (pixel.0.div_euclid(unit.0), pixel.1.div_euclid(unit.1));
                    self.canvas.paint_brush(&painter, rect, cell, size, unit);
                } else {
                    // The layer is hidden or locked.
                    ui.set_cursor_icon(egui::CursorIcon::NotAllowed);
                }
                let inside = self.doc.sprite().contains(pixel.0, pixel.1);
                self.hover = inside.then_some(pixel);
            }
        }
    }

    /// Mouse wheel and pinch zoom; trackpad scrolling pans.
    fn navigate(&mut self, ui: &egui::Ui) {
        let (events, pinch, pointer) =
            ui.input(|i| (i.events.clone(), i.zoom_delta(), i.pointer.hover_pos()));
        let anchor = pointer.unwrap_or(self.canvas_rect.center());
        if pinch != 1.0 {
            self.canvas.zoom_by(pinch, self.canvas_rect, anchor);
            return;
        }
        for event in events {
            if let egui::Event::MouseWheel { unit, delta, .. } = event {
                if unit == MouseWheelUnit::Point {
                    self.canvas.pan_by(delta);
                } else if delta.y != 0.0 {
                    self.canvas
                        .zoom_step(delta.y > 0.0, self.canvas_rect, anchor);
                }
            }
        }
    }

    fn drag_canvas(&mut self, ui: &egui::Ui, may_start: bool) {
        let (pressed, any_down, space, alt, pointer, delta) = ui.input(|i| {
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
                i.key_down(Key::Space),
                i.modifiers.alt,
                i.pointer.interact_pos(),
                i.pointer.delta(),
            )
        });
        let Some(pos) = pointer else {
            self.end_drag();
            return;
        };
        let position = self.canvas.pixel_at(pos, self.canvas_rect);
        let unit = self.brush_unit();
        let cell = (
            position.0.div_euclid(unit.0),
            position.1.div_euclid(unit.1),
        );

        let mut started = false;
        if let Some(button) = pressed.filter(|_| may_start && self.drag.is_none()) {
            started = true;
            let secondary = button == PointerButton::Secondary;
            let pixel = self.pixel(secondary);
            if button == PointerButton::Middle || space {
                self.drag = Some(Drag::Pan);
            } else if alt || self.tool == Tool::Eyedropper {
                self.drag = Some(Drag::Pick { secondary });
            } else if self.tool == Tool::Slice {
                self.playback = None;
                self.drag = Some(Drag::Slice(self.grab_slice(pos)));
            } else if self.tool == Tool::Fill {
                self.playback = None;
                self.doc.flood_fill(cell.0, cell.1, pixel);
                self.doc.commit();
            } else {
                self.playback = None;
                let pixel = if self.tool == Tool::Eraser {
                    TRANSPARENT
                } else {
                    pixel
                };
                self.drag = Some(Drag::Draw { pixel, last: cell });
            }
        }

        // Taken out so that the arms can use the rest of the app.
        let mut drag = self.drag.take();
        match &mut drag {
            Some(Drag::Pan) => {
                if !started {
                    self.canvas.pan_by(delta);
                }
            }
            Some(Drag::Pick { secondary }) => {
                self.pick(position, *secondary);
            }
            Some(Drag::Draw { pixel, last }) if started || *last != cell => {
                self.doc.line(*last, cell, self.brush_size, *pixel);
                *last = cell;
            }
            Some(Drag::Slice(slice)) => self.drag_slice(slice, position),
            None | Some(Drag::Draw { .. }) => {}
        }
        self.drag = drag;
        if !any_down {
            self.end_drag();
        }
    }

    /// Takes the colour, or tile, at a position.
    fn pick(&mut self, (x, y): (i32, i32), secondary: bool) {
        let (layer, frame) = (self.doc.active_layer(), self.doc.active_frame());
        let sprite = self.doc.sprite();
        if self.doc.places_tiles() {
            let tile = sprite.tile_at(layer, frame, x, y);
            if let Some(tile) = tile.filter(|tile| *tile != Tile::EMPTY) {
                self.tile = tile;
            }
            return;
        }
        // Picks what is visible, not just the active layer.
        if let Some(color) = sprite.color_at(frame, x, y) {
            let index = sprite.index_at(layer, frame, x, y);
            let index = index.filter(|i| sprite.palette().get(*i) == Some(&color));
            self.editing_secondary = secondary;
            *self.edited_ink() = Ink { color, index };
        }
    }

    fn end_drag(&mut self) {
        self.drag = None;
        self.doc.commit();
    }

    fn run(&mut self, command: Command, ctx: &egui::Context) {
        self.end_drag();
        self.rename = None;
        let center = self.canvas_rect.center();
        match command {
            Command::New => self.guard(Pending::New, ctx),
            Command::Open => self.guard(Pending::Open, ctx),
            Command::Quit => self.guard(Pending::Quit, ctx),
            Command::Save => {
                self.save(self.path.clone());
            }
            Command::SaveAs => {
                self.save(None);
            }
            Command::Undo => self.doc.undo(),
            Command::Redo => self.doc.redo(),
            Command::ZoomIn => self.canvas.zoom_step(true, self.canvas_rect, center),
            Command::ZoomOut => self.canvas.zoom_step(false, self.canvas_rect, center),
            Command::Fit => self.canvas.fit(),
            Command::ExportFrame => {
                let image = self.doc.sprite().flatten(self.doc.active_frame());
                self.export(&image, "");
            }
            Command::ExportSheet => match self.doc.sprite().sheet() {
                Some(image) => self.export(&image, "-sheet"),
                None => {
                    let message = "This animation is too large for a single sprite sheet.";
                    self.dialog = Some(Dialog::Message(message.into()));
                }
            },
            Command::NewLayer => self.doc.add_layer(),
            Command::NewTilemap => self.new_tilemap(),
            Command::Group => self.doc.group_layer(),
            Command::Ungroup => self.doc.ungroup(),
            Command::DeleteLayer => self.doc.remove_layer(),
            Command::ConvertToIndexed => self.doc.convert_to_indexed(),
            Command::ConvertToRgb => self.doc.convert_to_rgb(),
            Command::NewFrame => self.add_frame(true),
            Command::NewEmptyFrame => self.add_frame(false),
            Command::DeleteFrame => self.doc.remove_frame(),
            Command::NewTag => self.new_tag(),
            Command::Play => self.toggle_playback(ctx),
            Command::ToggleTimeline => self.show_timeline(!self.timeline_open),
        }
        ctx.request_repaint();
    }

    /// Runs `pending` now, or asks first if that would lose changes.
    fn guard(&mut self, pending: Pending, ctx: &egui::Context) {
        if self.doc.is_modified() {
            self.dialog = Some(Dialog::Unsaved(pending));
        } else {
            self.proceed(pending, ctx);
        }
    }

    fn proceed(&mut self, pending: Pending, ctx: &egui::Context) {
        match pending {
            Pending::New => {
                self.dialog = Some(Dialog::New {
                    width: self.doc.sprite().width(),
                    height: self.doc.sprite().height(),
                });
            }
            Pending::Open => {
                let picked = rfd::FileDialog::new()
                    .add_filter("Sprites and images", &["aseprite", "ase", "png"])
                    .pick_file();
                if let Some(path) = picked {
                    self.open(path);
                }
            }
            Pending::Quit => {
                self.quitting = true;
                ctx.send_viewport_cmd(ViewportCommand::Close);
            }
        }
    }

    pub fn open(&mut self, path: PathBuf) {
        let bytes = match std::fs::read(&path) {
            Ok(bytes) => bytes,
            Err(e) => return self.fail("open", &path, &e.to_string()),
        };
        if !is_aseprite(&bytes) {
            match decode_png(&bytes) {
                Ok(image) => self.set_sprite(Sprite::from_image(image), Some(path)),
                Err(e) => self.fail("open", &path, &e.to_string()),
            }
            return;
        }
        match decode_aseprite(&bytes) {
            Ok(loaded) if loaded.unsupported.is_empty() => {
                self.set_sprite(loaded.sprite, Some(path));
            }
            Ok(loaded) => {
                // Without a path, saving cannot overwrite the original.
                self.set_sprite(loaded.sprite, None);
                self.name = format!("{} copy.aseprite", stem(&path));
                self.dialog = Some(Dialog::Message(format!(
                    "Opened as a copy, so your original file stays safe.\n\n\
                     It uses features {APP_NAME} can't keep yet: {}.",
                    loaded.unsupported.join(", ")
                )));
            }
            Err(e) => self.fail("open", &path, &e.to_string()),
        }
    }

    /// Saves to `path`, or asks where if `None`. Returns whether it was saved.
    pub fn save(&mut self, path: Option<PathBuf>) -> bool {
        let flat = self.doc.sprite().is_flat();
        // A PNG that has gained layers or frames needs a new home.
        let path = path.filter(|path| flat || !has_extension(path, PNG));
        let path = path.or_else(|| {
            let name = match &self.path {
                Some(path) if !flat => format!("{}.aseprite", stem(path)),
                _ => self.file_name(),
            };
            let mut dialog = rfd::FileDialog::new()
                .set_title("Save sprite")
                .set_file_name(name)
                .add_filter("Aseprite file", ASEPRITE);
            if flat {
                dialog = dialog.add_filter("PNG image", PNG);
            }
            dialog.save_file()
        });
        let Some(path) = path else {
            return false;
        };

        let bytes = if !has_extension(&path, PNG) {
            Ok(encode_aseprite(self.doc.sprite()))
        } else if flat {
            encode_png(&self.doc.sprite().flatten(0)).map_err(|e| e.to_string())
        } else {
            Err("PNG can't hold everything in this sprite. Save as .aseprite, or use Export.".into())
        };
        match bytes.and_then(|bytes| std::fs::write(&path, bytes).map_err(|e| e.to_string())) {
            Ok(()) => {
                self.doc.mark_saved();
                self.path = Some(path);
                true
            }
            Err(e) => {
                self.fail("save", &path, &e);
                false
            }
        }
    }

    /// Writes a PNG next to the sprite's own file, which stays as it is.
    fn export(&mut self, image: &Image, suffix: &str) {
        let name = stem(Path::new(&self.file_name()));
        let picked = rfd::FileDialog::new()
            .set_title("Export PNG")
            .set_file_name(format!("{name}{suffix}.png"))
            .add_filter("PNG image", PNG)
            .save_file();
        let Some(path) = picked else {
            return;
        };
        let written = encode_png(image)
            .map_err(|e| e.to_string())
            .and_then(|bytes| std::fs::write(&path, bytes).map_err(|e| e.to_string()));
        if let Err(e) = written {
            self.fail("export", &path, &e);
        }
    }

    fn fail(&mut self, action: &str, path: &Path, error: &str) {
        let message = format!("Could not {action} {}\n\n{error}", path.display());
        self.dialog = Some(Dialog::Message(message));
    }

    fn set_sprite(&mut self, sprite: Sprite, path: Option<PathBuf>) {
        self.doc = Document::from_sprite(sprite);
        self.path = path;
        self.name = UNTITLED.into();
        self.drag = None;
        self.rename = None;
        self.playback = None;
        self.slice = None;
        self.slice_name = None;
        self.primary.index = None;
        self.secondary.index = None;
        if self.doc.sprite().frames().len() > 1 {
            self.timeline_open = true;
        }
        self.canvas.fit();
    }

    fn show_dialog(&mut self, ctx: &egui::Context) {
        let Some(mut dialog) = self.dialog.take() else {
            return;
        };
        let modal = egui::Modal::new(egui::Id::unique("dialog"))
            .frame(theme::floating(16, 20))
            .show(ctx, |ui| {
                ui.set_width(300.0);
                match &mut dialog {
                    Dialog::New { width, height } => self.new_dialog(ui, width, height),
                    Dialog::Tilemap {
                        tileset,
                        width,
                        height,
                    } => self.tilemap_dialog(ui, tileset, width, height),
                    Dialog::Tag { index, tag } => self.tag_dialog(ui, *index, tag),
                    Dialog::Unsaved(pending) => self.unsaved_dialog(ui, *pending),
                    Dialog::Message(message) => {
                        ui.label(message.as_str());
                        ui.add_space(12.0);
                        ui.button("OK").clicked()
                    }
                }
            });
        // A button may have opened a follow-up dialog; that one wins.
        if !modal.inner && !modal.should_close() && self.dialog.is_none() {
            self.dialog = Some(dialog);
        }
    }

    /// Dialog bodies return whether the dialog is finished.
    fn new_dialog(&mut self, ui: &mut egui::Ui, width: &mut u32, height: &mut u32) -> bool {
        let enter = enter_pressed(ui.ctx());
        ui.heading("New sprite");
        ui.add_space(4.0);
        size_preview(ui, *width, *height);
        ui.add_space(4.0);

        let labels = SIZE_PRESETS.map(|size| size.to_string());
        let labels = labels.each_ref().map(String::as_str);
        let selected = SIZE_PRESETS
            .iter()
            .position(|size| (*width, *height) == (*size, *size));
        if let Some(choice) = choices(ui, &labels, selected, 6.0) {
            (*width, *height) = (SIZE_PRESETS[choice], SIZE_PRESETS[choice]);
        }
        ui.add_space(4.0);
        let fields = [("Width", &mut *width), ("Height", &mut *height)];
        size_fields(ui, fields, MAX_SIZE);
        ui.add_space(12.0);

        let (create, cancel) = dialog_buttons(ui, "Create", enter);
        if create {
            self.set_sprite(Sprite::new(*width, *height), None);
        }
        create || cancel
    }

    fn unsaved_dialog(&mut self, ui: &mut egui::Ui, pending: Pending) -> bool {
        ui.heading("Save changes?");
        ui.add_space(8.0);
        ui.label(format!("{} has unsaved changes.", self.file_name()));
        ui.add_space(12.0);
        ui.horizontal(|ui| {
            if primary_button(ui, "Save changes").clicked() {
                if self.save(self.path.clone()) {
                    self.proceed(pending, ui.ctx());
                }
                return true;
            }
            if ui.button("Don't Save").clicked() {
                self.proceed(pending, ui.ctx());
                return true;
            }
            ui.button("Cancel").clicked()
        })
        .inner
    }

    fn file_name(&self) -> String {
        let name = self.path.as_deref().and_then(Path::file_name);
        name.map_or(self.name.clone(), |n| n.to_string_lossy().into_owned())
    }

    fn update_title(&mut self, ctx: &egui::Context) {
        let marker = if self.doc.is_modified() { "• " } else { "" };
        let title = format!("{marker}{} — {APP_NAME}", self.file_name());
        if title != self.title {
            ctx.send_viewport_cmd(ViewportCommand::Title(title.clone()));
            self.title = title;
        }
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        let bar = egui::Rangef::new(0.0, theme::BAR_HEIGHT);
        frame.set_traffic_lights_position(ui.ctx(), bar, 18.0);
        self.show(ui);
    }
}

fn has_extension(path: &Path, extensions: &[&str]) -> bool {
    path.extension()
        .is_some_and(|e| extensions.iter().any(|known| e.eq_ignore_ascii_case(known)))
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
    let column = (ui.available_width() - DIALOG_GAP) / 2.0;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = DIALOG_GAP;
        for (label, value) in fields {
            ui.vertical(|ui| {
                ui.set_width(column);
                ui.spacing_mut().item_spacing.y = 4.0;
                let label = ui.colored_label(theme::MUTED, label).id;
                let field = egui::DragValue::new(value).range(1..=max).suffix(" px");
                ui.add_sized(vec2(column, 32.0), field).labelled_by(label);
            });
        }
    });
}

/// Returns whether to go ahead, and whether to cancel.
fn dialog_buttons(ui: &mut egui::Ui, action: &str, enter: bool) -> (bool, bool) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = DIALOG_GAP;
        let size = vec2((ui.available_width() - DIALOG_GAP) / 2.0, 34.0);
        let cancel = ui.add_sized(size, egui::Button::new("Cancel")).clicked();
        let confirm = primary_button_sized(ui, action, size).clicked() || enter;
        (confirm && !cancel, cancel)
    })
    .inner
}

/// Menu entries stay flat until hovered.
fn menu_style(ui: &mut egui::Ui) {
    ui.visuals_mut().widgets.inactive.weak_bg_fill = egui::Color32::TRANSPARENT;
    ui.spacing_mut().item_spacing.y = 2.0;
}

fn item(
    ui: &mut egui::Ui,
    command: &mut Option<Command>,
    label: &str,
    shortcut: impl Into<Option<KeyboardShortcut>>,
    enabled: bool,
    value: Command,
) {
    let mut button = egui::Button::new(label);
    if let Some(shortcut) = shortcut.into() {
        button = button.shortcut_text(ui.ctx().format_shortcut(&shortcut));
    }
    if ui.add_enabled(enabled, button).clicked() {
        *command = Some(value);
    }
}

fn zoom_items(ui: &mut egui::Ui, command: &mut Option<Command>) {
    item(ui, command, "Zoom In", ZOOM_IN, true, Command::ZoomIn);
    item(ui, command, "Zoom Out", ZOOM_OUT, true, Command::ZoomOut);
    item(ui, command, "Fit to Window", FIT, true, Command::Fit);
}

/// The shape of a sprite that size, drawn as an empty canvas.
fn size_preview(ui: &mut egui::Ui, width: u32, height: u32) {
    let (rect, response) =
        ui.allocate_exact_size(vec2(ui.available_width(), 156.0), Sense::hover());
    let painter = ui.painter();
    painter.rect_filled(rect, 10.0, theme::CANVAS);

    let caption = 28.0;
    let mut room = rect.shrink(14.0);
    room.max.y = rect.bottom() - caption;
    let size = vec2(width as f32, height as f32);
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
    painter.text(pos, Align2::CENTER_CENTER, &label, font, theme::MUTED);
    response.widget_info(|| {
        let role = egui::accesskit::Role::Label;
        egui::WidgetInfo::labeled(role, true, format!("Preview, {label}"))
    });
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
        painter.rect_filled(rect, theme::RADIUS, theme::RAISED);
    }
    let square = Rect::from_center_size(rect.left_center() + vec2(16.0, 0.0), Vec2::splat(18.0));
    checker(painter, square.shrink(1.0), 4.0);
    painter.rect_filled(square, 4.0, color32(color));
    let text = if selected { theme::TEXT } else { theme::MUTED };
    let pos = rect.left_center() + vec2(32.0, 0.0);
    let font = egui::FontId::proportional(13.0);
    painter.text(pos, Align2::LEFT_CENTER, label, font, text);
    response.widget_info(|| {
        let role = egui::accesskit::Role::Button;
        egui::WidgetInfo::selected(role, true, selected, format!("{label} color"))
    });
    response
}
