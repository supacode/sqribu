//! Drives the real interface headlessly.

use eframe::egui::{Event, Key, Modifiers, PointerButton, Pos2, Vec2};
use egui_kittest::{Harness, kittest::Queryable as _};
use sprite_app::{App, Tool};
use sprite_core::TRANSPARENT;

fn harness() -> Harness<'static, Option<App>> {
    let mut harness = Harness::builder()
        .with_size(Vec2::new(1240.0, 800.0))
        .build_ui_state(
            |ui, app: &mut Option<App>| {
                let ctx = ui.ctx().clone();
                app.get_or_insert_with(|| App::new(&ctx)).show(ui);
            },
            None,
        );
    harness.run();
    harness
}

fn app<'a>(harness: &'a Harness<'_, Option<App>>) -> &'a App {
    harness.state().as_ref().unwrap()
}

/// Screen position of the middle of a sprite pixel.
fn at(harness: &Harness<'_, Option<App>>, x: i32, y: i32) -> Pos2 {
    let rect = app(harness).sprite_rect();
    let scale = rect.width() / app(harness).document().image().width() as f32;
    rect.min + Vec2::new(x as f32 + 0.5, y as f32 + 0.5) * scale
}

fn button(harness: &mut Harness<'_, Option<App>>, pos: Pos2, pressed: bool) {
    harness.event(Event::PointerMoved(pos));
    harness.event(Event::PointerButton {
        pos,
        button: PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    });
    harness.run();
}

fn stroke(harness: &mut Harness<'_, Option<App>>, from: (i32, i32), to: (i32, i32)) {
    let (from, to) = (at(harness, from.0, from.1), at(harness, to.0, to.1));
    button(harness, from, true);
    harness.event(Event::PointerMoved(to));
    harness.run();
    button(harness, to, false);
}

#[test]
fn draw_undo_redo_and_erase() {
    let mut harness = harness();
    let color = app(&harness).primary();

    stroke(&mut harness, (4, 6), (20, 6));
    for x in 4..=20 {
        assert_eq!(app(&harness).document().image().get(x, 6), Some(color));
    }
    assert_eq!(
        app(&harness).document().image().get(21, 6),
        Some(TRANSPARENT)
    );

    harness.key_press_modifiers(Modifiers::COMMAND, Key::Z);
    harness.run();
    assert!(!app(&harness).document().is_modified());

    harness.key_press_modifiers(Modifiers::COMMAND | Modifiers::SHIFT, Key::Z);
    harness.run();
    assert_eq!(app(&harness).document().image().get(9, 6), Some(color));

    harness.key_press(Key::E);
    harness.run();
    assert_eq!(app(&harness).tool(), Tool::Eraser);
    stroke(&mut harness, (9, 6), (9, 6));
    assert_eq!(
        app(&harness).document().image().get(9, 6),
        Some(TRANSPARENT)
    );
}

#[test]
fn fill_covers_the_canvas() {
    let mut harness = harness();
    harness.get_by_label_contains("Fill").click();
    harness.run();
    stroke(&mut harness, (0, 0), (0, 0));
    let color = app(&harness).primary();
    assert_eq!(app(&harness).document().image().get(31, 31), Some(color));
}

#[test]
fn new_with_unsaved_changes_asks_first() {
    let mut harness = harness();
    stroke(&mut harness, (1, 1), (5, 5));
    harness.key_press_modifiers(Modifiers::COMMAND, Key::N);
    harness.run();

    // The canvas must not react while a dialog is up.
    let before = app(&harness).document().image().clone();
    stroke(&mut harness, (2, 9), (9, 9));
    assert_eq!(app(&harness).document().image(), &before);

    if harness.query_by_label("Don't Save").is_none() {
        // Clicking the backdrop dismissed it, keeping the drawing.
        harness.key_press_modifiers(Modifiers::COMMAND, Key::N);
        harness.run();
    }
    harness.get_by_label("Don't Save").click();
    harness.run();
    harness.get_by_label("64").click();
    harness.run();
    harness.get_by_label("Create").click();
    harness.run();
    assert_eq!(app(&harness).document().image().width(), 64);
    assert!(!app(&harness).document().is_modified());
}

#[test]
fn panels_do_not_draw_on_the_canvas_behind_them() {
    let mut harness = harness();
    // Zoom until the sprite runs underneath both panels and the dock.
    for _ in 0..4 {
        harness.key_press_modifiers(Modifiers::COMMAND, Key::Equals);
        harness.run();
    }
    assert!(app(&harness).sprite_rect().left() < 0.0);

    for label in ["Hue", "Eraser", "Right color", "Pencil"] {
        let pos = harness.get_by_label(label).rect().center();
        button(&mut harness, pos, true);
        button(&mut harness, pos, false);
    }
    assert!(!app(&harness).document().is_modified());
}

#[test]
fn hue_strip_changes_the_drawing_color() {
    let mut harness = harness();
    let before = app(&harness).primary();
    let pos = harness.get_by_label("Hue").rect().center();
    button(&mut harness, pos, true);
    button(&mut harness, pos, false);
    let [r, g, b, a] = app(&harness).primary();
    assert_ne!([r, g, b, a], before);
    // The middle of the strip is cyan.
    assert!(r < g && g.abs_diff(b) <= 2 && a == 255, "{r} {g} {b}");
}

/// Saves pictures of the interface into a folder, for looking at by eye:
/// `SPRITE_SCREENSHOTS=shots cargo test --test ui screenshots`
#[test]
fn screenshots() {
    let Some(folder) = std::env::var_os("SPRITE_SCREENSHOTS") else {
        return;
    };
    let folder = std::path::PathBuf::from(folder);
    std::fs::create_dir_all(&folder).unwrap();
    let save = |harness: &mut Harness<'static, Option<App>>, name: &str| {
        let image = harness.render().unwrap();
        image.save(folder.join(name)).unwrap();
    };

    let mut harness = harness();
    stroke(&mut harness, (6, 6), (25, 12));
    stroke(&mut harness, (25, 12), (10, 26));
    save(&mut harness, "main.png");

    harness.get_by_label("Menu").click();
    harness.run();
    harness.get_by_label_contains("File").click();
    harness.run();
    save(&mut harness, "menu.png");

    harness.get_by_label_contains("New").click();
    harness.run();
    save(&mut harness, "unsaved.png");
    harness.get_by_label("Don't Save").click();
    harness.run();
    save(&mut harness, "new.png");
    harness.get_by_label("Cancel").click();

    // The smallest window the app allows.
    harness.set_size(Vec2::new(860.0, 640.0));
    harness.run();
    harness.key_press_modifiers(Modifiers::COMMAND, Key::Num0);
    harness.run();
    save(&mut harness, "small.png");
}
