//! The preview: the sprite on its own, which can play and be looked at closely
//! while something else is on the canvas.

use std::time::Duration;

use eframe::egui::{
    Align, Color32, Context, CursorIcon, Event, Key, Layout, Modifiers, MouseWheelUnit, PointerButton, Pos2, Rect, Response, Sense, Stroke,
    StrokeKind, Ui, Vec2, WidgetInfo, accesskit::Role,
};
use egui_phosphor::regular as icon;
use serde::{Deserialize, Serialize};
use sprite_core::Tiled;

use super::{
    App, Command,
    layout::Section,
    menu::Menu,
    playback::{Playback, PlaybackSettings, SPEEDS},
    theme,
};
use crate::{
    canvas::{MAX_ZOOM, MIN_ZOOM, next_zoom, pixel_size},
    film::Film,
    widgets::icon_button,
};

/// How much of the sprite stays in sight, in points.
const IN_SIGHT: f32 = 16.0;

/// How the preview plays, in a form that is kept between runs.
#[derive(Clone, Copy, Default, Serialize, Deserialize)]
pub(super) struct ViewerSettings {
    pub(super) playback: PlaybackSettings,
    /// Whether it stops at the end.
    pub(super) once: bool,
}

/// One of the settings, to be changed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum ViewerSetting {
    Speed(u16),
    AllFrames,
    InnerTags,
    Once,
}

/// What is looked at, if that is not all of it.
#[derive(Clone, Copy)]
struct View {
    /// Screen points per sprite pixel, along its shorter side.
    zoom: f32,
    /// From the middle of the preview to the middle of the sprite.
    pan: Vec2,
}

/// The preview of an open sprite.
#[derive(Default)]
pub(super) struct Viewer {
    view: Option<View>,
    /// What to go back to when it no longer covers the window: the view, and
    /// whether it was playing.
    before: Option<(Option<View>, bool)>,
    /// Where it was last, and the sprite in there.
    space: Option<(Rect, Rect)>,
    playback: Option<Playback>,
    /// The frame that shows while it plays.
    frame: usize,
    /// The tag that the canvas is in, or the frames that loop there, to go along
    /// with it.
    looped: Looped,
    pub(super) film: Film,
}

/// A tag, and frames that loop without one.
type Looped = (Option<usize>, Option<(usize, usize)>);

impl Viewer {
    fn zoom(&self, width: f32) -> f32 {
        self.space.map_or(1.0, |(_, target)| target.width() / width)
    }

    fn zoom_by(&mut self, factor: f32, width: f32, anchor: Pos2) {
        let Some((rect, target)) = self.space else {
            return;
        };
        let before = self.zoom(width);
        // What fits may be even smaller.
        let zoom = (before * factor).clamp(MIN_ZOOM.min(before), MAX_ZOOM);
        let from_middle = anchor - rect.center();
        let pan = from_middle - (from_middle - (target.center() - rect.center())) * (zoom / before);
        self.look_at(View { zoom, pan }, target.size() / before);
    }

    fn pan_by(&mut self, delta: Vec2, width: f32) {
        if let Some((rect, target)) = self.space {
            let zoom = self.zoom(width);
            self.look_at(View { zoom, pan: target.center() - rect.center() + delta }, target.size() / zoom);
        }
    }

    fn look_at(&mut self, view: View, size: Vec2) {
        self.view = Some(view);
        if let Some((rect, target)) = &mut self.space {
            *target = view.place(*rect, size);
        }
    }
}

impl View {
    /// Where the sprite is.
    fn place(&self, rect: Rect, size: Vec2) -> Rect {
        let size = size * self.zoom;
        let most = ((size + rect.size()) / 2.0 - Vec2::splat(IN_SIGHT)).max(Vec2::ZERO);
        let middle = rect.center() + self.pan.clamp(-most, most);
        // Whole points keep the pixel edges crisp.
        Rect::from_min_size((middle - size / 2.0).round(), size)
    }
}

impl App {
    /// How large the sprite is at a zoom of one, where pixels may not be square.
    fn sprite_shape(&self) -> Vec2 {
        let sprite = self.project.doc.sprite();
        Vec2::new(sprite.width() as f32, sprite.height() as f32) * pixel_size(sprite)
    }

    /// The frame that the preview shows.
    pub fn preview_frame(&self) -> usize {
        let viewer = &self.project.viewer;
        let last = self.project.doc.sprite().frames().len() - 1;
        if viewer.playback.is_some() { viewer.frame.min(last) } else { self.project.doc.active_frame() }
    }

    pub fn preview_is_playing(&self) -> bool {
        self.project.viewer.playback.is_some()
    }

    /// Where the sprite is in the preview.
    pub fn preview_rect(&self) -> Option<Rect> {
        self.project.viewer.space.map(|(_, target)| target)
    }

    /// Plays it in the preview, whatever the canvas does. That comes up if needed.
    pub(super) fn toggle_preview_playback(&mut self, ctx: &Context) {
        let shows = self.layout.shows(Section::Preview);
        if !shows {
            self.layout.set_open(Section::Preview, true);
        }
        if self.preview_is_playing() {
            if shows {
                self.project.viewer.playback = None;
            }
            return;
        }
        if self.project.doc.sprite().frames().len() > 1 {
            self.play_preview(ctx);
        }
    }

    fn play_preview(&mut self, ctx: &Context) {
        let ViewerSettings { playback, once } = self.viewer;
        let active = self.project.doc.active_frame();
        let (playback, frame) = Playback::new(self.playing(&playback, once), once, active, ctx);
        let looped = self.preview_loop();
        let viewer = &mut self.project.viewer;
        (viewer.playback, viewer.frame, viewer.looped) = (Some(playback), frame, looped);
        ctx.request_repaint();
    }

    /// What to play, by the frame on the canvas.
    fn preview_loop(&self) -> Looped {
        let settings = &self.viewer.playback;
        let sprite = self.project.doc.sprite();
        let tag = sprite.looped_tag(self.project.doc.active_frame(), settings.inner_tags);
        (tag.filter(|_| !settings.all_frames), self.looped_section())
    }

    /// Steps to the frame that should be showing by now.
    fn advance_preview(&mut self, ctx: &Context) {
        if !self.preview_is_playing() {
            return;
        }
        if self.project.doc.sprite().frames().len() < 2 {
            self.project.viewer.playback = None;
            return;
        }
        // On to the tag that is worked on, but not to all those that play there.
        if !self.is_playing() && self.preview_loop() != self.project.viewer.looped {
            self.play_preview(ctx);
        }
        let frame = self.preview_frame();
        let viewer = &mut self.project.viewer;
        let Some(playback) = &mut viewer.playback else {
            return;
        };
        let speed = self.viewer.playback.speed;
        let (frame, wait) = playback.advance(self.project.doc.sprite(), frame, speed, ctx);
        viewer.frame = frame;
        match wait {
            Some(wait) => ctx.request_repaint_after(Duration::from_secs_f64(wait)),
            None => {
                viewer.playback = None;
                ctx.request_repaint();
            }
        }
    }

    /// Changes one of the settings, also for what is playing now.
    pub(super) fn set_up_preview(&mut self, setting: ViewerSetting, ctx: &Context) {
        let ViewerSettings { playback, once } = &mut self.viewer;
        match setting {
            ViewerSetting::Speed(percent) => return playback.speed = percent,
            ViewerSetting::AllFrames => playback.all_frames = !playback.all_frames,
            ViewerSetting::InnerTags => playback.inner_tags = !playback.inner_tags,
            ViewerSetting::Once => *once = !*once,
        }
        if self.preview_is_playing() {
            self.play_preview(ctx);
        }
    }

    pub(super) fn can_set_up_preview(&self, setting: ViewerSetting) -> bool {
        setting != ViewerSetting::InnerTags || !self.viewer.playback.all_frames
    }

    pub(super) fn zoom_preview(&mut self, zoom_in: bool) {
        if let Some((rect, _)) = self.project.viewer.space {
            self.step_preview_zoom(zoom_in, rect.center());
        }
    }

    fn step_preview_zoom(&mut self, zoom_in: bool, anchor: Pos2) {
        let width = self.sprite_shape().x;
        let zoom = self.project.viewer.zoom(width);
        if let Some(next) = next_zoom(zoom, zoom_in) {
            self.project.viewer.zoom_by(next / zoom, width, anchor);
        }
    }

    pub(super) fn fit_preview(&mut self) {
        self.project.viewer.view = None;
    }

    pub(super) fn play_preview_item(&self, menu: &mut Menu) {
        let (icon, label) = if self.preview_is_playing() { (icon::PAUSE, t!("viewer.pause")) } else { (icon::PLAY, t!("viewer.play")) };
        self.item_with(menu, icon, label, Command::PlayPreview);
    }

    pub(super) fn preview_playback_menu(&self, menu: &mut Menu) {
        let ViewerSettings { playback, once } = self.viewer;
        for percent in SPEEDS {
            let command = Command::SetUpPreview(ViewerSetting::Speed(percent));
            self.check_item(menu, percent == playback.speed, command);
        }
        menu.separator();
        self.check_item(menu, playback.all_frames, Command::SetUpPreview(ViewerSetting::AllFrames));
        self.check_item(menu, playback.inner_tags, Command::SetUpPreview(ViewerSetting::InnerTags));
        menu.separator();
        self.check_item(menu, once, Command::SetUpPreview(ViewerSetting::Once));
    }

    pub(super) fn preview_buttons(&mut self, ui: &mut Ui) {
        let (icon, label) =
            if self.preview_is_playing() { (icon::PAUSE, t!("viewer.pause_preview")) } else { (icon::PLAY, t!("viewer.play_preview")) };
        let hint = self.hint(ui.ctx(), Command::PlayPreview);
        let several = self.can_run(Command::PlayPreview);
        if icon_button(ui, icon, label, &hint, several).clicked() {
            self.toggle_preview_playback(ui.ctx());
        }
        let settings = icon_button(ui, icon::CARET_DOWN, t!("viewer.settings_for_playing_the_preview"), "", true);
        self.button_menu(&settings, Self::preview_playback_menu);
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let fitted = self.project.viewer.view.is_none();
            for (command, label, enabled) in [
                (Command::FitPreview, t!("viewer.fit_preview"), !fitted),
                (Command::ZoomPreview { closer: true }, t!("viewer.zoom_in_on_preview"), true),
                (Command::ZoomPreview { closer: false }, t!("viewer.zoom_out_of_preview"), true),
            ] {
                if icon_button(ui, command.icon(), label, "", enabled).clicked() {
                    self.command = Some(command);
                }
            }
            let zoom = self.project.viewer.zoom(self.sprite_shape().x);
            if ui.available_width() > 40.0 {
                ui.colored_label(theme::colors().muted, format!("{:.0}%", zoom * 100.0));
            }
        });
    }

    pub(super) fn preview_section(&mut self, ui: &mut Ui) {
        self.advance_preview(ui.ctx());
        let (rect, response) = ui.allocate_exact_size(ui.available_size(), Sense::CLICK | Sense::DRAG);
        response.widget_info(|| WidgetInfo::labeled(Role::Image, true, t!("viewer.preview_of_the_sprite")));
        self.context_menu(&response, Self::preview_menu);
        self.move_preview(ui, &response);
        self.paint_preview(ui, rect, rect.shrink(4.0), Tiled::default());
        let border = Stroke::new(3.0, theme::colors().panel);
        ui.painter().rect_stroke(rect, theme::RADIUS, border, StrokeKind::Outside);
    }

    /// Until something else is looked at, the sprite fits in `room`.
    fn paint_preview(&mut self, ui: &Ui, rect: Rect, room: Rect, tiled: Tiled) {
        let painter = ui.painter().with_clip_rect(rect);
        let fitting = self.project.canvas.preview_rect(room);
        let (sprite, frame) = (self.project.doc.sprite(), self.preview_frame());
        let size = self.sprite_shape();
        let target = self.project.viewer.view.map_or(fitting, |view| view.place(rect, size));
        self.project.viewer.space = Some((rect, target));
        let zoom = target.width() / size.x;

        let board = self.preview_board(pixel_size(sprite) * zoom);
        let corner = if board.zooms { target.min } else { rect.min };
        self.project.canvas.paint_board(&painter, rect, corner, board);
        let scale = zoom * painter.pixels_per_point();
        let texture = if frame == self.project.doc.active_frame() {
            // That picture is there anyway, and is always up to date.
            self.project.canvas.prepare(ui.ctx(), sprite, frame, scale);
            self.project.canvas.picture(scale)
        } else {
            let busy = ui.input(|i| i.pointer.any_down());
            let film = &mut self.project.viewer.film;
            film.frame(ui.ctx(), sprite, frame, scale, self.display.smooth, busy)
        };
        let mut area = target;
        if tiled.x {
            (area.min.x, area.max.x) = (rect.min.x, rect.max.x);
        }
        if tiled.y {
            (area.min.y, area.max.y) = (rect.min.y, rect.max.y);
        }
        let position = |pos: Pos2| ((pos - target.min) / target.size()).to_pos2();
        let part = Rect::from_min_max(position(area.min), position(area.max));
        painter.image(texture, area, part, Color32::WHITE);
    }

    pub fn shows_only_preview(&self) -> bool {
        self.project.viewer.before.is_some()
    }

    /// Has the preview cover the whole window, or puts everything back.
    pub(super) fn toggle_only_preview(&mut self, ctx: &Context) {
        ctx.request_repaint();
        let playing = self.preview_is_playing();
        let viewer = &mut self.project.viewer;
        if let Some((view, was_playing)) = viewer.before.take() {
            viewer.view = view;
            if !was_playing {
                viewer.playback = None;
            }
            return;
        }
        viewer.before = Some((viewer.view.take(), playing));
        // What plays goes on.
        if self.is_playing() && !playing {
            self.play_preview(ctx);
        }
    }

    /// The preview instead of everything else. `chosen` is from a menu of the
    /// system. Returns a command that needs the rest.
    pub(super) fn only_preview(&mut self, ui: &mut Ui, chosen: Option<Command>) -> Option<Command> {
        let ctx = ui.ctx().clone();
        let mut left = None;
        if let Some(command) = chosen {
            left = self.run_on_preview(command, &ctx);
        }
        for command in self.pressed_commands(&ctx) {
            // A key for something that cannot be seen now does nothing.
            left = left.or(self.run_on_preview(command, &ctx).filter(|command| *command == Command::Quit));
        }
        let closes = ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape));

        self.redraw(&ctx);
        self.advance_preview(&ctx);
        let rect = ui.max_rect();
        let response = ui.allocate_rect(rect, Sense::CLICK | Sense::DRAG);
        response.widget_info(|| WidgetInfo::labeled(Role::Image, true, t!("viewer.only_the_preview_escape_goes_back")));
        self.move_preview(ui, &response);
        self.paint_preview(ui, rect, rect, self.project.doc.tiled());
        ui.set_cursor_icon(CursorIcon::None);
        let clicked = response.clicked() || response.secondary_clicked();
        if self.shows_only_preview() && (closes || clicked || left.is_some()) {
            self.toggle_only_preview(&ctx);
        }
        left
    }

    /// Does what makes sense with only the preview there. Returns anything else.
    fn run_on_preview(&mut self, command: Command, ctx: &Context) -> Option<Command> {
        let command = match command {
            Command::Play | Command::PlayOnce => Command::PlayPreview,
            Command::ZoomIn => Command::ZoomPreview { closer: true },
            Command::ZoomOut => Command::ZoomPreview { closer: false },
            Command::Fit => Command::FitPreview,
            command => command,
        };
        match command {
            Command::PreviousFrame | Command::NextFrame | Command::FirstFrame | Command::LastFrame => {
                self.project.viewer.playback = None;
            }
            Command::PlayPreview if !self.can_run(command) => return None,
            // Without the section, which may be hidden.
            Command::PlayPreview if self.preview_is_playing() => {
                self.project.viewer.playback = None;
                return None;
            }
            Command::PlayPreview => {
                self.play_preview(ctx);
                return None;
            }
            Command::ZoomPreview { .. }
            | Command::FitPreview
            | Command::ToggleFullScreen
            | Command::ToggleOnlyPreview => {}
            _ => return Some(command),
        }
        self.run(command, ctx);
        None
    }

    /// Zooming and panning, like on the canvas.
    fn move_preview(&mut self, ui: &Ui, response: &Response) {
        let width = self.sprite_shape().x;
        if response.dragged_by(PointerButton::Primary) || response.dragged_by(PointerButton::Middle) {
            self.project.viewer.pan_by(response.drag_delta(), width);
            ui.set_cursor_icon(CursorIcon::Grabbing);
        }
        if !response.contains_pointer() || self.dialog.is_some() {
            return;
        }
        let (events, pinch, pointer) = ui.input(|i| (i.events.clone(), i.zoom_delta(), i.pointer.hover_pos()));
        let anchor = pointer.unwrap_or(response.rect.center());
        // Or else the section would scroll too, if it is that small.
        ui.input_mut(|i| i.smooth_scroll_delta = Vec2::ZERO);
        if pinch != 1.0 {
            self.project.viewer.zoom_by(pinch, width, anchor);
            return;
        }
        for event in events {
            match event {
                Event::MouseWheel { unit: MouseWheelUnit::Point, delta, .. } => self.project.viewer.pan_by(delta, width),
                Event::MouseWheel { delta, .. } if delta.y != 0.0 => self.step_preview_zoom(delta.y > 0.0, anchor),
                _ => {}
            }
        }
    }
}
