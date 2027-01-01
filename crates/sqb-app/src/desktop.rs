//! The app as a program with a window of the system.

use std::{io, panic, path::PathBuf, process::ExitCode, sync::Mutex};

use eframe::egui;
use sqb_app::{App, SMALLEST, cli, move_earlier_storage};
use sqb_core::{brand::{APP_NAME, APP_SLUG}, t};

pub fn main() -> ExitCode {
    find_console();
    let arguments = std::env::args_os().skip(1);
    let files = match cli::run(arguments, &mut io::stdout(), &mut io::stderr()) {
        cli::Next::Exit(code) => return code.into(),
        cli::Next::Window(files) => files,
    };
    remember_crashes();
    match panic::catch_unwind(|| show_window(files)) {
        Ok(Ok(())) => return ExitCode::SUCCESS,
        Ok(Err(e)) => {
            eprintln!("{APP_SLUG}: {e}");
            say(t!("desktop.not_started.title"), &t!("desktop.not_started.text", error = e));
        }
        // That has been printed already.
        Err(_) => {
            let error = CRASH.lock().map(|crash| crash.clone()).unwrap_or_default();
            say(t!("web.crashed.title"), &format!("{}\n\n{error}", t!("web.crashed.text")));
        }
    }
    ExitCode::FAILURE
}

/// What the main thread has crashed with, and where.
static CRASH: Mutex<String> = Mutex::new(String::new());

fn remember_crashes() {
    let earlier = panic::take_hook();
    panic::set_hook(Box::new(move |about| {
        earlier(about);
        if std::thread::current().name() == Some("main")
            && let Ok(mut crash) = CRASH.lock()
        {
            *crash = about.to_string();
        }
    }));
}

/// Shows why there is no window, or none any more. Most people start the app without a
/// console, where nothing would seem to happen otherwise.
fn say(title: &str, text: &str) {
    rfd::MessageDialog::new().set_level(rfd::MessageLevel::Error).set_title(title).set_description(text).show();
}

/// Programs without a console window of their own have to ask for the one they
/// were started from, unless what they print goes to a file or another program.
#[cfg(windows)]
fn find_console() {
    use std::os::windows::io::AsRawHandle as _;
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn AttachConsole(process: u32) -> i32;
    }
    const PARENT: u32 = u32::MAX;
    if io::stdout().as_raw_handle().is_null() {
        // SAFETY: It takes a plain number, and fails if there is no console.
        unsafe { AttachConsole(PARENT) };
    }
}

#[cfg(not(windows))]
fn find_console() {}

fn show_window(files: Vec<PathBuf>) -> eframe::Result {
    if let Err(e) = move_earlier_storage() {
        eprintln!("{APP_SLUG}: {e}");
    }
    let mut viewport = egui::ViewportBuilder::default()
        .with_app_id(APP_SLUG)
        .with_inner_size([1240.0, 800.0])
        .with_min_inner_size(SMALLEST);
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
            app.expect(&files);
            if let Some(storage) = cc.storage {
                app.restore(storage);
            }
            if let Some(folder) = eframe::storage_dir(APP_SLUG) {
                app.use_backups(folder.join("backups"));
                app.use_scripts(folder.join("scripts"));
                app.use_extensions(folder.join("extensions"));
            }
            app.use_other_apps();
            app.use_start_page();
            app.open_given(files);
            #[cfg(target_os = "macos")]
            {
                app.use_system_menus();
                app.use_pens();
            }
            Ok(Box::new(app))
        }),
    )
}
