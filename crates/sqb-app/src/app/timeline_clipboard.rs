//! Copying and pasting cels, whole frames and layers, also between sprites.

use eframe::egui;
use egui_phosphor::regular as icon;
use sqb_core::{Clip, Excerpt, Inserted};

use super::{App, Command, menu::Menu, theme};

/// What is copied as a whole.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    Cels,
    Frames,
    Layers,
}

/// Parts of the timeline and the layer list on the clipboard.
#[derive(Default)]
pub(super) struct TimelineClipboard {
    /// What was clicked last, if that was one of these. The keys to copy are for
    /// it then.
    keys: Option<Part>,
    copied: Option<Excerpt>,
}

impl TimelineClipboard {
    /// Something else was copied since.
    pub(super) fn forget_copied(&mut self) {
        self.copied = None;
    }

    pub(super) fn has_copied(&self) -> bool {
        self.copied.is_some()
    }
}

impl App {
    /// The keys are for what was clicked in the timeline or layer list until
    /// something else is. Comes before those are shown, as they say it again.
    pub(super) fn follow_timeline_keys(&mut self, ctx: &egui::Context, popup_open: bool) {
        let pressed = ctx.input(|i| i.pointer.any_pressed().then(|| i.pointer.interact_pos()).flatten());
        // The bar at the top has the menus, and buttons to undo.
        if !popup_open && self.dialog.is_none() && pressed.is_some_and(|pos| pos.y > theme::BAR_HEIGHT) {
            self.timeline_clipboard.keys = None;
        }
    }

    /// Has the keys go to a part that is being clicked, with any button.
    pub(super) fn take_timeline_keys(&mut self, ui: &egui::Ui, response: &egui::Response, part: Part) {
        let pressed = ui.input(|i| i.pointer.any_pressed());
        if response.secondary_clicked() || response.contains_pointer() && pressed {
            self.timeline_clipboard.keys = Some(part);
        }
    }

    /// The part that the usual commands to cut and copy are for. Selected
    /// artwork comes first.
    fn part_with_keys(&self) -> Option<Part> {
        self.timeline_clipboard.keys.filter(|_| self.project.doc.selection().is_none())
    }

    /// The command that one to cut or copy stands for now.
    pub(super) fn as_part_command(&self, command: Command) -> Command {
        let part = self.part_with_keys();
        let wanted = match command {
            Command::Copy => part.map(Command::CopyPart),
            Command::Cut => part.map(Command::CutPart),
            _ => None,
        };
        // The only layer or frame has to stay, but not what is on it.
        wanted.filter(|command| self.can_run(*command)).unwrap_or(command)
    }

    pub(super) fn can_copy_part(&self, part: Part, cut: bool) -> bool {
        let doc = &self.project.doc;
        let cels = self.selected_cels();
        match part {
            Part::Cels if cut => doc.can_change_cels(&cels),
            Part::Cels => cels.layers().any(|layer| !doc.sprite().layers()[layer].is_group()),
            Part::Frames => !cut || doc.can_remove_frames(&self.selected_frames()),
            Part::Layers => !cut || doc.can_remove_layers(&doc.sprite().with_clipped(&self.selected_layers())),
        }
    }

    pub(super) fn copy_part(&mut self, part: Part, cut: bool) {
        self.project.doc.commit();
        let sprite = self.project.doc.sprite();
        let excerpt = match part {
            Part::Cels => Excerpt::of_cels(sprite, &self.selected_cels()),
            Part::Frames => Excerpt::of_frames(sprite, &self.selected_frames()),
            Part::Layers => {
                Excerpt::of_layers(sprite, &self.selected_layers(), self.project.doc.active_frame())
            }
        };
        let Some(excerpt) = excerpt else {
            return;
        };
        // Other programs get a picture, which also tells whether this is still
        // what is on the clipboard.
        self.keep_clip(Clip::from_image(excerpt.picture()));
        self.timeline_clipboard.copied = Some(excerpt);
        self.timeline_clipboard.keys = Some(part);
        if cut {
            self.project.playback = None;
            match part {
                Part::Cels => self.project.doc.clear_cels(&self.selected_cels()),
                Part::Frames => self.delete_frames(),
                Part::Layers => {
                    // What is clipped to them has been copied too.
                    let layers = self.project.doc.sprite().with_clipped(&self.selected_layers());
                    self.project.doc.remove_layers(&layers);
                }
            }
        }
    }

    /// Pastes the part that was copied, if it was one.
    pub(super) fn paste_part(&mut self) -> bool {
        let Some(excerpt) = self.timeline_clipboard.copied.take() else {
            return false;
        };
        self.project.playback = None;
        self.project.last_point = None;
        let before = self.selected_frames().last().map_or(0, |last| last + 1);
        match self.project.doc.insert_excerpt(&excerpt, before) {
            Ok(Inserted::Cels(range)) => {
                self.keep_selected(range);
                self.timeline_clipboard.keys = Some(Part::Cels);
            }
            Ok(Inserted::Frames(frames)) => {
                self.keep_frames(frames);
                self.timeline_clipboard.keys = Some(Part::Frames);
            }
            Ok(Inserted::Layers(layers)) => {
                self.keep_layers(layers);
                self.timeline_clipboard.keys = Some(Part::Layers);
            }
            Err(error) => self.message(error.to_string()),
        }
        self.timeline_clipboard.copied = Some(excerpt);
        self.ctx.request_repaint();
        true
    }

    /// What a command for a part is called, depending on how many are selected.
    pub(super) fn part_label(&self, part: Part, cut: bool) -> &'static str {
        let several = match part {
            Part::Cels => !self.selected_cels().is_single(),
            Part::Frames => self.selected_frames().len() > 1,
            Part::Layers => self.selected_layers().len() > 1,
        };
        match (part, cut, several) {
            (Part::Cels, false, true) => t!("timeline_clipboard.copy_cels"),
            (Part::Frames, false, true) => t!("timeline_clipboard.copy_frames"),
            (Part::Layers, false, true) => t!("timeline_clipboard.copy_layers"),
            (Part::Cels, true, true) => t!("timeline_clipboard.cut_cels"),
            (Part::Frames, true, true) => t!("timeline_clipboard.cut_frames"),
            (Part::Layers, true, true) => t!("timeline_clipboard.cut_layers"),
            (part, cut, false) => if cut { Command::CutPart(part) } else { Command::CopyPart(part) }.label(),
        }
    }

    /// How the usual commands to cut and copy say what they are for now.
    pub(super) fn copy_label(&self, command: Command) -> &'static str {
        match self.as_part_command(command) {
            Command::CopyPart(part) => self.part_label(part, false),
            Command::CutPart(part) => self.part_label(part, true),
            command => command.label(),
        }
    }

    /// A menu to cut and copy some parts, and to paste.
    pub(super) fn part_items(&self, menu: &mut Menu, parts: &[Part]) {
        let mut inner = Menu::default();
        for part in parts {
            for (cut, command) in [(true, Command::CutPart(*part)), (false, Command::CopyPart(*part))] {
                self.item_as(&mut inner, self.part_label(*part, cut), command);
            }
            inner.separator();
        }
        self.item(&mut inner, Command::Paste);
        menu.submenu(icon::CLIPBOARD, t!("timeline_clipboard.copy_and_paste"), inner);
    }
}
