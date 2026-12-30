//! The text tool: typing on the canvas. The letters are on the layer already
//! while they are typed, so that they look like they will in the end.

mod fonts;
mod insert;
mod options;
mod typeset;

use eframe::egui::{
    self, Color32, CursorIcon, Id, Key, Modifiers, Painter, PointerButton, Pos2, Rect, Stroke, Ui, UiBuilder, Vec2,
    pos2, text::CCursor, text::CCursorRange, text_edit::TextEditState, vec2,
};
use serde::{Deserialize, Serialize};
use sprite_core::Color;

use super::{App, Command, Tool, theme};
use fonts::Fonts;
pub(super) use fonts::BUILT_IN;
pub(super) use insert::TextDialog;
use options::Names;
use typeset::{Cover, Look, Typeset};

/// How far around the text it can be grabbed to move it, in points.
const EDGE: f32 = 14.0;
/// How often the caret goes on or off, in seconds.
const BLINK: f64 = 0.5;

/// Which parts of the letters are drawn.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
enum Parts {
    #[default]
    Fill,
    Outline,
    Both,
}

/// How letters look, in a form that is kept between runs.
#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(super) struct TextSettings {
    family: String,
    size: i32,
    bold: bool,
    italic: bool,
    smooth: bool,
    parts: Parts,
    /// How wide the outline is, in pixels.
    outline: i32,
}

impl Default for TextSettings {
    fn default() -> Self {
        Self {
            family: BUILT_IN.into(),
            size: 12,
            bold: false,
            italic: false,
            smooth: false,
            parts: Parts::Fill,
            outline: 1,
        }
    }
}

impl TextSettings {
    fn look(&self) -> Look {
        Look {
            family: self.family.clone(),
            size: self.size,
            bold: self.bold,
            italic: self.italic,
            smooth: self.smooth,
        }
    }

    /// The pixels of letters that cover something, with the colors for the left
    /// and the right button.
    fn pixels(&self, cover: &Cover, [first, second]: [Color; 2]) -> Vec<((i32, i32), Color)> {
        let around = match self.parts {
            Parts::Fill => Cover::default(),
            _ => cover.around(self.outline, self.smooth),
        };
        let outline = if self.parts == Parts::Both { second } else { first };
        let whole = if self.parts == Parts::Fill { cover } else { &around };
        let places = (0..whole.height).flat_map(|y| (0..whole.width).map(move |x| (whole.x + x, whole.y + y)));
        let pixels = places.filter_map(|(x, y)| {
            let inside = if self.parts == Parts::Outline { 0 } else { cover.at(x, y) };
            let color = join((first, inside), (outline, around.at(x, y)));
            (color[3] > 0).then_some(((x, y), color))
        });
        pixels.collect()
    }
}

/// Two colors that each cover another part of a pixel.
fn join((a, part_a): (Color, u8), (b, part_b): (Color, u8)) -> Color {
    let [solid_a, solid_b] = [(a, part_a), (b, part_b)].map(|(color, part)| u32::from(color[3]) * u32::from(part));
    let all = solid_a + solid_b;
    if all == 0 {
        return [0; 4];
    }
    let mix = |i: usize| ((u32::from(a[i]) * solid_a + u32::from(b[i]) * solid_b + all / 2) / all) as u8;
    [mix(0), mix(1), mix(2), ((all + 127) / 255).min(255) as u8]
}

/// Everything that the text tool keeps.
#[derive(Default)]
pub(super) struct TextTool {
    pub(super) settings: TextSettings,
    fonts: Fonts,
    names: Names,
    /// What the dialog has put on a layer last.
    inserted: String,
    /// How many texts there have been, to tell them apart.
    count: u64,
}

impl TextTool {
    /// See [`Fonts::for_interface`].
    pub(super) fn for_interface(&mut self, family: &str) -> Result<[eframe::egui::FontData; 2], &'static str> {
        self.fonts.for_interface(family)
    }

    /// Letters of the built-in font in one line, with smooth edges, as others than
    /// this tool draw them. The size is in pixels.
    pub(super) fn line(&mut self, text: &str, size: i32) -> Option<Line> {
        let look = Look { family: BUILT_IN.into(), size: size.clamp(1, 512), bold: false, italic: false, smooth: true };
        let set = Typeset::new(&mut self.fonts, &look, text)?;
        Some(Line { size: set.size(), cover: set.cover(&look) })
    }

    #[cfg(test)]
    pub(super) fn add_font(&mut self, family: &str, bytes: Vec<u8>) {
        self.fonts.add(family, bytes);
    }
}

/// See [`TextTool::line`].
pub(super) struct Line {
    /// Width and height, with what belongs to letters around them.
    pub(super) size: (f32, f32),
    cover: Cover,
}

impl Line {
    /// Where the pixels start that are covered, how many there are in a row, and how
    /// much each of them is.
    pub(super) fn covered(&self) -> ((i32, i32), i32, &[u8]) {
        ((self.cover.x, self.cover.y), self.cover.width, &self.cover.values)
    }
}

/// What the held mouse button does.
#[derive(Clone, Copy)]
enum Hold {
    Pan,
    /// The distance from the corner of the text to where it was grabbed.
    Move(f64, f64),
    /// Selects from this character on.
    Select(usize),
}

/// Text that is being typed.
pub(super) struct Typing {
    /// Of the field that receives the keys, which cannot be seen.
    id: Id,
    /// The top left corner, on the sprite.
    at: (i32, i32),
    text: String,
    hold: Option<Hold>,
    set: Option<Typeset>,
    /// What the pixels on the layer were made for.
    shown: Option<Shown>,
    /// The caret, the other end of what is selected, and since when.
    caret: (usize, usize),
    moved: f64,
}

#[derive(PartialEq)]
struct Shown {
    at: (i32, i32),
    text: String,
    settings: TextSettings,
    colors: [Color; 2],
}

impl App {
    /// Begins a text with its corner at a position.
    pub(super) fn start_typing(&mut self, ui: &Ui, at: (i32, i32)) {
        if !self.project.doc.can_draw() || self.project.doc.places_tiles() {
            return;
        }
        self.project.playback = None;
        self.project.doc.commit();
        self.text.count += 1;
        let id = Id::unique("text on the canvas").with(self.text.count);
        // It counts as a text field right away, before it is there.
        TextEditState::default().store(ui.ctx(), id);
        ui.memory_mut(|memory| memory.request_focus(id));
        self.project.typing = Some(Typing {
            id,
            at,
            text: String::new(),
            hold: Some(Hold::Move(0.5, 0.5)),
            set: None,
            shown: None,
            caret: (0, 0),
            moved: 0.0,
        });
    }

    /// Leaves the text on the layer.
    pub(super) fn finish_typing(&mut self) {
        if let Some(typing) = self.project.typing.take() {
            self.ctx.memory_mut(|memory| memory.surrender_focus(typing.id));
            // Something else may have done so already.
            if self.project.doc.is_sketching() {
                self.project.doc.commit();
            }
        }
    }

    pub(super) fn cancel_typing(&mut self) {
        self.project.doc.cancel_sketch();
        self.finish_typing();
    }

    /// What a command means for text that is being typed. Returns whether that
    /// is all it does.
    pub(super) fn type_before(&mut self, command: Command) -> bool {
        if self.project.typing.is_none() {
            return false;
        }
        match command {
            Command::Undo | Command::Redo => {
                self.cancel_typing();
                return true;
            }
            // These only change what it looks like, or what is seen of it.
            Command::SwapColors | Command::ZoomIn | Command::ZoomOut | Command::Fit => {}
            Command::PlayPreview | Command::SetUpPreview(_) | Command::ZoomPreview { .. } | Command::FitPreview => {}
            Command::ToggleFullScreen | Command::ToggleOnlyCanvas => {}
            _ => self.finish_typing(),
        }
        false
    }

    /// Keys that are for the text as a whole.
    pub(super) fn text_keys(&mut self, ctx: &egui::Context) {
        let Some(id) = self.project.typing.as_ref().map(|typing| typing.id) else {
            return;
        };
        if self.tool != Tool::Text {
            return self.finish_typing();
        }
        let focused = ctx.memory(|memory| memory.focused());
        if egui::Popup::is_any_open(ctx) || focused.is_some_and(|other| other != id) {
            return;
        }
        let pressed = |modifiers, key| ctx.input_mut(|i| i.consume_key(modifiers, key));
        if pressed(Modifiers::NONE, Key::Escape) {
            return self.cancel_typing();
        }
        // The other one is for a new line.
        if !ctx.input(|i| i.modifiers.shift) && pressed(Modifiers::NONE, Key::Enter) {
            return self.finish_typing();
        }
        pressed(Modifiers::NONE, Key::Tab);
        for (key, on) in [
            (Key::B, &mut self.text.settings.bold),
            (Key::I, &mut self.text.settings.italic),
        ] {
            *on ^= pressed(Modifiers::COMMAND, key);
        }
    }

    /// Where the text is on screen.
    fn text_rect(&self) -> Option<Rect> {
        let typing = self.project.typing.as_ref()?;
        let size = typing.set.as_ref()?.size();
        let corner = self.project.canvas.screen_position((typing.at.0.into(), typing.at.1.into()), self.canvas_rect);
        Some(Rect::from_min_size(corner, Vec2::from(size) * self.project.canvas.scale()))
    }

    /// The character at a screen position.
    fn letter_at(&self, pos: Pos2) -> usize {
        let Some(typing) = &self.project.typing else {
            return 0;
        };
        let (x, y) = self.project.canvas.position_at(pos, self.canvas_rect);
        let at = (x as f32 - typing.at.0 as f32, y as f32 - typing.at.1 as f32);
        typing.set.as_ref().map_or(0, |set| set.index_at(at))
    }

    /// Moves the text or its caret, or finishes it with a click next to it.
    pub(super) fn drag_text(&mut self, ui: &Ui, may_start: bool) {
        let (pointer, delta, down) =
            ui.input(|i| (i.pointer.interact_pos(), i.pointer.delta(), i.pointer.any_down()));
        let Some(pos) = pointer else {
            return;
        };
        let pressed = |button| ui.input(|i| i.pointer.button_pressed(button));
        let exact = self.project.canvas.position_at(pos, self.canvas_rect);
        if may_start && ui.input(|i| i.pointer.any_pressed()) {
            let rect = self.text_rect().unwrap_or(Rect::NOTHING);
            let hold = if pressed(PointerButton::Middle) {
                Hold::Pan
            } else if !pressed(PointerButton::Primary) || !rect.expand(EDGE).contains(pos) {
                return self.finish_typing();
            } else if rect.contains(pos) {
                Hold::Select(self.letter_at(pos))
            } else {
                let at = self.project.typing.as_ref().map_or((0, 0), |typing| typing.at);
                Hold::Move(exact.0 - f64::from(at.0), exact.1 - f64::from(at.1))
            };
            if let Some(typing) = &mut self.project.typing {
                typing.hold = Some(hold);
            }
        }
        let to = self.letter_at(pos);
        let Some(typing) = &mut self.project.typing else {
            return;
        };
        match typing.hold {
            Some(Hold::Pan) => self.project.canvas.pan_by(delta),
            Some(Hold::Move(x, y)) => typing.at = ((exact.0 - x).round() as i32, (exact.1 - y).round() as i32),
            Some(Hold::Select(from)) => {
                let mut state = TextEditState::load(ui.ctx(), typing.id).unwrap_or_default();
                let [from, to] = [from, to].map(CCursor::new);
                state.cursor.set_char_range(Some(CCursorRange::two(from, to)));
                state.store(ui.ctx(), typing.id);
            }
            None => {}
        }
        if !down {
            typing.hold = None;
        }
    }

    pub(super) fn text_cursor(&self, pos: Pos2) -> CursorIcon {
        let hold = self.project.typing.as_ref().map(|typing| typing.hold);
        match (hold, self.text_rect()) {
            (Some(Some(Hold::Pan)), _) => CursorIcon::Grabbing,
            (Some(Some(Hold::Move(..))), _) => CursorIcon::Move,
            (Some(None), Some(rect)) if !rect.expand(EDGE).contains(pos) => CursorIcon::Default,
            (Some(None), Some(rect)) if !rect.contains(pos) => CursorIcon::Move,
            _ => CursorIcon::Text,
        }
    }

    /// Takes over what has been typed since the last frame, and shows it.
    pub(super) fn type_text(&mut self, ui: &mut Ui) {
        let Some(typing) = &self.project.typing else {
            return;
        };
        // Something has finished it, such as choosing another layer.
        if typing.shown.is_some() && !self.project.doc.is_sketching() {
            return self.finish_typing();
        }
        let idle = self.dialog.is_none() && !egui::Popup::is_any_open(ui.ctx());
        let colors = [false, true].map(|secondary| self.project.doc.sprite().resolve(self.pixel(secondary)));
        let Some(typing) = &mut self.project.typing else {
            return;
        };
        let id = typing.id;
        if idle && ui.memory(|memory| memory.focused().is_none()) {
            ui.memory_mut(|memory| memory.request_focus(id));
        }
        let caret = keys_field(ui, self.canvas_rect, id, &mut typing.text);
        if std::mem::replace(&mut typing.caret, caret) != caret {
            typing.moved = ui.input(|i| i.time);
        }

        let settings = self.text.settings.clone();
        let shown = Shown { at: typing.at, text: typing.text.clone(), settings, colors };
        if typing.shown.as_ref() == Some(&shown) {
            return;
        }
        let look = shown.settings.look();
        let (x, y) = shown.at;
        let set = Typeset::new(&mut self.text.fonts, &look, &shown.text);
        let pixels = set.as_ref().map_or_else(Vec::new, |set| shown.settings.pixels(&set.cover(&look), colors));
        self.project.doc.sketch(pixels.into_iter().map(|(at, color)| ((at.0 + x, at.1 + y), color)));
        typing.set = set;
        typing.shown = Some(shown);
        ui.request_repaint();
    }

    /// Draws a box around the text, what is selected, and the caret.
    pub(super) fn paint_text(&self, ui: &Ui, painter: &Painter) {
        let (Some(typing), Some(rect)) = (&self.project.typing, self.text_rect()) else {
            return;
        };
        let Some(set) = &typing.set else {
            return;
        };
        let scale = self.project.canvas.scale();
        let box_around = rect.expand(3.0);
        let corners = [box_around.left_top(), box_around.right_top(), box_around.right_bottom(), box_around.left_bottom()];
        let closed: Vec<_> = corners.into_iter().chain([corners[0]]).collect();
        painter.add(egui::Shape::line(closed.clone(), Stroke::new(1.0, Color32::BLACK)));
        painter.extend(egui::Shape::dashed_line(&closed, Stroke::new(1.0, Color32::WHITE), 4.0, 4.0));

        let height = set.line_height * scale.y;
        let place = |x: f32, line: usize| pos2(rect.left() + x * scale.x, rect.top() + line as f32 * height);
        let (caret, other) = typing.caret;
        for (line, from, to) in set.ranges(caret.min(other), caret.max(other)) {
            let part = Rect::from_min_max(place(from, line), place(to, line) + vec2(0.0, height));
            painter.rect_filled(part, 0.0, theme::colors().accent.gamma_multiply(0.4));
        }
        let since = ui.input(|i| i.time) - typing.moved;
        let next = BLINK - since.rem_euclid(BLINK);
        ui.ctx().request_repaint_after(std::time::Duration::from_secs_f64(next));
        if (since / BLINK) as i64 % 2 == 0 {
            let (x, line) = set.caret(caret);
            let top = place(x, line);
            for (width, color) in [(3.0, Color32::BLACK), (1.0, Color32::WHITE)] {
                painter.vline(top.x, top.y..=top.y + height, Stroke::new(width, color));
            }
            let caret = Rect::from_min_size(top, vec2(1.0, height));
            // Suggestions of the system go next to it.
            ui.output_mut(|output| {
                if let Some(ime) = &mut output.ime {
                    (ime.rect, ime.cursor_rect) = (rect, caret);
                }
            });
        }
    }
}

/// A text field that only a corner of is on screen, which takes care of keys,
/// the clipboard and everything else about typing. Returns the caret and the
/// other end of what is selected.
fn keys_field(ui: &mut Ui, canvas: Rect, id: Id, text: &mut String) -> (usize, usize) {
    let place = Rect::from_min_size(canvas.min, Vec2::splat(100_000.0));
    let mut ui = ui.new_child(UiBuilder::new().max_rect(place));
    // It would not take part in anything without being visible at all.
    ui.set_clip_rect(Rect::from_min_size(canvas.min, Vec2::splat(1.0)));
    let visuals = ui.visuals_mut();
    visuals.selection.bg_fill = Color32::TRANSPARENT;
    visuals.text_cursor.stroke.color = Color32::TRANSPARENT;
    let field = egui::TextEdit::multiline(text)
        .id(id)
        .frame(egui::Frame::NONE)
        .text_color(Color32::TRANSPARENT)
        .desired_width(f32::INFINITY)
        .return_key(egui::KeyboardShortcut::new(Modifiers::SHIFT, Key::Enter))
        .show(&mut ui);
    field.response.response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::MultilineTextInput, true, t!("text.title")));
    field.cursor_range.or(field.state.cursor.char_range()).map_or((0, 0), |range| (range.primary.index.0, range.secondary.index.0))
}
