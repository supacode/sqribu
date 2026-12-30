//! The dialog for text that floats above the layer, to be put into place like
//! something that was pasted.

use eframe::egui::{
    self, Color32, Id, Key, KeyboardShortcut, Modifiers, Popup, PopupCloseBehavior, Rect, Role, ScrollArea, Sense,
    TextureHandle, TextureOptions, Ui, Vec2, WidgetInfo, pos2, vec2,
};
use sprite_core::{Clip, Color, Image, MAX_SIZE};

use super::{Fonts, Parts, TextSettings, Typeset};
use crate::{
    app::{App, Dialog, Tool, dialog_buttons, enter_pressed, theme},
    canvas::to_texture,
    color_picker::ColorPicker,
    widgets::{checker, swatch},
};

const WIDTH: f32 = 380.0;
/// How many letters there can be.
const MOST: usize = 1000;
/// More pixels than that would take too long while typing.
const MOST_PIXELS: f32 = 16_000_000.0;
const PREVIEW: f32 = 120.0;
/// How much larger than on the sprite the preview is at most.
const LARGEST: f32 = 6.0;

/// Why there is nothing to insert.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Missing {
    Letters,
    /// It would be larger than a sprite can be.
    Room,
}

pub(in crate::app) struct TextDialog {
    text: String,
    settings: TextSettings,
    /// Of the letters, and of the outline if both are drawn.
    colors: [Color; 2],
    pickers: [ColorPicker; 2],
    made: Result<Image, Missing>,
    /// What that was made for.
    made_for: Option<(String, TextSettings, [Color; 2])>,
    picture: Option<TextureHandle>,
    new: bool,
}

impl TextSettings {
    /// A picture that is just large enough for a text.
    fn image(&self, fonts: &mut Fonts, text: &str, colors: [Color; 2]) -> Result<Image, Missing> {
        let look = self.look();
        let set = Typeset::new(fonts, &look, text).ok_or(Missing::Letters)?;
        let (width, height) = set.size();
        if width.max(height) > MAX_SIZE as f32 || width * height > MOST_PIXELS {
            return Err(Missing::Room);
        }
        let pixels = self.pixels(&set.cover(&look), colors);
        let ends = |values: &mut dyn Iterator<Item = i32>| values.fold((i32::MAX, i32::MIN), |(from, to), at| (from.min(at), to.max(at)));
        let (left, right) = ends(&mut pixels.iter().map(|((x, _), _)| *x));
        let (top, bottom) = ends(&mut pixels.iter().map(|((_, y), _)| *y));
        if pixels.is_empty() {
            return Err(Missing::Letters);
        }
        let (width, height) = ((right - left + 1) as u32, (bottom - top + 1) as u32);
        if width.max(height) > MAX_SIZE {
            return Err(Missing::Room);
        }
        let mut all = vec![[0; 4]; width as usize * height as usize];
        for ((x, y), color) in pixels {
            all[(y - top) as usize * width as usize + (x - left) as usize] = color;
        }
        Ok(Image::from_pixels(width, height, all))
    }
}

impl App {
    /// Starts with what was inserted last.
    pub(in crate::app) fn ask_for_text(&mut self) {
        let colors = [self.primary.color, self.secondary.color];
        self.dialog = Some(Dialog::InsertText(Box::new(TextDialog {
            text: self.text.inserted.clone(),
            settings: self.text.settings.clone(),
            colors,
            pickers: Default::default(),
            made: Err(Missing::Letters),
            made_for: None,
            picture: None,
            new: true,
        })));
    }

    pub(in crate::app) fn insert_text_dialog(&mut self, ui: &mut Ui, dialog: &mut TextDialog) -> bool {
        // The list of fonts has a use for Enter itself.
        let enter = enter_pressed(ui.ctx()) && !Popup::is_any_open(ui.ctx());
        ui.set_width(WIDTH);
        ui.heading(t!("text.insert.insert_text"));
        ui.add_space(8.0);
        text_field(ui, &mut dialog.text, std::mem::take(&mut dialog.new));
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            let width = ui.available_width() - 62.0;
            self.family_field(ui, "font to insert", width, t!("text.insert.font"), &mut dialog.settings.family);
            dialog.settings.size_field(ui);
        });
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            dialog.settings.look_fields(ui);
        });
        color_fields(ui, dialog);

        let wanted = (dialog.text.clone(), dialog.settings.clone(), dialog.colors);
        if dialog.made_for.as_ref() != Some(&wanted) {
            dialog.made = wanted.1.image(&mut self.text.fonts, &wanted.0, wanted.2);
            let load = |image| ui.ctx().load_texture("text to insert", to_texture(image), TextureOptions::NEAREST);
            dialog.picture = dialog.made.as_ref().ok().map(load);
            dialog.made_for = Some(wanted);
        }
        ui.add_space(4.0);
        preview(ui, dialog);
        ui.add_space(12.0);
        let (insert, cancel) = dialog_buttons(ui, t!("text.insert.insert"), enter);
        if let (true, Ok(image)) = (insert, &dialog.made) {
            self.text.settings = dialog.settings.clone();
            self.text.inserted = std::mem::take(&mut dialog.text);
            self.insert_text(image.clone());
            return true;
        }
        cancel
    }

    /// Has a picture of text float in the middle of what can be seen.
    fn insert_text(&mut self, image: Image) {
        self.project.playback = None;
        let view = self.pixels_in_view();
        self.project.doc.paste(&Clip::from_image(image), view);
        // Ready for moving it into place.
        if !self.uses_selection() {
            self.tool = Tool::Marquee;
        }
        self.ctx.request_repaint();
    }
}

fn text_field(ui: &mut Ui, text: &mut String, new: bool) {
    // Several lines are possible, but few need them.
    ScrollArea::vertical().id_salt("text to insert").max_height(76.0).show(ui, |ui| {
        let field = egui::TextEdit::multiline(text)
            .id(Id::unique("text to insert"))
            .hint_text(t!("text.insert.type_something_shift_enter_starts_a_line"))
            .char_limit(MOST)
            .desired_rows(2)
            .desired_width(f32::INFINITY)
            .return_key(KeyboardShortcut::new(Modifiers::SHIFT, Key::Enter));
        let mut field = field.show(ui);
        field.response.response.widget_info(|| WidgetInfo::labeled(Role::MultilineTextInput, true, t!("text.insert.text_to_insert")));
        if new {
            field.response.response.request_focus();
            let all = egui::text::CCursorRange::two(egui::text::CCursor::new(0), egui::text::CCursor::new(text.chars().count()));
            field.state.cursor.set_char_range(Some(all));
            field.state.store(ui.ctx(), field.response.response.id);
        }
    });
}

fn color_fields(ui: &mut Ui, dialog: &mut TextDialog) {
    let both = dialog.settings.parts == Parts::Both;
    ui.horizontal(|ui| {
        for (index, label) in [t!("text.insert.color"), t!("text.insert.outline")].into_iter().take(1 + usize::from(both)).enumerate() {
            let name = if index == 0 { t!("text.insert.text_color") } else { t!("text.insert.outline_color") };
            ui.colored_label(theme::colors().muted, label);
            let button = swatch(ui, dialog.colors[index], 28.0, false, Sense::click());
            button.widget_info(|| WidgetInfo::labeled(Role::ColorWell, true, name));
            Popup::from_toggle_button_response(&button)
                .frame(theme::floating(12, 12))
                .close_behavior(PopupCloseBehavior::CloseOnClickOutside)
                .show(|ui| {
                    ui.set_width(236.0);
                    dialog.pickers[index].square_ui(ui, &mut dialog.colors[index]);
                });
            ui.add_space(12.0);
        }
    });
}

/// How it looks, or why it does not.
fn preview(ui: &mut Ui, dialog: &TextDialog) {
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), PREVIEW), Sense::hover());
    let painter = ui.painter().with_clip_rect(rect.intersect(ui.clip_rect()));
    painter.rect_filled(rect, theme::RADIUS, theme::colors().canvas);
    let says = match (&dialog.made, &dialog.picture) {
        (Ok(image), Some(picture)) => {
            let size = vec2(image.width() as f32, image.height() as f32);
            let room = rect.size() - Vec2::splat(16.0);
            let scale = (room.x / size.x).min(room.y / size.y).min(LARGEST);
            // Whole numbers, so that all pixels are equally large.
            let scale = if scale > 1.0 { scale.floor() } else { scale };
            let place = Rect::from_center_size(rect.center(), size * scale);
            checker(&painter, place, 6.0);
            let whole = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
            painter.image(picture.id(), place, whole, Color32::WHITE);
            t!("text.insert.preview_width_height_px", width = image.width(), height = image.height())
        }
        (missing, _) => {
            let text = match missing {
                Err(Missing::Room) => t!("text.insert.this_is_too_large_use_a_smaller"),
                _ if dialog.text.trim().is_empty() => "",
                _ => t!("text.insert.this_font_has_no_pictures_of_these"),
            };
            let font = egui::TextStyle::Body.resolve(ui.style());
            painter.text(rect.center(), egui::Align2::CENTER_CENTER, text, font, theme::colors().muted);
            text.to_owned()
        }
    };
    response.widget_info(|| WidgetInfo::labeled(Role::Label, true, &says));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pictures_are_as_large_as_the_text() {
        let mut fonts = Fonts::default();
        let settings = TextSettings::default();
        let colors = [[200, 30, 40, 255], [10, 20, 30, 255]];
        let mut image = |settings: &TextSettings, text: &str| settings.image(&mut fonts, text, colors);
        let one = image(&settings, "l").unwrap();
        assert!(one.pixels().iter().all(|pixel| *pixel == colors[0]), "a straight line");
        // Space around it does not count.
        assert_eq!(image(&settings, "  l\n").unwrap(), one);
        let around = image(&TextSettings { parts: Parts::Both, ..settings.clone() }, "l").unwrap();
        assert_eq!((around.width(), around.height()), (one.width() + 2, one.height() + 2));
        assert!(around.pixels().contains(&colors[1]));

        assert_eq!(image(&settings, ""), Err(Missing::Letters));
        assert_eq!(image(&settings, " \n "), Err(Missing::Letters));
        let large = TextSettings { size: 256, ..settings.clone() };
        assert_eq!(image(&large, &"W".repeat(MOST)), Err(Missing::Room));
        assert_eq!(image(&large, &"\n".repeat(MOST)), Err(Missing::Room));
    }
}
