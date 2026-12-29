// No console window behind the app in Windows release builds.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use eframe::egui;
use sprite_app::App;
use sprite_core::brand::{APP_NAME, APP_SLUG};

fn main() -> eframe::Result {
    let mut viewport = egui::ViewportBuilder::default()
        .with_app_id(APP_SLUG)
        .with_inner_size([1240.0, 800.0])
        .with_min_inner_size([860.0, 640.0]);
    if let Ok(icon) = eframe::icon_data::from_png_bytes(include_bytes!("../assets/icon.png")) {
        viewport = viewport.with_icon(icon);
    }

    // Let our own top bar take the place of the macOS title bar.
    #[cfg(target_os = "macos")]
    {
        viewport = viewport
            .with_fullsize_content_view(true)
            .with_titlebar_shown(false)
            .with_title_shown(false);
    }

    #[allow(unused_mut)]
    let mut options = eframe::NativeOptions {
        viewport,
        ..Default::default()
    };

    // winit's default menu binds Cmd+Q to an immediate terminate, which would
    // skip our "unsaved changes" prompt. The app handles Cmd+Q itself.
    #[cfg(target_os = "macos")]
    {
        use winit::platform::macos::EventLoopBuilderExtMacOS as _;
        options.event_loop_builder = Some(Box::new(|builder| {
            builder.with_default_menu(false);
        }));
    }

    eframe::run_native(
        APP_NAME,
        options,
        Box::new(|cc| {
            let mut app = App::new(&cc.egui_ctx);
            if let Some(storage) = cc.storage {
                app.restore(storage);
            }
            if let Some(folder) = eframe::storage_dir(APP_SLUG) {
                app.use_backups(folder.join("backups"));
            }
            #[cfg(target_os = "macos")]
            app.use_system_menus();
            Ok(Box::new(app))
        }),
    )
}
