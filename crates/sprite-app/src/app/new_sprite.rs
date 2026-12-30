//! The dialog for a new sprite.

use std::{path::{Path, PathBuf}, time::Duration};

use eframe::egui::{
    self, Align2, Color32, FontId, Mesh, Painter, Rect, Response, Sense, Stroke, StrokeKind, Ui, UiBuilder, Vec2, WidgetInfo, accesskit::Role, pos2, vec2,
};
use egui_phosphor::regular as icon;
use serde::{Deserialize, Serialize};
use sprite_core::{Color, Document, MAX_SIZE, PixelShape, Sprite, SpriteProperties, ToGray};

use super::{App, Dialog, dialog_buttons, enter_pressed, pixel_shapes::{HINT, ShapeChoice, shape_fields}, size_fields, theme};
use crate::{
    canvas::shape_size,
    shown::sprite_color,
    widgets::{checker, choices, icon_button, paint_icon, picture_choices},
};

mod slime;

/// Square sizes offered for a new sprite.
const SIZE_PRESETS: [u32; 5] = [16, 32, 64, 128, 256];

/// The preview, and what to choose next to it.
const STAGE: f32 = 256.0;
const BETWEEN: f32 = 24.0;
const FIELDS: f32 = 360.0;

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub(super) enum Mode {
    #[default]
    Rgb,
    Gray,
    Indexed,
}

/// What a new sprite is filled with.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
enum Background {
    #[default]
    Transparent,
    White,
    Black,
    /// The one that is drawn with.
    Current,
}

/// What stays the same until the next time.
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub(super) struct NewSettings {
    /// That of the last one, if there was any.
    pub(super) size: Option<[u32; 2]>,
    pub(super) mode: Mode,
    background: Background,
    pixels: ShapeChoice,
}

fn new_sprite(size: [u32; 2], palette: &[Color], mode: Mode, background: Option<Color>, pixel_shape: PixelShape) -> Sprite {
    let mut doc = Document::from_sprite(Sprite::new(size[0], size[1]).with_palette(palette));
    if let Some(color) = background {
        doc.set_background_color(color);
        doc.make_background(0);
    }
    match mode {
        Mode::Rgb => {}
        Mode::Gray => doc.convert_to_gray(ToGray::default()),
        Mode::Indexed => doc.convert_to_indexed(),
    }
    doc.set_sprite_properties(SpriteProperties { pixel_shape, ..doc.sprite().properties() });
    doc.sprite().clone()
}

impl App {
    /// Opens the dialog, for a file in that folder or a sprite without one.
    pub(super) fn ask_for_new_sprite(&mut self, folder: Option<PathBuf>) {
        let sprite = self.project.doc.sprite();
        let size = self.new_sprite.size.unwrap_or([sprite.width(), sprite.height()]);
        let [width, height] = size.map(|side| side.clamp(1, MAX_SIZE));
        self.dialog = Some(Dialog::New { width, height, folder });
    }

    /// What the background is filled with, if there is one.
    fn new_background(&self) -> Option<Color> {
        match self.new_sprite.background {
            Background::Transparent => None,
            Background::White => Some([255; 4]),
            Background::Black => Some([0, 0, 0, 255]),
            Background::Current => {
                let [r, g, b, a] = self.primary();
                (a != 0).then_some([r, g, b, 255])
            }
        }
    }

    pub(super) fn new_dialog(&mut self, ui: &mut Ui, width: &mut u32, height: &mut u32, folder: Option<&Path>) -> bool {
        let enter = enter_pressed(ui.ctx());
        ui.set_width(STAGE + BETWEEN + FIELDS);
        ui.heading(t!("new_sprite.new_sprite"));
        ui.add_space(6.0);
        let corner = ui.cursor().min;
        let fields = Rect::from_min_size(corner + vec2(STAGE + BETWEEN, 0.0), vec2(FIELDS, 0.0));
        let fields = ui.scope_builder(UiBuilder::new().max_rect(fields), |ui| {
            ui.set_width(FIELDS);
            self.new_fields(ui, width, height);
            ui.add_space(12.0);
            dialog_buttons(ui, t!("common.create"), enter)
        });
        // As high as what is next to it, and with what was just chosen.
        let stage = Rect::from_min_size(corner, vec2(STAGE, fields.response.rect.height()));
        self.stage(ui, stage, [*width, *height]);

        let (create, cancel) = fields.inner;
        if create {
            let size = [*width, *height];
            self.new_sprite.size = Some(size);
            let settings = &self.new_sprite;
            let shape = settings.pixels.shape();
            let mut sprite = new_sprite(size, &self.default_palette, settings.mode, self.new_background(), shape).with_whole_cels();
            sprite.set_color_profile(self.colors.working().clone());
            match folder {
                Some(folder) => self.new_file(folder, &sprite),
                None => self.add_project(sprite, None, None),
            }
        }
        create || cancel
    }

    fn new_fields(&mut self, ui: &mut Ui, width: &mut u32, height: &mut u32) {
        let muted = theme::colors().muted;
        let labels = SIZE_PRESETS.map(|size| size.to_string());
        let labels = labels.each_ref().map(String::as_str);
        let selected = SIZE_PRESETS.iter().position(|size| (*width, *height) == (*size, *size));
        if let Some(choice) = choices(ui, &labels, selected, 6.0) {
            (*width, *height) = (SIZE_PRESETS[choice], SIZE_PRESETS[choice]);
        }
        ui.add_space(6.0);
        const SWAP: f32 = 34.0;
        let row = Rect::from_min_size(ui.cursor().min, vec2(FIELDS - SWAP, 0.0));
        let row = ui.scope_builder(UiBuilder::new().max_rect(row), |ui| {
            size_fields(ui, [(t!("new_sprite.width"), &mut *width), (t!("new_sprite.height"), &mut *height)], MAX_SIZE);
        });
        let place = Rect::from_min_size(row.response.rect.right_bottom() + vec2(SWAP - 30.0, -31.0), Vec2::splat(30.0));
        ui.scope_builder(UiBuilder::new().max_rect(place), |ui| {
            if icon_button(ui, icon::SWAP, t!("new_sprite.swap_width_and_height"), "", width != height).clicked() {
                std::mem::swap(width, height);
            }
        });
        ui.add_space(14.0);

        let (palette, drawing) = (&self.default_palette, self.primary());
        let settings = &mut self.new_sprite;
        ui.colored_label(muted, t!("new_sprite.color_mode"));
        let modes = [Mode::Rgb, Mode::Gray, Mode::Indexed];
        let selected = modes.iter().position(|mode| *mode == settings.mode);
        let chosen = picture_choices(ui, &["RGB", t!("new_sprite.grayscale"), t!("new_sprite.indexed")], selected, |place, painter, room| {
            let blocks = match modes[place] {
                Mode::Rgb => (0..12).map(|i| egui::ecolor::HsvaGamma { h: i as f32 / 12.0, s: 0.75, v: 0.95, a: 1.0 }.into()).collect(),
                Mode::Gray => (0..12).map(|i| Color32::from_gray((i * 255 / 11) as u8)).collect(),
                // Only a few, each larger.
                Mode::Indexed => some_of(palette, 5).into_iter().map(sprite_color).collect::<Vec<_>>(),
            };
            paint_blocks(painter, room.shrink2(vec2(8.0, 3.0)), &blocks);
        });
        if let Some(chosen) = chosen {
            settings.mode = modes[chosen];
        }
        ui.add_space(12.0);
        ui.colored_label(muted, t!("new_sprite.background"));
        let kinds = [Background::Transparent, Background::White, Background::Black, Background::Current];
        let selected = kinds.iter().position(|kind| *kind == settings.background);
        let chosen = picture_choices(ui, &[t!("new_sprite.none"), t!("new_sprite.white"), t!("new_sprite.black"), t!("new_sprite.current")], selected, |place, painter, room| {
            let sheet = Rect::from_center_size(room.center(), vec2(32.0, 22.0));
            match kinds[place] {
                Background::Transparent => checker(painter, sheet, 5.5),
                Background::White => _ = painter.rect_filled(sheet, 0.0, Color32::WHITE),
                Background::Black => _ = painter.rect_filled(sheet, 0.0, Color32::BLACK),
                Background::Current => _ = painter.rect_filled(sheet, 0.0, sprite_color(drawing)),
            }
            painter.rect_stroke(sheet, 0.0, Stroke::new(1.0, theme::colors().edge), StrokeKind::Outside);
        });
        if let Some(chosen) = chosen {
            settings.background = kinds[chosen];
        }
        ui.add_space(12.0);
        // Hardly anybody needs it, so it is out of the way.
        let id = egui::Id::unique("shape of new pixels");
        let square = settings.pixels.shape() == PixelShape::Square;
        let open = ui.data(|data| data.get_temp(id)).unwrap_or(!square);
        let arrow = if open { icon::CARET_DOWN } else { icon::CARET_RIGHT };
        if icon_text_button(ui, arrow, t!("new_sprite.pixel_shape")).on_hover_text(t!(HINT)).clicked() {
            ui.data_mut(|data| data.insert_temp(id, !open));
        }
        if open {
            shape_fields(ui, &mut settings.pixels);
        }
    }

    /// A color the way that the new sprite could have it.
    fn in_new_mode(&self, color: Color) -> Color {
        match self.new_sprite.mode {
            Mode::Rgb => color,
            Mode::Gray => ToGray::default().gray(color),
            Mode::Indexed => {
                let far = |other: &Color| (0..3).map(|i| (i32::from(color[i]) - i32::from(other[i])).pow(2)).sum::<i32>();
                let solid = self.default_palette.iter().filter(|other| other[3] == 255);
                solid.min_by_key(|other| far(other)).copied().unwrap_or(color)
            }
        }
    }

    /// The empty canvas with somebody on it who shows how large it is, and the colors.
    fn stage(&self, ui: &mut Ui, rect: Rect, [width, height]: [u32; 2]) {
        let colors = theme::colors();
        let response = ui.interact(rect, egui::Id::unique("new sprite"), Sense::hover());
        let label = format!("{width} × {height} px");
        response.widget_info(|| WidgetInfo::labeled(Role::Label, true, t!("new_sprite.preview_label", label = label)));
        let painter = ui.painter_at(rect);
        painter.rect_filled(rect, 10.0, colors.canvas);

        let inside = rect.shrink(16.0);
        let mut bottom = inside.bottom();
        if self.new_sprite.mode == Mode::Indexed {
            // These are all the colors that it has.
            const ACROSS: usize = 16;
            let palette: Vec<Color32> = some_of(&self.default_palette, ACROSS * 2).into_iter().map(sprite_color).collect();
            let side = inside.width() / ACROSS as f32;
            bottom -= side * palette.len().div_ceil(ACROSS) as f32;
            for (row, blocks) in palette.chunks(ACROSS).enumerate() {
                let min = pos2(inside.left(), bottom + row as f32 * side);
                paint_blocks(&painter, Rect::from_min_size(min, vec2(side * blocks.len() as f32, side)), blocks);
            }
            bottom -= 10.0;
        }

        let shape = shape_size(self.new_sprite.pixels.shape());
        let size = vec2(width as f32, height as f32) * shape;
        let room = Rect::from_min_max(inside.min, pos2(inside.right(), bottom - 30.0));
        let scale = (room.width() / size.x).min(room.height() / size.y);
        let canvas = Rect::from_center_size(room.center(), (size * scale).max(Vec2::splat(1.0)));
        painter.rect_filled(canvas.translate(vec2(0.0, 3.0)).expand(1.0), 2.0, colors.shadow);
        match self.new_background() {
            Some(color) => _ = painter.rect_filled(canvas, 0.0, sprite_color(self.in_new_mode(color))),
            None => {
                // One square per pixel, or per 2, 4, 8… pixels once those get too small.
                let mut cell = scale;
                while cell < 4.0 {
                    cell *= 2.0;
                }
                checker(&painter, canvas, cell);
            }
        }

        // It would be a dot on what is much larger, and does not fit on what is smaller.
        let pixel = shape * scale;
        let shows = width >= slime::SIZE && height >= slime::SIZE && scale * slime::SIZE as f32 >= 6.0;
        if shows {
            let time = ui.input(|i| i.time);
            ui.ctx().request_repaint_after(Duration::from_secs_f64(slime::until_next(time)));
            // On a whole pixel, as anything drawn there would be.
            let left = canvas.left() + ((width - slime::SIZE) / 2) as f32 * pixel.x;
            let corner = pos2(left, canvas.bottom() - slime::SIZE as f32 * pixel.y);
            let mut mesh = Mesh::default();
            let same = self.new_background() == Some(self.primary());
            let body = if same { self.secondary.color } else { self.primary() };
            for (x, y, color) in slime::pixels(time, body) {
                let min = corner + vec2(x as f32, y as f32) * pixel;
                mesh.add_colored_rect(Rect::from_min_size(min, pixel), sprite_color(self.in_new_mode(color)));
            }
            painter.add(mesh);
        }
        painter.text(pos2(rect.center().x, bottom - 8.0), Align2::CENTER_CENTER, &label, FontId::proportional(13.0), colors.muted);
        if shows {
            response.on_hover_text(t!("new_sprite.the_slime_is_16_pixels_wide"));
        }
    }
}

/// A quiet line that shows or hides something below it.
fn icon_text_button(ui: &mut Ui, icon: &str, label: &str) -> Response {
    let font = egui::TextStyle::Body.resolve(ui.style());
    let text = ui.painter().layout_no_wrap(label.to_owned(), font, Color32::PLACEHOLDER);
    let (rect, response) = ui.allocate_exact_size(vec2(text.size().x + 20.0, 24.0), Sense::click());
    let colors = theme::colors();
    let color = if response.hovered() || response.has_focus() { colors.text } else { colors.muted };
    paint_icon(ui.painter(), rect.with_max_x(rect.left() + 12.0), icon, 12.0, color);
    ui.painter().galley(pos2(rect.left() + 18.0, rect.center().y - text.size().y / 2.0), text, color);
    response.widget_info(|| WidgetInfo::labeled(Role::Button, true, label));
    response
}

/// Up to so many, from all over the palette.
fn some_of(palette: &[Color], most: usize) -> Vec<Color> {
    let solid: Vec<Color> = palette.iter().copied().filter(|color| color[3] != 0).collect();
    let count = solid.len().min(most);
    (0..count).map(|i| solid[i * solid.len() / count]).collect()
}

/// Next to each other, without gaps.
fn paint_blocks(painter: &Painter, room: Rect, blocks: &[Color32]) {
    let size = vec2(room.width() / blocks.len().max(1) as f32, room.height());
    let mut mesh = Mesh::default();
    for (place, color) in blocks.iter().enumerate() {
        mesh.add_colored_rect(Rect::from_min_size(room.min + vec2(place as f32 * size.x, 0.0), size), *color);
    }
    painter.add(mesh);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn new_sprites_are_as_asked_for() {
        let palette = Sprite::new(1, 1).palette().to_vec();
        assert_eq!(new_sprite([3, 5], &palette, Mode::Rgb, None, PixelShape::Square), Sprite::new(3, 5));
        let color = [12, 34, 56, 255];
        for mode in [Mode::Rgb, Mode::Indexed] {
            let sprite = new_sprite([3, 5], &palette, mode, Some(color), PixelShape::of(5, 6));
            assert_eq!(sprite.pixel_shape(), PixelShape::Other(5, 6));
            assert_eq!((sprite.width(), sprite.height(), sprite.is_indexed()), (3, 5, mode == Mode::Indexed));
            assert!(sprite.has_background());
            assert!(sprite.flatten(0).pixels().iter().all(|pixel| *pixel == color));
        }
        assert!(new_sprite([3, 5], &palette, Mode::Indexed, None, PixelShape::Square).flatten(0).is_blank());

        // Indexed ones have an entry for what is transparent as well.
        let sprite = new_sprite([3, 5], &[color], Mode::Indexed, None, PixelShape::Square);
        assert_eq!(sprite.palette(), [[0; 4], color]);
        assert!(sprite.is_transparent_index(0));

        let sprite = new_sprite([3, 5], &palette, Mode::Gray, Some(color), PixelShape::Square);
        assert!(sprite.is_gray() && sprite.has_background());
        assert!(sprite.flatten(0).pixels().iter().all(|pixel| *pixel == [30, 30, 30, 255]));
    }
}
