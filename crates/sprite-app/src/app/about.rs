//! What Help has about the app itself: its version, and pages on the web.

use std::env::consts::{ARCH, OS};

use eframe::egui::{Align, Color32, Layout, OpenUrl, Rect, Sense, Ui, Vec2, pos2, vec2};
use egui_phosphor::regular as icon;
use sprite_core::{
    brand::{APP_NAME, REPOSITORY, WEB_ADDRESS},
    decode_png,
};

use super::{App, theme};
use crate::{
    picture::{Picture, Quality},
    platform::IS_WEB,
    widgets::{icon_button, primary_button_sized},
};

const ICON: &[u8] = include_bytes!("../../assets/icon.png");
const ICON_SIZE: f32 = 88.0;
/// How much of the picture is empty on each side.
const ICON_MARGIN: f32 = 0.09;

#[derive(Default)]
pub(super) struct AboutDialog {
    icon: Option<Picture>,
}

/// The version with the system it is for, as reports about problems need it.
fn version() -> String {
    let version = env!("CARGO_PKG_VERSION");
    if IS_WEB {
        return t!("about.version.web", version = version);
    }
    let (system, processor) = match (OS, ARCH) {
        ("macos", "aarch64") => ("macOS", "Apple silicon"),
        ("macos", _) => ("macOS", "Intel"),
        ("windows", processor) => ("Windows", processor),
        ("linux", processor) => ("Linux", processor),
        other => other,
    };
    t!("about.version", version = version, system = system, processor = processor)
}

impl App {
    /// Opens a page in the browser. In one, that is another tab, as the work is in this one.
    fn open_page(&self, address: impl ToString) {
        self.ctx.open_url(OpenUrl::new_tab(address));
    }

    pub(super) fn open_user_guide(&self) {
        self.open_page(format!("{REPOSITORY}#user-guide"));
    }

    pub(super) fn open_release_notes(&self) {
        self.open_page(format!("{REPOSITORY}/releases"));
    }

    pub(super) fn about_dialog(&mut self, ui: &mut Ui, dialog: &mut AboutDialog) -> bool {
        let muted = theme::colors().muted;
        ui.vertical_centered(|ui| {
            show_icon(ui, dialog);
            ui.add_space(8.0);
            ui.heading(APP_NAME);
            ui.colored_label(muted, t!("web.page.description"));
        });
        ui.add_space(12.0);
        let version = version();
        ui.horizontal(|ui| {
            ui.label(&version);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if icon_button(ui, icon::COPY, t!("about.copy_version"), "", true).clicked() {
                    ui.ctx().copy_text(format!("{APP_NAME} {version}"));
                }
            });
        });
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 16.0;
            for (label, address) in [(t!("about.website"), WEB_ADDRESS), (t!("about.source"), REPOSITORY)] {
                if ui.link(label).on_hover_text(address).clicked() {
                    self.open_page(address);
                }
            }
        });
        ui.add_space(12.0);
        let size = vec2(ui.available_width(), 34.0);
        ui.vertical_centered(|ui| primary_button_sized(ui, t!("common.done"), size).clicked()).inner
    }
}

fn show_icon(ui: &mut Ui, dialog: &mut AboutDialog) {
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(ICON_SIZE), Sense::hover());
    let ctx = ui.ctx();
    if dialog.icon.is_none() {
        let quality = Quality { smooth: true, smaller: true };
        dialog.icon = decode_png(ICON).ok().map(|image| Picture::new(ctx, &image, quality));
    }
    let Some(picture) = &dialog.icon else {
        return;
    };
    let part = Rect::from_min_max(pos2(ICON_MARGIN, ICON_MARGIN), pos2(1.0 - ICON_MARGIN, 1.0 - ICON_MARGIN));
    let scale = ICON_SIZE * ctx.pixels_per_point() / (1024.0 * part.width());
    ui.painter().image(picture.at(scale), rect, part, Color32::WHITE);
}
