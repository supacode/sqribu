//! The dialog for what belongs to the sprite as a whole.

use eframe::egui::{Grid, Ui};
use sprite_core::SpriteProperties;

use super::{
    App, Dialog, dialog_buttons, enter_pressed, theme,
    user_data::{Notes, Subject},
};

/// How tall the list of custom properties gets before it scrolls.
const LIST_HEIGHT: f32 = 148.0;

pub(super) struct SpriteDialog {
    notes: Notes,
}

impl App {
    pub(super) fn edit_sprite_properties(&mut self) {
        self.project.playback = None;
        let SpriteProperties { user_data } = self.project.doc.sprite().properties();
        self.dialog = Some(Dialog::Sprite(Box::new(SpriteDialog { notes: Notes::new(user_data) })));
    }

    pub(super) fn sprite_properties_dialog(&mut self, ui: &mut Ui, dialog: &mut SpriteDialog) -> bool {
        let enter = enter_pressed(ui.ctx());
        ui.heading("Sprite properties");
        ui.add_space(8.0);
        self.sprite_facts(ui);
        ui.add_space(8.0);
        let enter = self.notes_fields(ui, &mut dialog.notes, Subject::Sprite, LIST_HEIGHT) && enter;

        let (confirm, cancel) = dialog_buttons(ui, "Apply", enter);
        if confirm
            && let Some(user_data) = dialog.notes.data()
        {
            self.project.doc.set_sprite_properties(SpriteProperties { user_data });
            return true;
        }
        cancel
    }

    fn sprite_facts(&self, ui: &mut Ui) {
        let sprite = self.project.doc.sprite();
        let count = |count: usize, thing: &str| match count {
            1 => format!("1 {thing}"),
            _ => format!("{count} {thing}s"),
        };
        let mode = match sprite.is_indexed() {
            true => format!("Indexed, {}", count(sprite.palette().len(), "color")),
            false => "RGB".into(),
        };
        let facts = [
            ("Size", format!("{} × {} px", sprite.width(), sprite.height())),
            ("Color mode", mode),
            ("Contents", format!("{}, {}", count(sprite.layers().len(), "layer"), count(sprite.frames().len(), "frame"))),
        ];
        Grid::new("facts").num_columns(2).spacing([20.0, 6.0]).show(ui, |ui| {
            for (name, value) in facts {
                ui.colored_label(theme::colors().muted, name);
                ui.label(value);
                ui.end_row();
            }
        });
    }
}
