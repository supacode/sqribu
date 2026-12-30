//! Animation tags: the bars above the frames, and the dialog for editing them.

use eframe::egui::{
    self, Align2, FontId, Rect, Sense, Ui, WidgetInfo, accesskit::Role,
    pos2, vec2,
};
use sprite_core::{Direction, Tag};

use super::{App, Command, Dialog, dialog_buttons, enter_pressed, menu::Menu, theme, user_data::{Notes, Subject}};
use crate::widgets::{color32, trash_button};

pub(super) const ROW: f32 = 18.0;
/// How tall everything in the dialog but the list of properties is, with some
/// space around it.
const DIALOG_HEIGHT: f32 = 580.0;
/// Tags that would need more rows than this share the last one.
const MAX_ROWS: usize = 4;

/// The row each tag goes in, so that they do not cover each other.
fn rows(tags: &[Tag]) -> Vec<usize> {
    let mut placed: Vec<(usize, &Tag)> = Vec::new();
    for tag in tags {
        let free = |row: &usize| {
            let mut others = placed.iter().filter(|(r, _)| r == row);
            others.all(|(_, other)| other.to < tag.from || tag.to < other.from)
        };
        let row = (0..MAX_ROWS - 1).find(free).unwrap_or(MAX_ROWS - 1);
        placed.push((row, tag));
    }
    placed.into_iter().map(|(row, _)| row).collect()
}

impl App {
    /// Height of all tag bars together.
    pub(super) fn tags_height(&self) -> f32 {
        let rows = rows(self.project.doc.sprite().tags());
        rows.into_iter().max().map_or(0.0, |last| (last + 1) as f32 * ROW)
    }

    /// `tile` is the distance from one frame to the next.
    pub(super) fn tag_bars(&mut self, ui: &mut Ui, tile: f32, gap: f32) {
        let tags = self.project.doc.sprite().tags().to_vec();
        if tags.is_empty() {
            return;
        }
        let width = self.project.doc.sprite().frames().len() as f32 * tile - gap;
        let size = vec2(width, self.tags_height());
        let (area, _) = ui.allocate_exact_size(size, Sense::hover());
        for (index, (tag, row)) in tags.iter().zip(rows(&tags)).enumerate() {
            let left = area.left() + tag.from as f32 * tile;
            let right = area.left() + (tag.to + 1) as f32 * tile - gap;
            let top = area.top() + row as f32 * ROW;
            let rect = Rect::from_min_max(pos2(left, top), pos2(right, top + ROW - 3.0));
            let response = ui.interact(rect, ui.scope_id().with(("tag", index)), Sense::click());
            let label = t!("tags.tag_name", name = tag.name);
            response.widget_info(|| WidgetInfo::labeled(Role::Button, true, &label));

            let color = color32(tag.color);
            let strength = if response.hovered() { 1.0 } else { 0.8 };
            ui.painter()
                .rect_filled(rect, 3.0, color.gamma_multiply(strength));
            ui.painter().with_clip_rect(rect.intersect(ui.clip_rect())).text(
                rect.left_center() + vec2(5.0, 0.0),
                Align2::LEFT_CENTER,
                &tag.name,
                FontId::proportional(11.0),
                theme::INK,
            );
            let mut hint = t!("tags.name_frames_first_last_direction", name = tag.name, first = self.frame_number(tag.from), last = self.frame_number(tag.to), direction = tag.direction.name().to_lowercase());
            if !tag.text.is_empty() {
                hint += &format!("\n{}", tag.text);
            }
            if response.clicked() {
                self.command = Some(Command::EditTag(index));
            }
            self.context_menu(&response, |app, menu| app.tag_menu(menu, index));
            response.on_hover_text(hint);
        }
    }

    pub(super) fn edit_tag(&mut self, index: usize) {
        self.project.playback = None;
        self.show_tag(Some(index), self.project.doc.sprite().tags()[index].clone());
    }

    pub(super) fn new_tag(&mut self) {
        self.project.playback = None;
        self.show_timeline(true);
        let frames = self.selected_frames();
        let tag = self.project.doc.suggest_tag();
        let (from, to) = (frames.first().copied(), frames.last().copied());
        self.show_tag(None, Tag { from: from.unwrap_or(tag.from), to: to.unwrap_or(tag.to), ..tag });
    }

    fn show_tag(&mut self, index: Option<usize>, tag: Tag) {
        let notes = Box::new(Notes::new(tag.user_data()));
        self.dialog = Some(Dialog::Tag { index, tag, notes });
    }

    pub(super) fn tag_dialog(
        &mut self,
        ui: &mut Ui,
        index: Option<usize>,
        tag: &mut Tag,
        notes: &mut Notes,
    ) -> bool {
        let enter = enter_pressed(ui.ctx());
        let mut removed = false;
        ui.horizontal(|ui| {
            ui.heading(if index.is_some() { t!("tags.edit_tag") } else { t!("tags.new_tag") });
            if let Some(index) = index
                && trash_button(ui, t!("tags.delete_tag"), true)
            {
                self.project.doc.remove_tag(index);
                removed = true;
            }
        });
        ui.add_space(8.0);
        let muted = |ui: &mut Ui, text: &str| ui.colored_label(theme::colors().muted, text).id;

        let label = muted(ui, t!("tags.name"));
        let name = egui::TextEdit::singleline(&mut tag.name)
            .char_limit(200)
            .desired_width(f32::INFINITY);
        ui.add(name).labelled_by(label);
        ui.add_space(4.0);

        let gap = 12.0;
        let column = (ui.available_width() - gap) / 2.0;
        let count = self.project.doc.sprite().frames().len();
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            // With the numbers that the frames have.
            let numbers = self.timeline_settings;
            let (mut from, mut to) = (numbers.number(tag.from), numbers.number(tag.to));
            for (label, value) in [(t!("tags.from_frame"), &mut from), (t!("tags.to_frame"), &mut to)] {
                ui.vertical(|ui| {
                    ui.set_width(column);
                    let label = muted(ui, label);
                    let field = egui::DragValue::new(value).range(numbers.number(0)..=numbers.number(count - 1)).speed(0.1);
                    let size = vec2(column, 32.0);
                    ui.add_sized(size, field).labelled_by(label);
                });
            }
            // The end that was changed pushes the other along.
            if numbers.frame(from) != tag.from {
                to = to.max(from);
            }
            (tag.from, tag.to) = (numbers.frame(from.min(to)), numbers.frame(to));
        });
        ui.add_space(4.0);

        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            ui.vertical(|ui| {
                ui.set_width(column);
                let label = muted(ui, t!("tags.direction"));
                let mut menu = Menu::default();
                for (index, direction) in Direction::ALL.into_iter().enumerate() {
                    menu.choice(direction.name(), direction == tag.direction, index);
                }
                if let Some(chosen) = self.drop_down(ui, "direction", column, label, menu) {
                    tag.direction = Direction::ALL[chosen];
                }
            });
            ui.vertical(|ui| {
                ui.set_width(column);
                let label = muted(ui, t!("tags.repeat"));
                let field = egui::DragValue::new(&mut tag.repeat)
                    .speed(0.1)
                    .custom_formatter(|n, _| match n {
                        0.0 => t!("tags.forever").into(),
                        n => format!("{n} ×"),
                    });
                ui.add_sized(vec2(column, 28.0), field)
                    .labelled_by(label)
                    .on_hover_text(t!("tags.how_often_it_plays_as_part_of"));
            });
        });
        ui.add_space(8.0);

        let list_height = (ui.ctx().content_rect().height() - DIALOG_HEIGHT).clamp(60.0, 212.0);
        let enter = self.notes_fields(ui, notes, Subject::Tag, list_height) && enter;

        let action = if index.is_some() { t!("common.apply") } else { t!("common.create") };
        let (confirm, cancel) = dialog_buttons(ui, action, enter && !removed);
        let data = notes.data();
        let confirm = confirm && data.is_some() && !removed;
        if confirm {
            data.into_iter().for_each(|data| tag.set_user_data(data));
            tag.name = tag.name.trim().to_owned();
            match index {
                Some(index) => self.project.doc.set_tag(index, tag.clone()),
                None => self.project.doc.add_tag(tag.clone()),
            }
        }
        confirm || cancel || removed
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn overlapping_tags_get_their_own_rows() {
        let tag = |from, to| Tag {
            name: String::new(),
            from,
            to,
            direction: Direction::Forward,
            repeat: 0,
            color: [0; 4],
            text: String::new(),
            properties: Vec::new(),
            extensions: Default::default(),
            key: Default::default(),
        };
        let tags = [tag(0, 3), tag(4, 5), tag(3, 4), tag(6, 6), tag(0, 9)];
        assert_eq!(rows(&tags), [0, 0, 1, 0, 2]);
    }
}
