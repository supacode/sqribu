//! The app as a page: starts it, and does what a window of the system does elsewhere.

use std::{cell::RefCell, path::Path, sync::Arc, time::Duration};

use eframe::egui::{ColorImage, Context, Event, FullOutput, Key, Modifiers, RawInput, ViewportCommand, ViewportId};
use sqb_core::t;
use wasm_bindgen::{JsCast as _, prelude::*};
use wasm_bindgen_futures::{JsFuture, spawn_local};

use crate::{App, disk};

#[wasm_bindgen(raw_module = "../js/page/index.js")]
extern "C" {
    #[wasm_bindgen(js_name = isMac)]
    fn js_is_mac() -> bool;
    #[wasm_bindgen(js_name = isFullscreen)]
    fn js_is_fullscreen() -> bool;
    #[wasm_bindgen(js_name = setFullscreen)]
    fn js_set_fullscreen(is: bool);
    #[wasm_bindgen(js_name = useKeys)]
    fn js_use_keys();
    #[wasm_bindgen(js_name = onPen)]
    fn js_on_pen(tell: &Closure<dyn FnMut(Option<f32>)>);
    #[wasm_bindgen(js_name = onPaste)]
    fn js_on_paste(tell: &Pasted);
    #[wasm_bindgen(js_name = askForClipboard)]
    async fn js_ask_for_clipboard(tell: &Pasted);
    #[wasm_bindgen(js_name = hand)]
    fn js_hand(name: &str, kind: &str, bytes: &[u8], opens: bool);
    #[wasm_bindgen(js_name = showNote)]
    fn js_show_note(title: &str, text: &str, button: &str);
    #[wasm_bindgen(js_name = hideNote)]
    fn js_hide_note();
    #[wasm_bindgen(js_name = showPrivacy)]
    fn js_show_privacy(title: &str, text: &str, button: &str);
}

/// Gets the kind of a picture with its bytes, or a text.
type Pasted = Closure<dyn FnMut(String, Option<Vec<u8>>, Option<String>)>;

thread_local! {
    static RUNNER: RefCell<Option<eframe::WebRunner>> = const { RefCell::new(None) };
    /// What the app gets with the next picture of the window.
    static EVENTS: RefCell<Vec<Event>> = const { RefCell::new(Vec::new()) };
    static MAC: bool = js_is_mac();
}

pub fn is_mac() -> bool {
    MAC.with(|is| *is)
}

/// Starts the app in the page.
pub fn start() {
    let earlier = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |about| {
        earlier(about);
        web_sys::console::error_1(&about.to_string().into());
        // There is nothing to go back to.
        disk::set_unsaved(false);
        js_show_note(t!("web.crashed.title"), t!("web.crashed.text"), t!("web.start_again"));
    }));
    spawn_local(async {
        disk::start().await;
        let document = web_sys::window().and_then(|window| window.document());
        let canvas = document.and_then(|document| document.get_element_by_id("sqribu")?.dyn_into().ok());
        let canvas = canvas.expect("the page has a canvas");
        js_use_keys();
        let runner = eframe::WebRunner::new();
        RUNNER.set(Some(runner.clone()));
        let create = |cc: &eframe::CreationContext<'_>| {
            disk::use_window(&cc.egui_ctx);
            watch_clipboard(&cc.egui_ctx);
            watch_pens();
            let mut app = App::new(&cc.egui_ctx);
            if let Some(storage) = cc.storage {
                app.restore(storage);
            }
            if let Some(folder) = disk::storage_folder() {
                app.use_backups(folder.join("backups"));
                app.use_extensions(folder.join("extensions"));
            }
            app.use_start_page();
            app.use_places();
            Ok(Box::new(app) as Box<dyn eframe::App>)
        };
        match runner.start(canvas, eframe::WebOptions::default(), Box::new(create)).await {
            Ok(()) => {
                js_hide_note();
                js_show_privacy(t!("web.privacy.title"), t!("web.privacy.text"), t!("web.privacy.button"));
            }
            Err(error) => {
                web_sys::console::error_1(&error);
                js_show_note(t!("web.not_started.title"), t!("web.not_started.text"), t!("web.start_again"));
            }
        }
    });
}

fn pasted(ctx: &Context) -> Pasted {
    let ctx = ctx.clone();
    Closure::new(move |kind: String, bytes: Option<Vec<u8>>, text: Option<String>| {
        let image = bytes.and_then(|bytes| sqb_core::decode_still(&bytes, &kind).ok()).map(|sprite| {
            let image = sprite.flatten(0);
            let size = [image.width() as usize, image.height() as usize];
            ColorImage::from_rgba_unmultiplied(size, image.pixels().as_flattened())
        });
        let event = match image {
            Some(image) => Event::PasteImage(Arc::new(image)),
            None => Event::Paste(text.unwrap_or_default()),
        };
        EVENTS.with_borrow_mut(|events| events.push(event));
        ctx.request_repaint();
    })
}

fn watch_clipboard(ctx: &Context) {
    let tell = pasted(ctx);
    js_on_paste(&tell);
    // It is there as long as the page.
    tell.forget();
}

fn watch_pens() {
    let tell = Closure::new(crate::app::tell_pressure);
    js_on_pen(&tell);
    tell.forget();
}

/// Adds what the page knows to what the app gets, and changes what it is used to get
/// in other ways.
pub fn add_input(input: &mut RawInput) {
    let is_clipboard = |event: &Event| {
        // These come as events of their own.
        matches!(event, Event::Key { key: Key::C | Key::X | Key::V, modifiers, .. } if modifiers.command && !modifiers.shift && !modifiers.alt)
    };
    // Every browser says Ctrl to be the key for commands, also where that is Cmd.
    let fix = |modifiers: &mut Modifiers| {
        if is_mac() {
            modifiers.command = modifiers.mac_cmd;
        }
    };
    for event in &mut input.events {
        if let Event::Key { modifiers, .. } | Event::PointerButton { modifiers, .. } | Event::MouseWheel { modifiers, .. } | Event::ModifiersChanged(modifiers) = event {
            fix(modifiers);
        }
    }
    input.events.retain(|event| !is_clipboard(event));
    input.events.extend(EVENTS.take());
    input.viewports.entry(ViewportId::ROOT).or_default().fullscreen = Some(js_is_fullscreen());
}

/// Does what the app wants from its window, as far as a page can.
pub fn follow_commands(ctx: &Context, output: &mut FullOutput) {
    for output in output.viewport_output.values_mut() {
        output.commands.retain(|command| {
            match command {
                ViewportCommand::Title(title) => {
                    if let Some(document) = web_sys::window().and_then(|window| window.document()) {
                        document.set_title(title);
                    }
                }
                ViewportCommand::RequestPaste => {
                    let tell = pasted(ctx);
                    spawn_local(async move { js_ask_for_clipboard(&tell).await });
                }
                ViewportCommand::Fullscreen(is) => js_set_fullscreen(*is),
                ViewportCommand::Close => spawn_local(end()),
                ViewportCommand::Screenshot(_) => return true,
                // A page has no say in the size and the place of its window.
                _ => {}
            }
            false
        });
    }
}

async fn end() {
    rest(Duration::from_millis(50)).await;
    // This also has it clean up behind itself.
    if let Some(runner) = RUNNER.take() {
        runner.destroy();
    }
    while disk::is_busy() {
        rest(Duration::from_millis(50)).await;
    }
    disk::set_unsaved(false);
    // Pages can only close themselves if a program has opened them.
    if let Some(window) = web_sys::window() {
        let _ = window.close();
    }
    js_show_note(t!("web.ended.title"), t!("web.ended.text"), t!("web.start_again"));
}

pub(crate) async fn rest(time: Duration) {
    let promise = js_sys::Promise::new(&mut |done, _| {
        if let Some(window) = web_sys::window() {
            let _ = window.set_timeout_with_callback_and_timeout_and_arguments_0(&done, time.as_millis() as i32);
        }
    });
    let _ = JsFuture::from(promise).await;
}

/// The type of files that browsers can show.
fn shown_type(path: &Path) -> Option<&'static str> {
    let extension = path.extension()?.to_str()?.to_ascii_lowercase();
    Some(match extension.as_str() {
        "png" => "image/png",
        "apng" => "image/apng",
        "gif" => "image/gif",
        "jpg" | "jpeg" => "image/jpeg",
        "webp" => "image/webp",
        "bmp" => "image/bmp",
        "ico" => "image/x-icon",
        _ => return None,
    })
}

pub fn can_show(path: &Path) -> bool {
    shown_type(path).is_some()
}

/// Shows a file in another tab, or saves a copy of it.
pub fn hand(path: &Path, opens: bool) -> std::io::Result<()> {
    let bytes = disk::fs::read(path)?;
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    js_hand(&name, shown_type(path).unwrap_or("application/octet-stream"), &bytes, opens);
    Ok(())
}
