//! Brushes made of part of the sprite, and keeping brushes for later.

use std::sync::Arc;

use eframe::egui::{
    self, Align2, FontId, Painter, Popup, PopupCloseBehavior, Rect, Role, Sense, Stroke,
    StrokeKind, Ui, WidgetInfo, vec2,
};
use egui_phosphor::regular as icon;
use serde::{Deserialize, Serialize};
use sqb_core::{
    Bounds, Brush, BrushImage, Color, Image, ImageBrush, MAX_BRUSH, Pattern, Selection, Transform,
};

use super::{
    App, Command, Dialog, Drag, Ink, Tool,
    commands::TRANSFORMS,
    freehand::Freehand,
    inks::Kind,
    stamps::paint_tiles,
    theme,
};
use crate::{shown::sprite_color, widgets::{check_box, checker, choices, icon_button, toggle_button}};

const WIDTH: f32 = 276.0;
/// How many there are keys for, which is also how many are in a row.
pub(super) const KEYS: usize = 9;
/// How far a key turns the brush, in degrees.
const TURN: i32 = 15;
const PLACE_GAP: f32 = 4.0;
/// Plenty, and it keeps the stored settings small.
const MAX_SAVED: usize = 10 * KEYS;
/// Previews show large pictures with fewer pixels than that on a side.
const PREVIEW: i32 = 24;

const PATTERNS: [(Pattern, &str, &str); 3] = [
    (Pattern::Plain, key!("brushes.pattern.none"), key!("brushes.pattern.none.hint")),
    (
        Pattern::FromSource,
        key!("brushes.pattern.source"),
        key!("brushes.pattern.source.hint"),
    ),
    (Pattern::FromStart, key!("brushes.pattern.start"), key!("brushes.pattern.start.hint")),
];

/// A picture to draw with, at some size.
#[derive(Clone)]
pub(super) struct CustomBrush {
    /// All sizes are made from this one, so none of them loses anything.
    original: Arc<BrushImage>,
    sized: Arc<BrushImage>,
}

impl CustomBrush {
    fn new(image: Arc<BrushImage>) -> Self {
        Self { original: Arc::clone(&image), sized: image }
    }

    pub(super) fn width(&self) -> i32 {
        self.sized.size().0
    }

    pub(super) fn size(&self) -> (i32, i32) {
        self.sized.size()
    }

    pub(super) fn max_width(&self) -> i32 {
        self.original.max_width()
    }

    pub(super) fn set_width(&mut self, width: i32) {
        if width != self.width() {
            self.sized = Arc::new(self.original.resized(width));
        }
    }
}

#[derive(Default)]
pub(super) struct Brushes {
    custom: Option<CustomBrush>,
    /// Whether that is used, rather than a square or round one.
    on: bool,
    /// Whether it is drawn with the colors of the mouse buttons instead of its
    /// own.
    recolored: bool,
    pattern: Pattern,
    /// Whether the stroke is with the right button.
    second: bool,
    /// Whether the next drag marks what to make a brush of.
    pub(super) taking: bool,
    pub(super) saved: Vec<Option<SavedBrush>>,
    /// The saved one that was used or kept last.
    chosen: Option<usize>,
}

impl Brushes {
    /// Goes back to a square or round one. The other is still there to be chosen.
    pub(super) fn put_away(&mut self) {
        self.on = false;
    }

    /// For when the saved ones are gone.
    pub(super) fn forget_chosen(&mut self) {
        self.chosen = None;
    }
}

/// What a saved brush brings back. The rest stays as it is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Keeps {
    brush: bool,
    size: bool,
    #[serde(default = "yes")]
    angle: bool,
    left: bool,
    right: bool,
    ink: bool,
    shades: bool,
    /// Or any other way of getting from one place to the next.
    pixel_perfect: bool,
}

impl Default for Keeps {
    fn default() -> Self {
        Self {
            brush: true,
            size: true,
            angle: true,
            left: false,
            right: false,
            ink: false,
            shades: false,
            pixel_perfect: false,
        }
    }
}

/// For brushes that were saved before there were angles.
fn yes() -> bool {
    true
}

/// All settings are stored, so that it can be decided later which ones count.
#[derive(Clone, Serialize, Deserialize)]
pub(super) struct SavedBrush {
    keeps: Keeps,
    round: bool,
    #[serde(default)]
    line: bool,
    #[serde(default)]
    angle: i32,
    #[serde(with = "stored")]
    image: Option<Arc<BrushImage>>,
    recolored: bool,
    /// Its place among [`PATTERNS`].
    pattern: usize,
    size: i32,
    left: (Color, Option<usize>),
    right: (Color, Option<usize>),
    ink: Kind,
    opacity: u8,
    shade: Vec<Color>,
    pixel_perfect: bool,
    #[serde(default)]
    dots: bool,
}

impl SavedBrush {
    /// What it is without a picture.
    fn brush(&self) -> Brush {
        match (self.round, self.line) {
            (true, _) => Brush::Round,
            (_, true) => Brush::Line,
            _ => Brush::Square,
        }
    }
}

/// Pictures as text. Those that cannot be read are left out, instead of taking
/// all other brushes with them.
mod stored {
    use super::{Arc, Bounds, BrushImage, Image, Selection};
    use serde::{Deserialize, Deserializer, Serialize, Serializer};
    use sqb_core::{decode_png, encode_png};

    /// The colors, the shape, and where it was taken from.
    type Stored = Option<(String, String, (i32, i32))>;

    fn text(image: &Image) -> Option<String> {
        let bytes = encode_png(image).ok()?;
        Some(bytes.iter().map(|byte| format!("{byte:02x}")).collect())
    }

    fn image(text: &str) -> Option<Image> {
        let digits = text.as_bytes().chunks(2);
        let bytes = digits.map(|pair| {
            let pair = std::str::from_utf8(pair).ok()?;
            u8::from_str_radix(pair, 16).ok()
        });
        decode_png(&bytes.collect::<Option<Vec<_>>>()?).ok()
    }

    pub(super) fn serialize<S: Serializer>(
        brush: &Option<Arc<BrushImage>>,
        serializer: S,
    ) -> Result<S::Ok, S::Error> {
        let stored: Stored = brush.as_ref().and_then(|brush| {
            let (width, height) = brush.size();
            let positions = (0..height).flat_map(|y| (0..width).map(move |x| (x, y)));
            let shape = positions.map(|(x, y)| [if brush.shape().contains(x, y) { 255 } else { 0 }; 4]);
            let shape = Image::from_pixels(width as u32, height as u32, shape.collect());
            Some((text(brush.colors())?, text(&shape)?, brush.source()))
        });
        stored.serialize(serializer)
    }

    pub(super) fn deserialize<'de, D: Deserializer<'de>>(
        deserializer: D,
    ) -> Result<Option<Arc<BrushImage>>, D::Error> {
        let stored = Stored::deserialize(deserializer)?;
        Ok(stored.and_then(|(colors, shape, source)| {
            let (colors, shape) = (image(&colors)?, image(&shape)?);
            let bounds = Bounds {
                x: 0,
                y: 0,
                width: colors.width() as i32,
                height: colors.height() as i32,
            };
            let shape = Selection::from_fn(bounds, |x, y| shape.get(x, y).is_some_and(|p| p[3] != 0))?;
            Some(Arc::new(BrushImage::new(colors, shape, source)))
        }))
    }
}

impl App {
    /// The picture that the tool draws with, if it does.
    pub(super) fn custom_brush(&self) -> Option<&CustomBrush> {
        let used = self.brushes.on && self.draws_with_pictures() && !self.project.doc.places_tiles();
        self.brushes.custom.as_ref().filter(|_| used)
    }

    /// How wide the brush is.
    pub(super) fn brush_width(&self) -> i32 {
        self.custom_brush().map_or(self.brush_size, CustomBrush::width)
    }

    /// Differs whenever the size or the angle does, for drawing again what is
    /// being drawn.
    pub(super) fn brush_look(&self) -> (i32, i32) {
        let line = self.brush == Brush::Line;
        (self.brush_width(), if line { self.line_angle } else { self.square_angle })
    }

    pub(super) fn set_brush_width(&mut self, width: i32) {
        if self.custom_brush().is_none() {
            self.brush_size = width.clamp(1, MAX_BRUSH);
        } else if let Some(custom) = &mut self.brushes.custom {
            custom.set_width(width);
        }
    }

    /// Pictures double or halve, as other steps would tear their pixels apart.
    pub(super) fn step_brush_width(&mut self, larger: bool) {
        let width = self.brush_width();
        let next = match (self.custom_brush(), larger) {
            (Some(_), true) => 2 * width,
            (Some(_), false) => width / 2,
            (None, true) => width + 1,
            (None, false) => width - 1,
        };
        self.set_brush_width(next);
    }

    /// Whether an angle makes a difference to the brush.
    pub(super) fn can_turn_brush(&self) -> bool {
        let turns = match self.brush {
            Brush::Square => self.brush_size > 2,
            Brush::Round => false,
            Brush::Line => self.brush_size > 1,
        };
        turns && self.custom_brush().is_none()
    }

    /// The angle of the brush, if it makes a difference.
    pub(super) fn brush_angle(&mut self) -> Option<&mut i32> {
        if !self.can_turn_brush() {
            return None;
        }
        Some(if self.brush == Brush::Line { &mut self.line_angle } else { &mut self.square_angle })
    }

    /// To the next multiple of a few degrees. They look the same after half a
    /// turn, so there is no end to it.
    pub(super) fn turn_brush(&mut self, clockwise: bool) {
        if let Some(angle) = self.brush_angle() {
            let step = angle.div_euclid(TURN);
            let next = match clockwise {
                false => step + 1,
                true if angle.rem_euclid(TURN) == 0 => step - 1,
                true => step,
            };
            let next = next * TURN;
            *angle = if next > 90 { next - 180 } else if next <= -90 { next + 180 } else { next };
        }
    }

    pub(super) fn use_brush(&mut self, brush: Brush) {
        self.brush = brush;
        if self.project.doc.places_tiles() {
            self.project.stamp = None;
        } else {
            self.brushes.on = false;
        }
    }

    /// The picture that is drawn with by the tools that can, and what it leaves behind.
    pub(super) fn picture_brush(&self) -> Option<(&BrushImage, Pattern)> {
        let custom = self.brushes.custom.as_ref().filter(|_| self.brushes.on)?;
        Some((custom.sized.as_ref(), self.brushes.pattern))
    }

    pub(super) fn use_picture_brush(&mut self, image: Arc<BrushImage>, pattern: Pattern) {
        self.brushes.custom = Some(CustomBrush::new(image));
        (self.brushes.on, self.brushes.recolored, self.brushes.pattern) = (true, false, pattern);
    }

    /// Whether the brush shows its own colors with a button.
    pub(super) fn has_own_colors(&self, secondary: bool) -> bool {
        let own = !self.brushes.recolored && !secondary && self.tool != Tool::Eraser && !self.tool.mixes();
        own && self.custom_brush().is_some() || self.drawn_stamp().is_some() && !secondary && self.tool != Tool::Eraser
    }

    /// Has the document draw with the brush. The button counts until the next
    /// stroke.
    pub(super) fn prepare_brush(&mut self, secondary: Option<bool>) {
        if let Some(secondary) = secondary {
            self.brushes.second = secondary;
        } else if self.drag.is_none() {
            self.brushes.second = self.project.corners.as_ref().is_some_and(|made| made.secondary);
        }
        let own_colors = self.has_own_colors(self.brushes.second);
        let custom = self.custom_brush().map(|custom| ImageBrush {
            image: Arc::clone(&custom.sized),
            pattern: self.brushes.pattern,
            own_colors,
        });
        let custom = custom.or_else(|| self.stamp_brush(own_colors));
        self.project.doc.set_brush(self.brush);
        self.project.doc.set_brush_angle(self.brush_look().1);
        // Another tool may be chosen during a stroke, which goes on.
        if custom.is_some() || self.drag.is_none() || secondary.is_some() {
            self.project.doc.set_image_brush(custom);
        }
    }

    // Making a brush.

    /// Makes one of what is selected, or of what is dragged over next.
    pub(super) fn new_brush(&mut self) {
        match self.project.doc.selection().cloned() {
            Some(selection) => {
                if self.take_brush(&selection) {
                    self.project.doc.select(None);
                    self.project.doc.commit();
                }
            }
            None => self.brushes.taking = !self.brushes.taking,
        }
    }

    /// Returns whether there is a new brush.
    fn take_brush(&mut self, selection: &Selection) -> bool {
        if self.project.doc.places_tiles() {
            return self.take_stamp(selection);
        }
        let image = match self.project.doc.take_brush(selection) {
            Ok(image) => Arc::new(image),
            Err(error) => {
                self.dialog = Some(Dialog::Message(t!("brushes.not_created", error = error)));
                return false;
            }
        };
        self.brushes.custom = Some(CustomBrush::new(image));
        self.brushes.on = true;
        self.brushes.recolored = false;
        self.draw_with_brush();
        let free = self.brushes.saved.iter().position(Option::is_none);
        let place = free.unwrap_or(self.brushes.saved.len());
        if place < MAX_SAVED {
            self.save_brush(place);
        }
        true
    }

    /// Takes a tool that can use it, unless the current one does.
    pub(super) fn draw_with_brush(&mut self) {
        let fills = matches!(self.tool, Tool::Fill) || self.tool.is_filled();
        if !self.uses_brush() && !(fills && (self.brushes.on || self.project.doc.places_tiles())) {
            self.tool = Tool::Pencil;
        }
    }

    fn marked(&self, from: (i32, i32), to: (i32, i32)) -> Option<Selection> {
        let sprite = self.project.doc.sprite();
        let whole = Bounds {
            x: 0,
            y: 0,
            width: sprite.width() as i32,
            height: sprite.height() as i32,
        };
        Selection::rect(self.whole_cells(Bounds::around(from, to)).intersection(whole))
    }

    /// Ends marking what to make a brush of. The right button cuts it out.
    pub(super) fn finish_taking(&mut self) {
        let Some(Drag::TakeBrush { from, to, cuts }) = self.drag else {
            return;
        };
        self.drag = None;
        self.brushes.taking = false;
        if let Some(area) = self.marked(from, to)
            && self.take_brush(&area)
            && cuts
        {
            self.project.playback = None;
            self.project.doc.erase(&area);
        }
    }

    pub(super) fn paint_taking(&self, painter: &Painter, pixel: (i32, i32)) {
        let (from, to) = match self.drag {
            Some(Drag::TakeBrush { from, to, .. }) => (from, to),
            _ => (pixel, pixel),
        };
        let outline = self.marked(from, to).map_or_else(Vec::new, |area| area.outline());
        self.project.canvas.paint_brush(painter, self.canvas_rect, &outline, self.display.cursor.color());
    }

    pub(super) fn transform_brush(&mut self, transform: Transform) {
        if let Some(custom) = &mut self.brushes.custom {
            custom.original = Arc::new(custom.original.transformed(transform));
            custom.sized = Arc::new(custom.sized.transformed(transform));
        }
    }

    // Keeping brushes.

    pub(super) fn has_saved_brush(&self, place: usize) -> bool {
        self.brushes.saved.get(place).is_some_and(Option::is_some)
    }

    fn save_brush(&mut self, place: usize) {
        let custom = self.brushes.custom.as_ref().filter(|_| self.brushes.on);
        let old = self.brushes.saved.get(place).and_then(Option::as_ref);
        let color = |ink: Ink| (ink.color, ink.index);
        let new = SavedBrush {
            keeps: old.map(|old| old.keeps).unwrap_or_default(),
            round: self.brush == Brush::Round,
            line: self.brush == Brush::Line,
            angle: self.brush_look().1,
            image: custom.map(|custom| Arc::clone(&custom.original)),
            recolored: self.brushes.recolored,
            pattern: PATTERNS.iter().position(|(p, ..)| *p == self.brushes.pattern).unwrap_or(0),
            size: custom.map_or(self.brush_size, CustomBrush::width),
            left: color(self.primary),
            right: color(self.secondary),
            ink: self.ink.kind,
            opacity: self.ink.opacity,
            shade: self.ink.shade.clone(),
            pixel_perfect: self.freehand == Freehand::PixelPerfect,
            dots: self.freehand == Freehand::Dots,
        };
        if self.brushes.saved.len() <= place {
            self.brushes.saved.resize(place + 1, None);
        }
        self.brushes.saved[place] = Some(new);
        self.brushes.chosen = Some(place);
    }

    pub(super) fn use_saved_brush(&mut self, place: usize) {
        let Some(Some(saved)) = self.brushes.saved.get(place).cloned() else {
            return;
        };
        self.brushes.chosen = Some(place);
        let keeps = saved.keeps;
        if keeps.brush {
            self.brushes.on = saved.image.is_some();
            match saved.image {
                Some(image) => {
                    self.brushes.custom = Some(CustomBrush::new(image));
                    self.brushes.recolored = saved.recolored;
                    self.brushes.pattern = PATTERNS.get(saved.pattern).unwrap_or(&PATTERNS[0]).0;
                }
                None => self.brush = saved.brush(),
            }
            self.draw_with_brush();
        }
        if keeps.size {
            self.set_brush_width(saved.size);
        }
        if keeps.angle && !self.brushes.on {
            let angle = saved.angle.clamp(-90, 90);
            match self.brush {
                Brush::Line => self.line_angle = angle,
                Brush::Square => self.square_angle = angle,
                Brush::Round => {}
            }
        }
        let ink = |(color, index)| Ink { color, index };
        if keeps.left {
            self.primary = ink(saved.left);
        }
        if keeps.right {
            self.secondary = ink(saved.right);
        }
        if keeps.ink {
            (self.ink.kind, self.ink.opacity) = (saved.ink, saved.opacity.clamp(1, 100));
        }
        if keeps.shades {
            self.ink.shade = saved.shade;
        }
        if keeps.pixel_perfect {
            self.freehand = match (saved.pixel_perfect, saved.dots) {
                (true, _) => Freehand::PixelPerfect,
                (_, true) => Freehand::Dots,
                _ => Freehand::Connected,
            };
        }
    }

    fn delete_saved_brush(&mut self, place: usize) {
        // The others keep their keys.
        self.brushes.saved[place] = None;
        while self.brushes.saved.last().is_some_and(Option::is_none) {
            self.brushes.saved.pop();
        }
        self.brushes.chosen = None;
    }

    // Settings.

    /// Opens everything about pictures and saved brushes. It shows the picture
    /// while that is used.
    pub(super) fn brush_button(&mut self, ui: &mut Ui) {
        let custom = self.custom_brush().map(|custom| Arc::clone(&custom.sized));
        let stamp = self.drawn_stamp().cloned();
        // The picture goes in its place.
        let used = custom.is_some() || stamp.is_some();
        let icon = if used { "" } else { icon::PAINT_BRUSH };
        let button = toggle_button(ui, icon, t!("brushes.brushes"), "", used, true);
        if let (Some(image), Some(size)) = (stamp, self.tile_size()) {
            paint_tiles(ui.painter(), &self.project.atlas, button.rect.shrink(6.0), size, &image);
        }
        if let Some(image) = custom {
            paint_image(ui.painter(), button.rect.shrink(6.0), &image);
        }
        Popup::from_toggle_button_response(&button)
            .frame(theme::floating(12, 12))
            .close_behavior(PopupCloseBehavior::CloseOnClickOutside)
            .show(|ui| {
                ui.set_width(WIDTH);
                ui.spacing_mut().item_spacing.y = 6.0;
                self.brush_settings(ui);
            });
    }

    fn brush_settings(&mut self, ui: &mut Ui) {
        let muted = theme::colors().muted;
        let hint = self.hint(ui.ctx(), Command::NewBrush);
        let button = egui::Button::new(t!("brushes.new_from_sprite"));
        if ui.add_sized(vec2(WIDTH, 30.0), button).on_hover_text(hint).clicked() {
            self.command = Some(Command::NewBrush);
            ui.close();
        }
        if self.project.doc.places_tiles() {
            return self.stamp_settings(ui);
        }
        if self.brushes.custom.is_none() {
            ui.colored_label(muted, t!("brushes.new_from_sprite.hint"));
        } else {
            check_box(ui, &mut self.brushes.on, t!("brushes.draw_with_picture"));
        }
        if self.brushes.on {
            self.picture_settings(ui);
        }

        ui.add_space(4.0);
        ui.colored_label(muted, t!("brushes.saved"));
        self.saved_brushes(ui);
        match self.brushes.chosen {
            Some(place) => self.kept_settings(ui, place),
            None => {
                ui.colored_label(muted, t!("brushes.free_place.hint"));
            }
        }
    }

    /// The same for several tiles.
    fn stamp_settings(&mut self, ui: &mut Ui) {
        let muted = theme::colors().muted;
        let Some((width, height)) = self.stamp_size() else {
            ui.colored_label(muted, t!("stamps.new.hint"));
            return;
        };
        let mut on = true;
        check_box(ui, &mut on, t!("stamps.draw_with", width = width, height = height).as_str());
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            for transform in TRANSFORMS {
                let command = Command::TransformBrush(transform);
                let hint = self.hint(ui.ctx(), command);
                if icon_button(ui, command.icon(), command.label(), &hint, self.can_turn_tiles(command)).clicked() {
                    self.turn_tiles(command);
                }
            }
        });
        ui.colored_label(muted, t!("brushes.pattern"));
        self.stamp_pattern = Self::pattern_choice(ui, self.stamp_pattern);
        if !on {
            self.project.stamp = None;
        }
    }

    fn pattern_choice(ui: &mut Ui, now: Pattern) -> Pattern {
        let selected = PATTERNS.iter().position(|(pattern, ..)| *pattern == now);
        let choice = choices(ui, &PATTERNS.map(|(_, name, _)| t!(name)), selected, 6.0).or(selected);
        ui.colored_label(theme::colors().muted, choice.map_or("", |i| t!(PATTERNS[i].2)));
        choice.map_or(now, |choice| PATTERNS[choice].0)
    }

    fn picture_settings(&mut self, ui: &mut Ui) {
        let muted = theme::colors().muted;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            for transform in TRANSFORMS {
                let command = Command::TransformBrush(transform);
                let hint = self.hint(ui.ctx(), command);
                if icon_button(ui, command.icon(), command.label(), &hint, true).clicked() {
                    self.transform_brush(transform);
                }
            }
        });
        ui.colored_label(muted, t!("brushes.colors"));
        let selected = usize::from(self.brushes.recolored);
        if let Some(choice) = choices(ui, &[t!("brushes.own"), t!("brushes.left_and_right")], Some(selected), 6.0) {
            self.brushes.recolored = choice == 1;
        }
        ui.colored_label(muted, t!("brushes.pattern"));
        self.brushes.pattern = Self::pattern_choice(ui, self.brushes.pattern);
    }

    fn saved_brushes(&mut self, ui: &mut Ui) {
        // Always with a free one, as long as there may be more.
        let places = (self.brushes.saved.len() + 1).min(MAX_SAVED).next_multiple_of(KEYS);
        let size = (WIDTH - (KEYS - 1) as f32 * PLACE_GAP) / KEYS as f32;
        let mut clicked = None;
        egui::ScrollArea::vertical().id_salt("saved brushes").max_height(3.5 * size).show(ui, |ui| {
            ui.spacing_mut().item_spacing = egui::Vec2::splat(PLACE_GAP);
            for row in 0..places / KEYS {
                ui.horizontal(|ui| {
                    for place in row * KEYS..(row + 1) * KEYS {
                        if self.saved_brush(ui, place, size) {
                            clicked = Some(place);
                        }
                    }
                });
            }
        });
        match clicked {
            Some(place) if self.has_saved_brush(place) => self.use_saved_brush(place),
            Some(place) => self.save_brush(place),
            None => {}
        }
    }

    /// One place for a brush. Returns whether it was clicked.
    fn saved_brush(&self, ui: &mut Ui, place: usize, size: f32) -> bool {
        let (rect, response) = ui.allocate_exact_size(vec2(size, size), Sense::click());
        let colors = theme::colors();
        let painter = ui.painter();
        let saved = self.brushes.saved.get(place).and_then(Option::as_ref);
        let chosen = saved.is_some() && self.brushes.chosen == Some(place);
        let fill = if response.hovered() { colors.hover } else { colors.raised };
        painter.rect_filled(rect, 4.0, fill);
        if chosen {
            painter.rect_stroke(rect, 4.0, Stroke::new(1.5, theme::colors().accent), StrokeKind::Inside);
        }
        let inside = rect.shrink(5.0);
        match saved {
            Some(SavedBrush { image: Some(image), .. }) => paint_image(painter, inside, image),
            Some(saved) => {
                let side = (saved.size as f32).clamp(3.0, inside.width());
                let color = if saved.keeps.left { sprite_color(saved.left.0) } else { colors.text };
                let middle = inside.center();
                let (sin, cos) = (-saved.angle as f32).to_radians().sin_cos();
                let along = vec2(cos, sin) * side / 2.0;
                let across = along.rot90();
                match saved.brush() {
                    Brush::Round => {
                        painter.circle_filled(middle, side / 2.0, color);
                    }
                    Brush::Line => {
                        painter.line_segment([middle - along, middle + along], Stroke::new(1.5, color));
                    }
                    Brush::Square => {
                        let corners = [along + across, across - along, -along - across, along - across];
                        let corners = corners.map(|corner| middle + corner).to_vec();
                        painter.add(egui::Shape::convex_polygon(corners, color, Stroke::NONE));
                    }
                }
            }
            None if place < KEYS => {
                let (font, number) = (FontId::proportional(11.0), (place + 1).to_string());
                painter.text(rect.center(), Align2::CENTER_CENTER, number, font, colors.muted);
            }
            None => {}
        }
        let label = match saved {
            Some(_) => t!("brushes.saved.name", place = place + 1),
            None => t!("brushes.free_place", place = place + 1),
        };
        response.widget_info(|| WidgetInfo::selected(Role::Button, true, chosen, &label));
        let hint = match saved {
            Some(_) if place < KEYS => self.hint(ui.ctx(), Command::UseBrush(place)),
            Some(_) => String::new(),
            None => t!("brushes.free_place.keep").into(),
        };
        let clicked = response.clicked();
        response.on_hover_text(format!("{label}  {hint}"));
        clicked
    }

    fn kept_settings(&mut self, ui: &mut Ui, place: usize) {
        let Some(Some(saved)) = self.brushes.saved.get_mut(place) else {
            return;
        };
        ui.colored_label(theme::colors().muted, t!("brushes.recalls", place = place + 1));
        let keeps = &mut saved.keeps;
        for row in [
            &mut [
                (&mut keeps.brush, t!("brushes.brush")),
                (&mut keeps.size, t!("brushes.own_size")),
                (&mut keeps.angle, t!("brushes.own_angle")),
            ][..],
            &mut [
                (&mut keeps.left, t!("brushes.left_color")),
                (&mut keeps.right, t!("brushes.right_color")),
            ],
            &mut [
                (&mut keeps.ink, t!("brushes.ink")),
                (&mut keeps.shades, t!("brushes.shades")),
                (&mut keeps.pixel_perfect, t!("brushes.kind_of_line")),
            ],
        ] {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 12.0;
                for (on, label) in row {
                    check_box(ui, on, label);
                }
            });
        }
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            let update = egui::Button::new(t!("brushes.replace_with_current"));
            if ui.add_sized(vec2(WIDTH - 36.0, 30.0), update).clicked() {
                self.save_brush(place);
            }
            if icon_button(ui, icon::TRASH, t!("brushes.delete"), "", true).clicked() {
                self.delete_saved_brush(place);
            }
        });
    }
}

/// Shows it as large as it fits, with fewer pixels if it has many.
fn paint_image(painter: &Painter, area: Rect, image: &BrushImage) {
    let (width, height) = image.size();
    let longest = width.max(height);
    let step = (longest + PREVIEW - 1) / PREVIEW;
    let (across, down) = ((width / step).max(1), (height / step).max(1));
    let unit = area.width() / across.max(down) as f32;
    let rect = Rect::from_center_size(area.center(), vec2(across as f32, down as f32) * unit);
    checker(painter, rect, 4.0);
    for y in 0..down {
        for x in 0..across {
            let color = image.colors().get(x * step + step / 2, y * step + step / 2);
            if let Some(color) = color.filter(|color| color[3] != 0) {
                let min = rect.min + vec2(x as f32, y as f32) * unit;
                painter.rect_filled(Rect::from_min_size(min, vec2(unit, unit)), 0.0, sprite_color(color));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saved_brushes_survive_being_stored() {
        let mut app = App::new(&egui::Context::default());
        let colors = [[255, 0, 0, 255], [0; 4], [0, 0, 255, 128], [0; 4]];
        let bounds = Bounds { x: 0, y: 0, width: 2, height: 2 };
        let shape = Selection::from_fn(bounds, |x, y| (x, y) != (1, 1)).unwrap();
        let image = BrushImage::new(Image::from_pixels(2, 2, colors.to_vec()), shape, (5, 7));
        app.brushes.custom = Some(CustomBrush::new(Arc::new(image.clone())));
        app.brushes.on = true;
        app.save_brush(2);

        struct Memory(std::collections::HashMap<String, String>);
        impl eframe::Storage for Memory {
            fn get_string(&self, key: &str) -> Option<String> {
                self.0.get(key).cloned()
            }
            fn set_string(&mut self, key: &str, value: String) {
                self.0.insert(key.into(), value);
            }
            fn remove_string(&mut self, key: &str) {
                self.0.remove(key);
            }
            fn flush(&mut self) {}
        }
        let mut storage = Memory(Default::default());
        eframe::App::save(&mut app, &mut storage);
        let mut other = App::new(&egui::Context::default());
        other.restore(&storage);
        assert_eq!(other.brushes.saved.len(), 3);
        assert!(!other.has_saved_brush(0));
        other.use_saved_brush(2);
        assert_eq!(*other.brushes.custom.unwrap().original, image);
    }
}
