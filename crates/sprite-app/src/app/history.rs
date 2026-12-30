//! The list of undo steps, and what they are called.

use eframe::egui::{
    self, Align, Align2, Id, Rect, Sense, Ui, WidgetInfo, accesskit::Role, pos2, vec2,
};
use egui_phosphor::regular as icon;

use super::{App, Command, Drag, Section, branches::Lines, menu::{Entry, Menu}, theme};
use crate::widgets::paint_icon;

const ROW: f32 = 26.0;

impl App {
    /// Undo steps from now on are named after a command, unless they have a name
    /// of their own.
    pub(super) fn name_steps_after(&mut self, command: Command) {
        if !command.is_instant() {
            self.project.doc.set_step_name(command.label().trim_end_matches('…'));
        }
    }

    /// The same for what is being dragged on the canvas.
    pub(super) fn name_steps_after_drag(&mut self) {
        let name = match self.drag {
            Some(Drag::Move(_) | Drag::Artwork(_)) => t!("history.move"),
            Some(Drag::Handle(_)) => t!("history.transform"),
            _ => self.tool.name(),
        };
        self.project.doc.set_step_name(name);
    }

    /// Forgets the name of a command or a drag that is over. Dialogs still belong
    /// to the command that has opened them.
    pub(super) fn settle_step_name(&mut self) {
        if self.dialog.is_none() && self.drag.is_none() {
            let going_on = self.project.typing.is_some() || self.project.corners.is_some();
            self.project.doc.set_step_name(if going_on { self.tool.name() } else { "" });
        }
    }

    pub(super) fn history_item(&self, menu: &mut Menu) {
        let command = Command::ToggleSection(Section::History);
        let checked = Some(self.layout.is_open(Section::History));
        let label = t!("history.undo_history");
        menu.add(Entry { checked, ..Entry::new(command.icon(), label, true, command) });
    }

    /// A row for the start and one for each step. The ones below the current
    /// one can be redone, or are on other branches. Lines show that if there are any.
    pub(super) fn history_section(&mut self, ui: &mut Ui) {
        ui.spacing_mut().item_spacing.y = 0.0;
        let doc = &self.project.doc;
        let (current, count) = (doc.current_step(), doc.step_count() + 1);
        // A new sprite is nowhere yet.
        let saved = doc.saved_step().filter(|_| self.project.file().is_some());
        let (_, area) = ui.allocate_space(vec2(ui.available_width(), ROW * count as f32));
        let row_at = |step: usize| {
            let corner = area.min + vec2(0.0, ROW * step as f32);
            Rect::from_min_size(corner, vec2(area.width(), ROW))
        };
        // The current one comes into view whenever that is another.
        let now = (self.project.id(), current, count);
        let known = ui.data_mut(|data| data.get_temp_mut_or_default::<Option<(u64, usize, usize)>>(Id::unique("shown step")).replace(now));
        let clip = ui.clip_rect();
        if known != Some(now) && !clip.y_range().contains(row_at(current).center().y) {
            ui.scroll_to_rect(row_at(current), Some(Align::Center));
        }

        let first = ((clip.top() - area.top()) / ROW).floor().max(0.0) as usize;
        let end = ((clip.bottom() - area.top()) / ROW).ceil().max(0.0) as usize;
        let shown = end.min(count).saturating_sub(first);
        let branches = doc.branches();
        let lines = branches.as_ref().map(Lines::new);
        let indent = lines.as_ref().map_or(8.0, |lines| lines.width() + 10.0);
        let mut clicked = None;
        let names = std::iter::once(t!("history.start")).chain(doc.steps());
        for (step, name) in names.enumerate().skip(first).take(shown) {
            let rect = row_at(step);
            let response = ui.interact(rect.shrink2(vec2(0.0, 1.0)), ui.scope_id().with(("step", step)), Sense::click());
            let on = step == current;
            let aside = branches.as_ref().is_some_and(|branches| !branches.way[step]);
            let mut label = if saved == Some(step) { t!("history.name_saved", name = name) } else { name.to_owned() };
            if aside {
                label += t!("history.on_another_branch");
            }
            response.widget_info(|| WidgetInfo::selected(Role::Button, true, on, &label));
            if on || response.hovered() || response.has_focus() {
                let fill = if on { theme::colors().hover } else { theme::colors().raised };
                ui.painter().rect_filled(response.rect, theme::RADIUS, fill);
            }
            let color = if step > current || aside { theme::colors().muted } else { theme::colors().text };
            let mut right = rect.right() - 8.0;
            if saved == Some(step) {
                let mark = Rect::from_center_size(pos2(right - 8.0, rect.center().y), vec2(16.0, 16.0));
                paint_icon(ui.painter(), mark, icon::FLOPPY_DISK, 14.0, theme::colors().muted);
                right = mark.left() - 4.0;
            }
            let left = rect.left_center() + vec2(indent, 0.0);
            let room = Rect::from_x_y_ranges(left.x..=right, rect.y_range());
            let text = ui.painter().with_clip_rect(room.intersect(clip));
            text.text(left, Align2::LEFT_CENTER, name, egui::TextStyle::Body.resolve(ui.style()), color);
            if response.clicked() {
                clicked = Some(step);
            }
            if saved == Some(step) {
                response.on_hover_text(t!("history.this_is_what_the_file_has"));
            }
        }
        if let Some(lines) = lines {
            lines.paint(ui, area.min + vec2(4.0, 0.0), ROW, first.min(end.min(count))..end.min(count), current);
        }
        if let Some(step) = clicked.filter(|step| *step != current) {
            self.command = Some(Command::GoToStep(step));
        }
    }
}
