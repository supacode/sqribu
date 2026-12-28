//! Drives the real interface headlessly.

use eframe::egui::{Event, Key, Modifiers, PointerButton, Pos2, Vec2, accesskit::Role};
use egui_kittest::{Harness, kittest::Queryable as _};
use sprite_app::{App, Tool};
use sprite_core::{BlendMode, Bounds, Direction, TRANSPARENT};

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

fn menu(harness: &mut Harness<'_, Option<App>>, menu: &str, entry: &str) {
    harness.get_by_role_and_label(Role::Button, menu).click();
    harness.run();
    harness.get_by_label_contains(entry).click();
    harness.run();
}

/// Opens a drop-down list.
fn choose(harness: &mut Harness<'_, Option<App>>, label: &str) {
    harness
        .get_by_role_and_label(Role::ComboBox, label)
        .click();
    harness.run();
}

fn type_into(harness: &mut Harness<'_, Option<App>>, role: Role, label: &str, text: &str) {
    harness.get_by_role_and_label(role, label).click();
    harness.run();
    press(harness, Modifiers::COMMAND, Key::A);
    harness.event(Event::Text(text.into()));
    harness.run();
}

#[test]
fn groups_in_the_layer_list() {
    let mut harness = harness();
    stroke(&mut harness, (3, 3), (3, 3));
    click(&mut harness, "New layer");
    press(&mut harness, Modifiers::COMMAND, Key::G);
    assert_eq!(layer_names(&harness), ["Layer 1", "Layer 2", "Group 1"]);
    let levels = |harness: &Harness<'_, Option<App>>| -> Vec<u16> {
        let layers = app(harness).document().sprite().layers();
        layers.iter().map(|l| l.level).collect()
    };
    assert_eq!(levels(&harness), [0, 1, 0]);

    // Groups cannot be drawn on.
    stroke(&mut harness, (5, 5), (5, 5));
    let shown = |harness: &Harness<'_, Option<App>>, x, y| {
        app(harness).document().sprite().color_at(0, x, y)
    };
    assert_eq!(shown(&harness, 5, 5), Some(TRANSPARENT));

    // Into the group, above what is in there.
    drag(&mut harness, "Layer 1", "Layer 2");
    assert_eq!(layer_names(&harness), ["Layer 2", "Layer 1", "Group 1"]);
    assert_eq!(levels(&harness), [1, 1, 0]);
    click(&mut harness, "Hide Group 1");
    assert_eq!(shown(&harness, 3, 3), Some(TRANSPARENT));
    click(&mut harness, "Show Group 1");

    click(&mut harness, "Collapse Group 1");
    assert!(harness.query_by_label("Layer 1").is_none());
    press(&mut harness, Modifiers::NONE, Key::ArrowUp);
    assert_eq!(app(&harness).document().active_layer(), 2);
    click(&mut harness, "Expand Group 1");
    press(&mut harness, Modifiers::COMMAND | Modifiers::SHIFT, Key::G);
    assert_eq!(layer_names(&harness), ["Layer 2", "Layer 1"]);
    assert_eq!(levels(&harness), [0, 0]);
}

#[test]
fn blend_modes_from_the_list() {
    let mut harness = harness();
    choose(&mut harness, "Blend");
    click(&mut harness, "Multiply");
    let layer = &app(&harness).document().sprite().layers()[0];
    assert_eq!(layer.blend, BlendMode::Multiply);
    assert!(app(&harness).document().active_cel().is_blank());
}

#[test]
fn tilemaps_from_pixels_and_tiles() {
    let mut harness = harness();
    let color = app(&harness).primary();
    click(&mut harness, "New tilemap layer");
    click(&mut harness, "8");
    click(&mut harness, "Create");
    let tiles = |harness: &Harness<'_, Option<App>>| {
        app(harness).document().sprite().tilesets()[0].tiles().len()
    };
    let shown = |harness: &Harness<'_, Option<App>>, x, y| {
        app(harness).document().sprite().color_at(0, x, y)
    };
    stroke(&mut harness, (1, 2), (3, 2));
    assert_eq!(tiles(&harness), 2);

    click(&mut harness, "Tiles");
    click(&mut harness, "Tile 1");
    stroke(&mut harness, (12, 12), (20, 12));
    assert_eq!(shown(&harness, 9, 10), Some(color));
    assert_eq!(shown(&harness, 17, 10), Some(color));
    click(&mut harness, "Flip tile horizontally");
    stroke(&mut harness, (31, 31), (31, 31));
    assert_eq!(shown(&harness, 30, 26), Some(color));
    assert_eq!(shown(&harness, 25, 26), Some(TRANSPARENT));

    // Changing one changes them all.
    click(&mut harness, "Pixels");
    stroke(&mut harness, (7, 7), (7, 7));
    for (x, y) in [(15, 15), (23, 15), (24, 31)] {
        assert_eq!(shown(&harness, x, y), Some(color));
    }
    assert_eq!(tiles(&harness), 2);

    click(&mut harness, "Tiles");
    click(&mut harness, "Delete tile");
    assert!(app(&harness).document().active_cel().is_blank());
}

#[test]
fn slices_with_the_slice_tool() {
    let mut harness = harness();
    press(&mut harness, Modifiers::NONE, Key::S);
    assert_eq!(app(&harness).tool(), Tool::Slice);
    let bounds = |harness: &Harness<'_, Option<App>>| {
        let slices = app(harness).document().sprite().slices();
        slices.first().map(|slice| slice.key(0).unwrap().bounds)
    };
    stroke(&mut harness, (4, 4), (4, 4));
    assert_eq!(bounds(&harness), None);
    stroke(&mut harness, (4, 4), (12, 10));
    let drawn = Bounds::around((4, 4), (12, 10));
    assert_eq!(bounds(&harness), Some(drawn));
    assert!(app(&harness).document().active_cel().is_blank());

    // From its middle it moves, from its corner it grows.
    stroke(&mut harness, (8, 7), (10, 8));
    let moved = Bounds::around((6, 5), (14, 11));
    assert_eq!(bounds(&harness), Some(moved));
    let corner = at(&harness, 14, 11).lerp(at(&harness, 15, 12), 0.45);
    let target = corner + (at(&harness, 17, 13) - at(&harness, 14, 11));
    button(&mut harness, corner, true);
    harness.event(Event::PointerMoved(target));
    harness.run();
    button(&mut harness, target, false);
    let grown = Bounds::around((6, 5), (17, 13));
    assert_eq!(bounds(&harness), Some(grown));
    for expected in [Some(moved), Some(drawn), None] {
        press(&mut harness, Modifiers::COMMAND, Key::Z);
        assert_eq!(bounds(&harness), expected);
    }
    press(&mut harness, Modifiers::COMMAND | Modifiers::SHIFT, Key::Z);
    click(&mut harness, "Slice 1");
    click(&mut harness, "9-slice");
    click(&mut harness, "Pivot");
    let key = app(&harness).document().sprite().slices()[0].keys()[0];
    assert!(key.center.is_some() && key.pivot.is_some());
    click(&mut harness, "Delete slice");
    assert_eq!(bounds(&harness), None);
}

#[test]
fn tags_and_their_playback() {
    let mut harness = harness();
    for _ in 0..3 {
        press(&mut harness, Modifiers::ALT, Key::N);
    }
    press(&mut harness, Modifiers::NONE, Key::ArrowLeft);
    let frame = |harness: &Harness<'_, Option<App>>| app(harness).document().active_frame();
    assert_eq!(frame(&harness), 2);
    click(&mut harness, "New tag");
    type_into(&mut harness, Role::TextInput, "Name", "Walk");
    type_into(&mut harness, Role::SpinButton, "From frame", "2");
    choose(&mut harness, "Direction");
    click(&mut harness, "Reverse");
    click(&mut harness, "Create");
    let tags = app(&harness).document().sprite().tags().to_vec();
    assert_eq!(tags.len(), 1);
    assert_eq!((tags[0].name.as_str(), tags[0].from, tags[0].to), ("Walk", 1, 2));
    assert_eq!(tags[0].direction, Direction::Reverse);

    // Only the tag's frames play.
    harness.key_press(Key::Enter);
    harness.step();
    let mut seen = vec![frame(&harness)];
    for _ in 0..120 {
        harness.step();
        if seen.last() != Some(&frame(&harness)) {
            seen.push(frame(&harness));
        }
    }
    assert!(seen.starts_with(&[2, 1, 2, 1]), "{seen:?}");
    harness.key_press(Key::Enter);
    harness.run();

    click(&mut harness, "Tag Walk");
    click(&mut harness, "Delete tag");
    assert!(app(&harness).document().sprite().tags().is_empty());
}

#[test]
fn indexed_color_and_palette_editing() {
    let mut harness = harness();
    let color = app(&harness).primary();
    stroke(&mut harness, (3, 3), (3, 3));
    menu(&mut harness, "Sprite", "Convert to Indexed Color");
    let shown = |harness: &Harness<'_, Option<App>>| {
        app(harness).document().sprite().color_at(0, 3, 3).unwrap()
    };
    assert!(app(&harness).document().sprite().is_indexed());
    assert_eq!(shown(&harness), color);

    // Editing the palette recolors what is drawn already.
    let [r, g, b, _] = color;
    click(&mut harness, &format!("#{r:02X}{g:02X}{b:02X}"));
    click(
        &mut harness,
        "Edit palette colors: the picker changes the selected one",
    );
    click(&mut harness, "Hue");
    let edited = app(&harness).primary();
    assert_ne!(edited, color);
    assert_eq!(shown(&harness), edited);
    press(&mut harness, Modifiers::COMMAND, Key::Z);
    assert_eq!(shown(&harness), color);

    menu(&mut harness, "Sprite", "Convert to RGB Color");
    assert!(!app(&harness).document().sprite().is_indexed());
    assert_eq!(shown(&harness), color);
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
    click(&mut harness, "Create");

    // Everything else a sprite can have.
    stroke(&mut harness, (20, 10), (60, 30));
    click(&mut harness, "New layer");
    stroke(&mut harness, (20, 30), (60, 10));
    press(&mut harness, Modifiers::COMMAND, Key::G);
    click(&mut harness, "New tilemap layer");
    save(&mut harness, "new-tilemap.png");
    click(&mut harness, "8");
    click(&mut harness, "Create");
    for i in 0..4 {
        stroke(&mut harness, (3 + 16 * i, 41), (3 + 16 * i + i, 46));
    }
    for _ in 0..3 {
        press(&mut harness, Modifiers::ALT, Key::N);
    }
    click(&mut harness, "New tag");
    type_into(&mut harness, Role::SpinButton, "From frame", "2");
    save(&mut harness, "tag.png");
    click(&mut harness, "Create");
    click(&mut harness, "New tag");
    click(&mut harness, "Create");
    save(&mut harness, "tilemap-pixels.png");
    click(&mut harness, "Tiles");
    click(&mut harness, "Flip tile vertically");
    save(&mut harness, "tilemap-tiles.png");
    choose(&mut harness, "Blend");
    save(&mut harness, "blend.png");
    press(&mut harness, Modifiers::NONE, Key::Escape);
    menu(&mut harness, "Sprite", "Convert to Indexed Color");
    click(&mut harness, "Pixels");
    save(&mut harness, "indexed.png");
    press(&mut harness, Modifiers::NONE, Key::S);
    stroke(&mut harness, (70, 5), (100, 25));
    stroke(&mut harness, (10, 5), (62, 35));
    click(&mut harness, "9-slice");
    click(&mut harness, "Pivot");
    save(&mut harness, "slices.png");

    // The smallest window the app allows.
    harness.set_size(Vec2::new(860.0, 640.0));
    harness.run();
    harness.key_press_modifiers(Modifiers::COMMAND, Key::Num0);
    harness.run();
    save(&mut harness, "small.png");
}
