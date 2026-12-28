//! Drives the real interface headlessly.

use eframe::egui::{Event, Key, Modifiers, PointerButton, Pos2, Vec2, accesskit::Role};
use egui_kittest::{Harness, kittest::Queryable as _};
use sprite_app::{App, Tool};
use sprite_core::TRANSPARENT;

fn harness() -> Harness<'static, Option<App>> {
    let mut harness = Harness::builder()
        .with_size(Vec2::new(1240.0, 800.0))
        // Real time: playback and double clicks depend on it.
        .with_step_dt(1.0 / 60.0)
        .with_max_steps(60)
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
    let scale = rect.width() / app(harness).document().sprite().width() as f32;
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
        assert_eq!(app(&harness).document().active_cel().get(x, 6), Some(color));
    }
    assert_eq!(
        app(&harness).document().active_cel().get(21, 6),
        Some(TRANSPARENT)
    );

    harness.key_press_modifiers(Modifiers::COMMAND, Key::Z);
    harness.run();
    assert!(!app(&harness).document().is_modified());

    harness.key_press_modifiers(Modifiers::COMMAND | Modifiers::SHIFT, Key::Z);
    harness.run();
    assert_eq!(app(&harness).document().active_cel().get(9, 6), Some(color));

    harness.key_press(Key::E);
    harness.run();
    assert_eq!(app(&harness).tool(), Tool::Eraser);
    stroke(&mut harness, (9, 6), (9, 6));
    assert_eq!(
        app(&harness).document().active_cel().get(9, 6),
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
    assert_eq!(
        app(&harness).document().active_cel().get(31, 31),
        Some(color)
    );
}

#[test]
fn new_with_unsaved_changes_asks_first() {
    let mut harness = harness();
    stroke(&mut harness, (1, 1), (5, 5));
    harness.key_press_modifiers(Modifiers::COMMAND, Key::N);
    harness.run();

    // The canvas must not react while a dialog is up.
    let before = app(&harness).document().active_cel().clone();
    stroke(&mut harness, (2, 9), (9, 9));
    assert_eq!(app(&harness).document().active_cel(), &before);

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
    assert_eq!(app(&harness).document().sprite().width(), 64);
    assert!(!app(&harness).document().is_modified());
}

#[test]
fn enter_creates_a_sprite_of_the_typed_size() {
    let mut harness = harness();
    press(&mut harness, Modifiers::COMMAND, Key::N);
    let pos = harness.get_by_label("Preview, 32 × 32 px").rect().center();
    // Clicking the preview does nothing.
    button(&mut harness, pos, true);
    button(&mut harness, pos, false);
    harness
        .get_by_role_and_label(Role::SpinButton, "Width")
        .click();
    harness.run();
    press(&mut harness, Modifiers::COMMAND, Key::A);
    harness.event(Event::Text("48".into()));
    harness.run();
    harness.get_by_label("Preview, 48 × 32 px");
    press(&mut harness, Modifiers::NONE, Key::Enter);
    let sprite = app(&harness).document().sprite();
    assert_eq!((sprite.width(), sprite.height()), (48, 32));
    assert!(harness.query_by_label("Create").is_none());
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

fn click(harness: &mut Harness<'_, Option<App>>, label: &str) {
    harness.get_by_label(label).click();
    harness.run();
}

fn press(harness: &mut Harness<'_, Option<App>>, modifiers: Modifiers, key: Key) {
    harness.key_press_modifiers(modifiers, key);
    harness.run();
}

fn layer_names(harness: &Harness<'_, Option<App>>) -> Vec<String> {
    let layers = app(harness).document().sprite().layers();
    layers.iter().map(|l| l.name.clone()).collect()
}

/// Drags between the middles of two labelled widgets.
fn drag(harness: &mut Harness<'_, Option<App>>, from: &str, to: &str) {
    let from = harness.get_by_label(from).rect().center();
    let to = harness.get_by_label(to).rect().center();
    button(harness, from, true);
    for step in 1..=4 {
        harness.event(Event::PointerMoved(from.lerp(to, step as f32 / 4.0)));
        harness.run();
    }
    button(harness, to, false);
}

#[test]
fn layers_from_the_panel() {
    let mut harness = harness();
    let color = app(&harness).primary();
    stroke(&mut harness, (3, 3), (3, 3));
    click(&mut harness, "New layer");
    click(&mut harness, "New layer");
    assert_eq!(layer_names(&harness), ["Layer 1", "Layer 2", "Layer 3"]);
    assert!(app(&harness).document().active_cel().is_blank());

    // Hidden layers refuse drawing.
    click(&mut harness, "Hide Layer 3");
    stroke(&mut harness, (5, 5), (5, 5));
    assert!(app(&harness).document().active_cel().is_blank());
    click(&mut harness, "Show Layer 3");
    stroke(&mut harness, (5, 5), (5, 5));
    assert_eq!(app(&harness).document().active_cel().get(5, 5), Some(color));

    // Dragging the top row to the bottom is one undo step.
    drag(&mut harness, "Layer 3", "Layer 1");
    assert_eq!(layer_names(&harness), ["Layer 3", "Layer 1", "Layer 2"]);
    press(&mut harness, Modifiers::COMMAND, Key::Z);
    assert_eq!(layer_names(&harness), ["Layer 1", "Layer 2", "Layer 3"]);

    click(&mut harness, "Delete layer");
    assert_eq!(layer_names(&harness), ["Layer 1", "Layer 2"]);
}

#[test]
fn renaming_a_layer_ignores_shortcuts() {
    let mut harness = harness();
    let pos = harness.get_by_label("Layer 1").rect().center();
    for _ in 0..2 {
        for pressed in [true, false] {
            harness.event(Event::PointerMoved(pos));
            harness.event(Event::PointerButton {
                pos,
                button: PointerButton::Primary,
                pressed,
                modifiers: Modifiers::NONE,
            });
        }
        harness.step();
    }
    harness.run();
    press(&mut harness, Modifiers::COMMAND, Key::A);
    harness.event(Event::Text("Beige".into()));
    press(&mut harness, Modifiers::NONE, Key::E);
    press(&mut harness, Modifiers::NONE, Key::Enter);
    assert_eq!(layer_names(&harness), ["Beige"]);
    assert_eq!(app(&harness).tool(), Tool::Pencil);
}

#[test]
fn the_timeline_appears_when_wanted() {
    let mut harness = harness();
    let open = |harness: &Harness<'_, Option<App>>| harness.query_by_label("Frame 1").is_some();
    assert!(!open(&harness));
    click(&mut harness, "Timeline");
    assert!(open(&harness));
    press(&mut harness, Modifiers::COMMAND, Key::T);
    assert!(!open(&harness));
    // Adding a frame means the user is animating.
    press(&mut harness, Modifiers::ALT, Key::N);
    assert!(open(&harness));
}

#[test]
fn frames_and_playback() {
    let mut harness = harness();
    let color = app(&harness).primary();
    stroke(&mut harness, (3, 3), (3, 3));
    press(&mut harness, Modifiers::ALT, Key::N);
    press(&mut harness, Modifiers::ALT, Key::B);
    let frame = |harness: &Harness<'_, Option<App>>| app(harness).document().active_frame();
    assert_eq!(frame(&harness), 2);
    assert!(app(&harness).document().active_cel().is_blank());
    press(&mut harness, Modifiers::NONE, Key::ArrowLeft);
    assert_eq!(app(&harness).document().active_cel().get(3, 3), Some(color));

    // The blank frame goes first.
    drag(&mut harness, "Frame 3", "Frame 1");
    assert_eq!(frame(&harness), 0);
    assert!(app(&harness).document().active_cel().is_blank());

    // 100 ms a frame, wrapping around at the end.
    harness.key_press(Key::Enter);
    harness.step();
    assert!(app(&harness).is_playing());
    let mut seen = vec![frame(&harness)];
    for _ in 0..200 {
        harness.step();
        if seen.last() != Some(&frame(&harness)) {
            seen.push(frame(&harness));
        }
    }
    assert!(seen.starts_with(&[0, 1, 2, 0, 1]), "{seen:?}");
    harness.key_press(Key::Enter);
    harness.run();
    assert!(!app(&harness).is_playing());
}

#[test]
fn files_keep_layers_and_frames() {
    let folder = std::env::temp_dir().join(format!("sprite-test-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let mut harness = harness();
    stroke(&mut harness, (3, 3), (9, 9));

    // A flat sprite may be a PNG, a layered one may not.
    let png = folder.join("flat.png");
    let app_mut = |harness: &mut Harness<'static, Option<App>>, run: &dyn Fn(&mut App)| {
        run(harness.state_mut().as_mut().unwrap());
        harness.run();
    };
    app_mut(&mut harness, &|app| {
        assert!(app.save(Some(png.clone())));
        app.open(png.clone());
    });
    assert!(!app(&harness).document().is_modified());
    assert!(!app(&harness).document().active_cel().is_blank());

    click(&mut harness, "New layer");
    stroke(&mut harness, (1, 1), (2, 1));
    press(&mut harness, Modifiers::ALT, Key::N);
    let sprite = app(&harness).document().sprite().clone();
    let file = folder.join("layered.aseprite");
    app_mut(&mut harness, &|app| {
        assert!(app.save(Some(file.clone())));
        app.open(png.clone());
        app.open(file.clone());
    });
    assert_eq!(app(&harness).document().sprite(), &sprite);
    std::fs::remove_dir_all(&folder).unwrap();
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
    click(&mut harness, "New layer");
    stroke(&mut harness, (8, 14), (14, 18));
    click(&mut harness, "New layer");
    for i in 0..5 {
        press(&mut harness, Modifiers::ALT, Key::N);
        stroke(&mut harness, (12 + 2 * i, 26), (14 + 2 * i, 22));
    }
    save(&mut harness, "timeline.png");

    harness.get_by_label("File").click();
    harness.run();
    save(&mut harness, "menu.png");

    harness.get_by_label_contains("New…").click();
    harness.run();
    save(&mut harness, "unsaved.png");
    harness.get_by_label("Don't Save").click();
    harness.run();
    save(&mut harness, "new.png");
    click(&mut harness, "128");
    let height = harness.get_by_role_and_label(Role::SpinButton, "Height");
    height.click();
    harness.run();
    press(&mut harness, Modifiers::COMMAND, Key::A);
    harness.event(Event::Text("48".into()));
    harness.run();
    save(&mut harness, "new-wide.png");
    harness.get_by_label("Cancel").click();

    // The smallest window the app allows.
    harness.set_size(Vec2::new(860.0, 640.0));
    harness.run();
    harness.key_press_modifiers(Modifiers::COMMAND, Key::Num0);
    harness.run();
    save(&mut harness, "small.png");
}
