//! Playing the animation, and going to a frame by its number.

use std::time::Duration;

use eframe::egui::{
    self, Context, Ui,
    text::{CCursor, CCursorRange},
};
use serde::{Deserialize, Serialize};
use sprite_core::{Direction, Playing, Sprite};

use super::{App, Command, Dialog, dialog_buttons, enter_pressed, menu::Menu, theme, timeline_settings::TimelineSettings};

/// How fast it can play, in percent.
pub(super) const SPEEDS: [u16; 6] = [25, 50, 100, 150, 200, 300];

/// How to play, in a form that is kept between runs.
#[derive(Clone, Copy, Serialize, Deserialize)]
pub(super) struct PlaybackSettings {
    /// In percent.
    pub(super) speed: u16,
    /// Whether to go through all frames, as if there were no tags.
    pub(super) all_frames: bool,
    /// Whether tags inside play in their own direction, and as often as they
    /// say.
    pub(super) inner_tags: bool,
    /// Whether stopping goes back to where it was started.
    pub(super) returns: bool,
}

impl Default for PlaybackSettings {
    fn default() -> Self {
        Self { speed: 100, all_frames: false, inner_tags: true, returns: false }
    }
}

/// Something that plays, on the canvas or in the preview.
pub(super) struct Playback {
    /// When the current frame came up.
    since: f64,
    playing: Playing,
    /// Whether it stops at the end.
    once: bool,
    /// The frame it was started from.
    started: usize,
}

impl Playback {
    /// Plays from the beginning if only `once`, or else from a frame. Returns the
    /// first one to show, too.
    pub(super) fn new(mut playing: Playing, once: bool, frame: usize, ctx: &Context) -> (Self, usize) {
        let first = if once {
            playing.start()
        } else {
            playing.start_at(frame);
            frame
        };
        (Self { since: ctx.input(|i| i.time), playing, once, started: frame }, first)
    }

    /// Goes on from the frame that shows to the one that should be showing by now.
    /// Also returns the seconds until the next one, unless this is the end.
    pub(super) fn advance(&mut self, sprite: &Sprite, mut frame: usize, speed: u16, ctx: &Context) -> (usize, Option<f64>) {
        let now = ctx.input(|i| i.time);
        let speed = f64::from(speed.max(1)) / 100.0;
        let seconds = |frame: usize| f64::from(sprite.frames()[frame].duration_ms.max(1)) / 1000.0 / speed;
        // After a long stall, carry on instead of racing to catch up. Frames may
        // be that long themselves.
        if now - self.since > seconds(frame) + 2.0 {
            self.since = now - seconds(frame);
        }
        while now - self.since >= seconds(frame) {
            let Some(next) = self.playing.next_frame(sprite, frame) else {
                return (frame, None);
            };
            self.since += seconds(frame);
            frame = next;
        }
        (frame, Some((self.since + seconds(frame) - now).max(0.0)))
    }
}

/// The frame to go to.
pub(super) struct FrameField {
    /// Its number, or the name of a tag.
    text: String,
    /// Whether to type there next, over what there is.
    focus: bool,
}

pub(super) fn speed_label(percent: u16) -> &'static str {
    match percent {
        25 => t!("playback.speed.quarter"),
        50 => t!("playback.speed.half"),
        150 => t!("playback.speed.one_and_a_half"),
        200 => t!("playback.speed.double"),
        300 => t!("playback.speed.triple"),
        _ => t!("playback.speed.normal"),
    }
}

impl App {
    /// Plays the tag around the active frame, or everything. Stops if it is
    /// playing already.
    pub(super) fn toggle_playback(&mut self, ctx: &Context, once: bool) {
        if self.is_playing() {
            self.stop_playback();
            return;
        }
        if self.project.doc.sprite().frames().len() < 2 {
            return;
        }
        let started = self.project.doc.active_frame();
        let (playback, first) = Playback::new(self.playing(&self.playback, once), once, started, ctx);
        self.show_played(first);
        self.project.playback = Some(playback);
    }

    /// What there is to play from the active frame, with the settings.
    pub(super) fn playing(&self, settings: &PlaybackSettings, once: bool) -> Playing {
        let inner_tags = settings.inner_tags && !settings.all_frames;
        let sprite = self.project.doc.sprite();
        if let Some(section) = self.looped_section() {
            return Playing::section(sprite, section, inner_tags, !once);
        }
        let tag = sprite.looped_tag(self.project.doc.active_frame(), inner_tags);
        let tag = tag.filter(|_| !settings.all_frames);
        let direction = tag.map_or(Direction::Forward, |tag| sprite.tags()[tag].direction);
        Playing::new(sprite, tag, direction, inner_tags, !once)
    }

    fn stop_playback(&mut self) {
        if let Some(playback) = self.project.playback.take()
            && self.playback.returns
        {
            self.show_played(playback.started);
        }
    }

    fn show_played(&mut self, frame: usize) {
        if frame != self.project.doc.active_frame() {
            self.project.doc.select_frame(frame);
            self.project.scroll_to_frame = true;
        }
    }

    /// Steps to the frame that should be showing by now.
    pub(super) fn advance_playback(&mut self, ctx: &Context) {
        let sprite = self.project.doc.sprite();
        let Some(playback) = &mut self.project.playback else {
            return;
        };
        if sprite.frames().len() < 2 {
            self.project.playback = None;
            return;
        }
        let speed = self.playback.speed;
        let (frame, wait) = playback.advance(sprite, self.project.doc.active_frame(), speed, ctx);
        self.show_played(frame);
        match wait {
            Some(wait) => ctx.request_repaint_after(Duration::from_secs_f64(wait)),
            None => self.stop_playback(),
        }
    }

    /// Changes one of the settings, also for what is playing now.
    pub(super) fn set_up_playback(&mut self, command: Command) {
        let settings = &mut self.playback;
        match command {
            Command::PlaybackSpeed(percent) => settings.speed = percent,
            Command::ToggleReturnOnStop => settings.returns = !settings.returns,
            Command::TogglePlayAllFrames => settings.all_frames = !settings.all_frames,
            Command::TogglePlayInnerTags => settings.inner_tags = !settings.inner_tags,
            _ => {}
        }
        if matches!(command, Command::TogglePlayAllFrames | Command::TogglePlayInnerTags) {
            self.replan_playback();
        }
    }

    /// Has what plays now go on with other frames.
    pub(super) fn replan_playback(&mut self) {
        if let Some(once) = self.project.playback.as_ref().map(|playback| playback.once)
        {
            let mut playing = self.playing(&self.playback, once);
            playing.start_at(self.project.doc.active_frame());
            if let Some(playback) = &mut self.project.playback {
                playback.playing = playing;
            }
        }
    }

    pub(super) fn playback_menu(&self, menu: &mut Menu) {
        self.play_item(menu);
        self.item(menu, Command::PlayOnce);
        let label = if self.would_stop_loop() { t!("playback.stop_looping") } else { Command::LoopFrames.label() };
        self.item_as(menu, label, Command::LoopFrames);
        menu.separator();
        for percent in SPEEDS {
            self.check_item(menu, percent == self.playback.speed, Command::PlaybackSpeed(percent));
        }
        menu.separator();
        self.check_item(menu, self.playback.all_frames, Command::TogglePlayAllFrames);
        self.check_item(menu, self.playback.inner_tags, Command::TogglePlayInnerTags);
        menu.separator();
        self.check_item(menu, self.playback.returns, Command::ToggleReturnOnStop);
    }

    pub(super) fn ask_for_frame(&mut self) {
        self.project.playback = None;
        let text = self.frame_number(self.project.doc.active_frame()).to_string();
        self.dialog = Some(Dialog::GoToFrame(FrameField { text, focus: true }));
    }

    pub(super) fn go_to_frame_dialog(&mut self, ui: &mut Ui, about: &mut FrameField) -> bool {
        let enter = enter_pressed(ui.ctx());
        let sprite = self.project.doc.sprite();
        ui.heading(t!("playback.go_to_frame.title"));
        ui.add_space(8.0);
        let tagged = !sprite.tags().is_empty();
        let label = if tagged { t!("playback.go_to_frame.hint") } else { t!("playback.go_to_frame.number") };
        let label = ui.colored_label(theme::colors().muted, label).id;
        let id = ui.scope_id().with("frame to go to");
        let field = egui::TextEdit::singleline(&mut about.text).id(id).char_limit(200).desired_width(f32::INFINITY);
        let mut output = field.show(ui);
        let response = output.response.response.labelled_by(label);
        if std::mem::take(&mut about.focus) {
            response.request_focus();
            let all = CCursorRange::two(CCursor::new(0), CCursor::new(about.text.chars().count()));
            output.state.cursor.set_char_range(Some(all));
            output.state.store(ui.ctx(), id);
        }
        let found = find_frame(sprite, &about.text, self.timeline_settings);
        ui.add_space(4.0);
        let count = sprite.frames().len();
        let note = match found {
            Some(frame) => t!("playback.position", frame = self.frame_number(frame), last = self.frame_number(count - 1)),
            None if tagged => t!("playback.frames_and_no_such_tag", count = count),
            None => t!("playback.frame_count", count = count),
        };
        ui.colored_label(theme::colors().muted, note);
        ui.add_space(12.0);
        let (go, cancel) = dialog_buttons(ui, t!("playback.go_to_frame.button"), enter);
        match found {
            Some(frame) if go => self.go_to_frame(frame),
            _ => about.focus = go,
        }
        go && found.is_some() || cancel
    }
}

/// The frame that is meant by its number, or by the name of a tag or a part of
/// it. Numbers that are too high mean the last one.
fn find_frame(sprite: &Sprite, text: &str, numbers: TimelineSettings) -> Option<usize> {
    let text = text.trim().to_lowercase();
    if text.is_empty() {
        return None;
    }
    if let Ok(number) = text.parse::<usize>() {
        return Some(numbers.frame(number).min(sprite.frames().len() - 1));
    }
    let named = |fits: &dyn Fn(&str) -> bool| {
        sprite.tags().iter().find(|tag| fits(&tag.name.to_lowercase())).map(|tag| tag.from)
    };
    named(&|name| name == text).or_else(|| named(&|name| name.contains(&text)))
}
