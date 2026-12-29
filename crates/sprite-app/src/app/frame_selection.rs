//! Several frames selected together in the timeline.

use eframe::egui::{self, CursorIcon, Key, PointerButton, Pos2, Rect, Response, Stroke, Ui, pos2, vec2};
use sprite_core::CelRange;

use super::{App, Reorder, cels::scroll_along, theme};

/// Several frames that were selected together. It ends as soon as another frame
/// becomes active in any other way.
pub(super) struct FrameSelection {
    /// In order.
    frames: Vec<usize>,
    /// Where it started, for extending it.
    from: usize,
    active: usize,
    /// How many frames there were. With more or less, these are others.
    count: usize,
}

/// Where the frames are on screen.
pub(super) struct Strip {
    /// The left edge of the first one, scrolled along.
    pub(super) left: f32,
    /// The distance from one to the next, and how much of that is a gap.
    pub(super) pitch: f32,
    pub(super) gap: f32,
    /// The part of the screen that shows them.
    pub(super) shown: Rect,
}

impl Strip {
    fn closest(&self, pos: Pos2, count: usize) -> usize {
        (((pos.x - self.left) / self.pitch).max(0.0) as usize).min(count - 1)
    }

    /// The closest place in between two frames, by the one after it.
    fn between(&self, pos: Pos2, count: usize) -> usize {
        (((pos.x - self.left) / self.pitch).round().max(0.0) as usize).min(count)
    }
}

impl App {
    fn frame_selection(&self) -> Option<&FrameSelection> {
        let doc = &self.project.doc;
        self.project.frames.as_ref().filter(|selection| {
            selection.active == doc.active_frame() && selection.count == doc.sprite().frames().len()
        })
    }

    /// Whether whole frames are selected, and more than one.
    pub(super) fn has_several_frames(&self) -> bool {
        self.frame_selection().is_some()
    }

    /// The frames that commands are for, in order: those selected together, those
    /// of the selected cels, or the active one.
    pub fn selected_frames(&self) -> Vec<usize> {
        match self.frame_selection() {
            Some(selection) => selection.frames.clone(),
            None => self.selected_cels().frames().collect(),
        }
    }

    /// Whether a frame is selected as a whole.
    pub(super) fn is_frame_selected(&self, frame: usize) -> bool {
        match self.frame_selection() {
            Some(selection) => selection.frames.binary_search(&frame).is_ok(),
            None => frame == self.project.doc.active_frame(),
        }
    }

    /// All cels of several selected frames, if there is nothing in between.
    pub(super) fn cels_of_frames(&self) -> Option<CelRange> {
        let frames = &self.frame_selection()?.frames;
        let (first, last) = (*frames.first()?, *frames.last()?);
        let layers = self.project.doc.sprite().layers().len();
        (last - first + 1 == frames.len()).then(|| CelRange::between((0, first), (layers - 1, last)))
    }

    /// Selects frames, one of which becomes active.
    pub(super) fn select_frames(&mut self, mut frames: Vec<usize>, from: usize, active: usize) {
        self.project.playback = None;
        self.project.doc.commit();
        self.project.doc.select_frame(active);
        self.project.cels = None;
        self.project.layers = None;
        frames.sort_unstable();
        let count = self.project.doc.sprite().frames().len();
        self.project.frames =
            (frames.len() > 1).then_some(FrameSelection { frames, from, active, count });
    }

    /// Selects what came out of changing the selected frames.
    pub(super) fn keep_frames(&mut self, frames: Vec<usize>) {
        let active = self.project.doc.active_frame();
        self.select_frames(frames, active, active);
        self.project.scroll_to_frame = true;
    }

    /// Forgets several frames once they are not selected any more, or they would
    /// be again when going back to the active one of them.
    pub(super) fn tidy_frame_selection(&mut self) {
        if self.frame_selection().is_none() {
            self.project.frames = None;
        }
    }

    /// Selects frames by pressing and clicking on the tile of one of them. Dragging
    /// moves what is selected, or selects several when it starts on a `number`.
    pub(super) fn click_frame(&mut self, ui: &Ui, response: &Response, frame: usize, number: Rect) {
        let (pressed, modifiers) = ui.input(|i| (i.pointer.primary_pressed(), i.modifiers));
        if response.secondary_clicked() && !self.is_frame_selected(frame) {
            self.select_frames(vec![frame], frame, frame);
        }
        if !response.is_pointer_button_down_on() || !pressed || self.reorder.is_some() {
            return;
        }
        let active = self.project.doc.active_frame();
        let on_number = response.interact_pointer_pos().is_some_and(|pos| number.contains(pos));
        if modifiers.shift {
            let from = self.frame_selection().map_or(active, |selection| selection.from);
            self.select_frames((from.min(frame)..=from.max(frame)).collect(), from, frame);
            self.reorder = Some(Reorder::Frames { from });
        } else if modifiers.command {
            let mut frames = self.selected_frames();
            if !frames.contains(&frame) {
                frames.push(frame);
                self.select_frames(frames, frame, frame);
            } else if frames.len() > 1 {
                frames.retain(|other| *other != frame);
                let closest = frames.iter().copied().min_by_key(|other| other.abs_diff(frame));
                let active = if active == frame { closest.unwrap_or(active) } else { active };
                self.select_frames(frames, active, active);
            }
        } else if self.has_several_frames() && self.is_frame_selected(frame) && !on_number {
            self.reorder = Some(Reorder::MoveFrames { grabbed: frame, moved: false });
        } else {
            self.select_frames(vec![frame], frame, frame);
            if on_number {
                self.reorder = Some(Reorder::Frames { from: frame });
            }
        }
    }

    /// While something is being dragged over the frames, selects or moves them.
    pub(super) fn drag_frames(&mut self, ui: &Ui, strip: &Strip) {
        let Some(pos) = ui.input(|i| i.pointer.interact_pos()) else {
            return;
        };
        let count = self.project.doc.sprite().frames().len();
        match self.reorder {
            // Keeps the frame under the pointer.
            Some(Reorder::Frame) => self.project.doc.move_frame(strip.closest(pos, count)),
            Some(Reorder::Frames { from }) => {
                let to = strip.closest(pos, count);
                if to != self.project.doc.active_frame() {
                    self.select_frames((from.min(to)..=from.max(to)).collect(), from, to);
                }
                scroll_along(ui, strip.shown.with_min_y(f32::NEG_INFINITY).with_max_y(f32::INFINITY));
            }
            Some(Reorder::MoveFrames { grabbed, moved }) => self.move_frames(ui, strip, pos, grabbed, moved),
            _ => {}
        }
    }

    /// Shows where the selected frames would go, and lets go of them there.
    fn move_frames(&mut self, ui: &Ui, strip: &Strip, pos: Pos2, grabbed: usize, moved: bool) {
        let (down, copy, escape) = ui.input(|i| {
            let modifiers = i.modifiers;
            let copy = modifiers.alt || modifiers.command || modifiers.ctrl;
            (i.pointer.button_down(PointerButton::Primary), copy, i.key_pressed(Key::Escape))
        });
        if escape {
            self.reorder = None;
            return;
        }
        let count = self.project.doc.sprite().frames().len();
        let moved = moved || strip.closest(pos, count) != grabbed;
        self.reorder = Some(Reorder::MoveFrames { grabbed, moved });
        let frames = self.selected_frames();
        let before = strip.between(pos, count);
        let possible = !copy || self.project.doc.can_duplicate_frames(&frames);
        if !down {
            self.reorder = None;
            if !moved {
                // That was a click.
                self.select_frames(vec![grabbed], grabbed, grabbed);
            } else if possible {
                self.project.playback = None;
                let doc = &mut self.project.doc;
                let frames = if copy { doc.copy_frames(&frames, before) } else { doc.move_frames(&frames, before) };
                self.keep_frames(frames);
            }
            return;
        }
        if !moved {
            return;
        }
        scroll_along(ui, strip.shown.with_min_y(f32::NEG_INFINITY).with_max_y(f32::INFINITY));
        ui.set_cursor_icon(match (possible, copy) {
            (false, _) => CursorIcon::NoDrop,
            (true, true) => CursorIcon::Copy,
            (true, false) => CursorIcon::Grabbing,
        });
        let x = strip.left + before as f32 * strip.pitch - strip.gap / 2.0;
        // Next to the first one there is no gap.
        let x = x.max(strip.shown.left() + 1.0);
        let line = egui::Rangef::new(strip.shown.top(), strip.shown.bottom());
        ui.painter().vline(x, line, Stroke::new(2.0, theme::ACCENT_HOVER));
    }
}

/// Marks the number of a frame that is one of several selected.
pub(super) fn paint_selected_number(ui: &Ui, number: Rect) {
    let rect = Rect::from_center_size(pos2(number.center().x, number.center().y + 1.0), vec2(number.width(), 13.0));
    ui.painter().rect_filled(rect, 4.0, theme::ACCENT.gamma_multiply(0.45));
}
