use std::path::{Path, PathBuf};

use eframe::egui::{
    self, Align, Align2, Area, Id, Key, KeyboardShortcut, Layout, Modifiers, MouseWheelUnit,
    PointerButton, Rect, Sense, Stroke, StrokeKind, Vec2, ViewportCommand, pos2, vec2,
};
use egui_phosphor::regular as icon;
use sprite_core::{
    Color, Document, MAX_SIZE, TRANSPARENT, brand::APP_NAME, decode_png, encode_png,
};

use crate::{
    canvas::Canvas,
    color_picker::ColorPicker,
    palette, theme,
    widgets::{checker, color32, field, icon_button, primary_button, section, swatch, tool_button},
};

const MAX_BRUSH: i32 = 32;
const GAP: f32 = theme::GAP;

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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tool {
    Pencil,
    Eraser,
    Fill,
    Eyedropper,
}

impl Tool {
    const ALL: [(Self, &str, &str, Key); 4] = [
        (Self::Pencil, "Pencil", icon::PENCIL_SIMPLE, Key::B),
        (Self::Eraser, "Eraser", icon::ERASER, Key::E),
        (Self::Fill, "Fill", icon::PAINT_BUCKET, Key::G),
        (Self::Eyedropper, "Eyedropper", icon::EYEDROPPER, Key::I),
    ];
}

#[derive(Clone, Copy)]
enum Command {
    New,
    Open,
    Save,
    SaveAs,
    Quit,
    Undo,
    Redo,
    ZoomIn,
    ZoomOut,
    Fit,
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
    Unsaved(Pending),
    Error(String),
}

/// What the held mouse button is doing on the canvas.
enum Drag {
    Pan,
    Draw { color: Color, last: (i32, i32) },
    Pick { secondary: bool },
}

pub struct App {
    doc: Document,
    path: Option<PathBuf>,
    canvas: Canvas,
    canvas_rect: Rect,
    tool: Tool,
    brush_size: i32,
    primary: Color,
    secondary: Color,
    /// Whether the picker edits the right mouse button's colour.
    editing_secondary: bool,
    picker: ColorPicker,
    /// The sprite pixel under the pointer, if any.
    hover: Option<(i32, i32)>,
    drag: Option<Drag>,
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
            canvas: Canvas::new(ctx, doc.image()),
            canvas_rect: Rect::ZERO,
            doc,
            path: None,
            tool: Tool::Pencil,
            brush_size: 1,
            primary: palette::DEFAULT[10],
            secondary: palette::DEFAULT[6],
            editing_secondary: false,
            picker: ColorPicker::default(),
            hover: None,
            drag: None,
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

    pub fn primary(&self) -> Color {
        self.primary
    }

    /// Where the sprite is on screen, in points.
    pub fn sprite_rect(&self) -> Rect {
        self.canvas.sprite_rect(self.canvas_rect, self.doc.image())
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
        egui::CentralPanel::no_frame().show(ui, |ui| self.canvas_area(ui, popup_open));
        self.floating_panels(&ctx);

        if let Some(command) = command {
            self.run(command, &ctx);
        }
        self.show_dialog(&ctx);
        self.update_title(&ctx);
    }

    fn shortcuts(&mut self, ctx: &egui::Context) -> Option<Command> {
        // Shortcuts with Shift come first: egui matches Cmd+Shift+S as Cmd+S too.
        let table = [
            (SAVE_AS, Command::SaveAs),
            (SAVE, Command::Save),
            (REDO, Command::Redo),
            (REDO_ALT, Command::Redo),
            (UNDO, Command::Undo),
            (NEW, Command::New),
            (OPEN, Command::Open),
            (QUIT, Command::Quit),
            (ZOOM_IN, Command::ZoomIn),
            (ZOOM_IN_PLUS, Command::ZoomIn),
            (ZOOM_OUT, Command::ZoomOut),
            (FIT, Command::Fit),
        ];
        let typing = ctx.text_edit_focused();
        ctx.input_mut(|input| {
            for (shortcut, command) in table {
                if input.consume_shortcut(&shortcut) {
                    return Some(command);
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
        ui.horizontal_centered(|ui| {
            if !fullscreen {
                ui.add_space(WINDOW_BUTTONS);
            }
            ui.spacing_mut().item_spacing.x = 4.0;
            self.main_menu(ui, command);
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

            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                let hint = ui.ctx().format_shortcut(&SAVE);
                if primary_button(ui, "Save").on_hover_text(hint).clicked() {
                    *command = Some(Command::Save);
                }
                self.zoom_menu(ui, command);
            });
        });

        let name = self.file_name();
        let font = theme::semibold(13.0);
        let galley = ui.painter().layout_no_wrap(name, font, theme::TEXT);
        let title = Align2::CENTER_CENTER.anchor_size(bar.center(), galley.size());
        // Long names are cut off before they run under the buttons.
        let room = Rect::from_center_size(bar.center(), vec2(bar.width() - 500.0, bar.height()));
        if self.doc.is_modified() {
            let dot = title.right_center() + vec2(10.0, 0.0);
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

    fn main_menu(&self, ui: &mut egui::Ui, command: &mut Option<Command>) {
        let button = icon_button(ui, icon::LIST, "Menu", "", true);
        egui::Popup::menu(&button).show(|ui| {
            ui.set_min_width(140.0);
            menu_style(ui);
            ui.menu_button("File", |ui| {
                menu_style(ui);
                item(ui, command, "New…", NEW, true, Command::New);
                item(ui, command, "Open…", OPEN, true, Command::Open);
                ui.separator();
                item(ui, command, "Save", SAVE, true, Command::Save);
                item(ui, command, "Save As…", SAVE_AS, true, Command::SaveAs);
            });
            ui.menu_button("Edit", |ui| {
                menu_style(ui);
                let (undo, redo) = (self.doc.can_undo(), self.doc.can_redo());
                item(ui, command, "Undo", UNDO, undo, Command::Undo);
                item(ui, command, "Redo", REDO, redo, Command::Redo);
            });
            ui.menu_button("View", |ui| {
                menu_style(ui);
                zoom_items(ui, command);
            });
            ui.separator();
            item(ui, command, "Quit", QUIT, true, Command::Quit);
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

        panel("color panel", area.left() + GAP).show(ctx, |ui| {
            theme::floating(14, theme::PANEL_PADDING).show(ui, |ui| {
                ui.set_width(inner);
                self.color_panel(ui);
            });
        });
        let right = area.right() - GAP - theme::PANEL_WIDTH;
        panel("sprite panel", right).show(ctx, |ui| {
            theme::floating(14, theme::PANEL_PADDING).show(ui, |ui| {
                ui.set_width(inner);
                self.sprite_panel(ui);
            });
        });

        Area::new(Id::unique("dock"))
            .anchor(Align2::CENTER_BOTTOM, vec2(0.0, -GAP))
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
                    });
                });
            });
    }

    fn color_panel(&mut self, ui: &mut egui::Ui) {
        section(ui, "Color", true);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            let width = (ui.available_width() - 30.0 - 2.0 * 4.0) / 2.0;
            for (secondary, label, color) in [
                (false, "Left", self.primary),
                (true, "Right", self.secondary),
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
        let color = if self.editing_secondary {
            &mut self.secondary
        } else {
            &mut self.primary
        };
        self.picker.ui(ui, color);

        section(ui, "Palette", false);
        ui.spacing_mut().item_spacing = Vec2::splat(4.0);
        let size = (ui.available_width() - 7.0 * 4.0) / 8.0;
        for row in palette::DEFAULT.chunks(8) {
            ui.horizontal(|ui| {
                for color in row {
                    let current = if self.editing_secondary {
                        self.secondary
                    } else {
                        self.primary
                    };
                    let response = swatch(ui, *color, size, *color == current);
                    if response.clicked() {
                        self.primary = *color;
                        self.editing_secondary = false;
                    }
                    if response.secondary_clicked() {
                        self.secondary = *color;
                        self.editing_secondary = true;
                    }
                }
            });
        }
    }

    fn sprite_panel(&mut self, ui: &mut egui::Ui) {
        section(ui, "Preview", true);
        let size = vec2(ui.available_width(), 136.0);
        let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
        let painter = ui.painter().with_clip_rect(rect);
        checker(&painter, rect, 6.0);
        self.canvas
            .paint_preview(&painter, rect.shrink(4.0), self.doc.image());
        let border = Stroke::new(3.0, theme::PANEL);
        ui.painter()
            .rect_stroke(rect, theme::RADIUS, border, StrokeKind::Outside);

        section(ui, "Brush", false);
        ui.horizontal(|ui| {
            let value_width = 56.0;
            ui.spacing_mut().slider_width = ui.available_width() - value_width - 8.0;
            let range = 1..=MAX_BRUSH;
            ui.add(egui::Slider::new(&mut self.brush_size, range.clone()).show_value(false))
                .on_hover_text("Brush size  [  ]");
            let value = egui::DragValue::new(&mut self.brush_size)
                .range(range)
                .suffix(" px");
            ui.add_sized(vec2(value_width, 28.0), value);
        });

        section(ui, "Sprite", false);
        let (width, height) = (self.doc.image().width(), self.doc.image().height());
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

    fn canvas_area(&mut self, ui: &mut egui::Ui, popup_open: bool) {
        let rect = ui.available_rect_before_wrap();
        self.canvas_rect = rect;
        let side = 2.0 * GAP + theme::PANEL_WIDTH;
        let clear = Rect::from_min_max(
            rect.min + vec2(side, GAP),
            rect.max - vec2(side, 2.0 * GAP + theme::DOCK_HEIGHT),
        );
        self.canvas.apply_pending_fit(rect, clear, self.doc.image());

        let response = ui.allocate_rect(rect, Sense::drag());
        let hovered = response.contains_pointer() && self.dialog.is_none();
        if hovered {
            self.navigate(ui);
        }
        self.drag_canvas(ui, hovered && !popup_open);

        let painter = ui.painter().with_clip_rect(rect);
        painter.rect_filled(rect, 0.0, theme::CANVAS);
        self.canvas.paint(&painter, rect, self.doc.image());

        self.hover = None;
        let pointer = ui.input(|i| i.pointer.hover_pos());
        if let Some(pos) = pointer.filter(|_| hovered) {
            if matches!(self.drag, Some(Drag::Pan)) {
                ui.set_cursor_icon(egui::CursorIcon::Grabbing);
            } else {
                ui.set_cursor_icon(egui::CursorIcon::Crosshair);
                let size = match self.tool {
                    Tool::Pencil | Tool::Eraser => self.brush_size,
                    Tool::Fill | Tool::Eyedropper => 1,
                };
                let image = self.doc.image();
                let pixel = self.canvas.pixel_at(pos, rect, image);
                self.canvas.paint_brush(&painter, rect, image, pixel, size);
                self.hover = image.get(pixel.0, pixel.1).map(|_| pixel);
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
        let pixel = self
            .canvas
            .pixel_at(pos, self.canvas_rect, self.doc.image());

        let mut started = false;
        if let Some(button) = pressed.filter(|_| may_start && self.drag.is_none()) {
            started = true;
            let secondary = button == PointerButton::Secondary;
            let color = if secondary {
                self.secondary
            } else {
                self.primary
            };
            if button == PointerButton::Middle || space {
                self.drag = Some(Drag::Pan);
            } else if alt || self.tool == Tool::Eyedropper {
                self.drag = Some(Drag::Pick { secondary });
            } else if self.tool == Tool::Fill {
                self.doc.flood_fill(pixel.0, pixel.1, color);
                self.doc.commit();
                self.canvas.upload(self.doc.image());
            } else {
                let color = if self.tool == Tool::Eraser {
                    TRANSPARENT
                } else {
                    color
                };
                self.drag = Some(Drag::Draw { color, last: pixel });
            }
        }

        match &mut self.drag {
            Some(Drag::Pan) => {
                if !started {
                    self.canvas.pan_by(delta);
                }
            }
            Some(Drag::Pick { secondary }) => {
                if let Some(color) = self.doc.image().get(pixel.0, pixel.1) {
                    self.editing_secondary = *secondary;
                    if *secondary {
                        self.secondary = color;
                    } else {
                        self.primary = color;
                    }
                }
            }
            Some(Drag::Draw { color, last }) if started || *last != pixel => {
                self.doc.line(*last, pixel, self.brush_size, *color);
                *last = pixel;
                self.canvas.upload(self.doc.image());
            }
            None | Some(Drag::Draw { .. }) => {}
        }
        if !any_down {
            self.end_drag();
        }
    }

    fn end_drag(&mut self) {
        self.drag = None;
        self.doc.commit();
    }

    fn run(&mut self, command: Command, ctx: &egui::Context) {
        self.end_drag();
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
            Command::Undo => {
                self.doc.undo();
                self.canvas.upload(self.doc.image());
            }
            Command::Redo => {
                self.doc.redo();
                self.canvas.upload(self.doc.image());
            }
            Command::ZoomIn => self.canvas.zoom_step(true, self.canvas_rect, center),
            Command::ZoomOut => self.canvas.zoom_step(false, self.canvas_rect, center),
            Command::Fit => self.canvas.fit(),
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
                    width: self.doc.image().width(),
                    height: self.doc.image().height(),
                });
            }
            Pending::Open => {
                let picked = rfd::FileDialog::new()
                    .add_filter("PNG image", &["png"])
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

    fn open(&mut self, path: PathBuf) {
        let image = std::fs::read(&path)
            .map_err(|e| e.to_string())
            .and_then(|bytes| decode_png(&bytes).map_err(|e| e.to_string()));
        match image {
            Ok(image) => self.set_document(Document::from_image(image), Some(path)),
            Err(e) => self.fail("open", &path, &e),
        }
    }

    /// Saves to `path`, or asks where if `None`. Returns whether it was saved.
    fn save(&mut self, path: Option<PathBuf>) -> bool {
        let path = path.or_else(|| {
            rfd::FileDialog::new()
                .add_filter("PNG image", &["png"])
                .set_file_name(self.file_name())
                .save_file()
        });
        let Some(path) = path else {
            return false;
        };
        let written = encode_png(self.doc.image())
            .map_err(|e| e.to_string())
            .and_then(|bytes| std::fs::write(&path, bytes).map_err(|e| e.to_string()));
        match written {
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

    fn fail(&mut self, action: &str, path: &Path, error: &str) {
        let message = format!("Could not {action} {}\n\n{error}", path.display());
        self.dialog = Some(Dialog::Error(message));
    }

    fn set_document(&mut self, doc: Document, path: Option<PathBuf>) {
        self.doc = doc;
        self.path = path;
        self.drag = None;
        self.canvas.upload(self.doc.image());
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
                    Dialog::Unsaved(pending) => self.unsaved_dialog(ui, *pending),
                    Dialog::Error(message) => {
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
        ui.heading("New sprite");
        ui.add_space(8.0);
        egui::Grid::new("size").show(ui, |ui| {
            for (label, value) in [("Width", &mut *width), ("Height", &mut *height)] {
                ui.label(label);
                ui.add(
                    egui::DragValue::new(value)
                        .range(1..=MAX_SIZE)
                        .suffix(" px"),
                );
                ui.end_row();
            }
        });
        ui.horizontal(|ui| {
            for size in [16, 32, 64, 128, 256] {
                if ui.small_button(size.to_string()).clicked() {
                    (*width, *height) = (size, size);
                }
            }
        });
        ui.add_space(12.0);
        ui.horizontal(|ui| {
            let create = primary_button(ui, "Create").clicked();
            if create {
                self.set_document(Document::new(*width, *height), None);
            }
            ui.button("Cancel").clicked() || create
        })
        .inner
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
        name.map_or("Untitled.png".into(), |n| n.to_string_lossy().into_owned())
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

/// Menu entries stay flat until hovered.
fn menu_style(ui: &mut egui::Ui) {
    ui.visuals_mut().widgets.inactive.weak_bg_fill = egui::Color32::TRANSPARENT;
    ui.spacing_mut().item_spacing.y = 2.0;
}

fn item(
    ui: &mut egui::Ui,
    command: &mut Option<Command>,
    label: &str,
    shortcut: KeyboardShortcut,
    enabled: bool,
    value: Command,
) {
    let hint = ui.ctx().format_shortcut(&shortcut);
    let button = egui::Button::new(label).shortcut_text(hint);
    if ui.add_enabled(enabled, button).clicked() {
        *command = Some(value);
    }
}

fn zoom_items(ui: &mut egui::Ui, command: &mut Option<Command>) {
    item(ui, command, "Zoom In", ZOOM_IN, true, Command::ZoomIn);
    item(ui, command, "Zoom Out", ZOOM_OUT, true, Command::ZoomOut);
    item(ui, command, "Fit to Window", FIT, true, Command::Fit);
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
