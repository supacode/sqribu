//! Full screen, and showing only the canvas. For only the preview see `viewer`.

use std::time::Duration;

use eframe::egui::{self, Align2, Context, Key, Modifiers, Ui, ViewportCommand, vec2};
use egui_phosphor::regular as icon;

use super::{App, Command, GAP, extensions::Place, menu::Menu, theme};

/// How long it says how to get everything back, in seconds.
const HINT: f64 = 4.0;

impl App {
    pub(super) fn toggle_full_screen(&self, ctx: &Context) {
        let full = ctx.input(|i| i.viewport().fullscreen.unwrap_or(false));
        ctx.send_viewport_cmd(ViewportCommand::Fullscreen(!full));
    }

    /// Hides everything but the canvas, or brings it back.
    pub(super) fn toggle_only_canvas(&mut self, ctx: &Context) {
        self.only_canvas = match self.only_canvas {
            Some(_) => None,
            None => Some(ctx.input(|i| i.time)),
        };
        ctx.request_repaint();
    }

    pub fn shows_only_canvas(&self) -> bool {
        self.only_canvas.is_some()
    }

    /// Escape brings everything back, if it is not for something else.
    pub(super) fn follow_escape(&mut self, ctx: &Context, popup_open: bool) {
        let busy = popup_open || self.drag.is_some() || ctx.memory(|m| m.focused().is_some());
        if self.shows_only_canvas() && !busy && ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
            self.toggle_only_canvas(ctx);
        }
    }

    /// Some commands are about what is hidden. Returns whether showing it is all they
    /// have to do.
    pub(super) fn bring_back_for(&mut self, command: Command) -> bool {
        if !self.shows_only_canvas() {
            return false;
        }
        let done = match command {
            Command::ToggleSection(section) => {
                self.layout.set_open(section, true);
                true
            }
            Command::ToggleTimeline => {
                self.show_timeline(true);
                true
            }
            Command::PlayPreview => self.preview_is_playing(),
            Command::RenameLayer | Command::RenameSlice | Command::EditPaletteColor(_) | Command::ResetLayout | Command::UseLayout(_) | Command::MirrorLayout => false,
            _ => return false,
        };
        self.only_canvas = None;
        done
    }

    pub(super) fn screen_menu(&self, menu: &mut Menu) {
        let mut screen = Menu::default();
        // macOS has it in the menu for windows.
        if !self.has_system_menus() {
            let full = self.ctx.input(|i| i.viewport().fullscreen.unwrap_or(false));
            self.check_item(&mut screen, full, Command::ToggleFullScreen);
        }
        self.check_item(&mut screen, self.shows_only_canvas(), Command::ToggleOnlyCanvas);
        self.item(&mut screen, Command::ToggleOnlyPreview);
        self.added_items(&mut screen, Place::Screen);
        menu.submenu(icon::FRAME_CORNERS, t!("screen.full_screen"), screen);
    }

    /// Says how to get everything back, for a moment.
    pub(super) fn only_canvas_hint(&self, ui: &mut Ui) {
        let Some(since) = self.only_canvas else {
            return;
        };
        let left = since + HINT - ui.input(|i| i.time);
        if left <= 0.0 {
            return;
        }
        ui.ctx().request_repaint_after(Duration::from_secs_f64(left));
        let text = t!("screen.hint_or_esc_shows_everything_again", hint = self.hint(ui.ctx(), Command::ToggleOnlyCanvas));
        egui::Area::new(egui::Id::unique("only canvas hint"))
            .order(egui::Order::Foreground)
            .interactable(false)
            .pivot(Align2::CENTER_TOP)
            .fixed_pos(self.canvas_space.center_top() + vec2(0.0, GAP))
            .show(ui.ctx(), |ui| {
                theme::floating(theme::CARD_RADIUS, 10).show(ui, |ui| ui.label(text));
            });
    }
}
