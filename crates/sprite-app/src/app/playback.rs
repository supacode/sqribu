//! Playing the animation.

use std::time::Duration;

use eframe::egui::Context;
use serde::{Deserialize, Serialize};
use sprite_core::{Direction, Playing};

use super::{App, Command, menu::Menu};

/// How fast it can play, in percent.
const SPEEDS: [u16; 6] = [25, 50, 100, 150, 200, 300];

/// How to play, in a form that is kept between runs.
#[derive(Clone, Copy, Serialize, Deserialize)]
pub(super) struct PlaybackSettings {
    /// In percent.
    speed: u16,
    /// Whether to go through all frames, as if there were no tags.
    pub(super) all_frames: bool,
    /// Whether tags inside play in their own direction, and as often as they
    /// say.
    inner_tags: bool,
    /// Whether stopping goes back to where it was started.
    returns: bool,
}

impl Default for PlaybackSettings {
    fn default() -> Self {
        Self { speed: 100, all_frames: false, inner_tags: true, returns: false }
    }
}

pub(super) struct Playback {
    /// When the current frame came up.
    since: f64,
    playing: Playing,
    /// Whether it stops at the end.
    once: bool,
    /// The frame it was started from.
    started: usize,
}

pub(super) fn speed_label(percent: u16) -> &'static str {
    match percent {
        25 => "0.25× Speed",
        50 => "0.5× Speed",
        150 => "1.5× Speed",
        200 => "2× Speed",
        300 => "3× Speed",
        _ => "Normal Speed",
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
        let mut playing = self.playing(once);
        if once {
            let first = playing.start();
            self.show_played(first);
        } else {
            playing.start_at(started);
        }
        let since = ctx.input(|i| i.time);
        self.project.playback = Some(Playback { since, playing, once, started });
    }

    /// What there is to play from the active frame, with the settings.
    fn playing(&self, once: bool) -> Playing {
        let settings = &self.playback;
        let inner_tags = settings.inner_tags && !settings.all_frames;
        let sprite = self.project.doc.sprite();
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
        let now = ctx.input(|i| i.time);
        // After a long stall, carry on instead of racing to catch up.
        if now - playback.since > 2.0 {
            playback.since = now;
        }
        let speed = f64::from(self.playback.speed.max(1)) / 100.0;
        let seconds = |frame: usize| f64::from(sprite.frames()[frame].duration_ms.max(1)) / 1000.0 / speed;
        let mut frame = self.project.doc.active_frame();
        let mut ended = false;
        while now - playback.since >= seconds(frame) {
            let Some(next) = playback.playing.next_frame(sprite, frame) else {
                ended = true;
                break;
            };
            playback.since += seconds(frame);
            frame = next;
        }
        let wait = (playback.since + seconds(frame) - now).max(0.0);
        self.show_played(frame);
        if ended {
            self.stop_playback();
        } else {
            ctx.request_repaint_after(Duration::from_secs_f64(wait));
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
        if matches!(command, Command::TogglePlayAllFrames | Command::TogglePlayInnerTags)
            && let Some(once) = self.project.playback.as_ref().map(|playback| playback.once)
        {
            let mut playing = self.playing(once);
            playing.start_at(self.project.doc.active_frame());
            if let Some(playback) = &mut self.project.playback {
                playback.playing = playing;
            }
        }
    }

    pub(super) fn playback_menu(&self, menu: &mut Menu) {
        self.play_item(menu);
        self.item(menu, Command::PlayOnce);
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
}
