//! How large the interface is, and dialogs in windows that are too low for them.

use eframe::egui::{Context, Id, ScrollArea, Ui, Vec2, ViewportCommand, vec2};
use serde::{Deserialize, Serialize};

use super::{App, GAP, menu::Menu};

/// The smallest window that everything fits in.
pub const SMALLEST: Vec2 = vec2(860.0, 640.0);

/// Room for the scroll bar of a dialog.
const BAR: f32 = 12.0;

/// In percent.
const SIZES: [u32; 8] = [75, 100, 125, 150, 175, 200, 250, 300];

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub(super) struct Scale(u32);

impl Default for Scale {
    fn default() -> Self {
        Self(100)
    }
}

impl Scale {
    /// Not larger than what leaves enough room on a screen of that size, which is
    /// in points of the usual size.
    fn on(self, screen: Option<Vec2>) -> f32 {
        let fits = |size: &u32| {
            let window = SMALLEST * Self(*size).factor();
            *size <= 100 || screen.is_none_or(|screen| window.x <= screen.x && window.y <= screen.y)
        };
        let largest = SIZES.into_iter().filter(fits).max().unwrap_or(100);
        Self(self.0.clamp(SIZES[0], largest)).factor()
    }

    fn factor(self) -> f32 {
        self.0 as f32 / 100.0
    }
}

impl App {
    /// Follows the settings and the screen that the window is on.
    pub(super) fn follow_scale(&mut self, ctx: &Context) {
        let zoom = ctx.zoom_factor();
        let screen = ctx.input(|i| i.viewport().monitor_size).map(|size| size * zoom);
        ctx.set_zoom_factor(self.scale.on(screen));
        // The window has its limits in points, which are of another size now.
        if self.scale_of_window != zoom {
            self.scale_of_window = zoom;
            ctx.send_viewport_cmd(ViewportCommand::MinInnerSize(SMALLEST));
            let size = ctx.content_rect().size();
            if size.x < SMALLEST.x || size.y < SMALLEST.y {
                ctx.send_viewport_cmd(ViewportCommand::InnerSize(size.max(SMALLEST)));
            }
        }
    }

    pub(super) fn scale_row(&mut self, ui: &mut Ui) {
        let mut menu = Menu::default();
        for (index, size) in SIZES.iter().enumerate() {
            menu.choice(&format!("{size}%"), self.scale == Scale(*size), index);
        }
        if let Some(chosen) = self.choice_row(ui, t!("interface_size.title"), menu) {
            self.scale = Scale(SIZES[chosen]);
        }
    }
}

/// Shows a dialog with a scroll bar if the window is too low for all of it.
/// `kind` tells dialogs apart.
pub(super) fn fitted<R>(ui: &mut Ui, kind: Id, contents: impl FnOnce(&mut Ui) -> R) -> R {
    // Around it there is a frame, and some space.
    let room = ui.ctx().content_rect().height() - 2.0 * (20.0 + GAP);
    let known: Option<f32> = ui.data(|data| data.get_temp(kind));
    let (result, height) = if known.is_some_and(|height| height > room) {
        let width = ui.available_width();
        // The bar is next to the contents.
        ui.set_width(width + BAR);
        let shown = ScrollArea::vertical().id_salt(kind).auto_shrink([false, true]).max_height(room).show(ui, |ui| {
            ui.set_max_width(width);
            contents(ui)
        });
        (shown.inner, shown.content_size.y)
    } else {
        let shown = ui.scope(contents);
        (shown.inner, shown.response.rect.height())
    };
    if known != Some(height) {
        ui.data_mut(|data| data.insert_temp(kind, height));
        if height > room {
            ui.ctx().request_repaint();
        }
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_leaves_enough_room_on_the_screen() {
        assert_eq!(Scale(200).on(None), 2.0);
        assert_eq!(Scale(200).on(Some(vec2(2560.0, 1440.0))), 2.0);
        assert_eq!(Scale(200).on(Some(vec2(1440.0, 900.0))), 1.25);
        assert_eq!(Scale(75).on(Some(vec2(640.0, 480.0))), 0.75);
        assert_eq!(Scale(100).on(Some(vec2(640.0, 480.0))), 1.0);
        // Whatever is in the file with the settings.
        assert_eq!(Scale(9000).on(None), 3.0);
    }
}
