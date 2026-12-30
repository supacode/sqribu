//! The dialog for what belongs to the sprite as a whole.

use eframe::egui::{Grid, ScrollArea, Sense, Ui, Vec2};
use sprite_core::{ColorMode, MAX_INDEXED, SpriteProperties, TRANSPARENT};

use super::{
    App, Dialog, color_profiles::ProfileChoice, dialog_buttons, enter_pressed,
    pixel_shapes::{HINT, ShapeChoice, shape_fields},
    theme,
    user_data::{Notes, Subject, named},
};
use crate::widgets::swatch;

/// How tall the list of custom properties gets before it scrolls.
const LIST_HEIGHT: f32 = 148.0;

/// Colors in a row, and how much of the list shows before it scrolls. That a row is
/// cut off shows that there are more.
const COLUMNS: usize = 16;
const COLORS_HEIGHT: f32 = 60.0;

pub(super) struct SpriteDialog {
    transparent: Option<u8>,
    pixels: ShapeChoice,
    profile: ProfileChoice,
    notes: Notes,
}

impl App {
    pub(super) fn edit_sprite_properties(&mut self) {
        self.project.playback = None;
        let SpriteProperties { user_data, transparent, pixel_shape } = self.project.doc.sprite().properties();
        let profile = ProfileChoice::of(self.project.doc.sprite().color_profile());
        let dialog = SpriteDialog { transparent, pixels: ShapeChoice::of(pixel_shape), profile, notes: Notes::new(user_data) };
        self.dialog = Some(Dialog::Sprite(Box::new(dialog)));
    }

    pub(super) fn sprite_properties_dialog(&mut self, ui: &mut Ui, dialog: &mut SpriteDialog) -> bool {
        let enter = enter_pressed(ui.ctx());
        ui.heading(t!("sprite_properties.title"));
        ui.add_space(8.0);
        self.sprite_facts(ui);
        ui.add_space(8.0);
        if let Some(index) = &mut dialog.transparent {
            self.transparent_color(ui, index);
            ui.add_space(8.0);
        }
        self.color_profile_row(ui, &mut dialog.profile);
        ui.add_space(8.0);
        ui.colored_label(theme::colors().muted, t!("sprite_properties.pixels")).on_hover_text(t!(HINT));
        shape_fields(ui, &mut dialog.pixels);
        ui.add_space(8.0);
        let enter = self.notes_fields(ui, &mut dialog.notes, Subject::Sprite, LIST_HEIGHT) && enter;

        let (confirm, cancel) = dialog_buttons(ui, t!("common.apply"), enter);
        if confirm
            && let Some(user_data) = dialog.notes.data()
        {
            let new = SpriteProperties { user_data, transparent: dialog.transparent, pixel_shape: dialog.pixels.shape() };
            if new.transparent != self.project.doc.sprite().properties().transparent {
                self.palette_moved();
            }
            self.project.doc.set_sprite_properties(new);
            return true;
        }
        cancel
    }

    /// The palette, to choose the entry that means transparent.
    fn transparent_color(&self, ui: &mut Ui, chosen: &mut u8) {
        ui.colored_label(theme::colors().muted, t!("sprite_properties.transparent_color"))
            .on_hover_text(t!("sprite_properties.transparent_color.hint"));
        let sprite = self.project.doc.sprite();
        let entries: Vec<_> = (0..=u8::MAX).zip(sprite.palette().iter().take(MAX_INDEXED)).collect();
        let list = ScrollArea::vertical().id_salt("transparent").auto_shrink([false, true]);
        list.max_height(COLORS_HEIGHT).show(ui, |ui| {
            ui.spacing_mut().item_spacing = Vec2::splat(4.0);
            let size = 22.0;
            ui.spacing_mut().interact_size.y = size;
            for row in entries.chunks(COLUMNS) {
                ui.horizontal(|ui| {
                    for (index, color) in row {
                        // The one that means it by now shows that as well.
                        let hidden = sprite.is_transparent_index(usize::from(*index));
                        let color = if hidden { TRANSPARENT } else { **color };
                        let response = swatch(ui, color, size, index == chosen, Sense::click());
                        named(ui, &response, t!("sprite_properties.transparent_color.numbered", index = index));
                        if response.clicked() {
                            *chosen = *index;
                        }
                    }
                });
            }
        });
    }

    fn sprite_facts(&self, ui: &mut Ui) {
        let sprite = self.project.doc.sprite();
        let count = |count: usize, one, many| if count == 1 { t!(one).to_owned() } else { t!(many, count = count) };
        let colors = count(sprite.palette().len(), key!("sprite_properties.colors.one"), key!("sprite_properties.colors.many"));
        let layers = count(sprite.layers().len(), key!("sprite_properties.layers.one"), key!("sprite_properties.layers.many"));
        let frames = count(sprite.frames().len(), key!("sprite_properties.frames.one"), key!("sprite_properties.frames.many"));
        let mode = match sprite.color_mode() {
            ColorMode::Rgb => "RGB".into(),
            ColorMode::Gray => t!("sprite_properties.grayscale").into(),
            ColorMode::Indexed { .. } => t!("sprite_properties.indexed", colors = colors),
        };
        let facts = [
            (t!("sprite_properties.size"), format!("{} × {} px", sprite.width(), sprite.height())),
            (t!("sprite_properties.color_mode"), mode),
            (t!("sprite_properties.contents"), format!("{layers}, {frames}")),
        ];
        Grid::new("facts").num_columns(2).min_row_height(0.0).spacing([20.0, 6.0]).show(ui, |ui| {
            ui.spacing_mut().interact_size.y = 0.0;
            for (name, value) in facts {
                ui.colored_label(theme::colors().muted, name);
                ui.label(value);
                ui.end_row();
            }
        });
    }
}
