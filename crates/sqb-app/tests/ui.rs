//! Drives the real interface headlessly.

use eframe::egui::{
    ColorImage, Color32, CursorIcon, DroppedFile, Event, HoveredFile, Key, Modifiers, MouseWheelSource, MouseWheelUnit, OutputCommand, PointerButton, Pos2, TouchDeviceId, TouchId, TouchPhase, Vec2, ViewportCommand, ViewportId,
    accesskit::{Role, Toggled},
};
use egui_kittest::{
    Harness,
    kittest::{NodeT as _, Queryable as _},
};
use sqb_app::{App, Tool};
use sqb_core::{BlendMode, Bounds, Direction, ImageFormat, TRANSPARENT};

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
    let sprite = app(harness).document().sprite();
    let scale = rect.size() / Vec2::new(sprite.width() as f32, sprite.height() as f32);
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

/// The file names on the tabs, which are the ones with a close button.
fn tabs(harness: &Harness<'_, Option<App>>) -> Vec<String> {
    let tabs = harness.query_all_by_role(Role::Tab);
    let names = tabs.filter_map(|tab| tab.accesskit_node().label());
    names.filter(|name| name.contains('.')).collect()
}

/// Makes a sprite with the dialog.
fn new_sprite(harness: &mut Harness<'_, Option<App>>, size: &str) {
    press(harness, Modifiers::COMMAND, Key::N);
    click(harness, size);
    click(harness, "Create");
}

#[test]
fn new_sprites_have_a_color_mode_and_a_background() {
    let sprite = |harness: &Harness<'_, Option<App>>| app(harness).document().sprite().clone();
    let mut harness = harness();
    press(&mut harness, Modifiers::COMMAND, Key::N);
    click(&mut harness, "64");
    click(&mut harness, "Indexed");
    click(&mut harness, "Current");
    click(&mut harness, "Create");
    let color = app(&harness).primary();
    let made = sprite(&harness);
    assert_eq!((made.width(), made.is_indexed(), made.has_background()), (64, true, true));
    assert_eq!(made.color_at(0, 63, 63), Some(color));

    // The next one is the same, also after a restart.
    let mut storage = Memory::default();
    eframe::App::save(harness.state_mut().as_mut().unwrap(), &mut storage);
    let mut second = self::harness();
    second.state_mut().as_mut().unwrap().restore(&storage);
    press(&mut second, Modifiers::COMMAND, Key::N);
    click(&mut second, "White");
    click(&mut second, "Create");
    let made = sprite(&second);
    assert_eq!((made.width(), made.is_indexed()), (64, true));
    assert_eq!(made.color_at(0, 0, 0), Some([255; 4]));
    press(&mut second, Modifiers::COMMAND, Key::N);
    click(&mut second, "RGB");
    click(&mut second, "None");
    click(&mut second, "Create");
    let made = sprite(&second);
    assert!(!made.is_indexed() && !made.has_background() && made.flatten(0).is_blank());
}

#[test]
fn the_dialog_for_new_sprites_shows_what_they_are_like() {
    let mut harness = harness();
    press(&mut harness, Modifiers::COMMAND, Key::N);
    shot(&mut harness, "new-sprite.png");
    let swap = |harness: &Harness<'_, Option<App>>| {
        !harness.get_by_label("Swap width and height").accesskit_node().is_disabled()
    };
    assert!(!swap(&harness));
    type_into(&mut harness, Role::SpinButton, "Width", "160");
    type_into(&mut harness, Role::SpinButton, "Height", "144");
    harness.get_by_label("Preview, 160 × 144 px");
    click(&mut harness, "Swap width and height");
    harness.get_by_label("Preview, 144 × 160 px");
    click(&mut harness, "Indexed");
    click(&mut harness, "Current");
    shot(&mut harness, "new-sprite-indexed.png");
    assert!(harness.query_by_label("Double-Wide").is_none());
    click(&mut harness, "Pixel shape");
    click(&mut harness, "Double-Wide");
    click(&mut harness, "Other");
    click(&mut harness, "Grayscale");
    click(&mut harness, "White");
    click(&mut harness, "16");
    shot(&mut harness, "new-sprite-gray.png");
    // Nobody fits on these.
    type_into(&mut harness, Role::SpinButton, "Width", "8");
    harness.get_by_label("Preview, 8 × 16 px");
    press(&mut harness, Modifiers::NONE, Key::Escape);
    menu(&mut harness, "View", "Light Mode");
    press(&mut harness, Modifiers::COMMAND, Key::N);
    shot(&mut harness, "new-sprite-light.png");
    press(&mut harness, Modifiers::NONE, Key::Escape);
    press(&mut harness, Modifiers::COMMAND, Key::P);
    shot(&mut harness, "new-sprite-properties.png");
}

#[test]
fn sprites_open_in_tabs() {
    let mut harness = harness();
    let blank = |harness: &Harness<'_, Option<App>>| app(harness).document().active_cel().is_blank();
    let width = |harness: &Harness<'_, Option<App>>| app(harness).document().sprite().width();

    // The empty sprite from the start makes way; one that was drawn on stays.
    new_sprite(&mut harness, "16");
    assert_eq!(app(&harness).project_count(), 1);
    stroke(&mut harness, (3, 3), (5, 3));
    new_sprite(&mut harness, "64");
    new_sprite(&mut harness, "128");
    let names = ["Untitled.aseprite", "Untitled 2.aseprite", "Untitled 3.aseprite"];
    assert_eq!(tabs(&harness), names);
    assert_eq!((app(&harness).active_project(), width(&harness)), (2, 128));
    assert!(blank(&harness));

    // Each has its own undo history.
    press(&mut harness, Modifiers::COMMAND, Key::Z);
    click(&mut harness, "Untitled.aseprite");
    assert_eq!((app(&harness).active_project(), width(&harness)), (0, 16));
    assert!(!blank(&harness));
    press(&mut harness, Modifiers::COMMAND, Key::Z);
    assert!(blank(&harness));

    press(&mut harness, Modifiers::CTRL | Modifiers::SHIFT, Key::Tab);
    assert_eq!(width(&harness), 128);
    press(&mut harness, Modifiers::CTRL, Key::Tab);
    press(&mut harness, Modifiers::CTRL, Key::Tab);
    assert_eq!(width(&harness), 64);
}

#[test]
fn tabs_can_be_reordered() {
    let mut harness = harness();
    new_sprite(&mut harness, "16");
    new_sprite(&mut harness, "64");
    new_sprite(&mut harness, "128");
    drag(&mut harness, "Untitled.aseprite", "Untitled 3.aseprite");
    let names = ["Untitled 2.aseprite", "Untitled 3.aseprite", "Untitled.aseprite"];
    assert_eq!(tabs(&harness), names);
    assert_eq!(app(&harness).active_project(), 2);
    assert_eq!(app(&harness).document().sprite().width(), 16);
    drag(&mut harness, "Untitled.aseprite", "Untitled 2.aseprite");
    let names = ["Untitled.aseprite", "Untitled 2.aseprite", "Untitled 3.aseprite"];
    assert_eq!(tabs(&harness), names);
}

#[test]
fn closing_with_unsaved_changes_asks_first() {
    let mut harness = harness();
    new_sprite(&mut harness, "16");
    stroke(&mut harness, (1, 1), (5, 5));
    new_sprite(&mut harness, "64");
    new_sprite(&mut harness, "128");

    // Nothing to lose here, and the showing one stays.
    click(&mut harness, "Close Untitled 2.aseprite");
    assert_eq!(tabs(&harness), ["Untitled.aseprite", "Untitled 3.aseprite"]);
    assert_eq!(app(&harness).document().sprite().width(), 128);

    // Shows the sprite that the question is about.
    click(&mut harness, "Close Untitled.aseprite");
    assert_eq!(app(&harness).active_project(), 0);
    // The canvas must not react while a dialog is up.
    let before = app(&harness).document().active_cel().clone();
    stroke(&mut harness, (2, 9), (9, 9));
    assert_eq!(app(&harness).document().active_cel(), &before);
    if harness.query_by_label("Don't Save").is_none() {
        // Clicking the backdrop dismissed it, keeping the drawing.
        press(&mut harness, Modifiers::COMMAND, Key::W);
    }
    click(&mut harness, "Don't Save");
    assert_eq!(tabs(&harness), ["Untitled 3.aseprite"]);

    // There always is something to draw on.
    press(&mut harness, Modifiers::COMMAND, Key::W);
    assert_eq!(tabs(&harness), ["Untitled.aseprite"]);
    assert_eq!(app(&harness).document().sprite().width(), 32);
}

#[test]
fn closed_tabs_can_be_opened_again() {
    let mut harness = harness();
    let shift = Modifiers::COMMAND | Modifiers::SHIFT;
    let blank = |harness: &Harness<'_, Option<App>>| app(harness).document().active_cel().is_blank();
    harness.get_by_role_and_label(Role::Button, "File").click();
    harness.run();
    assert!(harness.get_by_label_contains("Reopen Closed Tab").accesskit_node().is_disabled());
    press(&mut harness, Modifiers::NONE, Key::Escape);
    for size in ["16", "64", "128"] {
        new_sprite(&mut harness, size);
    }
    click(&mut harness, "Untitled.aseprite");
    stroke(&mut harness, (1, 1), (5, 5));
    click(&mut harness, "Close Untitled 2.aseprite");
    press(&mut harness, Modifiers::COMMAND, Key::W);
    click(&mut harness, "Don't Save");
    assert_eq!(tabs(&harness), ["Untitled 3.aseprite"]);

    // The last one comes first, at its old place, with its changes and history.
    menu(&mut harness, "File", "Reopen Closed Tab");
    assert_eq!(tabs(&harness), ["Untitled.aseprite", "Untitled 3.aseprite"]);
    assert_eq!(app(&harness).active_project(), 0);
    assert!(!blank(&harness) && app(&harness).document().is_modified());
    press(&mut harness, Modifiers::COMMAND, Key::Z);
    assert!(blank(&harness));
    press(&mut harness, shift, Key::T);
    let names = ["Untitled.aseprite", "Untitled 2.aseprite", "Untitled 3.aseprite"];
    assert_eq!((tabs(&harness), app(&harness).active_project()), (names.map(str::to_owned).to_vec(), 1));
    assert_eq!(app(&harness).document().sprite().width(), 64);
    // There are no more.
    press(&mut harness, shift, Key::T);
    assert_eq!(app(&harness).project_count(), 3);

    // The empty sprite that is there without any others makes way.
    press(&mut harness, shift, Key::W);
    assert_eq!(app(&harness).document().sprite().width(), 32);
    for _ in 0..3 {
        press(&mut harness, shift, Key::T);
    }
    assert_eq!(app(&harness).project_count(), 3);
}

#[test]
fn quitting_asks_about_every_changed_sprite() {
    let mut harness = harness();
    for _ in 0..3 {
        new_sprite(&mut harness, "16");
    }
    stroke(&mut harness, (1, 1), (5, 5));
    click(&mut harness, "Untitled.aseprite");
    stroke(&mut harness, (1, 1), (5, 5));

    press(&mut harness, Modifiers::COMMAND, Key::Q);
    assert_eq!(app(&harness).active_project(), 0);
    click(&mut harness, "Don't Save");
    // The second one has no changes.
    assert_eq!(app(&harness).active_project(), 2);
    click(&mut harness, "Cancel");
    assert_eq!(app(&harness).project_count(), 3);
    assert!(app(&harness).document().is_modified());
}

fn section(harness: &Harness<'_, Option<App>>, title: &str) -> Option<Pos2> {
    let tab = harness.query_by_role_and_label(Role::Tab, title);
    tab.map(|tab| tab.rect().center())
}

/// Drags in small steps, as the drop target is chosen on the way.
fn drag_to(harness: &mut Harness<'_, Option<App>>, from: Pos2, to: Pos2) {
    button(harness, from, true);
    for step in 1..=8 {
        harness.event(Event::PointerMoved(from.lerp(to, step as f32 / 8.0)));
        harness.run();
    }
    button(harness, to, false);
}

#[test]
fn sections_resize_and_the_sprite_stays_centered() {
    let mut harness = harness();
    let edge = section(&harness, "Layers").unwrap().x;
    let center = app(&harness).sprite_rect().center();
    // The gutter right of the canvas. Test windows have a margin of 8.
    let line = Pos2::new(1240.0 - 8.0 - 8.0 - 252.0 - 4.0, 400.0);
    drag_to(&mut harness, line, line - Vec2::new(100.0, 0.0));
    let moved = section(&harness, "Layers").unwrap().x;
    assert!((edge - moved - 100.0).abs() < 3.0, "{edge} {moved}");
    let shift = center.x - app(&harness).sprite_rect().center().x;
    assert!((shift - 50.0).abs() < 3.0, "{shift}");
    assert!(!app(&harness).document().is_modified());

    // A bigger window only gives the canvas more room.
    harness.set_size(Vec2::new(1640.0, 800.0));
    harness.run();
    let wide = section(&harness, "Layers").unwrap().x;
    assert!((wide - moved - 400.0).abs() < 1.0, "{wide}");
}

#[test]
fn sections_pushed_while_resizing_come_back() {
    let mut harness = harness();
    click(&mut harness, "Slices");
    click(&mut harness, "Slices options");
    entry(&mut harness, "Move below Preview");
    let places = |harness: &Harness<'_, Option<App>>| {
        ["Layers", "Preview", "Slices"].map(|title| section(harness, title).unwrap())
    };
    // Makes room in the last one, by the gutter above its title.
    let above = Pos2::new(1100.0, places(&harness)[2].y - 21.0);
    drag_to(&mut harness, above, above - Vec2::new(0.0, 100.0));
    let start = places(&harness);
    // The gutter below the layers, just above the next title.
    let line = Pos2::new(1100.0, start[1].y - 21.0);
    let far = line + Vec2::new(0.0, 400.0);
    let go = |harness: &mut Harness<'_, Option<App>>, to: Pos2| {
        harness.event(Event::PointerMoved(to));
        harness.run();
    };
    button(&mut harness, line, true);
    for step in 1..=8 {
        go(&mut harness, line.lerp(far, step as f32 / 8.0));
    }
    let pushed = places(&harness);
    assert!(pushed[1].y > start[1].y + 50.0 && pushed[2].y > start[2].y + 20.0, "{pushed:?}");
    for step in 1..=8 {
        go(&mut harness, far.lerp(line, step as f32 / 8.0));
    }
    assert_eq!(places(&harness), start);

    // Escape does the same, and lets go.
    go(&mut harness, far);
    assert_eq!(places(&harness), pushed);
    press(&mut harness, Modifiers::NONE, Key::Escape);
    go(&mut harness, far - Vec2::new(0.0, 50.0));
    assert_eq!(places(&harness), start);
    button(&mut harness, far, false);
    assert_eq!(places(&harness), start);
}

/// Hides or shows a section in the View menu.
fn menu_check(harness: &mut Harness<'_, Option<App>>, title: &str) {
    harness.get_by_role_and_label(Role::Button, "View").click();
    harness.run();
    harness.get_by_role_and_label(Role::CheckBox, title).click();
    harness.run();
    press(harness, Modifiers::NONE, Key::Escape);
}

#[test]
fn sections_move_and_hide() {
    let mut harness = harness();
    let layers = section(&harness, "Layers").unwrap();
    let color = section(&harness, "Color").unwrap();
    assert!(color.x < layers.x);

    // Onto the titles of another one: they become tabs.
    drag_to(&mut harness, layers, color);
    let layers = section(&harness, "Layers").unwrap();
    assert!((layers.y - color.y).abs() < 1.0 && layers.x < 330.0, "{layers}");
    // The list came along.
    harness.get_by_label("Layer 1");
    assert!(harness.query_by_label("Hue").is_none());
    let tab = section(&harness, "Color").unwrap();
    button(&mut harness, tab, true);
    button(&mut harness, tab, false);
    harness.get_by_label("Hue");
    assert!(harness.query_by_label("Layer 1").is_none());

    // Escape leaves everything as it was.
    let palette = section(&harness, "Palette");
    button(&mut harness, palette.unwrap(), true);
    for _ in 0..2 {
        harness.event(Event::PointerMoved(Pos2::new(600.0, 400.0)));
        harness.run();
    }
    press(&mut harness, Modifiers::NONE, Key::Escape);
    button(&mut harness, Pos2::new(600.0, 400.0), false);
    assert_eq!(section(&harness, "Palette"), palette);

    // The same from the menu, without dragging.
    click(&mut harness, "Palette options");
    entry(&mut harness, "Stack with Slices");
    let (palette, slices) = (section(&harness, "Palette"), section(&harness, "Slices"));
    let (palette, slices) = (palette.unwrap(), slices.unwrap());
    assert!(palette.x > slices.x && palette.y == slices.y && slices.x > 900.0);
    assert!(harness.query_by_label("Hide Palette").is_none());

    // The arrows change the order, and the menu stays for more.
    click(&mut harness, "Palette options");
    click(&mut harness, "Move tab left");
    let x = |harness: &Harness<'_, Option<App>>, title| section(harness, title).unwrap().x;
    assert!(x(&harness, "Palette") < x(&harness, "Slices"));
    click(&mut harness, "Move tab right");
    assert!(x(&harness, "Palette") > x(&harness, "Slices"));
    click(&mut harness, "Hide Palette");
    assert_eq!(section(&harness, "Palette"), None);
    menu_check(&mut harness, "Palette");

    // Right-clicking a title has the same menu.
    let title = section(&harness, "Palette").unwrap();
    right_click(&mut harness, title);
    entry(&mut harness, "New column on the left");
    assert!(x(&harness, "Palette") < 100.0);

    // Drawing still works after all that.
    stroke(&mut harness, (3, 3), (5, 3));
    assert!(!app(&harness).document().active_cel().is_blank());

    menu_check(&mut harness, "Preview");
    assert_eq!(section(&harness, "Preview"), None);
    menu_check(&mut harness, "Preview");
    assert!(section(&harness, "Preview").is_some());

    layout_menu(&mut harness, "Reset Layout");
    assert!(section(&harness, "Layers").unwrap().x > 900.0);
}

/// Chooses from the menu for layouts.
fn layout_menu(harness: &mut Harness<'_, Option<App>>, label: &str) {
    menu(harness, "View", "Layouts");
    entry(harness, label);
}

#[test]
fn layouts_have_names_and_can_be_mirrored() {
    let mut harness = harness();
    let x = |harness: &Harness<'_, Option<App>>| section(harness, "Layers").map(|pos| pos.x);
    let before = x(&harness);
    layout_menu(&mut harness, "Mirror Layout");
    assert!(x(&harness) < Some(300.0) && section(&harness, "Palette").unwrap().x > 900.0);
    layout_menu(&mut harness, "Save Layout");
    type_into(&mut harness, Role::TextInput, "Name", "Other way");
    click(&mut harness, "Save");
    let mirrored = x(&harness);
    layout_menu(&mut harness, "Reset Layout");
    assert_eq!(x(&harness), before);
    layout_menu(&mut harness, "Other way");
    assert_eq!(x(&harness), mirrored);

    let mut storage = Memory::default();
    eframe::App::save(harness.state_mut().as_mut().unwrap(), &mut storage);
    let mut harness = self::harness();
    harness.state_mut().as_mut().unwrap().restore(&storage);
    harness.run();
    // Changes only count once they are saved, which starts with the same name.
    click(&mut harness, "Layers options");
    click(&mut harness, "Hide Layers");
    assert_eq!(x(&harness), None);
    layout_menu(&mut harness, "Other way");
    assert_eq!(x(&harness), mirrored);
    menu_check(&mut harness, "Timeline");
    layout_menu(&mut harness, "Save Layout");
    harness.get_by_label("Replaces your layout with that name.");
    click(&mut harness, "Save");
    layout_menu(&mut harness, "Reset Layout");
    assert!(section(&harness, "Timeline").is_none());
    layout_menu(&mut harness, "Other way");
    assert!(section(&harness, "Timeline").is_some());

    layout_menu(&mut harness, "Delete Layout");
    click(&mut harness, "Delete");
    assert_eq!(x(&harness), mirrored);
    menu(&mut harness, "View", "Layouts");
    assert!(harness.query_by_label_contains("Other way").is_none());
    assert!(harness.get_by_label_contains("Delete Layout").accesskit_node().is_disabled());
    if let Some(folder) = std::env::var_os("SQB_SCREENSHOTS") {
        harness.render().unwrap().save(std::path::Path::new(&folder).join("layouts.png")).unwrap();
    }
}

#[test]
fn tools_bring_up_their_section_and_put_back_what_was_there() {
    let mut harness = harness();
    let shows = |harness: &Harness<'_, Option<App>>, title: &str| {
        harness.query_by_label(&format!("{title} options")).is_some()
    };
    assert!(shows(&harness, "Layers") && shows(&harness, "Color"));
    press(&mut harness, Modifiers::NONE, Key::S);
    assert!(shows(&harness, "Slices") && !shows(&harness, "Layers"));
    press(&mut harness, Modifiers::NONE, Key::B);
    assert!(shows(&harness, "Layers") && !shows(&harness, "Slices"));

    // The settings are those of the tool.
    assert!(harness.query_by_role_and_label(Role::SpinButton, "Size").is_some());
    press(&mut harness, Modifiers::NONE, Key::G);
    assert!(harness.query_by_role_and_label(Role::SpinButton, "Size").is_none());
}

#[derive(Default)]
struct Memory(std::collections::HashMap<String, String>);

impl eframe::Storage for Memory {
    fn get_string(&self, key: &str) -> Option<String> {
        self.0.get(key).cloned()
    }
    fn set_string(&mut self, key: &str, value: String) {
        self.0.insert(key.into(), value);
    }
    fn remove_string(&mut self, key: &str) {
        self.0.remove(key);
    }
    fn flush(&mut self) {}
}

#[test]
fn light_mode_is_toggled_and_kept_between_runs() {
    let is_dark = |harness: &Harness<'_, Option<App>>| {
        harness.ctx.global_style().visuals.dark_mode
    };
    let mut first = harness();
    assert!(is_dark(&first));
    menu(&mut first, "View", "Light Mode");
    assert!(!is_dark(&first));
    let mut storage = Memory::default();
    eframe::App::save(first.state_mut().as_mut().unwrap(), &mut storage);

    // A new app starts dark until it is told otherwise.
    let mut second = harness();
    assert!(is_dark(&second));
    second.state_mut().as_mut().unwrap().restore(&storage);
    second.run();
    assert!(!is_dark(&second));
    menu(&mut second, "View", "Light Mode");
    assert!(is_dark(&second));
}

#[test]
fn the_layout_is_kept_between_runs() {
    let mut first = harness();
    let (layers, color) = (section(&first, "Layers"), section(&first, "Color"));
    drag_to(&mut first, layers.unwrap(), color.unwrap());
    press(&mut first, Modifiers::COMMAND, Key::T);
    let mut storage = Memory::default();
    eframe::App::save(first.state_mut().as_mut().unwrap(), &mut storage);

    let mut second = harness();
    second.state_mut().as_mut().unwrap().restore(&storage);
    second.run();
    for title in ["Layers", "Color", "Timeline", "Palette"] {
        assert_eq!(section(&second, title), section(&first, title), "{title}");
    }

    // Something unreadable is as good as nothing.
    storage.0.insert("preferences".into(), "(version:1,values:{\"layout\":(tree:())})".into());
    let mut third = harness();
    third.state_mut().as_mut().unwrap().restore(&storage);
    third.run();
    assert_eq!(section(&third, "Layers"), layers);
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
    // Zoom until the sprite runs underneath the panels and the tools.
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

/// Chooses in the popup of the color picker, which stays open.
fn choose_colors_with(harness: &mut Harness<'_, Option<App>>, choices: &[(Role, &str)]) {
    if harness.query_by_role_and_label(Role::Button, "Sliders").is_none() {
        harness.get_by_label("How to choose colors").click();
        harness.run();
    }
    for (role, choice) in choices {
        harness.get_by_role_and_label(*role, choice).click();
        harness.run();
        harness.get_by_role_and_label(Role::Button, "Sliders");
    }
}

fn close_popup(harness: &mut Harness<'_, Option<App>>) {
    press(harness, Modifiers::NONE, Key::Escape);
}

/// Clicks somewhere on something, by shares of its size.
fn click_at(harness: &mut Harness<'_, Option<App>>, label: &str, x: f32, y: f32) {
    let rect = harness.get_by_label(label).rect();
    let pos = rect.lerp_inside(Vec2::new(x, y));
    button(harness, pos, true);
    button(harness, pos, false);
}

fn set_hex(harness: &mut Harness<'_, Option<App>>, hex: &str) {
    type_into(harness, Role::ColorWell, "Hex color", hex);
    press(harness, Modifiers::NONE, Key::Enter);
}

#[test]
fn the_wheel_has_hues_around_white() {
    let mut harness = harness();
    set_hex(&mut harness, "FF0000");
    choose_colors_with(&mut harness, &[(Role::Button, "Wheel")]);
    close_popup(&mut harness);
    assert!(harness.query_by_label("Hue").is_none());
    let picked = |harness: &Harness<'_, Option<App>>| app(harness).primary();
    let wheel = "Hue and saturation";
    // Green is on top. Next to the wheel is like its edge.
    click_at(&mut harness, wheel, 0.5, 0.0);
    assert_eq!(picked(&harness), [0, 255, 0, 255]);
    click_at(&mut harness, wheel, 0.5, 0.5);
    let [r, g, b, _] = picked(&harness);
    assert!(r.min(g).min(b) > 250, "{r} {g} {b}");

    // Black keeps its place on the wheel.
    click_at(&mut harness, wheel, 0.5, 0.0);
    click_at(&mut harness, "Brightness", 0.0, 0.5);
    assert_eq!(picked(&harness), [0, 0, 0, 255]);
    click_at(&mut harness, "Brightness", 1.0, 0.5);
    assert_eq!(picked(&harness), [0, 255, 0, 255]);

    // In steps, there are only so many colors.
    choose_colors_with(&mut harness, &[(Role::Switch, "In steps")]);
    close_popup(&mut harness);
    click_at(&mut harness, wheel, 0.53, 0.22);
    assert_eq!(picked(&harness), [102, 255, 102, 255]);
}

#[test]
fn choosing_from_a_spectrum() {
    let mut harness = harness();
    set_hex(&mut harness, "FF0000");
    choose_colors_with(&mut harness, &[(Role::Button, "Spectrum")]);
    close_popup(&mut harness);
    let picked = |harness: &Harness<'_, Option<App>>| app(harness).primary();
    click_at(&mut harness, "Hue and lightness", 0.5, 0.5);
    let [r, g, b, _] = picked(&harness);
    assert!(r < 3 && g > 252 && b > 252, "{r} {g} {b}");
    // It gets lighter to the top, and gray to the left of the strip.
    click_at(&mut harness, "Hue and lightness", 0.5, 0.25);
    let [r, g, b, _] = picked(&harness);
    assert!(r.abs_diff(128) < 4 && g > 252 && b > 252, "{r} {g} {b}");
    click_at(&mut harness, "Saturation", 0.0, 0.5);
    let [r, g, b, _] = picked(&harness);
    assert!(r == g && g == b && r.abs_diff(191) < 4, "{r} {g} {b}");
    // The hue is still known.
    click_at(&mut harness, "Saturation", 1.0, 0.5);
    let [r, g, b, _] = picked(&harness);
    assert!(r.abs_diff(128) < 4 && g > 252 && b > 252, "{r} {g} {b}");
}

#[test]
fn choosing_directions_for_normal_maps() {
    let mut harness = harness();
    choose_colors_with(&mut harness, &[(Role::Button, "Normal Map")]);
    close_popup(&mut harness);
    let picked = |harness: &Harness<'_, Option<App>>| app(harness).primary();
    let wheel = "Direction of the surface";
    click_at(&mut harness, wheel, 0.5, 0.5);
    assert_eq!(picked(&harness), [128, 128, 255, 255]);
    click_at(&mut harness, wheel, 1.0, 0.5);
    assert_eq!(picked(&harness), [255, 128, 128, 255]);
    click_at(&mut harness, wheel, 0.5, 0.0);
    assert_eq!(picked(&harness), [128, 255, 128, 255]);

    choose_colors_with(&mut harness, &[(Role::Switch, "In steps")]);
    close_popup(&mut harness);
    // Three of five steps to the right.
    click_at(&mut harness, wheel, 0.8, 0.52);
    assert_eq!(picked(&harness), [204, 128, 230, 255]);

    // It is there again the next time.
    let mut storage = Memory::default();
    eframe::App::save(harness.state_mut().as_mut().unwrap(), &mut storage);
    let mut second = self::harness();
    second.state_mut().as_mut().unwrap().restore(&storage);
    second.run();
    second.get_by_label(wheel);
}

#[test]
fn hues_can_match_the_color() {
    let mut harness = harness();
    set_hex(&mut harness, "996666");
    let middle = harness.get_by_label("Hue").rect().center();
    let shown = |harness: &mut Harness<'_, Option<App>>| colors_at(harness, &[middle])[0];
    let pure = shown(&mut harness);
    choose_colors_with(&mut harness, &[(Role::Switch, "Hues match the color")]);
    close_popup(&mut harness);
    assert_ne!(shown(&mut harness), pure);
    // Picking one still only changes the hue.
    click_at(&mut harness, "Hue", 0.5, 0.5);
    let [r, g, b, _] = app(&harness).primary();
    assert!(r == 102 && g == 153 && b.abs_diff(153) < 3, "{r} {g} {b}");
}

#[test]
fn harmonies_are_swatches_for_both_buttons() {
    let mut harness = harness();
    set_hex(&mut harness, "FF0000");
    choose_colors_with(&mut harness, &[(Role::Button, "Wheel"), (Role::RadioButton, "Triadic")]);
    let shown = |harness: &Harness<'_, Option<App>>, hex: &str| {
        // The palette is above.
        let wheel = harness.get_by_label("Hue and saturation").rect();
        let swatches = harness.query_all_by_label(hex).map(|node| node.rect());
        swatches.filter(|rect| wheel.y_range().contains(rect.center().y)).map(|r| r.center()).next()
    };
    for hex in ["#FF0000", "#00FF00", "#0000FF"] {
        assert!(shown(&harness, hex).is_some(), "{hex}");
    }
    // For paint, green is not where it is for light.
    choose_colors_with(&mut harness, &[(Role::Button, "Paint (RYB)")]);
    close_popup(&mut harness);
    assert!(shown(&harness, "#00FF00").is_none());
    let yellow = shown(&harness, "#FFFF00").unwrap();
    let blue = shown(&harness, "#0000FF").unwrap();

    // They stay as they are while picking from them.
    button(&mut harness, yellow, true);
    button(&mut harness, yellow, false);
    assert_eq!(app(&harness).primary(), [255, 255, 0, 255]);
    assert_eq!(shown(&harness, "#0000FF"), Some(blue));

    right_click(&mut harness, blue);
    entry(&mut harness, "Use as Right Color");
    assert_eq!(app(&harness).primary(), [255, 255, 0, 255]);
    menu(&mut harness, "Edit", "Right-Click Opens Menus");
    let red = shown(&harness, "#FF0000").unwrap();
    right_click(&mut harness, red);
    press(&mut harness, Modifiers::NONE, Key::X);
    assert_eq!(app(&harness).primary(), [255, 0, 0, 255]);

    // Another color has others that go with it.
    set_hex(&mut harness, "00FF00");
    assert!(shown(&harness, "#0000FF").is_none());
}

#[test]
fn sliders_have_numbers_and_keep_the_hue() {
    let mut harness = harness();
    set_hex(&mut harness, "336699");
    choose_colors_with(&mut harness, &[(Role::Button, "Sliders")]);
    close_popup(&mut harness);
    let set = |harness: &mut Harness<'_, Option<App>>, name: &str, value: &str| {
        type_into(harness, Role::SpinButton, name, value);
        press(harness, Modifiers::NONE, Key::Enter);
        app(harness).primary()
    };
    assert_eq!(set(&mut harness, "Red", "255"), [255, 102, 153, 255]);
    assert_eq!(set(&mut harness, "Red", "51"), [51, 102, 153, 255]);
    click(&mut harness, "HSV");
    assert_eq!(set(&mut harness, "Value", "0"), [0, 0, 0, 255]);
    assert_eq!(set(&mut harness, "Value", "60"), [51, 102, 153, 255]);
    click(&mut harness, "HSL");
    assert_eq!(set(&mut harness, "Lightness", "100"), [255, 255, 255, 255]);
    assert_eq!(set(&mut harness, "Lightness", "40"), [51, 102, 153, 255]);
    click(&mut harness, "Gray");
    assert_eq!(set(&mut harness, "Gray", "80"), [80, 80, 80, 255]);
    click(&mut harness, "HSV");
    assert_eq!(set(&mut harness, "Saturation", "100"), [0, 40, 80, 255]);
}

#[test]
fn how_to_choose_colors_is_kept_between_runs() {
    let mut first = harness();
    choose_colors_with(&mut first, &[(Role::Button, "Wheel"), (Role::RadioButton, "Square")]);
    let mut storage = Memory::default();
    eframe::App::save(first.state_mut().as_mut().unwrap(), &mut storage);

    let mut second = harness();
    second.get_by_label("Hue");
    second.state_mut().as_mut().unwrap().restore(&storage);
    second.run();
    second.get_by_label("Hue and saturation");
    choose_colors_with(&mut second, &[]);
    second.get_by_label("Harmony: Square");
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
fn copies_with_clipping_applied_leave_the_sprite_alone() {
    const LABEL: &str = "Save a Copy with Clipping Applied…";
    let folder = std::env::temp_dir().join(format!("sqb-test-applied-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let (own, other) = (folder.join("own.aseprite"), folder.join("other.aseprite"));
    let mut harness = harness();
    stroke(&mut harness, (4, 6), (9, 6));
    click(&mut harness, "New layer");
    stroke(&mut harness, (8, 6), (14, 6));
    assert!(harness.state_mut().as_mut().unwrap().save(Some(own.clone())));
    // Only there if it is of any use.
    click(&mut harness, "File");
    assert!(harness.query_by_label(LABEL).is_none());
    press(&mut harness, Modifiers::NONE, Key::Escape);
    press(&mut harness, Modifiers::COMMAND | Modifiers::ALT, Key::G);
    press(&mut harness, Modifiers::NONE, Key::Escape);
    click(&mut harness, "File");
    assert!(harness.query_by_label(LABEL).is_some());
    press(&mut harness, Modifiers::NONE, Key::Escape);

    let before = std::fs::read(&own).unwrap();
    let app = harness.state_mut().as_mut().unwrap();
    let plain = app.document().sprite().with_clipping_applied();
    // Never over the file of an open sprite, not even its own.
    assert!(!app.write_copy(&plain, &own));
    assert_eq!(std::fs::read(&own).unwrap(), before);
    assert!(app.write_copy(&plain, &other));
    assert!(app.document().is_modified() && app.document().sprite().has_clipping());
    let copy = sqb_core::decode_aseprite(&std::fs::read(&other).unwrap()).unwrap().sprite;
    assert!(!copy.has_clipping());
    assert_eq!(copy.flatten(0), app.document().sprite().flatten(0));
    harness.run();
    assert_eq!(tabs(&harness), ["own.aseprite"]);
    std::fs::remove_dir_all(folder).unwrap();
}

#[test]
fn files_keep_layers_and_frames() {
    let folder = std::env::temp_dir().join(format!("sqb-test-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let mut harness = harness();
    stroke(&mut harness, (3, 3), (9, 9));

    // A flat sprite may be a PNG, a layered one may not.
    let png = folder.join("flat.png");
    let app_mut = |harness: &mut Harness<'static, Option<App>>, run: &dyn Fn(&mut App)| {
        run(harness.state_mut().as_mut().unwrap());
        harness.run();
    };
    app_mut(&mut harness, &|app| assert!(app.save(Some(png.clone()))));
    // Opening it again goes to its tab.
    click(&mut harness, "New sprite");
    click(&mut harness, "Create");
    app_mut(&mut harness, &|app| app.open(png.clone()));
    assert_eq!(tabs(&harness), ["flat.png", "Untitled.aseprite"]);
    assert_eq!(app(&harness).active_project(), 0);
    press(&mut harness, Modifiers::COMMAND, Key::W);
    app_mut(&mut harness, &|app| app.open(png.clone()));
    assert_eq!(tabs(&harness), ["Untitled.aseprite", "flat.png"]);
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
        // Two tabs must not write to the same file.
        assert!(!app.save(Some(file.clone())));
    });
    click(&mut harness, "OK");
    click(&mut harness, "Close layered.aseprite");
    app_mut(&mut harness, &|app| app.open(file.clone()));
    assert_eq!(app(&harness).document().sprite(), &sprite);
    std::fs::remove_dir_all(&folder).unwrap();
}

#[test]
fn images_of_other_formats() {
    use sqb_core::{GifOptions, ImageFormat, decode_image, encode_gif};
    let folder = std::env::temp_dir().join(format!("sqb-images-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let mut harness = harness();
    let app_mut = |harness: &mut Harness<'static, Option<App>>, run: &dyn Fn(&mut App)| {
        run(harness.state_mut().as_mut().unwrap());
        harness.run();
    };
    stroke(&mut harness, (3, 3), (9, 9));
    let artwork = app(&harness).document().sprite().flatten(0);
    for extension in ["png", "bmp", "tga", "QOI"] {
        let file = folder.join(format!("flat.{extension}"));
        app_mut(&mut harness, &|app| assert!(app.save(Some(file.clone()))));
        press(&mut harness, Modifiers::COMMAND, Key::W);
        app_mut(&mut harness, &|app| app.open(file.clone()));
        assert_eq!(app(&harness).document().sprite().flatten(0), artwork, "{extension}");
        assert!(!app(&harness).document().is_modified());
    }

    // Indexed ones keep their palette, with what is transparent.
    convert_to_indexed(&mut harness);
    let indexed = app(&harness).document().sprite().clone();
    for extension in ["png", "tga"] {
        let file = folder.join(format!("indexed.{extension}"));
        app_mut(&mut harness, &|app| assert!(app.save(Some(file.clone()))));
        press(&mut harness, Modifiers::COMMAND, Key::W);
        app_mut(&mut harness, &|app| app.open(file.clone()));
        assert_eq!(app(&harness).document().sprite(), &indexed, "{extension}");
    }
    // Their palettes can be used in other sprites.
    new_sprite(&mut harness, "16");
    app_mut(&mut harness, &|app| app.load_palette(&folder.join("indexed.png")));
    assert_eq!(palette(&harness), indexed.palette());

    // Animations come with their timeline.
    press(&mut harness, Modifiers::ALT, Key::N);
    stroke(&mut harness, (1, 1), (5, 1));
    let animated = app(&harness).document().sprite().clone();
    let gif = folder.join("walk.gif");
    let bytes = encode_gif(&animated, &[0, 1], &GifOptions::default()).unwrap();
    std::fs::write(&gif, &bytes).unwrap();
    app_mut(&mut harness, &|app| app.open(gif.clone()));
    assert_eq!(tabs(&harness).last().unwrap(), "walk.gif");
    let sprite = app(&harness).document().sprite();
    assert!(sprite.is_indexed() && sprite.frames().len() == 2);
    assert_eq!(sprite.flatten(1), animated.flatten(1));
    // As a picture to go by, it is just the first frame.
    app_mut(&mut harness, &|app| app.add_reference(&gif));
    assert_eq!(layer_names(&harness), ["walk", "Layer 1"]);

    // One that has another format than its name says could be saved over.
    let wrong = folder.join("walk.png");
    std::fs::write(&wrong, &bytes).unwrap();
    app_mut(&mut harness, &|app| app.open(wrong.clone()));
    click(&mut harness, "OK");
    assert_eq!(tabs(&harness).last().unwrap(), "walk copy.aseprite");
    let (format, _) = decode_image(&std::fs::read(&wrong).unwrap(), "png").unwrap();
    assert_eq!(format, ImageFormat::Gif);

    std::fs::write(folder.join("half.gif"), &bytes[..bytes.len() / 2]).unwrap();
    let count = app(&harness).project_count();
    app_mut(&mut harness, &|app| app.open(folder.join("half.gif")));
    harness.get_by_label_contains("damaged or cut off");
    click(&mut harness, "OK");
    assert_eq!(app(&harness).project_count(), count);
    std::fs::remove_dir_all(&folder).unwrap();
}

/// A file that is dropped on the window.
#[derive(Debug)]
struct Dropped(std::path::PathBuf);

impl DroppedFile for Dropped {
    fn path(&self) -> &std::path::Path {
        &self.0
    }

    fn bytes(&self) -> Result<Vec<u8>, String> {
        std::fs::read(&self.0).map_err(|error| error.to_string())
    }
}

/// Drops files on the window.
fn drop_files(harness: &mut Harness<'_, Option<App>>, paths: &[std::path::PathBuf]) {
    let hovered = |path: &std::path::PathBuf| HoveredFile { path: Some(path.clone()), ..Default::default() };
    harness.input_mut().hovered_files = paths.iter().map(hovered).collect();
    // It keeps painting while something is held over it.
    harness.run_steps(2);
    let input = harness.input_mut();
    input.hovered_files.clear();
    input.dropped_files.clear();
    for path in paths {
        input.dropped_files.push(std::sync::Arc::new(Dropped(path.clone())));
    }
    harness.run();
}

#[test]
fn dropped_files_are_opened() {
    let folder = art_folder("drop-files");
    let file = |name: &str| folder.join(name);
    let png = sqb_core::encode_png(&sqb_core::Image::new(20, 10)).unwrap();
    std::fs::write(file("sky.png"), png).unwrap();
    let mut harness = harness();
    drop_files(&mut harness, &[file("dusk.hex"), file("hero.aseprite"), file("sky.png")]);
    assert_eq!(tabs(&harness), ["hero.aseprite", "sky.png"]);
    assert!(app(&harness).preview_tab().is_none());
    // The colors go to the last one.
    let colors = [[0x10, 0x20, 0x30, 0xff], [0xff, 0x80, 0x40, 0xff]];
    assert_eq!(palette(&harness), colors);
    click(&mut harness, "hero.aseprite");
    assert_ne!(palette(&harness), colors);

    // Those that are open already have their tab. Others say what is wrong.
    drop_files(&mut harness, &[file("notes.txt"), file("sky.png")]);
    harness.get_by_label_contains("not a sprite or an image");
    click(&mut harness, "OK");
    assert_eq!((app(&harness).project_count(), app(&harness).active_project()), (2, 1));

    // Dialogs come first.
    press(&mut harness, Modifiers::COMMAND, Key::N);
    drop_files(&mut harness, &[file("enemies/bat.aseprite")]);
    assert_eq!(app(&harness).project_count(), 2);
    click(&mut harness, "Cancel");

    drop_files(&mut harness, std::slice::from_ref(&folder));
    assert_eq!(app(&harness).folder(), Some(folder.as_path()));
    wait_for_files(&mut harness, &["enemies", "dusk.hex", "hero.aseprite", "sky.png"]);
    std::fs::remove_dir_all(&folder).unwrap();
}

#[test]
fn files_of_the_command_line_are_opened() {
    let folder = Folder::new("given-files");
    let mut harness = harness();
    // From where the program was started, which is this crate for tests.
    let paths = ["assets/icon.png".into(), "nowhere.png".into(), folder.0.clone()];
    harness.state_mut().as_mut().unwrap().open_given(paths.to_vec());
    harness.run();
    assert_eq!(tabs(&harness), ["icon.png"]);
    assert_eq!(app(&harness).folder(), Some(folder.0.as_path()));
    harness.get_by_label_contains("nowhere.png");
    click(&mut harness, "OK");
}

#[test]
fn numbered_images_can_be_an_animation() {
    let folder = Folder::new("numbered");
    let mut harness = harness();
    let file = |name: &str| folder.0.join(name);
    for (width, name) in [(8, "walk_01.png"), (8, "walk_02.png"), (12, "walk_03.png"), (8, "walk_05.png")] {
        let image = sqb_core::Image::from_pixels(width, 8, vec![[width as u8, 0, 0, 255]; 8 * width as usize]);
        std::fs::write(file(name), sqb_core::encode_png(&image).unwrap()).unwrap();
    }
    let frames = |harness: &Harness<'_, Option<App>>| {
        let sprite = app(harness).document().sprite();
        (sprite.width(), sprite.frames().len(), sprite.frames()[0].duration_ms)
    };
    drop_files(&mut harness, &[file("walk_02.png")]);
    harness.get_by_label("3 images, from walk_01.png to walk_03.png, have numbers that follow each other.");
    type_into(&mut harness, Role::SpinButton, "Duration of each frame", "80");
    click(&mut harness, "Open Animation");
    assert_eq!(tabs(&harness), ["walk.aseprite"]);
    assert_eq!(frames(&harness), (12, 3, 80));
    assert_eq!(app(&harness).document().sprite().flatten(2).get(11, 7), Some([12, 0, 0, 255]));

    // Or just the one, with its own file. Then there is nothing to ask.
    drop_files(&mut harness, &[file("walk_02.png")]);
    click(&mut harness, "Only This One");
    assert_eq!(tabs(&harness), ["walk.aseprite", "walk_02.png"]);
    drop_files(&mut harness, &[file("walk_02.png"), file("walk_05.png")]);
    assert_eq!(tabs(&harness), ["walk.aseprite", "walk_02.png", "walk_05.png"]);
    press(&mut harness, Modifiers::COMMAND, Key::W);
    click(&mut harness, "Close walk_02.png");

    // Of several, it is about those, and asks once.
    drop_files(&mut harness, &[file("walk_03.png"), file("walk_02.png")]);
    harness.get_by_label("2 images, from walk_02.png to walk_03.png, have numbers that follow each other.");
    click(&mut harness, "Separately");
    assert_eq!(tabs(&harness), ["walk.aseprite", "walk_03.png", "walk_02.png"]);
    for name in ["walk_02.png", "walk_03.png"] {
        click(&mut harness, &format!("Close {name}"));
    }

    // A broken one says which it is, and nothing opens.
    std::fs::write(file("walk_03.png"), "half").unwrap();
    drop_files(&mut harness, &[file("walk_01.png")]);
    click(&mut harness, "Open Animation");
    harness.get_by_label_contains("walk_03.png");
    click(&mut harness, "OK");
    assert_eq!(app(&harness).project_count(), 1);
    // The range can leave it out.
    drop_files(&mut harness, &[file("walk_01.png")]);
    type_into(&mut harness, Role::SpinButton, "To number", "2");
    press(&mut harness, Modifiers::NONE, Key::Enter);
    assert_eq!(tabs(&harness), ["walk.aseprite", "walk 2.aseprite"]);
    assert_eq!(frames(&harness), (8, 2, 100));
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
fn layers_are_clipped_to_the_one_below() {
    let mut harness = harness();
    let shown = |harness: &Harness<'_, Option<App>>, x| app(harness).document().sprite().color_at(0, x, 6);
    let clipped = |harness: &Harness<'_, Option<App>>| -> Vec<bool> {
        app(harness).document().sprite().layers().iter().map(|layer| layer.is_clipped()).collect()
    };
    let color = Some(app(&harness).primary());
    let shortcut = Modifiers::COMMAND | Modifiers::ALT;
    stroke(&mut harness, (4, 6), (9, 6));
    // There is nothing below the first one.
    press(&mut harness, shortcut, Key::G);
    assert_eq!(clipped(&harness), [false]);

    click(&mut harness, "New layer");
    stroke(&mut harness, (8, 6), (14, 6));
    assert_eq!(shown(&harness, 12), color);
    press(&mut harness, shortcut, Key::G);
    // Said only the first time.
    assert!(harness.query_by_label_contains("Clipped layers only show").is_some());
    press(&mut harness, Modifiers::NONE, Key::Escape);
    assert!(harness.query_by_label_contains("Clipped layers only show").is_none());
    assert_eq!((clipped(&harness), shown(&harness, 8), shown(&harness, 12)), (vec![false, true], color, Some(TRANSPARENT)));
    press(&mut harness, shortcut, Key::G);
    assert_eq!((clipped(&harness), shown(&harness, 12)), (vec![false; 2], color));
    right_click_on(&mut harness, "Layer 2");
    entry(&mut harness, "Clip to Layer Below");
    assert!(harness.query_by_label_contains("Clipped layers only show").is_none());
    assert_eq!(clipped(&harness), [false, true]);

    click(&mut harness, "New layer");
    if let Some(folder) = std::env::var_os("SQB_SCREENSHOTS") {
        harness.render().unwrap().save(std::path::Path::new(&folder).join("clipped-layers.png")).unwrap();
    }
    // Holding a base without moving it leaves everything where it is.
    let pos = harness.get_by_label("Layer 1").rect().center();
    button(&mut harness, pos, true);
    for y in [8.0, 0.0] {
        harness.event(Event::PointerMoved(pos + Vec2::new(0.0, y)));
        harness.run();
    }
    button(&mut harness, pos, false);
    assert_eq!(layer_names(&harness), ["Layer 1", "Layer 2", "Layer 3"]);
    // Going up, it takes along what is clipped to it.
    drag(&mut harness, "Layer 1", "Layer 2");
    assert_eq!(layer_names(&harness), ["Layer 3", "Layer 1", "Layer 2"]);
    assert_eq!((clipped(&harness), app(&harness).selected_layers()), (vec![false, false, true], vec![1]));
    // Through the stack and out again, then only into it.
    drag(&mut harness, "Layer 3", "Layer 2");
    assert_eq!((layer_names(&harness).join(" ").as_str(), clipped(&harness)), ("Layer 1 Layer 2 Layer 3", vec![false, true, false]));
    drag(&mut harness, "Layer 3", "Layer 2");
    assert_eq!((layer_names(&harness).join(" ").as_str(), clipped(&harness)), ("Layer 1 Layer 3 Layer 2", vec![false, true, true]));
    press(&mut harness, Modifiers::COMMAND, Key::Z);
    assert_eq!(clipped(&harness), [false, true, false]);

    // Cutting and pasting the base brings all of it back, once.
    click(&mut harness, "Layer 1");
    clipboard(&mut harness, Event::Cut);
    assert_eq!(layer_names(&harness), ["Layer 3"]);
    clipboard(&mut harness, Event::Paste("text".into()));
    assert_eq!((layer_names(&harness).join(" ").as_str(), clipped(&harness)), ("Layer 3 Layer 1 Layer 2", vec![false, false, true]));
}

#[test]
fn several_layers_at_once() {
    let mut harness = harness();
    for _ in 0..4 {
        click(&mut harness, "New layer");
    }
    let click_with = |harness: &mut Harness<'_, Option<App>>, modifiers: Modifiers, label: &str| {
        harness.get_by_label(label).click_modifiers(modifiers);
        harness.run();
    };
    let selected = |harness: &Harness<'_, Option<App>>| app(harness).selected_layers();
    click(&mut harness, "Layer 2");
    click_with(&mut harness, Modifiers::SHIFT, "Layer 4");
    assert_eq!(selected(&harness), [1, 2, 3]);
    // The timeline has the same ones.
    let cels = app(&harness).selected_cels();
    assert_eq!(cels.layers(), 1..=3);
    click_with(&mut harness, Modifiers::COMMAND, "Layer 3");
    assert_eq!(selected(&harness), [1, 3]);
    click_with(&mut harness, Modifiers::COMMAND, "Layer 1");
    assert_eq!(selected(&harness), [0, 1, 3]);
    // The active one can be taken out, but another one takes its place.
    click_with(&mut harness, Modifiers::COMMAND, "Layer 1");
    assert_eq!((selected(&harness), app(&harness).document().active_layer()), (vec![1, 3], 1));

    drag(&mut harness, "Layer 4", "Layer 5");
    assert_eq!(layer_names(&harness), ["Layer 1", "Layer 3", "Layer 5", "Layer 2", "Layer 4"]);
    assert_eq!(selected(&harness), [3, 4]);
    press(&mut harness, Modifiers::SHIFT, Key::X);
    let visible = |harness: &Harness<'_, Option<App>>| -> Vec<bool> {
        app(harness).document().sprite().layers().iter().map(|layer| layer.visible).collect()
    };
    assert_eq!(visible(&harness), [true, true, true, false, false]);
    press(&mut harness, Modifiers::SHIFT, Key::X);
    press(&mut harness, Modifiers::ALT, Key::X);
    assert_eq!(visible(&harness), [false, false, false, true, true]);
    click_with(&mut harness, Modifiers::ALT, "Show Layer 1");
    assert_eq!(visible(&harness), [true, false, false, false, false]);
    click_with(&mut harness, Modifiers::ALT, "Hide Layer 1");
    assert_eq!(visible(&harness), [true; 5]);

    // The menu and the key clear the same layers.
    click(&mut harness, "Layer 2");
    stroke(&mut harness, (4, 4), (4, 4));
    click_with(&mut harness, Modifiers::SHIFT, "Layer 4");
    right_click_on(&mut harness, "Layer 4");
    entry(&mut harness, "Clear Artwork");
    assert!(app(&harness).document().sprite().layers()[3].cel(0).is_blank());

    right_click_on(&mut harness, "Layer 4");
    entry(&mut harness, "Duplicate Layers");
    assert_eq!(selected(&harness), [4, 6]);
    press(&mut harness, Modifiers::COMMAND, Key::Backspace);
    assert_eq!(layer_names(&harness).len(), 5);
    press(&mut harness, Modifiers::COMMAND, Key::Z);
    press(&mut harness, Modifiers::COMMAND, Key::Z);

    // One click on any of them selects only that.
    click(&mut harness, "Layer 4");
    click_with(&mut harness, Modifiers::SHIFT, "Layer 2");
    click(&mut harness, "Layer 4");
    assert_eq!(selected(&harness), [4]);
    click_with(&mut harness, Modifiers::SHIFT, "Layer 2");
    press(&mut harness, Modifiers::COMMAND, Key::G);
    assert_eq!(selected(&harness), [5]);
    assert_eq!(app(&harness).document().sprite().contents(5), 3..5);
}

#[test]
fn merging_layers_and_making_them_from_artwork() {
    let mut harness = harness();
    stroke(&mut harness, (4, 4), (10, 4));
    press(&mut harness, Modifiers::COMMAND, Key::A);
    press(&mut harness, Modifiers::COMMAND | Modifiers::SHIFT, Key::J);
    let blank = |harness: &Harness<'_, Option<App>>| -> Vec<bool> {
        let layers = app(harness).document().sprite().layers();
        layers.iter().map(|layer| layer.cel(0).is_blank()).collect()
    };
    assert_eq!(blank(&harness), [true, false]);
    press(&mut harness, Modifiers::COMMAND, Key::J);
    assert_eq!(blank(&harness), [true, false, false]);
    // Without a selection it copies the layer.
    press(&mut harness, Modifiers::COMMAND, Key::D);
    press(&mut harness, Modifiers::COMMAND, Key::J);
    assert_eq!(layer_names(&harness), ["Layer 1", "Layer 2", "Layer 3", "Layer 3 copy"]);

    press(&mut harness, Modifiers::ALT, Key::E);
    assert_eq!(layer_names(&harness), ["Layer 1", "Layer 2", "Layer 3"]);
    click(&mut harness, "Hide Layer 2");
    menu(&mut harness, "Layer", "Flatten Visible Layers");
    assert_eq!(layer_names(&harness), ["Layer 2", "Flattened"]);
    menu(&mut harness, "Layer", "Flatten and Drop Hidden Layers");
    assert_eq!((layer_names(&harness), blank(&harness)), (vec!["Flattened".to_owned()], vec![false]));
}

#[test]
fn the_background_has_no_holes() {
    let pixel = |harness: &Harness<'_, Option<App>>, x: i32, y: i32| {
        app(harness).document().active_cel().get(x, y).unwrap()
    };
    let mut harness = harness();
    stroke(&mut harness, (4, 4), (10, 4));
    let color = app(&harness).primary();
    click(&mut harness, "New layer");
    menu(&mut harness, "Layer", "Convert to Background");
    assert_eq!(layer_names(&harness), ["Background", "Layer 1"]);
    let background = pixel(&harness, 0, 0);
    assert!(background[3] == 255 && background != color);

    // It stays below the others.
    drag(&mut harness, "Background", "Layer 1");
    drag(&mut harness, "Layer 1", "Background");
    assert_eq!(layer_names(&harness), ["Background", "Layer 1"]);
    click(&mut harness, "Background");
    press(&mut harness, Modifiers::COMMAND, Key::G);
    assert_eq!(layer_names(&harness).len(), 2);

    // The eraser draws with the other color, whichever that is now.
    stroke(&mut harness, (20, 20), (20, 20));
    press(&mut harness, Modifiers::NONE, Key::E);
    stroke(&mut harness, (20, 20), (20, 20));
    assert_eq!(pixel(&harness, 20, 20), background);
    press(&mut harness, Modifiers::NONE, Key::X);
    stroke(&mut harness, (21, 20), (21, 20));
    assert_eq!(pixel(&harness, 21, 20), color);

    menu(&mut harness, "Layer", "Convert to Normal Layer");
    assert_eq!(layer_names(&harness), ["Layer 2", "Layer 1"]);
    stroke(&mut harness, (21, 20), (21, 20));
    assert_eq!(pixel(&harness, 21, 20), TRANSPARENT);
}

/// A sprite with a background, a reference and some artwork, and two frames.
fn with_reference() -> Harness<'static, Option<App>> {
    let file = std::env::temp_dir().join(format!("sqb-reference-{:?}.png", std::thread::current().id()));
    let bounds = (64, 32);
    let pixels = (0..bounds.0 * bounds.1).map(|i| {
        let (x, y) = (i % bounds.0, i / bounds.0);
        if (x / 4 + y / 4) % 2 == 0 { [40, 120, 200, 255] } else { [x as u8 * 4, 200, y as u8 * 8, 255] }
    });
    let image = sqb_core::Image::from_pixels(bounds.0, bounds.1, pixels.collect());
    std::fs::write(&file, sqb_core::encode_png(&image).unwrap()).unwrap();
    let mut harness = harness();
    stroke(&mut harness, (6, 6), (25, 12));
    click(&mut harness, "New layer");
    menu(&mut harness, "Layer", "Convert to Background");
    press(&mut harness, Modifiers::ALT, Key::N);
    click(&mut harness, "Layer 1");
    press(&mut harness, Modifiers::NONE, Key::V);
    for _ in 0..4 {
        press(&mut harness, Modifiers::NONE, Key::ArrowDown);
    }
    harness.state_mut().as_mut().unwrap().add_reference(&file);
    harness.run();
    std::fs::remove_file(&file).unwrap();
    harness
}

#[test]
fn references_can_be_moved_and_scaled() {
    let mut harness = with_reference();
    let layers = layer_names(&harness);
    assert_eq!((layers.len(), layers[0].as_str(), layers[2].as_str()), (3, "Background", "Layer 1"));
    assert_eq!(app(&harness).tool(), Tool::Move);
    let area = |harness: &Harness<'_, Option<App>>| {
        let area = app(harness).document().reference_area().unwrap();
        (area.x, area.y, area.width, area.height)
    };
    assert_eq!(area(&harness), (0.0, 8.0, 32.0, 16.0));
    let before = app(&harness).document().sprite().flatten(1);
    stroke(&mut harness, (10, 15), (12, 12));
    assert_eq!(area(&harness), (2.0, 5.0, 32.0, 16.0));
    press(&mut harness, Modifiers::COMMAND, Key::Z);

    // The lower right corner, to half the size.
    let half = Vec2::splat(app(&harness).sprite_rect().width() / 64.0);
    let (from, to) = (at(&harness, 31, 23) + half, at(&harness, 15, 15) + half);
    drag_to(&mut harness, from, to);
    let (x, y, width, height) = area(&harness);
    assert_eq!((x, y), (0.0, 8.0));
    assert!((width - 16.0).abs() < 0.2 && (height - 8.0).abs() < 0.1, "{width} {height}");
    menu(&mut harness, "Layer", "Fit Reference to Canvas");
    assert_eq!(area(&harness), (0.0, 8.0, 32.0, 16.0));

    // It cannot be drawn on, and is not part of the picture.
    press(&mut harness, Modifiers::NONE, Key::B);
    stroke(&mut harness, (3, 3), (9, 3));
    assert_eq!(app(&harness).document().sprite().flatten(1), before);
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
    point(&mut harness, 30, 30);
    harness.get_by_label("On tile 1 X");
    point(&mut harness, 12, 12);
    harness.get_by_label("On tile 1");
    point(&mut harness, 28, 12);
    harness.get_by_label("No tile");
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
fn modes_for_drawing_on_tiles() {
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
    stroke(&mut harness, (9, 2), (11, 2));
    assert_eq!(tiles(&harness), 2);

    // The same two places, but only one changes.
    click(&mut harness, "Layer");
    harness.get_by_role_and_label(Role::Button, "Tileset").click();
    harness.run();
    click(&mut harness, "Automatic Tiles");
    press(&mut harness, Modifiers::NONE, Key::Escape);
    stroke(&mut harness, (1, 5), (3, 5));
    assert_eq!((shown(&harness, 1, 5), shown(&harness, 9, 5)), (Some(color), Some(TRANSPARENT)));
    assert_eq!(tiles(&harness), 3);
    stroke(&mut harness, (9, 5), (11, 5));
    assert_eq!(tiles(&harness), 2);

    click(&mut harness, "What drawing does to the tiles");
    click(&mut harness, "Only Edit Tiles");
    stroke(&mut harness, (6, 6), (20, 6));
    assert_eq!((shown(&harness, 9, 6), shown(&harness, 17, 6)), (Some(color), Some(TRANSPARENT)));
    assert_eq!(tiles(&harness), 2);

    click(&mut harness, "What drawing does to the tiles");
    click(&mut harness, "Always Add Tiles");
    stroke(&mut harness, (1, 0), (1, 0));
    assert_eq!((tiles(&harness), shown(&harness, 9, 0)), (3, Some(TRANSPARENT)));

    // It is kept.
    let mut storage = Memory::default();
    eframe::App::save(harness.state_mut().as_mut().unwrap(), &mut storage);
    let mut second = self::harness();
    second.state_mut().as_mut().unwrap().restore(&storage);
    click(&mut second, "New tilemap layer");
    click(&mut second, "Create");
    click(&mut second, "What drawing does to the tiles");
    let entry = second.get_by_role_and_label(Role::CheckBox, "Always Add Tiles");
    assert_eq!(entry.accesskit_node().toggled(), Some(Toggled::True));
}

#[test]
fn tilesets_have_a_name_and_a_first_number() {
    let mut harness = harness();
    click(&mut harness, "New tilemap layer");
    click(&mut harness, "Create");
    stroke(&mut harness, (1, 2), (3, 2));
    stroke(&mut harness, (17, 2), (17, 2));
    click(&mut harness, "Tiles");
    click(&mut harness, "Tileset menu");
    entry(&mut harness, "Tileset Properties");
    type_into(&mut harness, Role::TextInput, "Name", "Walls");
    type_into(&mut harness, Role::SpinButton, "Number of the first tile", "0");
    press(&mut harness, Modifiers::NONE, Key::Enter);
    let set = |harness: &Harness<'_, Option<App>>| app(harness).document().sprite().tilesets()[0].properties();
    assert_eq!((set(&harness).name.as_str(), set(&harness).first_number), ("Walls", 0));
    harness.get_by_label("Walls");
    harness.get_by_label("Tile 0");
    harness.get_by_label("Tile 1");
    press(&mut harness, Modifiers::COMMAND, Key::Z);
    assert_eq!((set(&harness).name.as_str(), set(&harness).first_number), ("Tileset 1", 1));
}

/// A sprite with a tilemap whose tiles are only in another file.
fn linked_tileset(file: &str) -> Vec<u8> {
    let mut bytes = vec![0; 128];
    // One frame of 32 x 32 pixels, in RGB.
    for (at, value) in [(4, 0xE0), (5, 0xA5), (6, 1), (8, 32), (10, 32), (12, 32), (14, 1)] {
        bytes[at] = value;
    }
    // One entry, number 1, for a tileset.
    let mut files = vec![1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0, file.len() as u8, 0];
    files.extend(file.bytes());
    // Three tiles of 8 x 8 without their pixels.
    let mut tileset = vec![0, 0, 0, 0, 5, 0, 0, 0, 3, 0, 0, 0, 8, 0, 8, 0, 1, 0];
    tileset.extend([0; 14]);
    tileset.extend([1, 0, b'W', 1, 0, 0, 0, 0, 0, 0, 0]);
    let layer = vec![3, 0, 2, 0, 0, 0, 0, 0, 0, 0, 0, 0, 255, 0, 0, 0, 1, 0, b'M', 0, 0, 0, 0];
    let chunks = [(0x2008_u16, files), (0x2023, tileset), (0x2004, layer)];
    let size: usize = chunks.iter().map(|(_, body)| 6 + body.len()).sum();
    bytes.extend((16 + size as u32).to_le_bytes());
    bytes.extend([0xFA, 0xF1, 3, 0, 100, 0, 0, 0, 3, 0, 0, 0]);
    for (kind, body) in chunks {
        bytes.extend((6 + body.len() as u32).to_le_bytes());
        bytes.extend(kind.to_le_bytes());
        bytes.extend(body);
    }
    bytes
}

#[test]
fn tiles_of_other_files_are_missing_but_stay_linked() {
    let folder = Folder::new("linked-tileset");
    let file = folder.0.join("level.aseprite");
    std::fs::write(&file, linked_tileset("../walls.aseprite")).unwrap();
    let mut harness = harness();
    harness.state_mut().as_mut().unwrap().open(file.clone());
    harness.run();
    harness.get_by_label_contains("Saving keeps the link.\n\n../walls.aseprite");
    shot(&mut harness, "linked-tileset.png");
    click(&mut harness, "OK");
    // It is no copy.
    assert_eq!(tabs(&harness), ["level.aseprite"]);
    stroke(&mut harness, (1, 1), (1, 1));
    press(&mut harness, Modifiers::COMMAND, Key::S);
    let saved = sqb_core::decode_aseprite(&std::fs::read(&file).unwrap()).unwrap();
    assert_eq!(saved.sprite.tilesets()[0].external_file(), Some("../walls.aseprite"));
    assert!(saved.sprite == *app(&harness).document().sprite());

    click(&mut harness, "Layer");
    harness.get_by_role_and_label(Role::Button, "Tileset").click();
    harness.run();
    entry(&mut harness, "Tileset Properties");
    harness.get_by_label("../walls.aseprite");
    shot(&mut harness, "linked-tileset-properties.png");
}

#[test]
fn flipped_tiles_are_reused_if_wanted() {
    let mut harness = harness();
    stroke(&mut harness, (0, 2), (3, 2));
    stroke(&mut harness, (12, 2), (15, 2));
    let picture = app(&harness).document().sprite().flatten(0);
    let tiles = |harness: &Harness<'_, Option<App>>| {
        app(harness).document().sprite().tilesets()[0].tiles().len()
    };
    menu(&mut harness, "Layer", "Convert to Tilemap");
    click(&mut harness, "8");
    click(&mut harness, "Left / right");
    click(&mut harness, "Convert");
    assert_eq!((tiles(&harness), app(&harness).document().sprite().flatten(0)), (2, picture));

    click(&mut harness, "Layer");
    harness.get_by_role_and_label(Role::Button, "Tileset").click();
    harness.run();
    entry(&mut harness, "Tileset Properties");
    let checked = |harness: &Harness<'_, Option<App>>, label: &str| {
        harness.get_by_role_and_label(Role::CheckBox, label).accesskit_node().toggled() == Some(Toggled::True)
    };
    assert!(checked(&harness, "Left / right") && !checked(&harness, "Up / down"));
    click(&mut harness, "Left / right");
    click(&mut harness, "Up / down");
    click(&mut harness, "Apply");
    // Only in the direction that is on now.
    stroke(&mut harness, (0, 21), (3, 21));
    assert_eq!(tiles(&harness), 2);
    stroke(&mut harness, (20, 22), (20, 23));
    stroke(&mut harness, (27, 22), (27, 23));
    assert_eq!(tiles(&harness), 4);
}

/// A tilemap with tiles of different colors, from those of the palette on.
fn tiles_to_arrange(harness: &mut Harness<'static, Option<App>>, count: usize) -> Vec<[u8; 4]> {
    let colors = palette(harness)[8..8 + count].to_vec();
    click(harness, "New tilemap layer");
    click(harness, "8");
    click(harness, "Create");
    for place in 0..count {
        click_color(harness, 8 + place, Modifiers::NONE);
        let at = (8 * (place as i32 % 4), 8 * (place as i32 / 4));
        stroke(harness, at, at);
    }
    click(harness, "Tiles");
    assert_eq!(tile_colors(harness), colors);
    colors
}

/// Those of the first pixels.
fn tile_colors(harness: &Harness<'_, Option<App>>) -> Vec<[u8; 4]> {
    let tiles = app(harness).document().sprite().tilesets()[0].tiles();
    tiles[1..].iter().map(|tile| tile.pixels()[0]).collect()
}

fn click_tile(harness: &mut Harness<'_, Option<App>>, number: usize, modifiers: Modifiers) {
    let pos = harness.get_by_label(&format!("Tile {number}")).rect().center();
    harness.event(Event::ModifiersChanged(modifiers));
    for pressed in [true, false] {
        harness.event(Event::PointerMoved(pos));
        harness.event(Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers });
        harness.run();
    }
    harness.event(Event::ModifiersChanged(Modifiers::NONE));
    harness.run();
}

#[test]
fn selecting_several_tiles() {
    let mut harness = harness();
    let colors = tiles_to_arrange(&mut harness, 8);
    let chosen = |harness: &Harness<'_, Option<App>>| app(harness).selected_tiles();
    // A click is for placing, and the first of several.
    click_tile(&mut harness, 2, Modifiers::NONE);
    assert_eq!(chosen(&harness), []);
    click_tile(&mut harness, 4, Modifiers::COMMAND);
    assert_eq!(chosen(&harness), [2, 4]);
    click_tile(&mut harness, 7, Modifiers::SHIFT);
    assert_eq!(chosen(&harness), [4, 5, 6, 7]);
    let from = harness.get_by_label("Tile 3").rect().center();
    let to = harness.get_by_label("Tile 1").rect().center();
    drag_to(&mut harness, from, to);
    assert_eq!(chosen(&harness), [1, 2, 3]);
    let below = harness.get_by_label("Tile 6").rect().center() + Vec2::new(0.0, 60.0);
    button(&mut harness, below, true);
    button(&mut harness, below, false);
    assert_eq!(chosen(&harness), []);

    // Deleting takes them off the canvas. After drawing, the keys are for that.
    click_tile(&mut harness, 1, Modifiers::COMMAND);
    click_tile(&mut harness, 3, Modifiers::COMMAND);
    press(&mut harness, Modifiers::NONE, Key::Delete);
    assert_eq!(tile_colors(&harness), [&colors[1..2], &colors[3..]].concat());
    let shown = |harness: &Harness<'_, Option<App>>, x| app(harness).document().sprite().color_at(0, x, 0);
    assert_eq!([shown(&harness, 0), shown(&harness, 8)], [Some(TRANSPARENT), Some(colors[1])]);
    // Not even the artwork, by pressing it once more.
    press(&mut harness, Modifiers::NONE, Key::Delete);
    assert_eq!(tile_colors(&harness).len(), 6);
    assert!(!app(&harness).document().active_cel().is_blank());
    press(&mut harness, Modifiers::COMMAND, Key::Z);
    assert_eq!((tile_colors(&harness), shown(&harness, 0)), (colors.clone(), Some(colors[0])));
    press(&mut harness, Modifiers::COMMAND, Key::A);
    assert_eq!(chosen(&harness).len(), 8);
    press(&mut harness, Modifiers::COMMAND, Key::D);
    assert_eq!(chosen(&harness), []);
    click_tile(&mut harness, 5, Modifiers::COMMAND);
    stroke(&mut harness, (2, 26), (2, 26));
    press(&mut harness, Modifiers::NONE, Key::Delete);
    assert_eq!(tile_colors(&harness), colors);
    assert!(app(&harness).document().active_cel().is_blank());
}

#[test]
fn moving_and_copying_tiles_by_dragging() {
    let mut harness = harness();
    let colors = tiles_to_arrange(&mut harness, 6);
    let place = |harness: &Harness<'_, Option<App>>, number: usize| {
        harness.get_by_label(&format!("Tile {number}")).rect().center()
    };
    let picture = |harness: &Harness<'_, Option<App>>| app(harness).document().sprite().flatten(0);
    let (gap, shown) = (Vec2::new(12.0, 0.0), picture(&harness));
    click_tile(&mut harness, 4, Modifiers::COMMAND);
    click_tile(&mut harness, 6, Modifiers::COMMAND);
    let (from, to) = (place(&harness, 6), place(&harness, 1) - gap);
    drag_to(&mut harness, from, to);
    let moved: Vec<_> = [3, 5, 0, 1, 2, 4].map(|index: usize| colors[index]).into();
    assert_eq!((tile_colors(&harness), picture(&harness)), (moved, shown.clone()));
    assert_eq!(app(&harness).selected_tiles(), [1, 2]);
    press(&mut harness, Modifiers::COMMAND, Key::Z);
    assert_eq!((tile_colors(&harness), picture(&harness)), (colors.clone(), shown.clone()));

    // One that was clicked to place it moves alone, and is still the one to place.
    click_tile(&mut harness, 2, Modifiers::NONE);
    let (from, to) = (place(&harness, 2), place(&harness, 4) + gap);
    drag_to(&mut harness, from, to);
    let moved: Vec<_> = [0, 2, 3, 1, 4, 5].map(|index: usize| colors[index]).into();
    assert_eq!((tile_colors(&harness), picture(&harness)), (moved, shown.clone()));
    stroke(&mut harness, (1, 25), (1, 25));
    assert_eq!(picture(&harness).get(0, 24), Some(colors[1]));
    press(&mut harness, Modifiers::COMMAND, Key::Z);
    press(&mut harness, Modifiers::COMMAND, Key::Z);

    // With Alt they are copied.
    click_tile(&mut harness, 5, Modifiers::COMMAND);
    let (from, to) = (place(&harness, 5), place(&harness, 1) - gap);
    drag_colors(&mut harness, from, to, Modifiers::ALT);
    assert_eq!((tile_colors(&harness), picture(&harness)), ([&colors[4..5], &colors].concat(), shown));
}

#[test]
fn unused_tiles_can_be_selected_and_deleted() {
    let mut harness = harness();
    let colors = tiles_to_arrange(&mut harness, 5);
    let select = |harness: &mut Harness<'_, Option<App>>, label: &str| {
        click(harness, "Tileset menu");
        harness.get_by_role_and_label(Role::Button, "Selected Tiles").click();
        harness.run();
        entry(harness, label);
    };
    select(&mut harness, "Select Unused Tiles");
    harness.get_by_label("All tiles are used.");
    click(&mut harness, "OK");
    // The first two are gone from the canvas, by placing others there.
    click_tile(&mut harness, 5, Modifiers::NONE);
    stroke(&mut harness, (1, 1), (9, 1));
    select(&mut harness, "Select Used Tiles");
    assert_eq!(app(&harness).selected_tiles(), [3, 4, 5]);
    select(&mut harness, "Select Unused Tiles");
    assert_eq!(app(&harness).selected_tiles(), [1, 2]);
    press(&mut harness, Modifiers::NONE, Key::Delete);
    assert_eq!(tile_colors(&harness), colors[2..]);
    assert_eq!(app(&harness).document().sprite().color_at(0, 0, 0), Some(colors[4]));
}

#[test]
fn tiles_on_the_clipboard() {
    let mut harness = harness();
    let colors = tiles_to_arrange(&mut harness, 5);
    let paste = |harness: &mut Harness<'_, Option<App>>| {
        harness.event(Event::Paste(String::new()));
        harness.run();
    };
    click_tile(&mut harness, 2, Modifiers::COMMAND);
    click_tile(&mut harness, 3, Modifiers::COMMAND);
    harness.event(Event::Cut);
    harness.run();
    assert_eq!(tile_colors(&harness), [colors[0], colors[3], colors[4]]);
    click_tile(&mut harness, 1, Modifiers::COMMAND);
    paste(&mut harness);
    assert_eq!(tile_colors(&harness), colors);
    assert_eq!(app(&harness).selected_tiles(), [2, 3]);

    // From the menu, and what is no tile is cut into some.
    let pos = harness.get_by_label("Tile 5").rect().center();
    right_click(&mut harness, pos);
    entry(&mut harness, "Copy Tile");
    assert_eq!(app(&harness).selected_tiles(), []);
    let mut image = ColorImage::filled([24, 9], Color32::TRANSPARENT);
    image[(16, 0)] = Color32::RED;
    image[(0, 8)] = Color32::GREEN;
    click(&mut harness, "Tileset menu");
    harness.get_by_role_and_label(Role::Button, "Selected Tiles").click();
    harness.run();
    entry(&mut harness, "Paste Tiles");
    harness.event(Event::PasteImage(std::sync::Arc::new(image)));
    harness.run();
    let last = [[255, 0, 0, 255], [0, 255, 0, 255]];
    assert_eq!(tile_colors(&harness), [&colors[..], &last].concat());
    // Drawing takes the clipboard back to the artwork.
    stroke(&mut harness, (2, 26), (2, 26));
    assert!(app(&harness).document().selection().is_none());
    paste(&mut harness);
    assert!(app(&harness).document().selection().is_some());
}

/// The tile of a cell of the tilemap: number and flips.
fn placed(harness: &Harness<'_, Option<App>>, x: i32, y: i32) -> (u16, bool, bool) {
    let tile = app(harness).document().active_cel().get(x, y).map(sqb_core::Tile::from_pixel).unwrap_or_default();
    (tile.index, tile.flip_x, tile.flip_y)
}

/// The numbers of the tiles on the shelf, with where they are.
fn on_shelf(harness: &Harness<'_, Option<App>>) -> Vec<((i32, i32), u16)> {
    app(harness).document().sprite().tilesets()[0].shelf().iter().map(|(at, tile)| (at, tile.index)).collect()
}

fn shelf_at(harness: &Harness<'_, Option<App>>, x: i32, y: i32) -> Pos2 {
    app(harness).shelf_place(x, y).center()
}

/// With tiles 1 and 2 at 0,0 and 1,0 of the shelf, and tile 5 at 0,1.
fn with_shelf(harness: &mut Harness<'static, Option<App>>) {
    tiles_to_arrange(harness, 5);
    click(harness, "Shelf");
    for (number, place) in [(1, (0, 0)), (2, (1, 0)), (5, (0, 1))] {
        let from = harness.get_by_label(&format!("Tile {number}")).rect().center();
        let to = shelf_at(harness, place.0, place.1);
        drag_to(harness, from, to);
    }
    assert_eq!(on_shelf(harness), [((0, 0), 1), ((1, 0), 2), ((0, 1), 5)]);
}

#[test]
fn several_tiles_are_placed_from_the_shelf() {
    let mut harness = harness();
    with_shelf(&mut harness);
    // Dragging over some draws with them.
    let (from, to) = (shelf_at(&harness, -1, -1), shelf_at(&harness, 1, 1));
    drag_to(&mut harness, from, to);
    assert_eq!(app(&harness).stamp_size(), Some((2, 2)));
    assert_eq!(app(&harness).selected_on_shelf(), [(0, 0), (0, 1), (1, 0)]);
    shot(&mut harness, "shelf.png");
    let before = app(&harness).document().sprite().flatten(0);
    stroke(&mut harness, (17, 17), (17, 17));
    let placed_now = |harness: &Harness<'_, Option<App>>| {
        let all: Vec<_> = (0..4).flat_map(|y| (0..4).map(move |x| (x, y))).collect();
        all.into_iter().map(|(x, y)| placed(harness, x, y).0).collect::<Vec<_>>()
    };
    let now = placed_now(&harness);
    let start = now.iter().skip(5).position(|index| *index == 1).unwrap() + 5;
    // The hole leaves what is there.
    assert_eq!((now[start + 1], now[start + 4]), (2, 5), "{now:?}");
    press(&mut harness, Modifiers::COMMAND, Key::Z);
    assert_eq!(app(&harness).document().sprite().flatten(0), before);

    // A single one, by clicking it.
    let pos = shelf_at(&harness, 1, 0);
    drag_to(&mut harness, pos, pos);
    assert_eq!((app(&harness).stamp_size(), app(&harness).selected_on_shelf()), (None, vec![(1, 0)]));
    stroke(&mut harness, (25, 25), (25, 25));
    assert_eq!(placed(&harness, 3, 3).0, 2);
}

#[test]
fn arranging_the_shelf() {
    let mut harness = harness();
    with_shelf(&mut harness);
    let pos = shelf_at(&harness, 1, 0);
    drag_to(&mut harness, pos, pos);
    // Moving, copying and undoing.
    let (from, to) = (shelf_at(&harness, 1, 0), shelf_at(&harness, 1, 1));
    drag_to(&mut harness, from, to);
    assert_eq!(on_shelf(&harness), [((0, 0), 1), ((0, 1), 5), ((1, 1), 2)]);
    // What was moved is what is drawn with, even if that was something else before.
    click_tile(&mut harness, 4, Modifiers::NONE);
    let (from, to) = (shelf_at(&harness, 1, 1), shelf_at(&harness, 2, 1));
    drag_to(&mut harness, from, to);
    stroke(&mut harness, (25, 25), (25, 25));
    assert_eq!(placed(&harness, 3, 3).0, 2);
    press(&mut harness, Modifiers::COMMAND, Key::Z);
    press(&mut harness, Modifiers::COMMAND, Key::Z);
    let pos = shelf_at(&harness, 1, 1);
    drag_to(&mut harness, pos, pos);
    let (from, to) = (shelf_at(&harness, 1, 1), shelf_at(&harness, 1, 0));
    drag_colors(&mut harness, from, to, Modifiers::ALT);
    assert_eq!(on_shelf(&harness), [((0, 0), 1), ((1, 0), 2), ((0, 1), 5), ((1, 1), 2)]);
    press(&mut harness, Modifiers::COMMAND, Key::Z);
    press(&mut harness, Modifiers::COMMAND, Key::Z);
    assert_eq!(on_shelf(&harness), [((0, 0), 1), ((1, 0), 2), ((0, 1), 5)]);

    // The keys are for what is selected there.
    let pos = shelf_at(&harness, 0, 0);
    drag_to(&mut harness, pos, pos);
    press(&mut harness, Modifiers::SHIFT, Key::H);
    let shelf = app(&harness).document().sprite().tilesets()[0].shelf().clone();
    assert!(shelf.get(0, 0).unwrap().flip_x);
    harness.event(Event::Copy);
    harness.run();
    let pos = shelf_at(&harness, 2, 1);
    harness.event(Event::PointerMoved(pos));
    harness.event(Event::Paste(String::new()));
    harness.run();
    let shelf = app(&harness).document().sprite().tilesets()[0].shelf().clone();
    assert_eq!(shelf.get(2, 1), shelf.get(0, 0));
    press(&mut harness, Modifiers::NONE, Key::Delete);
    assert_eq!(on_shelf(&harness), [((0, 0), 1), ((1, 0), 2), ((0, 1), 5)]);
    assert_eq!(tile_colors(&harness).len(), 5);
    press(&mut harness, Modifiers::COMMAND, Key::A);
    assert_eq!(app(&harness).stamp_size(), Some((2, 2)));

    // From its menu, where that was opened.
    let pos = shelf_at(&harness, 2, 0);
    right_click(&mut harness, pos);
    shot(&mut harness, "shelf-menu.png");
    entry(&mut harness, "Put Current Tiles Here");
    assert_eq!(on_shelf(&harness).len(), 6);
    assert_eq!(app(&harness).selected_on_shelf(), [(2, 0), (2, 1), (3, 0)]);

    // It follows tiles that are deleted from the list.
    click_tile(&mut harness, 1, Modifiers::COMMAND);
    press(&mut harness, Modifiers::NONE, Key::Delete);
    assert_eq!(on_shelf(&harness), [((1, 0), 1), ((3, 0), 1), ((0, 1), 4), ((2, 1), 4)]);
}

#[test]
fn several_tiles_are_dragged_to_the_shelf_as_they_are_in_the_list() {
    let mut harness = harness();
    tiles_to_arrange(&mut harness, 5);
    click(&mut harness, "Shelf");
    click_tile(&mut harness, 2, Modifiers::COMMAND);
    click_tile(&mut harness, 3, Modifiers::COMMAND);
    let (from, to) = (harness.get_by_label("Tile 2").rect().center(), shelf_at(&harness, 0, 0));
    drag_to(&mut harness, from, to);
    assert_eq!(on_shelf(&harness), [((0, 0), 2), ((1, 0), 3)]);
    // The list is as it was.
    assert_eq!(tile_colors(&harness).len(), 5);
    assert_eq!(app(&harness).stamp_size(), Some((2, 1)));
    // Whether it shows is kept for the next time.
    let mut storage = Memory::default();
    eframe::App::save(harness.state_mut().as_mut().unwrap(), &mut storage);
    let mut second = self::harness();
    second.state_mut().as_mut().unwrap().restore(&storage);
    second.run();
    tiles_to_arrange(&mut second, 1);
    second.get_by_role_and_label(Role::Group, "Shelf");
}

#[test]
fn tiles_of_the_artwork_are_placed_together() {
    let mut harness = harness();
    tiles_to_arrange(&mut harness, 5);
    // Dragging over them, from the middle of one to the middle of another.
    press(&mut harness, Modifiers::COMMAND, Key::B);
    let (from, to) = (at(&harness, 3, 3), at(&harness, 12, 12));
    drag_to(&mut harness, from, to);
    assert!(app(&harness).document().places_tiles());
    assert_eq!(app(&harness).stamp_size(), Some((2, 2)));
    press(&mut harness, Modifiers::SHIFT, Key::H);
    stroke(&mut harness, (25, 25), (25, 25));
    let mirrored: Vec<_> = (0..4).flat_map(|y| (0..4).map(move |x| (x, y))).filter(|(x, y)| placed(&harness, *x, *y).1).collect();
    assert_eq!(mirrored.len(), 3, "{mirrored:?}");
    // Choosing one in the list goes back to a single one.
    click_tile(&mut harness, 4, Modifiers::NONE);
    assert_eq!(app(&harness).stamp_size(), None);
}

#[test]
fn duplicating_and_deleting_tilesets() {
    let mut harness = harness();
    let colors = tiles_to_arrange(&mut harness, 3);
    let picture = |harness: &Harness<'_, Option<App>>| app(harness).document().sprite().flatten(0);
    let shown = picture(&harness);
    let used = |harness: &Harness<'_, Option<App>>| -> Vec<Option<usize>> {
        app(harness).document().sprite().layers().iter().map(|layer| layer.tileset()).collect()
    };
    press(&mut harness, Modifiers::COMMAND, Key::J);
    assert_eq!(used(&harness), [None, Some(0), Some(0)]);
    click(&mut harness, "Tileset menu");
    entry(&mut harness, "Duplicate Tileset");
    assert_eq!(used(&harness), [None, Some(0), Some(1)]);
    harness.get_by_label("Tileset 1 copy");

    menu(&mut harness, "Sprite", "Tilesets…");
    harness.get_by_label("For Tilemap 1");
    click(&mut harness, "Duplicate Tileset 1");
    harness.get_by_label("Not used");
    click(&mut harness, "Delete Tileset 1");
    click(&mut harness, "Done");
    assert_eq!((used(&harness), picture(&harness)), (vec![None, None, Some(0)], shown.clone()));
    click(&mut harness, "Tileset menu");
    entry(&mut harness, "Delete Tileset");
    assert_eq!((used(&harness), picture(&harness)), (vec![None; 3], shown));
    press(&mut harness, Modifiers::COMMAND, Key::Z);
    assert_eq!(tile_colors(&harness), colors);
}

#[test]
fn tile_numbers_on_the_canvas() {
    let mut harness = harness();
    tiles_to_arrange(&mut harness, 2);
    let middle = at(&harness, 12, 4) - (at(&harness, 1, 1) - at(&harness, 0, 0)) / 2.0;
    let empty = at(&harness, 20, 4);
    let places = [middle - Vec2::new(5.0, 6.0), empty];
    let before = colors_at(&mut harness, &places);
    menu(&mut harness, "View", "Show on Canvas");
    click(&mut harness, "Tile Numbers");
    press(&mut harness, Modifiers::NONE, Key::Escape);
    let shown = colors_at(&mut harness, &places);
    assert!(shown[0] != before[0] && shown[1] == before[1], "{before:?} {shown:?}");
    // They are for the layer that is being worked on.
    click(&mut harness, "Layer 1");
    assert_eq!(colors_at(&mut harness, &places), before);

    let mut storage = Memory::default();
    eframe::App::save(harness.state_mut().as_mut().unwrap(), &mut storage);
    let mut second = self::harness();
    second.state_mut().as_mut().unwrap().restore(&storage);
    menu(&mut second, "View", "Show on Canvas");
    let entry = second.get_by_role_and_label(Role::CheckBox, "Tile Numbers");
    assert_eq!(entry.accesskit_node().toggled(), Some(Toggled::True));
}

#[test]
fn exporting_a_tileset() {
    let folder = Folder::new("tileset");
    let mut harness = harness();
    stroke(&mut harness, (1, 2), (3, 2));
    stroke(&mut harness, (17, 3), (19, 3));
    stroke(&mut harness, (17, 20), (19, 20));
    menu(&mut harness, "Layer", "Convert to Tilemap");
    click(&mut harness, "16");
    click(&mut harness, "Convert");
    export_menu(&mut harness, "Export Tileset");
    // Three, and the empty one.
    harness.get_by_label("Preview, 32 × 32 px, 4 tiles");
    click(&mut harness, "Hash");
    let write = |harness: &mut Harness<'static, Option<App>>, name: &str| {
        harness.state_mut().as_mut().unwrap().write_tileset(&folder.0.join(name));
        harness.run();
        sqb_core::decode_png(&std::fs::read(folder.0.join(name)).unwrap()).unwrap()
    };
    let color = Some(app(&harness).primary());
    let image = write(&mut harness, "tiles.png");
    assert_eq!([image.get(17, 2), image.get(1, 19), image.get(1, 2)], [color, color, Some(TRANSPARENT)]);
    let data = std::fs::read_to_string(folder.0.join("tiles.json")).unwrap();
    assert!(data.contains("\"Untitled 3.aseprite\": {") && data.contains("\"sourceSize\": { \"w\": 16, \"h\": 16 }"));

    click(&mut harness, "Skip empty tiles");
    choose(&mut harness, "Arrange as");
    entry(&mut harness, "Horizontal strip");
    harness.get_by_label("Preview, 48 × 16 px, 3 tiles");
    assert_eq!(write(&mut harness, "strip.png").get(1, 2), color);
    // Sprite sheets keep their own settings.
    click(&mut harness, "Cancel");
    press(&mut harness, Modifiers::COMMAND, Key::E);
    harness.get_by_label("Preview, 32 × 32 px, 1 frame");
}

#[test]
fn layers_become_tilemaps_and_back() {
    let mut harness = harness();
    stroke(&mut harness, (1, 2), (3, 2));
    stroke(&mut harness, (17, 2), (19, 2));
    let picture = |harness: &Harness<'_, Option<App>>| app(harness).document().sprite().flatten(0);
    let tiles = |harness: &Harness<'_, Option<App>>| -> Vec<usize> {
        app(harness).document().sprite().tilesets().iter().map(|set| set.tiles().len()).collect()
    };
    let before = picture(&harness);
    menu(&mut harness, "Layer", "Convert to Tilemap…");
    click(&mut harness, "Cancel");
    assert!(tiles(&harness).is_empty());
    menu(&mut harness, "Layer", "Convert to Tilemap…");
    click(&mut harness, "8");
    click(&mut harness, "Convert");
    assert_eq!((tiles(&harness), picture(&harness)), (vec![2], before.clone()));
    assert_eq!(layer_names(&harness), ["Layer 1"]);

    // Drawing on one of them now changes both.
    stroke(&mut harness, (5, 5), (5, 5));
    let color = app(&harness).primary();
    assert_eq!(picture(&harness).get(21, 5), Some(color));
    press(&mut harness, Modifiers::COMMAND, Key::Z);

    // Another layer can use the same tiles.
    click(&mut harness, "New layer");
    stroke(&mut harness, (9, 10), (11, 10));
    menu(&mut harness, "Layer", "Convert to Tilemap…");
    choose(&mut harness, "Tileset");
    entry(&mut harness, "Tileset 1 (8 × 8)");
    click(&mut harness, "Convert");
    assert_eq!(tiles(&harness), [2]);

    menu(&mut harness, "Layer", "Convert to Normal Layer");
    assert_eq!(tiles(&harness), [2]);
    click(&mut harness, "Layer 1");
    menu(&mut harness, "Layer", "Convert to Normal Layer");
    assert!(tiles(&harness).is_empty());
    assert_eq!(picture(&harness).get(1, 2), before.get(1, 2));
    assert_eq!(picture(&harness).get(9, 10), Some(color));
}

#[test]
fn layers_have_a_color_a_text_and_properties() {
    use sqb_core::Value;
    let mut harness = harness();
    let data = |harness: &Harness<'_, Option<App>>, layer: usize| {
        app(harness).document().sprite().layers()[layer].user_data.clone()
    };
    click(&mut harness, "New layer");
    press(&mut harness, Modifiers::SHIFT, Key::F2);
    click(&mut harness, "Layer color 2");
    type_into(&mut harness, Role::MultilineTextInput, "Text", "A note");
    // There, Enter is part of the text.
    press(&mut harness, Modifiers::NONE, Key::Enter);
    harness.event(Event::Text("on two lines".into()));
    harness.run();
    click(&mut harness, "Add property");
    // It wants a name first.
    click(&mut harness, "Apply");
    assert!(data(&harness, 1).is_empty());
    type_into(&mut harness, Role::TextInput, "Name of property 1", "speed");
    choose(&mut harness, "Name of property 1");
    entry(&mut harness, "Whole Number");
    type_into(&mut harness, Role::TextInput, "Value of property 1", "fast");
    harness.get_by_label("“speed” is not a whole number.");
    type_into(&mut harness, Role::TextInput, "Value of property 1", "12");
    click(&mut harness, "Apply");
    let first = data(&harness, 1);
    assert_eq!(first.color, Some(sqb_core::LABEL_COLORS[1]));
    assert_eq!(first.text, "A note\non two lines");
    assert_eq!(first.properties, [("speed".to_owned(), Value::Whole(12))]);
    assert!(data(&harness, 0).is_empty());

    // For both, but only what changes.
    harness.get_by_label("Layer 1").click_modifiers(Modifiers::SHIFT);
    harness.run();
    menu(&mut harness, "Layer", "Layer Properties…");
    click(&mut harness, "Layer color 3");
    click(&mut harness, "Apply");
    assert_eq!([0, 1].map(|layer| data(&harness, layer).color), [Some(sqb_core::LABEL_COLORS[2]); 2]);
    assert_eq!([0, 1].map(|layer| data(&harness, layer).properties.len()).iter().sum::<usize>(), 1);
    press(&mut harness, Modifiers::COMMAND, Key::Z);
    assert_eq!(data(&harness, 1), first);
}

#[test]
fn cels_have_a_color_a_text_and_properties() {
    let mut harness = harness();
    stroke(&mut harness, (4, 4), (4, 4));
    for _ in 0..2 {
        press(&mut harness, Modifiers::ALT, Key::N);
    }
    let data = |harness: &Harness<'_, Option<App>>, frame: usize| {
        app(harness).document().sprite().layers()[0].cel_user_data(frame).clone()
    };
    let second = cel(&harness, "Layer 1", 2);
    right_click(&mut harness, second);
    entry(&mut harness, "Cel Properties…");
    harness.get_by_label("Properties of Layer 1, frame 2");
    click(&mut harness, "Cel color 2");
    type_into(&mut harness, Role::MultilineTextInput, "Text", "step");
    click(&mut harness, "Apply");
    let noted = data(&harness, 1);
    assert_eq!((noted.color, noted.text.as_str()), (Some(sqb_core::LABEL_COLORS[1]), "step"));
    assert!(data(&harness, 0).is_empty() && data(&harness, 2).is_empty());
    assert!(app(&harness).document().sprite().layers()[0].user_data.is_empty());

    // For several, but only what changes.
    let third = cel(&harness, "Layer 1", 3);
    drag_to(&mut harness, second, third);
    menu(&mut harness, "Frame", "Cel Properties…");
    harness.get_by_label("Properties of 2 cels");
    click(&mut harness, "Cel color 4");
    click(&mut harness, "Apply");
    assert_eq!([1, 2].map(|frame| data(&harness, frame).color), [Some(sqb_core::LABEL_COLORS[3]); 2]);
    // What the active one did not have is still there on the other.
    assert_eq!([1, 2].map(|frame| data(&harness, frame).text), ["step", ""]);
    press(&mut harness, Modifiers::COMMAND, Key::Z);
    assert_eq!(data(&harness, 1), noted);
}

#[test]
fn tags_and_slices_have_a_text_and_properties() {
    use sqb_core::Value;
    let mut harness = harness();
    press(&mut harness, Modifiers::ALT, Key::T);
    click(&mut harness, "Tag color 3");
    type_into(&mut harness, Role::MultilineTextInput, "Text", "idle");
    press(&mut harness, Modifiers::NONE, Key::Enter);
    harness.event(Event::Text("loop".into()));
    harness.run();
    click(&mut harness, "Add property");
    // It wants a name first.
    click(&mut harness, "Create");
    assert!(app(&harness).document().sprite().tags().is_empty());
    type_into(&mut harness, Role::TextInput, "Name of property 1", "sound");
    type_into(&mut harness, Role::TextInput, "Value of property 1", "hum.ogg");
    click(&mut harness, "Create");
    let properties = [("sound".to_owned(), Value::Text("hum.ogg".into()))];
    let tag = app(&harness).document().sprite().tags()[0].clone();
    assert_eq!((tag.color, tag.text.as_str()), (sqb_core::LABEL_COLORS[2], "idle\nloop"));
    assert_eq!(tag.properties, properties);
    // Changing something else leaves all of that alone.
    click(&mut harness, "Tag Tag 1");
    type_into(&mut harness, Role::TextInput, "Name", "Idle");
    click(&mut harness, "Apply");
    assert_eq!(app(&harness).document().sprite().tags()[0], sqb_core::Tag { name: "Idle".into(), ..tag });

    press(&mut harness, Modifiers::NONE, Key::S);
    stroke(&mut harness, (4, 4), (11, 11));
    let slice = |harness: &Harness<'_, Option<App>>| app(harness).document().sprite().slices()[0].clone();
    let before = slice(&harness);
    press(&mut harness, Modifiers::SHIFT, Key::F2);
    harness.get_by_label("Properties of Slice 1");
    assert!(harness.query_by_label("No slice color").is_none());
    click(&mut harness, "Slice color 5");
    type_into(&mut harness, Role::MultilineTextInput, "Text", "door");
    click(&mut harness, "Apply");
    assert_eq!((slice(&harness).color, slice(&harness).text.as_str()), (sqb_core::LABEL_COLORS[4], "door"));
    press(&mut harness, Modifiers::COMMAND, Key::Z);
    assert_eq!(slice(&harness), before);
    let pos = at(&harness, 8, 8);
    right_click(&mut harness, pos);
    entry(&mut harness, "Slice Properties…");
    harness.get_by_label("Properties of Slice 1");
}

#[test]
fn tilesets_and_tiles_have_a_color_a_text_and_properties() {
    let mut harness = harness();
    tiles_to_arrange(&mut harness, 4);
    let set = |harness: &Harness<'_, Option<App>>| app(harness).document().sprite().tilesets()[0].clone();
    let data = |harness: &Harness<'_, Option<App>>, tile: usize| set(harness).tile_user_data(tile).clone();
    click(&mut harness, "Tileset menu");
    entry(&mut harness, "Tileset Properties");
    click(&mut harness, "Tileset color 2");
    type_into(&mut harness, Role::MultilineTextInput, "Text", "castle");
    click(&mut harness, "Add property");
    // It wants a name first.
    click(&mut harness, "Apply");
    assert!(set(&harness).user_data.is_empty());
    type_into(&mut harness, Role::TextInput, "Name of property 1", "theme");
    click(&mut harness, "Apply");
    let noted = set(&harness).user_data;
    assert_eq!((noted.color, noted.text.as_str()), (Some(sqb_core::LABEL_COLORS[1]), "castle"));
    assert_eq!(noted.properties.len(), 1);

    let second = harness.get_by_label("Tile 2").rect().center();
    right_click(&mut harness, second);
    entry(&mut harness, "Tile Properties…");
    harness.get_by_label("Properties of tile 2");
    type_into(&mut harness, Role::MultilineTextInput, "Text", "door");
    click(&mut harness, "Apply");
    assert_eq!(data(&harness, 2).text, "door");
    assert!(data(&harness, 1).is_empty() && data(&harness, 3).is_empty());

    // For several, but only what changes.
    click_tile(&mut harness, 1, Modifiers::NONE);
    click_tile(&mut harness, 3, Modifiers::SHIFT);
    right_click(&mut harness, second);
    entry(&mut harness, "Tile Properties…");
    harness.get_by_label("Properties of 3 tiles");
    click(&mut harness, "Tile color 4");
    click(&mut harness, "Apply");
    let color = Some(sqb_core::LABEL_COLORS[3]);
    assert_eq!([1, 2, 3, 4].map(|tile| data(&harness, tile).color), [color, color, color, None]);
    assert_eq!([1, 2, 3].map(|tile| data(&harness, tile).text), ["", "door", ""]);
    press(&mut harness, Modifiers::COMMAND, Key::Z);
    assert!(data(&harness, 1).is_empty());
    assert_eq!((data(&harness, 2).text.as_str(), data(&harness, 2).color), ("door", None));
}

#[test]
fn sprites_have_properties() {
    let mut harness = harness();
    let data = |harness: &Harness<'_, Option<App>>| app(harness).document().sprite().properties().user_data;
    press(&mut harness, Modifiers::COMMAND, Key::P);
    harness.get_by_label("Sprite properties");
    // The bar at the bottom has the size as well.
    assert_eq!(harness.query_all_by_label("32 × 32 px").count(), 2);
    harness.get_by_label("1 layer, 1 frame");
    harness.get_by_label("No sprite color");
    click(&mut harness, "Sprite color 2");
    type_into(&mut harness, Role::MultilineTextInput, "Text", "hero");
    click(&mut harness, "Add property");
    type_into(&mut harness, Role::TextInput, "Name of property 1", "speed");
    type_into(&mut harness, Role::TextInput, "Value of property 1", "fast");
    click(&mut harness, "Apply");
    let after = data(&harness);
    assert_eq!((after.color, after.text.as_str()), (Some(sqb_core::LABEL_COLORS[1]), "hero"));
    assert_eq!(after.properties, [("speed".to_owned(), sqb_core::Value::Text("fast".into()))]);
    press(&mut harness, Modifiers::COMMAND, Key::Z);
    assert!(data(&harness).is_empty());

    menu(&mut harness, "Sprite", "Sprite Properties…");
    click(&mut harness, "Sprite color 1");
    click(&mut harness, "Cancel");
    assert!(data(&harness).is_empty());
}

#[test]
fn sprites_have_a_color_profile() {
    let mut harness = harness();
    stroke(&mut harness, (4, 6), (4, 6));
    let state = |harness: &Harness<'_, Option<App>>| {
        let sprite = app(harness).document().sprite();
        (sprite.color_profile().name(), sprite.flatten(0).get(4, 6).unwrap())
    };
    let enabled = |harness: &Harness<'_, Option<App>>, label: &str| !harness.get_by_label(label).accesskit_node().is_disabled();
    let pick = |harness: &mut Harness<'_, Option<App>>, name: &str| {
        choose(harness, "Color profile");
        entry_of_dialog(harness, name);
    };
    let (name, before) = state(&harness);
    assert_eq!(name, "sRGB");
    press(&mut harness, Modifiers::COMMAND, Key::P);
    assert!(!enabled(&harness, "Assign") && !enabled(&harness, "Convert"));
    pick(&mut harness, "Display P3");
    if let Some(folder) = std::env::var_os("SQB_SCREENSHOTS") {
        harness.render().unwrap().save(std::path::Path::new(&folder).join("color-profile.png")).unwrap();
    }
    click(&mut harness, "Convert");
    let (name, color) = state(&harness);
    assert_eq!(name, "Display P3");
    assert_ne!(color, before);
    assert!(!enabled(&harness, "Assign") && !enabled(&harness, "Convert"));
    // Nothing is known about colors without a profile, so they can't be converted.
    pick(&mut harness, "None");
    assert!(enabled(&harness, "Assign") && !enabled(&harness, "Convert"));
    pick(&mut harness, "Adobe RGB (1998)");
    click(&mut harness, "Assign");
    assert_eq!(state(&harness), ("Adobe RGB (1998)".into(), color));
    click(&mut harness, "Cancel");

    // Each was a step of its own.
    press(&mut harness, Modifiers::COMMAND, Key::Z);
    assert_eq!(state(&harness), ("Display P3".into(), color));
    press(&mut harness, Modifiers::COMMAND, Key::Z);
    assert_eq!(state(&harness), ("sRGB".into(), before));
}

#[test]
fn colors_show_the_way_their_profile_says() {
    use sqb_core::{ColorProfile, ProfileConversion};
    let mut harness = harness();
    stroke(&mut harness, (4, 6), (4, 6));
    let [r, g, b, _] = app(&harness).document().sprite().flatten(0).get(4, 6).unwrap();
    let swatch = harness.get_by_role_and_label(Role::Button, &format!("#{r:02X}{g:02X}{b:02X}")).rect().center();
    let look = |harness: &mut Harness<'_, Option<App>>| {
        harness.event(Event::PointerMoved(Pos2::new(620.0, 20.0)));
        harness.run();
        let pixel = at(harness, 4, 6);
        colors_at(harness, &[pixel, swatch])
    };
    assert_eq!(look(&mut harness), [[r, g, b]; 2]);

    press(&mut harness, Modifiers::COMMAND, Key::P);
    choose(&mut harness, "Color profile");
    entry_of_dialog(&mut harness, "Display P3");
    click(&mut harness, "Assign");
    click(&mut harness, "Cancel");
    let wide = ColorProfile::well_known().remove(0);
    let conversion = ProfileConversion::new(&wide, &ColorProfile::Srgb, false).unwrap().unwrap();
    let [x, y, z, _] = conversion.color([r, g, b, 255]);
    assert_ne!([x, y, z], [r, g, b]);
    assert_eq!(look(&mut harness), [[x, y, z]; 2]);
    // What is drawn looks the same right away.
    stroke(&mut harness, (8, 6), (8, 6));
    let place = at(&harness, 8, 6);
    harness.event(Event::PointerMoved(Pos2::new(620.0, 20.0)));
    harness.run();
    assert_eq!(colors_at(&mut harness, &[place]), [[x, y, z]]);

    // Nothing is left to do if the window has the same one.
    menu(&mut harness, "File", "Settings…");
    click(&mut harness, "Colors");
    choose(&mut harness, "Window");
    entry_of_dialog(&mut harness, "Display P3");
    if let Some(folder) = std::env::var_os("SQB_SCREENSHOTS") {
        let folder = std::path::Path::new(&folder);
        harness.render().unwrap().save(folder.join("color-settings.png")).unwrap();
    }
    click(&mut harness, "Done");
    assert_eq!(look(&mut harness), [[r, g, b]; 2]);
    // The setting stays, and other sprites are shown for it.
    let mut storage = Memory::default();
    eframe::App::save(harness.state_mut().as_mut().unwrap(), &mut storage);
    let mut second = self::harness();
    second.state_mut().as_mut().unwrap().restore(&storage);
    second.run();
    stroke(&mut second, (4, 6), (4, 6));
    let back = ProfileConversion::new(&ColorProfile::Srgb, &wide, false).unwrap().unwrap();
    let [x, y, z, _] = back.color([r, g, b, 255]);
    assert_eq!(look(&mut second), [[x, y, z]; 2]);
}

#[test]
fn files_go_by_the_color_settings() {
    use sqb_core::{ColorProfile, Image, Sprite};
    let folder = std::env::temp_dir().join(format!("sqb-color-settings-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let red = [255, 0, 0, 255];
    let mut wide = Sprite::from_image(Image::from_pixels(1, 1, vec![red]));
    let plain = folder.join("plain.png");
    std::fs::write(&plain, ImageFormat::Png.encode(&wide).unwrap()).unwrap();
    wide.set_color_profile(ColorProfile::well_known().remove(0));
    let tagged = folder.join("wide.png");
    std::fs::write(&tagged, ImageFormat::Png.encode(&wide).unwrap()).unwrap();

    let mut harness = harness();
    let open = |harness: &mut Harness<'_, Option<App>>, path: &std::path::Path| {
        harness.state_mut().as_mut().unwrap().open(path.to_owned());
        harness.run();
    };
    let state = |harness: &Harness<'_, Option<App>>| {
        let doc = app(harness).document();
        assert!(!doc.is_modified() && !doc.can_undo());
        (doc.sprite().color_profile().name(), doc.sprite().flatten(0).pixels()[0] == red)
    };
    let set = |harness: &mut Harness<'_, Option<App>>, label: &str, value: &str| {
        menu(harness, "File", "Settings…");
        click(harness, "Colors");
        choose(harness, label);
        entry_of_dialog(harness, value);
        click(harness, "Done");
    };
    let close = |harness: &mut Harness<'_, Option<App>>| press(harness, Modifiers::COMMAND, Key::W);

    // The usual way keeps what there is.
    open(&mut harness, &tagged);
    assert_eq!(state(&harness), ("Display P3".into(), true));
    close(&mut harness);
    open(&mut harness, &plain);
    assert_eq!(state(&harness), ("sRGB".into(), true));
    close(&mut harness);

    set(&mut harness, "Files with a profile", "Convert to Working Profile");
    open(&mut harness, &tagged);
    assert_eq!(state(&harness).0, "sRGB");
    close(&mut harness);

    set(&mut harness, "Files with a profile", "Ask");
    set(&mut harness, "Files without one", "Ask");
    open(&mut harness, &tagged);
    harness.get_by_label_contains("wide.png has the color profile “Display P3”");
    if let Some(folder) = std::env::var_os("SQB_SCREENSHOTS") {
        let folder = std::path::Path::new(&folder);
        harness.render().unwrap().save(folder.join("color-question.png")).unwrap();
    }
    click(&mut harness, "Remove the Profile");
    assert_eq!(state(&harness), ("None".into(), true));
    close(&mut harness);
    open(&mut harness, &tagged);
    // Without an answer it stays as it is.
    press(&mut harness, Modifiers::NONE, Key::Escape);
    assert_eq!(state(&harness), ("Display P3".into(), true));
    close(&mut harness);
    open(&mut harness, &plain);
    click(&mut harness, "Leave Without One");
    assert_eq!(state(&harness), ("None".into(), true));
    close(&mut harness);

    // Looking through files asks nothing before one is kept.
    harness.state_mut().as_mut().unwrap().preview(tagged.clone());
    harness.run();
    assert!(harness.query_by_label("Remove the Profile").is_none());
    open(&mut harness, &tagged);
    click(&mut harness, "Keep the Profile");
    close(&mut harness);

    // New sprites have the working profile.
    set(&mut harness, "Working profile", "Adobe RGB (1998)");
    new_sprite(&mut harness, "16");
    assert_eq!(app(&harness).document().sprite().color_profile().name(), "Adobe RGB (1998)");
    std::fs::remove_dir_all(&folder).unwrap();
}

#[test]
fn pixels_can_have_any_ratio() {
    let mut harness = harness();
    let ratio = |harness: &Harness<'_, Option<App>>| {
        let size = app(harness).sprite_rect().size();
        size.x / size.y
    };
    press(&mut harness, Modifiers::COMMAND, Key::N);
    click(&mut harness, "Pixel shape");
    assert!(harness.query_by_label("Pixel width").is_none());
    click(&mut harness, "Other");
    type_into(&mut harness, Role::SpinButton, "Pixel width", "5");
    type_into(&mut harness, Role::SpinButton, "Pixel height", "6");
    click(&mut harness, "Create");
    assert_eq!(app(&harness).document().sprite().pixel_shape().size(), (5, 6));
    assert!((ratio(&harness) - 5.0 / 6.0).abs() < 0.01);
    press(&mut harness, Modifiers::COMMAND | Modifiers::SHIFT, Key::E);
    click(&mut harness, "Keep pixels 5:6");
    harness.get_by_label("Preview, 160 × 192 px");
    click(&mut harness, "Cancel");

    // The dialog shows what there is, and 10:5 is nothing new.
    press(&mut harness, Modifiers::COMMAND, Key::P);
    type_into(&mut harness, Role::SpinButton, "Pixel width", "10");
    type_into(&mut harness, Role::SpinButton, "Pixel height", "5");
    click(&mut harness, "Apply");
    assert_eq!(ratio(&harness), 2.0);
    // Even the most extreme ones only look strange.
    for (width, height) in [("255", "1"), ("1", "255")] {
        press(&mut harness, Modifiers::COMMAND, Key::P);
        click(&mut harness, "Other");
        type_into(&mut harness, Role::SpinButton, "Pixel width", width);
        type_into(&mut harness, Role::SpinButton, "Pixel height", height);
        click(&mut harness, "Apply");
        assert!(ratio(&harness).is_finite());
    }
    press(&mut harness, Modifiers::COMMAND, Key::Z);
    press(&mut harness, Modifiers::COMMAND, Key::Z);
    press(&mut harness, Modifiers::COMMAND, Key::Z);
    assert_eq!(app(&harness).document().sprite().pixel_shape().size(), (5, 6));
}

#[test]
fn pixels_can_be_wide_or_high() {
    let mut harness = harness();
    let shape = |harness: &mut Harness<'_, Option<App>>, name: &str| {
        press(harness, Modifiers::COMMAND, Key::P);
        click(harness, name);
        click(harness, "Apply");
    };
    let ratio = |harness: &Harness<'_, Option<App>>| {
        let size = app(harness).sprite_rect().size();
        size.x / size.y
    };
    let color = app(&harness).primary();
    for (name, wanted) in [("Double-High", 0.5), ("Double-Wide", 2.0)] {
        shape(&mut harness, name);
        assert_eq!(ratio(&harness), wanted);
        // It still fits, and drawing goes where it is meant to.
        assert!(harness.ctx.content_rect().contains_rect(app(&harness).sprite_rect()));
        stroke(&mut harness, (30, 3), (30, 29));
        let image = app(&harness).document().sprite().flatten(0);
        assert_eq!([(30, 3), (30, 29)].map(|(x, y)| image.get(x, y)), [Some(color); 2]);
        assert_eq!(image.pixels().iter().filter(|pixel| pixel[3] != 0).count(), 27);
        press(&mut harness, Modifiers::COMMAND, Key::Z);
    }

    // Handles are at the corners of what is selected.
    stroke(&mut harness, (4, 4), (7, 7));
    press(&mut harness, Modifiers::NONE, Key::M);
    stroke(&mut harness, (4, 4), (7, 7));
    let corner = at(&harness, 7, 7).lerp(at(&harness, 8, 8), 0.5);
    let near = corner + Vec2::splat(4.0);
    let pixel = at(&harness, 1, 1) - at(&harness, 0, 0);
    button(&mut harness, near, true);
    harness.event(Event::PointerMoved(near + pixel * 4.0));
    harness.run();
    button(&mut harness, near + pixel * 4.0, false);
    let bounds = app(&harness).document().selection().unwrap().bounds();
    assert_eq!(bounds, Bounds::around((4, 4), (11, 11)));

    press(&mut harness, Modifiers::COMMAND, Key::D);
    shape(&mut harness, "Square");
    assert_eq!(ratio(&harness), 1.0);
}

#[test]
fn the_transparent_color_can_be_chosen() {
    let mut harness = harness();
    stroke(&mut harness, (4, 4), (4, 4));
    press(&mut harness, Modifiers::COMMAND, Key::P);
    assert!(harness.query_by_label("Transparent color").is_none());
    click(&mut harness, "Cancel");
    convert_to_indexed(&mut harness);
    let state = |harness: &Harness<'_, Option<App>>| {
        let sprite = app(harness).document().sprite();
        (sprite.properties().transparent, sprite.flatten(0))
    };
    let (first, look) = state(&harness);
    assert_eq!(first, Some(0));
    let color = app(&harness).primary();
    let index = palette(&harness).iter().position(|other| *other == color).unwrap();
    press(&mut harness, Modifiers::COMMAND, Key::P);
    click(&mut harness, &format!("Transparent color {index}"));
    click(&mut harness, "Apply");
    assert_eq!(state(&harness), (Some(index as u8), look.clone()));
    assert_eq!(palette(&harness)[0], color);
    // Drawing goes on with the same color.
    stroke(&mut harness, (6, 6), (6, 6));
    assert_eq!(app(&harness).document().sprite().color_at(0, 6, 6), Some(color));
    press(&mut harness, Modifiers::COMMAND, Key::Z);
    press(&mut harness, Modifiers::COMMAND, Key::Z);
    assert_eq!(state(&harness), (Some(0), look));
}

#[test]
fn layers_can_have_ids() {
    let mut harness = harness();
    let id = |harness: &Harness<'_, Option<App>>, layer: usize| app(harness).document().sprite().layers()[layer].id();
    press(&mut harness, Modifiers::SHIFT, Key::F2);
    assert!(harness.query_by_label("Copy ID").is_none());
    click(&mut harness, "Cancel");
    menu(&mut harness, "Sprite", "Unique Layer IDs");
    let first = id(&harness, 0).unwrap();
    press(&mut harness, Modifiers::SHIFT, Key::F2);
    harness.get_by_label(&first.to_string());
    click(&mut harness, "Copy ID");
    click(&mut harness, "Cancel");
    press(&mut harness, Modifiers::COMMAND, Key::J);
    assert_eq!(id(&harness, 0), Some(first));
    assert!(id(&harness, 1).is_some_and(|copy| copy != first));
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
    click(&mut harness, "Pivot");
    click(&mut harness, "9-slice");
    let key = app(&harness).document().sprite().slices()[0].keys()[0];
    assert!(key.center.is_some() && key.pivot.is_some());
    click(&mut harness, "Delete slice");
    assert_eq!(bounds(&harness), None);
}

/// The colors of the screen at a few places.
fn colors_at(harness: &mut Harness<'_, Option<App>>, places: &[Pos2]) -> Vec<[u8; 3]> {
    let image = harness.render().unwrap();
    let color = |pos: &Pos2| image.get_pixel(pos.x as u32, pos.y as u32).0;
    places.iter().map(color).map(|[r, g, b, _]| [r, g, b]).collect()
}

#[test]
fn guides_while_something_is_moved() {
    let mut harness = harness();
    const BLUE: [u8; 3] = [13, 110, 253];
    let half = (at(&harness, 1, 0) - at(&harness, 0, 0)) / 2.0;
    // On the line from one pixel to the next, or in the middle of one.
    let corner = |harness: &Harness<'_, Option<App>>, x: i32, y: i32| at(harness, x, y) - half - Vec2::new(0.0, half.x);
    stroke(&mut harness, (4, 4), (4, 4));
    press(&mut harness, Modifiers::SHIFT, Key::N);
    stroke(&mut harness, (20, 12), (20, 12));
    press(&mut harness, Modifiers::NONE, Key::V);

    // The way to the left edge of the canvas, at the height of what is moved.
    let start = at(&harness, 20, 12);
    let way = [at(&harness, 2, 16), at(&harness, 6, 16)];
    assert!(!colors_at(&mut harness, &way).contains(&BLUE));
    button(&mut harness, start, true);
    assert!(!colors_at(&mut harness, &way).contains(&BLUE));
    point(&mut harness, 16, 16);
    assert_eq!(colors_at(&mut harness, &way), [BLUE; 2]);
    // In line with the other layer, along the upper edge of both.
    point(&mut harness, 16, 4);
    let line = corner(&harness, 10, 4) + Vec2::new(half.x, 0.0);
    assert_eq!(colors_at(&mut harness, &[line]), [BLUE]);
    let end = at(&harness, 16, 4);
    button(&mut harness, end, false);
    assert_ne!(colors_at(&mut harness, &[line]), [BLUE]);

    // With the key that selects layers, the distance to the one under the pointer.
    let between = at(&harness, 7, 4);
    point(&mut harness, 4, 4);
    assert_ne!(colors_at(&mut harness, &[between]), [BLUE]);
    hold(&mut harness, Modifiers::COMMAND);
    assert_eq!(colors_at(&mut harness, &[between]), [BLUE]);
    menu(&mut harness, "View", "Show on Canvas");
    click(&mut harness, "Guides While Moving");
    point(&mut harness, 4, 4);
    hold(&mut harness, Modifiers::COMMAND);
    assert_ne!(colors_at(&mut harness, &[between]), [BLUE]);
}

#[test]
fn slices_show_with_every_tool_if_wanted() {
    let mut harness = harness();
    press(&mut harness, Modifiers::NONE, Key::S);
    stroke(&mut harness, (8, 8), (20, 20));
    // On its left edge, away from the handles.
    let edge = at(&harness, 8, 11) - Vec2::new((at(&harness, 1, 0).x - at(&harness, 0, 0).x) / 2.0 + 0.5, 0.0);
    let away = at(&harness, 2, 2);
    harness.event(Event::PointerMoved(away));
    harness.run();
    let shown = colors_at(&mut harness, &[edge])[0];
    press(&mut harness, Modifiers::NONE, Key::B);
    let hidden = colors_at(&mut harness, &[edge])[0];
    assert_ne!(shown, hidden);

    menu(&mut harness, "View", "Show on Canvas");
    click(&mut harness, "Slices with Every Tool");
    press(&mut harness, Modifiers::NONE, Key::Escape);
    harness.event(Event::PointerMoved(away));
    harness.run();
    assert_eq!(colors_at(&mut harness, &[edge])[0], shown);
    // The pencil still draws, right through them.
    stroke(&mut harness, (8, 14), (10, 14));
    assert_eq!(app(&harness).document().sprite().slices()[0].keys()[0].bounds, Bounds::around((8, 8), (20, 20)));
    assert!(!app(&harness).document().active_cel().is_blank());

    let mut storage = Memory::default();
    eframe::App::save(harness.state_mut().as_mut().unwrap(), &mut storage);
    let mut second = self::harness();
    second.state_mut().as_mut().unwrap().restore(&storage);
    menu(&mut second, "View", "Show on Canvas");
    let entry = second.get_by_role_and_label(Role::CheckBox, "Slices with Every Tool");
    assert_eq!(entry.accesskit_node().toggled(), Some(Toggled::True));
}

#[test]
fn the_edges_of_artwork_and_selection() {
    let mut harness = harness();
    stroke(&mut harness, (6, 6), (12, 9));
    let away = at(&harness, 25, 25);
    let corner = |harness: &Harness<'_, Option<App>>, x, y| {
        at(harness, 0, 0) + (at(harness, 1, 1) - at(harness, 0, 0)) * Vec2::new(x as f32 - 0.5, y as f32 - 0.5)
    };
    // Just outside of the left edge, and of the top one.
    let left = corner(&harness, 6, 8) + Vec2::new(-0.5, 5.5);
    let top = corner(&harness, 9, 6) + Vec2::new(5.5, -0.5);
    let toggle = |harness: &mut Harness<'_, Option<App>>, label: &str| {
        menu(harness, "View", "Show on Canvas");
        click(harness, label);
        press(harness, Modifiers::NONE, Key::Escape);
        harness.event(Event::PointerMoved(away));
        harness.run();
    };
    harness.event(Event::PointerMoved(away));
    harness.run();
    let before = colors_at(&mut harness, &[left, top]);
    toggle(&mut harness, "Edges of the Artwork");
    let line = colors_at(&mut harness, &[left, top]);
    assert!(line[0] == line[1] && line[0] != before[0] && line[1] != before[1], "{line:?}");
    // They follow the artwork, and there are none on an empty layer.
    stroke(&mut harness, (3, 8), (3, 8));
    harness.event(Event::PointerMoved(away));
    harness.run();
    let wider = corner(&harness, 3, 8) + Vec2::new(-0.5, 5.5);
    assert_eq!(colors_at(&mut harness, &[wider, left]), [line[0], before[0]]);
    click(&mut harness, "New layer");
    assert_ne!(colors_at(&mut harness, &[wider])[0], line[0]);
    toggle(&mut harness, "Edges of the Artwork");

    // What is selected stays selected without its line.
    press(&mut harness, Modifiers::NONE, Key::M);
    stroke(&mut harness, (15, 15), (20, 20));
    press(&mut harness, Modifiers::NONE, Key::B);
    let edge: Vec<_> = (0..16).map(|i| corner(&harness, 15, 16) + Vec2::new(0.0, i as f32 + 0.5)).collect();
    let dashes = |harness: &mut Harness<'_, Option<App>>| {
        colors_at(harness, &edge).contains(&[255; 3])
    };
    assert!(dashes(&mut harness));
    toggle(&mut harness, "Edges of the Selection");
    assert!(!dashes(&mut harness));
    assert_eq!(selected(&harness), Some(((15, 15), (20, 20), 36)));
}

/// Pixels that are twice as wide as high.
fn use_wide_pixels(harness: &mut Harness<'_, Option<App>>) {
    press(harness, Modifiers::COMMAND, Key::P);
    click(harness, "Double-Wide");
    click(harness, "Apply");
}

#[test]
fn the_edges_go_by_the_shape_of_pixels() {
    let mut harness = harness();
    use_wide_pixels(&mut harness);
    stroke(&mut harness, (6, 6), (12, 9));
    menu(&mut harness, "View", "Show on Canvas");
    click(&mut harness, "Edges of the Artwork");
    press(&mut harness, Modifiers::NONE, Key::Escape);
    let pixel = at(&harness, 1, 1) - at(&harness, 0, 0);
    assert_eq!(pixel.x, 2.0 * pixel.y);
    let away = at(&harness, 28, 28);
    harness.event(Event::PointerMoved(away));
    harness.run();
    // On the outside of the left, right, upper and lower edge.
    let half = pixel / 2.0 + Vec2::splat(0.5);
    let places = [
        at(&harness, 6, 8) - Vec2::new(half.x, 0.0),
        at(&harness, 12, 7) + Vec2::new(half.x, 0.0),
        at(&harness, 9, 6) - Vec2::new(0.0, half.y),
        at(&harness, 7, 9) + Vec2::new(0.0, half.y),
    ];
    let colors = colors_at(&mut harness, &places);
    assert!(colors[0][2] > 200 && colors.iter().all(|color| *color == colors[0]), "{colors:?}");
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

/// The frames that show while it plays for a while, each time it changes.
fn watch(harness: &mut Harness<'_, Option<App>>, steps: usize) -> Vec<usize> {
    let mut seen = vec![app(harness).document().active_frame()];
    for _ in 0..steps {
        harness.step();
        let frame = app(harness).document().active_frame();
        if seen.last() != Some(&frame) {
            seen.push(frame);
        }
    }
    seen
}

#[test]
fn looping_a_few_frames_without_a_tag() {
    let mut harness = harness();
    for _ in 0..4 {
        press(&mut harness, Modifiers::ALT, Key::N);
    }
    click_frame(&mut harness, 4, Modifiers::NONE);
    click_frame(&mut harness, 3, Modifiers::SHIFT);
    press(&mut harness, Modifiers::NONE, Key::F2);
    assert_eq!(app(&harness).document().loop_section(), Some((2, 3)));
    shot(&mut harness, "frames-loop.png");
    harness.key_press(Key::Enter);
    let seen = watch(&mut harness, 40);
    assert!(seen.starts_with(&[2, 3, 2, 3]), "{seen:?}");
    // Stopping it, everything goes on playing.
    harness.get_by_label("Loop of frames 3–4").click();
    let seen = watch(&mut harness, 60);
    assert!(seen.windows(3).any(|frames| frames == [4, 0, 1]), "{seen:?}");
    harness.key_press(Key::Enter);
    harness.run();
    assert_eq!(app(&harness).document().loop_section(), None);

    // The same with the menu and the preview. The same key ends it.
    click_frame(&mut harness, 1, Modifiers::NONE);
    click_frame(&mut harness, 2, Modifiers::SHIFT);
    click(&mut harness, "Playback settings");
    entry(&mut harness, "Loop Selected Frames");
    harness.key_press(Key::F7);
    for _ in 0..40 {
        harness.step();
        assert!(app(&harness).preview_frame() < 2);
    }
    harness.key_press(Key::F7);
    harness.run();
    press(&mut harness, Modifiers::NONE, Key::F2);
    assert_eq!(app(&harness).document().loop_section(), None);
    // With one frame it renames the layer, as ever.
    click_frame(&mut harness, 2, Modifiers::NONE);
    press(&mut harness, Modifiers::NONE, Key::F2);
    press(&mut harness, Modifiers::COMMAND, Key::A);
    harness.event(Event::Text("Body".into()));
    harness.run();
    press(&mut harness, Modifiers::NONE, Key::Enter);
    assert_eq!(layer_names(&harness), ["Body"]);
}

/// Chooses something from the menu next to the play button.
fn set_up_playback(harness: &mut Harness<'_, Option<App>>, label: &str) {
    harness.get_by_label("Playback settings").click();
    harness.step();
    harness.step();
    harness.get_by_role_and_label(Role::CheckBox, label).click();
    harness.step();
    harness.step();
}

#[test]
fn playing_once_and_at_other_speeds() {
    let mut harness = harness();
    for _ in 0..3 {
        press(&mut harness, Modifiers::ALT, Key::N);
    }
    press(&mut harness, Modifiers::NONE, Key::ArrowLeft);
    let frame = |harness: &Harness<'_, Option<App>>| app(harness).document().active_frame();
    let once = |harness: &mut Harness<'_, Option<App>>, steps| {
        harness.key_press_modifiers(Modifiers::SHIFT, Key::Enter);
        harness.step();
        assert!(app(harness).is_playing());
        watch(harness, steps)
    };
    // From the beginning, and it stays at the end.
    assert_eq!(once(&mut harness, 40), [0, 1, 2, 3]);
    assert!(!app(&harness).is_playing());

    press(&mut harness, Modifiers::NONE, Key::ArrowLeft);
    set_up_playback(&mut harness, "Return to Starting Frame on Stop");
    set_up_playback(&mut harness, "2× Speed");
    assert_eq!(once(&mut harness, 20), [0, 1, 2, 3, 2]);
    assert!(!app(&harness).is_playing());
    set_up_playback(&mut harness, "0.25× Speed");
    harness.key_press(Key::Enter);
    assert_eq!(watch(&mut harness, 30), [2, 3]);
    harness.key_press(Key::Enter);
    harness.run();
    assert_eq!(frame(&harness), 2);

    // The next run has the same settings.
    let mut storage = Memory::default();
    eframe::App::save(harness.state_mut().as_mut().unwrap(), &mut storage);
    let mut second = self::harness();
    second.state_mut().as_mut().unwrap().restore(&storage);
    press(&mut second, Modifiers::ALT, Key::N);
    click(&mut second, "Playback settings");
    let on = |label| second.get_by_role_and_label(Role::CheckBox, label).accesskit_node().toggled();
    assert_eq!(on("0.25× Speed"), Some(Toggled::True));
    assert_eq!(on("Normal Speed"), Some(Toggled::False));
    assert_eq!(on("Return to Starting Frame on Stop"), Some(Toggled::True));
}

#[test]
fn the_preview_plays_on_its_own() {
    let mut harness = harness();
    let shown = |harness: &Harness<'_, Option<App>>| {
        (app(harness).document().active_frame(), app(harness).preview_frame())
    };
    press(&mut harness, Modifiers::NONE, Key::F7);
    assert!(!app(&harness).preview_is_playing());
    for x in [2, 4, 6] {
        press(&mut harness, Modifiers::ALT, Key::B);
        stroke(&mut harness, (x, 2), (x, 20));
    }
    let watch = |harness: &mut Harness<'_, Option<App>>, steps: usize| {
        let mut seen = vec![shown(harness).1];
        for _ in 0..steps {
            harness.step();
            let (active, frame) = shown(harness);
            assert_eq!(active, 3);
            if seen.last() != Some(&frame) {
                seen.push(frame);
            }
        }
        seen
    };
    harness.key_press(Key::F7);
    assert_eq!(watch(&mut harness, 40)[..5], [3, 0, 1, 2, 3]);
    assert!(!app(&harness).is_playing());
    // It shows that frame, and not the one on the canvas.
    while shown(&harness).1 != 1 {
        harness.step();
    }
    let preview = app(&harness).preview_rect().unwrap();
    let zoom = preview.width() / 32.0;
    let place = |x: f32| preview.min + Vec2::new(x + 0.5, 10.5) * zoom;
    let [on_its_own, on_the_canvas] = colors_at(&mut harness, &[place(2.0), place(6.0)])[..] else { unreachable!() };
    let red = app(&harness).primary();
    assert_eq!(on_its_own, red[..3]);
    assert_ne!(on_the_canvas, red[..3]);

    // The canvas can play at the same time. Stopping goes back to its frame.
    harness.get_by_label("Pause preview").click();
    harness.run();
    assert_eq!(shown(&harness), (3, 3));
    let set_up = |harness: &mut Harness<'_, Option<App>>, label: &str| {
        click(harness, "Settings for playing the preview");
        harness.get_by_role_and_label(Role::CheckBox, label).click();
        harness.run();
    };
    set_up(&mut harness, "3× Speed");
    set_up(&mut harness, "Stop at the End");
    harness.key_press(Key::F7);
    harness.step();
    assert_eq!(watch(&mut harness, 40), [0, 1, 2, 3]);
    assert!(!app(&harness).preview_is_playing());

    // A hidden preview comes up for it.
    menu_check(&mut harness, "Preview");
    assert_eq!(section(&harness, "Preview"), None);
    harness.key_press(Key::F7);
    harness.step();
    harness.step();
    assert!(section(&harness, "Preview").is_some() && app(&harness).preview_is_playing());

    let mut storage = Memory::default();
    eframe::App::save(harness.state_mut().as_mut().unwrap(), &mut storage);
    let mut second = self::harness();
    second.state_mut().as_mut().unwrap().restore(&storage);
    second.run();
    click(&mut second, "Settings for playing the preview");
    let on = |label| second.get_by_role_and_label(Role::CheckBox, label).accesskit_node().toggled();
    assert_eq!(on("3× Speed"), Some(Toggled::True));
    assert_eq!(on("Stop at the End"), Some(Toggled::True));
}

#[test]
fn the_preview_goes_along_with_the_tag_and_with_changes() {
    let mut harness = harness();
    for _ in 0..3 {
        press(&mut harness, Modifiers::ALT, Key::B);
    }
    // It never comes to rest.
    let press_playing = |harness: &mut Harness<'_, Option<App>>, key| {
        harness.key_press(key);
        harness.step();
        harness.step();
    };
    let seen = |harness: &mut Harness<'_, Option<App>>| {
        let mut seen = Vec::new();
        for _ in 0..60 {
            harness.step();
            seen.push(app(harness).preview_frame());
        }
        seen.sort();
        seen.dedup();
        seen
    };
    harness.key_press(Key::F7);
    assert_eq!(seen(&mut harness), [0, 1, 2, 3]);

    press_playing(&mut harness, Key::Home);
    harness.get_by_label("New tag").click();
    harness.step();
    harness.step();
    type_into(&mut harness, Role::SpinButton, "To frame", "2");
    harness.get_by_label("Create").click();
    harness.step();
    harness.step();
    assert_eq!(seen(&mut harness), [0, 1]);
    press_playing(&mut harness, Key::End);
    assert_eq!(seen(&mut harness), [0, 1, 2, 3]);
    press_playing(&mut harness, Key::Home);
    assert_eq!(seen(&mut harness), [0, 1]);
    press_playing(&mut harness, Key::End);

    // Deleting the frame that shows is no problem.
    while app(&harness).preview_frame() != 3 {
        harness.step();
    }
    harness.key_press_modifiers(Modifiers::ALT, Key::C);
    harness.step();
    assert_eq!(seen(&mut harness), [0, 1, 2]);
    // One frame is nothing to play.
    for _ in 0..2 {
        harness.key_press_modifiers(Modifiers::ALT, Key::C);
        harness.step();
    }
    harness.run();
    assert!(!app(&harness).preview_is_playing());
}

#[test]
fn zooming_and_panning_the_preview() {
    let mut harness = harness();
    let rect = |harness: &Harness<'_, Option<App>>| app(harness).preview_rect().unwrap();
    let (fitted, canvas) = (rect(&harness), app(&harness).sprite_rect());
    let place = fitted.min + Vec2::splat(8.0);
    let wheel = |harness: &mut Harness<'_, Option<App>>, unit, delta| {
        harness.event(Event::PointerMoved(place));
        harness.event(Event::MouseWheel { unit, delta, source: MouseWheelSource::Unknown, phase: TouchPhase::Move, modifiers: Modifiers::NONE });
        harness.run();
    };
    wheel(&mut harness, MouseWheelUnit::Line, Vec2::new(0.0, 1.0));
    let closer = rect(&harness);
    assert!(closer.width() > fitted.width());
    // What is below the pointer stays there.
    let before = (place - fitted.min) / fitted.width();
    let after = (place - closer.min) / closer.width();
    assert!((before - after).length() < 0.02, "{before:?} {after:?}");
    wheel(&mut harness, MouseWheelUnit::Point, Vec2::new(5.0, -3.0));
    assert_eq!(rect(&harness).min, closer.min + Vec2::new(5.0, -3.0));
    button(&mut harness, place, true);
    harness.event(Event::PointerMoved(place + Vec2::new(-20.0, 0.0)));
    harness.run();
    button(&mut harness, place + Vec2::new(-20.0, 0.0), false);
    assert_eq!(rect(&harness).min, closer.min + Vec2::new(-15.0, -3.0));
    // Some of it always stays in sight.
    wheel(&mut harness, MouseWheelUnit::Point, Vec2::new(9000.0, 0.0));
    let section = harness.get_by_label("Preview of the sprite").rect();
    assert_eq!(rect(&harness).left(), section.right() - 16.0);
    assert_eq!(app(&harness).sprite_rect(), canvas);

    click(&mut harness, "Fit preview");
    assert_eq!(rect(&harness), fitted);
    click(&mut harness, "Zoom in on preview");
    assert!(rect(&harness).width() > fitted.width());
    assert_eq!(rect(&harness).center(), fitted.center());
    click(&mut harness, "Zoom out of preview");
    click(&mut harness, "Zoom out of preview");
    assert!(rect(&harness).width() < fitted.width());
}

#[test]
fn the_preview_goes_by_the_shape_of_pixels() {
    let mut harness = harness();
    use_wide_pixels(&mut harness);
    press(&mut harness, Modifiers::ALT, Key::B);
    stroke(&mut harness, (20, 5), (20, 25));
    press(&mut harness, Modifiers::NONE, Key::ArrowLeft);
    let red = app(&harness).primary();
    // Where that line is, and what is next to it.
    let line = |harness: &mut Harness<'_, Option<App>>| {
        let rect = app(harness).preview_rect().unwrap();
        assert_eq!(rect.width(), 2.0 * rect.height());
        let place = |x: f32| rect.min + Vec2::new(x, 14.5) * rect.size() / 32.0;
        let colors = colors_at(harness, &[place(20.1), place(20.9), place(19.9), place(21.1)]);
        colors.iter().map(|color| *color == red[..3]).collect::<Vec<_>>()
    };
    let there = [true, true, false, false];
    assert_eq!(line(&mut harness), [false; 4]);
    // On the frame of the canvas, and on one that only plays.
    press(&mut harness, Modifiers::NONE, Key::ArrowRight);
    assert_eq!(line(&mut harness), there);
    press(&mut harness, Modifiers::NONE, Key::ArrowLeft);
    harness.key_press(Key::F7);
    while app(&harness).preview_frame() != 1 {
        harness.step();
    }
    assert_eq!(line(&mut harness), there);
    press(&mut harness, Modifiers::NONE, Key::F7);
    press(&mut harness, Modifiers::NONE, Key::ArrowRight);

    // What is under the pointer stays there, and the zoom is that of the canvas.
    let before = app(&harness).preview_rect().unwrap();
    let pointer = before.min + before.size() * Vec2::new(0.6, 0.4);
    harness.event(Event::PointerMoved(pointer));
    harness.event(Event::MouseWheel {
        unit: MouseWheelUnit::Line,
        delta: Vec2::new(0.0, 1.0),
        source: MouseWheelSource::Unknown,
        phase: TouchPhase::Move,
        modifiers: Modifiers::NONE,
    });
    harness.run();
    let after = app(&harness).preview_rect().unwrap();
    assert!(after.height() > before.height());
    let moved = (pointer - after.min) / after.size() - Vec2::new(0.6, 0.4);
    assert!(moved.length() < 0.02, "{moved:?}");
    harness.get_by_label(&format!("{}%", after.height() / 32.0 * 100.0));
    let away = after.min;
    harness.event(Event::PointerMoved(away));
    harness.run();
    assert_eq!(line(&mut harness), there);
}

#[test]
fn frames_that_show_for_long_end_too() {
    let mut harness = harness();
    press(&mut harness, Modifiers::ALT, Key::N);
    press(&mut harness, Modifiers::NONE, Key::Home);
    type_into(&mut harness, Role::SpinButton, "Frame duration", "600");
    press(&mut harness, Modifiers::NONE, Key::Enter);
    assert_eq!(app(&harness).document().sprite().frames()[0].duration_ms, 600);
    set_up_playback(&mut harness, "0.25× Speed");
    harness.key_press(Key::Enter);
    // That makes 2.4 seconds.
    assert_eq!(watch(&mut harness, 135), [0]);
    assert_eq!(watch(&mut harness, 25), [0, 1]);
}

#[test]
fn repeats_of_tags_count_during_playback() {
    let mut harness = harness();
    for _ in 0..2 {
        press(&mut harness, Modifiers::ALT, Key::N);
    }
    click(&mut harness, "New tag");
    type_into(&mut harness, Role::TextInput, "Name", "Blink");
    type_into(&mut harness, Role::SpinButton, "From frame", "2");
    type_into(&mut harness, Role::SpinButton, "Repeat", "2");
    choose(&mut harness, "Direction");
    click(&mut harness, "Reverse");
    click(&mut harness, "Create");
    let tag = app(&harness).document().sprite().tags()[0].clone();
    assert_eq!((tag.from, tag.to, tag.repeat), (1, 2, 2));

    set_up_playback(&mut harness, "3× Speed");
    press(&mut harness, Modifiers::NONE, Key::Home);
    harness.key_press(Key::Enter);
    let seen = watch(&mut harness, 40);
    assert!(seen.starts_with(&[0, 2, 1, 2, 1, 0, 2]), "{seen:?}");
    // Settings work right away.
    set_up_playback(&mut harness, "Ignore Tags and Loop All Frames");
    assert!(app(&harness).is_playing());
    let seen = watch(&mut harness, 40);
    assert!(seen.windows(2).all(|pair| pair[1] == (pair[0] + 1) % 3), "{seen:?}");
    set_up_playback(&mut harness, "Ignore Tags and Loop All Frames");
    set_up_playback(&mut harness, "Follow Tags Inside and Repeats");
    harness.key_press(Key::Enter);
    harness.run();
    // Now the tag loops, whatever it says.
    press(&mut harness, Modifiers::NONE, Key::End);
    harness.key_press(Key::Enter);
    let seen = watch(&mut harness, 40);
    assert!(seen.starts_with(&[2, 1, 2, 1, 2, 1, 2]), "{seen:?}");
}

#[test]
fn going_to_a_frame_by_number_or_tag() {
    let mut harness = harness();
    for _ in 0..4 {
        press(&mut harness, Modifiers::ALT, Key::N);
    }
    click(&mut harness, "New tag");
    type_into(&mut harness, Role::TextInput, "Name", "Walk left");
    type_into(&mut harness, Role::SpinButton, "From frame", "3");
    click(&mut harness, "Create");
    let go = |harness: &mut Harness<'_, Option<App>>, text: &str| {
        press(harness, Modifiers::ALT, Key::G);
        // It is ready to type in.
        harness.event(Event::Text(text.to_owned()));
        harness.run();
        press(harness, Modifiers::NONE, Key::Enter);
        app(harness).document().active_frame()
    };
    assert_eq!(go(&mut harness, "2"), 1);
    assert_eq!(go(&mut harness, "99"), 4);
    assert_eq!(go(&mut harness, "walk"), 2);
    assert!(!app(&harness).is_playing());
    // There is no such tag, so it keeps asking.
    assert_eq!(go(&mut harness, "run"), 2);
    harness.get_by_label("Go to frame");
    harness.event(Event::Text("1".to_owned()));
    harness.run();
    click(&mut harness, "Go");
    assert_eq!(app(&harness).document().active_frame(), 0);
}

#[test]
fn reversing_the_selected_frames() {
    let mut harness = harness();
    let color = app(&harness).primary();
    stroke(&mut harness, (3, 3), (3, 3));
    for _ in 0..2 {
        press(&mut harness, Modifiers::ALT, Key::B);
    }
    click(&mut harness, "New layer");
    stroke(&mut harness, (6, 3), (6, 3));
    let drawn = |harness: &Harness<'_, Option<App>>| {
        let sprite = app(harness).document().sprite();
        [0, 1, 2].map(|frame| [3, 6].map(|x| sprite.color_at(frame, x, 3) == Some(color)))
    };
    let before = [[true, false], [false, false], [false, true]];
    assert_eq!(drawn(&harness), before);

    drag(&mut harness, "Layer 1, frame 1", "Layer 1, frame 3");
    menu(&mut harness, "Frame", "Reverse Cels");
    assert_eq!(drawn(&harness), [[false, false], [false, false], [true, true]]);
    press(&mut harness, Modifiers::COMMAND, Key::Z);
    assert_eq!(drawn(&harness), before);
    // All layers, though only one of them is selected.
    menu(&mut harness, "Frame", "Reverse Frames");
    assert_eq!(drawn(&harness), [[false, true], [false, false], [true, false]]);
    assert_eq!(app(&harness).selected_cels().frames(), 0..=2);
    press(&mut harness, Modifiers::COMMAND, Key::Z);
    assert_eq!(drawn(&harness), before);
}

/// The picture of a frame in the timeline, and the number below it.
fn frame_tile(harness: &Harness<'_, Option<App>>, frame: usize) -> (Pos2, Pos2) {
    let rect = harness.get_by_role_and_label(Role::ListItem, &format!("Frame {frame}")).rect();
    (rect.lerp_inside(Vec2::new(0.5, 0.3)), rect.lerp_inside(Vec2::new(0.5, 0.9)))
}

fn with_modifiers(
    harness: &mut Harness<'_, Option<App>>,
    modifiers: Modifiers,
    run: impl FnOnce(&mut Harness<'_, Option<App>>),
) {
    harness.event(Event::ModifiersChanged(modifiers));
    run(harness);
    harness.event(Event::ModifiersChanged(Modifiers::NONE));
    harness.run();
}

fn click_frame(harness: &mut Harness<'_, Option<App>>, frame: usize, modifiers: Modifiers) {
    let (pos, _) = frame_tile(harness, frame);
    with_modifiers(harness, modifiers, |harness| {
        button(harness, pos, true);
        button(harness, pos, false);
    });
}

/// Frames that last 1 ms, 2 ms and so on, to tell them apart.
fn numbered_frames(harness: &mut Harness<'_, Option<App>>, count: usize) {
    for _ in 1..count {
        press(harness, Modifiers::ALT, Key::B);
    }
    for number in 1..=count {
        click_frame(harness, number, Modifiers::NONE);
        type_into(harness, Role::SpinButton, "Frame duration", &number.to_string());
        press(harness, Modifiers::NONE, Key::Enter);
    }
}

fn durations(harness: &Harness<'_, Option<App>>) -> Vec<u16> {
    app(harness).document().sprite().frames().iter().map(|frame| frame.duration_ms).collect()
}

#[test]
fn several_frames_at_once() {
    let mut harness = harness();
    numbered_frames(&mut harness, 6);
    let selected = |harness: &Harness<'_, Option<App>>| app(harness).selected_frames();
    let active = |harness: &Harness<'_, Option<App>>| app(harness).document().active_frame();

    click_frame(&mut harness, 2, Modifiers::NONE);
    click_frame(&mut harness, 4, Modifiers::SHIFT);
    assert_eq!((selected(&harness), active(&harness)), (vec![1, 2, 3], 3));
    // From the same one again, and all layers count.
    click_frame(&mut harness, 1, Modifiers::SHIFT);
    assert_eq!(selected(&harness), [0, 1]);
    assert_eq!(app(&harness).selected_cels().frames(), 0..=1);
    assert_eq!(app(&harness).selected_layers(), [0]);
    click_frame(&mut harness, 5, Modifiers::COMMAND);
    click_frame(&mut harness, 2, Modifiers::COMMAND);
    assert_eq!((selected(&harness), active(&harness)), (vec![0, 4], 4));
    shot(&mut harness, "frames-selected.png");

    // Several are deleted, and come back in one step.
    press(&mut harness, Modifiers::NONE, Key::Delete);
    assert_eq!(durations(&harness), [2, 3, 4, 6]);
    press(&mut harness, Modifiers::COMMAND, Key::Z);
    assert_eq!(durations(&harness), [1, 2, 3, 4, 5, 6]);

    // Dragging over the numbers selects.
    let ((_, from), (_, to)) = (frame_tile(&harness, 5), frame_tile(&harness, 3));
    drag_to(&mut harness, from, to);
    assert_eq!((selected(&harness), active(&harness)), (vec![2, 3, 4], 2));
    assert_eq!(durations(&harness), [1, 2, 3, 4, 5, 6]);
    // The menu is for all of them.
    let (pos, _) = frame_tile(&harness, 4);
    right_click(&mut harness, pos);
    entry(&mut harness, "Reverse Frames");
    assert_eq!(durations(&harness), [1, 2, 5, 4, 3, 6]);
    assert_eq!(selected(&harness), [2, 3, 4]);
    click(&mut harness, "New tag");
    click(&mut harness, "Create");
    let tag = |harness: &Harness<'_, Option<App>>| {
        let tag = &app(harness).document().sprite().tags()[0];
        (tag.from, tag.to)
    };
    assert_eq!(tag(&harness), (2, 4));
    press(&mut harness, Modifiers::ALT, Key::N);
    assert_eq!(durations(&harness), [1, 2, 5, 4, 3, 5, 4, 3, 6]);
    assert_eq!(selected(&harness), [5, 6, 7]);
    press(&mut harness, Modifiers::ALT, Key::C);
    assert_eq!(durations(&harness), [1, 2, 5, 4, 3, 6]);
}

/// Copies, cuts or pastes with the keys. The other end of the clipboard has
/// what was copied here.
fn clipboard(harness: &mut Harness<'_, Option<App>>, event: Event) {
    harness.event(event);
    harness.run();
}

#[test]
fn copying_cels_frames_and_layers() {
    let paste = || Event::Paste("text".into());
    let row = |harness: &Harness<'_, Option<App>>, name: &str| {
        harness.get_by_role_and_label(Role::ListItem, name).rect().center()
    };
    let painted = |harness: &Harness<'_, Option<App>>| -> Vec<Vec<bool>> {
        let layers = app(harness).document().sprite().layers();
        let frames = app(harness).document().sprite().frames().len();
        layers.iter().map(|layer| (0..frames).map(|frame| !layer.cel(frame).is_blank()).collect()).collect()
    };
    let mut harness = harness();
    numbered_frames(&mut harness, 3);
    click_frame(&mut harness, 1, Modifiers::NONE);
    stroke(&mut harness, (4, 4), (6, 4));

    // A frame, as that was clicked last.
    click_frame(&mut harness, 1, Modifiers::NONE);
    clipboard(&mut harness, Event::Copy);
    click_frame(&mut harness, 3, Modifiers::NONE);
    clipboard(&mut harness, paste());
    assert_eq!((durations(&harness), painted(&harness)), (vec![1, 2, 3, 1], vec![vec![true, false, false, true]]));
    assert_eq!(app(&harness).selected_frames(), [3]);
    // What was pasted has the keys.
    clipboard(&mut harness, Event::Cut);
    assert_eq!(durations(&harness), [1, 2, 3]);
    click_frame(&mut harness, 1, Modifiers::NONE);
    click_frame(&mut harness, 2, Modifiers::SHIFT);
    clipboard(&mut harness, Event::Copy);
    clipboard(&mut harness, paste());
    assert_eq!((durations(&harness), app(&harness).selected_frames()), (vec![1, 2, 1, 2, 3], vec![2, 3]));
    press(&mut harness, Modifiers::COMMAND, Key::Z);
    assert_eq!(durations(&harness), [1, 2, 3]);

    // A cel.
    let pos = cel(&harness, "Layer 1", 1);
    drag_to(&mut harness, pos, pos);
    clipboard(&mut harness, Event::Cut);
    let pos = cel(&harness, "Layer 1", 3);
    drag_to(&mut harness, pos, pos);
    clipboard(&mut harness, paste());
    assert_eq!(painted(&harness), [[false, false, true]]);
    assert!(app(&harness).document().selection().is_none());

    // The whole layer, into another sprite. That gets more frames.
    let pos = row(&harness, "Layer 1");
    drag_to(&mut harness, pos, pos);
    clipboard(&mut harness, Event::Copy);
    new_sprite(&mut harness, "16");
    clipboard(&mut harness, paste());
    assert_eq!(layer_names(&harness), ["Layer 1", "Layer 1 copy"]);
    assert_eq!(painted(&harness), [[false; 3], [false, false, true]]);
    assert_eq!(durations(&harness)[2], 3);

    // Artwork again once something is clicked elsewhere, or selected.
    let pos = row(&harness, "Layer 1");
    drag_to(&mut harness, pos, pos);
    stroke(&mut harness, (1, 1), (2, 1));
    clipboard(&mut harness, Event::Cut);
    assert_eq!((layer_names(&harness).len(), painted(&harness)[0][0]), (2, false));
    clipboard(&mut harness, paste());
    assert_eq!((layer_names(&harness).len(), painted(&harness)[0][0]), (2, true));
    let pos = row(&harness, "Layer 1");
    drag_to(&mut harness, pos, pos);
    clipboard(&mut harness, Event::Cut);
    assert_eq!(layer_names(&harness).len(), 2);
    press(&mut harness, Modifiers::COMMAND, Key::D);
    clipboard(&mut harness, Event::Cut);
    assert_eq!(layer_names(&harness), ["Layer 1 copy"]);
    // The last one stays, and is emptied instead.
    click_frame(&mut harness, 3, Modifiers::NONE);
    let pos = row(&harness, "Layer 1 copy");
    drag_to(&mut harness, pos, pos);
    clipboard(&mut harness, Event::Cut);
    assert_eq!(painted(&harness), [[false; 3]]);
}

#[test]
fn menus_copy_parts_of_the_timeline() {
    let mut harness = harness();
    numbered_frames(&mut harness, 3);
    click_frame(&mut harness, 1, Modifiers::NONE);
    click_frame(&mut harness, 2, Modifiers::SHIFT);
    // The usual entries say what they are for.
    harness.get_by_role_and_label(Role::Button, "Edit").click();
    harness.run();
    harness.get_by_label_contains("Cut Frames");
    entry(&mut harness, "Copy Frames");
    harness.get_by_role_and_label(Role::Button, "Frame").click();
    harness.run();
    entry(&mut harness, "Copy and Paste");
    shot(&mut harness, "copy-frames.png");
    entry(&mut harness, "Cut Frames");
    assert_eq!(durations(&harness), [3]);
    clipboard(&mut harness, Event::Paste("text".into()));
    assert_eq!(durations(&harness), [3, 1, 2]);

    let pos = harness.get_by_role_and_label(Role::ListItem, "Layer 1").rect().center();
    right_click(&mut harness, pos);
    entry(&mut harness, "Copy and Paste");
    entry(&mut harness, "Copy Layer");
    clipboard(&mut harness, Event::Paste("text".into()));
    assert_eq!(layer_names(&harness), ["Layer 1", "Layer 1 copy"]);
    // Locked layers take no cels, and it says so.
    let pos = cel(&harness, "Layer 1", 1);
    right_click(&mut harness, pos);
    entry(&mut harness, "Copy and Paste");
    entry(&mut harness, "Copy Cel");
    press(&mut harness, Modifiers::SHIFT, Key::L);
    clipboard(&mut harness, Event::Paste("text".into()));
    harness.get_by_label_contains("is locked");
}

#[test]
fn one_duration_for_the_selected_frames() {
    let mut harness = harness();
    numbered_frames(&mut harness, 4);
    let set = |harness: &mut Harness<'_, Option<App>>, duration: &str| {
        type_into(harness, Role::SpinButton, "Frame duration", duration);
        press(harness, Modifiers::NONE, Key::Enter);
    };
    click_frame(&mut harness, 1, Modifiers::NONE);
    click_frame(&mut harness, 3, Modifiers::COMMAND);
    set(&mut harness, "250");
    assert_eq!(durations(&harness), [250, 2, 250, 4]);
    // Those of selected cels, too.
    let (from, to) = (cel(&harness, "Layer 1", 2), cel(&harness, "Layer 1", 3));
    drag_to(&mut harness, from, to);
    set(&mut harness, "40");
    assert_eq!(durations(&harness), [250, 40, 40, 4]);
    press(&mut harness, Modifiers::COMMAND, Key::Z);
    assert_eq!(durations(&harness), [250, 2, 250, 4]);
    press(&mut harness, Modifiers::COMMAND, Key::Z);
    assert_eq!(durations(&harness), [1, 2, 3, 4]);
}

#[test]
fn frames_can_be_counted_from_zero() {
    let mut harness = harness();
    for _ in 0..2 {
        press(&mut harness, Modifiers::ALT, Key::N);
    }
    click(&mut harness, "Timeline settings");
    type_into(&mut harness, Role::SpinButton, "Number of the first frame", "0");
    press(&mut harness, Modifiers::NONE, Key::Enter);
    shot(&mut harness, "timeline-settings.png");
    close_popup(&mut harness);
    // Everywhere.
    harness.get_by_label("2 / 2");
    harness.get_by_label("Frame 2 of 2");
    click(&mut harness, "Frame 0");
    assert_eq!(app(&harness).document().active_frame(), 0);
    harness.get_by_role_and_label(Role::Cell, "Layer 1, frame 0");
    press(&mut harness, Modifiers::ALT, Key::G);
    harness.event(Event::Text("1".to_owned()));
    harness.run();
    press(&mut harness, Modifiers::NONE, Key::Enter);
    assert_eq!(app(&harness).document().active_frame(), 1);
    click(&mut harness, "New tag");
    let field = |label| harness.get_by_role_and_label(Role::SpinButton, label).value();
    assert_eq!((field("From frame").as_deref(), field("To frame").as_deref()), (Some("1"), Some("1")));
    type_into(&mut harness, Role::SpinButton, "From frame", "0");
    click(&mut harness, "Create");
    let tag = app(&harness).document().sprite().tags()[0].clone();
    assert_eq!((tag.from, tag.to), (0, 1));

    // The next run counts the same way.
    let mut storage = Memory::default();
    eframe::App::save(harness.state_mut().as_mut().unwrap(), &mut storage);
    let mut second = self::harness();
    second.state_mut().as_mut().unwrap().restore(&storage);
    press(&mut second, Modifiers::ALT, Key::N);
    second.get_by_label("Frame 1 of 1");
}

#[test]
fn cels_show_their_artwork() {
    let mut harness = harness();
    stroke(&mut harness, (2, 2), (28, 28));
    click(&mut harness, "New layer");
    stroke(&mut harness, (20, 4), (26, 4));
    press(&mut harness, Modifiers::ALT, Key::N);
    stroke(&mut harness, (20, 8), (26, 8));
    press(&mut harness, Modifiers::ALT, Key::B);
    let height = |harness: &Harness<'_, Option<App>>| {
        harness.get_by_role_and_label(Role::Cell, "Layer 2, frame 1").rect().height()
    };
    let before = height(&harness);
    click(&mut harness, "Timeline settings");
    click(&mut harness, "Show the artwork of cels");
    type_into(&mut harness, Role::SpinButton, "Picture size", "40");
    press(&mut harness, Modifiers::NONE, Key::Enter);
    click(&mut harness, "Enlarge the one pointed at");
    shot(&mut harness, "cel-picture-settings.png");
    close_popup(&mut harness);
    assert_eq!((before, height(&harness)), (24.0, 46.0));
    shot(&mut harness, "cel-pictures.png");

    // Pointing at one shows it larger, but not if there is nothing.
    let point = |harness: &mut Harness<'_, Option<App>>, layer: &str, frame: usize| {
        let pos = cel(harness, layer, frame);
        harness.event(Event::PointerMoved(pos));
        harness.run_steps(60);
        harness.query_by_role_and_label(Role::Image, &format!("Artwork of {layer}, frame {frame}")).map(|image| image.rect().size())
    };
    assert_eq!(point(&mut harness, "Layer 2", 2), Some(Vec2::splat(160.0)));
    shot(&mut harness, "cel-enlarged.png");
    assert_eq!(point(&mut harness, "Layer 2", 3), None);

    // Larger ones than the frames move those apart.
    click(&mut harness, "Timeline settings");
    type_into(&mut harness, Role::SpinButton, "Picture size", "96");
    press(&mut harness, Modifiers::NONE, Key::Enter);
    click(&mut harness, "Crop to the artwork");
    close_popup(&mut harness);
    let distance = frame_tile(&harness, 2).0.x - frame_tile(&harness, 1).0.x;
    assert_eq!(distance, 102.0);
    assert_eq!(cel(&harness, "Layer 2", 2).x, frame_tile(&harness, 2).0.x);
    click_frame(&mut harness, 2, Modifiers::NONE);
    assert_eq!(app(&harness).document().active_frame(), 1);
    menu(&mut harness, "View", "Light Mode");
    shot(&mut harness, "cel-pictures-large.png");

    let mut storage = Memory::default();
    eframe::App::save(harness.state_mut().as_mut().unwrap(), &mut storage);
    let mut second = self::harness();
    second.state_mut().as_mut().unwrap().restore(&storage);
    press(&mut second, Modifiers::ALT, Key::N);
    assert_eq!(second.get_by_role_and_label(Role::Cell, "Layer 1, frame 1").rect().height(), 102.0);
}

#[test]
fn dragging_several_frames() {
    let mut harness = harness();
    numbered_frames(&mut harness, 5);
    let selected = |harness: &Harness<'_, Option<App>>| app(harness).selected_frames();
    click_frame(&mut harness, 1, Modifiers::NONE);
    click_frame(&mut harness, 3, Modifiers::COMMAND);
    // To before the last one.
    let ((from, _), (to, _)) = (frame_tile(&harness, 3), frame_tile(&harness, 5));
    let to = to - Vec2::new(12.0, 0.0);
    button(&mut harness, from, true);
    harness.event(Event::PointerMoved(to));
    harness.run();
    shot(&mut harness, "frames-moving.png");
    button(&mut harness, to, false);
    assert_eq!(durations(&harness), [2, 4, 1, 3, 5]);
    assert_eq!(selected(&harness), [2, 3]);
    press(&mut harness, Modifiers::COMMAND, Key::Z);
    assert_eq!(durations(&harness), [1, 2, 3, 4, 5]);

    // With Alt they are copied, and Escape gives up.
    click_frame(&mut harness, 4, Modifiers::NONE);
    click_frame(&mut harness, 5, Modifiers::SHIFT);
    let ((from, _), (to, _)) = (frame_tile(&harness, 5), frame_tile(&harness, 1));
    let to = to - Vec2::new(16.0, 0.0);
    button(&mut harness, from, true);
    harness.event(Event::PointerMoved(to));
    harness.run();
    press(&mut harness, Modifiers::NONE, Key::Escape);
    button(&mut harness, to, false);
    assert_eq!((durations(&harness), selected(&harness)), (vec![1, 2, 3, 4, 5], vec![3, 4]));
    with_modifiers(&mut harness, Modifiers::ALT, |harness| drag_to(harness, from, to));
    assert_eq!(durations(&harness), [4, 5, 1, 2, 3, 4, 5]);
    assert_eq!(selected(&harness), [0, 1]);

    // A click selects one of them.
    click_frame(&mut harness, 2, Modifiers::NONE);
    assert_eq!(selected(&harness), [1]);
}

/// Converts with the settings that the dialog has.
fn convert_to_indexed(harness: &mut Harness<'_, Option<App>>) {
    menu(harness, "Sprite", "Convert to Indexed Color…");
    click(harness, "Convert");
}

#[test]
fn indexed_color_and_palette_editing() {
    let mut harness = harness();
    let color = app(&harness).primary();
    stroke(&mut harness, (3, 3), (3, 3));
    convert_to_indexed(&mut harness);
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

#[test]
fn converting_shows_the_result_and_mixes_colors() {
    let mut harness = harness();
    let shown = |harness: &Harness<'_, Option<App>>| app(harness).document().sprite().flatten(0);
    let add = "Add missing colors to the palette";
    set_hex(&mut harness, "A0A020");
    harness.get_by_label_contains("Fill").click();
    harness.run();
    stroke(&mut harness, (0, 0), (0, 0));
    let before = shown(&harness);
    menu(&mut harness, "Palette", "Palette Presets");
    click(&mut harness, "PICO-8 palette");
    click(&mut harness, "Use Palette");

    menu(&mut harness, "Sprite", "Convert to Indexed Color…");
    assert_eq!(shown(&harness), before);
    click(&mut harness, add);
    let plain = shown(&harness);
    assert_ne!(plain, before);
    click(&mut harness, "CIELAB");
    assert_ne!(shown(&harness), plain);
    click(&mut harness, "Weighted");
    assert_eq!(shown(&harness), plain);
    click(&mut harness, "Pattern");
    click(&mut harness, "2 × 2");
    let mixed = shown(&harness);
    let corner = [(1, 0), (0, 1), (1, 1)];
    assert!(corner.iter().any(|(x, y)| mixed.get(*x, *y) != mixed.get(0, 0)));
    assert!(!app(&harness).document().sprite().is_indexed());
    click(&mut harness, "Show on canvas");
    assert_eq!(shown(&harness), before);
    click(&mut harness, "Cancel");
    assert_eq!(shown(&harness), before);

    // The settings are still there.
    menu(&mut harness, "Sprite", "Convert to Indexed Color…");
    click(&mut harness, "Convert");
    assert_eq!(shown(&harness), mixed);
    assert_eq!(palette(&harness).len(), 17);
    press(&mut harness, Modifiers::COMMAND, Key::Z);
    assert_eq!(shown(&harness), before);
    assert!(!app(&harness).document().sprite().is_indexed());

    // Also in the next run.
    let mut storage = Memory::default();
    eframe::App::save(harness.state_mut().as_mut().unwrap(), &mut storage);
    let mut second = self::harness();
    second.state_mut().as_mut().unwrap().restore(&storage);
    menu(&mut second, "Sprite", "Convert to Indexed Color…");
    second.get_by_label("2 × 2");
    click(&mut second, "Convert");
    let transparent = 1;
    assert_eq!(palette(&second).len(), sqb_core::palette::DEFAULT.len() + transparent);
}

#[test]
fn drawing_goes_by_the_chosen_way_to_compare_colors() {
    let mut harness = harness();
    menu(&mut harness, "Palette", "Palette Presets");
    click(&mut harness, "PICO-8 palette");
    click(&mut harness, "Use Palette");
    convert_to_indexed(&mut harness);
    set_hex(&mut harness, "A0A020");
    let drawn = |harness: &mut Harness<'static, Option<App>>, x: i32| {
        stroke(harness, (x, 3), (x, 3));
        app(harness).document().sprite().color_at(0, x, 3).unwrap()
    };
    let usual = drawn(&mut harness, 2);
    menu(&mut harness, "Sprite", "Closest Colors");
    entry(&mut harness, "Compare Colors by CIELAB");
    let lab = drawn(&mut harness, 4);
    assert_ne!(lab, usual);

    // The next run and the dialog have it, too.
    let mut storage = Memory::default();
    eframe::App::save(harness.state_mut().as_mut().unwrap(), &mut storage);
    menu(&mut harness, "Sprite", "Closest Colors");
    entry(&mut harness, "Compare Colors by Weighted RGB");
    assert_eq!(drawn(&mut harness, 6), usual);
    harness.state_mut().as_mut().unwrap().restore(&storage);
    harness.run();
    assert_eq!(drawn(&mut harness, 8), lab);
    press(&mut harness, Modifiers::COMMAND, Key::N);
    click(&mut harness, "Create");
    menu(&mut harness, "Sprite", "Convert to Indexed Color…");
    click(&mut harness, "Add missing colors to the palette");
    harness.get_by_label_contains("people see differences");
    click(&mut harness, "CIEXYZ");
    harness.get_by_label_contains("as the eye takes it in");
    click(&mut harness, "Treat similar colors alike");
    click(&mut harness, "Convert");
}

#[test]
fn patterns_from_images_mix_colors() {
    let folder = std::env::temp_dir().join(format!("sqb-ui-dither-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let write = |name: &str, grays: &[u8]| {
        let pixels = grays.iter().map(|value| [*value, *value, *value, 255]).collect();
        let image = sqb_core::Image::from_pixels(grays.len() as u32, 1, pixels);
        std::fs::write(folder.join(name), sqb_core::encode_png(&image).unwrap()).unwrap();
    };
    write("lines.png", &[0, 90, 180, 250]);
    write("plain.png", &[7, 7]);

    let mut harness = harness();
    set_hex(&mut harness, "A0A020");
    harness.get_by_label_contains("Fill").click();
    harness.run();
    stroke(&mut harness, (0, 0), (0, 0));
    menu(&mut harness, "Palette", "Palette Presets");
    click(&mut harness, "PICO-8 palette");
    click(&mut harness, "Use Palette");
    menu(&mut harness, "Sprite", "Convert to Indexed Color…");
    click(&mut harness, "Add missing colors to the palette");
    click(&mut harness, "Pattern");
    let row = |harness: &Harness<'_, Option<App>>| {
        let image = app(harness).document().sprite().flatten(0);
        (0..8).map(|x| image.get(x, 5).unwrap()).collect::<Vec<_>>()
    };
    let bayer = row(&harness);
    click(&mut harness, "Image");
    let plain = row(&harness);
    assert!(plain.iter().all(|color| *color == plain[0]));
    let load = |harness: &mut Harness<'static, Option<App>>, name: &str| {
        let loaded = harness.state_mut().as_mut().unwrap().load_dither_pattern(&folder.join(name));
        harness.run();
        loaded
    };
    assert!(load(&mut harness, "plain.png").is_err());
    assert!(load(&mut harness, "missing.png").is_err());
    load(&mut harness, "lines.png").unwrap();
    harness.get_by_label("lines, 4 × 1");
    let lines = row(&harness);
    assert!(lines != plain && lines != bayer);
    assert_eq!(lines[..4], lines[4..]);
    click(&mut harness, "Convert");
    assert_eq!(row(&harness), lines);

    // It is still there in the next run.
    let mut storage = Memory::default();
    eframe::App::save(harness.state_mut().as_mut().unwrap(), &mut storage);
    let mut second = self::harness();
    second.state_mut().as_mut().unwrap().restore(&storage);
    menu(&mut second, "Sprite", "Convert to Indexed Color…");
    second.get_by_label("lines, 4 × 1");
    click(&mut second, "Old Pattern");
    second.get_by_label_contains("close to halfway");
    std::fs::remove_dir_all(&folder).unwrap();
}

#[test]
fn grayscale_sprites() {
    let mut harness = harness();
    let shown = |harness: &Harness<'_, Option<App>>| app(harness).document().sprite().color_at(0, 0, 0).unwrap();
    let gray = |value: u8| [value, value, value, 255];
    set_hex(&mut harness, "00C800");
    stroke(&mut harness, (0, 0), (0, 0));
    menu(&mut harness, "Sprite", "Convert to Grayscale…");
    assert_eq!(shown(&harness), gray(143));
    click(&mut harness, "HSV Value");
    assert_eq!(shown(&harness), gray(200));
    click(&mut harness, "HSL Lightness");
    assert_eq!(shown(&harness), gray(100));
    click(&mut harness, "Cancel");
    assert_eq!(shown(&harness), [0, 200, 0, 255]);
    menu(&mut harness, "Sprite", "Convert to Grayscale…");
    click(&mut harness, "Convert");
    assert_eq!(shown(&harness), gray(100));
    assert!(app(&harness).document().sprite().is_gray());
    assert_eq!(palette(&harness).len(), 256);
    harness.get_by_label("Grayscale");

    // What is drawn is gray, whatever the color.
    stroke(&mut harness, (0, 0), (0, 0));
    assert_eq!(shown(&harness), gray(143));
    menu(&mut harness, "Effects", "Invert Colors…");
    assert!(harness.query_by_label("Red").is_none());
    click(&mut harness, "Gray");
    assert_eq!(shown(&harness), gray(143));
    click(&mut harness, "Gray");
    assert_eq!(shown(&harness), gray(112));
    click(&mut harness, "Cancel");

    harness.get_by_label("Sprite").click();
    harness.run();
    assert!(harness.query_by_label_contains("Convert to Grayscale").is_none());
    harness.get_by_label_contains("Convert to Indexed Color");
    press(&mut harness, Modifiers::NONE, Key::Escape);
    menu(&mut harness, "Sprite", "Convert to RGB Color");
    assert!(!app(&harness).document().sprite().is_gray());

    press(&mut harness, Modifiers::COMMAND, Key::N);
    click(&mut harness, "Grayscale");
    click(&mut harness, "Create");
    assert!(app(&harness).document().sprite().is_gray());
}

/// Presses the right button, moves it, and lets go.
fn right_drag(harness: &mut Harness<'_, Option<App>>, from: Pos2, to: Pos2) {
    for (pos, pressed) in [(from, true), (to, false)] {
        harness.event(Event::PointerMoved(pos));
        harness.run();
        harness.event(Event::PointerButton {
            pos,
            button: PointerButton::Secondary,
            pressed,
            modifiers: Modifiers::NONE,
        });
        harness.run();
    }
}

fn right_click(harness: &mut Harness<'_, Option<App>>, pos: Pos2) {
    right_drag(harness, pos, pos);
}

fn right_click_on(harness: &mut Harness<'_, Option<App>>, label: &str) {
    let pos = harness.get_by_label(label).rect().center();
    right_click(harness, pos);
}

/// Chooses an entry of the open menu. Entries have their shortcut in the label.
fn entry(harness: &mut Harness<'_, Option<App>>, label: &str) {
    harness.get_by_label_contains(label).click();
    harness.run();
}

#[test]
fn right_clicking_the_canvas_opens_a_menu_and_dragging_paints() {
    let mut harness = harness();
    let pixel = |harness: &Harness<'_, Option<App>>, x, y| {
        app(harness).document().active_cel().get(x, y).unwrap()
    };
    stroke(&mut harness, (4, 4), (4, 4));
    let left = app(&harness).primary();
    let pos = at(&harness, 4, 4);
    right_click(&mut harness, pos);
    assert_eq!(pixel(&harness, 4, 4), left);
    entry(&mut harness, "Clear Artwork");
    assert!(app(&harness).document().active_cel().is_blank());

    // From where the button was pressed, not from where it became a drag.
    let (from, to) = (at(&harness, 10, 10), at(&harness, 14, 10));
    right_drag(&mut harness, from, to);
    let right = pixel(&harness, 10, 10);
    assert!(right != TRANSPARENT && right != left);
    assert_eq!(pixel(&harness, 14, 10), right);
    assert!(harness.query_by_label_contains("Clear Artwork").is_none());

    // The menu knows what was clicked.
    let pos = at(&harness, 12, 10);
    right_click(&mut harness, pos);
    entry(&mut harness, "Pick as Left Color");
    assert_eq!(app(&harness).primary(), right);

    // It can be the other way around, except next to the sprite.
    let pos = at(&harness, 20, 20);
    right_click(&mut harness, pos);
    entry(&mut harness, "Paint with Right-Click Instead");
    right_click(&mut harness, pos);
    assert_eq!(pixel(&harness, 20, 20), right);
    assert!(harness.query_by_label_contains("Clear Artwork").is_none());
    let outside = app(&harness).sprite_rect().left_top() - Vec2::splat(12.0);
    right_click(&mut harness, outside);
    entry(&mut harness, "Open Menus with Right-Click");
    right_click(&mut harness, pos);
    assert!(harness.query_by_label_contains("Clear Artwork").is_some());

    // The click that closes a menu does not paint.
    let before = app(&harness).document().active_cel().clone();
    stroke(&mut harness, (1, 1), (1, 1));
    assert_eq!(app(&harness).document().active_cel(), &before);
}

/// Chooses what dragging with the right button does.
fn choose_right_drag(harness: &mut Harness<'_, Option<App>>, name: &str) {
    menu(harness, "File", "Settings…");
    click(harness, "Mouse");
    choose(harness, "Right drag");
    // The last one is in the list, if it is the same as before.
    harness.get_all_by_label(name).last().unwrap().click();
    harness.run();
    click(harness, "Done");
}

#[test]
fn the_right_button_does_what_was_chosen() {
    let mut harness = harness();
    let pixel = |harness: &Harness<'_, Option<App>>, x, y| {
        app(harness).document().active_cel().get(x, y).unwrap()
    };
    let right_stroke = |harness: &mut Harness<'_, Option<App>>, from: (i32, i32), to: (i32, i32)| {
        let (from, to) = (at(harness, from.0, from.1), at(harness, to.0, to.1));
        right_drag(harness, from, to);
    };
    stroke(&mut harness, (4, 10), (20, 10));
    let red = pixel(&harness, 4, 10);
    choose_right_drag(&mut harness, "Erase");
    right_stroke(&mut harness, (8, 10), (12, 10));
    assert_eq!([6, 8, 12, 14].map(|x| pixel(&harness, x, 10)), [red, TRANSPARENT, TRANSPARENT, red]);
    // The tool is there again, and it was one step.
    assert_eq!(app(&harness).tool(), Tool::Pencil);
    assert_eq!(app(&harness).document().steps().last(), Some("Eraser"));
    press(&mut harness, Modifiers::COMMAND, Key::Z);
    assert_eq!(pixel(&harness, 8, 10), red);
    // Clicking still is for the menu.
    let pos = at(&harness, 8, 10);
    right_click(&mut harness, pos);
    entry(&mut harness, "Erase with Right-Click Instead");
    right_click(&mut harness, pos);
    assert_eq!(pixel(&harness, 8, 10), TRANSPARENT);
    // The eraser keeps its own use for the right button.
    press(&mut harness, Modifiers::NONE, Key::E);
    right_stroke(&mut harness, (14, 10), (16, 10));
    assert!(![TRANSPARENT, red].contains(&pixel(&harness, 15, 10)));
    assert_eq!(app(&harness).tool(), Tool::Eraser);
    press(&mut harness, Modifiers::NONE, Key::B);

    choose_right_drag(&mut harness, "Select");
    right_stroke(&mut harness, (2, 2), (5, 6));
    let bounds = app(&harness).document().selection().unwrap().bounds();
    assert_eq!((bounds.x, bounds.y, bounds.width, bounds.height), (2, 2, 4, 5));
    assert_eq!(app(&harness).tool(), Tool::Pencil);
    press(&mut harness, Modifiers::COMMAND, Key::D);

    // A layer below is found by its artwork.
    press(&mut harness, Modifiers::SHIFT, Key::N);
    choose_right_drag(&mut harness, "Move a layer");
    right_stroke(&mut harness, (18, 10), (18, 13));
    assert_eq!(app(&harness).document().active_layer(), 0);
    assert_eq!([10, 13].map(|y| pixel(&harness, 18, y)), [TRANSPARENT, red]);

    choose_right_drag(&mut harness, "Pan");
    // With every tool, and it is kept between runs.
    let mut storage = Memory::default();
    eframe::App::save(harness.state_mut().as_mut().unwrap(), &mut storage);
    let mut harness = self::harness();
    harness.state_mut().as_mut().unwrap().restore(&storage);
    for key in [Key::B, Key::M] {
        press(&mut harness, Modifiers::NONE, key);
        let before = app(&harness).sprite_rect().min;
        right_stroke(&mut harness, (8, 8), (10, 8));
        assert!(app(&harness).sprite_rect().min.x > before.x);
    }
    assert!(!app(&harness).document().is_modified());
    choose_right_drag(&mut harness, "Pick a color");
    press(&mut harness, Modifiers::NONE, Key::B);
    let picked = app(&harness).primary();
    stroke(&mut harness, (8, 8), (8, 8));
    press(&mut harness, Modifiers::NONE, Key::X);
    assert_ne!(app(&harness).primary(), picked);
    right_stroke(&mut harness, (8, 8), (8, 8));
    assert_eq!(app(&harness).primary(), picked);
}

#[test]
fn layer_menu_is_about_the_clicked_layer() {
    let mut harness = harness();
    click(&mut harness, "New layer");
    right_click_on(&mut harness, "Layer 1");
    assert_eq!(app(&harness).document().active_layer(), 0);
    entry(&mut harness, "Duplicate Layer");
    assert_eq!(layer_names(&harness), ["Layer 1", "Layer 1 copy", "Layer 2"]);

    // On the buttons of a row, too.
    right_click_on(&mut harness, "Hide Layer 2");
    entry(&mut harness, "Rename Layer");
    press(&mut harness, Modifiers::COMMAND, Key::A);
    harness.event(Event::Text("Top".into()));
    harness.run();
    press(&mut harness, Modifiers::NONE, Key::Enter);
    assert_eq!(layer_names(&harness), ["Layer 1", "Layer 1 copy", "Top"]);

    // Dragging with the right button does not reorder.
    let (from, to) = (harness.get_by_label("Top").rect(), harness.get_by_label("Layer 1").rect());
    right_drag(&mut harness, from.center(), to.center());
    assert_eq!(layer_names(&harness), ["Layer 1", "Layer 1 copy", "Top"]);
}

#[test]
fn frame_and_tag_menus() {
    let mut harness = harness();
    for _ in 0..2 {
        press(&mut harness, Modifiers::ALT, Key::N);
    }
    let frame = |harness: &Harness<'_, Option<App>>| app(harness).document().active_frame();
    right_click_on(&mut harness, "Frame 2");
    assert_eq!(frame(&harness), 1);
    entry(&mut harness, "New Tag…");
    type_into(&mut harness, Role::SpinButton, "To frame", "3");
    click(&mut harness, "Create");
    right_click_on(&mut harness, "Tag Tag 1");
    entry(&mut harness, "Go to Last Frame");
    assert_eq!(frame(&harness), 2);
    press(&mut harness, Modifiers::NONE, Key::Home);
    assert_eq!(frame(&harness), 0);
    right_click_on(&mut harness, "Tag Tag 1");
    entry(&mut harness, "Delete Tag");
    assert!(app(&harness).document().sprite().tags().is_empty());
    right_click_on(&mut harness, "Frame 3");
    entry(&mut harness, "Delete Frame");
    assert_eq!(app(&harness).document().sprite().frames().len(), 2);
}

#[test]
fn slice_menu_and_keys() {
    let mut harness = harness();
    stroke(&mut harness, (1, 1), (1, 1));
    press(&mut harness, Modifiers::NONE, Key::S);
    stroke(&mut harness, (4, 4), (11, 11));
    let names = |harness: &Harness<'_, Option<App>>| -> Vec<String> {
        let slices = app(harness).document().sprite().slices();
        slices.iter().map(|slice| slice.name.clone()).collect()
    };
    let pos = at(&harness, 8, 8);
    right_click(&mut harness, pos);
    entry(&mut harness, "Add Pivot");
    let key = |harness: &Harness<'_, Option<App>>| {
        app(harness).document().sprite().slices()[0].keys()[0]
    };
    assert_eq!(key(&harness).pivot, Some((4, 4)));
    right_click(&mut harness, pos);
    entry(&mut harness, "Duplicate Slice");
    assert_eq!(names(&harness), ["Slice 1", "Slice 1 copy"]);
    press(&mut harness, Modifiers::NONE, Key::F2);
    press(&mut harness, Modifiers::COMMAND, Key::A);
    harness.event(Event::Text("Door".into()));
    harness.run();
    press(&mut harness, Modifiers::NONE, Key::Enter);
    assert_eq!(names(&harness), ["Slice 1", "Door"]);

    // Deletes slices one by one, but never the artwork.
    press(&mut harness, Modifiers::NONE, Key::Delete);
    press(&mut harness, Modifiers::NONE, Key::Delete);
    assert_eq!(names(&harness), ["Slice 1"]);
    assert!(!app(&harness).document().active_cel().is_blank());
}

/// Three slices of 4 × 4 pixels, one after the other from the top left corner.
fn three_slices(harness: &mut Harness<'static, Option<App>>) {
    press(harness, Modifiers::NONE, Key::S);
    for x in [0, 8, 16] {
        stroke(harness, (x, 4), (x + 3, 7));
    }
}

fn slice_corners(harness: &Harness<'_, Option<App>>, frame: usize) -> Vec<(i32, i32)> {
    let slices = app(harness).document().sprite().slices().iter();
    slices.map(|slice| slice.key(frame).unwrap().bounds).map(|bounds| (bounds.x, bounds.y)).collect()
}

fn click_pixel(harness: &mut Harness<'_, Option<App>>, (x, y): (i32, i32), modifiers: Modifiers) {
    let pos = at(harness, x, y);
    harness.event(Event::ModifiersChanged(modifiers));
    harness.event(Event::PointerMoved(pos));
    for pressed in [true, false] {
        harness.event(Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers });
        harness.run();
    }
    harness.event(Event::ModifiersChanged(Modifiers::NONE));
    harness.run();
}

#[test]
fn several_slices_are_selected_and_changed_together() {
    let mut harness = harness();
    three_slices(&mut harness);
    let selected = |harness: &Harness<'_, Option<App>>| app(harness).selected_slices();
    assert_eq!(selected(&harness), [2]);
    // On the canvas.
    click_pixel(&mut harness, (1, 5), Modifiers::SHIFT);
    assert_eq!(selected(&harness), [0, 2]);
    click_pixel(&mut harness, (17, 5), Modifiers::SHIFT);
    assert_eq!(selected(&harness), [0]);
    click_pixel(&mut harness, (9, 5), Modifiers::SHIFT);
    assert_eq!(selected(&harness), [0, 1]);

    // Dragging one takes the other along, in one step.
    stroke(&mut harness, (1, 5), (3, 9));
    assert_eq!(slice_corners(&harness, 0), [(2, 8), (10, 8), (16, 4)]);
    assert_eq!(selected(&harness), [0, 1]);
    press(&mut harness, Modifiers::COMMAND, Key::Z);
    assert_eq!(slice_corners(&harness, 0), [(0, 4), (8, 4), (16, 4)]);
    // So does an edge.
    let corner = at(&harness, 11, 7).lerp(at(&harness, 12, 8), 0.45);
    let target = corner + (at(&harness, 2, 1) - at(&harness, 0, 0));
    drag_to(&mut harness, corner, target);
    let sizes = |harness: &Harness<'_, Option<App>>| {
        let slices = app(harness).document().sprite().slices().iter();
        slices.map(|slice| slice.keys()[0].bounds).map(|bounds| (bounds.width, bounds.height)).collect::<Vec<_>>()
    };
    assert_eq!(sizes(&harness), [(6, 5), (6, 5), (4, 4)]);
    // A click selects only that one.
    click_pixel(&mut harness, (1, 5), Modifiers::NONE);
    assert_eq!(selected(&harness), [0]);

    // In the list, and all of them.
    harness.get_by_label("Slice 3").click_modifiers(Modifiers::SHIFT);
    harness.run();
    assert_eq!(selected(&harness), [0, 1, 2]);
    harness.get_by_label("Slice 2").click_modifiers(Modifiers::COMMAND);
    harness.run();
    assert_eq!(selected(&harness), [0, 2]);
    press(&mut harness, Modifiers::COMMAND, Key::D);
    assert!(selected(&harness).is_empty());
    press(&mut harness, Modifiers::COMMAND, Key::A);
    assert_eq!(selected(&harness), [0, 1, 2]);
    assert!(app(&harness).document().selection().is_none());

    // Everything in the section and the dialog goes for all.
    click(&mut harness, "Pivot");
    assert!(app(&harness).document().sprite().slices().iter().all(|slice| slice.keys()[0].pivot.is_some()));
    press(&mut harness, Modifiers::SHIFT, Key::F2);
    harness.get_by_label("Properties of 3 slices");
    type_into(&mut harness, Role::MultilineTextInput, "Text", "door");
    click(&mut harness, "Apply");
    let slices = app(&harness).document().sprite().slices().to_vec();
    assert!(slices.iter().all(|slice| slice.text == "door"));
    assert_ne!(slices[0].color, slices[1].color);

    press(&mut harness, Modifiers::COMMAND, Key::J);
    assert_eq!(selected(&harness), [3, 4, 5]);
    press(&mut harness, Modifiers::NONE, Key::Delete);
    assert_eq!(app(&harness).document().sprite().slices(), slices);
    let pos = at(&harness, 17, 5);
    right_click(&mut harness, pos);
    entry(&mut harness, "Select All Slices");
    right_click(&mut harness, pos);
    entry(&mut harness, "Delete 3 Slices");
    assert!(app(&harness).document().sprite().slices().is_empty());
    press(&mut harness, Modifiers::COMMAND, Key::Z);
    assert_eq!(app(&harness).document().sprite().slices(), slices);
}

#[test]
fn slices_take_the_artwork_along_if_wanted() {
    let mut harness = harness();
    stroke(&mut harness, (1, 5), (1, 5));
    let color = app(&harness).primary();
    let pixel = |harness: &Harness<'_, Option<App>>, x| app(harness).document().active_cel().get(x, 5);
    three_slices(&mut harness);
    stroke(&mut harness, (1, 6), (1, 16));
    assert_eq!(pixel(&harness, 1), Some(color));
    press(&mut harness, Modifiers::COMMAND, Key::Z);

    click(&mut harness, "Move artwork");
    press(&mut harness, Modifiers::COMMAND, Key::A);
    stroke(&mut harness, (1, 6), (4, 6));
    assert_eq!(slice_corners(&harness, 0), [(3, 4), (11, 4), (19, 4)]);
    assert_eq!([1, 4].map(|x| pixel(&harness, x)), [Some(TRANSPARENT), Some(color)]);
    // Both are one step.
    press(&mut harness, Modifiers::COMMAND, Key::Z);
    assert_eq!(slice_corners(&harness, 0), [(0, 4), (8, 4), (16, 4)]);
    assert_eq!([1, 4].map(|x| pixel(&harness, x)), [Some(color), Some(TRANSPARENT)]);
    // A locked layer stays as it is, but the slices can be moved.
    press(&mut harness, Modifiers::SHIFT, Key::L);
    stroke(&mut harness, (1, 6), (4, 6));
    assert_eq!((slice_corners(&harness, 0)[0], pixel(&harness, 1)), ((3, 4), Some(color)));

    let mut storage = Memory::default();
    eframe::App::save(harness.state_mut().as_mut().unwrap(), &mut storage);
    let mut second = self::harness();
    second.state_mut().as_mut().unwrap().restore(&storage);
    press(&mut second, Modifiers::NONE, Key::S);
    let option = second.get_by_role_and_label(Role::CheckBox, "Move artwork");
    assert_eq!(option.accesskit_node().toggled(), Some(Toggled::True));
}

#[test]
fn swatch_menu_and_swatches_for_the_right_button() {
    let mut harness = harness();
    let color = app(&harness).primary();
    let [r, g, b, _] = color;
    let label = format!("#{r:02X}{g:02X}{b:02X}");
    let count = app(&harness).document().sprite().palette().len();
    right_click_on(&mut harness, &label);
    entry(&mut harness, "Use as Right Color");
    press(&mut harness, Modifiers::NONE, Key::X);
    assert_eq!(app(&harness).primary(), color);
    right_click_on(&mut harness, &label);
    entry(&mut harness, "Delete Color");
    let palette = app(&harness).document().sprite().palette();
    assert_eq!(palette.len(), count - 1);
    assert!(!palette.contains(&color));
}

#[test]
fn palette_colors_have_names() {
    let mut harness = harness();
    let [r, g, b, _] = app(&harness).primary();
    let label = format!("#{r:02X}{g:02X}{b:02X}");
    let names = |harness: &Harness<'_, Option<App>>| {
        let names = app(harness).document().sprite().color_names().iter();
        names.map(|(_, name)| name.to_owned()).collect::<Vec<_>>()
    };
    right_click_on(&mut harness, &label);
    entry(&mut harness, "Name Color…");
    type_into(&mut harness, Role::TextInput, "Name", "Skin");
    press(&mut harness, Modifiers::NONE, Key::Enter);
    assert_eq!(names(&harness), ["Skin"]);
    // It shows when pointing at it.
    let named = format!("Skin, {label}");
    harness.get_by_role_and_label(Role::Button, &named).hover();
    harness.run_steps(40);
    assert!(harness.query_all_by_label(&named).count() > 1);
    assert!(harness.query_by_label(&label).is_none());

    // Files have it, and so have presets.
    let folder = std::env::temp_dir().join(format!("sqb-ui-color-names-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let path = folder.join("named.gpl");
    harness.state_mut().as_mut().unwrap().save_palette(path.clone());
    menu(&mut harness, "Palette", "Save as Preset");
    type_into(&mut harness, Role::TextInput, "Name", "Mine");
    press(&mut harness, Modifiers::NONE, Key::Enter);
    right_click_on(&mut harness, &named);
    entry(&mut harness, "Name Color…");
    type_into(&mut harness, Role::TextInput, "Name", " ");
    press(&mut harness, Modifiers::NONE, Key::Enter);
    assert!(names(&harness).is_empty());
    harness.state_mut().as_mut().unwrap().load_palette(&path);
    harness.run();
    assert_eq!(names(&harness), ["Skin"]);
    press(&mut harness, Modifiers::COMMAND, Key::Z);
    menu(&mut harness, "Palette", "Palette Presets");
    click(&mut harness, "Mine palette");
    click(&mut harness, "Use Palette");
    assert_eq!(names(&harness), ["Skin"]);
    std::fs::remove_dir_all(&folder).unwrap();
}

#[test]
fn closing_several_tabs_asks_about_changed_ones() {
    let mut harness = harness();
    for _ in 0..4 {
        new_sprite(&mut harness, "16");
    }
    stroke(&mut harness, (1, 1), (5, 5));
    right_click_on(&mut harness, "Untitled 3.aseprite");
    entry(&mut harness, "Close Tabs to the Right");
    assert_eq!(app(&harness).active_project(), 3);
    click(&mut harness, "Cancel");
    assert_eq!(app(&harness).project_count(), 4);

    right_click_on(&mut harness, "Untitled 2.aseprite");
    entry(&mut harness, "Close Others");
    click(&mut harness, "Don't Save");
    assert_eq!(tabs(&harness), ["Untitled 2.aseprite"]);
    press(&mut harness, Modifiers::COMMAND | Modifiers::SHIFT, Key::W);
    assert_eq!(tabs(&harness), ["Untitled.aseprite"]);
}

#[test]
fn shortcuts_work_everywhere_but_in_text() {
    let mut harness = harness();
    press(&mut harness, Modifiers::COMMAND, Key::J);
    press(&mut harness, Modifiers::SHIFT, Key::X);
    let layers = app(&harness).document().sprite().layers();
    assert_eq!(layers.iter().map(|l| l.visible).collect::<Vec<_>>(), [true, false]);

    // Deleting text must not delete the layer.
    press(&mut harness, Modifiers::NONE, Key::F2);
    for key in [Key::Backspace, Key::Delete] {
        press(&mut harness, Modifiers::COMMAND, key);
        press(&mut harness, Modifiers::NONE, key);
    }
    press(&mut harness, Modifiers::NONE, Key::Escape);
    assert_eq!(layer_names(&harness), ["Layer 1", "Layer 1 copy"]);

    // They close a menu that is open.
    right_click_on(&mut harness, "Layer 1");
    press(&mut harness, Modifiers::COMMAND, Key::Backspace);
    assert_eq!(layer_names(&harness), ["Layer 1 copy"]);
    assert!(harness.query_by_label_contains("Duplicate Layer").is_none());

    press(&mut harness, Modifiers::COMMAND, Key::Slash);
    assert!(harness.query_by_label("Keyboard shortcuts").is_some());
    click(&mut harness, "Done");
    assert!(harness.query_by_label("Keyboard shortcuts").is_none());
}

/// The button of a command in the list of shortcuts, where others have the same name.
fn choose_shortcut_of(harness: &mut Harness<'_, Option<App>>, text: &str, command: &str) {
    type_into(harness, Role::TextInput, "Find a command or keys", text);
    let field = harness.get_by_role_and_label(Role::TextInput, "Find a command or keys").rect();
    let rows = harness.get_all_by_role_and_label(Role::Button, command);
    let row = rows.into_iter().find(|row| row.rect().top() > field.bottom()).unwrap();
    row.click();
    harness.run();
}

#[test]
fn shortcuts_can_be_changed() {
    let mut harness = harness();
    let shift_command = Modifiers::COMMAND | Modifiers::SHIFT;
    press(&mut harness, Modifiers::COMMAND, Key::Slash);
    choose_shortcut_of(&mut harness, "flatten", "Flatten Layers");
    assert!(harness.query_by_label("No shortcut").is_some());
    click(&mut harness, "Add Shortcut");
    // These can't be used. Everything else waits.
    press(&mut harness, Modifiers::NONE, Key::Space);
    assert!(harness.query_by_label_contains("Space is for panning.").is_some());
    press(&mut harness, Modifiers::NONE, Key::Escape);
    click(&mut harness, "Add Shortcut");
    // Taken by another one, which is asked about.
    press(&mut harness, Modifiers::SHIFT, Key::N);
    assert!(harness.query_by_label_contains("is the shortcut of New Layer.").is_some());
    click(&mut harness, "Other Keys");
    press(&mut harness, shift_command, Key::K);
    assert!(harness.query_by_label("No shortcut").is_none());

    // The system reports these as something else.
    choose_shortcut_of(&mut harness, "new layer", "New Layer");
    click(&mut harness, "Add Shortcut");
    harness.event(Event::Copy);
    harness.run();
    assert!(harness.query_by_label_contains("is the shortcut of Copy.").is_some());
    click(&mut harness, "Use It Here");
    let label = |harness: &Harness<'_, Option<App>>| {
        let buttons = harness.query_all_by_label_contains("Remove ");
        buttons.filter_map(|node| node.accesskit_node().label()).collect::<Vec<_>>()
    };
    let [first, _] = &label(&harness)[..] else { panic!() };
    click(&mut harness, first);
    click(&mut harness, "Done");

    assert_eq!(app(&harness).document().sprite().layers().len(), 1);
    press(&mut harness, Modifiers::SHIFT, Key::N);
    assert_eq!(app(&harness).document().sprite().layers().len(), 1);
    harness.event(Event::Copy);
    harness.run();
    assert_eq!(app(&harness).document().sprite().layers().len(), 2);
    press(&mut harness, shift_command, Key::K);
    assert_eq!(app(&harness).document().sprite().layers().len(), 1);

    // The next run has them too.
    let mut storage = Memory::default();
    eframe::App::save(harness.state_mut().as_mut().unwrap(), &mut storage);
    harness = self::harness();
    harness.state_mut().as_mut().unwrap().restore(&storage);
    harness.event(Event::Copy);
    harness.run();
    assert_eq!(app(&harness).document().sprite().layers().len(), 2);
    press(&mut harness, shift_command, Key::K);
    assert_eq!(app(&harness).document().sprite().layers().len(), 1);

    press(&mut harness, Modifiers::COMMAND, Key::Slash);
    choose_shortcut_of(&mut harness, "flatten", "Flatten Layers");
    click(&mut harness, "Reset");
    assert!(harness.query_by_label("No shortcut").is_some());
    click(&mut harness, "Reset All…");
    click(&mut harness, "Reset");
    click(&mut harness, "Done");
    press(&mut harness, Modifiers::SHIFT, Key::N);
    assert_eq!(app(&harness).document().sprite().layers().len(), 2);
    press(&mut harness, shift_command, Key::K);
    assert_eq!(app(&harness).document().sprite().layers().len(), 2);
}

#[test]
fn any_command_can_be_found_by_name() {
    let mut harness = harness();
    let find = |harness: &mut Harness<'static, Option<App>>, text: &str| {
        press(harness, Modifiers::CTRL, Key::Space);
        harness.event(Event::Text(text.into()));
        harness.run();
    };
    find(&mut harness, "new layer");
    press(&mut harness, Modifiers::NONE, Key::Enter);
    assert_eq!(app(&harness).document().sprite().layers().len(), 2);
    assert!(harness.query_by_label("Find a command").is_none());

    // One in a submenu, with the arrow keys, which leave the layers alone.
    find(&mut harness, "canvas edges");
    let layer = app(&harness).document().active_layer();
    press(&mut harness, Modifiers::NONE, Key::ArrowDown);
    press(&mut harness, Modifiers::NONE, Key::ArrowUp);
    press(&mut harness, Modifiers::NONE, Key::ArrowUp);
    press(&mut harness, Modifiers::NONE, Key::ArrowUp);
    press(&mut harness, Modifiers::NONE, Key::ArrowDown);
    press(&mut harness, Modifiers::NONE, Key::Enter);
    menu(&mut harness, "View", "Show on Canvas");
    let edges = |harness: &Harness<'_, Option<App>>| harness.get_by_label("Edges of the Selection").accesskit_node().toggled();
    assert_eq!(edges(&harness), Some(Toggled::False));
    press(&mut harness, Modifiers::NONE, Key::Escape);
    press(&mut harness, Modifiers::NONE, Key::Escape);
    assert_eq!(app(&harness).document().active_layer(), layer);

    // What can't be done now does nothing. Clicking works as well.
    find(&mut harness, "redo");
    press(&mut harness, Modifiers::NONE, Key::Enter);
    harness.get_by_label("Find a command");
    press(&mut harness, Modifiers::NONE, Key::Escape);
    menu(&mut harness, "Help", "Run Command");
    harness.event(Event::Text("eraser".into()));
    harness.run();
    entry_of_dialog(&mut harness, "Eraser");
    assert_eq!(app(&harness).tool(), Tool::Eraser);
    press(&mut harness, Modifiers::CTRL, Key::Space);
    for _ in 0..12 {
        press(&mut harness, Modifiers::NONE, Key::PageDown);
    }
    press(&mut harness, Modifiers::NONE, Key::Escape);
    assert!(harness.query_by_label("Find a command").is_none());
}

#[test]
fn formulas_are_worked_out() {
    let mut harness = harness();
    let find = |harness: &mut Harness<'static, Option<App>>, text: &str| {
        press(harness, Modifiers::COMMAND, Key::A);
        write(harness, text);
    };
    press(&mut harness, Modifiers::CTRL, Key::Space);
    find(&mut harness, "12*(3+4)");
    harness.get_by_label("= 84");
    // Nothing to copy as long as there is no result, and it says why.
    find(&mut harness, "12/0");
    press(&mut harness, Modifiers::NONE, Key::Enter);
    assert!(harness.get_by_label("Nothing can be divided by 0.").accesskit_node().is_disabled());
    assert_eq!(copied(&harness), None);
    find(&mut harness, "=2^0.5");
    // Only the press, as the clipboard is about the last frame.
    harness.event(Event::Key { key: Key::Enter, physical_key: None, pressed: true, repeat: false, modifiers: Modifiers::NONE });
    harness.step();
    assert_eq!(copied(&harness).as_deref(), Some("1.41421356237"));
    harness.run();
    assert!(harness.query_by_label("Find a command").is_none());

    // Numbers in dialogs and next to the selection can be formulas, too.
    press(&mut harness, Modifiers::COMMAND, Key::N);
    type_into(&mut harness, Role::SpinButton, "Width", "16*3+0.6");
    type_into(&mut harness, Role::SpinButton, "Height", "(100-4)/2");
    press(&mut harness, Modifiers::NONE, Key::Enter);
    let sprite = app(&harness).document().sprite();
    assert_eq!((sprite.width(), sprite.height()), (48, 48));
}

/// Clicks a button in the middle of the window, where dialogs are.
fn entry_of_dialog(harness: &mut Harness<'_, Option<App>>, label: &str) {
    let buttons = harness.query_all_by_label(label).map(|node| node.rect().center());
    let middle = Pos2::new(620.0, 400.0);
    let at = buttons.min_by(|a, b| a.distance(middle).total_cmp(&b.distance(middle))).unwrap();
    button(harness, at, true);
    button(harness, at, false);
    harness.run();
}

/// A row of the undo history: name, middle, and whether it is the current one.
type StepRow = (String, Pos2, bool);

fn steps(harness: &Harness<'_, Option<App>>) -> Vec<StepRow> {
    let corner = section(harness, "History").unwrap() + Vec2::new(-60.0, 12.0);
    let rows = harness.query_all_by_role(Role::Button).filter_map(|node| {
        let middle = node.rect().center();
        let on = node.accesskit_node().toggled()? == Toggled::True;
        (middle.x > corner.x && middle.y > corner.y && middle.y < corner.y + 300.0).then(|| (node.accesskit_node().label().unwrap(), middle, on))
    });
    rows.collect()
}

fn go_to_step(harness: &mut Harness<'_, Option<App>>, name: &str) {
    let at = steps(harness).into_iter().find(|(step, ..)| step == name).unwrap().1;
    button(harness, at, true);
    button(harness, at, false);
    harness.run();
}

#[test]
fn the_history_lists_steps_and_goes_to_them() {
    let mut harness = harness();
    assert!(section(&harness, "History").is_none());
    stroke(&mut harness, (2, 2), (9, 2));
    press(&mut harness, Modifiers::SHIFT, Key::N);
    press(&mut harness, Modifiers::NONE, Key::M);
    stroke(&mut harness, (0, 0), (9, 9));
    stroke(&mut harness, (5, 5), (7, 7));
    press(&mut harness, Modifiers::COMMAND, Key::R);
    click(&mut harness, "Cancel");
    press(&mut harness, Modifiers::NONE, Key::U);
    stroke(&mut harness, (3, 3), (8, 8));
    press(&mut harness, Modifiers::NONE, Key::Backspace);
    let count = app(&harness).document().step_count();

    menu(&mut harness, "File", "Undo History");
    let names = ["Start", "Pencil", "New Layer", "Marquee", "Move", "Rectangle", "Clear"];
    let rows = steps(&harness);
    assert_eq!(rows.iter().map(|row| row.0.as_str()).collect::<Vec<_>>(), names);
    assert!(rows[count].2 && count == 6);
    go_to_step(&mut harness, "Marquee");
    let doc = app(&harness).document();
    assert_eq!((doc.current_step(), doc.step_count()), (3, 6));
    assert_eq!((steps(&harness).iter().position(|row| row.2), doc.selection().unwrap().bounds().width), (Some(3), 10));
    go_to_step(&mut harness, "Start");
    assert!(app(&harness).document().sprite().layers()[0].cel(0).is_blank());
    go_to_step(&mut harness, "Rectangle");
    assert_eq!(app(&harness).document().sprite().layers().len(), 2);
    click(&mut harness, "Undo history");
    assert!(section(&harness, "History").is_none());
}

#[test]
fn steps_that_were_undone_can_stay() {
    let mut harness = harness();
    settings(&mut harness, "Undo");
    click(&mut harness, "Keep steps that were undone");
    click(&mut harness, "Done");
    // It is kept between runs.
    let mut storage = Memory::default();
    eframe::App::save(harness.state_mut().as_mut().unwrap(), &mut storage);
    let mut harness = self::harness();
    harness.state_mut().as_mut().unwrap().restore(&storage);
    harness.run();

    stroke(&mut harness, (2, 2), (9, 2));
    press(&mut harness, Modifiers::SHIFT, Key::N);
    press(&mut harness, Modifiers::COMMAND, Key::Z);
    press(&mut harness, Modifiers::NONE, Key::U);
    stroke(&mut harness, (3, 3), (8, 8));
    menu(&mut harness, "File", "Undo History");
    let layers = |harness: &Harness<'_, Option<App>>| app(harness).document().sprite().layers().len();
    assert_eq!((app(&harness).document().step_count(), layers(&harness)), (3, 1));
    let names = |harness: &Harness<'_, Option<App>>| steps(harness).into_iter().map(|step| step.0).collect::<Vec<_>>();
    assert_eq!(names(&harness), ["Start", "Pencil", "New Layer, on another branch", "Rectangle"]);
    go_to_step(&mut harness, "New Layer, on another branch");
    assert_eq!(names(&harness), ["Start", "Pencil", "New Layer", "Rectangle, on another branch"]);
    assert_eq!((app(&harness).document().current_step(), layers(&harness)), (2, 2));
    // Redo goes where it was last.
    press(&mut harness, Modifiers::COMMAND, Key::Z);
    press(&mut harness, Modifiers::COMMAND | Modifiers::SHIFT, Key::Z);
    assert_eq!(layers(&harness), 2);

    // Without the setting they go, but not before something is done.
    settings(&mut harness, "Undo");
    click(&mut harness, "Keep steps that were undone");
    click(&mut harness, "Done");
    go_to_step(&mut harness, "Rectangle, on another branch");
    assert_eq!((app(&harness).document().step_count(), layers(&harness)), (3, 1));
    stroke(&mut harness, (12, 12), (18, 18));
    assert_eq!(app(&harness).document().step_count(), 3);
    assert!(!steps(&harness).iter().any(|step| step.0.contains("New Layer")));
}

/// The first and last selected pixel, and how many there are.
fn selected(harness: &Harness<'_, Option<App>>) -> Option<((i32, i32), (i32, i32), usize)> {
    let selection = app(harness).document().selection()?;
    let pixels: Vec<_> = selection.pixels().collect();
    Some((pixels[0], *pixels.last()?, pixels.len()))
}

#[test]
fn selecting_and_moving() {
    let mut harness = harness();
    let color = app(&harness).primary();
    let pixel = |harness: &Harness<'_, Option<App>>, x, y| {
        app(harness).document().active_cel().get(x, y).unwrap()
    };
    stroke(&mut harness, (4, 4), (6, 4));
    stroke(&mut harness, (12, 4), (12, 4));

    press(&mut harness, Modifiers::NONE, Key::M);
    assert_eq!(app(&harness).tool(), Tool::Marquee);
    stroke(&mut harness, (6, 6), (4, 4));
    assert_eq!(selected(&harness), Some(((4, 4), (6, 6), 9)));

    // Dragging it moves the pixels, twice without losing what they cover.
    stroke(&mut harness, (5, 5), (13, 5));
    assert_eq!((pixel(&harness, 4, 4), pixel(&harness, 14, 4)), (TRANSPARENT, color));
    stroke(&mut harness, (13, 5), (13, 9));
    assert_eq!(selected(&harness), Some(((12, 8), (14, 10), 9)));
    assert_eq!([12, 13, 14].map(|x| pixel(&harness, x, 8)), [color; 3]);
    assert_eq!([12, 13, 14].map(|x| pixel(&harness, x, 4)), [color, TRANSPARENT, TRANSPARENT]);

    // Other tools stay inside.
    press(&mut harness, Modifiers::NONE, Key::B);
    stroke(&mut harness, (10, 10), (20, 10));
    assert_eq!([11, 12, 14, 15].map(|x| pixel(&harness, x, 10)[3] != 0), [false, true, true, false]);
    press(&mut harness, Modifiers::NONE, Key::Delete);
    assert_eq!((pixel(&harness, 12, 8), pixel(&harness, 12, 4)), (TRANSPARENT, color));

    // A click selects nothing.
    press(&mut harness, Modifiers::NONE, Key::M);
    stroke(&mut harness, (1, 1), (1, 1));
    assert_eq!(selected(&harness), None);
    press(&mut harness, Modifiers::COMMAND, Key::A);
    assert_eq!(selected(&harness), Some(((0, 0), (31, 31), 1024)));
    press(&mut harness, Modifiers::COMMAND, Key::D);
    assert_eq!(selected(&harness), None);
    press(&mut harness, Modifiers::COMMAND, Key::Z);
    assert!(selected(&harness).is_some());
}

#[test]
fn selecting_ellipses_and_with_the_lasso() {
    let mut harness = harness();
    let count = |harness: &Harness<'_, Option<App>>| selected(harness).map_or(0, |s| s.2);
    let shift = |harness: &mut Harness<'_, Option<App>>, held| {
        let modifiers = if held { Modifiers::SHIFT } else { Modifiers::NONE };
        harness.event(Event::ModifiersChanged(modifiers));
        harness.run();
    };
    press(&mut harness, Modifiers::SHIFT, Key::M);
    assert_eq!(app(&harness).tool(), Tool::EllipseMarquee);
    stroke(&mut harness, (4, 4), (8, 8));
    assert_eq!(selected(&harness), Some(((5, 4), (7, 8), 21)));
    // Moving it works as with the others.
    stroke(&mut harness, (6, 6), (16, 6));
    assert_eq!(selected(&harness), Some(((15, 4), (17, 8), 21)));

    // Shift makes a circle, but only adds to the selection when it was held from
    // the beginning.
    let (from, to) = (at(&harness, 2, 14), at(&harness, 6, 16));
    button(&mut harness, from, true);
    harness.event(Event::PointerMoved(to));
    harness.run();
    assert!(count(&harness) < 21);
    shift(&mut harness, true);
    assert_eq!(selected(&harness), Some(((3, 14), (5, 18), 21)));
    button(&mut harness, to, false);
    let (from, to) = (at(&harness, 20, 20), at(&harness, 24, 20));
    button(&mut harness, from, true);
    harness.event(Event::PointerMoved(to));
    harness.run();
    assert_eq!(count(&harness), 21 + 5);
    button(&mut harness, to, false);
    shift(&mut harness, false);
    stroke(&mut harness, (30, 1), (30, 1));
    assert_eq!(count(&harness), 0);

    press(&mut harness, Modifiers::NONE, Key::Q);
    assert_eq!(app(&harness).tool(), Tool::Lasso);
    let path = [(4, 4), (12, 4), (12, 12), (4, 12)].map(|(x, y)| at(&harness, x, y));
    button(&mut harness, path[0], true);
    for pos in &path[1..] {
        harness.event(Event::PointerMoved(*pos));
        harness.run();
    }
    button(&mut harness, path[3], false);
    assert_eq!(selected(&harness), Some(((4, 4), (12, 12), 81)));
    press(&mut harness, Modifiers::COMMAND, Key::Z);
    assert_eq!(selected(&harness), None);
}

#[test]
fn selecting_with_the_polygonal_lasso() {
    let mut harness = harness();
    let click_at = |harness: &mut Harness<'_, Option<App>>, x, y| stroke(harness, (x, y), (x, y));
    press(&mut harness, Modifiers::SHIFT, Key::Q);
    assert_eq!(app(&harness).tool(), Tool::PolygonLasso);

    // Closed by a click on the first corner.
    for (x, y) in [(4, 4), (12, 4), (12, 12), (4, 12)] {
        click_at(&mut harness, x, y);
        assert_eq!(selected(&harness), None);
    }
    click_at(&mut harness, 4, 4);
    assert_eq!(selected(&harness), Some(((4, 4), (12, 12), 81)));

    // Drawing the lines by dragging works too, up to a click where the last one
    // ended. The old selection stays until then.
    stroke(&mut harness, (20, 4), (24, 4));
    stroke(&mut harness, (20, 8), (24, 8));
    assert_eq!(selected(&harness).unwrap().2, 81);
    click_at(&mut harness, 24, 8);
    assert_eq!(selected(&harness), Some(((20, 4), (24, 8), 15)));
    press(&mut harness, Modifiers::COMMAND, Key::Z);
    assert_eq!(selected(&harness).unwrap().2, 81);

    // Keys take corners back, finish or give up.
    for (x, y) in [(16, 20), (20, 20), (30, 30), (28, 2)] {
        click_at(&mut harness, x, y);
    }
    press(&mut harness, Modifiers::COMMAND, Key::Z);
    press(&mut harness, Modifiers::NONE, Key::Backspace);
    press(&mut harness, Modifiers::NONE, Key::Enter);
    assert_eq!(selected(&harness), Some(((16, 20), (20, 20), 5)));
    click_at(&mut harness, 2, 2);
    click_at(&mut harness, 9, 2);
    press(&mut harness, Modifiers::NONE, Key::Escape);
    press(&mut harness, Modifiers::NONE, Key::Enter);
    assert_eq!(selected(&harness), Some(((16, 20), (20, 20), 5)));

    // Shift from the first click on adds, and keeps the lines even later.
    harness.event(Event::ModifiersChanged(Modifiers::SHIFT));
    click_at(&mut harness, 2, 2);
    click_at(&mut harness, 9, 3);
    click_at(&mut harness, 9, 3);
    harness.event(Event::ModifiersChanged(Modifiers::NONE));
    harness.run();
    assert_eq!(selected(&harness), Some(((2, 2), (20, 20), 5 + 8)));

    // Another tool forgets it. A double-click elsewhere selects nothing.
    click_at(&mut harness, 2, 28);
    press(&mut harness, Modifiers::NONE, Key::B);
    press(&mut harness, Modifiers::SHIFT, Key::Q);
    click_at(&mut harness, 28, 28);
    click_at(&mut harness, 28, 28);
    assert_eq!(selected(&harness), None);
}

#[test]
fn curves_contours_and_polygons() {
    let mut harness = harness();
    let painted = |harness: &Harness<'_, Option<App>>| -> Vec<(i32, i32)> {
        let cel = app(harness).document().active_cel();
        let all = (0..32).flat_map(|y| (0..32).map(move |x| (x, y)));
        all.filter(|(x, y)| cel.get(*x, *y).unwrap()[3] != 0).collect()
    };
    let click_at = |harness: &mut Harness<'_, Option<App>>, x, y| stroke(harness, (x, y), (x, y));

    // A line first, then what it bends towards. Nothing is drawn before that.
    press(&mut harness, Modifiers::NONE, Key::K);
    assert_eq!(app(&harness).tool(), Tool::Curve);
    stroke(&mut harness, (4, 20), (24, 20));
    click_at(&mut harness, 4, 4);
    assert!(painted(&harness).is_empty());
    click_at(&mut harness, 24, 4);
    let curve = painted(&harness);
    assert!(curve.contains(&(4, 20)) && curve.contains(&(24, 20)) && curve.contains(&(14, 8)));
    press(&mut harness, Modifiers::COMMAND, Key::Z);
    assert!(painted(&harness).is_empty());

    // Enter leaves it straight, Escape gives up.
    stroke(&mut harness, (4, 20), (24, 20));
    press(&mut harness, Modifiers::NONE, Key::Enter);
    assert_eq!(painted(&harness).len(), 21);
    stroke(&mut harness, (4, 25), (24, 25));
    press(&mut harness, Modifiers::NONE, Key::Escape);
    press(&mut harness, Modifiers::COMMAND, Key::Z);
    assert!(painted(&harness).is_empty());

    press(&mut harness, Modifiers::SHIFT, Key::D);
    assert_eq!(app(&harness).tool(), Tool::Polygon);
    let corners = [(4, 4), (12, 4), (12, 12), (4, 12)];
    for (x, y) in corners {
        click_at(&mut harness, x, y);
    }
    assert!(painted(&harness).is_empty());
    click_at(&mut harness, 4, 4);
    assert_eq!(painted(&harness).len(), 81);
    press(&mut harness, Modifiers::COMMAND, Key::Z);

    // Both share the setting. Going around something shows it all the time.
    click(&mut harness, "Outline");
    press(&mut harness, Modifiers::NONE, Key::D);
    assert_eq!(app(&harness).tool(), Tool::Contour);
    let path = corners.map(|(x, y)| at(&harness, x, y));
    button(&mut harness, path[0], true);
    for pos in &path[1..] {
        harness.event(Event::PointerMoved(*pos));
        harness.run();
    }
    assert_eq!(painted(&harness).len(), 32);
    button(&mut harness, path[3], false);
    assert_eq!(painted(&harness).len(), 32);
    press(&mut harness, Modifiers::COMMAND, Key::Z);
    assert!(painted(&harness).is_empty() && !app(&harness).document().can_undo());
}

#[test]
fn spraying_goes_on_while_the_button_is_held() {
    let mut harness = harness();
    let painted = |harness: &Harness<'_, Option<App>>| {
        let cel = app(harness).document().active_cel();
        cel.pixels().iter().filter(|p| p[3] != 0).count()
    };
    press(&mut harness, Modifiers::SHIFT, Key::B);
    assert_eq!(app(&harness).tool(), Tool::Spray);
    let pos = at(&harness, 16, 16);
    harness.event(Event::PointerMoved(pos));
    harness.event(Event::PointerButton {
        pos,
        button: PointerButton::Primary,
        pressed: true,
        modifiers: Modifiers::NONE,
    });
    harness.step();
    let first = painted(&harness);
    assert!(first >= 1);
    harness.run_steps(30);
    let later = painted(&harness);
    assert!(later > first + 20, "{first} {later}");
    harness.event(Event::PointerButton {
        pos,
        button: PointerButton::Primary,
        pressed: false,
        modifiers: Modifiers::NONE,
    });
    harness.run();
    let all = painted(&harness);
    harness.run_steps(10);
    assert_eq!(painted(&harness), all);
    let cel = app(&harness).document().active_cel();
    // As far as the radius of 8 reaches.
    assert!((0..32).all(|i| cel.get(i, 4).unwrap()[3] == 0 && cel.get(27, i).unwrap()[3] == 0));
    press(&mut harness, Modifiers::COMMAND, Key::Z);
    assert_eq!(painted(&harness), 0);
}

#[test]
fn blurring_mixes_with_what_is_around() {
    let mut harness = harness();
    let alpha = |harness: &Harness<'_, Option<App>>, x, y| {
        app(harness).document().active_cel().get(x, y).unwrap()[3]
    };
    stroke(&mut harness, (4, 4), (12, 4));
    press(&mut harness, Modifiers::NONE, Key::R);
    assert_eq!(app(&harness).tool(), Tool::Blur);
    // It has no use for a color.
    assert!(harness.query_by_label("Ink").is_none());
    stroke(&mut harness, (6, 4), (8, 4));
    assert_eq!([5, 6, 7, 8, 9].map(|x| alpha(&harness, x, 4)), [255, 85, 85, 85, 255]);
    assert_eq!(app(&harness).document().active_cel().get(7, 4).unwrap()[..3], app(&harness).primary()[..3]);
    press(&mut harness, Modifiers::COMMAND, Key::Z);
    assert_eq!(alpha(&harness, 7, 4), 255);

    // The right button does the same.
    type_into(&mut harness, Role::SpinButton, "Strength", "50");
    press(&mut harness, Modifiers::NONE, Key::Escape);
    let (from, to) = (at(&harness, 7, 4), at(&harness, 9, 4));
    right_drag(&mut harness, from, to);
    assert!((168..=172).contains(&alpha(&harness, 7, 4)), "{}", alpha(&harness, 7, 4));

    // A brush of one's own only lends its shape.
    press(&mut harness, Modifiers::NONE, Key::B);
    press(&mut harness, Modifiers::COMMAND, Key::B);
    stroke(&mut harness, (9, 4), (11, 4));
    press(&mut harness, Modifiers::NONE, Key::R);
    stroke(&mut harness, (7, 5), (7, 5));
    assert!([6, 7, 8].iter().all(|x| (1..255).contains(&alpha(&harness, *x, 5))));
    assert_eq!([5, 9].map(|x| alpha(&harness, x, 5)), [0; 2]);
}

#[test]
fn jumbling_moves_pixels_around() {
    let mut harness = harness();
    let pixels = |harness: &Harness<'_, Option<App>>| app(harness).document().active_cel().pixels().to_vec();
    stroke(&mut harness, (4, 8), (20, 8));
    let before = pixels(&harness);
    // It shares a key with the blur tool.
    press(&mut harness, Modifiers::NONE, Key::R);
    press(&mut harness, Modifiers::NONE, Key::R);
    assert_eq!(app(&harness).tool(), Tool::Jumble);
    for _ in 0..5 {
        press(&mut harness, Modifiers::NONE, Key::CloseBracket);
    }
    stroke(&mut harness, (6, 8), (18, 8));
    let after = pixels(&harness);
    assert_ne!(after, before);
    let color = app(&harness).primary();
    assert!(after.iter().all(|pixel| [color, TRANSPARENT].contains(pixel)));
    press(&mut harness, Modifiers::COMMAND, Key::Z);
    assert_eq!(pixels(&harness), before);

    // The key brings back the one used last.
    press(&mut harness, Modifiers::NONE, Key::B);
    press(&mut harness, Modifiers::NONE, Key::R);
    assert_eq!(app(&harness).tool(), Tool::Jumble);
}

/// Types as if with the keyboard.
fn write(harness: &mut Harness<'_, Option<App>>, text: &str) {
    harness.event(Event::Text(text.into()));
    harness.run();
}

#[test]
fn text_is_typed_on_the_canvas() {
    let mut harness = harness();
    let color = app(&harness).primary();
    press(&mut harness, Modifiers::NONE, Key::T);
    assert_eq!(app(&harness).tool(), Tool::Text);
    stroke(&mut harness, (3, 4), (3, 4));
    assert!(colored(&harness).is_empty());
    write(&mut harness, "l");
    let one = colored(&harness);
    assert!(!one.is_empty());
    // Keys do not choose tools meanwhile.
    press(&mut harness, Modifiers::NONE, Key::B);
    write(&mut harness, "b");
    assert_eq!(app(&harness).tool(), Tool::Text);
    let two = colored(&harness);
    assert!(two.len() > one.len());
    let cel = app(&harness).document().active_cel();
    assert!(two.iter().all(|(x, y)| cel.get(*x, *y) == Some(color)));
    press(&mut harness, Modifiers::NONE, Key::Backspace);
    assert_eq!(colored(&harness), one);
    // The clipboard is for the text too.
    press(&mut harness, Modifiers::COMMAND, Key::A);
    write(&mut harness, "lb");
    assert_eq!(colored(&harness), two);

    press(&mut harness, Modifiers::NONE, Key::Enter);
    assert_eq!(colored(&harness), two);
    // All of it is one step, and keys choose tools again.
    press(&mut harness, Modifiers::NONE, Key::B);
    assert_eq!(app(&harness).tool(), Tool::Pencil);
    press(&mut harness, Modifiers::COMMAND, Key::Z);
    assert!(colored(&harness).is_empty());
    assert!(!app(&harness).document().is_modified());

    // Escape leaves nothing behind.
    press(&mut harness, Modifiers::NONE, Key::T);
    stroke(&mut harness, (3, 4), (3, 4));
    write(&mut harness, "l");
    press(&mut harness, Modifiers::NONE, Key::Escape);
    assert!(colored(&harness).is_empty());
    assert!(!app(&harness).document().can_undo());
}

#[test]
fn text_changes_until_it_is_finished() {
    let mut harness = harness();
    press(&mut harness, Modifiers::NONE, Key::T);
    stroke(&mut harness, (6, 4), (6, 4));
    write(&mut harness, "l");
    let plain = colored(&harness);
    type_into(&mut harness, Role::SpinButton, "Text size", "18");
    press(&mut harness, Modifiers::NONE, Key::Enter);
    let large = colored(&harness);
    assert!(large.len() > plain.len());
    // Enter there was only for the number. Typing goes on.
    write(&mut harness, "l");
    assert!(colored(&harness).len() > large.len());
    press(&mut harness, Modifiers::NONE, Key::Backspace);
    press(&mut harness, Modifiers::COMMAND, Key::B);
    assert!(colored(&harness).len() > large.len());
    click(&mut harness, "Bold");
    assert_eq!(colored(&harness), large);

    // An outline goes around, in the right color with both.
    let (left, right) = (app(&harness).primary(), app(&harness).document().background_color());
    let count = |harness: &Harness<'_, Option<App>>, color| {
        app(harness).document().active_cel().pixels().iter().filter(|pixel| **pixel == color).count()
    };
    click(&mut harness, "Outline");
    assert!(large.iter().all(|at| !colored(&harness).contains(at)));
    let around = count(&harness, left);
    click(&mut harness, "Both");
    assert_eq!((count(&harness, left), count(&harness, right)), (large.len(), around));
    // The one in the bar at the top, as there is a tool with that name.
    let fills: Vec<_> = harness.get_all_by_label("Fill").map(|fill| fill.rect().center()).collect();
    let fill = fills.into_iter().min_by(|a, b| a.y.total_cmp(&b.y)).unwrap();
    drag_to(&mut harness, fill, fill);
    click(&mut harness, "Smooth edges");
    let cel = app(&harness).document().active_cel();
    assert!(cel.pixels().iter().any(|pixel| (1..255).contains(&pixel[3])));
    click(&mut harness, "Smooth edges");
    assert_eq!(colored(&harness), large);

    // It can be grabbed next to the letters.
    let edge = at(&harness, 6, 4) - Vec2::new(12.0, 0.0);
    let by = at(&harness, 9, 6) - at(&harness, 6, 4);
    drag_to(&mut harness, edge, edge + by);
    let moved: Vec<_> = large.iter().map(|(x, y)| (x + 3, y + 2)).collect();
    let after = colored(&harness);
    assert!(!after.is_empty() && after.iter().all(|at| moved.contains(at)));
    // A click further away finishes, without beginning another one.
    stroke(&mut harness, (30, 1), (30, 1));
    write(&mut harness, "l");
    assert_eq!(colored(&harness), after);
    press(&mut harness, Modifiers::COMMAND, Key::Z);
    assert!(colored(&harness).is_empty());
}

#[test]
fn the_caret_goes_where_it_is_clicked() {
    let mut harness = harness();
    press(&mut harness, Modifiers::NONE, Key::T);
    stroke(&mut harness, (1, 1), (1, 1));
    write(&mut harness, "ll");
    let both = colored(&harness);
    press(&mut harness, Modifiers::SHIFT, Key::Enter);
    write(&mut harness, "l");
    let three = colored(&harness);
    assert!(three.len() > both.len());
    assert!(three.iter().map(|(_, y)| y).max() > both.iter().map(|(_, y)| y).max());
    // Before everything.
    stroke(&mut harness, (1, 5), (1, 5));
    press(&mut harness, Modifiers::NONE, Key::Delete);
    press(&mut harness, Modifiers::NONE, Key::Delete);
    press(&mut harness, Modifiers::NONE, Key::Delete);
    let one = colored(&harness);
    assert_eq!(one.len() * 2, both.len());
    // Dragging selects.
    stroke(&mut harness, (1, 5), (4, 5));
    write(&mut harness, " ");
    assert!(colored(&harness).is_empty());
}

#[test]
fn text_ends_when_something_else_is_done() {
    let mut harness = harness();
    let begin = |harness: &mut Harness<'_, Option<App>>| {
        press(harness, Modifiers::NONE, Key::T);
        stroke(harness, (3, 4), (3, 4));
        write(harness, "l");
        assert!(!colored(harness).is_empty());
    };
    // Undoing takes back the text, not what was done before.
    stroke(&mut harness, (20, 25), (25, 25));
    begin(&mut harness);
    press(&mut harness, Modifiers::COMMAND, Key::Z);
    assert_eq!(colored(&harness).len(), 6);
    // Another tool, or another layer.
    begin(&mut harness);
    click(&mut harness, "Pencil");
    write(&mut harness, "l");
    let after = colored(&harness);
    press(&mut harness, Modifiers::COMMAND, Key::Z);
    assert_eq!(colored(&harness).len(), 6);
    begin(&mut harness);
    click(&mut harness, "New layer");
    write(&mut harness, "l");
    assert!(colored(&harness).is_empty());
    press(&mut harness, Modifiers::COMMAND, Key::Z);
    assert_eq!(colored(&harness), after);
}

#[test]
fn fonts_can_be_looked_for() {
    let mut harness = harness();
    press(&mut harness, Modifiers::NONE, Key::T);
    stroke(&mut harness, (3, 4), (3, 4));
    write(&mut harness, "l");
    let before = colored(&harness);
    harness.get_by_role_and_label(Role::ComboBox, "Font").click();
    harness.run();
    write(&mut harness, "no font is called this");
    assert!(harness.query_by_label("No font has that name.").is_some());
    press(&mut harness, Modifiers::COMMAND, Key::A);
    write(&mut harness, "inter");
    harness.get_by_role_and_label(Role::Button, "Inter").click();
    harness.run();
    assert!(harness.query_by_label("Find a font").is_none());
    // Typing goes on afterwards.
    assert_eq!(colored(&harness), before);
    write(&mut harness, "l");
    assert!(colored(&harness).len() > before.len());
}

#[test]
fn text_from_a_dialog_floats() {
    let mut harness = harness();
    let open = |harness: &mut Harness<'static, Option<App>>| {
        harness.get_by_role_and_label(Role::Button, "Edit").click();
        harness.run();
        click(harness, "Paste Special");
        click(harness, "Insert Text…");
    };
    let selected = |harness: &Harness<'_, Option<App>>| app(harness).document().selection().map(|selection| selection.bounds());
    let color = app(&harness).primary();
    open(&mut harness);
    // Without letters there is nothing to insert.
    press(&mut harness, Modifiers::NONE, Key::Enter);
    write(&mut harness, "l");
    type_into(&mut harness, Role::SpinButton, "Text size", "18");
    press(&mut harness, Modifiers::NONE, Key::Enter);
    assert!(harness.query_by_label("Insert text").is_none());
    let bounds = selected(&harness).unwrap();
    let letter = colored(&harness);
    assert_eq!(letter.len(), (bounds.width * bounds.height) as usize);
    let cel = app(&harness).document().active_cel();
    assert!(letter.iter().all(|(x, y)| cel.get(*x, *y) == Some(color)));
    // In the middle, and ready to be moved.
    assert!((bounds.x + bounds.width / 2 - 16).abs() <= 1 && (bounds.y + bounds.height / 2 - 16).abs() <= 1);
    press(&mut harness, Modifiers::SHIFT, Key::ArrowRight);
    assert_eq!(selected(&harness).unwrap().x, bounds.x + 8);
    assert_eq!(colored(&harness).len(), letter.len());
    press(&mut harness, Modifiers::COMMAND, Key::Z);
    press(&mut harness, Modifiers::COMMAND, Key::Z);
    assert!(colored(&harness).is_empty() && !app(&harness).document().can_undo());

    // It starts with the last text and settings, and Escape leaves everything as it was.
    open(&mut harness);
    press(&mut harness, Modifiers::NONE, Key::Escape);
    assert!(!app(&harness).document().can_undo());
    open(&mut harness);
    click(&mut harness, "Both");
    click(&mut harness, "Insert");
    let around = selected(&harness).unwrap();
    assert_eq!((around.width, around.height), (bounds.width + 2, bounds.height + 2));
    press(&mut harness, Modifiers::COMMAND, Key::Z);

    // Shades of gray, and colors of the palette, also with smooth edges.
    convert_to_indexed(&mut harness);
    open(&mut harness);
    click(&mut harness, "Smooth edges");
    write(&mut harness, "o");
    click(&mut harness, "Insert");
    let sprite = app(&harness).document().sprite();
    let shown = sprite.flatten(0);
    assert!(!shown.is_blank());
    assert!(shown.pixels().iter().all(|pixel| pixel[3] == 0 || sprite.palette().contains(pixel)));
    press(&mut harness, Modifiers::COMMAND, Key::Z);
    menu(&mut harness, "Sprite", "Convert to Grayscale");
    if harness.query_by_label("Convert").is_some() {
        click(&mut harness, "Convert");
    }
    open(&mut harness);
    click(&mut harness, "Insert");
    let shown = app(&harness).document().sprite().flatten(0);
    assert!(!shown.is_blank() && shown.pixels().iter().all(|[r, g, b, _]| r == g && g == b));
}

/// On a tilemap it becomes part of the tiles, even while those are being placed.
#[test]
fn text_from_a_dialog_on_a_tilemap() {
    let mut harness = harness();
    press(&mut harness, Modifiers::SHIFT, Key::T);
    click(&mut harness, "Create");
    click(&mut harness, "Tiles");
    assert!(app(&harness).document().places_tiles());
    menu(&mut harness, "Help", "Run Command");
    write(&mut harness, "insert text");
    press(&mut harness, Modifiers::NONE, Key::Enter);
    write(&mut harness, "l");
    press(&mut harness, Modifiers::NONE, Key::Enter);
    let doc = app(&harness).document();
    assert!(!doc.places_tiles() && !doc.sprite().flatten(0).is_blank());
    assert!(doc.sprite().tilesets()[0].tiles().len() > 1);
    press(&mut harness, Modifiers::COMMAND, Key::Z);
    let doc = app(&harness).document();
    assert!(doc.sprite().flatten(0).is_blank() && doc.sprite().tilesets()[0].tiles().len() == 1);
}

#[test]
fn inks_change_what_drawing_does() {
    let mut harness = harness();
    let pixel = |harness: &Harness<'_, Option<App>>, x, y| {
        app(harness).document().active_cel().get(x, y).unwrap()
    };
    let choose_ink = |harness: &mut Harness<'_, Option<App>>, name: &str| {
        click(harness, "Ink");
        click(harness, name);
        press(harness, Modifiers::NONE, Key::Escape);
        assert!(harness.query_by_label("Simple").is_none());
    };
    let color = app(&harness).primary();
    stroke(&mut harness, (4, 4), (8, 4));

    // Only where something is.
    press(&mut harness, Modifiers::NONE, Key::X);
    let other = app(&harness).primary();
    choose_ink(&mut harness, "Lock Alpha");
    stroke(&mut harness, (6, 4), (12, 4));
    assert_eq!([5, 6, 8, 9].map(|x| pixel(&harness, x, 4)), [color, other, other, TRANSPARENT]);
    press(&mut harness, Modifiers::COMMAND, Key::Z);

    // Half of both, no matter how often a stroke goes over it.
    click(&mut harness, "Ink");
    click(&mut harness, "Alpha Compositing");
    type_into(&mut harness, Role::SpinButton, "Ink opacity", "50");
    press(&mut harness, Modifiers::NONE, Key::Escape);
    press(&mut harness, Modifiers::NONE, Key::Escape);
    let (from, to) = (at(&harness, 5, 4), at(&harness, 7, 4));
    button(&mut harness, from, true);
    for pos in [to, from, to] {
        harness.event(Event::PointerMoved(pos));
        harness.run();
    }
    button(&mut harness, to, false);
    let mixed = pixel(&harness, 6, 4);
    for i in 0..3 {
        let half = (u16::from(color[i]) + u16::from(other[i])) / 2;
        assert!(u16::from(mixed[i]).abs_diff(half) <= 2, "{mixed:?}");
    }
    // The eraser has no use for it.
    press(&mut harness, Modifiers::NONE, Key::E);
    assert!(harness.query_by_label("Ink").is_none());
    stroke(&mut harness, (4, 4), (8, 4));
    assert!(app(&harness).document().active_cel().is_blank());

    // Along the palette, back and forth.
    press(&mut harness, Modifiers::NONE, Key::B);
    let palette = app(&harness).document().sprite().palette().to_vec();
    choose_ink(&mut harness, "Copy Alpha and Color");
    press(&mut harness, Modifiers::NONE, Key::X);
    stroke(&mut harness, (4, 4), (8, 4));
    let place = palette.iter().position(|entry| *entry == color).unwrap();
    choose_ink(&mut harness, "Shading");
    stroke(&mut harness, (4, 4), (12, 4));
    assert_eq!([4, 9].map(|x| pixel(&harness, x, 4)), [palette[place - 1], TRANSPARENT]);
    stroke(&mut harness, (4, 4), (4, 4));
    assert_eq!(pixel(&harness, 4, 4), palette[place - 2]);

    // Shades of one's own can be kept.
    click(&mut harness, "Ink");
    let hex = |i: usize| format!("#{:02X}{:02X}{:02X}", palette[i][0], palette[i][1], palette[i][2]);
    for i in [place - 2, 0, 4] {
        // The other one is in the palette section, further left.
        let hex = hex(i);
        let all = harness.query_all_by_label(&hex).map(|swatch| swatch.rect().center());
        let last = all.max_by(|a, b| a.x.total_cmp(&b.x)).unwrap();
        button(&mut harness, last, true);
        button(&mut harness, last, false);
    }
    click(&mut harness, "Reverse shades");
    click(&mut harness, "Save shades");
    click(&mut harness, "Clear shades");
    click(&mut harness, "Shades 1");
    press(&mut harness, Modifiers::NONE, Key::Escape);
    stroke(&mut harness, (4, 4), (4, 4));
    assert_eq!(pixel(&harness, 4, 4), palette[0]);
}

#[test]
fn the_brush_shows_what_a_click_would_do() {
    let mut harness = harness();
    let show = |harness: &mut Harness<'_, Option<App>>, what: &str| {
        menu(harness, "File", "Settings…");
        click(harness, "Cursor");
        choose(harness, "Brush preview");
        click(harness, what);
        click(harness, "Done");
    };
    let middle = |harness: &mut Harness<'_, Option<App>>, x: i32, y: i32| {
        // Away from the pointer and the lines between pixels.
        let pos = at(harness, x, y) + Vec2::new(-3.0, -3.0);
        colors_at(harness, &[pos])[0]
    };
    let [r, g, b, _] = app(&harness).primary();
    let empty = middle(&mut harness, 8, 8);
    press(&mut harness, Modifiers::NONE, Key::CloseBracket);
    press(&mut harness, Modifiers::NONE, Key::CloseBracket);
    point(&mut harness, 8, 8);
    assert_eq!(middle(&mut harness, 8, 8), [r, g, b]);
    // Its images do too, and nothing has been drawn.
    menu(&mut harness, "View", "Mirror Left and Right");
    point(&mut harness, 8, 8);
    assert_eq!(middle(&mut harness, 23, 8), [r, g, b]);
    assert!(!app(&harness).document().is_modified() && !app(&harness).document().can_undo());
    assert!(app(&harness).document().active_cel().is_blank());
    point(&mut harness, 40, 8);
    assert_eq!(middle(&mut harness, 23, 8), empty);

    // The eraser shows what would be gone.
    stroke(&mut harness, (8, 8), (8, 8));
    press(&mut harness, Modifiers::NONE, Key::E);
    point(&mut harness, 20, 20);
    assert_eq!(middle(&mut harness, 8, 8), [r, g, b]);
    point(&mut harness, 8, 8);
    assert_eq!(middle(&mut harness, 8, 8), empty);
    show(&mut harness, "Result");
    point(&mut harness, 8, 8);
    assert_eq!(middle(&mut harness, 8, 8), [r, g, b]);

    // Without any preview, there is not even a line.
    press(&mut harness, Modifiers::NONE, Key::B);
    let edge = at(&harness, 20, 19) - Vec2::new(0.0, 6.0);
    show(&mut harness, "Nothing");
    point(&mut harness, 40, 20);
    let before = colors_at(&mut harness, &[edge]);
    point(&mut harness, 20, 20);
    assert_eq!(middle(&mut harness, 20, 20), empty);
    assert_eq!(colors_at(&mut harness, &[edge]), before);
    show(&mut harness, "Edges");
    point(&mut harness, 20, 20);
    assert_eq!(middle(&mut harness, 20, 20), empty);
    assert_eq!(colors_at(&mut harness, &[edge]), [[255; 3]]);
}

#[test]
fn the_crosshair_and_its_color() {
    let mut harness = harness();
    let set = |harness: &mut Harness<'_, Option<App>>, what: &str| {
        menu(harness, "File", "Settings…");
        click(harness, "Cursor");
        choose(harness, "Crosshair");
        click(harness, what);
    };
    let cursor = |harness: &Harness<'_, Option<App>>| harness.output().platform_output.cursor_icon;
    point(&mut harness, 10, 10);
    assert_eq!(cursor(&harness), CursorIcon::Crosshair);
    set(&mut harness, "Large");
    click(&mut harness, "Done");
    point(&mut harness, 10, 10);
    assert_eq!(cursor(&harness), CursorIcon::None);
    let arm = at(&harness, 10, 10) + Vec2::new(10.0, 0.0);
    assert_eq!(colors_at(&mut harness, &[arm, arm + Vec2::new(0.0, 1.5)]), [[255; 3], [0; 3]]);
    // Only over the canvas, and where there would have been one.
    press(&mut harness, Modifiers::NONE, Key::V);
    point(&mut harness, 10, 10);
    assert_ne!(cursor(&harness), CursorIcon::None);
    press(&mut harness, Modifiers::NONE, Key::B);

    set(&mut harness, "On the pixels");
    click(&mut harness, "One color for crosshair and edges");
    // There is another one in the Color section.
    harness.get_all_by_role_and_label(Role::ColorWell, "Hex color").last().unwrap().click();
    harness.run();
    press(&mut harness, Modifiers::COMMAND, Key::A);
    harness.event(Event::Text("00FF00".into()));
    harness.run();
    press(&mut harness, Modifiers::NONE, Key::Enter);
    // That key is also the one for being done.
    if harness.query_by_label("Done").is_some() {
        click(&mut harness, "Done");
    }
    let mut storage = Memory::default();
    eframe::App::save(harness.state_mut().as_mut().unwrap(), &mut storage);
    let mut second = self::harness();
    second.state_mut().as_mut().unwrap().restore(&storage);
    second.run();
    point(&mut second, 10, 10);
    let places = [at(&second, 12, 10), at(&second, 10, 7), at(&second, 14, 10), at(&second, 10, 10) - Vec2::new(0.0, 6.0)];
    let green = [0, 255, 0];
    assert_eq!(colors_at(&mut second, &places)[..2], [green; 2]);
    assert_ne!(colors_at(&mut second, &places)[2], green);
    assert_eq!(colors_at(&mut second, &places)[3], green);
}

#[test]
fn brushes_made_of_the_sprite() {
    let mut harness = harness();
    let painted = |harness: &Harness<'_, Option<App>>| {
        let cel = app(harness).document().active_cel();
        let positions = (0..32).flat_map(|y| (0..32).map(move |x| (x, y)));
        positions.filter(|(x, y)| cel.get(*x, *y).unwrap()[3] != 0).collect::<Vec<_>>()
    };
    let undo = |harness: &mut Harness<'_, Option<App>>| press(harness, Modifiers::COMMAND, Key::Z);
    // A corner in two colors: the second one is below the first.
    stroke(&mut harness, (4, 4), (5, 4));
    press(&mut harness, Modifiers::NONE, Key::X);
    stroke(&mut harness, (4, 5), (4, 5));
    let (below, above) = (app(&harness).primary(), app(&harness).document().active_cel().get(4, 4));
    let corner = vec![(4, 4), (5, 4), (4, 5)];
    assert_eq!(painted(&harness), corner);

    // Of what is selected.
    press(&mut harness, Modifiers::NONE, Key::M);
    stroke(&mut harness, (4, 4), (5, 5));
    press(&mut harness, Modifiers::COMMAND, Key::B);
    assert_eq!((app(&harness).tool(), selected(&harness)), (Tool::Pencil, None));
    stroke(&mut harness, (11, 11), (11, 11));
    assert_eq!(painted(&harness)[3..], [(10, 10), (11, 10), (10, 11)]);
    let cel = app(&harness).document().active_cel();
    assert_eq!((cel.get(10, 10), cel.get(10, 11)), (above, Some(below)));
    undo(&mut harness);
    // The right button uses the shape, the eraser too.
    let (from, to) = (at(&harness, 11, 11), at(&harness, 12, 11));
    right_drag(&mut harness, from, to);
    assert_eq!(app(&harness).document().active_cel().get(10, 11), above);
    undo(&mut harness);
    press(&mut harness, Modifiers::NONE, Key::E);
    stroke(&mut harness, (6, 5), (6, 5));
    assert_eq!(painted(&harness), [(4, 4), (4, 5)]);
    undo(&mut harness);
    press(&mut harness, Modifiers::NONE, Key::B);

    // Flipped and larger.
    press(&mut harness, Modifiers::SHIFT, Key::H);
    assert_eq!(painted(&harness), corner);
    stroke(&mut harness, (11, 11), (11, 11));
    assert_eq!(painted(&harness)[3..], [(10, 10), (11, 10), (11, 11)]);
    undo(&mut harness);
    press(&mut harness, Modifiers::NONE, Key::CloseBracket);
    stroke(&mut harness, (12, 12), (12, 12));
    assert_eq!(painted(&harness).len(), 3 + 12);
    undo(&mut harness);

    // Back to the usual ones, and to the saved one with its key. It is as it
    // was when it was saved.
    click(&mut harness, "Square brush");
    stroke(&mut harness, (11, 11), (11, 11));
    assert_eq!(painted(&harness).len(), 4);
    undo(&mut harness);
    press(&mut harness, Modifiers::ALT, Key::Num1);
    stroke(&mut harness, (11, 11), (11, 11));
    assert_eq!(painted(&harness)[3..], [(10, 10), (11, 10), (10, 11)]);
    undo(&mut harness);
    // Nothing is there yet.
    press(&mut harness, Modifiers::ALT, Key::Num2);
    assert_eq!(app(&harness).document().active_cel().pixels().len(), 32 * 32);

    // Filling repeats it.
    press(&mut harness, Modifiers::NONE, Key::U);
    press(&mut harness, Modifiers::NONE, Key::U);
    assert_eq!(app(&harness).tool(), Tool::FilledRectangle);
    stroke(&mut harness, (11, 11), (14, 14));
    assert_eq!(painted(&harness).len(), 3 + 12);
}

#[test]
fn brushes_are_kept_with_what_belongs_to_them() {
    let mut harness = harness();
    let color = app(&harness).primary();
    click(&mut harness, "Round brush");
    for _ in 0..4 {
        press(&mut harness, Modifiers::NONE, Key::CloseBracket);
    }
    click(&mut harness, "Brushes");
    click(&mut harness, "Free place 3");
    harness.get_by_role_and_label(Role::CheckBox, "Left color").click();
    harness.run();
    press(&mut harness, Modifiers::NONE, Key::Escape);
    click(&mut harness, "Square brush");
    press(&mut harness, Modifiers::NONE, Key::OpenBracket);
    press(&mut harness, Modifiers::NONE, Key::X);
    press(&mut harness, Modifiers::NONE, Key::M);
    press(&mut harness, Modifiers::ALT, Key::Num3);
    assert_eq!((app(&harness).tool(), app(&harness).primary()), (Tool::Pencil, color));
    stroke(&mut harness, (10, 10), (10, 10));
    let cel = app(&harness).document().active_cel();
    assert_eq!(cel.pixels().iter().filter(|p| p[3] != 0).count(), 21);
    click(&mut harness, "Brushes");
    click(&mut harness, "Delete saved brush");
    assert!(harness.query_by_label("Saved brush 3").is_none());
}

#[test]
fn moving_layers_and_copying_by_dragging() {
    let mut harness = harness();
    let painted = |harness: &Harness<'_, Option<App>>, layer: usize| -> Vec<(i32, i32)> {
        let cel = app(harness).document().sprite().layers()[layer].cel(0);
        let all = (0..32).flat_map(|y| (0..32).map(move |x| (x, y)));
        all.filter(|(x, y)| cel.get(*x, *y).unwrap()[3] != 0).collect()
    };
    // A drag with keys held, from one pixel to another.
    let drag = |harness: &mut Harness<'_, Option<App>>, modifiers: Modifiers, from: (i32, i32), to: (i32, i32)| {
        harness.event(Event::ModifiersChanged(modifiers));
        let (from, to) = (at(harness, from.0, from.1), at(harness, to.0, to.1));
        for (pos, pressed) in [(from, Some(true)), (to, None), (to, Some(false))] {
            harness.event(Event::PointerMoved(pos));
            if let Some(pressed) = pressed {
                harness.event(Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers });
            }
            harness.run();
        }
        harness.event(Event::ModifiersChanged(Modifiers::NONE));
        harness.run();
    };
    stroke(&mut harness, (4, 4), (6, 4));
    press(&mut harness, Modifiers::SHIFT, Key::N);
    stroke(&mut harness, (20, 20), (20, 20));

    // The active layer, wherever the pointer is.
    press(&mut harness, Modifiers::NONE, Key::V);
    assert_eq!(app(&harness).tool(), Tool::Move);
    drag(&mut harness, Modifiers::NONE, (5, 4), (7, 5));
    assert_eq!((painted(&harness, 0).len(), painted(&harness, 1)), (3, vec![(22, 21)]));
    drag(&mut harness, Modifiers::SHIFT, (5, 4), (7, 9));
    assert_eq!(painted(&harness, 1), [(22, 26)]);
    press(&mut harness, Modifiers::NONE, Key::ArrowLeft);
    assert_eq!(painted(&harness, 1), [(21, 26)]);
    for _ in 0..3 {
        press(&mut harness, Modifiers::COMMAND, Key::Z);
    }
    assert_eq!(painted(&harness, 1), [(20, 20)]);

    // The one that is clicked.
    click(&mut harness, "Clicked layer");
    drag(&mut harness, Modifiers::NONE, (5, 4), (5, 8));
    assert_eq!((app(&harness).document().active_layer(), painted(&harness, 0)[0]), (0, (4, 8)));
    // Escape puts it back, even if the button stays down.
    let (from, to) = (at(&harness, 5, 8), at(&harness, 9, 9));
    button(&mut harness, from, true);
    harness.event(Event::PointerMoved(to));
    harness.run();
    assert_eq!(painted(&harness, 0)[0], (8, 9));
    press(&mut harness, Modifiers::NONE, Key::Escape);
    button(&mut harness, to, false);
    assert_eq!(painted(&harness, 0)[0], (4, 8));

    // With any other tool.
    press(&mut harness, Modifiers::NONE, Key::B);
    drag(&mut harness, Modifiers::COMMAND, (20, 20), (24, 20));
    assert_eq!((app(&harness).document().active_layer(), painted(&harness, 1)), (1, vec![(24, 20)]));

    // Inside a selection it copies, outside it moves the layer as usual.
    press(&mut harness, Modifiers::NONE, Key::M);
    drag(&mut harness, Modifiers::NONE, (23, 19), (25, 21));
    drag(&mut harness, Modifiers::COMMAND, (24, 20), (27, 23));
    assert_eq!(painted(&harness, 1), [(24, 20), (27, 23)]);
    press(&mut harness, Modifiers::COMMAND, Key::Z);
    assert_eq!(painted(&harness, 1), [(24, 20)]);
    drag(&mut harness, Modifiers::COMMAND, (5, 8), (6, 8));
    assert_eq!((app(&harness).document().active_layer(), painted(&harness, 0)[0]), (0, (5, 8)));
}

#[test]
fn clicking_artwork_selects_its_layer() {
    let mut harness = harness();
    stroke(&mut harness, (4, 4), (6, 4));
    press(&mut harness, Modifiers::SHIFT, Key::N);
    stroke(&mut harness, (20, 20), (20, 20));
    let click_at = |harness: &mut Harness<'_, Option<App>>, x, y, modifiers| {
        let pos = at(harness, x, y);
        with_modifiers(harness, modifiers, |harness| {
            button(harness, pos, true);
            button(harness, pos, false);
        });
        app(harness).selected_layers()
    };
    let undo = |harness: &Harness<'_, Option<App>>| app(harness).document().sprite().clone();
    let before = undo(&harness);
    // With all kinds of tools, and where there is nothing it stays.
    for key in [Key::B, Key::E, Key::U, Key::V, Key::M] {
        press(&mut harness, Modifiers::NONE, key);
        assert_eq!(click_at(&mut harness, 5, 4, Modifiers::COMMAND), [0], "{key:?}");
        assert_eq!(click_at(&mut harness, 10, 10, Modifiers::COMMAND), [0], "{key:?}");
        assert_eq!(click_at(&mut harness, 20, 20, Modifiers::COMMAND), [1], "{key:?}");
    }
    assert_eq!(undo(&harness), before);

    // One of several, which dragging moves together.
    let row = harness.get_by_role_and_label(Role::ListItem, "Layer 1").rect().center();
    with_modifiers(&mut harness, Modifiers::SHIFT, |harness| drag_to(harness, row, row));
    assert_eq!(app(&harness).selected_layers(), [0, 1]);
    assert_eq!(click_at(&mut harness, 20, 20, Modifiers::COMMAND), [1]);

    // The option does it without the key, and is still on the next time.
    press(&mut harness, Modifiers::NONE, Key::V);
    assert_eq!(click_at(&mut harness, 5, 4, Modifiers::NONE), [1]);
    click(&mut harness, "Clicked layer");
    assert_eq!(click_at(&mut harness, 5, 4, Modifiers::NONE), [0]);
    let chosen = |harness: &mut Harness<'_, Option<App>>| {
        press(harness, Modifiers::NONE, Key::V);
        let is_on = |label: &&str| harness.get_by_label(label).accesskit_node().toggled() == Some(Toggled::True);
        ["Active layer", "Clicked layer", "Element"].into_iter().find(is_on)
    };
    let mut second = next_run(&mut harness);
    assert_eq!(chosen(&mut second), Some("Clicked layer"));
    // Older versions only knew whether it was on.
    for (old, now) in [(true, "Clicked layer"), (false, "Active layer")] {
        let mut storage = Memory::default();
        eframe::set_value(&mut storage, "auto-select layer", &old);
        let mut third = self::harness();
        third.state_mut().as_mut().unwrap().restore(&storage);
        assert_eq!(chosen(&mut third), Some(now));
    }
}

/// A diagonal line on the first layer, with one pixel of it in another color, a
/// line below, and a line on a second layer that crosses the first one's end.
/// The move tool goes for elements.
fn elements() -> Harness<'static, Option<App>> {
    let mut harness = harness();
    for i in 0..4 {
        stroke(&mut harness, (6 + i, 6 + i), (6 + i, 6 + i));
    }
    stroke(&mut harness, (6, 20), (9, 20));
    press(&mut harness, Modifiers::NONE, Key::X);
    stroke(&mut harness, (7, 7), (7, 7));
    press(&mut harness, Modifiers::NONE, Key::X);
    press(&mut harness, Modifiers::SHIFT, Key::N);
    stroke(&mut harness, (20, 12), (24, 12));
    press(&mut harness, Modifiers::NONE, Key::V);
    click(&mut harness, "Element");
    harness
}

/// The pixels a layer has on the first frame.
fn painted(harness: &Harness<'_, Option<App>>, layer: usize) -> Vec<(i32, i32)> {
    let cel = app(harness).document().sprite().layers()[layer].cel(0);
    let all = (0..32).flat_map(|y| (0..32).map(move |x| (x, y)));
    all.filter(|(x, y)| cel.get(*x, *y).unwrap()[3] != 0).collect()
}

/// A click long after the last one, so that it is not a double-click.
fn single_click(harness: &mut Harness<'_, Option<App>>, x: i32, y: i32, modifiers: Modifiers) {
    harness.run_steps(24);
    let pos = at(harness, x, y);
    with_modifiers(harness, modifiers, |harness| {
        button(harness, pos, true);
        button(harness, pos, false);
    });
}

#[test]
fn clicking_picks_up_connected_artwork() {
    let mut harness = elements();
    assert_eq!(app(&harness).document().active_layer(), 1);
    let before = app(&harness).document().sprite().clone();
    // The line under the pointer.
    point(&mut harness, 7, 7);
    shot(&mut harness, "element-hover.png");
    single_click(&mut harness, 7, 7, Modifiers::NONE);
    shot(&mut harness, "element-selected.png");
    assert_eq!((app(&harness).document().active_layer(), selected(&harness)), (0, Some(((6, 6), (9, 9), 4))));
    // Another click inside keeps it, and one next to it selects nothing.
    single_click(&mut harness, 8, 8, Modifiers::NONE);
    assert_eq!(selected(&harness), Some(((6, 6), (9, 9), 4)));
    single_click(&mut harness, 15, 27, Modifiers::NONE);
    assert_eq!(selected(&harness), None);
    // Only one color, also after the first click has picked up everything.
    harness.run_steps(24);
    let pos = at(&harness, 7, 7);
    double_click(&mut harness, pos);
    assert_eq!(selected(&harness), Some(((7, 7), (7, 7), 1)));
    // The rest of it, from within the same line.
    single_click(&mut harness, 9, 9, Modifiers::NONE);
    assert_eq!(selected(&harness), Some(((6, 6), (9, 9), 4)));
    // On the other layer.
    single_click(&mut harness, 22, 12, Modifiers::NONE);
    assert_eq!((app(&harness).document().active_layer(), selected(&harness)), (1, Some(((20, 12), (24, 12), 5))));
    assert_eq!(app(&harness).document().sprite(), &before);
}

#[test]
fn dragging_connected_artwork() {
    let mut harness = elements();
    // Right away, over other artwork and on.
    stroke(&mut harness, (8, 8), (8, 19));
    assert_eq!(painted(&harness, 0), [(6, 17), (7, 18), (8, 19), (6, 20), (7, 20), (8, 20), (9, 20)]);
    stroke(&mut harness, (8, 19), (18, 19));
    let moved = [(16, 17), (17, 18), (18, 19), (6, 20), (7, 20), (8, 20), (9, 20), (19, 20)];
    assert_eq!(painted(&harness, 0), moved);
    assert_eq!(painted(&harness, 1).len(), 5);
    // Selecting is a step of its own.
    for _ in 0..2 {
        press(&mut harness, Modifiers::COMMAND, Key::Z);
    }
    assert_eq!((painted(&harness, 0)[0], selected(&harness)), ((6, 6), Some(((6, 6), (9, 9), 4))));
    press(&mut harness, Modifiers::COMMAND, Key::Z);
    assert_eq!(selected(&harness), None);

    // Keys move it as well, and Escape puts back what is being dragged.
    stroke(&mut harness, (6, 20), (6, 22));
    press(&mut harness, Modifiers::NONE, Key::ArrowRight);
    assert_eq!(painted(&harness, 0)[4..], [(7, 22), (8, 22), (9, 22), (10, 22)]);
    let (from, to) = (at(&harness, 8, 22), at(&harness, 12, 26));
    button(&mut harness, from, true);
    harness.event(Event::PointerMoved(to));
    harness.run();
    assert_eq!(painted(&harness, 0)[4], (11, 26));
    press(&mut harness, Modifiers::NONE, Key::Escape);
    button(&mut harness, to, false);
    assert_eq!(painted(&harness, 0)[4], (7, 22));
    press(&mut harness, Modifiers::NONE, Key::Delete);
    assert_eq!(painted(&harness, 0).len(), 4);
}

#[test]
fn shift_adds_elements_or_keeps_them_straight() {
    let mut harness = elements();
    single_click(&mut harness, 6, 6, Modifiers::NONE);
    single_click(&mut harness, 7, 20, Modifiers::SHIFT);
    assert_eq!(selected(&harness).unwrap().2, 8);
    // Not from another layer, and nothing is lost by missing it.
    single_click(&mut harness, 22, 12, Modifiers::SHIFT);
    single_click(&mut harness, 28, 28, Modifiers::SHIFT);
    assert_eq!((app(&harness).document().active_layer(), selected(&harness).unwrap().2), (0, 8));
    single_click(&mut harness, 7, 7, Modifiers::SHIFT);
    assert_eq!(selected(&harness), Some(((6, 20), (9, 20), 4)));
    // Moving it with Shift is not a click.
    with_modifiers(&mut harness, Modifiers::SHIFT, |harness| stroke(harness, (7, 7), (17, 9)));
    assert_eq!(selected(&harness), Some(((16, 6), (19, 9), 4)));
    assert_eq!(painted(&harness, 0)[..4], [(16, 6), (17, 7), (18, 8), (19, 9)]);
}

#[test]
fn elements_have_handles_and_numbers() {
    let mut harness = elements();
    assert!(harness.query_by_label("Selection width").is_none());
    single_click(&mut harness, 6, 20, Modifiers::NONE);
    let width = harness.get_by_role_and_label(Role::SpinButton, "Selection width");
    assert_eq!(width.accesskit_node().numeric_value(), Some(4.0));
    type_into(&mut harness, Role::SpinButton, "Selection width", "8");
    press(&mut harness, Modifiers::NONE, Key::Enter);
    assert_eq!(painted(&harness, 0)[4..].len(), 8);
    // By the corner at the bottom right, which is a bit outside.
    let half = (at(&harness, 1, 1) - at(&harness, 0, 0)) / 2.0;
    let corner = at(&harness, 13, 20) + half + Vec2::splat(5.0);
    drag_to(&mut harness, corner, corner + Vec2::new(0.0, half.y * 4.0));
    assert_eq!(painted(&harness, 0)[4..].len(), 24);
}

#[test]
fn a_neighbor_comes_before_turning() {
    let mut harness = harness();
    stroke(&mut harness, (10, 10), (10, 10));
    stroke(&mut harness, (12, 12), (12, 12));
    press(&mut harness, Modifiers::NONE, Key::V);
    click(&mut harness, "Element");
    single_click(&mut harness, 10, 10, Modifiers::NONE);
    single_click(&mut harness, 12, 12, Modifiers::NONE);
    assert_eq!(selected(&harness), Some(((12, 12), (12, 12), 1)));
}

#[test]
fn locked_layers_keep_their_elements() {
    let mut harness = elements();
    // The first layer is locked while the second one is active.
    single_click(&mut harness, 6, 20, Modifiers::NONE);
    press(&mut harness, Modifiers::SHIFT, Key::L);
    single_click(&mut harness, 22, 12, Modifiers::NONE);
    let state = |harness: &Harness<'_, Option<App>>| (app(harness).document().sprite().clone(), selected(harness));
    let before = state(&harness);
    assert_eq!((before.0.is_locked(0), before.1), (true, Some(((20, 12), (24, 12), 5))));
    stroke(&mut harness, (7, 7), (10, 10));
    single_click(&mut harness, 7, 20, Modifiers::NONE);
    assert_eq!(state(&harness), before);
    assert_eq!(app(&harness).document().active_layer(), 1);
}

#[test]
fn elements_move_in_all_selected_cels() {
    let mut harness = harness();
    stroke(&mut harness, (6, 6), (8, 6));
    press(&mut harness, Modifiers::SHIFT, Key::N);
    stroke(&mut harness, (6, 6), (7, 6));
    stroke(&mut harness, (20, 20), (20, 20));
    let row = harness.get_by_role_and_label(Role::ListItem, "Layer 1").rect().center();
    with_modifiers(&mut harness, Modifiers::SHIFT, |harness| drag_to(harness, row, row));
    assert_eq!(app(&harness).selected_layers(), [0, 1]);
    press(&mut harness, Modifiers::NONE, Key::V);
    click(&mut harness, "Element");
    stroke(&mut harness, (6, 6), (6, 10));
    // The part of the lower one that is not below the element stays.
    let (lower, upper) = (painted(&harness, 0), painted(&harness, 1));
    assert_eq!((lower, upper), (vec![(8, 6), (6, 10), (7, 10)], vec![(6, 10), (7, 10), (20, 20)]));
}

#[test]
fn other_tools_still_move_whole_layers() {
    let mut harness = elements();
    // Also this one while Cmd is held, unless it copies what is selected.
    with_modifiers(&mut harness, Modifiers::COMMAND, |harness| stroke(harness, (6, 6), (7, 6)));
    assert_eq!((painted(&harness, 0)[0], painted(&harness, 0)[4], selected(&harness)), ((7, 6), (7, 20), None));
    press(&mut harness, Modifiers::NONE, Key::B);
    with_modifiers(&mut harness, Modifiers::COMMAND, |harness| stroke(harness, (7, 6), (6, 6)));
    assert_eq!((painted(&harness, 0)[0], painted(&harness, 0)[4]), ((6, 6), (6, 20)));
    press(&mut harness, Modifiers::NONE, Key::V);
    single_click(&mut harness, 6, 20, Modifiers::NONE);
    with_modifiers(&mut harness, Modifiers::COMMAND, |harness| stroke(harness, (6, 20), (6, 25)));
    assert_eq!(painted(&harness, 0).len(), 12);
}

#[test]
fn the_selected_layer_flashes() {
    let mut harness = harness();
    stroke(&mut harness, (4, 4), (6, 4));
    press(&mut harness, Modifiers::SHIFT, Key::N);
    stroke(&mut harness, (20, 20), (20, 20));
    let spots = [at(&harness, 5, 4), at(&harness, 20, 20), at(&harness, 10, 10)];
    let away = at(&harness, 30, 1);
    harness.event(Event::PointerMoved(away));
    harness.run();
    let usual = colors_at(&mut harness, &spots);
    let go = |harness: &mut Harness<'_, Option<App>>, key: Key| {
        harness.key_press(key);
        harness.run_steps(2);
        colors_at(harness, &spots)
    };
    // Only if it is turned on.
    assert_eq!(go(&mut harness, Key::ArrowDown), usual);
    menu(&mut harness, "View", "Show on Canvas");
    click(&mut harness, "Flash Selected Layer");
    press(&mut harness, Modifiers::NONE, Key::Escape);
    harness.event(Event::PointerMoved(away));
    harness.run();
    let flashing = go(&mut harness, Key::ArrowUp);
    assert!(flashing[1] != usual[1] && flashing[0] == usual[0] && flashing[2] == usual[2], "{flashing:?}");
    let flashing = go(&mut harness, Key::ArrowDown);
    assert!(flashing[0] != usual[0] && flashing[1] == usual[1], "{flashing:?}");
    shot(&mut harness, "flash.png");
    // Not for long, and not for the one that is selected already.
    harness.run();
    assert_eq!(colors_at(&mut harness, &spots), usual);
    let flashing = go(&mut harness, Key::ArrowDown);
    assert_eq!(flashing, usual);
}

#[test]
fn the_stabilizer_pulls_strokes_behind_the_pointer() {
    let mut harness = harness();
    let last = |harness: &Harness<'_, Option<App>>| {
        let cel = app(harness).document().active_cel();
        (0..32).rfind(|x| (0..32).any(|y| cel.get(*x, y).unwrap()[3] != 0))
    };
    let hold = |harness: &mut Harness<'_, Option<App>>, pressed: bool, x: i32| {
        let pos = at(harness, x, 16);
        harness.event(Event::PointerMoved(pos));
        let (button, modifiers) = (PointerButton::Primary, Modifiers::NONE);
        harness.event(Event::PointerButton { pos, button, pressed, modifiers });
        harness.step();
    };
    click(&mut harness, "Stabilizer");
    harness.get_by_role_and_label(Role::Switch, "Even out shaky lines").click();
    harness.run();
    press(&mut harness, Modifiers::NONE, Key::Escape);
    for (tool, key) in [(Tool::Pencil, Key::B), (Tool::Contour, Key::D)] {
        press(&mut harness, Modifiers::NONE, key);
        assert_eq!(app(&harness).tool(), tool);
        hold(&mut harness, true, 4);
        harness.event(Event::PointerMoved(at(&harness, 24, 16)));
        harness.step();
        let first = last(&harness).unwrap();
        assert!((4..12).contains(&first), "{tool:?} {first}");
        harness.run_steps(6);
        let second = last(&harness).unwrap();
        assert!(second > first && second < 24, "{tool:?} {first} {second}");
        // It gets there without moving on.
        harness.run_steps(90);
        assert_eq!(last(&harness), Some(24));
        // Letting go early goes all the way too.
        harness.event(Event::PointerMoved(at(&harness, 30, 16)));
        harness.step();
        assert!(last(&harness).unwrap() < 30);
        hold(&mut harness, false, 30);
        harness.run();
        assert_eq!(last(&harness), Some(30));
        press(&mut harness, Modifiers::COMMAND, Key::Z);
        assert_eq!(last(&harness), None);
    }
}

#[test]
fn speed_changes_the_brush() {
    let mut harness = harness();
    // How many are painted in a column.
    let height = |harness: &Harness<'_, Option<App>>, x: i32| {
        let cel = app(harness).document().active_cel();
        (0..32).filter(|y| cel.get(x, *y).unwrap()[3] != 0).count()
    };
    let undo = |harness: &mut Harness<'_, Option<App>>| press(harness, Modifiers::COMMAND, Key::Z);
    let switch = |harness: &mut Harness<'_, Option<App>>, label: &str| {
        harness.get_by_role_and_label(Role::Switch, label).click();
        harness.run();
    };
    // Goes on slowly after one quick jump, which takes a while to wear off.
    let quick_then_slow = |harness: &mut Harness<'_, Option<App>>| {
        let start = at(harness, 3, 16);
        harness.event(Event::PointerMoved(start));
        let press = |pressed, pos| Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        harness.event(press(true, start));
        harness.step();
        harness.event(Event::PointerMoved(at(harness, 18, 16)));
        harness.step();
        harness.run_steps(60);
        let end = at(harness, 19, 16);
        harness.event(Event::PointerMoved(end));
        harness.step();
        harness.event(press(false, end));
        harness.run();
    };
    for _ in 0..6 {
        press(&mut harness, Modifiers::NONE, Key::CloseBracket);
    }
    click(&mut harness, "Speed and Pressure");
    switch(&mut harness, "Size");
    press(&mut harness, Modifiers::NONE, Key::Escape);
    assert!(harness.query_by_role_and_label(Role::Switch, "Size").is_none());
    // A click is slow.
    stroke(&mut harness, (10, 10), (10, 10));
    assert_eq!((height(&harness, 10), height(&harness, 9)), (1, 0));
    undo(&mut harness);
    quick_then_slow(&mut harness);
    assert_eq!((height(&harness, 3), height(&harness, 18)), (1, 7));
    let heights: Vec<_> = (3..16).map(|x| height(&harness, x)).collect();
    assert!(heights.is_sorted(), "{heights:?}");
    undo(&mut harness);
    assert_eq!(height(&harness, 18), 0);

    // From the color of the other button to this one, or a pattern of both.
    click(&mut harness, "Speed and Pressure");
    switch(&mut harness, "Size");
    switch(&mut harness, "Color");
    press(&mut harness, Modifiers::NONE, Key::Escape);
    let this = app(&harness).primary();
    press(&mut harness, Modifiers::NONE, Key::X);
    let other = app(&harness).primary();
    press(&mut harness, Modifiers::NONE, Key::X);
    quick_then_slow(&mut harness);
    let cel = app(&harness).document().active_cel();
    assert_eq!((cel.get(0, 16), cel.get(15, 13)), (Some(other), Some(this)));
    assert!(cel.pixels().iter().any(|p| p[3] != 0 && *p != this && *p != other));
    undo(&mut harness);
    click(&mut harness, "Speed and Pressure");
    click(&mut harness, "4×4");
    press(&mut harness, Modifiers::NONE, Key::Escape);
    quick_then_slow(&mut harness);
    let cel = app(&harness).document().active_cel();
    assert!(cel.pixels().iter().all(|p| [TRANSPARENT, this, other].contains(p)));

    // Erases as wide as usual, whatever the color does.
    press(&mut harness, Modifiers::NONE, Key::E);
    stroke(&mut harness, (10, 16), (10, 16));
    assert_eq!(height(&harness, 10), 0);
}

#[test]
fn pressing_a_pen_harder_changes_the_brush() {
    let mut harness = harness();
    let height = |harness: &Harness<'_, Option<App>>, x: i32| {
        let cel = app(harness).document().active_cel();
        (0..32).filter(|y| cel.get(x, *y).unwrap()[3] != 0).count()
    };
    let pen = |harness: &mut Harness<'_, Option<App>>, phase, x: i32, force: f32| {
        let pos = at(harness, x, 16);
        let force = Some(force).filter(|_| phase != TouchPhase::End);
        let mut events = vec![Event::Touch { device_id: TouchDeviceId(0), id: TouchId(0), phase, pos, force }, Event::PointerMoved(pos)];
        if phase != TouchPhase::Move {
            let pressed = phase == TouchPhase::Start;
            events.push(Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE });
        }
        // All of them come at once.
        harness.input_mut().events.extend(events);
        harness.run();
    };
    for _ in 0..8 {
        press(&mut harness, Modifiers::NONE, Key::CloseBracket);
    }
    click(&mut harness, "Speed and Pressure");
    harness.get_by_role_and_label(Role::Switch, "Size").click();
    harness.run();
    click(&mut harness, "Pressure");
    harness.get_by_label("No pen has been used yet. A mouse draws as with a firm one.");
    shot(&mut harness, "pressure.png");
    press(&mut harness, Modifiers::NONE, Key::Escape);

    pen(&mut harness, TouchPhase::Start, 4, 0.05);
    pen(&mut harness, TouchPhase::Move, 14, 0.5);
    pen(&mut harness, TouchPhase::Move, 24, 1.0);
    pen(&mut harness, TouchPhase::End, 24, 0.0);
    assert_eq!([4, 14, 24].map(|x| height(&harness, x)), [1, 6, 9]);
    let heights: Vec<_> = (4..25).map(|x| height(&harness, x)).collect();
    assert!(heights.is_sorted(), "{heights:?}");
    press(&mut harness, Modifiers::COMMAND, Key::Z);
    // Dots grow while the pen stays where it is, and do not shrink.
    pen(&mut harness, TouchPhase::Start, 10, 0.05);
    pen(&mut harness, TouchPhase::Move, 10, 0.5);
    pen(&mut harness, TouchPhase::Move, 10, 0.2);
    pen(&mut harness, TouchPhase::End, 10, 0.0);
    assert_eq!(height(&harness, 10), 5);
    press(&mut harness, Modifiers::COMMAND, Key::Z);
    // A mouse has the usual brush.
    stroke(&mut harness, (10, 16), (20, 16));
    assert_eq!((height(&harness, 10), height(&harness, 20)), (9, 9));
}

#[test]
fn line_brushes_and_angles() {
    let mut harness = harness();
    let painted = |harness: &Harness<'_, Option<App>>| {
        let cel = app(harness).document().active_cel();
        cel.pixels().iter().filter(|p| p[3] != 0).count()
    };
    let has_angle = |harness: &Harness<'_, Option<App>>| harness.query_by_label("Brush angle").is_some();
    let undo = |harness: &mut Harness<'_, Option<App>>| press(harness, Modifiers::COMMAND, Key::Z);
    click(&mut harness, "Line brush");
    // A single pixel has no angle.
    assert!(!has_angle(&harness));
    for _ in 0..4 {
        press(&mut harness, Modifiers::NONE, Key::CloseBracket);
    }
    type_into(&mut harness, Role::SpinButton, "Brush angle", "0");
    press(&mut harness, Modifiers::NONE, Key::Enter);
    stroke(&mut harness, (10, 10), (10, 13));
    assert_eq!(painted(&harness), 5 * 4);
    undo(&mut harness);
    for _ in 0..6 {
        press(&mut harness, Modifiers::ALT, Key::OpenBracket);
    }
    stroke(&mut harness, (10, 10), (10, 13));
    assert_eq!(painted(&harness), 5 + 3);
    undo(&mut harness);
    // It comes back with the saved brush.
    click(&mut harness, "Brushes");
    click(&mut harness, "Free place 1");
    press(&mut harness, Modifiers::NONE, Key::Escape);
    for _ in 0..3 {
        press(&mut harness, Modifiers::ALT, Key::CloseBracket);
    }
    click(&mut harness, "Round brush");
    assert!(!has_angle(&harness));
    press(&mut harness, Modifiers::ALT, Key::Num1);
    stroke(&mut harness, (10, 10), (10, 13));
    assert_eq!(painted(&harness), 5 + 3);
    undo(&mut harness);
    // Squares are still upright.
    click(&mut harness, "Square brush");
    stroke(&mut harness, (10, 10), (10, 10));
    assert_eq!(painted(&harness), 25);
}

#[test]
fn dragging_over_what_to_make_a_brush_of() {
    let mut harness = harness();
    let painted = |harness: &Harness<'_, Option<App>>| {
        app(harness).document().active_cel().pixels().iter().filter(|p| p[3] != 0).count()
    };
    stroke(&mut harness, (4, 4), (9, 4));
    // Nothing there, and giving up.
    press(&mut harness, Modifiers::COMMAND, Key::B);
    stroke(&mut harness, (20, 20), (24, 24));
    assert!(harness.query_by_label_contains("Could not make a brush").is_some());
    press(&mut harness, Modifiers::NONE, Key::Escape);
    menu(&mut harness, "Edit", "New Brush");
    assert!(harness.query_by_label_contains("Drag over what").is_some());
    press(&mut harness, Modifiers::NONE, Key::Escape);
    assert!(harness.query_by_label_contains("Drag over what").is_none());

    // The right button cuts it out, in one step.
    press(&mut harness, Modifiers::COMMAND, Key::B);
    let (from, to) = (at(&harness, 6, 4), at(&harness, 12, 4));
    right_drag(&mut harness, from, to);
    assert_eq!(painted(&harness), 2);
    stroke(&mut harness, (20, 20), (20, 20));
    assert_eq!(painted(&harness), 6);
    press(&mut harness, Modifiers::COMMAND, Key::Z);
    press(&mut harness, Modifiers::COMMAND, Key::Z);
    assert_eq!(painted(&harness), 6);
}

#[test]
fn similar_tools_share_a_button() {
    let mut harness = harness();
    let shows = |harness: &Harness<'_, Option<App>>, tool: &str| {
        harness.query_all_by_role(Role::Button).any(|b| b.accesskit_node().label().as_deref() == Some(tool))
    };
    let center = |harness: &Harness<'_, Option<App>>, tool: &str| {
        harness.get_by_role_and_label(Role::Button, tool).rect().center()
    };
    assert!(shows(&harness, "Marquee") && !shows(&harness, "Lasso"));

    // A click opens the others, and the one chosen takes its place.
    click(&mut harness, "Marquee");
    assert_eq!(app(&harness).tool(), Tool::Marquee);
    click(&mut harness, "Lasso");
    assert_eq!(app(&harness).tool(), Tool::Lasso);
    assert!(shows(&harness, "Lasso") && !shows(&harness, "Marquee") && !shows(&harness, "Magic Wand"));

    // It is not in the way of drawing.
    click(&mut harness, "Pencil");
    assert!(shows(&harness, "Spray"));
    stroke(&mut harness, (4, 4), (8, 4));
    assert!(!shows(&harness, "Spray"));
    let cel = app(&harness).document().active_cel();
    assert!((4..=8).all(|x| cel.get(x, 4).unwrap()[3] != 0));

    // In one go, also from the button of another group.
    let line = center(&harness, "Line");
    button(&mut harness, line, true);
    let curve = center(&harness, "Curve");
    button(&mut harness, curve, false);
    assert_eq!(app(&harness).tool(), Tool::Curve);
    assert!(!shows(&harness, "Line"));
    let (fill, eraser) = (center(&harness, "Fill"), center(&harness, "Eraser"));
    button(&mut harness, eraser, true);
    harness.event(Event::PointerMoved(fill));
    harness.run();
    let gradient = center(&harness, "Gradient");
    button(&mut harness, gradient, false);
    assert_eq!(app(&harness).tool(), Tool::Gradient);

    // A second click closes it again. Keys change what is shown.
    assert!(shows(&harness, "Rectangle") && shows(&harness, "Ellipse"));
    click(&mut harness, "Rectangle");
    assert!(shows(&harness, "Filled Rectangle") && !shows(&harness, "Filled Ellipse"));
    let rectangle = harness.get_all_by_role(Role::Button);
    let rectangle = rectangle.filter(|b| b.accesskit_node().label().as_deref() == Some("Rectangle"));
    let lowest = rectangle.map(|b| b.rect().center()).max_by(|a, b| a.y.total_cmp(&b.y)).unwrap();
    button(&mut harness, lowest, true);
    button(&mut harness, lowest, false);
    assert!(!shows(&harness, "Filled Rectangle"));
    press(&mut harness, Modifiers::SHIFT, Key::U);
    assert_eq!(app(&harness).tool(), Tool::Ellipse);
    press(&mut harness, Modifiers::SHIFT, Key::U);
    assert_eq!(app(&harness).tool(), Tool::FilledEllipse);
    assert!(shows(&harness, "Rectangle") && !shows(&harness, "Ellipse"));
    // Coming back, it is the one used last.
    press(&mut harness, Modifiers::NONE, Key::B);
    press(&mut harness, Modifiers::SHIFT, Key::U);
    assert_eq!(app(&harness).tool(), Tool::FilledEllipse);
    press(&mut harness, Modifiers::SHIFT, Key::U);
    assert_eq!(app(&harness).tool(), Tool::Ellipse);
}

#[test]
fn expanding_and_selecting_again() {
    let mut harness = harness();
    press(&mut harness, Modifiers::NONE, Key::M);
    stroke(&mut harness, (10, 10), (14, 14));
    menu(&mut harness, "Edit", "Modify Selection");
    entry(&mut harness, "Expand Selection");
    type_into(&mut harness, Role::SpinButton, "Expand by", "2");
    press(&mut harness, Modifiers::NONE, Key::Enter);
    if harness.query_by_label("Cancel").is_some() {
        click(&mut harness, "Expand");
    }
    let round = selected(&harness).unwrap();
    assert_eq!((round.0, round.1), ((9, 8), (15, 16)));

    // The settings are still there.
    menu(&mut harness, "Edit", "Modify Selection");
    entry(&mut harness, "Contract Selection");
    click(&mut harness, "Square");
    click(&mut harness, "Contract");
    assert!(selected(&harness).unwrap().2 < 25 + 1);
    press(&mut harness, Modifiers::COMMAND, Key::Z);
    assert_eq!(selected(&harness), Some(round));
    menu(&mut harness, "Edit", "Modify Selection");
    entry(&mut harness, "Border of Selection");
    click(&mut harness, "Select");
    assert!(!app(&harness).document().selection().unwrap().contains(12, 12));

    let last = selected(&harness);
    press(&mut harness, Modifiers::COMMAND, Key::D);
    assert_eq!(selected(&harness), None);
    press(&mut harness, Modifiers::COMMAND | Modifiers::SHIFT, Key::D);
    assert_eq!(selected(&harness), last);
}

#[test]
fn selections_can_be_saved_and_loaded() {
    let folder = std::env::temp_dir().join(format!("sqb-masks-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let mut harness = harness();
    menu(&mut harness, "Edit", "Modify Selection");
    let enabled = |harness: &Harness<'_, Option<App>>, label| !harness.get_by_label(label).accesskit_node().is_disabled();
    assert_eq!(["Load Selection…", "Save Selection…"].map(|label| enabled(&harness, label)), [true, false]);
    press(&mut harness, Modifiers::NONE, Key::Escape);
    press(&mut harness, Modifiers::NONE, Key::Escape);

    press(&mut harness, Modifiers::SHIFT, Key::M);
    stroke(&mut harness, (10, 10), (17, 14));
    let round = selected(&harness);
    let path = folder.join("round.msk");
    harness.state_mut().as_mut().unwrap().save_selection(path.clone());
    press(&mut harness, Modifiers::COMMAND, Key::D);
    harness.state_mut().as_mut().unwrap().load_selection(&path);
    harness.run();
    assert_eq!(selected(&harness), round);
    // It replaces another one, as one step.
    press(&mut harness, Modifiers::COMMAND, Key::A);
    harness.state_mut().as_mut().unwrap().load_selection(&path);
    press(&mut harness, Modifiers::COMMAND, Key::Z);
    assert_eq!(selected(&harness).unwrap().2, 1024);

    // In a smaller sprite, only what fits counts.
    new_sprite(&mut harness, "16");
    harness.state_mut().as_mut().unwrap().load_selection(&path);
    harness.run();
    let inside = selected(&harness);
    assert_eq!(inside.unwrap().1, (15, 14));
    let far = app(&harness).document().selection().unwrap().at((16, 0));
    std::fs::write(&path, sqb_core::encode_mask(&far)).unwrap();
    harness.state_mut().as_mut().unwrap().load_selection(&path);
    harness.run();
    harness.get_by_label_contains("outside of this sprite");
    press(&mut harness, Modifiers::NONE, Key::Escape);
    assert_eq!(selected(&harness), inside);
    std::fs::write(&path, "something else").unwrap();
    harness.state_mut().as_mut().unwrap().load_selection(&path);
    harness.run();
    harness.get_by_label_contains("not a file with a selection");
    std::fs::remove_dir_all(&folder).unwrap();
}

#[test]
fn selecting_a_color_range() {
    let mut harness = harness();
    let count = |harness: &Harness<'_, Option<App>>| selected(harness).map_or(0, |(_, _, count)| count);
    let click_canvas = |harness: &mut Harness<'_, Option<App>>, x: i32, y: i32| {
        let pos = at(harness, x, y);
        button(harness, pos, true);
        button(harness, pos, false);
        harness.run();
    };
    stroke(&mut harness, (4, 4), (8, 4));
    click(&mut harness, "New layer");
    press(&mut harness, Modifiers::NONE, Key::X);
    stroke(&mut harness, (6, 4), (6, 8));

    // Nothing on this layer has the left color, which is the other one again.
    press(&mut harness, Modifiers::NONE, Key::X);
    menu(&mut harness, "Edit", "Select Color Range");
    harness.get_by_label("Nothing would be selected.");
    click_canvas(&mut harness, 6, 6);
    assert!(harness.query_by_label("Nothing would be selected.").is_none());
    // So far it is only shown.
    assert!(selected(&harness).is_none());
    click(&mut harness, "Select");
    assert_eq!(selected(&harness), Some(((6, 4), (6, 8), 5)));

    // The colors that show, together with what is selected.
    menu(&mut harness, "Edit", "Select Color Range");
    click(&mut harness, "Look at all visible layers");
    click_canvas(&mut harness, 4, 4);
    click(&mut harness, "Add");
    click(&mut harness, "Select");
    assert_eq!(count(&harness), 9);
    menu(&mut harness, "Edit", "Select Color Range");
    click(&mut harness, "Subtract");
    click(&mut harness, "Cancel");
    assert_eq!(count(&harness), 9);
    press(&mut harness, Modifiers::COMMAND, Key::Z);
    assert_eq!(count(&harness), 5);
}

#[test]
fn selecting_the_artwork_of_a_layer() {
    let mut harness = harness();
    stroke(&mut harness, (4, 4), (8, 4));
    click(&mut harness, "New layer");
    stroke(&mut harness, (10, 10), (10, 12));
    let with = |harness: &mut Harness<'_, Option<App>>, modifiers: Modifiers| {
        harness.get_by_label("Layer 1").click_modifiers(modifiers);
        harness.run();
    };
    // That leaves the active layer alone.
    let keys = Modifiers::COMMAND | Modifiers::ALT;
    with(&mut harness, keys);
    assert_eq!(selected(&harness), Some(((4, 4), (8, 4), 5)));
    assert_eq!((app(&harness).document().active_layer(), app(&harness).selected_layers()), (1, vec![1]));
    right_click_on(&mut harness, "Layer 2");
    entry(&mut harness, "Select Artwork");
    assert_eq!(selected(&harness), Some(((10, 10), (10, 12), 3)));
    with(&mut harness, keys | Modifiers::SHIFT);
    assert_eq!(selected(&harness).unwrap().2, 8);
}

#[test]
fn filling_stroking_and_shifting_what_is_selected() {
    let mut harness = harness();
    let color = app(&harness).primary();
    // Does nothing without a selection.
    press(&mut harness, Modifiers::NONE, Key::F);
    assert!(colored(&harness).is_empty());
    press(&mut harness, Modifiers::NONE, Key::M);
    stroke(&mut harness, (4, 4), (7, 7));
    menu(&mut harness, "Edit", "Stroke Selection");
    assert_eq!((colored(&harness).len(), extent(&harness)), (12, ((4, 7), (4, 7))));
    press(&mut harness, Modifiers::NONE, Key::F);
    assert_eq!(colored(&harness).len(), 16);
    assert_eq!(app(&harness).document().active_cel().get(5, 5), Some(color));
    press(&mut harness, Modifiers::COMMAND, Key::Z);
    assert_eq!(colored(&harness).len(), 12);
    press(&mut harness, Modifiers::COMMAND, Key::Z);
    assert!(colored(&harness).is_empty() && selected(&harness).is_some());

    let shift = |harness: &mut Harness<'_, Option<App>>, label: &str| {
        harness.get_by_role_and_label(Role::Button, "Edit").click();
        harness.run();
        harness.get_by_label_contains("Shift Around").click();
        harness.run();
        entry(harness, label);
    };
    press(&mut harness, Modifiers::NONE, Key::B);
    stroke(&mut harness, (4, 4), (4, 4));
    shift(&mut harness, "Shift Left");
    assert_eq!(colored(&harness), [(7, 4)]);
    shift(&mut harness, "Shift Up");
    assert_eq!(colored(&harness), [(7, 7)]);
    // Without a selection it goes around the canvas.
    press(&mut harness, Modifiers::COMMAND, Key::D);
    for _ in 0..8 {
        shift(&mut harness, "Shift Left");
    }
    assert_eq!(colored(&harness), [(31, 7)]);
}

#[test]
fn shift_clicking_draws_lines() {
    let mut harness = harness();
    let painted = |harness: &Harness<'_, Option<App>>| {
        let cel = app(harness).document().active_cel();
        cel.pixels().iter().filter(|p| p[3] != 0).count()
    };
    let shift_click = |harness: &mut Harness<'_, Option<App>>, modifiers, x, y| {
        harness.event(Event::ModifiersChanged(modifiers));
        stroke(harness, (x, y), (x, y));
        harness.event(Event::ModifiersChanged(Modifiers::NONE));
        harness.run();
    };
    // There is nothing to start from yet.
    shift_click(&mut harness, Modifiers::SHIFT, 2, 2);
    assert_eq!(painted(&harness), 1);
    // Hovering only shows it.
    harness.event(Event::ModifiersChanged(Modifiers::SHIFT));
    harness.event(Event::PointerMoved(at(&harness, 12, 2)));
    harness.run();
    assert_eq!(painted(&harness), 1);
    shift_click(&mut harness, Modifiers::SHIFT, 12, 2);
    assert_eq!(painted(&harness), 11);
    // From where the last one ended, snapped to going straight down.
    shift_click(&mut harness, Modifiers::SHIFT | Modifiers::COMMAND, 13, 20);
    let cel = app(&harness).document().active_cel();
    assert!((2..=20).all(|y| cel.get(12, y).unwrap()[3] != 0));
    assert_eq!(painted(&harness), 11 + 18);
    press(&mut harness, Modifiers::COMMAND, Key::Z);
    assert_eq!(painted(&harness), 11);
    press(&mut harness, Modifiers::COMMAND, Key::Z);

    click(&mut harness, "Pixel-perfect");
    let points = [(4, 10), (5, 10), (5, 11), (6, 11), (6, 12)].map(|(x, y)| at(&harness, x, y));
    button(&mut harness, points[0], true);
    for point in points {
        harness.event(Event::PointerMoved(point));
        harness.run();
    }
    button(&mut harness, points[4], false);
    assert_eq!(painted(&harness), 1 + 3);
}

#[test]
fn other_layers_can_be_dimmed() {
    let mut harness = harness();
    stroke(&mut harness, (4, 4), (12, 4));
    click(&mut harness, "New layer");
    let before = app(&harness).document().sprite().clone();
    press(&mut harness, Modifiers::SHIFT, Key::F7);
    assert!(app(&harness).dims_other_layers());
    click(&mut harness, "Dim other layers");
    assert!(!app(&harness).dims_other_layers());
    // Changing how much turns it on.
    click(&mut harness, "Dimming settings");
    type_into(&mut harness, Role::SpinButton, "Opacity of the others", "60");
    assert!(app(&harness).dims_other_layers());
    press(&mut harness, Modifiers::NONE, Key::Escape);
    // The sprite itself stays as it is.
    assert_eq!(app(&harness).document().sprite(), &before);

    let mut storage = Memory::default();
    eframe::App::save(harness.state_mut().as_mut().unwrap(), &mut storage);
    let mut second = self::harness();
    second.state_mut().as_mut().unwrap().restore(&storage);
    second.run();
    assert!(app(&second).dims_other_layers());
}

#[test]
fn onion_skins_fade_with_the_distance() {
    let mut harness = harness();
    // A line on each frame, one below the other. The last frame is empty.
    for y in [4, 8, 12] {
        stroke(&mut harness, (4, y), (12, y));
        press(&mut harness, Modifiers::ALT, Key::B);
    }
    let settings = |harness: &mut Harness<'_, Option<App>>, fade: &str| {
        click(harness, "Onion skin settings");
        type_into(harness, Role::SpinButton, "Fade per frame", fade);
        press(harness, Modifiers::NONE, Key::Enter);
        shot(harness, "onion-settings.png");
        close_popup(harness);
    };
    click(&mut harness, "Onion skin settings");
    click(&mut harness, "More frames before");
    click(&mut harness, "More frames before");
    click(&mut harness, "Tint red and blue");
    close_popup(&mut harness);
    // How far from the color of the canvas the lines are.
    let shades = |harness: &mut Harness<'_, Option<App>>| {
        let places = [4, 8, 12, 20].map(|y| at(harness, 8, y));
        let colors = colors_at(harness, &places);
        [0, 1, 2].map(|line| i32::from(colors[line][0]) - i32::from(colors[3][0]))
    };
    settings(&mut harness, "0");
    let [far, middle, near] = shades(&mut harness);
    assert!(near > 40 && far.abs_diff(near) < 4 && middle.abs_diff(near) < 4, "{far} {middle} {near}");
    settings(&mut harness, "50");
    let [far, middle, same] = shades(&mut harness);
    assert!(same.abs_diff(near) < 4 && middle * 2 < same + 12 && far < middle, "{far} {middle} {same}");

    // The next run has the same settings.
    let mut storage = Memory::default();
    settings(&mut harness, "20");
    eframe::App::save(harness.state_mut().as_mut().unwrap(), &mut storage);
    let mut second = self::harness();
    second.state_mut().as_mut().unwrap().restore(&storage);
    press(&mut second, Modifiers::ALT, Key::B);
    click(&mut second, "Onion skin settings");
    let field = second.get_by_role_and_label(Role::SpinButton, "Fade per frame");
    assert_eq!(field.value().as_deref(), Some("20%"));
}

#[test]
fn onion_skins_go_around_in_loops() {
    let mut harness = harness();
    for y in [4, 8, 12, 16] {
        stroke(&mut harness, (4, y), (12, y));
        press(&mut harness, Modifiers::ALT, Key::B);
    }
    press(&mut harness, Modifiers::NONE, Key::F3);
    // Which of the frames show, by their lines.
    let shown = |harness: &mut Harness<'_, Option<App>>| {
        let places = [4, 8, 12, 16, 20].map(|y| at(harness, 8, y));
        let colors = colors_at(harness, &places);
        [0, 1, 2, 3].map(|line| colors[line].iter().zip(colors[4]).any(|(a, b)| a.abs_diff(b) > 20))
    };
    click_frame(&mut harness, 2, Modifiers::NONE);
    assert_eq!(shown(&mut harness), [true, true, true, false]);
    // Its own line, the next one, and the last of the tag.
    click_frame(&mut harness, 4, Modifiers::SHIFT);
    click(&mut harness, "New tag");
    click(&mut harness, "Create");
    click_frame(&mut harness, 2, Modifiers::NONE);
    assert_eq!(shown(&mut harness), [false, true, true, true]);
    // Without that, those around show.
    let toggle = |harness: &mut Harness<'_, Option<App>>| {
        click(harness, "Onion skin settings");
        click(harness, "Go around in loops");
        shot(harness, "onion-loop.png");
        close_popup(harness);
    };
    toggle(&mut harness);
    assert_eq!(shown(&mut harness), [true, true, true, false]);
    toggle(&mut harness);
    // Frames that loop for now count more.
    click_frame(&mut harness, 1, Modifiers::NONE);
    click_frame(&mut harness, 3, Modifiers::SHIFT);
    press(&mut harness, Modifiers::NONE, Key::F2);
    click_frame(&mut harness, 1, Modifiers::NONE);
    assert_eq!(shown(&mut harness), [true, true, true, false]);
}

#[test]
fn onion_skin_settings() {
    let mut harness = harness();
    stroke(&mut harness, (4, 4), (12, 4));
    press(&mut harness, Modifiers::ALT, Key::B);
    let state = |harness: &Harness<'_, Option<App>>| app(harness).onion_skin();
    assert!(!state(&harness));
    press(&mut harness, Modifiers::NONE, Key::F3);
    assert!(state(&harness));
    click(&mut harness, "Onion skin");
    assert!(!state(&harness));
    // Changing something turns it on, and leaves the settings open.
    click(&mut harness, "Onion skin settings");
    click(&mut harness, "In front of the artwork");
    click(&mut harness, "Only the current layer");
    click(&mut harness, "More frames before");
    click(&mut harness, "Less frames after");
    let field = |label| harness.get_by_role_and_label(Role::SpinButton, label);
    assert_eq!(field("Frames before").value().as_deref(), Some("2"));
    assert_eq!(field("Frames after").value().as_deref(), Some("0"));
    assert!(state(&harness));
    // It never becomes part of the artwork.
    assert!(app(&harness).document().active_cel().is_blank());
}

#[test]
fn drawing_shapes() {
    let mut harness = harness();
    let painted = |harness: &Harness<'_, Option<App>>| {
        let cel = app(harness).document().active_cel();
        cel.pixels().iter().filter(|p| p[3] != 0).count()
    };
    let undo = |harness: &mut Harness<'_, Option<App>>| {
        press(harness, Modifiers::COMMAND, Key::Z);
        assert!(!app(harness).document().can_undo());
    };
    press(&mut harness, Modifiers::NONE, Key::L);
    assert_eq!(app(&harness).tool(), Tool::Line);
    // Only where the pointer ends up, not where it was on the way.
    let points = [(2, 2), (20, 9), (2, 20), (12, 2)].map(|(x, y)| at(&harness, x, y));
    button(&mut harness, points[0], true);
    for point in points {
        harness.event(Event::PointerMoved(point));
        harness.run();
    }
    button(&mut harness, points[3], false);
    assert_eq!(painted(&harness), 11);
    undo(&mut harness);

    press(&mut harness, Modifiers::NONE, Key::U);
    stroke(&mut harness, (10, 8), (4, 4));
    assert_eq!(painted(&harness), 7 * 5 - 5 * 3);
    undo(&mut harness);
    press(&mut harness, Modifiers::NONE, Key::U);
    assert_eq!(app(&harness).tool(), Tool::FilledRectangle);
    stroke(&mut harness, (10, 8), (4, 4));
    assert_eq!(painted(&harness), 7 * 5);
    undo(&mut harness);
    harness.event(Event::ModifiersChanged(Modifiers::SHIFT));
    stroke(&mut harness, (10, 8), (4, 4));
    harness.event(Event::ModifiersChanged(Modifiers::NONE));
    assert_eq!(painted(&harness), 7 * 7);
    undo(&mut harness);

    press(&mut harness, Modifiers::SHIFT, Key::U);
    press(&mut harness, Modifiers::SHIFT, Key::U);
    assert_eq!(app(&harness).tool(), Tool::FilledEllipse);
    let (from, to) = (at(&harness, 4, 4), at(&harness, 8, 8));
    right_drag(&mut harness, from, to);
    assert_eq!(painted(&harness), 21);
    assert_ne!(app(&harness).document().active_cel().get(6, 6), Some(app(&harness).primary()));
}

/// The colored pixels of the active cel, from the top to the bottom.
fn colored(harness: &Harness<'_, Option<App>>) -> Vec<(i32, i32)> {
    let cel = app(harness).document().active_cel();
    let all = (0..32).flat_map(|y| (0..32).map(move |x| (x, y)));
    all.filter(|(x, y)| cel.get(*x, *y).unwrap()[3] != 0).collect()
}

/// The columns and rows from the first to the last colored pixel.
fn extent(harness: &Harness<'_, Option<App>>) -> ((i32, i32), (i32, i32)) {
    let all = colored(harness);
    let side = |of: fn(&(i32, i32)) -> i32| {
        (all.iter().map(of).min().unwrap(), all.iter().map(of).max().unwrap())
    };
    (side(|at| at.0), side(|at| at.1))
}

fn hold(harness: &mut Harness<'_, Option<App>>, modifiers: Modifiers) {
    harness.event(Event::ModifiersChanged(modifiers));
    harness.run();
}

fn hold_key(harness: &mut Harness<'_, Option<App>>, key: Key, pressed: bool) {
    harness.event(Event::Key { key, physical_key: None, pressed, repeat: false, modifiers: Modifiers::NONE });
    harness.run();
}

fn point(harness: &mut Harness<'_, Option<App>>, x: i32, y: i32) {
    harness.event(Event::PointerMoved(at(harness, x, y)));
    harness.run();
}

#[test]
fn keys_change_a_shape_while_it_is_drawn() {
    let mut harness = harness();
    press(&mut harness, Modifiers::NONE, Key::U);
    let start = at(&harness, 12, 12);
    button(&mut harness, start, true);
    point(&mut harness, 15, 14);
    assert_eq!(extent(&harness), ((12, 15), (12, 14)));

    // From the middle, also as a square.
    hold(&mut harness, Modifiers::COMMAND);
    assert_eq!(extent(&harness), ((9, 15), (10, 14)));
    hold(&mut harness, Modifiers::COMMAND | Modifiers::SHIFT);
    assert_eq!(extent(&harness), ((9, 15), (9, 15)));
    hold(&mut harness, Modifiers::NONE);
    assert_eq!(extent(&harness), ((12, 15), (12, 14)));

    // Moves all of it, and then goes on from there.
    hold_key(&mut harness, Key::Space, true);
    point(&mut harness, 10, 20);
    assert_eq!(extent(&harness), ((7, 10), (18, 20)));
    hold_key(&mut harness, Key::Space, false);
    assert_eq!(extent(&harness), ((7, 10), (18, 20)));
    point(&mut harness, 15, 24);
    assert_eq!(extent(&harness), ((7, 15), (18, 24)));

    // A quarter turn, from the right of the middle to above it.
    point(&mut harness, 17, 22);
    assert_eq!(extent(&harness), ((7, 17), (18, 22)));
    hold(&mut harness, Modifiers::ALT);
    assert_eq!(extent(&harness), ((7, 17), (18, 22)));
    point(&mut harness, 14, 15);
    assert_eq!(extent(&harness), ((10, 14), (15, 25)));
    // Letting go of the key leaves it alone, until the pointer goes on.
    hold(&mut harness, Modifiers::NONE);
    assert_eq!(extent(&harness), ((10, 14), (15, 25)));
    point(&mut harness, 15, 15);
    assert_eq!(extent(&harness), ((9, 15), (15, 25)));
    let end = at(&harness, 15, 15);
    button(&mut harness, end, false);
    assert_eq!(app(&harness).tool(), Tool::Rectangle);

    // One step to undo, and nothing else has happened.
    press(&mut harness, Modifiers::COMMAND, Key::Z);
    assert!(!app(&harness).document().can_undo());
    assert!(colored(&harness).is_empty());
}

#[test]
fn rectangles_with_round_corners() {
    let mut harness = harness();
    press(&mut harness, Modifiers::NONE, Key::U);
    let (start, end) = (at(&harness, 4, 4), at(&harness, 20, 16));
    button(&mut harness, start, true);
    point(&mut harness, 20, 16);
    assert!(colored(&harness).contains(&(4, 4)));
    // The key does not open the dialog that it is for otherwise.
    hold_key(&mut harness, Key::C, true);
    point(&mut harness, 17, 13);
    hold_key(&mut harness, Key::C, false);
    let rounded = colored(&harness);
    assert!(!rounded.contains(&(4, 4)) && rounded.contains(&(4, 10)) && rounded.contains(&(12, 16)));
    assert_eq!(extent(&harness), ((4, 20), (4, 16)));
    let release = at(&harness, 17, 13);
    button(&mut harness, release, false);
    assert_eq!(colored(&harness), rounded);

    // The next one has the same corners, and they can be set.
    press(&mut harness, Modifiers::COMMAND, Key::Z);
    button(&mut harness, start, true);
    button(&mut harness, end, false);
    assert_eq!(colored(&harness), rounded);
    press(&mut harness, Modifiers::COMMAND, Key::Z);
    type_into(&mut harness, Role::SpinButton, "Corners", "0");
    stroke(&mut harness, (4, 4), (20, 16));
    assert!(colored(&harness).contains(&(4, 4)));
}

#[test]
fn the_right_button_of_the_eraser_replaces_one_color() {
    let mut harness = harness();
    let left = app(&harness).primary();
    stroke(&mut harness, (4, 6), (12, 6));
    press(&mut harness, Modifiers::NONE, Key::X);
    let right = app(&harness).primary();
    stroke(&mut harness, (4, 8), (12, 8));
    press(&mut harness, Modifiers::NONE, Key::X);
    assert_eq!(app(&harness).primary(), left);
    assert_ne!(left, right);

    press(&mut harness, Modifiers::NONE, Key::E);
    let get = |harness: &Harness<'_, Option<App>>, x, y| app(harness).document().active_cel().get(x, y).unwrap();
    for y in 5..=8 {
        let (from, to) = (at(&harness, 4, y), at(&harness, 8, y));
        right_drag(&mut harness, from, to);
    }
    // Only what had the left color has changed.
    assert_eq!((get(&harness, 6, 6), get(&harness, 11, 6)), (right, left));
    assert_eq!((get(&harness, 6, 5), get(&harness, 6, 7), get(&harness, 6, 8)), (TRANSPARENT, TRANSPARENT, right));
    // The left button still erases everything.
    stroke(&mut harness, (6, 6), (12, 6));
    assert_eq!((get(&harness, 5, 6), get(&harness, 6, 6), get(&harness, 11, 6)), (right, TRANSPARENT, TRANSPARENT));
}

#[test]
fn dots_leave_gaps() {
    let mut harness = harness();
    let draw = |harness: &mut Harness<'_, Option<App>>| {
        let (start, end) = (at(harness, 3, 5), at(harness, 20, 5));
        button(harness, start, true);
        for x in [8, 14, 20] {
            point(harness, x, 5);
        }
        button(harness, end, false);
    };
    click(&mut harness, "Dots");
    draw(&mut harness);
    assert_eq!(colored(&harness), [(3, 5), (8, 5), (14, 5), (20, 5)]);
    press(&mut harness, Modifiers::COMMAND, Key::Z);
    assert!(colored(&harness).is_empty());

    // Saved brushes can bring it back.
    click(&mut harness, "Brushes");
    click(&mut harness, "Free place 1");
    harness.get_by_role_and_label(Role::CheckBox, "Kind of line").click();
    harness.run();
    press(&mut harness, Modifiers::NONE, Key::Escape);
    click(&mut harness, "Connected line");
    draw(&mut harness);
    assert_eq!(colored(&harness).len(), 18);
    press(&mut harness, Modifiers::COMMAND, Key::Z);
    press(&mut harness, Modifiers::ALT, Key::Num1);
    draw(&mut harness);
    assert_eq!(colored(&harness).len(), 4);
}

/// Two views of a sprite, which both work like the canvas.
#[test]
fn a_second_view_of_the_same_sprite() {
    let mut harness = harness();
    let rect = |harness: &Harness<'_, Option<App>>| app(harness).sprite_rect();
    let alone = rect(&harness);
    menu(&mut harness, "View", "Show on Canvas");
    click(&mut harness, "Second View Beside");
    let divider = harness.get_by_label("Size of the views").rect();
    harness.event(Event::PointerMoved(divider.center() - Vec2::new(150.0, 0.0)));
    harness.run();
    let first = rect(&harness);
    assert!(first.width() < alone.width() && first.right() < divider.left());

    // The one under the pointer is the canvas.
    harness.event(Event::PointerMoved(divider.center() + Vec2::new(150.0, 0.0)));
    harness.run();
    let second = rect(&harness);
    assert!(second.left() > divider.right());
    stroke(&mut harness, (3, 4), (3, 4));
    press(&mut harness, Modifiers::COMMAND, Key::Equals);
    assert!(rect(&harness).width() > second.width());
    let color = app(&harness).primary();
    let place = first.min + Vec2::new(3.5, 4.5) * first.width() / 32.0;
    // What was drawn in one shows in the other, which has kept its zoom.
    assert_eq!(colors_at(&mut harness, &[place])[0][..], color[..3]);
    harness.event(Event::PointerMoved(first.center()));
    harness.run();
    assert_eq!(rect(&harness), first);
    stroke(&mut harness, (20, 20), (21, 20));
    assert_eq!(colored(&harness).len(), 3);
    press(&mut harness, Modifiers::COMMAND, Key::Z);
    assert_eq!(colored(&harness).len(), 1);

    // Dragging goes on in the view where it started.
    let start = at(&harness, 20, 10);
    button(&mut harness, start, true);
    harness.event(Event::PointerMoved(divider.center() + Vec2::new(100.0, 0.0)));
    harness.run_steps(2);
    assert!(rect(&harness).left() < divider.left());
    harness.event(Event::PointerButton {
        pos: divider.center() + Vec2::new(100.0, 0.0),
        button: PointerButton::Primary,
        pressed: false,
        modifiers: Modifiers::NONE,
    });
    harness.run();
    press(&mut harness, Modifiers::COMMAND, Key::Z);

    // Elsewhere, it is the one that was used last.
    stroke(&mut harness, (5, 5), (5, 5));
    let last = rect(&harness);
    harness.event(Event::PointerMoved(harness.get_by_label("Layer 1").rect().center()));
    harness.run();
    assert_eq!(rect(&harness), last);

    // The line between them can be moved, and they can be one above the other.
    drag_to(&mut harness, divider.center(), divider.center() - Vec2::new(100.0, 0.0));
    let moved = harness.get_by_label("Size of the views").rect();
    assert!((moved.center().x - divider.center().x + 100.0).abs() < 2.0);
    menu(&mut harness, "View", "Show on Canvas");
    click(&mut harness, "Second View Below");
    let below = harness.get_by_label("Size of the views").rect();
    assert!(below.width() > below.height());
    menu(&mut harness, "View", "Show on Canvas");
    click(&mut harness, "Second View Below");
    assert!(harness.query_by_label("Size of the views").is_none());
}

#[test]
fn views_have_tabs() {
    let mut harness = harness();
    let rect = |harness: &Harness<'_, Option<App>>| app(harness).sprite_rect();
    let selected = |harness: &Harness<'_, Option<App>>| {
        let mut tabs = harness.query_all_by_role(Role::Tab).map(|tab| tab.accesskit_node());
        tabs.find(|tab| tab.toggled() == Some(Toggled::True) && tab.label().unwrap_or_default().contains(".ase")).unwrap().label().unwrap()
    };
    stroke(&mut harness, (3, 4), (3, 4));
    press(&mut harness, Modifiers::COMMAND, Key::Equals);
    let zoomed = rect(&harness);
    menu(&mut harness, "View", "Show on Canvas");
    click(&mut harness, "Duplicate View");
    assert_eq!(tabs(&harness), ["Untitled.aseprite", "Untitled.aseprite:2"]);
    assert_eq!((selected(&harness), rect(&harness), app(&harness).project_count()), ("Untitled.aseprite:2".into(), zoomed, 1));
    // Each has its own zoom, and all show the same sprite.
    press(&mut harness, Modifiers::COMMAND, Key::Equals);
    let larger = rect(&harness);
    assert!(larger.width() > zoomed.width());
    stroke(&mut harness, (16, 16), (16, 16));
    click(&mut harness, "Untitled.aseprite");
    assert_eq!((rect(&harness), colored(&harness).len()), (zoomed, 2));
    press(&mut harness, Modifiers::CTRL, Key::Tab);
    assert_eq!((selected(&harness), rect(&harness)), ("Untitled.aseprite:2".into(), larger));

    // Held over an edge of the canvas, a tab goes to that side.
    let tab = harness.get_by_label("Untitled.aseprite:2").rect().center();
    let canvas = harness.get_by_label("New sprite").rect().center().x;
    button(&mut harness, tab, true);
    harness.event(Event::PointerMoved(Pos2::new(canvas, 300.0)));
    harness.run_steps(2);
    let left = harness.get_by_label("Untitled.aseprite").rect().left() + 20.0;
    harness.event(Event::PointerMoved(Pos2::new(left, 300.0)));
    harness.run_steps(2);
    button(&mut harness, Pos2::new(left, 300.0), false);
    harness.run();
    let divider = harness.get_by_label("Size of the views").rect();
    assert!(divider.height() > divider.width());
    harness.event(Event::PointerMoved(Pos2::new(left, 300.0)));
    harness.run();
    assert_eq!(selected(&harness), "Untitled.aseprite:2");
    // Clicking in the other one selects its tab.
    let other = divider.center() + Vec2::new(100.0, 0.0);
    button(&mut harness, other, true);
    button(&mut harness, other, false);
    harness.run();
    assert_eq!(selected(&harness), "Untitled.aseprite");

    // Closing a view asks nothing and leaves the sprite, until it is the last.
    press(&mut harness, Modifiers::COMMAND, Key::W);
    assert!(harness.query_by_label("Save changes?").is_none() && harness.query_by_label("Size of the views").is_none());
    assert_eq!(tabs(&harness), ["Untitled.aseprite"]);
    assert!(colored(&harness).len() >= 2);
    press(&mut harness, Modifiers::COMMAND, Key::W);
    harness.get_by_label("Save changes?");
    click(&mut harness, "Cancel");
    assert_eq!(tabs(&harness), ["Untitled.aseprite"]);
}

/// The line at the bottom: what is under the pointer and what is measured.
#[test]
fn facts_about_the_pointer_and_what_is_dragged() {
    let mut harness = harness();
    let has = |harness: &Harness<'_, Option<App>>, text: &str| {
        assert!(harness.query_by_label(text).is_some(), "{text} is missing");
    };
    point(&mut harness, 4, 4);
    has(&harness, "X 4  Y 4");
    has(&harness, "Transparent");
    set_hex(&mut harness, "#FF8000");
    stroke(&mut harness, (4, 4), (4, 4));
    point(&mut harness, 4, 4);
    has(&harness, "#FF8000");

    // Starts a drag and leaves it where it is.
    let pull = |harness: &mut Harness<'_, Option<App>>, from: (i32, i32), to: (i32, i32)| {
        let start = at(harness, from.0, from.1);
        button(harness, start, true);
        point(harness, to.0, to.1);
        at(harness, to.0, to.1)
    };
    press(&mut harness, Modifiers::NONE, Key::L);
    let end = pull(&mut harness, (10, 10), (13, 6));
    has(&harness, "Line 5.0 px  53°");
    button(&mut harness, end, false);
    press(&mut harness, Modifiers::COMMAND, Key::Z);
    press(&mut harness, Modifiers::NONE, Key::M);
    let end = pull(&mut harness, (2, 3), (9, 8));
    has(&harness, "Selected 8 × 6");
    has(&harness, "From 2, 3");
    button(&mut harness, end, false);
    let end = pull(&mut harness, (5, 5), (8, 4));
    has(&harness, "Moved 3, -1");
    button(&mut harness, end, false);
    assert!(harness.query_by_label("Moved 3, -1").is_none());
    press(&mut harness, Modifiers::COMMAND, Key::D);

    // Colors of the palette have a number.
    convert_to_indexed(&mut harness);
    point(&mut harness, 7, 3);
    let index = app(&harness).document().sprite().index_at(0, 0, 7, 3).unwrap();
    has(&harness, &format!("#FF8000  Index {index}"));

    // Slices are named where they are.
    press(&mut harness, Modifiers::NONE, Key::S);
    stroke(&mut harness, (2, 2), (12, 12));
    point(&mut harness, 7, 3);
    has(&harness, "In Slice 1");
    point(&mut harness, 20, 3);
    assert!(harness.query_by_label("In Slice 1").is_none());
}

#[test]
fn drawing_and_selecting_on_the_grid() {
    let mut harness = harness();
    let label = |harness: &Harness<'_, Option<App>>, text: &str| harness.query_by_label(text).is_some();
    click(&mut harness, "Grid");
    harness.get_by_role_and_label(Role::Switch, "Show the grid").click();
    harness.run();
    harness.get_by_role_and_label(Role::Switch, "Snap to the grid").click();
    harness.run();
    press(&mut harness, Modifiers::NONE, Key::Escape);
    point(&mut harness, 20, 3);
    assert!(label(&harness, "Cell 1, 0"));

    // Whole cells of 16 × 16, whichever way it is drawn.
    press(&mut harness, Modifiers::NONE, Key::U);
    press(&mut harness, Modifiers::NONE, Key::U);
    stroke(&mut harness, (18, 20), (28, 29));
    assert_eq!((extent(&harness), colored(&harness).len()), (((16, 31), (16, 31)), 256));
    press(&mut harness, Modifiers::COMMAND, Key::Z);
    stroke(&mut harness, (28, 13), (3, 3));
    assert_eq!((extent(&harness), colored(&harness).len()), (((0, 31), (0, 15)), 512));
    press(&mut harness, Modifiers::COMMAND, Key::Z);
    // Lines go from crossing to crossing, or to the edge of the canvas.
    press(&mut harness, Modifiers::NONE, Key::L);
    stroke(&mut harness, (14, 18), (30, 17));
    assert_eq!((extent(&harness), colored(&harness).len()), (((16, 31), (16, 16)), 16));
    press(&mut harness, Modifiers::COMMAND, Key::Z);

    // The bucket fills one cell, for as long as the grid shows.
    press(&mut harness, Modifiers::NONE, Key::G);
    click(&mut harness, "More fill settings");
    harness.get_by_role_and_label(Role::Switch, "Stop at the grid").click();
    harness.run();
    press(&mut harness, Modifiers::NONE, Key::Escape);
    stroke(&mut harness, (20, 5), (20, 5));
    assert_eq!((extent(&harness), colored(&harness).len()), (((16, 31), (0, 15)), 256));
    press(&mut harness, Modifiers::COMMAND, Key::Z);
    press(&mut harness, Modifiers::COMMAND, Key::Quote);
    stroke(&mut harness, (20, 5), (20, 5));
    assert_eq!(colored(&harness).len(), 1024);
    press(&mut harness, Modifiers::COMMAND, Key::Z);

    // Without snapping, a double click still takes a cell.
    press(&mut harness, Modifiers::SHIFT, Key::S);
    press(&mut harness, Modifiers::NONE, Key::M);
    let pos = at(&harness, 5, 20);
    double_click(&mut harness, pos);
    assert_eq!(selected(&harness), Some(((0, 16), (15, 31), 256)));
    // That can be made the grid, which is part of the sprite.
    stroke(&mut harness, (20, 3), (24, 5));
    assert_eq!(selected(&harness), Some(((20, 3), (24, 5), 15)));
    menu(&mut harness, "View", "Grid and Snapping");
    entry(&mut harness, "Use Selection as Grid");
    let grid = app(&harness).document().sprite().grid();
    assert_eq!((grid.x, grid.y, grid.width, grid.height), (20, 3, 5, 3));
    let pos = at(&harness, 11, 1);
    double_click(&mut harness, pos);
    assert_eq!(selected(&harness), Some(((10, 0), (14, 2), 15)));
    press(&mut harness, Modifiers::COMMAND, Key::Z);
}

#[test]
fn moving_what_is_selected_by_the_grid() {
    let mut harness = harness();
    press(&mut harness, Modifiers::SHIFT, Key::S);
    press(&mut harness, Modifiers::NONE, Key::M);
    stroke(&mut harness, (2, 2), (12, 12));
    assert_eq!(selected(&harness), Some(((0, 0), (15, 15), 256)));
    stroke(&mut harness, (5, 5), (17, 8));
    assert_eq!(selected(&harness), Some(((16, 0), (31, 15), 256)));

    // A brush as large as the cells covers one of them.
    press(&mut harness, Modifiers::COMMAND, Key::D);
    press(&mut harness, Modifiers::NONE, Key::B);
    for _ in 1..16 {
        press(&mut harness, Modifiers::NONE, Key::CloseBracket);
    }
    stroke(&mut harness, (6, 25), (6, 25));
    assert_eq!((extent(&harness), colored(&harness).len()), (((0, 15), (16, 31)), 256));

    // Slices keep to it as well.
    press(&mut harness, Modifiers::NONE, Key::S);
    stroke(&mut harness, (18, 3), (28, 12));
    let slice = app(&harness).document().sprite().slices()[0].keys()[0].bounds;
    assert_eq!(slice, Bounds { x: 16, y: 0, width: 16, height: 16 });
}

#[test]
fn drawing_symmetrically() {
    let mut harness = harness();
    let painted = |harness: &Harness<'_, Option<App>>| {
        let cel = app(harness).document().active_cel();
        cel.pixels().iter().filter(|p| p[3] != 0).count()
    };
    menu_check(&mut harness, "Mirror Left and Right");
    stroke(&mut harness, (2, 3), (5, 3));
    let color = Some(app(&harness).primary());
    let get = |harness: &Harness<'_, Option<App>>, x, y| app(harness).document().active_cel().get(x, y);
    assert_eq!(painted(&harness), 8);
    assert_eq!(get(&harness, 29, 3), color);

    // The line is moved by its handle above the sprite.
    let from = at(&harness, 16, 0) - Vec2::new(at(&harness, 1, 0).x - at(&harness, 0, 0).x, 0.0) / 2.0;
    let from = Pos2::new(from.x, app(&harness).sprite_rect().top() - 16.0);
    let to = Pos2::new(at(&harness, 10, 0).x, from.y);
    drag_to(&mut harness, from, to);
    assert_eq!(app(&harness).document().symmetry_center(), (21, 32));
    assert_eq!(painted(&harness), 8);
    stroke(&mut harness, (8, 20), (8, 20));
    assert_eq!(get(&harness, 12, 20), color);

    click(&mut harness, "Symmetry");
    // Being on the canvas changes what the line at the bottom says.
    let pos = at(&harness, 3, 3);
    harness.event(Event::PointerMoved(pos));
    harness.run();
    click(&mut harness, "Back to the Middle");
    assert_eq!(app(&harness).document().symmetry_center(), (32, 32));
    click(&mut harness, "Falling diagonal");
    type_into(&mut harness, Role::SpinButton, "Center Y", "12.5");
    press(&mut harness, Modifiers::NONE, Key::Enter);
    assert_eq!(app(&harness).document().symmetry_center(), (32, 25));
    let symmetry = app(&harness).document().symmetry();
    assert!(symmetry.left_right && symmetry.falling && !symmetry.rising);
}

/// The middle of a cel in the timeline.
fn cel(harness: &Harness<'_, Option<App>>, layer: &str, frame: usize) -> Pos2 {
    let label = format!("{layer}, frame {frame}");
    harness.get_by_role_and_label(Role::Cell, &label).rect().center()
}

#[test]
fn linking_cels_in_the_timeline() {
    let mut harness = harness();
    stroke(&mut harness, (4, 4), (4, 4));
    for _ in 0..3 {
        press(&mut harness, Modifiers::ALT, Key::B);
    }
    let color = app(&harness).primary();
    let painted = |harness: &Harness<'_, Option<App>>, x| -> Vec<bool> {
        let sprite = app(harness).document().sprite();
        (0..sprite.frames().len()).map(|frame| sprite.color_at(frame, x, 4) == Some(color)).collect()
    };
    // Dragging selects several.
    let (from, to) = (cel(&harness, "Layer 1", 1), cel(&harness, "Layer 1", 3));
    drag_to(&mut harness, from, to);
    let frames = |harness: &Harness<'_, Option<App>>| app(harness).selected_cels().frames();
    assert_eq!(frames(&harness), 0..=2);
    assert_eq!(app(&harness).document().active_frame(), 2);
    right_click(&mut harness, to);
    entry(&mut harness, "Link Cels");
    assert_eq!(painted(&harness, 4), [true, true, true, false]);
    stroke(&mut harness, (8, 4), (8, 4));
    assert_eq!(painted(&harness, 8), [true, true, true, false]);

    // A click selects a single one again, and Shift extends that.
    let second = cel(&harness, "Layer 1", 2);
    drag_to(&mut harness, second, second);
    assert_eq!(frames(&harness), 1..=1);
    right_click(&mut harness, second);
    entry(&mut harness, "Unlink Cel");
    stroke(&mut harness, (12, 4), (12, 4));
    assert_eq!(painted(&harness, 12), [false, true, false, false]);
    harness.event(Event::ModifiersChanged(Modifiers::SHIFT));
    let last = cel(&harness, "Layer 1", 4);
    drag_to(&mut harness, last, last);
    harness.event(Event::ModifiersChanged(Modifiers::NONE));
    assert_eq!(frames(&harness), 1..=3);

    // The opacity is for all of them, and for those linked to them.
    type_into(&mut harness, Role::SpinButton, "Cel", "40");
    press(&mut harness, Modifiers::NONE, Key::Enter);
    let layer = |harness: &Harness<'_, Option<App>>| app(harness).document().sprite().layers()[0].clone();
    assert_eq!([0, 1, 2, 3].map(|frame| layer(&harness).cel_opacity(frame)), [102; 4]);
    press(&mut harness, Modifiers::NONE, Key::Delete);
    assert_eq!([0, 1, 2, 3].map(|frame| layer(&harness).cel(frame).is_blank()), [false, true, true, true]);

    // Going to another frame ends the selection.
    press(&mut harness, Modifiers::NONE, Key::Home);
    assert_eq!(frames(&harness), 0..=0);
    press(&mut harness, Modifiers::ALT, Key::M);
    assert_eq!(app(&harness).document().active_frame(), 1);
    assert!(layer(&harness).are_linked(0, 1));
    press(&mut harness, Modifiers::ALT, Key::D);
    assert!(!layer(&harness).is_linked(2) && !layer(&harness).cel(2).is_blank());

    // Layers can have new frames linked.
    let name = harness.get_by_label("Cels of Layer 1").rect().center();
    harness.event(Event::PointerMoved(name));
    harness.run();
    click(&mut harness, "Link new frames on Layer 1");
    press(&mut harness, Modifiers::ALT, Key::N);
    assert!(layer(&harness).continuous && layer(&harness).are_linked(2, 3));
}

#[test]
fn scaling_and_turning_what_is_selected() {
    let mut harness = harness();
    stroke(&mut harness, (8, 8), (11, 8));
    press(&mut harness, Modifiers::NONE, Key::M);
    stroke(&mut harness, (8, 8), (11, 11));
    let bounds = |harness: &Harness<'_, Option<App>>| {
        let bounds = app(harness).document().selection().unwrap().bounds();
        (bounds.x, bounds.y, bounds.width, bounds.height)
    };
    assert_eq!(bounds(&harness), (8, 8, 4, 4));
    let painted = |harness: &Harness<'_, Option<App>>| {
        app(harness).document().active_cel().pixels().iter().filter(|pixel| pixel[3] != 0).count()
    };
    // Between pixels, and a little further out where the handles are.
    let corner = |harness: &Harness<'_, Option<App>>, x, y, out: Vec2| {
        at(harness, x, y).lerp(at(harness, x - 1, y - 1), 0.5) + out
    };
    let pixels = |harness: &Harness<'_, Option<App>>, x, y| at(harness, x, y) - at(harness, 0, 0);
    let out = Vec2::new(7.0, 7.0);

    let handle = corner(&harness, 12, 12, out);
    let by = pixels(&harness, 4, 8);
    drag_to(&mut harness, handle, handle + by);
    assert_eq!((bounds(&harness), painted(&harness)), ((8, 8, 8, 12), 24));
    press(&mut harness, Modifiers::COMMAND, Key::Z);
    assert_eq!((bounds(&harness), painted(&harness)), ((8, 8, 4, 4), 4));
    // Shift keeps the proportions, and Alt the middle.
    harness.event(Event::ModifiersChanged(Modifiers::SHIFT));
    let by = pixels(&harness, 4, 4);
    drag_to(&mut harness, handle, handle + by);
    assert_eq!(bounds(&harness), (8, 8, 8, 8));
    harness.event(Event::ModifiersChanged(Modifiers::ALT));
    let handle = corner(&harness, 16, 12, Vec2::new(7.0, 0.0));
    let by = pixels(&harness, 2, 0);
    drag_to(&mut harness, handle, handle - by);
    assert_eq!(bounds(&harness), (10, 8, 4, 8));
    harness.event(Event::ModifiersChanged(Modifiers::NONE));

    // Further out the corners turn it, with Shift by even angles.
    let start = corner(&harness, 14, 16, out * 2.2);
    let (x, y) = (start - corner(&harness, 12, 12, Vec2::ZERO)).into();
    harness.event(Event::ModifiersChanged(Modifiers::SHIFT));
    let end = corner(&harness, 12, 12, Vec2::new(-y - 3.0, x));
    drag_to(&mut harness, start, end);
    harness.event(Event::ModifiersChanged(Modifiers::NONE));
    assert_eq!(bounds(&harness), (8, 10, 8, 4));
    // Everything comes from what was there at first.
    type_into(&mut harness, Role::SpinButton, "Selection angle", "0");
    press(&mut harness, Modifiers::NONE, Key::Enter);
    type_into(&mut harness, Role::SpinButton, "Selection height", "4");
    press(&mut harness, Modifiers::NONE, Key::Enter);
    assert_eq!((bounds(&harness).2, bounds(&harness).3, painted(&harness)), (4, 4, 4));

    // The pivot can be anywhere.
    click(&mut harness, "Pivot");
    let (x, y, ..) = bounds(&harness);
    let middle = corner(&harness, x + 2, y + 2, Vec2::ZERO);
    let new = corner(&harness, x, y, Vec2::ZERO);
    drag_to(&mut harness, middle, new);
    type_into(&mut harness, Role::SpinButton, "Selection angle", "180");
    press(&mut harness, Modifiers::NONE, Key::Enter);
    assert_eq!(bounds(&harness), (x - 4, y - 4, 4, 4));
}

#[test]
fn what_is_moved_can_cover_with_empty_pixels() {
    let mut harness = harness();
    let color = app(&harness).primary();
    let pixels = |harness: &Harness<'_, Option<App>>| {
        let cel = app(harness).document().active_cel();
        [(11, 4), (12, 5)].map(|(x, y)| cel.get(x, y).unwrap() == color)
    };
    stroke(&mut harness, (4, 4), (4, 4));
    stroke(&mut harness, (12, 5), (12, 5));
    press(&mut harness, Modifiers::NONE, Key::M);
    stroke(&mut harness, (3, 3), (5, 5));
    stroke(&mut harness, (4, 4), (11, 4));
    assert_eq!(pixels(&harness), [true, true]);
    // Also for what was moved just now.
    click(&mut harness, "More selection settings");
    click(&mut harness, "Cover with empty pixels");
    assert_eq!(pixels(&harness), [true, false]);
    close_popup(&mut harness);
    press(&mut harness, Modifiers::NONE, Key::ArrowUp);
    press(&mut harness, Modifiers::NONE, Key::ArrowUp);
    assert_eq!(pixels(&harness), [false, true]);
    press(&mut harness, Modifiers::COMMAND, Key::Z);
    press(&mut harness, Modifiers::COMMAND, Key::Z);
    assert_eq!(pixels(&harness), [true, false]);

    let mut storage = Memory::default();
    eframe::App::save(harness.state_mut().as_mut().unwrap(), &mut storage);
    let mut second = self::harness();
    second.state_mut().as_mut().unwrap().restore(&storage);
    press(&mut second, Modifiers::NONE, Key::W);
    click(&mut second, "More selection settings");
    let switch = second.get_by_role_and_label(Role::Switch, "Cover with empty pixels");
    assert_eq!(switch.accesskit_node().toggled(), Some(Toggled::True));
}

#[test]
fn typing_where_and_how_what_is_selected_is() {
    let mut harness = harness();
    stroke(&mut harness, (8, 8), (11, 8));
    press(&mut harness, Modifiers::NONE, Key::M);
    stroke(&mut harness, (8, 8), (11, 11));
    let enter = |harness: &mut Harness<'_, Option<App>>, field: &str, text: &str| {
        type_into(harness, Role::SpinButton, field, text);
        press(harness, Modifiers::NONE, Key::Enter);
        let (from, to, _) = selected(harness).unwrap();
        (from.0, from.1, to.0 - from.0 + 1, to.1 - from.1 + 1)
    };
    let painted = |harness: &Harness<'_, Option<App>>| {
        app(harness).document().active_cel().pixels().iter().filter(|pixel| pixel[3] != 0).count()
    };
    assert_eq!(enter(&mut harness, "Selection X", "20"), (20, 8, 4, 4));
    assert_eq!(enter(&mut harness, "Selection Y", "3"), (20, 3, 4, 4));
    assert_eq!(app(&harness).document().active_cel().get(20, 3), Some(app(&harness).primary()));
    // Each is a step of its own.
    press(&mut harness, Modifiers::COMMAND, Key::Z);
    assert_eq!(selected(&harness).unwrap().0, (20, 8));
    // Some of it always stays inside.
    assert_eq!(enter(&mut harness, "Selection X", "-50").0, -3);
    enter(&mut harness, "Selection X", "10");
    let skewed = enter(&mut harness, "Selection skew", "45");
    assert_eq!((skewed.2, skewed.3, painted(&harness)), (7, 4, 4));
    assert_eq!(enter(&mut harness, "Selection skew", "0"), (10, 8, 4, 4));
    // Beyond that there is nothing left to see.
    enter(&mut harness, "Selection skew", "200");
    let placement = app(&harness).document().placement().unwrap();
    assert_eq!(placement.skew.to_degrees().round(), 85.0);
    press(&mut harness, Modifiers::COMMAND, Key::Z);
    assert_eq!(enter(&mut harness, "Selection width", "8"), (10, 8, 8, 4));
    assert_eq!(painted(&harness), 8);

    // The magic wand has them with its other settings.
    press(&mut harness, Modifiers::NONE, Key::W);
    assert!(harness.query_by_label("Selection X").is_none());
    click(&mut harness, "More selection settings");
    assert_eq!(enter(&mut harness, "Selection Y", "9"), (10, 9, 8, 4));
    // Without the artwork there is only the position.
    click(&mut harness, "Move only the edges");
    assert!(harness.query_by_label("Selection width").is_none());
    assert_eq!(enter(&mut harness, "Selection Y", "2"), (10, 2, 8, 4));
    assert_eq!(app(&harness).document().active_cel().get(10, 9), Some(app(&harness).primary()));
}

#[test]
fn moving_only_the_edges_of_the_selection() {
    let mut harness = harness();
    stroke(&mut harness, (8, 8), (15, 8));
    press(&mut harness, Modifiers::NONE, Key::M);
    stroke(&mut harness, (8, 8), (15, 15));
    let before = app(&harness).document().sprite().clone();
    let corner = |harness: &Harness<'_, Option<App>>| selected(harness).unwrap().0;
    // A quarter along the left side, away from the handles.
    let edge = |harness: &Harness<'_, Option<App>>| {
        let (x, y) = corner(harness);
        at(harness, x, y + 2).lerp(at(harness, x - 1, y + 1), 0.5) + Vec2::new(1.0, 0.0)
    };
    let by = at(&harness, 4, 3) - at(&harness, 0, 0);
    let from = edge(&harness);
    drag_to(&mut harness, from, from + by);
    assert_eq!(corner(&harness), (12, 11));
    assert_eq!(app(&harness).document().sprite(), &before);
    // Escape puts it back, and so does undoing.
    let from = edge(&harness);
    button(&mut harness, from, true);
    harness.event(Event::PointerMoved(from + by));
    harness.run();
    assert_eq!(corner(&harness), (16, 14));
    press(&mut harness, Modifiers::NONE, Key::Escape);
    button(&mut harness, from + by, false);
    assert_eq!(corner(&harness), (12, 11));
    press(&mut harness, Modifiers::COMMAND, Key::Z);
    assert_eq!(corner(&harness), (8, 8));

    // With the switch for that, dragging anywhere and the arrow keys do it, too.
    click(&mut harness, "More selection settings");
    click(&mut harness, "Move only the edges");
    close_popup(&mut harness);
    stroke(&mut harness, (12, 12), (14, 12));
    press(&mut harness, Modifiers::NONE, Key::ArrowDown);
    assert_eq!(corner(&harness), (10, 9));
    assert_eq!(app(&harness).document().sprite(), &before);

    // Without either, the edges are like the rest.
    press(&mut harness, Modifiers::NONE, Key::ArrowUp);
    click(&mut harness, "More selection settings");
    click(&mut harness, "Move only the edges");
    click(&mut harness, "Drag the edges on their own");
    close_popup(&mut harness);
    let from = edge(&harness);
    drag_to(&mut harness, from, from + by);
    assert_eq!(corner(&harness), (14, 11));
    assert!(app(&harness).document().sprite() != &before);
}

#[test]
fn skewing_what_is_selected() {
    let mut harness = harness();
    for y in 8..16 {
        stroke(&mut harness, (8, y), (15, y));
    }
    press(&mut harness, Modifiers::NONE, Key::M);
    stroke(&mut harness, (8, 8), (15, 15));
    let painted = |harness: &Harness<'_, Option<App>>| {
        let cel = app(harness).document().active_cel();
        let row = |y| (0..32).filter(|x| cel.get(*x, y).unwrap()[3] != 0).collect::<Vec<_>>();
        (row(8), row(15))
    };
    let edge = |harness: &Harness<'_, Option<App>>, x, y| at(harness, x, y).lerp(at(harness, x - 1, y - 1), 0.5);
    let across = at(&harness, 4, 0) - at(&harness, 0, 0);
    let before = app(&harness).document().sprite().clone();

    // Further out than the handle that scales. The middle stays.
    let grip = edge(&harness, 12, 8) - Vec2::new(0.0, 21.0);
    drag_to(&mut harness, grip, grip + across);
    assert_eq!(painted(&harness), ((11..19).collect(), (4..12).collect()));
    press(&mut harness, Modifiers::COMMAND, Key::Z);
    assert_eq!(app(&harness).document().sprite(), &before);
    // The other way with RotSprite, and Escape puts it back.
    click(&mut harness, "RotSprite");
    button(&mut harness, grip, true);
    harness.event(Event::PointerMoved(grip - across));
    harness.run();
    assert_eq!(painted(&harness), ((4..12).collect(), (11..19).collect()));
    press(&mut harness, Modifiers::NONE, Key::Escape);
    button(&mut harness, grip - across, false);
    assert_eq!(app(&harness).document().sprite(), &before);

    // Sides go up and down.
    let grip = edge(&harness, 16, 12) + Vec2::new(21.0, 0.0);
    drag_to(&mut harness, grip, grip + Vec2::new(0.0, across.x));
    let bounds = app(&harness).document().selection().unwrap().bounds();
    assert_eq!((bounds.x, bounds.y, bounds.width, bounds.height), (8, 4, 8, 15));
}

#[test]
fn isometric_grids_and_boxes() {
    let mut harness = harness();
    click(&mut harness, "Grid");
    harness.get_by_role_and_label(Role::Switch, "Show the grid").click();
    harness.run();
    harness.get_by_role_and_label(Role::Switch, "Isometric").click();
    harness.run();
    press(&mut harness, Modifiers::NONE, Key::Escape);
    let grid = app(&harness).document().sprite().grid();
    assert_eq!((grid.width, grid.height, grid.isometric), (32, 16, true));

    // A double click selects a diamond.
    press(&mut harness, Modifiers::NONE, Key::M);
    let pos = at(&harness, 16, 8);
    double_click(&mut harness, pos);
    assert_eq!(selected(&harness), Some(((15, 0), (16, 15), 256)));
    press(&mut harness, Modifiers::COMMAND, Key::D);

    // Boxes go from corner to corner, and their height is that of the last one.
    press(&mut harness, Modifiers::NONE, Key::O);
    assert_eq!(app(&harness).tool(), Tool::IsometricBox);
    click(&mut harness, "Filled");
    press(&mut harness, Modifiers::SHIFT, Key::S);
    let (from, to) = (at(&harness, 1, 23), at(&harness, 30, 25));
    button(&mut harness, from, true);
    harness.event(Event::PointerMoved(to));
    harness.run();
    assert_eq!(extent(&harness), ((1, 30), (0, 31)));
    hold(&mut harness, Modifiers::ALT);
    let lower = at(&harness, 30, 32);
    harness.event(Event::PointerMoved(lower));
    harness.run();
    assert_eq!(extent(&harness), ((1, 30), (8, 31)));
    shot(&mut harness, "isometric.png");
    button(&mut harness, lower, false);
    hold(&mut harness, Modifiers::NONE);
    // The sides have shades of the color.
    let colors: std::collections::HashSet<_> = colored(&harness).iter().map(|(x, y)| app(&harness).document().active_cel().get(*x, *y)).collect();
    assert_eq!(colors.len(), 3);
    press(&mut harness, Modifiers::COMMAND, Key::Z);
    assert!(colored(&harness).is_empty());

    // Without the grid, edges start anywhere. Shift keeps them even, and they go
    // around where it started with the command key.
    press(&mut harness, Modifiers::SHIFT, Key::S);
    click(&mut harness, "Filled");
    let (from, to) = (at(&harness, 16, 20), at(&harness, 16, 24));
    hold(&mut harness, Modifiers { shift: true, ..Modifiers::COMMAND });
    button(&mut harness, from, true);
    harness.event(Event::PointerMoved(to));
    harness.run();
    assert_eq!(extent(&harness), ((9, 22), (8, 23)));
    button(&mut harness, to, false);
    hold(&mut harness, Modifiers::NONE);
}

#[test]
fn distorting_and_warping_what_is_selected() {
    let mut harness = harness();
    for y in 8..16 {
        stroke(&mut harness, (8, y), (15, y));
    }
    press(&mut harness, Modifiers::NONE, Key::M);
    stroke(&mut harness, (8, 8), (15, 15));
    let row = |harness: &Harness<'_, Option<App>>, y| {
        let cel = app(harness).document().active_cel();
        (0..32).filter(|x| cel.get(*x, y).unwrap()[3] != 0).collect::<Vec<_>>()
    };
    let edge = |harness: &Harness<'_, Option<App>>, x, y| at(harness, x, y).lerp(at(harness, x - 1, y - 1), 0.5);
    let before = app(&harness).document().sprite().clone();

    // Only the corner goes along.
    click(&mut harness, "Distort");
    let (from, to) = (edge(&harness, 16, 8), edge(&harness, 20, 8));
    drag_to(&mut harness, from, to);
    assert_eq!((row(&harness, 8), row(&harness, 15)), ((8..20).collect(), (8..16).collect()));
    press(&mut harness, Modifiers::COMMAND, Key::Z);
    assert_eq!(app(&harness).document().sprite(), &before);
    // With Shift, so does the one next to it, the other way.
    hold(&mut harness, Modifiers::SHIFT);
    drag_to(&mut harness, from, to);
    hold(&mut harness, Modifiers::NONE);
    assert_eq!((row(&harness, 8), row(&harness, 15)), ((4..20).collect(), (8..16).collect()));
    shot(&mut harness, "distort.png");
    press(&mut harness, Modifiers::COMMAND, Key::Z);

    // A side bulges, and its ends stay.
    click(&mut harness, "Warp");
    let (from, to) = (edge(&harness, 16, 12), edge(&harness, 20, 12));
    drag_to(&mut harness, from, to);
    assert_eq!(row(&harness, 12), (8..20).collect::<Vec<_>>());
    assert!(row(&harness, 8).len() < 11);
    shot(&mut harness, "warp.png");
    // Inside of it, away from the points, it can still be moved.
    let (from, to) = (at(&harness, 10, 10), at(&harness, 10, 12));
    drag_to(&mut harness, from, to);
    assert_eq!(row(&harness, 14), (8..20).collect::<Vec<_>>());
    // The handles for scaling are back, around all of it.
    click(&mut harness, "Warp");
    let (from, to) = (edge(&harness, 20, 18) + Vec2::splat(5.0), edge(&harness, 32, 18) + Vec2::splat(5.0));
    drag_to(&mut harness, from, to);
    let bounds = app(&harness).document().selection().unwrap().bounds();
    assert_eq!((bounds.x, bounds.y, bounds.width, bounds.height), (8, 10, 24, 8));

    // From the menu it also gets a tool with handles.
    press(&mut harness, Modifiers::NONE, Key::B);
    press(&mut harness, Modifiers::CTRL, Key::Space);
    harness.event(Event::Text("distort".into()));
    harness.run();
    press(&mut harness, Modifiers::NONE, Key::Enter);
    assert_eq!(app(&harness).tool(), Tool::Marquee);
}

#[test]
fn moving_what_is_selected_in_several_cels() {
    let mut harness = harness();
    stroke(&mut harness, (4, 4), (4, 4));
    press(&mut harness, Modifiers::ALT, Key::N);
    stroke(&mut harness, (4, 4), (4, 4));
    let where_painted = |harness: &Harness<'_, Option<App>>| -> Vec<Vec<usize>> {
        let layer = &app(harness).document().sprite().layers()[0];
        let painted = |frame| {
            let pixels = layer.cel(frame).pixels().iter().enumerate();
            pixels.filter(|(_, pixel)| pixel[3] != 0).map(|(at, _)| at).collect()
        };
        (0..2).map(painted).collect()
    };
    let one = |x: usize, y: usize| vec![vec![y * 32 + x]; 2];
    assert_eq!(where_painted(&harness), one(4, 4));
    press(&mut harness, Modifiers::NONE, Key::M);
    stroke(&mut harness, (3, 3), (5, 5));
    let (from, to) = (cel(&harness, "Layer 1", 1), cel(&harness, "Layer 1", 2));
    drag_to(&mut harness, from, to);

    stroke(&mut harness, (4, 4), (10, 6));
    assert_eq!(where_painted(&harness), one(10, 6));
    press(&mut harness, Modifiers::NONE, Key::ArrowLeft);
    assert_eq!(where_painted(&harness), one(9, 6));
    press(&mut harness, Modifiers::COMMAND, Key::Z);
    assert_eq!(where_painted(&harness), one(10, 6));

    // Escape puts it back, also after going out of sight.
    let (from, to) = (at(&harness, 10, 6), at(&harness, 31, 31));
    button(&mut harness, from, true);
    harness.event(Event::PointerMoved(to));
    harness.run();
    assert_ne!(where_painted(&harness), one(10, 6));
    press(&mut harness, Modifiers::NONE, Key::Escape);
    button(&mut harness, to, false);
    assert_eq!(where_painted(&harness), one(10, 6));
    assert_eq!(selected(&harness), Some(((9, 5), (11, 7), 9)));

    // Cutting only takes what the copy has, and Delete all of it.
    harness.event(Event::Cut);
    harness.run();
    assert_eq!(where_painted(&harness), [vec![6 * 32 + 10], vec![]]);
    press(&mut harness, Modifiers::COMMAND, Key::Z);
    press(&mut harness, Modifiers::NONE, Key::Delete);
    assert_eq!(where_painted(&harness), [vec![], vec![]]);
    press(&mut harness, Modifiers::COMMAND, Key::Z);
    // On another frame it is only about that one.
    press(&mut harness, Modifiers::NONE, Key::Home);
    stroke(&mut harness, (10, 6), (4, 4));
    assert_eq!(where_painted(&harness), [vec![4 * 32 + 4], vec![6 * 32 + 10]]);
}

#[test]
fn moving_cels_in_the_timeline() {
    let mut harness = harness();
    stroke(&mut harness, (4, 4), (4, 4));
    press(&mut harness, Modifiers::ALT, Key::M);
    press(&mut harness, Modifiers::ALT, Key::B);
    press(&mut harness, Modifiers::SHIFT, Key::N);
    let painted = |harness: &Harness<'_, Option<App>>| -> Vec<Vec<bool>> {
        let sprite = app(harness).document().sprite();
        let frames = 0..sprite.frames().len();
        let row = |layer: &sqb_core::Layer| frames.clone().map(|f| !layer.cel(f).is_blank()).collect();
        sprite.layers().iter().map(row).collect()
    };
    assert_eq!(painted(&harness), [[true, true, false], [false; 3]]);

    // Several are moved by dragging from anywhere within.
    let place = |harness: &Harness<'_, Option<App>>, layer, frame| cel(harness, &format!("Layer {layer}"), frame);
    let (first, second) = (place(&harness, 1, 1), place(&harness, 1, 2));
    drag_to(&mut harness, first, second);
    let above = place(&harness, 2, 3);
    drag_to(&mut harness, second, above);
    assert_eq!(painted(&harness), [[false; 3], [false, true, true]]);
    assert!(app(&harness).document().sprite().layers()[1].are_linked(1, 2));
    let range = app(&harness).selected_cels();
    assert_eq!((range.layers(), range.frames()), (1..=1, 1..=2));

    // Alt copies, also past the last frame.
    let right = above + Vec2::new(54.0, 0.0);
    harness.event(Event::ModifiersChanged(Modifiers::ALT));
    drag_to(&mut harness, above, right);
    harness.event(Event::ModifiersChanged(Modifiers::NONE));
    assert_eq!(painted(&harness), [vec![false; 4], vec![false, true, true, true]]);

    // Escape leaves everything as it was, and so does coming back.
    let before = painted(&harness);
    let below = place(&harness, 1, 4);
    let from = place(&harness, 2, 4);
    button(&mut harness, from, true);
    harness.event(Event::PointerMoved(below));
    harness.run();
    press(&mut harness, Modifiers::NONE, Key::Escape);
    button(&mut harness, below, false);
    assert_eq!(painted(&harness), before);
    // A click within selects only that one, which moves by its outline.
    drag_to(&mut harness, from, from);
    assert!(app(&harness).selected_cels().is_single());
    let grip = Vec2::new(-24.0, 0.0);
    drag_to(&mut harness, from + grip, below + grip);
    assert_eq!(painted(&harness), [[false, false, false, true], [false, true, true, false]]);
    assert_eq!(app(&harness).document().active_layer(), 0);
    press(&mut harness, Modifiers::COMMAND, Key::Z);
    assert_eq!(painted(&harness), before);
}

#[test]
fn changing_the_order_of_cels() {
    let mut harness = harness();
    stroke(&mut harness, (4, 4), (4, 4));
    press(&mut harness, Modifiers::SHIFT, Key::N);
    press(&mut harness, Modifiers::NONE, Key::ArrowDown);
    let z_index = |harness: &Harness<'_, Option<App>>| app(harness).document().sprite().layers()[0].z_index(0);
    press(&mut harness, Modifiers::ALT, Key::ArrowUp);
    press(&mut harness, Modifiers::ALT, Key::ArrowUp);
    assert_eq!((z_index(&harness), app(&harness).document().active_layer()), (2, 0));
    assert_eq!(app(&harness).document().sprite().drawing_order(0), [1, 0]);
    press(&mut harness, Modifiers::ALT, Key::ArrowDown);
    assert_eq!(z_index(&harness), 1);
    press(&mut harness, Modifiers::COMMAND, Key::T);
    let place = cel(&harness, "Layer 1", 1);
    right_click(&mut harness, place);
    entry(&mut harness, "Reset Cel Order");
    assert_eq!(z_index(&harness), 0);
}

#[test]
fn cels_can_be_reached_in_a_low_timeline() {
    let mut harness = harness();
    for _ in 0..4 {
        press(&mut harness, Modifiers::SHIFT, Key::N);
    }
    for _ in 0..3 {
        press(&mut harness, Modifiers::ALT, Key::B);
    }
    harness.set_size(Vec2::new(860.0, 640.0));
    harness.run();
    let shown = |harness: &Harness<'_, Option<App>>, label: &str| {
        harness.query_by_role_and_label(Role::Cell, label).is_some()
    };
    // Going to a layer shows it.
    for _ in 0..4 {
        press(&mut harness, Modifiers::NONE, Key::ArrowDown);
    }
    assert_eq!(app(&harness).document().active_layer(), 0);
    let first = cel(&harness, "Layer 1", 4);
    drag_to(&mut harness, first, first);
    assert_eq!(app(&harness).document().active_frame(), 3);
    // Going to another frame does not scroll away from it.
    press(&mut harness, Modifiers::NONE, Key::Home);
    assert!(shown(&harness, "Layer 1, frame 1"));

    let wheel = |harness: &mut Harness<'_, Option<App>>, y| {
        harness.event(Event::MouseWheel {
            unit: MouseWheelUnit::Point,
            delta: Vec2::new(0.0, y),
            phase: TouchPhase::Move,
            source: MouseWheelSource::Wheel,
            modifiers: Modifiers::NONE,
        });
        harness.run();
    };
    wheel(&mut harness, 500.0);
    assert!(!shown(&harness, "Layer 1, frame 1"));
    wheel(&mut harness, -500.0);
    assert!(shown(&harness, "Layer 1, frame 1"));
}

#[test]
fn drawing_gradients() {
    let mut harness = harness();
    press(&mut harness, Modifiers::SHIFT, Key::G);
    assert_eq!(app(&harness).tool(), Tool::Gradient);
    let color = |harness: &Harness<'_, Option<App>>, x, y| {
        app(harness).document().active_cel().get(x, y).unwrap()
    };
    let colors = |harness: &Harness<'_, Option<App>>| {
        let pixels = app(harness).document().active_cel().pixels().iter().copied();
        pixels.collect::<std::collections::BTreeSet<_>>().len()
    };
    stroke(&mut harness, (4, 10), (28, 10));
    let left = app(&harness).primary();
    assert_eq!(color(&harness, 0, 0), left);
    assert_eq!(colors(&harness), 25);
    // The whole drag is one step, and a click is none.
    press(&mut harness, Modifiers::COMMAND, Key::Z);
    assert!(app(&harness).document().active_cel().is_blank());
    stroke(&mut harness, (4, 10), (4, 10));
    assert!(app(&harness).document().active_cel().is_blank());

    click(&mut harness, "4×4");
    let (from, to) = (at(&harness, 4, 10), at(&harness, 28, 10));
    right_drag(&mut harness, from, to);
    assert_eq!(colors(&harness), 2);
    assert_eq!(color(&harness, 31, 0), left);
    assert_ne!(color(&harness, 0, 0), left);
    press(&mut harness, Modifiers::COMMAND, Key::Z);

    click(&mut harness, "Off");
    click(&mut harness, "Radial gradient");
    harness.event(Event::ModifiersChanged(Modifiers::SHIFT));
    stroke(&mut harness, (4, 4), (24, 9));
    harness.event(Event::ModifiersChanged(Modifiers::NONE));
    assert_eq!(color(&harness, 14, 14), left);
    assert_eq!(color(&harness, 14, 6), color(&harness, 6, 14));
}

#[test]
fn drawing_on_repetitions() {
    let mut harness = harness();
    menu_check(&mut harness, "Repeat Left and Right");
    let color = app(&harness).primary();
    let get = |harness: &Harness<'_, Option<App>>, x, y| {
        app(harness).document().active_cel().get(x, y)
    };
    // Out over the edge, and in again on the other side.
    stroke(&mut harness, (30, 5), (33, 5));
    assert_eq!([29, 30, 31, 0, 1, 2].map(|x| get(&harness, x, 5) == Some(color)), [false, true, true, true, true, false]);
    // Above it is still nothing.
    stroke(&mut harness, (5, -2), (8, -2));
    assert_eq!(get(&harness, 5, 30), Some(TRANSPARENT));
    click(&mut harness, "Tiled mode");
    click(&mut harness, "Repeat up and down");
    press(&mut harness, Modifiers::NONE, Key::Escape);
    stroke(&mut harness, (5, -2), (8, -2));
    assert_eq!(get(&harness, 5, 30), Some(color));
    let tiled = app(&harness).document().tiled();
    assert!(tiled.x && tiled.y);

    // Colors can be picked there too.
    press(&mut harness, Modifiers::NONE, Key::X);
    assert_ne!(app(&harness).primary(), color);
    press(&mut harness, Modifiers::NONE, Key::I);
    stroke(&mut harness, (32, 5), (32, 5));
    assert_eq!(app(&harness).primary(), color);
}

#[test]
fn choosing_what_the_eyedropper_takes() {
    let mut harness = harness();
    let [r, g, b, _] = app(&harness).primary();
    // Something half transparent to pick from.
    // The layer has an opacity as well, on the right.
    let strips = harness.query_all_by_label("Opacity").map(|node| node.rect().center());
    let strip = strips.min_by(|a, b| a.x.total_cmp(&b.x)).unwrap();
    button(&mut harness, strip, true);
    button(&mut harness, strip, false);
    let faint = app(&harness).primary();
    assert!((1..255).contains(&faint[3]));
    stroke(&mut harness, (4, 4), (4, 4));
    press(&mut harness, Modifiers::NONE, Key::X);
    let other = app(&harness).primary();
    assert_eq!(other[3], 255);

    let set = |harness: &mut Harness<'_, Option<App>>, what: &str| {
        press(harness, Modifiers::NONE, Key::I);
        choose(harness, "Pick");
        harness.get_by_role_and_label(Role::CheckBox, what).click();
        harness.run();
    };
    set(&mut harness, "Opacity");
    stroke(&mut harness, (4, 4), (4, 4));
    assert_eq!(app(&harness).primary(), [other[0], other[1], other[2], faint[3]]);
    set(&mut harness, "Color and opacity");
    stroke(&mut harness, (4, 4), (4, 4));
    assert_eq!(app(&harness).primary(), faint);
    set(&mut harness, "Closest in palette");
    stroke(&mut harness, (4, 4), (4, 4));
    assert!(palette(&harness).contains(&app(&harness).primary()));

    // Where there is nothing, the color stays.
    set(&mut harness, "Color");
    let before = app(&harness).primary();
    stroke(&mut harness, (20, 20), (20, 20));
    assert_eq!(app(&harness).primary(), before);

    // It goes for picking with other tools, too.
    set(&mut harness, "Gray");
    press(&mut harness, Modifiers::NONE, Key::B);
    harness.event(Event::ModifiersChanged(Modifiers::ALT));
    stroke(&mut harness, (4, 4), (4, 4));
    harness.event(Event::ModifiersChanged(Modifiers::NONE));
    let gray = r.max(g).max(b).midpoint(r.min(g).min(b));
    let picked = app(&harness).primary();
    assert!(picked[0] == picked[1] && picked[1] == picked[2]);
    // Colors that are not opaque may be stored a little less exactly.
    assert!(picked[0].abs_diff(gray) <= 1);
    assert_eq!(picked[3], before[3]);
}

#[test]
fn choosing_where_the_eyedropper_looks() {
    let mut harness = with_reference();
    let from = |harness: &mut Harness<'_, Option<App>>, source: &str| {
        press(harness, Modifiers::NONE, Key::I);
        choose(harness, "From");
        harness.get_by_role_and_label(Role::CheckBox, source).click();
        harness.run();
    };
    let pick = |harness: &mut Harness<'_, Option<App>>, pos: Pos2| {
        button(harness, pos, true);
        button(harness, pos, false);
        app(harness).primary()
    };
    // The reference has two pixels for each one of the sprite, from the 8th row on.
    let quarter = Vec2::splat(app(&harness).sprite_rect().width() / 32.0 / 4.0);
    let pos = at(&harness, 4, 8);
    press(&mut harness, Modifiers::NONE, Key::I);
    let background = pick(&mut harness, pos);
    from(&mut harness, "Reference layer");
    assert_eq!(pick(&mut harness, pos - quarter), [40, 120, 200, 255]);
    let (left, right) = (at(&harness, 6, 8) - quarter, at(&harness, 6, 8) + Vec2::new(quarter.x, -quarter.y));
    assert_eq!(pick(&mut harness, left), [48, 200, 0, 255]);
    assert_eq!(pick(&mut harness, right), [52, 200, 0, 255]);
    // The menu is as exact.
    pick(&mut harness, pos - quarter);
    right_click(&mut harness, right);
    entry(&mut harness, "Pick as Left Color");
    assert_eq!(app(&harness).primary(), [52, 200, 0, 255]);

    click(&mut harness, "Background");
    from(&mut harness, "Current layer");
    assert_eq!(pick(&mut harness, right), background);
    from(&mut harness, "All layers");
    assert_eq!(pick(&mut harness, right), background);
}

#[test]
fn zooming_with_the_buttons() {
    let mut harness = harness();
    let width = |harness: &Harness<'_, Option<App>>| app(harness).sprite_rect().width();
    let fitted = width(&harness);
    let place = harness.get_by_label("Zoom In").rect();
    click(&mut harness, "Zoom In");
    let larger = width(&harness);
    assert!(larger > fitted);
    assert_eq!(harness.get_by_label("Zoom In").rect(), place);
    click(&mut harness, "Zoom Out");
    click(&mut harness, "Zoom Out");
    assert!(width(&harness) < fitted);
    click(&mut harness, "Fit to Window");
    assert_eq!(width(&harness), fitted);
}

#[test]
fn zooming_and_panning_with_tools() {
    let mut harness = harness();
    let rect = |harness: &Harness<'_, Option<App>>| app(harness).sprite_rect();
    let fitted = rect(&harness);
    press(&mut harness, Modifiers::NONE, Key::Z);
    assert_eq!(app(&harness).tool(), Tool::Zoom);
    // The pixel that is clicked stays where it is, up to rounding.
    let pos = at(&harness, 8, 8);
    button(&mut harness, pos, true);
    button(&mut harness, pos, false);
    let larger = rect(&harness);
    assert!(larger.width() > fitted.width());
    assert!((at(&harness, 8, 8) - pos).length() < 2.0);
    // There is no menu in the way.
    right_click(&mut harness, pos);
    assert_eq!(rect(&harness).width(), fitted.width());
    assert!(harness.query_by_label_contains("Pick as Left Color").is_none());
    hold(&mut harness, Modifiers::ALT);
    button(&mut harness, pos, true);
    button(&mut harness, pos, false);
    hold(&mut harness, Modifiers::NONE);
    assert!(rect(&harness).width() < fitted.width());

    // Dragging goes through the levels and back.
    click(&mut harness, "Fit");
    button(&mut harness, pos, true);
    harness.event(Event::PointerMoved(pos + Vec2::new(36.0, 0.0)));
    harness.run();
    assert!(rect(&harness).width() > larger.width());
    harness.event(Event::PointerMoved(pos - Vec2::new(20.0, 0.0)));
    harness.run();
    assert!(rect(&harness).width() < fitted.width());
    harness.event(Event::PointerMoved(pos));
    harness.run();
    button(&mut harness, pos, false);
    assert_eq!(rect(&harness).width(), fitted.width());
    click(&mut harness, "Actual size");
    assert_eq!(rect(&harness).width(), 32.0);

    click(&mut harness, "Fit");
    press(&mut harness, Modifiers::NONE, Key::H);
    assert_eq!(app(&harness).tool(), Tool::Hand);
    let before = rect(&harness);
    stroke(&mut harness, (4, 4), (6, 5));
    let step = before.width() / 32.0;
    assert!((rect(&harness).min - before.min - Vec2::new(2.0, 1.0) * step).length() < 2.0);
    // Neither has drawn anything.
    assert!(!app(&harness).document().is_modified());
    // The two share a button.
    click(&mut harness, "Pencil");
    click(&mut harness, "Hand");
    click(&mut harness, "Zoom");
    assert_eq!(app(&harness).tool(), Tool::Zoom);
}

#[test]
fn scroll_bars_and_scrolling_at_the_edges() {
    let mut harness = harness();
    let name = "Scroll left and right";
    assert!(harness.query_by_label(name).is_none());
    for _ in 0..4 {
        click(&mut harness, "Zoom In");
    }
    let before = app(&harness).sprite_rect();
    let bar = harness.get_by_label(name).rect();
    assert!(harness.query_by_label("Scroll up and down").is_some());
    // To the right, so the sprite goes to the left. Nothing is drawn.
    drag_to(&mut harness, bar.center(), bar.center() + Vec2::new(60.0, 0.0));
    let after = app(&harness).sprite_rect();
    assert!(after.left() < before.left() - 60.0 && after.top() == before.top(), "{before} {after}");
    // A click goes there.
    click_at(&mut harness, name, 0.1, 0.5);
    assert!(app(&harness).sprite_rect().left() > before.left());
    assert!(!app(&harness).document().is_modified());

    // Drawing past the edge goes on there, up to the end of the sprite.
    click(&mut harness, "Fit to Window");
    for _ in 0..4 {
        click(&mut harness, "Zoom In");
    }
    let from = at(&harness, 16, 16);
    let edge = Pos2::new(bar.left() - 30.0, from.y);
    button(&mut harness, from, true);
    harness.event(Event::PointerMoved(edge));
    harness.run_steps(200);
    let left = app(&harness).sprite_rect().left();
    button(&mut harness, edge, false);
    assert!(left > bar.left() && left < bar.left() + 40.0, "{left} {bar}");
    let cel = app(&harness).document().active_cel();
    assert!((0..=16).all(|x| cel.get(x, 16).unwrap()[3] != 0));

    // Both can be turned off.
    menu(&mut harness, "File", "Settings…");
    click(&mut harness, "Canvas");
    click(&mut harness, "Scroll bars");
    click(&mut harness, "Scroll at the edges");
    click(&mut harness, "Done");
    assert!(harness.query_by_label(name).is_none());
    let place = app(&harness).sprite_rect();
    let far = Pos2::new(edge.x + 1200.0, from.y);
    button(&mut harness, from, true);
    harness.event(Event::PointerMoved(far));
    harness.run_steps(20);
    button(&mut harness, far, false);
    assert_eq!(app(&harness).sprite_rect(), place);
}

#[test]
fn the_size_and_colors_of_the_checkerboard() {
    let mut harness = harness();
    let open = |harness: &mut Harness<'_, Option<App>>| {
        menu(harness, "View", "Show on Canvas");
        click(harness, "Checkerboard…");
    };
    // How far it is to the next color from the corner of the canvas, along its top.
    let cell = |harness: &mut Harness<'_, Option<App>>| {
        let corner = app(harness).sprite_rect().min;
        let places: Vec<_> = (0..120).map(|x| corner + Vec2::new(x as f32 + 0.5, 2.5)).collect();
        let colors = colors_at(harness, &places);
        // There is a line around the canvas.
        (2..).find(|x| colors[*x] != colors[2]).unwrap()
    };
    // Without lines between the pixels.
    press(&mut harness, Modifiers::COMMAND, Key::Minus);
    assert_eq!(cell(&mut harness), 8);
    open(&mut harness);
    type_into(&mut harness, Role::SpinButton, "Cell size", "20");
    assert_eq!(cell(&mut harness), 20);
    type_into(&mut harness, Role::SpinButton, "Cell size", "4");
    harness.get_by_role_and_label(Role::Switch, "Zoom with the sprite").click();
    harness.run();
    let zoom = |harness: &Harness<'_, Option<App>>| {
        let app = app(harness);
        (app.sprite_rect().width() / app.document().sprite().width() as f32) as usize
    };
    assert_eq!(cell(&mut harness), 4 * zoom(&harness));

    // Every mode has its own colors.
    let corner = |harness: &mut Harness<'_, Option<App>>| {
        let corner = app(harness).sprite_rect().min + Vec2::splat(2.5);
        colors_at(harness, &[corner])[0]
    };
    let dark = corner(&mut harness);
    let fields: Vec<_> = harness.get_all_by_role_and_label(Role::ColorWell, "Hex color").collect();
    // The other one is in the color section.
    fields.last().unwrap().click();
    harness.run();
    press(&mut harness, Modifiers::COMMAND, Key::A);
    harness.event(Event::Text("336699".into()));
    press(&mut harness, Modifiers::NONE, Key::Tab);
    assert_eq!(corner(&mut harness), [0x33, 0x66, 0x99]);
    click(&mut harness, "Done");
    press(&mut harness, Modifiers::COMMAND, Key::Minus);
    assert_eq!(cell(&mut harness), 4 * zoom(&harness));
    menu(&mut harness, "View", "Light Mode");
    let light = corner(&mut harness);
    assert!(light[0] > 200 && light != dark, "{light:?}");
    menu(&mut harness, "View", "Light Mode");
    assert_eq!(corner(&mut harness), [0x33, 0x66, 0x99]);
    // The cells have the shape of the pixels.
    use_wide_pixels(&mut harness);
    let pixel = at(&harness, 1, 1) - at(&harness, 0, 0);
    assert_eq!((cell(&mut harness), pixel.x), (4 * pixel.x as usize, 2.0 * pixel.y));

    let mut storage = Memory::default();
    eframe::App::save(harness.state_mut().as_mut().unwrap(), &mut storage);
    open(&mut harness);
    click(&mut harness, "Reset");
    assert_eq!((cell(&mut harness), corner(&mut harness)), (8, dark));
    harness.state_mut().as_mut().unwrap().restore(&storage);
    harness.run();
    assert_eq!(corner(&mut harness), [0x33, 0x66, 0x99]);
}

#[test]
fn showing_only_the_canvas() {
    let mut harness = harness();
    let labels = ["File", "Pencil", "Layer 1", "Zoom In"];
    let hidden = |harness: &Harness<'_, Option<App>>| labels.map(|label| harness.query_all_by_label(label).next().is_none());
    let visible = hidden(&harness);
    assert_eq!(visible, [false; 4]);
    let before = app(&harness).sprite_rect();
    press(&mut harness, Modifiers::COMMAND, Key::F);
    assert!(app(&harness).shows_only_canvas());
    assert_eq!(hidden(&harness), [true; 4]);
    // It fits the whole window now, and says how to get back for a while.
    let screen = harness.ctx.content_rect();
    assert_eq!(app(&harness).sprite_rect().center().round(), screen.center().round());
    assert!(app(&harness).sprite_rect().width() > before.width());
    let hint = |harness: &Harness<'_, Option<App>>| harness.query_by_label_contains("shows everything again").is_some();
    assert!(hint(&harness));
    harness.run_steps(300);
    assert!(!hint(&harness));

    // Drawing and shortcuts work as ever.
    stroke(&mut harness, (4, 4), (8, 4));
    assert!(app(&harness).document().is_modified());
    press(&mut harness, Modifiers::NONE, Key::E);
    assert_eq!(app(&harness).tool(), Tool::Eraser);
    press(&mut harness, Modifiers::NONE, Key::Escape);
    assert_eq!(hidden(&harness), visible);
    assert_eq!(app(&harness).sprite_rect(), before);

    // Escape is for what is going on first.
    press(&mut harness, Modifiers::COMMAND, Key::F);
    let start = at(&harness, 4, 4);
    right_click(&mut harness, start);
    harness.get_by_label("Show Everything Again");
    press(&mut harness, Modifiers::NONE, Key::Escape);
    assert!(app(&harness).shows_only_canvas() && harness.query_by_label("Show Everything Again").is_none());
    right_click(&mut harness, start);
    entry(&mut harness, "Show Everything Again");
    assert!(!app(&harness).shows_only_canvas());

    // What is about something hidden shows it.
    press(&mut harness, Modifiers::COMMAND, Key::F);
    press(&mut harness, Modifiers::NONE, Key::F2);
    assert!(!app(&harness).shows_only_canvas());
    press(&mut harness, Modifiers::NONE, Key::Escape);
    press(&mut harness, Modifiers::COMMAND, Key::F);
    press(&mut harness, Modifiers::COMMAND, Key::T);
    assert!(section(&harness, "Timeline").is_some());
}

#[test]
fn showing_only_the_preview() {
    let mut harness = harness();
    for x in [2, 4] {
        press(&mut harness, Modifiers::ALT, Key::B);
        stroke(&mut harness, (x, 2), (x, 20));
    }
    let shown = |harness: &Harness<'_, Option<App>>| {
        (app(harness).document().active_frame(), app(harness).preview_frame())
    };
    let before = app(&harness).preview_rect().unwrap();
    press(&mut harness, Modifiers::NONE, Key::F8);
    assert!(app(&harness).shows_only_preview());
    for label in ["File", "Pencil", "Layer 1", "Zoom In", "Play preview"] {
        assert!(harness.query_by_label(label).is_none(), "{label}");
    }
    let rect = app(&harness).preview_rect().unwrap();
    let screen = harness.ctx.content_rect();
    assert!(screen.contains_rect(rect) && rect.height() > 0.7 * screen.height());
    // It has nothing on top, not even next to the pointer.
    let place = rect.min + Vec2::new(4.5, 10.5) * rect.width() / 32.0;
    harness.event(Event::PointerMoved(place + Vec2::new(3.0, 6.0)));
    harness.run();
    let red = app(&harness).primary();
    assert_eq!(colors_at(&mut harness, &[place])[0], red[..3]);

    // Going through the frames, zooming and playing work. Nothing else does.
    press(&mut harness, Modifiers::NONE, Key::ArrowLeft);
    assert_eq!(shown(&harness), (1, 1));
    press(&mut harness, Modifiers::COMMAND, Key::Minus);
    assert!(app(&harness).preview_rect().unwrap().width() < rect.width());
    press(&mut harness, Modifiers::COMMAND, Key::Num0);
    assert_eq!(app(&harness).preview_rect().unwrap(), rect);
    press(&mut harness, Modifiers::NONE, Key::Delete);
    press(&mut harness, Modifiers::NONE, Key::E);
    assert_eq!(app(&harness).tool(), Tool::Pencil);
    assert_eq!(app(&harness).document().sprite().color_at(1, 2, 10), Some(red));
    harness.key_press(Key::Enter);
    let mut seen = Vec::new();
    for _ in 0..40 {
        harness.step();
        assert_eq!(shown(&harness).0, 1);
        seen.push(shown(&harness).1);
    }
    assert!((0..3).all(|frame| seen.contains(&frame)));
    harness.key_press(Key::Enter);
    harness.run();
    assert_eq!(shown(&harness), (1, 1));

    // Dragging looks elsewhere. A click goes back to how everything was.
    button(&mut harness, place, true);
    harness.event(Event::PointerMoved(place + Vec2::new(40.0, 0.0)));
    harness.run();
    button(&mut harness, place + Vec2::new(40.0, 0.0), false);
    assert_eq!(app(&harness).preview_rect().unwrap().min, rect.min + Vec2::new(40.0, 0.0));
    button(&mut harness, place, true);
    button(&mut harness, place, false);
    assert!(!app(&harness).shows_only_preview());
    assert_eq!(app(&harness).preview_rect().unwrap(), before);
    harness.get_by_label("Layer 1");
    for key in [Key::Escape, Key::F8] {
        press(&mut harness, Modifiers::NONE, Key::F8);
        assert!(app(&harness).shows_only_preview());
        press(&mut harness, Modifiers::NONE, key);
        assert!(!app(&harness).shows_only_preview());
    }

    // Pixels have their shape there, too.
    use_wide_pixels(&mut harness);
    press(&mut harness, Modifiers::NONE, Key::F8);
    let rect = app(&harness).preview_rect().unwrap();
    assert_eq!(rect.width(), 2.0 * rect.height());
    let place = |x: f32| rect.min + Vec2::new(x, 10.5) * rect.size() / 32.0;
    let colors = colors_at(&mut harness, &[place(2.1), place(2.9), place(1.9), place(3.1)]);
    assert_eq!(colors.iter().map(|color| *color == red[..3]).collect::<Vec<_>>(), [true, true, false, false]);
    press(&mut harness, Modifiers::NONE, Key::Escape);

    // What plays on the canvas goes on.
    harness.key_press(Key::Enter);
    harness.step();
    harness.key_press(Key::F8);
    harness.step();
    harness.step();
    assert!(app(&harness).shows_only_preview() && app(&harness).preview_is_playing());
    harness.key_press(Key::Escape);
    harness.step();
    harness.step();
    assert!(app(&harness).is_playing() && !app(&harness).preview_is_playing());
}

#[test]
fn scripts_ask_for_a_point() {
    let mut harness = harness();
    stroke(&mut harness, (1, 1), (1, 1));
    let before = app(&harness).document().sprite().clone();
    let ask = |harness: &mut Harness<'_, Option<App>>| {
        let source = "last = nil
            app.editor:askPoint{ title='Pick a corner', point=Point(4, 4), decorate={ rulers=true, dimmed=true },
              onclick=function(ev) print('clicked ' .. ev.point.x .. ' ' .. ev.point.y .. ' ' .. last) end,
              onchange=function(ev) last = ev.point.x end,
              oncancel=function(ev) print('cancelled ' .. tostring(ev.point)) end }";
        harness.state_mut().as_mut().unwrap().run_lua(source);
        harness.run();
        harness.get_by_label("Pick a corner. Esc cancels");
    };
    ask(&mut harness);
    stroke(&mut harness, (7, 9), (10, 12));
    harness.run();
    harness.get_by_label("clicked 10 12 10");
    assert!(harness.query_by_label("Pick a corner. Esc cancels").is_none());
    ask(&mut harness);
    press(&mut harness, Modifiers::NONE, Key::Escape);
    harness.run();
    harness.get_by_label("cancelled nil");
    assert!(harness.query_by_label("Pick a corner. Esc cancels").is_none());
    // None of that has drawn anything, but the next stroke does.
    assert_eq!(*app(&harness).document().sprite(), before);
    stroke(&mut harness, (3, 30), (3, 30));
    assert_ne!(*app(&harness).document().sprite(), before);
}

#[test]
fn scripts_hear_of_what_the_user_does() {
    let mut harness = harness();
    stroke(&mut harness, (1, 1), (1, 1));
    let source = "app.sprite.events:on('change', function(ev) print(ev.fromUndo and 'undone' or 'drawn') end)
        app.events:on('beforecommand', function(ev) if ev.name == 'Redo' then print('no') ev.stopPropagation() end end)
        app.events:on('aftercommand', function(ev) print('did ' .. ev.name) end)";
    harness.state_mut().as_mut().unwrap().run_lua(source);
    harness.run();
    stroke(&mut harness, (3, 30), (9, 30));
    harness.run();
    // One stroke is one change.
    assert_eq!(harness.get_all_by_label("drawn").count(), 1);
    press(&mut harness, Modifiers::COMMAND, Key::Z);
    harness.run();
    harness.get_by_label("undone");
    harness.get_by_label("did Undo");
    assert_eq!(app(&harness).document().active_cel().get(3, 30), Some(TRANSPARENT));
    press(&mut harness, Modifiers::COMMAND | Modifiers::SHIFT, Key::Z);
    harness.run();
    harness.get_by_label("no");
    assert!(harness.query_by_label("did Redo").is_none());
    assert_eq!(app(&harness).document().active_cel().get(3, 30), Some(TRANSPARENT));
}

/// Writes an extension as a file.
fn extension(folder: &Folder, name: &str, package: &str, files: &[(&str, &[u8])]) -> std::path::PathBuf {
    let all: Vec<_> = files.iter().copied().chain([("package.json", package.as_bytes())]).collect();
    let path = folder.0.join(name);
    std::fs::write(&path, sqb_core::write_zip(&all)).unwrap();
    path
}

#[test]
fn extensions_are_installed_turned_off_and_removed() {
    let folder = Folder::new("extensions-window");
    let installed = folder.0.join("extensions");
    let package = |version: &str| {
        format!(
            r#"{{ "name": "dusk", "displayName": "Dusk Tools", "version": "{version}", "author": {{ "name": "Ada" }}, "description": "For evenings.",
            "contributes": {{ "scripts": "./main.lua", "palettes": [{{ "id": "Dusk", "path": "./dusk.gpl" }}, {{ "id": "Dawn", "path": "./dawn.gpl" }}] }} }}"#
        )
    };
    let files: &[(&str, &[u8])] = &[("main.lua", b""), ("dusk.gpl", b""), ("dawn.gpl", b"")];
    let old = extension(&folder, "old.aseprite-extension", &package("1.9"), files);
    let new = extension(&folder, "new.zip", &package("1.10"), files);
    let broken = folder.0.join("broken.aseprite-extension");
    std::fs::write(&broken, "PK").unwrap();

    let mut harness = harness();
    let save = |harness: &mut Harness<'_, Option<App>>, name: &str| {
        if let Some(folder) = std::env::var_os("SQB_SCREENSHOTS") {
            harness.render().unwrap().save(std::path::Path::new(&folder).join(name)).unwrap();
        }
    };
    harness.state_mut().as_mut().unwrap().use_extensions(installed.clone());
    drop_files(&mut harness, std::slice::from_ref(&old));
    harness.get_by_label("Install Dusk Tools 1.9?");
    harness.get_by_label("Palettes: Dusk, Dawn");
    save(&mut harness, "extension-install.png");
    click(&mut harness, "Cancel");
    assert!(!installed.exists());
    harness.get_by_label_contains("None are installed");
    // Any zip file is one here. Broken ones are skipped.
    drop_files(&mut harness, &[broken, old.clone()]);
    click(&mut harness, "Install");
    harness.get_by_label_contains("Could not install broken.aseprite-extension");
    harness.get_by_label("By Ada");
    assert!(installed.join("dusk/main.lua").exists());
    drop_files(&mut harness, &[new]);
    harness.get_by_label("Version 1.9 is installed, and this is 1.10.");
    click(&mut harness, "Update");
    harness.get_by_label("Dusk Tools 1.10");
    save(&mut harness, "extensions.png");
    drop_files(&mut harness, &[old]);
    harness.get_by_label("Go back to an older version of Dusk Tools?");
    click(&mut harness, "Cancel");

    let used = |harness: &Harness<'_, Option<App>>| {
        harness.get_by_role_and_label(Role::CheckBox, "Use Dusk Tools").accesskit_node().toggled() == Some(Toggled::True)
    };
    assert!(used(&harness));
    click(&mut harness, "Use Dusk Tools");
    assert!(!used(&harness));
    click(&mut harness, "Done");
    menu(&mut harness, "File", "Scripts");
    entry(&mut harness, "Extensions…");
    assert!(!used(&harness));
    if std::env::var_os("SQB_SCREENSHOTS").is_some() {
        click(&mut harness, "Done");
        menu(&mut harness, "View", "Light Mode");
        menu(&mut harness, "File", "Scripts");
        save(&mut harness, "extensions-menu.png");
        entry(&mut harness, "Extensions…");
        click(&mut harness, "Dusk Tools 1.10");
        save(&mut harness, "extensions-light.png");
        click(&mut harness, "Dusk Tools 1.10");
    }

    click(&mut harness, "Dusk Tools 1.10");
    click(&mut harness, "Remove…");
    click(&mut harness, "Cancel");
    assert!(installed.join("dusk").exists());
    click(&mut harness, "Remove…");
    click(&mut harness, "Remove");
    harness.get_by_label_contains("None are installed");
    assert!(!installed.join("dusk").exists());
}

#[test]
fn extensions_bring_palettes_patterns_and_shortcuts() {
    let folder = Folder::new("extension-parts");
    let package = r#"{ "name": "dusk", "displayName": "Dusk Tools", "contributes": {
        "palettes": [{ "id": "Late Dusk", "path": "./dusk.hex" }, { "id": "Lost", "path": "./lost.hex" }],
        "ditheringMatrices": [{ "id": "dusk-dots", "name": "Dusk Dots", "path": "./dots.png" }],
        "keys": [{ "id": "dusk", "path": "./dusk.xml" }] } }"#;
    let gray = |value: u8| [value, value, value, 255];
    let dots = sqb_core::Image::from_pixels(2, 1, vec![gray(0), gray(200)]);
    let shortcuts = br#"<keyboard><commands><key command="InvertMask" shortcut="Alt+J"/></commands><tools><key tool="spray" shortcut="B"/></tools></keyboard>"#;
    let files: &[(&str, &[u8])] = &[("dusk.hex", b"102030\nff8040\n"), ("dots.png", &sqb_core::encode_png(&dots).unwrap()), ("dusk.xml", shortcuts)];
    let file = extension(&folder, "dusk.aseprite-extension", package, files);
    let mut harness = harness();
    harness.state_mut().as_mut().unwrap().use_extensions(folder.0.join("extensions"));
    drop_files(&mut harness, &[file]);
    click(&mut harness, "Install");
    // One of the palettes is not there.
    harness.get_by_label_contains("Lost: ");
    click(&mut harness, "Done");

    let save = |harness: &mut Harness<'_, Option<App>>, name: &str| {
        if let Some(folder) = std::env::var_os("SQB_SCREENSHOTS") {
            harness.render().unwrap().save(std::path::Path::new(&folder).join(name)).unwrap();
        }
    };
    menu(&mut harness, "Palette", "Palette Presets");
    save(&mut harness, "extension-palettes.png");
    click(&mut harness, "Late Dusk palette");
    click(&mut harness, "Use Palette");
    assert_eq!(palette(&harness), [[0x10, 0x20, 0x30, 0xff], [0xff, 0x80, 0x40, 0xff]]);
    menu(&mut harness, "Palette", "Palette Presets");
    click(&mut harness, "PICO-8 palette");
    click(&mut harness, "Use Palette");
    assert_eq!(palette(&harness), preset("PICO-8"));

    stroke(&mut harness, (3, 3), (9, 9));
    press(&mut harness, Modifiers::NONE, Key::B);
    assert_eq!(app(&harness).tool(), Tool::Spray);
    menu(&mut harness, "Sprite", "Convert to Indexed");
    click(&mut harness, "Add missing colors to the palette");
    click(&mut harness, "Pattern");
    assert!(harness.query_by_label("Dusk Dots, 2 × 1").is_none());
    click(&mut harness, "Dusk Dots");
    harness.get_by_label("Dusk Dots, 2 × 1");
    save(&mut harness, "extension-patterns.png");
    click(&mut harness, "Cancel");

    // Without it, everything is as before.
    menu(&mut harness, "File", "Scripts");
    entry(&mut harness, "Extensions…");
    click(&mut harness, "Use Dusk Tools");
    click(&mut harness, "Done");
    press(&mut harness, Modifiers::NONE, Key::B);
    assert_eq!(app(&harness).tool(), Tool::Pencil);
    menu(&mut harness, "Palette", "Palette Presets");
    assert!(harness.query_by_label("Late Dusk palette").is_none());
}

#[test]
fn themes_of_extensions_are_chosen_like_light_mode() {
    let folder = Folder::new("extension-themes");
    let package = r#"{ "name": "dusk", "contributes": { "themes": [{ "id": "dusk", "path": "." }, { "id": "Paper", "path": "./paper" }] } }"#;
    let dusk = br##"<theme><colors><color id="text" value="#f0e0ff"/><color id="face" value="#2a2140"/><color id="workspace" value="#181028"/>
        <color id="editor_face" value="#3a2f58"/><color id="selected" value="#ff8a50"/><color id="selected_text" value="#201020"/></colors></theme>"##;
    let paper = br##"<theme><colors><color id="text" value="#302010"/><color id="face" value="#f4ecd8"/><color id="workspace" value="#d8ccb0"/>
        <color id="editor_face" value="#c0b490"/><color id="selected" value="#a04020"/></colors></theme>"##;
    let file = extension(&folder, "dusk.aseprite-extension", package, &[("theme.xml", dusk), ("paper/theme.xml", paper)]);
    let mut harness = harness();
    let save = |harness: &mut Harness<'_, Option<App>>, name: &str| {
        if let Some(folder) = std::env::var_os("SQB_SCREENSHOTS") {
            harness.render().unwrap().save(std::path::Path::new(&folder).join(name)).unwrap();
        }
    };
    let panel = |harness: &Harness<'_, Option<App>>| harness.ctx.global_style().visuals.panel_fill;
    let dark = panel(&harness);
    harness.state_mut().as_mut().unwrap().use_extensions(folder.0.join("extensions"));
    drop_files(&mut harness, &[file]);
    click(&mut harness, "Install");
    click(&mut harness, "Done");
    assert_eq!(panel(&harness), dark);

    menu(&mut harness, "View", "Theme");
    save(&mut harness, "theme-menu.png");
    click(&mut harness, "dusk");
    assert_eq!(panel(&harness), Color32::from_rgb(0x2a, 0x21, 0x40));
    save(&mut harness, "theme-dusk.png");
    menu(&mut harness, "View", "Theme");
    click(&mut harness, "Paper");
    assert_eq!(panel(&harness), Color32::from_rgb(0xf4, 0xec, 0xd8));
    menu(&mut harness, "File", "Settings…");
    save(&mut harness, "theme-paper.png");
    press(&mut harness, Modifiers::NONE, Key::Escape);
    // It is remembered, along with the mode below it.
    let mut storage = Memory::default();
    eframe::App::save(harness.state_mut().as_mut().unwrap(), &mut storage);
    let mut next = self::harness();
    next.state_mut().as_mut().unwrap().restore(&storage);
    next.run();
    assert_eq!(panel(&next), dark);
    next.state_mut().as_mut().unwrap().use_extensions(folder.0.join("extensions"));
    next.run();
    assert_eq!(panel(&next), Color32::from_rgb(0xf4, 0xec, 0xd8));

    // Without the extension there is only light and dark.
    menu(&mut harness, "File", "Scripts");
    entry(&mut harness, "Extensions…");
    click(&mut harness, "Use dusk");
    click(&mut harness, "Done");
    assert_eq!(panel(&harness), dark);
    menu(&mut harness, "View", "Light Mode");
    assert_ne!(panel(&harness), dark);
}

#[test]
fn scripts_of_extensions_add_commands_to_menus() {
    let folder = Folder::new("extension-scripts");
    let installed = folder.0.join("extensions");
    let package = |version: &str| {
        format!(
            r#"{{ "name": "dusk", "displayName": "Dusk Tools", "version": "{version}",
            "contributes": {{ "scripts": "./main.lua", "keys": [{{ "id": "dusk", "path": "./dusk.xml" }}] }} }}"#
        )
    };
    let script = b"function init(plugin)
          local on = false
          plugin.preferences.starts = (plugin.preferences.starts or 0) + 1
          plugin:newMenuGroup{ id='dusk', title='Dusk', group='sprite_properties' }
          plugin:newCommand{ id='DuskFrames', title='Three More Frames', group='dusk',
            onclick=function() for i = 1, 3 do app.sprite:newEmptyFrame() end end,
            onenabled=function() return app.sprite ~= nil and #app.sprite.frames < 4 end }
          plugin:newMenuSeparator{ group='dusk' }
          plugin:newCommand{ id='DuskSwitch', title='Evening Mode', group='dusk', onclick=function() on = not on end, onchecked=function() return on end }
          plugin:newCommand{ id='DuskLayer', title='Name the Layer', group='layer_popup_properties', onclick=function() app.layer.name = 'Evening' end }
          for i = 1, 5 do plugin:newCommand{ id='Dusk' .. i, title='Dusk Filter ' .. i, group='edit_fx', onclick=print } end
          plugin:newCommand{ id='DuskView', title='Dusk View', group='view_controls', onclick=print }
        end";
    let shortcuts = br#"<keyboard><commands><key command="DuskLayer" shortcut="Alt+J"/></commands></keyboard>"#;
    let one = extension(&folder, "dusk-1.aseprite-extension", &package("1"), &[("main.lua", script), ("dusk.xml", shortcuts)]);
    let two = extension(&folder, "dusk-2.aseprite-extension", &package("2"), &[("main.lua", script), ("dusk.xml", shortcuts)]);
    let bad = extension(&folder, "bad.aseprite-extension", r#"{ "name": "bad", "contributes": { "scripts": "./main.lua" } }"#, &[("main.lua", b"function init() error('no') end")]);
    let mut harness = harness();
    let save = |harness: &mut Harness<'_, Option<App>>, name: &str| {
        if let Some(folder) = std::env::var_os("SQB_SCREENSHOTS") {
            harness.render().unwrap().save(std::path::Path::new(&folder).join(name)).unwrap();
        }
    };
    harness.state_mut().as_mut().unwrap().use_extensions(installed.clone());
    // The one that is there at the start is nothing to work on yet.
    stroke(&mut harness, (4, 6), (4, 6));
    drop_files(&mut harness, &[bad]);
    click(&mut harness, "Install");
    drop_files(&mut harness, &[one]);
    click(&mut harness, "Install");
    click(&mut harness, "Done");
    // The other one works in spite of the first.
    harness.get_by_label_contains("main.lua:1: no");
    press(&mut harness, Modifiers::ALT, Key::J);
    assert!(harness.query_all_by_label_contains("Evening").next().is_some());

    menu(&mut harness, "Sprite", "Dusk");
    save(&mut harness, "extension-commands.png");
    click(&mut harness, "Three More Frames");
    harness.get_by_label("Frame 4 of 4");
    // The script says that this is enough.
    std::thread::sleep(std::time::Duration::from_millis(250));
    harness.run();
    menu(&mut harness, "Sprite", "Dusk");
    assert!(harness.get_by_label("Three More Frames").accesskit_node().is_disabled());
    click(&mut harness, "Evening Mode");
    menu(&mut harness, "Sprite", "Dusk");
    assert_eq!(harness.get_by_label("Evening Mode").accesskit_node().toggled(), Some(Toggled::True));
    press(&mut harness, Modifiers::NONE, Key::Escape);
    // Many have a menu of their own.
    menu(&mut harness, "Effects", "Extensions");
    harness.get_by_label("Dusk Filter 5");
    save(&mut harness, "extension-effects.png");
    press(&mut harness, Modifiers::NONE, Key::Escape);
    menu(&mut harness, "Layer", "Name the Layer");

    // Another version finds what the one before has remembered.
    drop_files(&mut harness, &[two]);
    click(&mut harness, "Update");
    click(&mut harness, "Done");
    eframe::App::on_exit(harness.state_mut().as_mut().unwrap());
    assert_eq!(std::fs::read_to_string(installed.join("dusk/__pref.lua")).unwrap(), "return {starts=2}\n");
}

#[test]
fn scripts_print_to_the_console() {
    let mut harness = harness();
    let save = |harness: &mut Harness<'_, Option<App>>, name: &str| {
        if let Some(folder) = std::env::var_os("SQB_SCREENSHOTS") {
            harness.render().unwrap().save(std::path::Path::new(&folder).join(name)).unwrap();
        }
    };
    let run = |harness: &mut Harness<'_, Option<App>>, source: &str| {
        harness.state_mut().as_mut().unwrap().run_lua(source);
        harness.run();
    };
    run(&mut harness, "x = 1");
    assert!(harness.query_by_label("Clear Console").is_none());
    run(&mut harness, "for i = 1, 100000 do print('line ' .. i) end");
    for _ in 0..200 {
        harness.step();
    }
    // It shows the end, and nothing is in the way of anything else.
    harness.get_by_label("line 100000");
    assert!(harness.query_by_label("line 99000").is_none());
    stroke(&mut harness, (3, 30), (3, 30));
    assert_ne!(app(&harness).document().active_cel().get(3, 30), Some(TRANSPARENT));
    click(&mut harness, "Clear Console");
    assert!(harness.query_by_label("line 100000").is_none());

    // Errors go there too.
    click(&mut harness, "Close Console");
    assert!(harness.query_by_label("Clear Console").is_none());
    run(&mut harness, "print('before')\nlocal a\nprint(a.b)");
    harness.get_by_label("before");
    harness.get_by_label("script:3: attempt to index a nil value (local 'a')");

    // A line of Lua, and the one before again.
    harness.get_by_role_and_label(Role::TextInput, "Run a line of Lua").click();
    harness.run();
    for (key, text) in [(None, "app.sprite.width * 2"), (Some(Key::ArrowUp), " + 1")] {
        if let Some(key) = key {
            press(&mut harness, Modifiers::NONE, key);
            press(&mut harness, Modifiers::NONE, Key::End);
        }
        harness.event(Event::Text(text.into()));
        harness.run();
        press(&mut harness, Modifiers::NONE, Key::Enter);
    }
    harness.get_by_label("> app.sprite.width * 2");
    harness.get_by_label("64");
    harness.get_by_label("65");
    save(&mut harness, "console.png");
    click(&mut harness, "Copy Console");
    click(&mut harness, "Close Console");
    menu(&mut harness, "File", "Scripts");
    save(&mut harness, "scripts-menu.png");
    entry(&mut harness, "Console");
    harness.get_by_label("Clear Console");
    click(&mut harness, "Close Console");

    // The command search takes Lua as well.
    menu(&mut harness, "Help", "Run Command");
    harness.event(Event::Text("@app.activeLayer.name".into()));
    harness.run();
    harness.get_by_label("app.activeLayer.name");
    save(&mut harness, "search-lua.png");
    press(&mut harness, Modifiers::NONE, Key::Enter);
    assert!(harness.query_by_label("Find a command").is_none());
    harness.get_by_label("Clear Console");
    if std::env::var_os("SQB_SCREENSHOTS").is_some() {
        menu(&mut harness, "View", "Light Mode");
        save(&mut harness, "console-light.png");
    }
}

#[test]
fn scripts_stop_for_the_debugger() {
    let folder = std::env::temp_dir().join(format!("sqb-debugger-window-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(&folder).unwrap();
    let text = "-- Draws a line of dots.\nlocal colors = { Color(255, 0, 0), Color(0, 0, 255), name = \"two\" }\n\nlocal function dot(image, index)\n  local x = index * 2\n  local color = colors[index % 2 + 1]\n  image:drawPixel(x, 4, color)\n  return x\nend\n\nlocal sprite, last = app.sprite, 0\nfor index = 1, 9 do\n  last = dot(app.image, index)\nend\nprint(last)\n";
    std::fs::write(folder.join("dots.lua"), text).unwrap();
    std::fs::write(folder.join("other.lua"), "error('This one fails')").unwrap();
    let mut harness = harness();
    let save = |harness: &mut Harness<'_, Option<App>>, name: &str| {
        if let Some(folder) = std::env::var_os("SQB_SCREENSHOTS") {
            harness.render().unwrap().save(std::path::Path::new(&folder).join(name)).unwrap();
        }
    };
    let run = |harness: &mut Harness<'_, Option<App>>, name: &str| {
        harness.state_mut().as_mut().unwrap().run_script_file(&folder.join(name));
        harness.run();
    };
    // So that the image of the cel is as large as the sprite.
    stroke(&mut harness, (0, 0), (31, 31));
    harness.state_mut().as_mut().unwrap().use_scripts(folder.clone());
    menu(&mut harness, "File", "Scripts");
    save(&mut harness, "debugger-menu.png");
    entry(&mut harness, "Debugger");
    harness.get_by_label("The next script stops at its first line.");
    run(&mut harness, "dots.lua");
    harness.get_by_label("Stopped at dots.lua:2");
    harness.get_by_label_contains("Stopped here: local colors");

    // A breakpoint, and the sprite can be drawn on meanwhile.
    click(&mut harness, "Breakpoint at line 7");
    click(&mut harness, "Continue");
    harness.get_by_label("Stopped at a breakpoint, dots.lua:7");
    harness.get_by_label("Stopped here: image:drawPixel(x, 4, color)");
    harness.get_by_label("x = 2");
    harness.get_by_label("color = Color{ r=0, g=0, b=255, a=255 }");
    let steps = app(&harness).document().step_count();
    stroke(&mut harness, (9, 1), (9, 1));
    assert_eq!(app(&harness).document().step_count(), steps + 1);
    click(&mut harness, "colors = table, 3 entries");
    harness.get_by_label("name = \"two\"");
    harness.get_by_role_and_label(Role::TextInput, "Evaluate Lua").click();
    harness.run();
    for text in ["x, index", "x = 20"] {
        harness.event(Event::Text(text.into()));
        harness.run();
        press(&mut harness, Modifiers::NONE, Key::Enter);
    }
    harness.get_by_label("2\t1");
    harness.get_by_label("x = 20");
    save(&mut harness, "debugger.png");
    click(&mut harness, "main chunk dots.lua:13");
    harness.get_by_label("Stopped here: last = dot(app.image, index)");
    harness.get_by_label("last = 0");
    save(&mut harness, "debugger-caller.png");
    click(&mut harness, "Step Out");
    harness.get_by_label("Stopped at dots.lua:12");
    assert_ne!(app(&harness).document().active_cel().get(20, 4), Some(TRANSPARENT));
    harness.get_by_label("last = 20");
    click(&mut harness, "Breakpoint at line 7");
    click(&mut harness, "Continue");
    harness.get_by_label("18");
    click(&mut harness, "Close Console");
    harness.get_by_label("The next script stops at its first line.");

    // An error, whose place stays until that is looked at.
    run(&mut harness, "other.lua");
    click(&mut harness, "Continue");
    harness.get_by_label("Error: other.lua:1: This one fails");
    click(&mut harness, "Close Console");
    save(&mut harness, "debugger-error.png");
    if std::env::var_os("SQB_SCREENSHOTS").is_some() {
        menu(&mut harness, "View", "Light Mode");
        save(&mut harness, "debugger-error-light.png");
        menu(&mut harness, "View", "Light Mode");
    }
    click(&mut harness, "Continue");

    // One that takes long.
    harness.state_mut().as_mut().unwrap().run_lua("while true do local x = 1 end");
    harness.run();
    harness.get_by_label("Continue").click();
    for _ in 0..5 {
        harness.step();
    }
    save(&mut harness, "debugger-running.png");
    // The window has one as well, but that is behind the dialog.
    harness.get_all_by_label("Pause").last().unwrap().click();
    harness.run();
    harness.get_by_label("Paused at script:1");
    click(&mut harness, "Stop Script");
    click(&mut harness, "Close Console");

    // While one waits for a dialog of its own, the functions of that can stop too.
    harness.state_mut().as_mut().unwrap().run_lua("local d = Dialog('Mine')\nd:button{ text='Press', onclick=function()\n  d:close()\nend }\nd:show()\nprint('closed')");
    harness.run();
    click(&mut harness, "Breakpoint at line 3");
    click(&mut harness, "Continue");
    click(&mut harness, "Press");
    harness.get_by_label("Stopped at a breakpoint, script:3");
    if std::env::var_os("SQB_SCREENSHOTS").is_some() {
        menu(&mut harness, "View", "Light Mode");
        save(&mut harness, "debugger-light.png");
    }
    click(&mut harness, "Close Debugger");
    harness.get_by_label("closed");
    assert!(harness.query_by_label("Evaluate Lua").is_none() && harness.query_by_label("Press").is_none());
    std::fs::remove_dir_all(&folder).unwrap();
}

#[test]
fn full_screen_from_the_menu() {
    let mut harness = harness();
    harness.get_by_label("View").click();
    harness.run();
    harness.get_by_label("Full Screen").click();
    harness.run();
    harness.get_by_role_and_label(Role::CheckBox, "Full Screen").click();
    harness.step();
    let commands = &harness.output().viewport_output[&ViewportId::ROOT].commands;
    assert!(commands.contains(&ViewportCommand::Fullscreen(true)), "{commands:?}");
}

#[test]
fn screenshots_of_the_window() {
    let mut harness = harness();
    let expected = harness.render().unwrap();
    menu(&mut harness, "File", "Screenshot");
    harness.get_by_label("Copy Screenshot").click();
    let mut copied = None;
    for _ in 0..8 {
        harness.step();
        for command in &harness.output().platform_output.commands {
            if let OutputCommand::CopyImage(image) = command {
                copied = Some(image.clone());
            }
        }
    }
    let copied = copied.expect("nothing was copied");
    assert_eq!(copied.resolution(), [1240, 800]);
    // The menu is not on it. The pointer may be over something, but not here.
    for (x, y) in [(60, 250), (150, 300), (180, 420), (620, 400)] {
        assert_eq!(copied[(x, y)].to_array(), expected.get_pixel(x as u32, y as u32).0, "{x} {y}");
    }
    assert_eq!(tabs(&harness), ["Untitled.aseprite"]);

    menu(&mut harness, "File", "Screenshot");
    if let Some(folder) = std::env::var_os("SQB_SCREENSHOTS") {
        harness.render().unwrap().save(std::path::Path::new(&folder).join("screenshot-menu.png")).unwrap();
    }
    entry(&mut harness, "Open Screenshot as Sprite");
    // It takes the place of the empty sprite.
    assert_eq!(tabs(&harness), ["Screenshot.aseprite"]);
    let doc = app(&harness).document();
    assert_eq!((doc.sprite().width(), doc.sprite().height()), (1240, 800));
    assert!(doc.active_cel().pixels().iter().all(|pixel| pixel[3] == 255));
    assert!(doc.is_modified());
}

#[test]
fn thin_lines_stay_when_zoomed_out() {
    let mut harness = harness();
    new_sprite(&mut harness, "128");
    // Between the pixels that would be left of a quarter of the size.
    stroke(&mut harness, (5, 8), (5, 40));
    while app(&harness).sprite_rect().width() > 32.0 {
        press(&mut harness, Modifiers::COMMAND, Key::Minus);
    }
    let away = app(&harness).sprite_rect().max + Vec2::splat(60.0);
    let look = |harness: &mut Harness<'_, Option<App>>| {
        harness.event(Event::PointerMoved(away));
        harness.run();
        let corner = app(harness).sprite_rect().min;
        let places: Vec<_> = (0..8).map(|x| corner + Vec2::new(x as f32 + 0.5, 6.5)).collect();
        colors_at(harness, &places)
    };
    let toggle = |harness: &mut Harness<'_, Option<App>>| {
        menu(harness, "View", "Show on Canvas");
        click(harness, "Smooth When Zoomed Out");
        press(harness, Modifiers::NONE, Key::Escape);
    };
    let smooth = look(&mut harness);
    assert_eq!(smooth.iter().filter(|color| **color != smooth[0]).count(), 1, "{smooth:?}");
    toggle(&mut harness);
    let sharp = look(&mut harness);
    assert!(sharp.iter().all(|color| *color == smooth[0]), "{sharp:?}");
    toggle(&mut harness);
    assert_eq!(look(&mut harness), smooth);

    // What is drawn at that size shows in the same way as after starting over.
    stroke(&mut harness, (18, 20), (18, 30));
    let drawn = look(&mut harness);
    assert_ne!(drawn, smooth);
    toggle(&mut harness);
    toggle(&mut harness);
    assert_eq!(look(&mut harness), drawn);
}

#[test]
fn round_brushes_and_fill_settings() {
    let mut harness = harness();
    let painted = |harness: &Harness<'_, Option<App>>| {
        let cel = app(harness).document().active_cel();
        cel.pixels().iter().filter(|p| p[3] != 0).count()
    };
    click(&mut harness, "Round brush");
    for _ in 0..4 {
        press(&mut harness, Modifiers::NONE, Key::CloseBracket);
    }
    stroke(&mut harness, (8, 8), (8, 8));
    assert_eq!(painted(&harness), 21);
    for _ in 0..80 {
        press(&mut harness, Modifiers::NONE, Key::CloseBracket);
    }
    let field = harness.get_by_role_and_label(Role::SpinButton, "Size");
    assert_eq!(field.value().as_deref(), Some("64 px"));

    // Two pixels that touch at a corner, and another one far away.
    press(&mut harness, Modifiers::COMMAND, Key::Z);
    for _ in 0..70 {
        press(&mut harness, Modifiers::NONE, Key::OpenBracket);
    }
    for (x, y) in [(4, 4), (5, 5), (20, 20)] {
        stroke(&mut harness, (x, y), (x, y));
    }
    press(&mut harness, Modifiers::NONE, Key::X);
    press(&mut harness, Modifiers::NONE, Key::G);
    let filled = |harness: &mut Harness<'_, Option<App>>| {
        stroke(harness, (4, 4), (4, 4));
        let color = app(harness).primary();
        let cel = app(harness).document().active_cel();
        let count = cel.pixels().iter().filter(|p| **p == color).count();
        press(harness, Modifiers::COMMAND, Key::Z);
        count
    };
    assert_eq!(filled(&mut harness), 1);
    click(&mut harness, "More fill settings");
    click(&mut harness, "Go through corners");
    press(&mut harness, Modifiers::NONE, Key::Escape);
    assert_eq!(filled(&mut harness), 2);
    click(&mut harness, "Connected");
    assert_eq!(filled(&mut harness), 3);
    // An empty layer is empty all over, unless the one below counts.
    click(&mut harness, "New layer");
    assert_eq!(filled(&mut harness), 32 * 32);
    click(&mut harness, "More fill settings");
    click(&mut harness, "Look at all layers");
    press(&mut harness, Modifiers::NONE, Key::Escape);
    assert_eq!(filled(&mut harness), 3);
}

#[test]
fn nudging_inverting_and_flipping() {
    let mut harness = harness();
    stroke(&mut harness, (4, 4), (6, 4));
    press(&mut harness, Modifiers::NONE, Key::M);
    stroke(&mut harness, (4, 4), (7, 5));
    press(&mut harness, Modifiers::NONE, Key::ArrowRight);
    press(&mut harness, Modifiers::NONE, Key::ArrowRight);
    press(&mut harness, Modifiers::SHIFT, Key::ArrowDown);
    assert_eq!(selected(&harness), Some(((6, 12), (9, 13), 8)));
    let row = |harness: &Harness<'_, Option<App>>, y| -> Vec<i32> {
        let cel = app(harness).document().active_cel();
        (0..32).filter(|x| cel.get(*x, y).unwrap()[3] != 0).collect()
    };
    assert_eq!(row(&harness, 12), [6, 7, 8]);
    press(&mut harness, Modifiers::SHIFT, Key::H);
    assert_eq!(row(&harness, 12), [7, 8, 9]);
    press(&mut harness, Modifiers::COMMAND, Key::Z);
    press(&mut harness, Modifiers::COMMAND, Key::Z);
    assert_eq!(row(&harness, 4), [6, 7, 8]);
    press(&mut harness, Modifiers::COMMAND | Modifiers::SHIFT, Key::I);
    assert_eq!(selected(&harness).unwrap().2, 1024 - 8);

    // From the menu, for the whole layer.
    press(&mut harness, Modifiers::COMMAND, Key::D);
    harness.get_by_role_and_label(Role::Button, "Edit").click();
    harness.run();
    harness.get_by_label_contains("Rotate").click();
    harness.run();
    entry(&mut harness, "Rotate 90° Clockwise");
    assert_eq!([3, 4, 5].map(|y| row(&harness, y)), [[7], [7], [7]]);
    assert_eq!(selected(&harness), None);

    // The arrow keys are for the frames again.
    press(&mut harness, Modifiers::ALT, Key::N);
    press(&mut harness, Modifiers::NONE, Key::ArrowLeft);
    assert_eq!(app(&harness).document().active_frame(), 0);
}

fn palette(harness: &Harness<'_, Option<App>>) -> Vec<[u8; 4]> {
    app(harness).document().sprite().palette().to_vec()
}

fn preset(name: &str) -> Vec<[u8; 4]> {
    let found = sqb_core::palette::PRESETS.iter().find(|preset| preset.name == name);
    found.unwrap().colors.to_vec()
}

/// Clicks a color of the palette by its position. The first one in a sprite with
/// the usual palette is always there.
fn click_color(harness: &mut Harness<'_, Option<App>>, place: usize, modifiers: Modifiers) {
    let pos = color_at(harness, place);
    harness.event(Event::ModifiersChanged(modifiers));
    for pressed in [true, false] {
        harness.event(Event::PointerMoved(pos));
        harness.event(Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers });
        harness.run();
    }
    harness.event(Event::ModifiersChanged(Modifiers::NONE));
    harness.run();
}

/// Where a color of the palette is on screen.
fn color_at(harness: &Harness<'_, Option<App>>, place: usize) -> Pos2 {
    let title = harness.query_by_role_and_label(Role::Tab, "Palette");
    let title = title.unwrap_or_else(|| harness.get_by_role_and_label(Role::Tab, "Palette (indexed)")).rect();
    let named = |node: &egui_kittest::Node<'_>| {
        node.accesskit_node().label().is_some_and(|name| name == "Transparent" || (name.starts_with('#') && name.len() == 7))
    };
    let swatches = harness.query_all_by_role(Role::Button).filter(named).map(|node| node.rect());
    let mut swatches: Vec<_> = swatches.filter(|rect| rect.top() > title.bottom() && rect.left() < 330.0).collect();
    swatches.sort_by_key(|rect| (rect.top().round() as i32, rect.left().round() as i32));
    swatches[place].center()
}

/// The same as [`drag_to`] from one color to another, with modifiers.
fn drag_colors(harness: &mut Harness<'_, Option<App>>, from: Pos2, to: Pos2, modifiers: Modifiers) {
    harness.event(Event::ModifiersChanged(modifiers));
    drag_to(harness, from, to);
    harness.event(Event::ModifiersChanged(Modifiers::NONE));
    harness.run();
}

#[test]
fn selecting_several_colors() {
    let mut harness = harness();
    let before = palette(&harness);
    let chosen = |harness: &Harness<'_, Option<App>>| app(harness).selected_colors();
    // A click is for drawing, and the first of several.
    click_color(&mut harness, 3, Modifiers::NONE);
    assert_eq!((app(&harness).primary(), chosen(&harness)), (before[3], vec![3]));
    click_color(&mut harness, 6, Modifiers::COMMAND);
    assert_eq!((app(&harness).primary(), chosen(&harness)), (before[3], vec![3, 6]));
    click_color(&mut harness, 3, Modifiers::COMMAND);
    assert_eq!(chosen(&harness), [6]);
    click_color(&mut harness, 4, Modifiers::COMMAND);
    click_color(&mut harness, 9, Modifiers::SHIFT);
    assert_eq!(chosen(&harness), [4, 5, 6, 7, 8, 9]);
    click_color(&mut harness, 2, Modifiers::SHIFT);
    assert_eq!(chosen(&harness), [2, 3, 4]);

    // Dragging over them, and from the free space below.
    let (from, to) = (color_at(&harness, 12), color_at(&harness, 9));
    drag_colors(&mut harness, from, to, Modifiers::NONE);
    assert_eq!(chosen(&harness), [9, 10, 11, 12]);
    assert_eq!(app(&harness).primary(), before[3]);
    let (from, to) = (color_at(&harness, 31), color_at(&harness, 30));
    drag_colors(&mut harness, from + Vec2::new(0.0, 25.0), to, Modifiers::NONE);
    assert_eq!(chosen(&harness), [30, 31]);
    button(&mut harness, from + Vec2::new(0.0, 25.0), true);
    button(&mut harness, from + Vec2::new(0.0, 25.0), false);
    assert_eq!(chosen(&harness), []);

    // The keys are for the colors, and for the artwork after drawing.
    stroke(&mut harness, (3, 3), (5, 3));
    press(&mut harness, Modifiers::NONE, Key::Delete);
    assert_eq!(palette(&harness), before);
    press(&mut harness, Modifiers::COMMAND, Key::Z);
    click_color(&mut harness, 4, Modifiers::COMMAND);
    click_color(&mut harness, 30, Modifiers::SHIFT);
    press(&mut harness, Modifiers::NONE, Key::Delete);
    assert_eq!(palette(&harness), [&before[..4], &before[31..]].concat()[..]);
    // Not even the artwork, by pressing it once more.
    press(&mut harness, Modifiers::NONE, Key::Delete);
    assert!(!app(&harness).document().active_cel().is_blank());
    press(&mut harness, Modifiers::COMMAND, Key::Z);
    assert_eq!(palette(&harness), before);
    press(&mut harness, Modifiers::COMMAND, Key::A);
    assert_eq!(chosen(&harness).len(), 32);
    // Something has to be left.
    press(&mut harness, Modifiers::NONE, Key::Delete);
    assert_eq!(palette(&harness), before);
    press(&mut harness, Modifiers::COMMAND, Key::D);
    assert_eq!(chosen(&harness), []);
}

#[test]
fn a_clicked_color_can_be_deleted_and_added() {
    let mut harness = harness();
    let before = palette(&harness);
    let chosen = |harness: &Harness<'_, Option<App>>| app(harness).selected_colors();
    let plus = |harness: &Harness<'_, Option<App>>| {
        !harness.get_by_role_and_label(Role::Button, "Add color to palette").accesskit_node().is_disabled()
    };
    stroke(&mut harness, (3, 3), (5, 3));
    let art = app(&harness).document().active_cel().clone();
    click_color(&mut harness, 4, Modifiers::NONE);
    shot(&mut harness, "palette-clicked.png");
    press(&mut harness, Modifiers::NONE, Key::Delete);
    // The next one takes its place, and pressing it again does nothing.
    let less = [&before[..4], &before[5..]].concat();
    assert_eq!((palette(&harness), app(&harness).primary()), (less.clone(), before[5]));
    press(&mut harness, Modifiers::NONE, Key::Delete);
    assert_eq!((palette(&harness), app(&harness).document().active_cel()), (less.clone(), &art));
    // Of the last one it is the one before.
    click_color(&mut harness, 30, Modifiers::NONE);
    press(&mut harness, Modifiers::NONE, Key::Backspace);
    assert_eq!((palette(&harness).len(), app(&harness).primary()), (30, before[30]));
    press(&mut harness, Modifiers::COMMAND, Key::Z);
    press(&mut harness, Modifiers::COMMAND, Key::Z);
    assert_eq!(palette(&harness), before);

    // Once something is drawn, it is only the one to draw with.
    click_color(&mut harness, 4, Modifiers::NONE);
    assert_eq!(chosen(&harness), [4]);
    stroke(&mut harness, (9, 9), (9, 9));
    assert_eq!(chosen(&harness), []);
    press(&mut harness, Modifiers::NONE, Key::Delete);
    assert!(app(&harness).document().active_cel().is_blank() && palette(&harness) == before);
    press(&mut harness, Modifiers::COMMAND, Key::Z);
    // Selecting everything is about the artwork, too.
    click_color(&mut harness, 4, Modifiers::NONE);
    press(&mut harness, Modifiers::COMMAND, Key::A);
    assert!(app(&harness).document().selection().is_some());
    press(&mut harness, Modifiers::COMMAND, Key::D);
    assert!(app(&harness).document().selection().is_none());

    // Only what is not there yet can be added, and is selected then.
    assert!(!plus(&harness));
    set_hex(&mut harness, "123456");
    assert!(plus(&harness));
    click(&mut harness, "Add color to palette");
    assert_eq!(palette(&harness), [&before[..], &[[0x12, 0x34, 0x56, 255]]].concat());
    assert!(chosen(&harness) == [32] && !plus(&harness));
    press(&mut harness, Modifiers::NONE, Key::Delete);
    assert_eq!(palette(&harness), before);
}

#[test]
fn the_handle_after_the_last_color_changes_their_number() {
    let mut harness = harness();
    let before = palette(&harness);
    let label = "Drag to add or remove colors";
    let handle = |harness: &Harness<'_, Option<App>>| harness.get_by_label(label).rect().center();
    // By how many places in the first row, or over the ones above.
    let step = color_at(&harness, 1) - color_at(&harness, 0);
    let from = handle(&harness);
    button(&mut harness, from, true);
    harness.event(Event::PointerMoved(from + step * 3.0));
    harness.run();
    harness.get_by_label(label);
    shot(&mut harness, "palette-handle-more.png");
    assert_eq!(palette(&harness), before);
    button(&mut harness, from + step * 3.0, false);
    assert_eq!(palette(&harness), [&before[..], &[[0, 0, 0, 255]; 3]].concat());

    let (from, to) = (handle(&harness), color_at(&harness, 20));
    button(&mut harness, from, true);
    harness.event(Event::PointerMoved(to));
    harness.run();
    shot(&mut harness, "palette-handle-less.png");
    button(&mut harness, to, false);
    assert_eq!(palette(&harness), before[..20]);
    // Each was one step.
    press(&mut harness, Modifiers::COMMAND, Key::Z);
    press(&mut harness, Modifiers::COMMAND, Key::Z);
    assert_eq!(palette(&harness), before);
    // Escape leaves them, and one has to stay.
    let (from, to) = (handle(&harness), color_at(&harness, 0));
    button(&mut harness, from, true);
    harness.event(Event::PointerMoved(to));
    harness.run();
    press(&mut harness, Modifiers::NONE, Key::Escape);
    button(&mut harness, to, false);
    assert_eq!(palette(&harness), before);
    drag_to(&mut harness, from, to);
    assert_eq!(palette(&harness), before[..1]);
}

#[test]
fn moving_and_copying_colors_by_dragging() {
    let mut harness = harness();
    let before = palette(&harness);
    // In front of a color, with the pointer at its left.
    let gap = |harness: &Harness<'_, Option<App>>, place| color_at(harness, place) - Vec2::new(8.0, 0.0);
    let shown = |harness: &Harness<'_, Option<App>>| app(harness).document().sprite().color_at(0, 3, 3).unwrap();
    let color = app(&harness).primary();
    stroke(&mut harness, (3, 3), (5, 3));
    convert_to_indexed(&mut harness);
    let indexed = [&[TRANSPARENT], &before[..]].concat();
    assert_eq!(palette(&harness), indexed);

    // What it is drawn with goes to the front.
    click_color(&mut harness, 11, Modifiers::COMMAND);
    click_color(&mut harness, 13, Modifiers::COMMAND);
    let (from, to) = (color_at(&harness, 13), gap(&harness, 1));
    drag_colors(&mut harness, from, to, Modifiers::NONE);
    let moved = [&indexed[..1], &[before[10], before[12]], &before[..10], &before[11..12], &before[13..]].concat();
    assert_eq!((palette(&harness), shown(&harness)), (moved, color));
    assert_eq!(app(&harness).selected_colors(), [1, 2]);
    press(&mut harness, Modifiers::COMMAND, Key::Z);
    assert_eq!(palette(&harness), indexed);

    // One that was clicked to draw with moves alone. Escape leaves it.
    click_color(&mut harness, 5, Modifiers::NONE);
    let (from, to) = (color_at(&harness, 5), gap(&harness, 7));
    button(&mut harness, from, true);
    harness.event(Event::PointerMoved(to));
    harness.run();
    press(&mut harness, Modifiers::NONE, Key::Escape);
    button(&mut harness, to, false);
    assert_eq!(palette(&harness), indexed);
    drag_colors(&mut harness, from, to, Modifiers::NONE);
    assert_eq!(palette(&harness)[4..7], [before[3], before[5], before[4]]);
    assert_eq!(app(&harness).selected_colors(), [6]);
    press(&mut harness, Modifiers::COMMAND, Key::Z);

    // With Alt they are copied.
    click_color(&mut harness, 11, Modifiers::COMMAND);
    let (from, to) = (color_at(&harness, 11), gap(&harness, 0));
    drag_colors(&mut harness, from, to, Modifiers::ALT);
    assert_eq!(palette(&harness), [&[color], &indexed[..]].concat()[..]);
    assert!(app(&harness).document().sprite().is_transparent_index(1));
    assert_eq!(shown(&harness), color);
    press(&mut harness, Modifiers::COMMAND, Key::Z);

    // The artwork can keep its places instead.
    harness.get_by_role_and_label(Role::Button, "Palette").click();
    harness.run();
    harness.get_by_role_and_label(Role::CheckBox, "Keep Artwork When Moving Colors").click();
    harness.run();
    click_color(&mut harness, 11, Modifiers::COMMAND);
    let (from, to) = (color_at(&harness, 11), gap(&harness, 1));
    drag_colors(&mut harness, from, to, Modifiers::NONE);
    assert_eq!((palette(&harness)[1], shown(&harness)), (color, before[9]));

    // Until it is asked to look the same again.
    click(&mut harness, "Remap Artwork");
    assert_eq!((palette(&harness)[1], shown(&harness)), (color, color));
    assert!(harness.query_by_label("Remap Artwork").is_none());
    press(&mut harness, Modifiers::COMMAND, Key::Z);
    assert_eq!(shown(&harness), before[9]);
    menu(&mut harness, "Palette", "Remap Artwork to Its Former Colors");
    assert_eq!(shown(&harness), color);

    // The choice is kept between runs.
    let mut storage = Memory::default();
    eframe::App::save(harness.state_mut().as_mut().unwrap(), &mut storage);
    let mut harness = self::harness();
    harness.state_mut().as_mut().unwrap().restore(&storage);
    convert_to_indexed(&mut harness);
    harness.get_by_role_and_label(Role::Button, "Palette").click();
    harness.run();
    let keeps = harness.get_by_role_and_label(Role::CheckBox, "Keep Artwork When Moving Colors");
    assert_eq!(keeps.accesskit_node().toggled(), Some(Toggled::False));
}

/// What was put on the clipboard with the last frame.
fn copied(harness: &Harness<'_, Option<App>>) -> Option<String> {
    harness.output().platform_output.commands.iter().find_map(|command| match command {
        eframe::egui::OutputCommand::CopyText(text) => Some(text.clone()),
        _ => None,
    })
}

#[test]
fn colors_on_the_clipboard() {
    let mut harness = harness();
    let before = palette(&harness);
    let paste = |harness: &mut Harness<'_, Option<App>>, text: &str| {
        harness.event(Event::Paste(text.into()));
        harness.run();
    };
    let text = |colors: &[[u8; 4]]| sqb_core::colors_to_text(colors);
    stroke(&mut harness, (3, 3), (5, 3));
    click_color(&mut harness, 8, Modifiers::COMMAND);
    click_color(&mut harness, 12, Modifiers::SHIFT);
    harness.event(Event::Copy);
    harness.step();
    assert_eq!(copied(&harness), Some(text(&before[8..13])));
    harness.run();
    harness.event(Event::Cut);
    harness.step();
    assert_eq!(copied(&harness), Some(text(&before[8..13])));
    harness.run();
    assert_eq!(palette(&harness), [&before[..8], &before[13..]].concat()[..]);

    // After what is selected, in another sprite as well.
    new_sprite(&mut harness, "16");
    click_color(&mut harness, 1, Modifiers::COMMAND);
    paste(&mut harness, &text(&before[8..10]));
    assert_eq!(palette(&harness), [&before[..2], &before[8..10], &before[2..]].concat()[..]);
    assert_eq!(app(&harness).selected_colors(), [2, 3]);
    paste(&mut harness, "1 color");
    harness.get_by_label_contains("There are no colors on the clipboard");
    click(&mut harness, "OK");
    paste(&mut harness, &text(&[[9; 4]; 400]));
    assert_eq!(palette(&harness).len(), 256);
    harness.get_by_label("There was only room for 222 of the 400 colors.");
    click(&mut harness, "OK");
    assert!(app(&harness).document().active_cel().is_blank());
    press(&mut harness, Modifiers::COMMAND, Key::Z);

    // From the menu of a color, without selecting any.
    click_color(&mut harness, 0, Modifiers::NONE);
    let pos = color_at(&harness, 0);
    right_click(&mut harness, pos);
    entry(&mut harness, "Paste Colors");
    paste(&mut harness, "#123456");
    assert_eq!(palette(&harness)[1], [0x12, 0x34, 0x56, 255]);
    // Drawing takes the clipboard back to the artwork.
    stroke(&mut harness, (1, 1), (5, 1));
    let count = palette(&harness).len();
    paste(&mut harness, "#123456");
    assert_eq!(palette(&harness).len(), count);
}

#[test]
fn unused_colors_can_be_selected_and_deleted() {
    let mut harness = harness();
    let before = palette(&harness);
    stroke(&mut harness, (3, 3), (5, 3));
    menu(&mut harness, "Palette", "Selected Colors");
    entry(&mut harness, "Select Used Colors");
    assert_eq!(app(&harness).selected_colors(), [10]);
    menu(&mut harness, "Palette", "Selected Colors");
    entry(&mut harness, "Select Unused Colors");
    assert_eq!(app(&harness).selected_colors().len(), 31);
    let pos = color_at(&harness, 0);
    right_click(&mut harness, pos);
    entry(&mut harness, "Delete 31 Colors");
    assert_eq!(palette(&harness), [before[10]]);
    // Nothing else is there.
    menu(&mut harness, "Palette", "Selected Colors");
    entry(&mut harness, "Select Unused Colors");
    harness.get_by_label("The sprite uses all of the colors in the palette.");
}

#[test]
fn gradients_between_colors() {
    let mut harness = harness();
    let before = palette(&harness);
    click_color(&mut harness, 1, Modifiers::NONE);
    click_color(&mut harness, 5, Modifiers::SHIFT);
    let pos = color_at(&harness, 3);
    right_click(&mut harness, pos);
    entry(&mut harness, "Make Gradient");
    let after = palette(&harness);
    let middle = std::array::from_fn(|i| ((f32::from(before[1][i]) + f32::from(before[5][i])) / 2.0).round() as u8);
    assert_eq!((after[1], after[3], after[5]), (before[1], middle, before[5]));
    assert_eq!((&after[..1], &after[6..]), (&before[..1], &before[6..]));
    // They stay selected, for trying the other one.
    assert_eq!(app(&harness).selected_colors(), [1, 2, 3, 4, 5]);
    press(&mut harness, Modifiers::COMMAND, Key::Z);
    assert_eq!(palette(&harness), before);
    click_color(&mut harness, 1, Modifiers::NONE);
    click_color(&mut harness, 5, Modifiers::COMMAND);
    menu(&mut harness, "Palette", "Selected Colors");
    entry(&mut harness, "Make Hue Gradient");
    assert_ne!(palette(&harness)[2..5], before[2..5]);
    assert_ne!(palette(&harness)[2..5], after[2..5]);
}

#[test]
fn new_sprites_start_with_the_default_palette() {
    let mut harness = harness();
    menu(&mut harness, "Palette", "Palette Presets");
    click(&mut harness, "PICO-8 palette");
    click(&mut harness, "Use Palette");
    menu(&mut harness, "Palette", "Save as Default Palette");
    harness.get_by_label_contains("New sprites start with this palette");
    click(&mut harness, "OK");
    click(&mut harness, "New sprite");
    click(&mut harness, "Create");
    assert_eq!(palette(&harness), preset("PICO-8"));
    // Indexed ones, too.
    click(&mut harness, "New sprite");
    click(&mut harness, "Indexed");
    click(&mut harness, "Create");
    assert!(app(&harness).document().sprite().is_indexed());
    assert_eq!(palette(&harness), [&[[0; 4]], &preset("PICO-8")[..]].concat());
    click(&mut harness, "New sprite");
    click(&mut harness, "RGB");
    click(&mut harness, "Create");
    menu(&mut harness, "Palette", "Reverse Colors");
    assert_ne!(palette(&harness), preset("PICO-8"));
    menu(&mut harness, "Palette", "Load Default Palette");
    assert_eq!(palette(&harness), preset("PICO-8"));

    // Also the one that is there after starting again.
    let mut storage = Memory::default();
    eframe::App::save(harness.state_mut().as_mut().unwrap(), &mut storage);
    let mut harness = self::harness();
    assert_ne!(palette(&harness), preset("PICO-8"));
    harness.state_mut().as_mut().unwrap().restore(&storage);
    harness.run();
    assert_eq!(palette(&harness), preset("PICO-8"));
    assert!(!app(&harness).document().is_modified());
    // What the artwork of an indexed one gets is up to the user.
    convert_to_indexed(&mut harness);
    menu(&mut harness, "Palette", "Reverse Colors");
    menu(&mut harness, "Palette", "Load Default Palette");
    click(&mut harness, "Use Palette");
    assert_eq!(palette(&harness)[1..], preset("PICO-8"));
}

#[test]
fn swatches_have_three_sizes() {
    let mut harness = harness();
    let place = |harness: &Harness<'_, Option<App>>| color_at(harness, 31);
    let medium = place(&harness);
    menu(&mut harness, "Palette", "Swatch Size");
    entry(&mut harness, "Large Swatches");
    assert!(place(&harness).y > medium.y + 30.0);
    menu(&mut harness, "Palette", "Swatch Size");
    entry(&mut harness, "Small Swatches");
    let small = place(&harness);
    assert!(small.y < medium.y - 30.0);
    // Dragging finds the right ones.
    let (from, to) = (color_at(&harness, 2), color_at(&harness, 20));
    drag_to(&mut harness, from, to);
    assert_eq!(app(&harness).selected_colors(), Vec::from_iter(2..=20));

    let mut storage = Memory::default();
    eframe::App::save(harness.state_mut().as_mut().unwrap(), &mut storage);
    let mut harness = self::harness();
    harness.state_mut().as_mut().unwrap().restore(&storage);
    harness.run();
    assert_eq!(place(&harness), small);
}

#[test]
fn palette_with_the_transparent_color_in_the_middle() {
    let mut harness = harness();
    stroke(&mut harness, (3, 3), (5, 3));
    convert_to_indexed(&mut harness);
    menu(&mut harness, "Sprite", "Sprite Properties");
    click(&mut harness, "Transparent color 5");
    click(&mut harness, "Apply");
    let image = |harness: &Harness<'_, Option<App>>| app(harness).document().sprite().flatten(0);
    let clear = |harness: &Harness<'_, Option<App>>| {
        (0..palette(harness).len()).find(|i| app(harness).document().sprite().is_transparent_index(*i))
    };
    let (before, looks) = (palette(&harness), image(&harness));
    assert_eq!(clear(&harness), Some(5));

    click_color(&mut harness, 3, Modifiers::NONE);
    click_color(&mut harness, 6, Modifiers::SHIFT);
    assert_eq!(app(&harness).selected_colors(), [3, 4, 5, 6]);
    press(&mut harness, Modifiers::NONE, Key::Delete);
    assert_eq!(palette(&harness), [&before[..3], &before[5..6], &before[7..]].concat());
    assert_eq!((clear(&harness), image(&harness)), (Some(3), looks.clone()));
    press(&mut harness, Modifiers::COMMAND, Key::Z);

    // Past it, and taking it along.
    for (from, to) in [((1, 2), 9), ((5, 6), 0)] {
        click_color(&mut harness, from.0, Modifiers::NONE);
        click_color(&mut harness, from.1, Modifiers::SHIFT);
        let (start, end) = (color_at(&harness, from.0), color_at(&harness, to) - Vec2::new(12.0, 0.0));
        drag_to(&mut harness, start, end);
        assert_ne!(palette(&harness), before);
        let place = clear(&harness).unwrap();
        assert_eq!((palette(&harness)[place], image(&harness)), (before[5], looks.clone()));
        press(&mut harness, Modifiers::COMMAND, Key::Z);
        assert_eq!((clear(&harness), palette(&harness)), (Some(5), before.clone()));
    }
}

#[test]
fn setting_the_number_of_colors() {
    let mut harness = harness();
    let before = palette(&harness);
    let set = |harness: &mut Harness<'_, Option<App>>, count: usize| {
        menu(harness, "Palette", "Number of Colors");
        let label = format!("Colors, {} now", palette(harness).len());
        harness.get_by_role_and_label(Role::SpinButton, &label).click();
        harness.run();
        press(harness, Modifiers::COMMAND, Key::A);
        harness.event(Event::Text(count.to_string()));
        harness.run();
        click(harness, "Set");
    };
    set(&mut harness, 34);
    assert_eq!(palette(&harness), [&before[..], &[[0, 0, 0, 255]; 2]].concat());
    set(&mut harness, 5);
    assert_eq!(palette(&harness), before[..5]);
    set(&mut harness, 999);
    assert_eq!(palette(&harness).len(), 256);
    for _ in 0..3 {
        press(&mut harness, Modifiers::COMMAND, Key::Z);
    }
    assert_eq!(palette(&harness), before);
}

#[test]
fn palette_presets_and_sorting() {
    let mut harness = harness();
    let color = app(&harness).primary();
    let shown = |harness: &Harness<'_, Option<App>>| {
        app(harness).document().sprite().color_at(0, 3, 3).unwrap()
    };
    stroke(&mut harness, (3, 3), (3, 3));
    menu(&mut harness, "Palette", "Palette Presets");
    click(&mut harness, "PICO-8 palette");
    click(&mut harness, "Use Palette");
    assert_eq!(palette(&harness), preset("PICO-8"));
    assert_eq!(shown(&harness), color);

    // From the button in the panel, too.
    click(&mut harness, "Presets, files and sorting");
    entry(&mut harness, "Reverse Colors");
    let mut reversed = preset("PICO-8");
    reversed.reverse();
    assert_eq!(palette(&harness), reversed);

    menu(&mut harness, "Palette", "Palette from Sprite");
    click(&mut harness, "Create");
    assert_eq!(palette(&harness), [color]);

    // Indexed artwork can change along with the palette.
    convert_to_indexed(&mut harness);
    menu(&mut harness, "Palette", "Palette Presets");
    click(&mut harness, "DB16 palette");
    click(&mut harness, "Colors at the same positions");
    click(&mut harness, "Use Palette");
    assert_eq!(palette(&harness).len(), 17);
    assert_eq!(shown(&harness), preset("DB16")[0]);
    press(&mut harness, Modifiers::COMMAND, Key::Z);
    assert_eq!(shown(&harness), color);
}

#[test]
fn frames_with_palettes_of_their_own() {
    let mut harness = harness();
    convert_to_indexed(&mut harness);
    stroke(&mut harness, (3, 3), (3, 3));
    let shown = |harness: &Harness<'_, Option<App>>, frame| {
        app(harness).document().sprite().color_at(frame, 3, 3).unwrap()
    };
    let color = shown(&harness, 0);
    // Without other frames, there is nothing to choose.
    harness.get_by_role_and_label(Role::Button, "Palette").click();
    harness.run();
    assert!(harness.query_by_label_contains("Palettes of Frames").is_none());
    press(&mut harness, Modifiers::NONE, Key::Escape);

    press(&mut harness, Modifiers::ALT, Key::N);
    press(&mut harness, Modifiers::ALT, Key::N);
    assert!(harness.query_by_label_contains("Palette of frame").is_none());
    menu(&mut harness, "Palette", "Palettes of Frames");
    entry(&mut harness, "Own Palette for This Frame");
    harness.get_by_label("Palette of frame 3");
    let before = palette(&harness);
    menu(&mut harness, "Palette", "Palette Presets");
    click(&mut harness, "DB16 palette");
    click(&mut harness, "Colors at the same positions");
    click(&mut harness, "Use Palette");
    assert_ne!(shown(&harness, 2), color);
    assert_eq!((shown(&harness, 0), shown(&harness, 1)), (color, color));

    // The section has that of the active frame.
    press(&mut harness, Modifiers::NONE, Key::ArrowLeft);
    harness.get_by_label("Palette of frames 1 to 2");
    assert_eq!(palette(&harness), before);
    press(&mut harness, Modifiers::NONE, Key::ArrowRight);
    assert_ne!(palette(&harness), before);
    menu(&mut harness, "Palette", "Palettes of Frames");
    entry(&mut harness, "Same Palette as the Frame Before");
    assert_eq!((palette(&harness), shown(&harness, 2)), (before, color));
    assert!(harness.query_by_label_contains("Palette of frame").is_none());
}

#[test]
fn own_presets_are_kept_between_runs() {
    let mut first = harness();
    let before = palette(&first);
    let names = |harness: &mut Harness<'_, Option<App>>, name: &str| {
        menu(harness, "Palette", "Save as Preset");
        type_into(harness, Role::TextInput, "Name", name);
        press(harness, Modifiers::NONE, Key::Enter);
    };
    names(&mut first, "Mine");
    menu(&mut first, "Palette", "Sort by Red");
    // The same name replaces it.
    names(&mut first, "Mine");
    names(&mut first, "Other");
    let sorted = palette(&first);
    assert_ne!(sorted, before);
    let mut storage = Memory::default();
    eframe::App::save(first.state_mut().as_mut().unwrap(), &mut storage);

    let mut second = harness();
    second.state_mut().as_mut().unwrap().restore(&storage);
    menu(&mut second, "Palette", "Palette Presets");
    click(&mut second, "Delete preset Other");
    assert!(second.query_by_label("Other palette").is_none());
    click(&mut second, "Mine palette");
    press(&mut second, Modifiers::NONE, Key::Escape);
    menu(&mut second, "Palette", "Palette Presets");
    click(&mut second, "Mine palette");
    click(&mut second, "Use Palette");
    assert_eq!(palette(&second), sorted);
}

#[test]
fn palettes_in_files() {
    let folder = std::env::temp_dir().join(format!("sqb-palettes-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let mut harness = harness();
    let before = palette(&harness);
    let app_mut = |harness: &mut Harness<'static, Option<App>>, run: &dyn Fn(&mut App)| {
        run(harness.state_mut().as_mut().unwrap());
        harness.run();
    };
    for extension in ["gpl", "hex", "pal", "act", "COL", "png", "bmp", "tga", "QOI"] {
        let path = folder.join(format!("colors.{extension}"));
        app_mut(&mut harness, &|app| app.save_palette(path.clone()));
        menu(&mut harness, "Palette", "Sort by Red");
        assert_ne!(palette(&harness), before);
        app_mut(&mut harness, &|app| app.load_palette(&path));
        assert_eq!(palette(&harness), before, "{extension}");
    }
    // The colors of a picture.
    stroke(&mut harness, (3, 3), (5, 3));
    let png = folder.join("picture.png");
    app_mut(&mut harness, &|app| {
        assert!(app.save(Some(png.clone())));
        app.load_palette(&png);
    });
    assert_eq!(palette(&harness), [app(&harness).primary()]);

    // Indexed sprites have a question first.
    convert_to_indexed(&mut harness);
    app_mut(&mut harness, &|app| app.load_palette(&folder.join("colors.hex")));
    assert_eq!(palette(&harness).len(), 2);
    click(&mut harness, "Use Palette");
    assert_eq!(palette(&harness).len(), before.len() + 1);

    let wrong = folder.join("colors.txt");
    app_mut(&mut harness, &|app| app.save_palette(wrong.clone()));
    assert!(!wrong.exists());
    harness.get_by_label_contains("has to end in");
    click(&mut harness, "OK");
    std::fs::remove_dir_all(&folder).unwrap();
}

fn size(harness: &Harness<'_, Option<App>>) -> (u32, u32) {
    let sprite = app(harness).document().sprite();
    (sprite.width(), sprite.height())
}

#[test]
fn resizing_the_sprite() {
    let mut harness = harness();
    let color = app(&harness).primary();
    stroke(&mut harness, (4, 6), (4, 6));
    press(&mut harness, Modifiers::COMMAND | Modifiers::ALT, Key::I);
    click(&mut harness, "200%");
    harness.get_by_label("Preview, 64 × 64 px");
    type_into(&mut harness, Role::SpinButton, "Width", "96");
    harness.get_by_label("Preview, 96 × 96 px");
    type_into(&mut harness, Role::SpinButton, "Height in percent", "150");
    harness.get_by_label("Preview, 48 × 48 px");
    click(&mut harness, "Keep proportions");
    type_into(&mut harness, Role::SpinButton, "Width", "64");
    press(&mut harness, Modifiers::NONE, Key::Enter);
    assert_eq!(size(&harness), (64, 48));
    let at_pixel = |harness: &Harness<'_, Option<App>>, x, y| {
        app(harness).document().active_cel().get(x, y)
    };
    assert_eq!(at_pixel(&harness, 9, 9), Some(color));
    // The view and the tools know about it.
    let rect = app(&harness).sprite_rect();
    assert!((rect.width() / rect.height() - 64.0 / 48.0).abs() < 0.01);
    stroke(&mut harness, (60, 45), (60, 45));
    assert_eq!(at_pixel(&harness, 60, 45), Some(color));

    for _ in 0..2 {
        press(&mut harness, Modifiers::COMMAND, Key::Z);
    }
    assert_eq!(size(&harness), (32, 32));
    assert_eq!(at_pixel(&harness, 4, 6), Some(color));
}

#[test]
fn resizing_the_canvas() {
    let mut harness = harness();
    let color = app(&harness).primary();
    stroke(&mut harness, (4, 6), (4, 6));
    let at_pixel = |harness: &Harness<'_, Option<App>>, x, y| {
        app(harness).document().active_cel().get(x, y)
    };
    // Around the middle, unless told otherwise.
    press(&mut harness, Modifiers::NONE, Key::C);
    type_into(&mut harness, Role::SpinButton, "Width", "40");
    press(&mut harness, Modifiers::NONE, Key::Enter);
    assert_eq!(size(&harness), (40, 32));
    assert_eq!(at_pixel(&harness, 8, 6), Some(color));

    press(&mut harness, Modifiers::NONE, Key::C);
    type_into(&mut harness, Role::SpinButton, "Height", "20");
    click(&mut harness, "Top left");
    click(&mut harness, "Resize");
    assert_eq!(size(&harness), (40, 20));
    assert_eq!(at_pixel(&harness, 8, 6), Some(color));

    menu(&mut harness, "Sprite", "Resize Canvas");
    click(&mut harness, "Cancel");
    menu(&mut harness, "Sprite", "Rotate Canvas 90° Clockwise");
    assert_eq!(size(&harness), (20, 40));
    assert_eq!(at_pixel(&harness, 13, 8), Some(color));
}

#[test]
fn effects_show_on_the_canvas_first() {
    let mut harness = harness();
    stroke(&mut harness, (4, 6), (20, 6));
    let color = |harness: &Harness<'_, Option<App>>, x: i32| {
        app(harness).document().sprite().color_at(0, x, 6).unwrap()
    };
    let before = color(&harness, 5);
    let inverted = [255 - before[0], 255 - before[1], 255 - before[2], 255];

    menu(&mut harness, "Effects", "Invert Colors");
    assert_eq!(color(&harness, 5), inverted);
    click(&mut harness, "Show on canvas");
    assert_eq!(color(&harness, 5), before);
    click(&mut harness, "Show on canvas");
    // Clicking next to it does not close it, unlike other dialogs.
    let pos = at(&harness, 5, 20);
    button(&mut harness, pos, true);
    button(&mut harness, pos, false);
    assert_eq!(color(&harness, 5), inverted);
    press(&mut harness, Modifiers::NONE, Key::Escape);
    assert_eq!(color(&harness, 5), before);
    press(&mut harness, Modifiers::COMMAND, Key::I);
    click(&mut harness, "Red");
    press(&mut harness, Modifiers::NONE, Key::Enter);
    assert_eq!(color(&harness, 5), [before[0], inverted[1], inverted[2], 255]);
    press(&mut harness, Modifiers::COMMAND, Key::Z);
    assert_eq!(color(&harness, 5), before);

    press(&mut harness, Modifiers::COMMAND, Key::U);
    type_into(&mut harness, Role::SpinButton, "Saturation", "-100");
    press(&mut harness, Modifiers::NONE, Key::Tab);
    let gray = color(&harness, 5);
    assert!(gray[0] == gray[1] && gray[1] == gray[2]);
    click(&mut harness, "Cancel");
    assert_eq!(color(&harness, 5), before);
}

#[test]
fn replacing_a_color_picked_from_the_canvas() {
    let mut harness = harness();
    stroke(&mut harness, (4, 6), (20, 6));
    let color = |harness: &Harness<'_, Option<App>>, x: i32, y: i32| {
        app(harness).document().sprite().color_at(0, x, y).unwrap()
    };
    let before = color(&harness, 5, 6);
    press(&mut harness, Modifiers::COMMAND, Key::R);
    let click_canvas = |harness: &mut Harness<'_, Option<App>>, x: i32, y: i32| {
        let pos = at(harness, x, y);
        button(harness, pos, true);
        button(harness, pos, false);
        harness.run();
    };
    // What is empty can be filled, too.
    click_canvas(&mut harness, 2, 2);
    click(&mut harness, "To");
    click_canvas(&mut harness, 5, 6);
    assert_eq!(color(&harness, 2, 2), before);
    click(&mut harness, "Apply");
    assert_eq!(color(&harness, 30, 30), before);
    press(&mut harness, Modifiers::COMMAND, Key::Z);
    assert_eq!(color(&harness, 30, 30)[3], 0);
}

#[test]
fn dragging_the_color_curve() {
    let mut harness = harness();
    stroke(&mut harness, (4, 6), (20, 6));
    let color = |harness: &Harness<'_, Option<App>>| {
        app(harness).document().sprite().color_at(0, 5, 6).unwrap()
    };
    let before = color(&harness);
    menu(&mut harness, "Effects", "Color Curve");
    let curve = harness.get_by_role_and_label(Role::Canvas, "Curve").rect();
    let center = curve.center();
    drag_to(&mut harness, center, center - Vec2::new(0.0, 60.0));
    let lighter = color(&harness);
    assert!(lighter[0] > before[0] && lighter[1] > before[1], "{before:?} {lighter:?}");
    press(&mut harness, Modifiers::NONE, Key::Delete);
    assert_eq!(color(&harness), before);
    click(&mut harness, "Apply");
    press(&mut harness, Modifiers::COMMAND, Key::Z);
    // Nothing had changed, so that took back the stroke.
    assert!(app(&harness).document().active_cel().is_blank());
}

#[test]
fn outlining_artwork() {
    let mut harness = harness();
    stroke(&mut harness, (4, 6), (20, 6));
    let color = |harness: &Harness<'_, Option<App>>, x: i32, y: i32| {
        app(harness).document().sprite().color_at(0, x, y).unwrap()
    };
    let line = color(&harness, 5, 6);
    press(&mut harness, Modifiers::SHIFT, Key::O);
    assert_eq!(color(&harness, 5, 5), line);
    assert_eq!(color(&harness, 3, 5)[3], 0);
    click(&mut harness, "Square");
    assert_eq!(color(&harness, 3, 5), line);
    click(&mut harness, "Up left");
    assert_eq!(color(&harness, 3, 5)[3], 0);
    // What is empty, picked from the canvas, takes nothing away from the artwork.
    let pos = at(&harness, 30, 30);
    button(&mut harness, pos, true);
    button(&mut harness, pos, false);
    harness.run();
    assert_eq!(color(&harness, 5, 5)[3], 0);
    click(&mut harness, "Inside");
    click(&mut harness, "Apply");
    assert!(app(&harness).document().active_cel().is_blank());
    press(&mut harness, Modifiers::COMMAND, Key::Z);
    assert_eq!(color(&harness, 5, 6), line);

    // It starts with the same settings, apart from the color.
    press(&mut harness, Modifiers::SHIFT, Key::O);
    click(&mut harness, "Outside");
    assert_eq!(color(&harness, 5, 5), line);
    assert_eq!(color(&harness, 3, 5)[3], 0);
    assert_eq!(color(&harness, 21, 5), line);
    press(&mut harness, Modifiers::NONE, Key::Escape);
    assert_eq!(color(&harness, 5, 5)[3], 0);
}

#[test]
fn choosing_and_changing_a_matrix() {
    let mut harness = harness();
    stroke(&mut harness, (4, 6), (20, 6));
    let alpha = |harness: &Harness<'_, Option<App>>, x: i32, y: i32| {
        app(harness).document().sprite().color_at(0, x, y).unwrap()[3]
    };
    press(&mut harness, Modifiers::NONE, Key::F9);
    assert_eq!([alpha(&harness, 8, 6), alpha(&harness, 8, 5)], [128, 64]);
    choose(&mut harness, "Matrix");
    click(&mut harness, "Motion Blur, Vertical");
    assert_eq!([alpha(&harness, 8, 6), alpha(&harness, 8, 2), alpha(&harness, 8, 1)], [28, 28, 0]);
    // Cutting it down leaves the middle, and is no longer the same.
    click(&mut harness, "3 × 3");
    assert_eq!([alpha(&harness, 8, 5), alpha(&harness, 8, 4)], [85, 0]);
    harness.get_by_value("Custom");
    type_into(&mut harness, Role::SpinButton, "Divide by", "1");
    press(&mut harness, Modifiers::NONE, Key::Tab);
    assert_eq!([alpha(&harness, 8, 5), alpha(&harness, 8, 4)], [255, 0]);
    click(&mut harness, "Divide by the sum");
    assert_eq!(alpha(&harness, 8, 5), 85);
    choose(&mut harness, "Matrix");
    click(&mut harness, "Sharpen");
    assert_eq!([alpha(&harness, 8, 6), alpha(&harness, 8, 5)], [255, 0]);
    click(&mut harness, "Cancel");

    menu(&mut harness, "Effects", "Despeckle");
    assert_eq!(alpha(&harness, 8, 6), 255);
    // A thin line is only a speck.
    click(&mut harness, "Alpha");
    click(&mut harness, "Apply");
    assert!(app(&harness).document().active_cel().is_blank());
}

#[test]
fn artwork_outside_the_canvas() {
    let mut harness = harness();
    stroke(&mut harness, (4, 6), (20, 6));
    let at_pixel = |harness: &Harness<'_, Option<App>>, x: i32, y: i32| {
        app(harness).document().sprite().color_at(0, x, y)
    };
    let color = at_pixel(&harness, 20, 6);
    let width = |harness: &mut Harness<'_, Option<App>>, width: &str, cut: bool| {
        menu(harness, "Sprite", "Resize Canvas");
        type_into(harness, Role::SpinButton, "Width", width);
        click(harness, "Left edge");
        if cut {
            click(harness, "Cut off artwork outside");
        }
        harness.run();
        click(harness, "Resize");
    };
    width(&mut harness, "10", false);
    assert_eq!(size(&harness), (10, 32));
    // Drawing does not change that there is more.
    stroke(&mut harness, (2, 2), (5, 2));
    width(&mut harness, "32", false);
    assert_eq!(at_pixel(&harness, 20, 6), color);
    width(&mut harness, "10", true);
    width(&mut harness, "32", false);
    assert_eq!(at_pixel(&harness, 9, 6), color);
    assert_ne!(at_pixel(&harness, 20, 6), color);
}

#[test]
fn cropping_and_trimming() {
    let mut harness = harness();
    stroke(&mut harness, (4, 6), (9, 6));
    press(&mut harness, Modifiers::NONE, Key::M);
    stroke(&mut harness, (2, 3), (21, 12));
    menu(&mut harness, "Sprite", "Crop to Selection");
    assert_eq!(size(&harness), (20, 10));
    assert_eq!(selected(&harness), None);
    menu(&mut harness, "Sprite", "Trim to Content");
    assert_eq!(size(&harness), (6, 1));
    press(&mut harness, Modifiers::COMMAND, Key::Z);
    press(&mut harness, Modifiers::COMMAND, Key::Z);
    assert_eq!(size(&harness), (32, 32));
}

#[test]
fn magic_wand_and_combining() {
    let mut harness = harness();
    stroke(&mut harness, (4, 4), (6, 4));
    stroke(&mut harness, (10, 4), (11, 4));
    press(&mut harness, Modifiers::NONE, Key::W);
    stroke(&mut harness, (5, 4), (5, 4));
    assert_eq!(selected(&harness), Some(((4, 4), (6, 4), 3)));
    click(&mut harness, "Add to selection");
    stroke(&mut harness, (10, 4), (10, 4));
    assert_eq!(selected(&harness), Some(((4, 4), (11, 4), 5)));
    click(&mut harness, "New selection");
    // Inside the selection, a click still is one.
    stroke(&mut harness, (10, 4), (10, 4));
    assert_eq!(selected(&harness), Some(((10, 4), (11, 4), 2)));
    click(&mut harness, "Connected");
    stroke(&mut harness, (5, 4), (5, 4));
    assert_eq!(selected(&harness), Some(((4, 4), (11, 4), 5)));

    // Alt takes away instead of picking a color.
    let color = app(&harness).primary();
    press(&mut harness, Modifiers::NONE, Key::M);
    harness.event(Event::ModifiersChanged(Modifiers::ALT));
    stroke(&mut harness, (5, 0), (20, 20));
    harness.event(Event::ModifiersChanged(Modifiers::NONE));
    assert_eq!(selected(&harness), Some(((4, 4), (4, 4), 1)));
    assert_eq!(app(&harness).primary(), color);
}

#[test]
fn copying_between_sprites_and_apps() {
    let mut harness = harness();
    let color = app(&harness).primary();
    let pixel = |harness: &Harness<'_, Option<App>>, x, y| {
        app(harness).document().active_cel().get(x, y).unwrap()
    };
    let send = |harness: &mut Harness<'_, Option<App>>, event: Event| {
        harness.event(event);
        harness.run();
    };
    let image = |width: usize, height: usize, color: Color32| {
        let image = ColorImage::filled([width, height], color);
        Event::PasteImage(std::sync::Arc::new(image))
    };
    stroke(&mut harness, (4, 4), (6, 4));
    send(&mut harness, Event::Cut);
    assert!(app(&harness).document().active_cel().is_blank());

    // Pastes in place, ready to be moved.
    let [r, g, b, _] = color;
    let same = image(3, 1, Color32::from_rgb(r, g, b));
    new_sprite(&mut harness, "16");
    send(&mut harness, same.clone());
    assert_eq!(app(&harness).tool(), Tool::Marquee);
    assert_eq!(selected(&harness), Some(((4, 4), (6, 4), 3)));
    assert_eq!(pixel(&harness, 5, 4), color);
    stroke(&mut harness, (5, 4), (5, 9));
    assert_eq!((pixel(&harness, 5, 4), pixel(&harness, 5, 9)), (TRANSPARENT, color));

    // Something from another app goes to the middle.
    send(&mut harness, image(4, 2, Color32::RED));
    assert_eq!(selected(&harness), Some(((6, 7), (9, 8), 8)));
    assert_eq!(pixel(&harness, 6, 7), [255, 0, 0, 255]);

    // Not while typing, and not on locked layers.
    let before = app(&harness).document().active_cel().clone();
    press(&mut harness, Modifiers::NONE, Key::F2);
    send(&mut harness, Event::Cut);
    send(&mut harness, same.clone());
    press(&mut harness, Modifiers::NONE, Key::Escape);
    press(&mut harness, Modifiers::SHIFT, Key::L);
    send(&mut harness, same);
    assert_eq!(app(&harness).document().active_cel(), &before);
}

#[test]
fn copying_merged_and_pasting_as_something_new() {
    let mut harness = harness();
    let color = app(&harness).primary();
    let paste = |harness: &mut Harness<'_, Option<App>>| {
        // The text of another app, so it is about what was copied here.
        harness.event(Event::Paste("text".into()));
        harness.run();
    };
    let size = |harness: &Harness<'_, Option<App>>| {
        let sprite = app(harness).document().sprite();
        (sprite.width(), sprite.height())
    };
    stroke(&mut harness, (4, 4), (6, 4));
    click(&mut harness, "New layer");
    stroke(&mut harness, (4, 6), (6, 6));
    press(&mut harness, Modifiers::COMMAND | Modifiers::SHIFT, Key::C);
    press(&mut harness, Modifiers::COMMAND | Modifiers::SHIFT, Key::V);
    paste(&mut harness);
    assert_eq!((app(&harness).project_count(), size(&harness)), (2, (3, 3)));
    assert_eq!(app(&harness).document().sprite().color_at(0, 1, 2), Some(color));
    // It is nowhere else, so closing it asks.
    assert!(app(&harness).document().is_modified());

    // The next one is an ordinary one again.
    paste(&mut harness);
    assert_eq!((app(&harness).project_count(), layer_names(&harness).len()), (2, 1));
    harness.get_by_role_and_label(Role::Button, "Edit").click();
    harness.run();
    harness.get_by_label_contains("Paste Special").click();
    harness.run();
    entry(&mut harness, "Paste as New Layer");
    paste(&mut harness);
    assert_eq!(layer_names(&harness), ["Layer 1", "Layer 2"]);
    assert_eq!((app(&harness).document().active_layer(), app(&harness).tool()), (1, Tool::Marquee));
    press(&mut harness, Modifiers::COMMAND, Key::Z);
    assert_eq!(layer_names(&harness), ["Layer 1"]);

    // References go below, also when nothing can be drawn.
    press(&mut harness, Modifiers::SHIFT, Key::L);
    harness.get_by_role_and_label(Role::Button, "Edit").click();
    harness.run();
    entry(&mut harness, "Paste Special");
    entry(&mut harness, "Paste as Reference Layer");
    paste(&mut harness);
    assert_eq!(layer_names(&harness), ["Reference 1", "Layer 1"]);
    assert_eq!((app(&harness).document().active_layer(), app(&harness).tool()), (0, Tool::Move));
    let sprite = app(&harness).document().sprite();
    assert!(sprite.layers()[0].is_reference() && !sprite.layers()[0].cel(0).is_blank());
    press(&mut harness, Modifiers::COMMAND, Key::Z);
    assert_eq!(layer_names(&harness), ["Layer 1"]);
}

#[test]
fn sprites_from_the_selection_and_as_copies() {
    let mut harness = harness();
    stroke(&mut harness, (4, 4), (6, 4));
    click(&mut harness, "New layer");
    stroke(&mut harness, (4, 6), (6, 6));
    click(&mut harness, "Layer 1");
    menu(&mut harness, "Sprite", "Duplicate Sprite");
    menu(&mut harness, "Sprite", "Duplicate Merged");
    let names = ["Untitled.aseprite", "Untitled copy.aseprite", "Untitled copy 2.aseprite"];
    assert_eq!(tabs(&harness), names);
    assert_eq!(layer_names(&harness), ["Flattened"]);
    click(&mut harness, "Untitled copy.aseprite");
    assert_eq!(layer_names(&harness), ["Layer 1", "Layer 2"]);
    let doc = app(&harness).document();
    assert!(doc.active_layer() == 0 && doc.is_modified() && !doc.can_undo());

    // Drawing on it leaves the original alone.
    press(&mut harness, Modifiers::COMMAND, Key::A);
    press(&mut harness, Modifiers::NONE, Key::F);
    press(&mut harness, Modifiers::NONE, Key::M);
    click(&mut harness, "Untitled.aseprite");
    assert_eq!(colored(&harness), [(4, 4), (5, 4), (6, 4)]);
    stroke(&mut harness, (5, 3), (9, 8));
    press(&mut harness, Modifiers::COMMAND | Modifiers::ALT, Key::N);
    assert_eq!(tabs(&harness)[3], "Untitled selection.aseprite");
    let cel = app(&harness).document().active_cel();
    assert_eq!((cel.width(), cel.height()), (5, 6));
    let painted = Bounds::from(cel.painted_region().unwrap());
    assert_eq!(painted, Bounds::around((0, 1), (1, 1)));
}

/// A folder for the files of a test, which goes away afterwards.
struct Folder(std::path::PathBuf);

impl Folder {
    fn new(name: &str) -> Self {
        let folder = std::env::temp_dir().join(format!("sqb-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        Self(folder)
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Backups as a run that crashed leaves them, one with a long name.
fn left_backups(folder: &Folder) {
    let run = folder.0.join("run-1-1-0");
    std::fs::create_dir(&run).unwrap();
    let names = ["knight.aseprite", "a name that is far too long for a single line in a small window.aseprite", "tree.aseprite"];
    for (id, name) in names.iter().enumerate() {
        let sprite = sqb_core::Sprite::new(10 + id as u32, 8);
        std::fs::write(run.join(format!("{id}.aseprite")), sqb_core::encode_aseprite(&sprite)).unwrap();
        std::fs::write(run.join(format!("{id}.txt")), format!("name={name}\n")).unwrap();
    }
}

#[test]
fn unsaved_work_is_offered_after_a_crash() {
    let folder = Folder::new("recovery");
    left_backups(&folder);
    let mut harness = harness();
    harness.state_mut().as_mut().unwrap().use_backups(folder.0.clone());
    harness.run();
    harness.get_by_label("Recover unsaved work?");
    // Putting it off keeps them.
    press(&mut harness, Modifiers::NONE, Key::Escape);
    menu(&mut harness, "File", "Recover Unsaved Work");
    click(&mut harness, "tree.aseprite, just now");
    click(&mut harness, "a name that is far too long …indow.aseprite, just now");
    click(&mut harness, "Open");
    assert_eq!(tabs(&harness), ["knight.aseprite"]);
    assert!(app(&harness).document().is_modified() && app(&harness).document().sprite().width() == 10);

    // Discarding is asked about once more.
    menu(&mut harness, "File", "Recover Unsaved Work");
    click(&mut harness, "tree.aseprite, just now");
    click(&mut harness, "Discard…");
    harness.get_by_label("This backup will be deleted for good.");
    click(&mut harness, "Cancel");
    click(&mut harness, "Discard…");
    click(&mut harness, "Discard");
    harness.get_by_label("tree.aseprite, just now");
    click(&mut harness, "Discard…");
    click(&mut harness, "Discard");
    harness.get_by_role_and_label(Role::Button, "File").click();
    harness.run();
    assert!(harness.query_by_label_contains("Recover Unsaved Work").is_none());
}

#[test]
fn settings_are_kept_between_runs() {
    let mut first = harness();
    menu(&mut first, "File", "Settings…");
    click(&mut first, "Files");
    click(&mut first, "More back up every");
    click(&mut first, "Done");
    let mut storage = Memory::default();
    eframe::App::save(first.state_mut().as_mut().unwrap(), &mut storage);

    let mut second = harness();
    second.state_mut().as_mut().unwrap().restore(&storage);
    menu(&mut second, "File", "Settings…");
    click(&mut second, "Files");
    let minutes = second.get_by_role_and_label(Role::SpinButton, "Back up every");
    assert_eq!(minutes.accesskit_node().numeric_value(), Some(3.0));
    click(&mut second, "Back up unsaved changes");
    assert!(second.query_by_role_and_label(Role::SpinButton, "Back up every").is_none());
}

#[test]
fn the_interface_can_be_larger() {
    let mut first = harness();
    menu(&mut first, "File", "Settings…");
    choose(&mut first, "Interface size");
    click(&mut first, "125%");
    assert_eq!(first.ctx.zoom_factor(), 1.25);
    click(&mut first, "Done");
    let mut storage = Memory::default();
    eframe::App::save(first.state_mut().as_mut().unwrap(), &mut storage);
    let mut second = harness();
    second.state_mut().as_mut().unwrap().restore(&storage);
    second.run();
    assert_eq!(second.ctx.zoom_factor(), 1.25);
}

#[test]
fn the_interface_can_have_another_font() {
    let mut first = harness();
    let height = |harness: &Harness<'_, Option<App>>| harness.get_by_label("Start page").rect().height();
    menu(&mut first, "File", "Settings…");
    let usual = height(&first);
    assert!(first.get_by_role_and_label(Role::Button, "Reset Font").accesskit_node().is_disabled());
    choose(&mut first, "Letter size");
    click(&mut first, "120%");
    assert!(height(&first) >= usual);
    // The switches stay below each other.
    click(&mut first, "Files");
    let right = |label| first.get_by_role_and_label(Role::Switch, label).rect().right();
    assert_eq!(right("Back up unsaved changes"), right("Ask before moving files"));
    click(&mut first, "General");
    // Enter in the list only chooses a font.
    choose(&mut first, "Interface font");
    first.event(Event::Text("inter".into()));
    first.run();
    press(&mut first, Modifiers::NONE, Key::Enter);
    first.get_by_label("Settings");
    click(&mut first, "Done");

    // One that is no longer there makes way for the usual one.
    let mut storage = Memory::default();
    eframe::App::save(first.state_mut().as_mut().unwrap(), &mut storage);
    let settings = storage.0.get_mut("preferences").unwrap();
    let font = "\"interface_font\":(family:\"Inter\",size:120)";
    assert!(settings.contains(font), "{settings}");
    *settings = settings.replace(font, &font.replace("Inter", "No Such Font"));
    let mut second = harness();
    second.state_mut().as_mut().unwrap().restore(&storage);
    second.run();
    menu(&mut second, "File", "Settings…");
    second.get_by_label_contains("Inter is used instead.");
    click(&mut second, "Reset Font");
    assert!(second.query_by_label_contains("Inter is used instead.").is_none());
    assert_eq!(height(&second), usual);
}

#[test]
fn dialogs_fit_in_small_windows() {
    let mut harness = harness();
    menu(&mut harness, "View", "Show on Canvas");
    click(&mut harness, "Checkerboard…");
    harness.set_size(Vec2::new(860.0, 420.0));
    harness.run();
    let height = |harness: &Harness<'_, Option<App>>| harness.ctx.content_rect().height();
    assert!(harness.get_by_role_and_label(Role::Button, "Done").rect().bottom() > height(&harness));
    harness.hover_at(harness.get_by_label("Checkerboard").rect().center());
    harness.event(Event::MouseWheel {
        unit: MouseWheelUnit::Page,
        delta: Vec2::new(0.0, -4.0),
        source: MouseWheelSource::Unknown,
        phase: TouchPhase::Move,
        modifiers: Modifiers::NONE,
    });
    harness.run();
    harness.run();
    let done = harness.get_by_role_and_label(Role::Button, "Done").rect();
    assert!(done.bottom() < height(&harness), "{done}");
    if let Some(folder) = std::env::var_os("SQB_SCREENSHOTS") {
        harness.render().unwrap().save(std::path::Path::new(&folder).join("dialog-small.png")).unwrap();
    }
    click(&mut harness, "Done");
    assert!(harness.query_by_label("Checkerboard").is_none());
}

/// Opens the settings on a page.
fn settings(harness: &mut Harness<'_, Option<App>>, page: &str) {
    menu(harness, "File", "Settings…");
    // Sections have tabs too, which are behind the window.
    harness.get_all_by_role_and_label(Role::Tab, page).last().unwrap().click();
    harness.run();
}

/// Another run of the app, with what the first one has kept.
fn next_run(first: &mut Harness<'_, Option<App>>) -> Harness<'static, Option<App>> {
    let mut storage = Memory::default();
    eframe::App::save(first.state_mut().as_mut().unwrap(), &mut storage);
    let mut next = harness();
    next.state_mut().as_mut().unwrap().restore(&storage);
    next.run();
    next
}

#[test]
fn every_setting_is_on_its_page() {
    let mut harness = harness();
    menu(&mut harness, "File", "Settings…");
    let done = |harness: &Harness<'_, Option<App>>| harness.get_by_role_and_label(Role::Button, "Done").rect();
    let place = done(&harness);
    for (page, settings) in App::settings_by_page() {
        harness.get_by_role_and_label(Role::Tab, page).click();
        harness.run();
        // Nothing moves from page to page.
        assert_eq!(done(&harness), place, "{page}");
        for setting in settings {
            assert!(harness.query_all_by_label(setting).next().is_some(), "{setting} is not on {page}");
        }
        shot(&mut harness, &format!("settings-{}.png", page.to_lowercase().replace(' ', "-")));
    }
    click(&mut harness, "Done");
    menu(&mut harness, "View", "Light Mode");
    menu(&mut harness, "File", "Settings…");
    shot(&mut harness, "settings-light.png");
    // All of it fits in small windows as well.
    harness.set_size(Vec2::new(860.0, 420.0));
    harness.run();
    harness.run();
    assert!(done(&harness).bottom() < 420.0, "{}", done(&harness));
    shot(&mut harness, "settings-small.png");
}

#[test]
fn settings_can_be_searched() {
    let mut harness = harness();
    menu(&mut harness, "File", "Settings…");
    type_into(&mut harness, Role::TextInput, "Search settings", "GRID opacity");
    harness.get_by_role_and_label(Role::Button, "Pixel grid opacity");
    assert!(harness.query_by_label("Theme").is_none());
    shot(&mut harness, "settings-search.png");
    harness.get_by_role_and_label(Role::Button, "Grid opacity").click();
    harness.run();
    harness.get_by_role_and_label(Role::Switch, "Show the grid");
    // Enter goes to the first one, and only then closes the window.
    type_into(&mut harness, Role::TextInput, "Search settings", "memory");
    press(&mut harness, Modifiers::NONE, Key::Enter);
    harness.get_by_role_and_label(Role::Switch, "Limit the memory for undo");
    type_into(&mut harness, Role::TextInput, "Search settings", "nonsense");
    harness.get_by_label("No setting has that in its name.");
    press(&mut harness, Modifiers::NONE, Key::Enter);
    harness.get_by_label("Settings");
    press(&mut harness, Modifiers::COMMAND, Key::A);
    press(&mut harness, Modifiers::NONE, Key::Backspace);
    press(&mut harness, Modifiers::NONE, Key::Enter);
    assert!(harness.query_by_label("Settings").is_none());
    // It has a key.
    press(&mut harness, Modifiers::COMMAND, Key::Comma);
    harness.get_by_label("Settings");
}

#[test]
fn settings_for_selections() {
    let mut harness = harness();
    let pixel = |harness: &Harness<'_, Option<App>>, x, y| app(harness).document().active_cel().get(x, y).unwrap()[3];
    stroke(&mut harness, (4, 4), (10, 4));
    press(&mut harness, Modifiers::NONE, Key::M);
    stroke(&mut harness, (2, 2), (12, 12));
    press(&mut harness, Modifiers::NONE, Key::Delete);
    assert!(pixel(&harness, 6, 4) == 0 && selected(&harness).is_some());
    press(&mut harness, Modifiers::COMMAND, Key::Z);
    settings(&mut harness, "Selection");
    click(&mut harness, "Deselect after deleting");
    click(&mut harness, "Double-click selects a grid cell");
    click(&mut harness, "Done");
    let mut next = next_run(&mut harness);
    press(&mut harness, Modifiers::NONE, Key::Delete);
    assert!(pixel(&harness, 6, 4) == 0 && selected(&harness).is_none());
    // That was one step.
    press(&mut harness, Modifiers::COMMAND, Key::Z);
    assert!(pixel(&harness, 6, 4) == 255 && selected(&harness).is_some());

    press(&mut next, Modifiers::NONE, Key::M);
    let pos = at(&next, 5, 20);
    double_click(&mut next, pos);
    assert_eq!(selected(&next), None);
}

#[test]
fn zooming_goes_where_the_settings_say() {
    let mut harness = harness();
    let wheel = |harness: &mut Harness<'_, Option<App>>| {
        harness.event(Event::MouseWheel {
            unit: MouseWheelUnit::Line,
            delta: Vec2::new(0.0, 1.0),
            phase: TouchPhase::Move,
            source: MouseWheelSource::Wheel,
            modifiers: Modifiers::NONE,
        });
        harness.run();
    };
    // How far the pixel under the pointer goes away from it.
    let moves = |harness: &mut Harness<'_, Option<App>>, zoom: &dyn Fn(&mut Harness<'_, Option<App>>)| {
        press(harness, Modifiers::COMMAND, Key::Num0);
        point(harness, 4, 4);
        let (before, width) = (at(harness, 4, 4), app(harness).sprite_rect().width());
        zoom(harness);
        assert!(app(harness).sprite_rect().width() > width);
        before.distance(at(harness, 4, 4))
    };
    let key = |harness: &mut Harness<'_, Option<App>>| press(harness, Modifiers::COMMAND, Key::Equals);
    assert!(moves(&mut harness, &wheel) < 8.0);
    assert!(moves(&mut harness, &key) > 20.0);
    settings(&mut harness, "Canvas");
    click(&mut harness, "Wheel zooms around the middle");
    click(&mut harness, "Keys zoom around the pointer");
    click(&mut harness, "Done");
    assert!(moves(&mut harness, &wheel) > 20.0);
    let far = moves(&mut harness, &key);
    assert!(far < 8.0, "{far}");
}

#[test]
fn new_slices_and_guides_have_the_colors_of_the_settings() {
    let mut harness = harness();
    let [r, g, b, _] = app(&harness).primary();
    settings(&mut harness, "Guides and Slices");
    // The one that is drawn with is the last one.
    let own = |harness: &mut Harness<'_, Option<App>>, below: &str| {
        let top = harness.get_by_label(below).rect().bottom();
        let name = format!("#{r:02X}{g:02X}{b:02X}");
        let mut row = harness.query_all_by_label_contains(&name).map(|node| node.rect());
        let last = row.find(|rect| rect.top() >= top && rect.top() < top + 20.0).unwrap().center();
        drop(row);
        button(harness, last, true);
        button(harness, last, false);
        harness.run();
    };
    own(&mut harness, "Color of guides");
    own(&mut harness, "Color of new slices");
    shot(&mut harness, "settings-colors-of-guides.png");
    click(&mut harness, "Done");

    press(&mut harness, Modifiers::NONE, Key::S);
    stroke(&mut harness, (20, 20), (28, 28));
    let slice = app(&harness).document().sprite().slices()[0].clone();
    assert_eq!(slice.color, [r, g, b, 255]);
    press(&mut harness, Modifiers::NONE, Key::B);
    stroke(&mut harness, (20, 12), (20, 12));
    press(&mut harness, Modifiers::NONE, Key::V);
    let start = at(&harness, 20, 12);
    button(&mut harness, start, true);
    point(&mut harness, 16, 16);
    let way = at(&harness, 2, 16);
    assert_eq!(colors_at(&mut harness, &[way]), [[r, g, b]]);
}

#[test]
fn numbered_images_open_without_a_question_if_wanted() {
    let folder = Folder::new("numbered-setting");
    let mut harness = harness();
    let files: Vec<_> = (1..=3).map(|number| folder.0.join(format!("run_{number}.png"))).collect();
    for file in &files {
        let image = sqb_core::Image::from_pixels(8, 8, vec![[9, 0, 0, 255]; 64]);
        std::fs::write(file, sqb_core::encode_png(&image).unwrap()).unwrap();
    }
    for (setting, frames) in [("Open as an animation", 3), ("Open on their own", 1)] {
        settings(&mut harness, "Files");
        choose(&mut harness, "Images with numbers");
        entry_of_dialog(&mut harness, setting);
        click(&mut harness, "Done");
        drop_files(&mut harness, &files[..1]);
        harness.run();
        assert_eq!(app(&harness).document().sprite().frames().len(), frames, "{setting}");
    }
}

#[test]
fn settings_can_be_reset() {
    let mut harness = harness();
    let shows = |harness: &mut Harness<'_, Option<App>>, page: &str, name: &str| {
        harness.get_by_role_and_label(Role::Tab, page).click();
        harness.run();
        let switch = harness.get_by_role_and_label(Role::Switch, name);
        switch.accesskit_node().toggled() == Some(eframe::egui::accesskit::Toggled::True)
    };
    press(&mut harness, Modifiers::NONE, Key::CloseBracket);
    settings(&mut harness, "Files");
    click(&mut harness, "Ask before exports replace files");
    assert!(!shows(&mut harness, "Files", "Ask before exports replace files"));
    click(&mut harness, "Reset");
    click(&mut harness, "Reset…");
    harness.get_by_label("•  All settings");
    shot(&mut harness, "settings-reset-question.png");
    click(&mut harness, "Cancel");
    assert!(!shows(&mut harness, "Files", "Ask before exports replace files"));
    click(&mut harness, "Reset");
    click(&mut harness, "Reset…");
    harness.get_all_by_role_and_label(Role::Button, "Reset").last().unwrap().click();
    harness.run();
    harness.get_by_label("Everything you chose was reset.");
    assert!(shows(&mut harness, "Files", "Ask before exports replace files"));
    click(&mut harness, "Done");
    let size = |harness: &Harness<'_, Option<App>>| harness.get_by_role_and_label(Role::SpinButton, "Size").value();
    // Only what was chosen.
    assert_eq!(size(&harness).as_deref(), Some("2 px"));
    settings(&mut harness, "Reset");
    click(&mut harness, "All settings");
    assert!(harness.get_by_label("Reset…").accesskit_node().is_disabled());
    for part in ["Tools", "Keyboard shortcuts", "Layout of the sections", "Recent files and folders", "Saved brushes", "Saved palettes", "Extensions"] {
        harness.get_by_role_and_label(Role::CheckBox, part).click();
        harness.run();
    }
    click(&mut harness, "Reset…");
    harness.get_all_by_role_and_label(Role::Button, "Reset").last().unwrap().click();
    harness.run();
    harness.get_by_label("Everything you chose was reset.");
    click(&mut harness, "Done");
    assert_eq!(size(&harness).as_deref(), Some("1 px"));
}

/// Runs a script, and goes on until nothing moves.
fn run_lua(harness: &mut Harness<'_, Option<App>>, source: &str) {
    harness.state_mut().as_mut().unwrap().run_lua(source);
    harness.run();
    harness.run();
}

/// Saves a picture in dark and light mode, if those are wanted.
fn picture_of_dialog(harness: &mut Harness<'_, Option<App>>, name: &str) {
    let Some(folder) = std::env::var_os("SQB_SCREENSHOTS") else {
        return;
    };
    for mode in ["dark", "light"] {
        let path = std::path::Path::new(&folder).join(format!("{name}-{mode}.png"));
        harness.render().unwrap().save(path).unwrap();
        menu(harness, "View", "Light Mode");
        harness.run();
    }
}

const ALL_WIDGETS: &str = r##"
    dlg = Dialog{ title="Every Widget" }
    local function out(text) return function() dlg:modify{ id="out", text=text } end end
    dlg:label{ id="out", label="Result:", text="nothing yet" }
       :separator{ text="Fields" }
       :entry{ id="name", label="Name:", text="hero", onchange=out("name") }
       :number{ id="width", label="Size:", text="32", decimals=0 }
       :number{ id="height", text="1.5", decimals=2 }
       :slider{ id="opacity", label="Opacity:", min=0, max=255, value=128, onchange=out("slides"), onrelease=out("released") }
       :combobox{ id="mode", label="Mode:", option="Multiply", options={ "Normal", "Multiply", "Screen" }, onchange=out("mode") }
       :color{ id="color", label="Color:", color=Color(230, 120, 40) }
       :shades{ id="shades", label="Shades:", colors={ Color(40, 20, 60), Color(120, 60, 100), Color(230, 120, 40), Color(250, 220, 90) },
                onclick=function(ev) dlg:modify{ id="out", text="shade " .. ev.button .. " " .. ev.color.red } end }
       :file{ id="file", label="File:", filename="hero.png", open=true, filetypes={ "png" } }
       :file{ id="path", label="Save to:", filename="out.gif", save=true, entry=true }
       :separator()
       :check{ id="loop", label="Options:", text="Loop", selected=true, onclick=out("loop") }
       :check{ id="trim", text="Trim" }
       :check{ id="off", text="Not now", enabled=false }
       :radio{ id="small", label="Scale:", text="Small", selected=true }
       :radio{ id="large", text="Large" }
       :separator()
       :button{ id="ok", text="&OK", focus=true }
       :button{ id="cancel", text="Cancel" }
       :button{ id="help", text="Tell Me", onclick=out("help") }
"##;

#[test]
fn scripts_make_dialogs_with_every_widget() {
    let mut harness = harness();
    let has = |harness: &Harness<'_, Option<App>>, text: &str| harness.query_by_label(text).is_some();
    run_lua(&mut harness, &format!("{ALL_WIDGETS} dlg:show{{ wait=false }}"));
    picture_of_dialog(&mut harness, "script-widgets");
    // Keys are for the field, and not for tools.
    let tool = app(&harness).tool();
    type_into(&mut harness, Role::TextInput, "Name:", "be");
    press(&mut harness, Modifiers::NONE, Key::E);
    assert!(app(&harness).tool() == tool && has(&harness, "name"));
    choose(&mut harness, "Mode:");
    entry_of_dialog(&mut harness, "Screen");
    assert!(has(&harness, "mode"));
    click(&mut harness, "Loop");
    assert!(has(&harness, "loop"));
    click(&mut harness, "Large");
    let swatches = harness.get_by_label("Shades:").rect().right_center();
    button(&mut harness, swatches + Vec2::new(20.0, 0.0), true);
    button(&mut harness, swatches + Vec2::new(20.0, 0.0), false);
    assert!(has(&harness, "shade 1 40"));
    let slider = harness.get_by_role_and_label(Role::Slider, "Opacity:").rect();
    button(&mut harness, slider.center(), true);
    harness.event(Event::PointerMoved(slider.right_center()));
    harness.run();
    assert!(has(&harness, "slides"));
    button(&mut harness, slider.right_center(), false);
    assert!(has(&harness, "released"));
    click(&mut harness, "Tell Me");
    assert!(has(&harness, "help"));
    run_lua(
        &mut harness,
        "local d = dlg.data
         assert(d.name == 'be' and d.width == 32 and d.height == 1.5 and d.opacity == 255 and d.mode == 'Screen')
         assert(d.color == Color(230, 120, 40) and d.file:sub(-8) == 'hero.png' and d.path:sub(-7) == 'out.gif')
         assert(not d.loop and not d.trim and d.large and not d.small and d.help and not d.ok)
         dlg.data = { name='x', width=7.9, opacity=9, mode='Normal', loop=true, small=true, height=2 }
         d = dlg.data
         assert(d.name == 'x' and d.width == 7 and d.opacity == 9 and d.mode == 'Normal' and d.loop and d.small and not d.large)
         dlg:modify{ id='opacity', min=20, max=30 }:modify{ id='mode', options={ 'A', 'B' }, option='B' }
         dlg:modify{ id='trim', visible=false }:modify{ id='ok', enabled=false, text='Fine' }:modify{ title='New Name' }
         assert(dlg.data.opacity == 20 and dlg.data.mode == 'B')
         assert(not pcall(dlg.modify, dlg, { id='nothing' }))
         print('fine')",
    );
    assert!(!has(&harness, "Trim") && has(&harness, "New Name"));
    assert!(harness.get_by_label("Fine").accesskit_node().is_disabled());
    // Those without a function close it.
    click(&mut harness, "Cancel");
    assert!(!has(&harness, "New Name"));
    run_lua(&mut harness, "assert(dlg.data.cancel) Dialog('Good'):show{ wait=false }");
    assert!(has(&harness, "Good"));
}

#[test]
fn scripts_ask_before_they_use_files() {
    let folder = std::env::temp_dir().join(format!("sprite script questions {}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let folder = std::fs::canonicalize(folder).unwrap();
    let mut harness = harness();
    let script = folder.join("write a palette.lua");
    let file = folder.join("colors.gpl");
    std::fs::write(&script, "Palette(4):saveAs(app.params.to or folder .. '/colors.gpl')".replace("folder", &format!("{:?}", folder.to_string_lossy()))).unwrap();
    let run = |harness: &mut Harness<'_, Option<App>>| {
        harness.state_mut().as_mut().unwrap().run_script_file(&script);
        harness.run();
        harness.run();
    };
    let asks = |harness: &Harness<'_, Option<App>>| harness.query_by_label("Allow this?").is_some();
    run(&mut harness);
    assert!(asks(&harness) && !file.exists());
    harness.get_by_label(&script.to_string_lossy());
    harness.get_by_label("wants to write to this file:");
    harness.get_by_label(&file.to_string_lossy());
    if let Some(folder) = std::env::var_os("SQB_SCREENSHOTS") {
        harness.render().unwrap().save(std::path::Path::new(&folder).join("script-asks-dark.png")).unwrap();
    }
    // No key allows it by accident, and Escape stops the script.
    press(&mut harness, Modifiers::NONE, Key::Enter);
    press(&mut harness, Modifiers::NONE, Key::Space);
    assert!(asks(&harness));
    press(&mut harness, Modifiers::NONE, Key::Escape);
    assert!(!asks(&harness) && !file.exists());
    run(&mut harness);
    click(&mut harness, "Stop Script");
    assert!(!asks(&harness) && !file.exists());

    run(&mut harness);
    click(&mut harness, "Allow");
    assert!(!asks(&harness) && file.exists());
    menu(&mut harness, "View", "Light Mode");
    run(&mut harness);
    click(&mut harness, "Trust this script with everything");
    if let Some(folder) = std::env::var_os("SQB_SCREENSHOTS") {
        harness.render().unwrap().save(std::path::Path::new(&folder).join("script-asks-light.png")).unwrap();
    }
    assert!(harness.get_by_label("Always let it write files").accesskit_node().is_disabled());
    click(&mut harness, "Allow Everything");
    run(&mut harness);
    assert!(!asks(&harness));
    // It is remembered, until that is taken back.
    let mut storage = Memory::default();
    eframe::App::save(harness.state_mut().as_mut().unwrap(), &mut storage);
    let mut second = self::harness();
    second.state_mut().as_mut().unwrap().restore(&storage);
    run(&mut second);
    assert!(!asks(&second));
    menu(&mut second, "File", "Settings…");
    second.get_by_label("1 trusted script");
    if let Some(folder) = std::env::var_os("SQB_SCREENSHOTS") {
        second.render().unwrap().save(std::path::Path::new(&folder).join("script-trust.png")).unwrap();
    }
    click(&mut second, "Ask Again");
    click(&mut second, "Done");
    run(&mut second);
    assert!(asks(&second));
    std::fs::remove_dir_all(&folder).unwrap();
}

#[test]
fn scripts_ask_before_they_use_the_clipboard() {
    let mut harness = harness();
    harness.state_mut().as_mut().unwrap().run_lua("app.clipboard.text = 'from a script'");
    harness.run();
    harness.get_by_label("wants to change what is on the clipboard.");
    if let Some(folder) = std::env::var_os("SQB_SCREENSHOTS") {
        harness.render().unwrap().save(std::path::Path::new(&folder).join("script-asks-clipboard.png")).unwrap();
    }
    harness.get_by_role_and_label(Role::Button, "Allow").click();
    let mut texts = Vec::new();
    for _ in 0..4 {
        harness.step();
        texts.extend(copied(&harness));
    }
    assert_eq!(texts, ["from a script"]);
}

#[test]
fn scripts_wait_for_their_dialogs() {
    let mut harness = harness();
    new_sprite(&mut harness, "32");
    let has = |harness: &Harness<'_, Option<App>>, text: &str| harness.query_by_label(text).is_some();
    let source = "local d = Dialog{ title='First', onclose=function() app.layer.name = app.layer.name .. '!' end }
        d:entry{ id='text', label='Text:' }
         :button{ text='&More', onclick=function()
           local chosen = app.alert{ title='Sure?', buttons={ 'Yes', 'No' } }
           local inner = Dialog('Second')
           inner:label{ text='chosen ' .. chosen }:button{ id='deep', text='Deep' }:show()
           d:modify{ id='text', text='deep ' .. tostring(inner.data.deep) }
         end }
         :button{ id='ok', text='OK', focus=true }
        d:show()
        app.layer.name = d.data.text .. ' ' .. tostring(d.data.ok)";
    run_lua(&mut harness, source);
    assert!(has(&harness, "First"));
    // Nothing else can be used, and the first field has the keys.
    harness.event(Event::Text("typed".into()));
    press(&mut harness, Modifiers::NONE, Key::E);
    stroke(&mut harness, (1, 1), (1, 1));
    assert!(!app(&harness).document().is_modified() && app(&harness).tool() == Tool::Pencil);
    assert_eq!(harness.get_by_role_and_label(Role::TextInput, "Text:").value().as_deref(), Some("typed"));
    press(&mut harness, Modifiers::ALT, Key::M);
    click(&mut harness, "No");
    assert!(has(&harness, "Second") && has(&harness, "chosen 2") && has(&harness, "First"));
    // The one below has to wait.
    click(&mut harness, "OK");
    assert!(has(&harness, "First"));
    click(&mut harness, "Deep");
    assert!(!has(&harness, "Second"));
    assert_eq!(harness.get_by_role_and_label(Role::TextInput, "Text:").value().as_deref(), Some("deep true"));
    press(&mut harness, Modifiers::NONE, Key::Enter);
    harness.run();
    assert!(!has(&harness, "First"));
    assert_eq!(layer_names(&harness), ["deep true true"]);

    // Escape and the cross close it without a button.
    for by_key in [true, false] {
        run_lua(&mut harness, "local d = Dialog('Again') d:button{ id='ok', text='OK' }:show() app.layer.name = tostring(d.data.ok)");
        match by_key {
            true => press(&mut harness, Modifiers::NONE, Key::Escape),
            false => click(&mut harness, "Close dialog"),
        }
        harness.run();
        assert!(!has(&harness, "Again") && layer_names(&harness) == ["false"]);
    }
    // All of the app can be used again.
    press(&mut harness, Modifiers::NONE, Key::E);
    assert_eq!(app(&harness).tool(), Tool::Eraser);
}

#[test]
fn drawing_goes_on_beside_a_script_dialog() {
    let mut harness = harness();
    new_sprite(&mut harness, "32");
    let has = |harness: &Harness<'_, Option<App>>, text: &str| harness.query_by_label(text).is_some();
    let color = app(&harness).primary();
    run_lua(
        &mut harness,
        "dlg = Dialog{ title='Beside', resizeable=true }
         dlg:label{ text='some text' }:button{ text='Name', onclick=function() app.layer.name = 'from there' end }
         dlg:show{ wait=false, bounds=Rectangle(560, 340, 200, 160) }
         assert(dlg.bounds == Rectangle(560, 340, 200, 160))",
    );
    let place = harness.get_by_label("Beside").rect().center();
    stroke(&mut harness, (1, 1), (4, 1));
    assert_eq!(app(&harness).document().active_cel().get(2, 1), Some(color));
    // Clicks and drags on it are not for what is below.
    let inside = Pos2::new(700.0, 420.0);
    let before = app(&harness).document().sprite().flatten(0);
    button(&mut harness, inside, true);
    harness.event(Event::PointerMoved(inside + Vec2::new(0.0, 30.0)));
    harness.run();
    button(&mut harness, inside + Vec2::new(0.0, 30.0), false);
    assert_eq!(app(&harness).document().sprite().flatten(0), before);
    click(&mut harness, "Name");
    harness.run();
    assert_eq!(layer_names(&harness), ["from there"]);
    // Its keys are those of the app while nothing is typed.
    press(&mut harness, Modifiers::NONE, Key::E);
    assert_eq!(app(&harness).tool(), Tool::Eraser);

    // It moves by its title, and gets larger at its corner.
    drag_to(&mut harness, place, place + Vec2::new(-60.0, 50.0));
    let moved = harness.get_by_label("Beside").rect().center() - place;
    assert!((moved - Vec2::new(-60.0, 50.0)).length() < 2.0, "{moved}");
    let corner = Pos2::new(500.0 + 200.0 - 3.0, 390.0 + 160.0 - 3.0);
    drag_to(&mut harness, corner, corner + Vec2::new(40.0, 30.0));
    run_lua(&mut harness, "local b = dlg.bounds app.layer.name = b.x .. ' ' .. b.y .. ' ' .. b.width .. ' ' .. b.height");
    assert_eq!(layer_names(&harness), ["500 390 240 190"]);

    // Other sprites do not matter to it.
    new_sprite(&mut harness, "64");
    assert!(has(&harness, "Beside"));
    run_lua(&mut harness, "dlg:close()");
    assert!(!has(&harness, "Beside"));
    run_lua(&mut harness, "assert(dlg:show{ wait=false } == dlg) dlg = nil collectgarbage()");
    assert!(has(&harness, "Beside"));
}

#[test]
fn script_dialogs_with_tabs() {
    let mut harness = harness();
    new_sprite(&mut harness, "32");
    let has = |harness: &Harness<'_, Option<App>>, text: &str| harness.query_by_label(text).is_some();
    run_lua(
        &mut harness,
        "dlg = Dialog('Pages')
         dlg:tab{ id='size', text='Size' }
              :number{ id='w', label='Width:', text='16' }:number{ id='h', label='Height:', text='16' }
            :tab{ id='look', text='Look', onclick=function() app.layer.name = app.layer.name .. '+' end }
              :color{ label='Color:', color=Color(200, 40, 40) }:check{ text='Outline' }
            :tab{ id='more', text='More', enabled=false }
              :label{ text='nothing' }
            :endtabs{ id='pages', selected='look', onchange=function(ev) dlg:modify{ id='out', text=ev.tab } end }
            :label{ id='out', text='-' }
            :button{ text='OK' }
         dlg:show{ wait=false }
         assert(dlg.data.pages == 'look')",
    );
    assert!(has(&harness, "Outline") && !has(&harness, "Width:"));
    picture_of_dialog(&mut harness, "script-tabs");
    harness.get_by_role_and_label(Role::Tab, "Size").click();
    harness.run();
    assert!(!has(&harness, "Outline") && has(&harness, "Width:") && has(&harness, "size"));
    harness.get_by_role_and_label(Role::Tab, "Look").click();
    harness.run();
    assert!(has(&harness, "look"));
    assert_eq!(layer_names(&harness), ["Layer 1+"]);
    run_lua(&mut harness, "dlg:modify{ id='size', text='Measures' }:modify{ id='more', visible=false } dlg.data = { pages='size' }");
    assert!(has(&harness, "Measures") && has(&harness, "Width:") && !has(&harness, "More"));
}

#[test]
fn scripts_draw_on_a_canvas() {
    let mut harness = harness();
    run_lua(
        &mut harness,
        "paints, keys, moves = 0, {}, 0
         mark = Point(10, 10)
         dlg = Dialog('Painting')
         dlg:canvas{ id='c', width=300, height=200,
             onpaint=function(ev)
               local gc = ev.context
               paints = paints + 1
               gc.color = Color(255, 0, 0)
               gc:fillRect(Rectangle(0, 0, 100, 50))
               gc.antialias = true
               gc.color = app.theme.color.text
               gc.strokeWidth = 3
               gc:beginPath() gc:roundedRect(Rectangle(20, 70, 120, 60), 12) gc:stroke()
               gc:beginPath() gc:moveTo(170, 130) gc:cubicTo(200, 20, 240, 200, 290, 60) gc:stroke()
               gc.color = Color{ r=13, g=110, b=253, a=128 }
               gc:beginPath() gc:oval(Rectangle(80, 20, 90, 90)) gc:fill()
               gc.color = app.theme.color.text
               local size = gc:measureText('Hello there')
               gc:fillText('Hello there', gc.width - size.width - 8, 8)
               gc:drawThemeRect('button_normal', Rectangle(20, 150, 80, 28))
               gc:drawThemeRect('sunken_focused', Rectangle(110, 150, 80, 28))
               gc.color = Color(0, 255, 0)
               gc:fillRect(mark.x, mark.y, 10, 10)
             end,
             onmousedown=function(ev) mark = Point(ev.x, ev.y) button = ev.button dlg:repaint() end,
             onmousemove=function(ev) moves = moves + 1 end,
             onwheel=function(ev) wheel = ev.deltaY end,
             onkeydown=function(ev) keys[#keys + 1] = ev.code .. '=' .. ev.key if ev.code == 'KeyE' then ev:stopPropagation() end end }
         dlg:label{ id='out', text='-' }:button{ text='OK' }
         dlg:show{ wait=false }",
    );
    let canvas = harness.get_by_role_and_label(Role::Canvas, "c").rect();
    assert_eq!(canvas.size(), Vec2::new(300.0, 200.0));
    let spot = |x: f32, y: f32| canvas.min + Vec2::new(x, y);
    let (red, green) = ([255, 0, 0], [0, 255, 0]);
    assert_eq!(colors_at(&mut harness, &[spot(50.0, 5.0), spot(15.0, 15.0)]), [red, green]);
    picture_of_dialog(&mut harness, "script-canvas");
    // It is drawn again in the other colors, but not for nothing.
    let ground = colors_at(&mut harness, &[spot(5.0, 195.0)]);
    menu(&mut harness, "View", "Light Mode");
    harness.run();
    let light = colors_at(&mut harness, &[spot(5.0, 195.0), spot(-5.0, 195.0)]);
    assert!(light[0] != ground[0] && light[0] == light[1]);
    for _ in 0..5 {
        harness.run();
    }
    button(&mut harness, spot(40.0, 30.0), true);
    button(&mut harness, spot(40.0, 30.0), false);
    // The pointer would be in the way.
    harness.event(Event::PointerMoved(spot(150.0, 190.0)));
    harness.run();
    assert_eq!(colors_at(&mut harness, &[spot(15.0, 15.0), spot(45.0, 35.0)]), [red, green]);
    harness.event(Event::MouseWheel {
        unit: MouseWheelUnit::Line,
        delta: Vec2::new(0.0, -1.0),
        source: MouseWheelSource::Unknown,
        phase: TouchPhase::Move,
        modifiers: Modifiers::NONE,
    });
    harness.run();
    // What it does not keep for itself goes on to the app.
    press(&mut harness, Modifiers::NONE, Key::E);
    harness.run();
    assert_eq!(app(&harness).tool(), Tool::Pencil);
    press(&mut harness, Modifiers::NONE, Key::B);
    press(&mut harness, Modifiers::NONE, Key::G);
    harness.run();
    assert_eq!(app(&harness).tool(), Tool::Fill);
    let drawn = if std::env::var_os("SQB_SCREENSHOTS").is_some() { 5 } else { 3 };
    run_lua(
        &mut harness,
        &format!(
            "assert(paints == {drawn}, paints) assert(button == 1 and wheel == 1 and moves > 0)
             assert(table.concat(keys, ' ') == 'KeyE=e KeyB=b KeyG=g', table.concat(keys, ' '))
             dlg:modify{{ id='out', text='as expected' }}"
        ),
    );
    harness.get_by_label("as expected");
    assert!(!app(&harness).document().is_modified());
}

#[test]
fn problems_in_script_dialogs_are_said_once() {
    let mut harness = harness();
    let count = |harness: &Harness<'_, Option<App>>| harness.query_all_by_label_contains("paints badly").count();
    run_lua(
        &mut harness,
        "dlg = Dialog('Broken')
         dlg:canvas{ id='c', width=100, height=50, onpaint=function(ev) error('paints badly') end,
                     onmousemove=function() dlg:repaint() end }
         dlg:show{ wait=false }",
    );
    assert_eq!(count(&harness), 1);
    let canvas = harness.get_by_role_and_label(Role::Canvas, "c").rect();
    for x in 0..5 {
        harness.event(Event::PointerMoved(canvas.min + Vec2::new(10.0 + x as f32, 10.0)));
        harness.run();
    }
    assert_eq!(count(&harness), 1);
    run_lua(&mut harness, "dlg:close()");
    assert!(harness.query_by_label("Broken").is_none());
}

#[test]
fn scripts_have_menus_and_colors_to_sort() {
    let mut harness = harness();
    let has = |harness: &Harness<'_, Option<App>>, text: &str| harness.query_by_label(text).is_some();
    let source = "chosen = ''
        local menu = Dialog()
        menu:menuItem{ text='First', onclick=function() chosen = 'first' end }:menuItem{ text='Second' }
        menu:showMenu{ position=Point(600, 300) }
        Dialog('After ' .. chosen):show{ wait=false }";
    run_lua(&mut harness, source);
    click(&mut harness, "First");
    harness.run();
    assert!(has(&harness, "After first") && !has(&harness, "Second"));
    // A click elsewhere closes it, and does nothing more.
    run_lua(&mut harness, source);
    let place = at(&harness, 1, 1);
    button(&mut harness, place, true);
    button(&mut harness, place, false);
    harness.run();
    assert!(has(&harness, "After ") && !has(&harness, "Second"));
    assert!(!app(&harness).document().is_modified());

    run_lua(
        &mut harness,
        "dlg = Dialog('Sorting')
         dlg:shades{ id='s', label='Colors:', mode='sort', colors={ Color(1, 0, 0), Color(2, 0, 0), Color(3, 0, 0) } }
            :color{ id='c', label='One:', color=Color(9, 8, 7), onchange=function(ev) dlg:modify{ id='o', text='red ' .. ev.color.red } end }
            :label{ id='o', text='-' }
         function order() local t = {} for i, c in ipairs(dlg.data.s) do t[i] = c.red end return table.concat(t, ' ') end
         dlg:show{ wait=false, bounds=Rectangle(500, 100, 300, 160) }",
    );
    let middle = |harness: &Harness<'_, Option<App>>, place: f32| {
        let rect = harness.get_by_role_and_label(Role::ListBox, "Colors").rect();
        rect.left_center() + Vec2::new(rect.width() * (place + 0.5) / 3.0, 0.0)
    };
    let (from, to) = (middle(&harness, 0.0), middle(&harness, 2.0));
    drag_to(&mut harness, from, to);
    run_lua(&mut harness, "assert(order() == '2 3 1', order()) dlg:modify{ id='c', color=Color(77, 0, 0) }");
    assert!(has(&harness, "red 77"));
    // It is gone if it is dropped elsewhere.
    let from = middle(&harness, 1.0);
    drag_to(&mut harness, from, Pos2::new(700.0, 500.0));
    run_lua(&mut harness, "dlg:modify{ id='o', text=order() }");
    assert!(has(&harness, "2 1"));
}

#[test]
fn odd_script_dialogs_do_no_harm() {
    let mut harness = harness();
    run_lua(
        &mut harness,
        "local huge, nan = math.huge, 0 / 0
         local names = { 'label', 'entry', 'number', 'slider', 'combobox', 'color', 'shades', 'file', 'canvas', 'check',
                         'radio', 'button', 'separator', 'menuItem', 'tab', 'newrow', 'samerow', 'endtabs' }
         local values = { nan, huge, -huge, math.mininteger, math.maxinteger, '', '\\0 \\n x', {}, true, print }
         local keys = { 'id', 'label', 'text', 'min', 'max', 'value', 'decimals', 'options', 'option', 'color', 'colors',
                        'width', 'height', 'filename', 'filetypes', 'selected', 'align', 'labelalign', 'entry', 'mode' }
         for round, value in ipairs(values) do
           local d = Dialog{ title=value, autofit=value, resizeable=value }
           for _, name in ipairs(names) do
             d[name](d) d[name](d, value)
             local options = {}
             for _, key in ipairs(keys) do options[key] = value end
             pcall(d[name], d, options)
             options.id = name
             pcall(d[name], d, options)
           end
           d:tab{ text='unfinished' }:label{ text='lost' }
           for _, name in ipairs(names) do
             local options = {}
             for _, key in ipairs(keys) do options[key] = value end
             options.id, options.focus, options.title, options.mouseCursor = name, true, value, value
             pcall(d.modify, d, options)
             pcall(function() d.data = { [name]=value } end)
           end
           pcall(function() d.bounds = Rectangle(math.mininteger, math.maxinteger, math.maxinteger, 1) end)
           local _ = d.data, d.sizeHint, d.bounds
           pcall(d.show, d, { wait=false, bounds=value })
           if not pcall(d.show, d, { wait=false }) then error('round ' .. round) end
           d:show{ wait=false, bounds=Rectangle(-50000, 50000, 2000000000, 1) }:repaint()
           pcall(app.tip, value, value)
         end
         last = Dialog('Last') last:show{ wait=false }",
    );
    harness.get_by_label("Last");
    harness.set_size(Vec2::new(860.0, 420.0));
    harness.run();
    harness.set_size(Vec2::new(1240.0, 800.0));
    harness.run();
    assert!(harness.query_by_label_contains("did not work").is_none());
}

#[test]
fn large_script_dialogs_scroll_and_tips_go_away() {
    let mut harness = harness();
    let source = "dlg = Dialog('Long')
        for i = 1, 60 do dlg:entry{ label='Line ' .. i .. ':' } end
        dlg:button{ text='At The End' }:show{ wait=false }
        app.tip('Saved it', 0.5)";
    run_lua(&mut harness, source);
    let rect = harness.ctx.content_rect();
    let last = |harness: &Harness<'_, Option<App>>| harness.get_by_role_and_label(Role::Button, "At The End").rect();
    assert!(last(&harness).top() > rect.bottom());
    harness.get_by_label("Saved it");
    picture_of_dialog(&mut harness, "script-long");
    harness.hover_at(harness.get_by_label("Line 5:").rect().center());
    harness.event(Event::MouseWheel {
        unit: MouseWheelUnit::Page,
        delta: Vec2::new(0.0, -20.0),
        source: MouseWheelSource::Unknown,
        phase: TouchPhase::Move,
        modifiers: Modifiers::NONE,
    });
    for _ in 0..40 {
        harness.step();
    }
    assert!(last(&harness).bottom() < rect.bottom());
    assert!(harness.query_by_label("Saved it").is_none());
    click(&mut harness, "At The End");
    assert!(harness.query_by_label("Long").is_none());
}

#[test]
fn the_wheel_does_what_was_chosen() {
    let mut harness = harness();
    let wheel = |harness: &mut Harness<'_, Option<App>>, modifiers: Modifiers, y: f32| {
        harness.hover_at(at(harness, 8, 8));
        harness.event(Event::MouseWheel {
            unit: MouseWheelUnit::Line,
            delta: Vec2::new(0.0, y),
            source: MouseWheelSource::Unknown,
            phase: TouchPhase::Move,
            modifiers,
        });
        harness.run();
    };
    let zoom = |harness: &Harness<'_, Option<App>>| (at(harness, 9, 8) - at(harness, 8, 8)).x;
    press(&mut harness, Modifiers::ALT, Key::B);
    let before = zoom(&harness);
    wheel(&mut harness, Modifiers::COMMAND | Modifiers::SHIFT, 1.0);
    assert_eq!(app(&harness).document().active_frame(), 0);
    wheel(&mut harness, Modifiers::COMMAND | Modifiers::SHIFT, -1.0);
    assert_eq!(app(&harness).document().active_frame(), 1);
    // This would be a pinch elsewhere.
    wheel(&mut harness, Modifiers::COMMAND, 1.0);
    assert_eq!(zoom(&harness), before);
    wheel(&mut harness, Modifiers::NONE, -1.0);
    let smaller = zoom(&harness);
    assert!(smaller < before);
    harness.event(Event::Zoom(2.0));
    harness.run();
    assert!(zoom(&harness) > smaller);

    menu(&mut harness, "File", "Settings…");
    click(&mut harness, "Mouse");
    choose(&mut harness, "Wheel");
    click(&mut harness, "Layer opacity");
    click(&mut harness, "Done");
    let before = zoom(&harness);
    wheel(&mut harness, Modifiers::NONE, -1.0);
    assert_eq!(app(&harness).document().sprite().layers()[0].opacity, 242);
    assert_eq!(zoom(&harness), before);

    let mut storage = Memory::default();
    eframe::App::save(harness.state_mut().as_mut().unwrap(), &mut storage);
    let mut harness = self::harness();
    harness.state_mut().as_mut().unwrap().restore(&storage);
    wheel(&mut harness, Modifiers::NONE, -1.0);
    assert_eq!(app(&harness).document().sprite().layers()[0].opacity, 242);
    menu(&mut harness, "File", "Settings…");
    click(&mut harness, "Mouse");
    click(&mut harness, "Reset Wheel");
    click(&mut harness, "Done");
    let before = zoom(&harness);
    wheel(&mut harness, Modifiers::NONE, 1.0);
    assert!(zoom(&harness) > before);
}

/// Drags on the canvas from its middle while keys are held. Leaves the button down
/// and returns where.
fn hold_and_drag(harness: &mut Harness<'_, Option<App>>, modifiers: Modifiers, by: Vec2) -> Pos2 {
    let from = at(harness, 16, 16);
    harness.event(Event::ModifiersChanged(modifiers));
    harness.event(Event::PointerMoved(from));
    harness.event(Event::PointerButton { pos: from, button: PointerButton::Primary, pressed: true, modifiers });
    harness.run();
    harness.event(Event::PointerMoved(from + by));
    harness.event(Event::ModifiersChanged(Modifiers::NONE));
    harness.run();
    from + by
}

#[test]
fn dragging_with_keys_changes_values() {
    let mut harness = harness();
    let pictures = std::env::var_os("SQB_SCREENSHOTS");
    let picture = |harness: &mut Harness<'_, Option<App>>, name: &str| {
        if let Some(folder) = &pictures {
            harness.render().unwrap().save(std::path::Path::new(folder).join(name)).unwrap();
        }
    };
    let keys = Modifiers::ALT | Modifiers::COMMAND;
    let color = app(&harness).primary();
    let size = |harness: &Harness<'_, Option<App>>| harness.get_by_role_and_label(Role::SpinButton, "Size").value();
    assert_eq!(size(&harness).as_deref(), Some("1 px"));
    let end = hold_and_drag(&mut harness, keys, Vec2::new(42.0, 5.0));
    assert!(harness.query_by_label("Brush size: 11").is_some());
    picture(&mut harness, "drag-value.png");
    button(&mut harness, end, false);
    assert!(harness.query_by_label("Brush size: 11").is_none());
    assert_eq!(size(&harness).as_deref(), Some("11 px"));
    // Nothing was drawn or picked.
    assert!(!app(&harness).document().is_modified());
    assert_eq!(app(&harness).primary(), color);

    menu(&mut harness, "File", "Settings…");
    click(&mut harness, "Dragging");
    picture(&mut harness, "drag-settings.png");
    choose(&mut harness, "Shift, up or down");
    click(&mut harness, "Layer opacity");
    click(&mut harness, "Done");
    let mut storage = Memory::default();
    eframe::App::save(harness.state_mut().as_mut().unwrap(), &mut storage);
    let mut harness = self::harness();
    harness.state_mut().as_mut().unwrap().restore(&storage);
    harness.run();
    let opacity = |harness: &Harness<'_, Option<App>>| app(harness).document().sprite().layers()[0].opacity;
    for by in [20.0, 60.0] {
        let end = hold_and_drag(&mut harness, Modifiers::SHIFT, Vec2::new(0.0, by));
        button(&mut harness, end, false);
    }
    assert_eq!(opacity(&harness), 153);
    // Each drag is one step.
    press(&mut harness, Modifiers::COMMAND, Key::Z);
    assert_eq!(opacity(&harness), 230);
    press(&mut harness, Modifiers::COMMAND, Key::Z);
    assert_eq!(opacity(&harness), 255);
    assert!(!app(&harness).document().can_undo());

    menu(&mut harness, "File", "Settings…");
    click(&mut harness, "Dragging");
    click(&mut harness, "Reset Dragging");
    click(&mut harness, "Done");
    if pictures.is_some() {
        menu(&mut harness, "View", "Light Mode");
        hold_and_drag(&mut harness, keys, Vec2::new(42.0, 0.0));
        picture(&mut harness, "drag-value-light.png");
    }
}

#[test]
fn the_memory_for_undo_can_be_limited() {
    let mut harness = harness();
    menu(&mut harness, "Sprite", "Resize Canvas");
    type_into(&mut harness, Role::SpinButton, "Width", "512");
    type_into(&mut harness, Role::SpinButton, "Height", "512");
    click(&mut harness, "Resize");
    let steps = |harness: &mut Harness<'_, Option<App>>, from: i32| {
        for x in from..from + 8 {
            stroke(harness, (x, 4), (x, 8));
            press(harness, Modifiers::SHIFT, Key::X);
            press(harness, Modifiers::SHIFT, Key::X);
        }
        app(harness).document().step_count()
    };
    let all = steps(&mut harness, 0);
    assert!(all > 24);
    settings(&mut harness, "Undo");
    click(&mut harness, "Limit the memory for undo");
    type_into(&mut harness, Role::SpinButton, "Use at most", "3");
    click(&mut harness, "Done");
    let sprite = app(&harness).document().sprite().clone();
    let left = app(&harness).document().step_count();
    // A cel has 1 MB, and each stroke after hiding the layer makes another.
    assert!(left < 12, "{left}");
    assert!(*app(&harness).document().sprite() == sprite);
    let count = steps(&mut harness, 8);
    assert!(count < 12, "{count}");
}

/// Three frames, with a tag for the last two.
fn animated() -> Harness<'static, Option<App>> {
    let mut harness = harness();
    for x in 0..3 {
        if x > 0 {
            press(&mut harness, Modifiers::ALT, Key::B);
        }
        stroke(&mut harness, (4 + x, 4), (4 + x, 8));
    }
    press(&mut harness, Modifiers::ALT, Key::T);
    type_into(&mut harness, Role::TextInput, "Name", "Walk");
    type_into(&mut harness, Role::SpinButton, "From frame", "2");
    type_into(&mut harness, Role::SpinButton, "To frame", "3");
    click(&mut harness, "Create");
    assert_eq!(app(&harness).document().sprite().tags()[0].from, 1);
    harness
}

#[test]
fn exporting_a_frame() {
    let folder = Folder::new("frame");
    let mut harness = animated();
    let write = |harness: &mut Harness<'static, Option<App>>, name: &str| {
        harness.state_mut().as_mut().unwrap().write_frame(&folder.0.join(name));
        harness.run();
    };
    let read = |name: &str| {
        let bytes = std::fs::read(folder.0.join(name)).unwrap();
        sqb_core::decode_image(&bytes, name.rsplit('.').next().unwrap()).unwrap()
    };
    press(&mut harness, Modifiers::COMMAND | Modifiers::SHIFT, Key::E);
    harness.get_by_label("Preview, 32 × 32 px");
    choose(&mut harness, "Size");
    harness.get_by_role_and_label(Role::CheckBox, "3 ×").click();
    harness.run();
    harness.get_by_label("Preview, 96 × 96 px");
    choose(&mut harness, "Format");
    entry(&mut harness, "TGA");
    // It is the last frame. The name decides what the file is.
    let color = app(&harness).primary();
    write(&mut harness, "hero.tga");
    write(&mut harness, "hero.bmp");
    for (name, format) in [("hero.tga", ImageFormat::Tga), ("hero.bmp", ImageFormat::Bmp)] {
        let (found, loaded) = read(name);
        let image = loaded.sprite.flatten(0);
        assert_eq!((found, image.width()), (format, 96));
        assert_eq!((image.get(18, 12), image.get(17, 12)), (Some(color), Some([0; 4])));
    }
    // Without an extension it gets one, but takes the place of nothing.
    write(&mut harness, "v1.5");
    assert_eq!(read("v1.5.tga").0, ImageFormat::Tga);
    std::fs::write(folder.0.join("other.tga"), "mine").unwrap();
    write(&mut harness, "other");
    harness.get_by_label_contains("This file is there already.");
    assert_eq!(std::fs::read_to_string(folder.0.join("other.tga")).unwrap(), "mine");
    click(&mut harness, "OK");
    write(&mut harness, "hero.gif");
    harness.get_by_label_contains("Frames can't be exported as GIF.");
    assert!(!folder.0.join("hero.gif").exists());
    click(&mut harness, "OK");

    // Palettes are kept, or it says so.
    convert_to_indexed(&mut harness);
    press(&mut harness, Modifiers::COMMAND | Modifiers::SHIFT, Key::E);
    choose(&mut harness, "Size");
    entry(&mut harness, "1/2");
    harness.get_by_label("Preview, 16 × 16 px");
    assert!(harness.query_by_label_contains("The image has just the colors.").is_none());
    write(&mut harness, "small.png");
    assert!(read("small.png").1.sprite.is_indexed());
    write(&mut harness, "small.qoi");
    harness.get_by_label_contains("was exported without the palette");
    click(&mut harness, "OK");
    press(&mut harness, Modifiers::COMMAND | Modifiers::SHIFT, Key::E);
    choose(&mut harness, "Format");
    entry(&mut harness, "QOI");
    harness.get_by_label_contains("QOI files have no palette.");
    write(&mut harness, "small.qoi");
    assert!(harness.query_by_label_contains("was exported without the palette").is_none());
}

#[test]
fn exporting_a_jpeg() {
    let folder = Folder::new("jpeg");
    let mut harness = animated();
    // The two colors trade places, and now the right one is known.
    let right = app(&harness).primary();
    press(&mut harness, Modifiers::NONE, Key::X);
    let export = |harness: &mut Harness<'static, Option<App>>, name: &str| {
        harness.state_mut().as_mut().unwrap().write_frame(&folder.0.join(name));
        harness.run();
        let bytes = std::fs::read(folder.0.join(name)).unwrap();
        let (format, loaded) = sqb_core::decode_image(&bytes, "").unwrap();
        assert_eq!(format, ImageFormat::Jpeg);
        (loaded.sprite.color_at(0, 31, 31).unwrap(), bytes.len())
    };
    press(&mut harness, Modifiers::COMMAND | Modifiers::SHIFT, Key::E);
    assert!(harness.query_by_label("Quality").is_none());
    choose(&mut harness, "Format");
    entry(&mut harness, "JPEG");
    let (corner, large) = export(&mut harness, "white.jpg");
    assert_eq!(corner, [255; 4]);
    click(&mut harness, "Black");
    type_into(&mut harness, Role::SpinButton, "Quality", "10");
    let (corner, small) = export(&mut harness, "black.jpeg");
    assert_eq!(corner, [0, 0, 0, 255]);
    assert!(small < large);
    click(&mut harness, "As right color");
    let corner = export(&mut harness, "right.jpg").0;
    assert!(std::iter::zip(corner, right).all(|(a, b)| a.abs_diff(b) < 12), "{corner:?} {right:?}");
}

#[test]
fn exporting_css_with_a_page() {
    let folder = Folder::new("css");
    let mut harness = animated();
    let read = |name: &str| std::fs::read_to_string(folder.0.join(name)).unwrap();
    press(&mut harness, Modifiers::COMMAND | Modifiers::SHIFT, Key::E);
    choose(&mut harness, "Format");
    entry(&mut harness, "CSS");
    type_into(&mut harness, Role::SpinButton, "Pixel size", "10");
    harness.get_by_label("Preview, 320 × 320 px");
    click(&mut harness, "Use variables");
    click(&mut harness, "Add an HTML page");
    harness.state_mut().as_mut().unwrap().write_frame(&folder.0.join("line.css"));
    harness.run();
    assert!(read("line.css").contains("--pixel-size: 10px;"));
    assert!(read("line.html").contains("href=\"line.css\""));

    // A page of something else stays, and then there is no CSS either.
    std::fs::write(folder.0.join("other.html"), "mine").unwrap();
    harness.state_mut().as_mut().unwrap().write_frame(&folder.0.join("other.css"));
    harness.run();
    assert_eq!(read("other.html"), "mine");
    assert!(!folder.0.join("other.css").exists());

    let settings = folder.0.join("all");
    std::fs::create_dir(&settings).unwrap();
    harness.state_mut().as_mut().unwrap().write_frames(&settings);
    harness.run();
    assert_eq!(std::fs::read_dir(&settings).unwrap().count(), 6);
}

#[test]
fn icons_have_a_largest_size() {
    let mut harness = animated();
    press(&mut harness, Modifiers::COMMAND, Key::P);
    click(&mut harness, "Double-Wide");
    click(&mut harness, "Apply");
    press(&mut harness, Modifiers::COMMAND | Modifiers::SHIFT, Key::E);
    choose(&mut harness, "Format");
    entry(&mut harness, "ICO");
    choose(&mut harness, "Size");
    harness.get_by_role_and_label(Role::CheckBox, "8 ×").click();
    harness.run();
    harness.get_by_label("Preview, 256 × 256 px");
    click(&mut harness, "Keep pixels double-wide");
    harness.get_by_label("Icons can't be larger than 256 × 256 pixels.");
}

#[test]
fn exporting_an_area() {
    let folder = Folder::new("area");
    let mut harness = animated();
    let read = |name: &str| {
        let bytes = std::fs::read(folder.0.join(name)).unwrap();
        sqb_core::decode_image(&bytes, "").unwrap().1.sprite
    };
    let size = |sprite: &sqb_core::Sprite| (sprite.width(), sprite.height(), sprite.frames().len());
    // Each frame has its line one pixel further to the right.
    press(&mut harness, Modifiers::NONE, Key::S);
    stroke(&mut harness, (4, 4), (5, 13));
    press(&mut harness, Modifiers::NONE, Key::M);
    stroke(&mut harness, (6, 2), (13, 5));
    press(&mut harness, Modifiers::COMMAND | Modifiers::ALT, Key::E);
    choose(&mut harness, "Area");
    let slice = app(&harness).document().sprite().slices()[0].name.clone();
    harness.get_by_role_and_label(Role::CheckBox, &slice).click();
    harness.run();
    harness.get_by_label("Preview, 2 × 10 px, 3 frames, 0.3 s");
    click(&mut harness, "Interlaced");
    harness.state_mut().as_mut().unwrap().write_gif(&folder.0.join("slice.gif"));
    let sprite = read("slice.gif");
    assert_eq!(size(&sprite), (2, 10, 3));
    let color = Some(app(&harness).primary());
    assert_eq!([0, 1, 2].map(|frame| [0, 1].map(|x| sprite.color_at(frame, x, 0) == color)), [[true, false], [false, true], [false; 2]]);
    click(&mut harness, "Cancel");

    // What is selected, in a sheet.
    press(&mut harness, Modifiers::COMMAND, Key::E);
    choose(&mut harness, "Area");
    harness.get_by_role_and_label(Role::CheckBox, "Selection").click();
    harness.run();
    harness.get_by_label("Preview, 24 × 4 px, 3 frames");
    click(&mut harness, "Hash");
    harness.state_mut().as_mut().unwrap().write_sheet(&folder.0.join("part.png"));
    let sheet = read("part.png");
    assert_eq!((size(&sheet), sheet.color_at(0, 16, 2)), ((24, 4, 1), color));
    assert!(std::fs::read_to_string(folder.0.join("part.json")).unwrap().contains("\"sourceSize\": { \"w\": 8, \"h\": 4 }"));
    click(&mut harness, "Cancel");
    press(&mut harness, Modifiers::COMMAND, Key::D);
    press(&mut harness, Modifiers::COMMAND | Modifiers::SHIFT, Key::X);
    harness.get_by_label_contains("Nothing is selected.");
    click(&mut harness, "OK");
    // It is about everything again.
    press(&mut harness, Modifiers::COMMAND, Key::E);
    harness.get_by_label("Preview, 96 × 32 px, 3 frames");
    click(&mut harness, "Cancel");

    // Single images can have one as well.
    press(&mut harness, Modifiers::COMMAND | Modifiers::SHIFT, Key::E);
    choose(&mut harness, "Area");
    harness.get_by_role_and_label(Role::CheckBox, &slice).click();
    harness.run();
    harness.get_by_label("Preview, 2 × 10 px");
}

fn export_menu(harness: &mut Harness<'_, Option<App>>, label: &str) {
    harness.get_by_role_and_label(Role::Button, "File").click();
    harness.run();
    harness.get_by_label_contains("Export").click();
    harness.run();
    entry(harness, label);
}

#[test]
fn long_exports_can_be_stopped() {
    let folder = Folder::new("stopped");
    let file = folder.0.join("large.gif");
    std::fs::write(&file, "mine").unwrap();
    let mut harness = harness();
    let mut doc = sqb_core::Document::from_sprite(sqb_core::Sprite::new(1200, 1200));
    (0..40).for_each(|_| doc.add_frame(false));
    let sprite = folder.0.join("large.aseprite");
    std::fs::write(&sprite, sqb_core::encode_aseprite(doc.sprite())).unwrap();
    harness.state_mut().as_mut().unwrap().open(sprite);
    harness.run();
    harness.state_mut().as_mut().unwrap().write_gif(&file);
    harness.step();
    harness.get_by_role_and_label(Role::ProgressIndicator, "Progress");
    harness.get_by_label_contains("Exporting large.gif");
    // Other things go on meanwhile.
    harness.key_press_modifiers(Modifiers::NONE, Key::E);
    harness.step();
    assert_eq!(app(&harness).tool(), Tool::Eraser);
    harness.get_by_label("Stop").click();
    for _ in 0..2000 {
        harness.step();
        if harness.query_by_role(Role::ProgressIndicator).is_none() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert!(harness.query_by_label_contains("large.gif").is_none());
    assert_eq!(std::fs::read(&file).unwrap(), b"mine");
    assert_eq!(std::fs::read_dir(&folder.0).unwrap().count(), 2);
}

#[test]
fn exporting_a_series_of_images() {
    let folder = Folder::new("series");
    let mut harness = animated();
    let write = |harness: &mut Harness<'static, Option<App>>| {
        harness.state_mut().as_mut().unwrap().write_frames(&folder.0);
        harness.run();
    };
    let there = || {
        let names = std::fs::read_dir(&folder.0).unwrap().map(|entry| entry.unwrap().file_name());
        let mut names: Vec<String> = names.map(|name| name.into_string().unwrap()).collect();
        names.sort();
        names
    };
    export_menu(&mut harness, "Export Frames as Images");
    harness.get_by_label("Preview, 3 images, 32 × 32 px");
    harness.get_by_label("Untitled_1.png to Untitled_3.png");
    write(&mut harness);
    assert_eq!(there(), ["Untitled_1.png", "Untitled_2.png", "Untitled_3.png"]);
    let image = |name: &str| sqb_core::decode_png(&std::fs::read(folder.0.join(name)).unwrap()).unwrap();
    for (x, name) in there().iter().enumerate() {
        assert_eq!(image(name).pixels().iter().position(|pixel| pixel[3] != 0), Some(4 * 32 + 4 + x));
    }

    // A tag has its own names, and a range keeps the numbers.
    choose(&mut harness, "Frames");
    harness.get_by_role_and_label(Role::CheckBox, "Walk").click();
    harness.run();
    harness.get_by_label("Untitled_Walk_1.png to Untitled_Walk_2.png");
    choose(&mut harness, "Frames");
    harness.get_by_role_and_label(Role::CheckBox, "Range").click();
    harness.run();
    harness.get_by_label("Untitled_2.png to Untitled_3.png");
    type_into(&mut harness, Role::SpinButton, "From frame", "1");
    type_into(&mut harness, Role::SpinButton, "To frame", "2");
    harness.get_by_label("Untitled_1.png to Untitled_2.png");

    // Names have to differ.
    type_into(&mut harness, Role::TextInput, "Names", "walk");
    harness.get_by_label("Several images would be called walk.png. Put {frame1} in the names.");
    write(&mut harness);
    harness.get_by_label_contains("Several images would be called walk.png.");
    click(&mut harness, "OK");
    assert_eq!(there().len(), 3);

    // It asks once before it replaces anything.
    export_menu(&mut harness, "Export Frames as Images");
    type_into(&mut harness, Role::TextInput, "Names", "Untitled_{frame2}");
    std::fs::write(folder.0.join("Untitled_2.png"), "mine").unwrap();
    std::fs::remove_file(folder.0.join("Untitled_3.png")).unwrap();
    write(&mut harness);
    harness.get_by_label("1 of 2 images is already in this folder:");
    click(&mut harness, "Cancel");
    assert_eq!(there(), ["Untitled_1.png", "Untitled_2.png"]);
    assert_eq!(std::fs::read_to_string(folder.0.join("Untitled_2.png")).unwrap(), "mine");
    write(&mut harness);
    click(&mut harness, "Replace");
    assert_eq!(there(), ["Untitled_1.png", "Untitled_2.png", "Untitled_3.png"]);
    assert_eq!(image("Untitled_2.png").get(4, 4), Some(app(&harness).primary()));
    // Unless it is not to ask.
    settings(&mut harness, "Files");
    click(&mut harness, "Ask before exports replace files");
    click(&mut harness, "Done");
    std::fs::write(folder.0.join("Untitled_2.png"), "mine").unwrap();
    write(&mut harness);
    assert_eq!(image("Untitled_2.png").get(4, 4), Some(app(&harness).primary()));

    // Never one that is open.
    harness.state_mut().as_mut().unwrap().open(folder.0.join("Untitled_2.png"));
    harness.run();
    click(&mut harness, "Untitled.aseprite");
    write(&mut harness);
    harness.get_by_label_contains("This file is open.");
}

#[test]
fn exports_can_keep_the_shape_of_pixels() {
    let folder = Folder::new("shape");
    let mut harness = animated();
    press(&mut harness, Modifiers::COMMAND | Modifiers::SHIFT, Key::E);
    // Square ones have nothing to keep.
    assert!(harness.query_by_label_contains("Keep pixels").is_none());
    click(&mut harness, "Cancel");
    press(&mut harness, Modifiers::COMMAND, Key::P);
    click(&mut harness, "Double-Wide");
    click(&mut harness, "Apply");

    press(&mut harness, Modifiers::COMMAND | Modifiers::SHIFT, Key::E);
    harness.get_by_label("Preview, 32 × 32 px");
    click(&mut harness, "Keep pixels double-wide");
    harness.get_by_label("Preview, 64 × 32 px");
    let path = folder.0.join("wide.png");
    harness.state_mut().as_mut().unwrap().write_frame(&path);
    let image = sqb_core::decode_png(&std::fs::read(&path).unwrap()).unwrap();
    let color = app(&harness).primary();
    let row: Vec<usize> = (0..64).filter(|x| image.get(*x as i32, 4) == Some(color)).collect();
    assert_eq!((image.width(), image.height(), row), (64, 32, vec![12, 13]));
    click(&mut harness, "Cancel");

    press(&mut harness, Modifiers::COMMAND | Modifiers::ALT, Key::E);
    harness.get_by_label("Preview, 32 × 32 px, 3 frames, 0.3 s");
    click(&mut harness, "Keep pixels double-wide");
    harness.get_by_label("Preview, 64 × 32 px, 3 frames, 0.3 s");
    let path = folder.0.join("wide.gif");
    harness.state_mut().as_mut().unwrap().write_gif(&path);
    let bytes = std::fs::read(&path).unwrap();
    let sprite = sqb_core::decode_image(&bytes, "gif").unwrap().1.sprite;
    assert_eq!((sprite.width(), sprite.height(), sprite.frames().len()), (64, 32, 3));
    assert_eq!([11, 12, 13, 14].map(|x| sprite.color_at(2, x, 4) == Some(color)), [false, true, true, false]);
}

#[test]
fn repeating_the_last_export() {
    let folder = Folder::new("repeat");
    let mut harness = animated();
    let file = |name: &str| folder.0.join(name);
    let repeat = |harness: &mut Harness<'static, Option<App>>| {
        press(harness, Modifiers::COMMAND | Modifiers::SHIFT, Key::X);
    };
    let colored = |name: &str| {
        let image = sqb_core::decode_png(&std::fs::read(file(name)).unwrap()).unwrap();
        image.pixels().iter().filter(|pixel| pixel[3] != 0).count()
    };
    // There is nothing to repeat yet.
    repeat(&mut harness);
    assert_eq!(std::fs::read_dir(&folder.0).unwrap().count(), 0);

    // The settings are those of the export, not of the dialog since then.
    press(&mut harness, Modifiers::COMMAND, Key::E);
    choose(&mut harness, "Frames");
    harness.get_by_role_and_label(Role::CheckBox, "Walk").click();
    harness.run();
    click(&mut harness, "Hash");
    harness.state_mut().as_mut().unwrap().write_sheet(&file("hero.png"));
    click(&mut harness, "No data");
    click(&mut harness, "Cancel");
    assert_eq!(colored("hero.png"), 10);
    stroke(&mut harness, (20, 20), (20, 20));
    std::fs::remove_file(file("hero.json")).unwrap();
    repeat(&mut harness);
    assert_eq!(colored("hero.png"), 11);
    assert!(file("hero.json").exists());

    // Something else has written there: it asks.
    stroke(&mut harness, (22, 20), (22, 20));
    std::fs::write(file("hero.json"), "mine").unwrap();
    repeat(&mut harness);
    harness.get_by_label("1 of 2 files was changed or put there by something else since the last export:");
    click(&mut harness, "Cancel");
    assert_eq!((colored("hero.png"), std::fs::read_to_string(file("hero.json")).unwrap().as_str()), (11, "mine"));
    repeat(&mut harness);
    click(&mut harness, "Replace");
    assert_eq!(colored("hero.png"), 12);
    assert!(std::fs::read_to_string(file("hero.json")).unwrap().contains("\"frames\""));

    // Never over a file that is open.
    harness.state_mut().as_mut().unwrap().open(file("hero.png"));
    harness.run();
    // That one has no export of its own.
    repeat(&mut harness);
    click(&mut harness, "Untitled.aseprite");
    repeat(&mut harness);
    harness.get_by_label_contains("This file is open.");
    click(&mut harness, "OK");
    click(&mut harness, "Close hero.png");

    // Without the tag there is nothing to go by.
    harness.get_by_label("Tag Walk").click();
    harness.run();
    click(&mut harness, "Delete tag");
    repeat(&mut harness);
    harness.get_by_label_contains("The tag “Walk” of the last export is no longer there.");
    click(&mut harness, "OK");

    // A slice, wherever it is by then.
    press(&mut harness, Modifiers::NONE, Key::S);
    stroke(&mut harness, (19, 19), (22, 20));
    harness.state_mut().as_mut().unwrap().write_slice(&file("slice.png"));
    assert_eq!(colored("slice.png"), 2);
    press(&mut harness, Modifiers::NONE, Key::B);
    stroke(&mut harness, (21, 20), (21, 20));
    repeat(&mut harness);
    assert_eq!(colored("slice.png"), 3);

    // A series, of which something is missing or new.
    export_menu(&mut harness, "Export Frames as Images");
    harness.state_mut().as_mut().unwrap().write_frames(&folder.0);
    click(&mut harness, "Cancel");
    std::fs::remove_file(file("Untitled_1.png")).unwrap();
    repeat(&mut harness);
    assert!(file("Untitled_1.png").exists() && harness.query_by_label("Replace").is_none());
    std::fs::write(file("Untitled_4.png"), "mine").unwrap();
    press(&mut harness, Modifiers::ALT, Key::N);
    repeat(&mut harness);
    harness.get_by_label("1 of 4 files was changed or put there by something else since the last export:");
}

#[test]
fn exporting_a_gif() {
    let folder = Folder::new("gif");
    let mut harness = animated();
    export_menu(&mut harness, "Export Animated GIF");
    harness.get_by_label("Preview, 32 × 32 px, 3 frames, 0.3 s");
    let export = |harness: &mut Harness<'static, Option<App>>, name: &str| {
        let path = folder.0.join(name);
        harness.state_mut().as_mut().unwrap().write_gif(&path);
        harness.run();
        let bytes = std::fs::read(path).unwrap();
        let size = (u16::from_le_bytes([bytes[6], bytes[7]]), u16::from_le_bytes([bytes[8], bytes[9]]));
        let loops = bytes.windows(11).any(|part| part == b"NETSCAPE2.0");
        (size, loops)
    };
    assert_eq!(export(&mut harness, "all.gif"), ((32, 32), true));

    choose(&mut harness, "Frames");
    // The tag above the frames has the name as well.
    let pick = |harness: &mut Harness<'static, Option<App>>, label: &str| {
        harness.get_by_role_and_label(Role::CheckBox, label).click();
        harness.run();
    };
    pick(&mut harness, "Walk");
    choose(&mut harness, "Direction");
    pick(&mut harness, "Ping-pong");
    type_into(&mut harness, Role::SpinButton, "Enlarge", "4");
    click(&mut harness, "Loop forever");
    // Ends where it started, as it does not go on from there.
    harness.get_by_label("Preview, 128 × 128 px, 3 frames, 0.3 s");
    assert_eq!(export(&mut harness, "tag.gif"), ((128, 128), false));
    click(&mut harness, "Cancel");

    // The settings are still there next time.
    press(&mut harness, Modifiers::COMMAND | Modifiers::ALT, Key::E);
    harness.get_by_label("Preview, 128 × 128 px, 3 frames, 0.3 s");

    // Other formats have their own choices.
    harness.get_by_label("Right color as background");
    choose(&mut harness, "Format");
    pick(&mut harness, "WebP");
    assert!(harness.query_by_label("Right color as background").is_none());
    let read = |harness: &mut Harness<'static, Option<App>>, name: &str| {
        let path = folder.0.join(name);
        harness.state_mut().as_mut().unwrap().write_gif(&path);
        harness.run();
        sqb_core::decode_image(&std::fs::read(path).unwrap(), "").unwrap()
    };
    let (format, loaded) = read(&mut harness, "tag.webp");
    let sprite = loaded.sprite;
    assert_eq!((format, sprite.width(), sprite.frames().len()), (ImageFormat::WebP, 128, 3));
    assert_eq!(sprite.color_at(0, 4 * 4, 5 * 4), app(&harness).document().sprite().color_at(1, 4, 5));
    // The name decides, and for PNG files it is about the kind with several frames.
    let (format, loaded) = read(&mut harness, "tag.png");
    assert_eq!((format, loaded.sprite.width(), loaded.sprite.frames().len()), (ImageFormat::Png, 128, 3));
    choose(&mut harness, "Format");
    pick(&mut harness, "APNG");
    harness.get_by_label("Loop forever");
    assert_eq!(read(&mut harness, "tag").1.sprite.frames().len(), 3);
    choose(&mut harness, "Format");
    pick(&mut harness, "WebP");
    click(&mut harness, "Lossless");
    type_into(&mut harness, Role::SpinButton, "Quality", "20");
    // The name decides, as far as it can.
    assert_eq!(read(&mut harness, "tag").0, ImageFormat::WebP);
    let (format, loaded) = read(&mut harness, "tag.ico");
    assert_eq!((format, loaded.sprite.width(), loaded.sprite.frames().len()), (ImageFormat::Ico, 128, 3));
    choose(&mut harness, "Format");
    pick(&mut harness, "FLC");
    click(&mut harness, "Black");
    assert!(harness.query_by_label("Loop forever").is_none());
    let (format, loaded) = read(&mut harness, "tag.fli");
    assert_eq!((format, loaded.sprite.width(), loaded.sprite.frames().len()), (ImageFormat::Flic, 128, 3));
    assert_eq!(loaded.sprite.color_at(0, 0, 0), Some([0, 0, 0, 255]));
    assert_eq!(read(&mut harness, "tag.gif").0, ImageFormat::Gif);
}

#[test]
fn exporting_a_sprite_sheet() {
    let folder = Folder::new("sheet");
    let mut harness = animated();
    press(&mut harness, Modifiers::COMMAND, Key::E);
    harness.get_by_label("Preview, 96 × 32 px, 3 frames");
    choose(&mut harness, "Arrange as");
    entry(&mut harness, "Rows");
    harness.get_by_label("Preview, 64 × 64 px, 3 frames");
    type_into(&mut harness, Role::SpinButton, "Border", "1");
    type_into(&mut harness, Role::SpinButton, "Spacing", "2");
    harness.get_by_label("Preview, 68 × 68 px, 3 frames");
    choose(&mut harness, "Trim");
    entry(&mut harness, "Each frame on its own");
    click(&mut harness, "Merge duplicates");
    // The same line everywhere.
    harness.get_by_label("Preview, 3 × 7 px, 3 frames in 1 place");
    choose(&mut harness, "Limit");
    entry(&mut harness, "Sheet width");
    harness.get_by_label("Preview, 3 × 7 px, 3 frames in 1 place");
    type_into(&mut harness, Role::SpinButton, "Width", "2");
    harness.get_by_label("The frames do not fit in a sheet of that size.");
    type_into(&mut harness, Role::SpinButton, "Width", "20");
    harness.get_by_label("Preview, 20 × 7 px, 3 frames in 1 place");

    let write = |harness: &mut Harness<'static, Option<App>>| {
        harness.state_mut().as_mut().unwrap().write_sheet(&folder.0.join("hero.png"));
        harness.run();
    };
    let data = folder.0.join("hero.json");
    write(&mut harness);
    assert!(!data.exists());
    let image = std::fs::read(folder.0.join("hero.png")).unwrap();
    let image = sqb_core::decode_png(&image).unwrap();
    assert_eq!((image.width(), image.height()), (20, 7));
    assert_eq!(image.get(1, 1), Some(app(&harness).primary()));

    click(&mut harness, "Array");
    type_into(&mut harness, Role::TextInput, "Names of frames", "{tag}-{frame1}");
    write(&mut harness);
    let text = std::fs::read_to_string(&data).unwrap();
    assert!(text.contains("\"filename\": \"Walk-2\"") && text.contains("\"image\": \"hero.png\""));
    // Its own data can be replaced.
    click(&mut harness, "Hash");
    write(&mut harness);
    let text = std::fs::read_to_string(&data).unwrap();
    assert!(text.contains("\"Walk-2\": {"));
    assert!(harness.query_by_label_contains("Could not export").is_none());

    // Tags can have other names there, too.
    assert!(text.contains("\"name\": \"Walk\""));
    type_into(&mut harness, Role::TextInput, "Names of tags", "{title}/{tag}");
    write(&mut harness);
    let text = std::fs::read_to_string(&data).unwrap();
    assert!(text.contains("\"name\": \"Untitled/Walk\""));
    // The first cell of the grid, which is 16 pixels wide.
    click(&mut harness, "Only whole cells of the grid");
    harness.get_by_label("Preview, 20 × 54 px, 3 frames");

    // But nothing else.
    std::fs::write(&data, "{ \"frames\": 3 }").unwrap();
    write(&mut harness);
    harness.get_by_label_contains("is not data of a sprite sheet");
    assert_eq!(std::fs::read_to_string(&data).unwrap(), "{ \"frames\": 3 }");
}

#[test]
fn importing_a_sprite_sheet() {
    let folder = Folder::new("import-sheet");
    let mut harness = harness();
    let frames = |harness: &Harness<'_, Option<App>>| {
        let sprite = app(harness).document().sprite();
        (sprite.width(), sprite.height(), sprite.frames().len())
    };
    let color = app(&harness).primary();
    stroke(&mut harness, (20, 3), (20, 3));
    stroke(&mut harness, (3, 30), (3, 30));
    let before = app(&harness).document().sprite().clone();

    // The cells are those of the grid at first.
    menu(&mut harness, "File", "Import Sprite Sheet");
    harness.get_by_label("Preview, 32 × 32 px, 4 frames");
    type_into(&mut harness, Role::SpinButton, "Columns", "3");
    harness.get_by_label("Preview, 32 × 32 px, 6 frames");
    let value = |harness: &Harness<'_, Option<App>>, label: &str| {
        harness.get_by_role_and_label(Role::SpinButton, label).accesskit_node().numeric_value().unwrap()
    };
    assert_eq!((value(&harness, "Tile width"), value(&harness, "Rows")), (10.0, 2.0));
    type_into(&mut harness, Role::SpinButton, "Tile width", "12");
    type_into(&mut harness, Role::SpinButton, "Offset X", "8");
    harness.get_by_label("Preview, 32 × 32 px, 4 frames");
    type_into(&mut harness, Role::SpinButton, "Padding X", "4");
    harness.get_by_label("Preview, 32 × 32 px, 2 frames");
    click(&mut harness, "Include partial tiles");
    harness.get_by_label("Preview, 32 × 32 px, 4 frames");
    type_into(&mut harness, Role::SpinButton, "Offset X", "31");
    click(&mut harness, "Include partial tiles");
    harness.get_by_label("Preview, There is no room for a cell on the sheet.");
    // It stays, as there is nothing to import.
    click(&mut harness, "Import");
    type_into(&mut harness, Role::SpinButton, "Offset X", "0");
    type_into(&mut harness, Role::SpinButton, "Padding X", "0");
    type_into(&mut harness, Role::SpinButton, "Tile width", "16");
    click(&mut harness, "Import");
    assert_eq!(frames(&harness), (16, 16, 4));
    let sprite = app(&harness).document().sprite();
    assert_eq!(sprite.flatten(1).get(4, 3), Some(color));
    assert_eq!(sprite.flatten(2).get(3, 14), Some(color));
    assert!(section(&harness, "Timeline").is_some());
    press(&mut harness, Modifiers::COMMAND, Key::Z);
    assert_eq!(app(&harness).document().sprite(), &before);

    // From a file, it becomes a new sprite.
    let path = folder.0.join("walk.png");
    let sheet = sqb_core::Image::from_pixels(48, 16, vec![color; 48 * 16]);
    std::fs::write(&path, sqb_core::encode_png(&sheet).unwrap()).unwrap();
    harness.state_mut().as_mut().unwrap().import_sheet_file(path.clone());
    harness.run();
    harness.get_by_label("Preview, 48 × 16 px, 3 frames");
    choose(&mut harness, "Arranged as");
    entry(&mut harness, "Vertical strip");
    harness.get_by_label("Preview, 48 × 16 px, 1 frame");
    choose(&mut harness, "Arranged as");
    entry(&mut harness, "Horizontal strip");
    click(&mut harness, "Import");
    assert_eq!(tabs(&harness), ["Untitled.aseprite", "walk.aseprite"]);
    assert_eq!(frames(&harness), (16, 16, 3));
    assert!(app(&harness).document().is_modified());

    std::fs::write(&path, "half").unwrap();
    harness.state_mut().as_mut().unwrap().import_sheet_file(path);
    harness.run();
    harness.get_by_label_contains("not a readable PNG file");
}

/// Saves pictures of the interface into a folder, for looking at by eye:
/// `SQB_SCREENSHOTS=shots cargo test --test ui screenshots`
#[test]
fn screenshots() {
    let Some(folder) = std::env::var_os("SQB_SCREENSHOTS") else {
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
    press(&mut harness, Modifiers::SHIFT, Key::U);
    stroke(&mut harness, (2, 18), (14, 29));
    press(&mut harness, Modifiers::NONE, Key::U);
    stroke(&mut harness, (18, 20), (29, 29));
    harness.get_by_role_and_label(Role::Button, "Rectangle").click();
    harness.run();
    save(&mut harness, "shapes.png");
    press(&mut harness, Modifiers::NONE, Key::Escape);
    type_into(&mut harness, Role::SpinButton, "Corners", "3");
    let (from, to) = (at(&harness, 15, 2), at(&harness, 28, 10));
    button(&mut harness, from, true);
    harness.event(Event::PointerMoved(to));
    harness.run();
    harness.event(Event::ModifiersChanged(Modifiers::ALT));
    harness.event(Event::PointerMoved(at(&harness, 28, 2)));
    harness.run();
    save(&mut harness, "shapes-turned.png");
    button(&mut harness, to, false);
    harness.event(Event::ModifiersChanged(Modifiers::NONE));
    press(&mut harness, Modifiers::COMMAND, Key::Z);
    type_into(&mut harness, Role::SpinButton, "Corners", "0");
    harness.get_by_role_and_label(Role::Button, "Rectangle").click();
    harness.run();
    click(&mut harness, "Filled Rectangle");
    harness.event(Event::PointerMoved(at(&harness, 9, 9)));
    harness.run();
    save(&mut harness, "shapes-filled.png");
    click(&mut harness, "Grid");
    harness.get_by_role_and_label(Role::Switch, "Show the grid").click();
    harness.run();
    save(&mut harness, "grid.png");
    harness.get_by_role_and_label(Role::Switch, "Show the grid").click();
    harness.run();
    press(&mut harness, Modifiers::NONE, Key::Escape);
    press(&mut harness, Modifiers::NONE, Key::V);
    let (from, to) = (at(&harness, 9, 9), at(&harness, 15, 6));
    button(&mut harness, from, true);
    harness.event(Event::PointerMoved(to));
    harness.run();
    save(&mut harness, "move.png");
    press(&mut harness, Modifiers::NONE, Key::Escape);
    button(&mut harness, to, false);
    press(&mut harness, Modifiers::NONE, Key::G);
    click(&mut harness, "More fill settings");
    save(&mut harness, "fill.png");
    press(&mut harness, Modifiers::NONE, Key::Escape);
    press(&mut harness, Modifiers::SHIFT, Key::G);
    for (kind, dither, name) in
        [("Linear gradient", "Off", "gradient.png"), ("Radial gradient", "4×4", "gradient-dither.png")]
    {
        click(&mut harness, kind);
        click(&mut harness, dither);
        let (from, to) = (at(&harness, 6, 2), at(&harness, 26, 14));
        button(&mut harness, from, true);
        harness.event(Event::PointerMoved(to));
        harness.run();
        save(&mut harness, name);
        button(&mut harness, to, false);
        press(&mut harness, Modifiers::COMMAND, Key::Z);
    }
    click(&mut harness, "What to fill");
    save(&mut harness, "gradient-fill.png");
    press(&mut harness, Modifiers::NONE, Key::Escape);
    press(&mut harness, Modifiers::NONE, Key::I);
    choose(&mut harness, "Pick");
    save(&mut harness, "eyedropper.png");
    press(&mut harness, Modifiers::NONE, Key::Escape);
    choose(&mut harness, "From");
    save(&mut harness, "eyedropper-from.png");
    press(&mut harness, Modifiers::NONE, Key::Escape);
    menu_check(&mut harness, "Repeat Left and Right");
    click(&mut harness, "Tiled mode");
    save(&mut harness, "tiled-across.png");
    click(&mut harness, "Repeat up and down");
    press(&mut harness, Modifiers::NONE, Key::Escape);
    press(&mut harness, Modifiers::NONE, Key::B);
    stroke(&mut harness, (28, 1), (35, 3));
    press(&mut harness, Modifiers::COMMAND, Key::Minus);
    press(&mut harness, Modifiers::COMMAND, Key::Minus);
    harness.event(Event::ModifiersChanged(Modifiers::SHIFT));
    harness.event(Event::PointerMoved(at(&harness, 40, -6)));
    harness.run();
    save(&mut harness, "tiled.png");
    harness.event(Event::ModifiersChanged(Modifiers::NONE));
    press(&mut harness, Modifiers::COMMAND, Key::Z);
    press(&mut harness, Modifiers::COMMAND, Key::Num0);
    for label in ["Repeat Left and Right", "Repeat Up and Down"] {
        menu_check(&mut harness, label);
    }
    press(&mut harness, Modifiers::NONE, Key::B);
    menu_check(&mut harness, "Mirror Left and Right");
    click(&mut harness, "Round brush");
    for _ in 0..6 {
        press(&mut harness, Modifiers::NONE, Key::CloseBracket);
    }
    harness.event(Event::PointerMoved(at(&harness, 9, 16)));
    harness.run();
    save(&mut harness, "symmetry.png");
    menu_check(&mut harness, "Mirror at Rising Diagonal");
    click(&mut harness, "Symmetry");
    save(&mut harness, "symmetry-all.png");
    press(&mut harness, Modifiers::NONE, Key::Escape);
    menu_check(&mut harness, "Mirror at Rising Diagonal");
    menu_check(&mut harness, "Mirror Left and Right");
    click(&mut harness, "Square brush");
    for _ in 0..6 {
        press(&mut harness, Modifiers::NONE, Key::OpenBracket);
    }
    for _ in 0..2 {
        press(&mut harness, Modifiers::COMMAND, Key::Z);
    }
    press(&mut harness, Modifiers::NONE, Key::M);
    stroke(&mut harness, (8, 4), (20, 14));
    click(&mut harness, "Subtract from selection");
    stroke(&mut harness, (15, 10), (28, 20));
    click(&mut harness, "New selection");
    save(&mut harness, "marquee.png");
    press(&mut harness, Modifiers::COMMAND, Key::D);
    press(&mut harness, Modifiers::SHIFT, Key::Q);
    for (x, y) in [(6, 5), (20, 3), (25, 16)] {
        stroke(&mut harness, (x, y), (x, y));
    }
    harness.event(Event::PointerMoved(at(&harness, 12, 20)));
    harness.run();
    save(&mut harness, "polygon.png");
    press(&mut harness, Modifiers::NONE, Key::K);
    stroke(&mut harness, (3, 26), (28, 26));
    stroke(&mut harness, (3, 8), (3, 8));
    harness.event(Event::PointerMoved(at(&harness, 29, 10)));
    harness.run();
    save(&mut harness, "curve.png");
    press(&mut harness, Modifiers::NONE, Key::Escape);
    click(&mut harness, "Ink");
    click(&mut harness, "Alpha Compositing");
    save(&mut harness, "ink-opacity.png");
    click(&mut harness, "Shading");
    for x in [0.0, 26.0, 52.0, 78.0] {
        let below = harness.get_by_label_contains("Click colors in order").rect().left_bottom();
        let swatch = below + Vec2::new(11.0 + x, 16.0);
        button(&mut harness, swatch, true);
        button(&mut harness, swatch, false);
    }
    click(&mut harness, "Save shades");
    save(&mut harness, "ink-shades.png");
    click(&mut harness, "Simple");
    press(&mut harness, Modifiers::NONE, Key::Escape);
    press(&mut harness, Modifiers::SHIFT, Key::B);
    harness.event(Event::PointerMoved(at(&harness, 16, 12)));
    harness.run();
    save(&mut harness, "spray.png");
    press(&mut harness, Modifiers::NONE, Key::R);
    for _ in 0..7 {
        press(&mut harness, Modifiers::NONE, Key::CloseBracket);
    }
    stroke(&mut harness, (8, 7), (20, 11));
    save(&mut harness, "blur.png");
    press(&mut harness, Modifiers::COMMAND, Key::Z);
    press(&mut harness, Modifiers::NONE, Key::R);
    stroke(&mut harness, (8, 7), (20, 11));
    save(&mut harness, "jumble.png");
    press(&mut harness, Modifiers::COMMAND, Key::Z);
    press(&mut harness, Modifiers::NONE, Key::T);
    stroke(&mut harness, (2, 2), (2, 2));
    write(&mut harness, "Agy");
    press(&mut harness, Modifiers::SHIFT, Key::Enter);
    write(&mut harness, "abc");
    press(&mut harness, Modifiers::SHIFT, Key::ArrowLeft);
    save(&mut harness, "text.png");
    click(&mut harness, "Both");
    click(&mut harness, "Smooth edges");
    save(&mut harness, "text-both.png");
    harness.get_by_role_and_label(Role::ComboBox, "Font").click();
    harness.run_steps(12);
    save(&mut harness, "text-fonts.png");
    press(&mut harness, Modifiers::NONE, Key::Escape);
    click(&mut harness, "Fill");
    click(&mut harness, "Smooth edges");
    press(&mut harness, Modifiers::NONE, Key::Escape);
    for _ in 0..7 {
        press(&mut harness, Modifiers::NONE, Key::OpenBracket);
    }
    press(&mut harness, Modifiers::NONE, Key::B);
    press(&mut harness, Modifiers::COMMAND, Key::B);
    let from = at(&harness, 5, 17);
    button(&mut harness, from, true);
    harness.event(Event::PointerMoved(at(&harness, 14, 26)));
    harness.run();
    save(&mut harness, "brush-taking.png");
    let to = at(&harness, 14, 26);
    button(&mut harness, to, false);
    harness.event(Event::PointerMoved(at(&harness, 20, 8)));
    harness.run();
    save(&mut harness, "brush-custom.png");
    click(&mut harness, "Line brush");
    for _ in 0..11 {
        press(&mut harness, Modifiers::NONE, Key::CloseBracket);
    }
    let from = at(&harness, 6, 20);
    button(&mut harness, from, true);
    for (x, y) in [(12, 14), (18, 20), (25, 20)] {
        harness.event(Event::PointerMoved(at(&harness, x, y)));
        harness.run();
    }
    save(&mut harness, "brush-line.png");
    click(&mut harness, "Speed and Pressure");
    for label in ["Size", "Angle", "Color"] {
        harness.get_by_role_and_label(Role::Switch, label).click();
        harness.run();
    }
    save(&mut harness, "speed-settings.png");
    press(&mut harness, Modifiers::NONE, Key::Escape);
    let points = [(3, 27), (5, 26), (9, 23), (15, 18), (21, 13), (25, 8), (27, 6), (28, 5), (28, 4)];
    let start = at(&harness, 3, 27);
    button(&mut harness, start, true);
    for (x, y) in points {
        harness.event(Event::PointerMoved(at(&harness, x, y)));
        harness.step();
    }
    save(&mut harness, "speed-stroke.png");
    let end = at(&harness, 28, 4);
    button(&mut harness, end, false);
    press(&mut harness, Modifiers::COMMAND, Key::Z);
    click(&mut harness, "Stabilizer");
    harness.get_by_role_and_label(Role::Switch, "Even out shaky lines").click();
    harness.run();
    save(&mut harness, "stabilizer-settings.png");
    press(&mut harness, Modifiers::NONE, Key::Escape);
    button(&mut harness, start, true);
    for (x, y) in points {
        harness.event(Event::PointerMoved(at(&harness, x, y)));
        harness.step();
    }
    save(&mut harness, "stabilizer-stroke.png");
    button(&mut harness, end, false);
    press(&mut harness, Modifiers::COMMAND, Key::Z);
    click(&mut harness, "Stabilizer");
    harness.get_by_role_and_label(Role::Switch, "Even out shaky lines").click();
    harness.run();
    press(&mut harness, Modifiers::NONE, Key::Escape);
    click(&mut harness, "Speed and Pressure");
    for label in ["Size", "Angle", "Color"] {
        harness.get_by_role_and_label(Role::Switch, label).click();
        harness.run();
    }
    press(&mut harness, Modifiers::NONE, Key::Escape);
    let to = at(&harness, 25, 20);
    button(&mut harness, to, false);
    press(&mut harness, Modifiers::COMMAND, Key::Z);
    click(&mut harness, "Brushes");
    click(&mut harness, "Free place 2");
    click(&mut harness, "Saved brush 1");
    save(&mut harness, "brush-settings.png");
    press(&mut harness, Modifiers::NONE, Key::Escape);
    click(&mut harness, "Line brush");
    for _ in 0..11 {
        press(&mut harness, Modifiers::NONE, Key::OpenBracket);
    }
    press(&mut harness, Modifiers::NONE, Key::Escape);
    click(&mut harness, "Square brush");
    click(&mut harness, "Polygon Lasso");
    save(&mut harness, "tool-strip.png");
    press(&mut harness, Modifiers::SHIFT, Key::Q);
    for (x, y) in [(6, 5), (20, 3), (25, 16)] {
        stroke(&mut harness, (x, y), (x, y));
    }
    press(&mut harness, Modifiers::NONE, Key::Enter);
    menu(&mut harness, "Edit", "Modify Selection");
    entry(&mut harness, "Expand Selection");
    save(&mut harness, "expand.png");
    click(&mut harness, "Expand");
    harness.get_by_role_and_label(Role::Button, "Edit").click();
    harness.run();
    save(&mut harness, "edit-menu.png");
    press(&mut harness, Modifiers::NONE, Key::Escape);
    press(&mut harness, Modifiers::NONE, Key::M);
    stroke(&mut harness, (1, 1), (1, 1));
    stroke(&mut harness, (1, 1), (1, 1));
    stroke(&mut harness, (8, 4), (20, 14));
    click(&mut harness, "Subtract from selection");
    stroke(&mut harness, (15, 10), (28, 20));
    click(&mut harness, "New selection");
    click(&mut harness, "RotSprite");
    type_into(&mut harness, Role::SpinButton, "Selection angle", "30");
    press(&mut harness, Modifiers::NONE, Key::Enter);
    let sprite = at(&harness, 0, 0);
    let bounds = app(&harness).document().placement().unwrap();
    let corner = bounds.point((0.5, -0.5));
    let scale = at(&harness, 1, 0).x - sprite.x;
    let corner = sprite + Vec2::new(corner.0 as f32 - 0.5, corner.1 as f32 - 0.5) * scale;
    harness.event(Event::PointerMoved(corner + Vec2::new(22.0, -8.0)));
    harness.run();
    save(&mut harness, "turned.png");
    press(&mut harness, Modifiers::COMMAND, Key::Z);
    click(&mut harness, "RotSprite");
    let pos = at(&harness, 10, 6);
    right_click(&mut harness, pos);
    save(&mut harness, "context-selection.png");
    press(&mut harness, Modifiers::NONE, Key::Escape);
    press(&mut harness, Modifiers::NONE, Key::W);
    stroke(&mut harness, (0, 0), (0, 0));
    save(&mut harness, "wand.png");
    press(&mut harness, Modifiers::COMMAND, Key::D);
    press(&mut harness, Modifiers::NONE, Key::B);
    click(&mut harness, "New layer");
    stroke(&mut harness, (8, 14), (14, 18));
    click(&mut harness, "New layer");
    for i in 0..5 {
        press(&mut harness, Modifiers::ALT, Key::N);
        stroke(&mut harness, (12 + 2 * i, 26), (14 + 2 * i, 22));
    }
    save(&mut harness, "timeline.png");
    press(&mut harness, Modifiers::NONE, Key::ArrowLeft);
    press(&mut harness, Modifiers::ALT, Key::B);
    press(&mut harness, Modifiers::NONE, Key::F3);
    harness.event(Event::ModifiersChanged(Modifiers::SHIFT));
    harness.event(Event::PointerMoved(at(&harness, 4, 8)));
    harness.run();
    save(&mut harness, "onion.png");
    harness.event(Event::ModifiersChanged(Modifiers::NONE));
    click(&mut harness, "Onion skin settings");
    save(&mut harness, "onion-settings.png");
    press(&mut harness, Modifiers::NONE, Key::Escape);
    click(&mut harness, "Playback settings");
    save(&mut harness, "playback.png");
    press(&mut harness, Modifiers::NONE, Key::Escape);
    press(&mut harness, Modifiers::ALT, Key::G);
    save(&mut harness, "go-to-frame.png");
    press(&mut harness, Modifiers::NONE, Key::Escape);
    press(&mut harness, Modifiers::NONE, Key::F3);
    press(&mut harness, Modifiers::ALT, Key::C);

    let cels = [("Layer 2", 2), ("Layer 2", 4)].map(|(layer, frame)| cel(&harness, layer, frame));
    drag_to(&mut harness, cels[0], cels[1]);
    menu(&mut harness, "Frame", "Link Cels");
    save(&mut harness, "cels.png");
    menu(&mut harness, "Frame", "Cel Properties…");
    click(&mut harness, "Cel color 2");
    save(&mut harness, "cel-properties.png");
    click(&mut harness, "Apply");
    save(&mut harness, "cel-colors.png");
    press(&mut harness, Modifiers::COMMAND, Key::Z);
    press(&mut harness, Modifiers::ALT, Key::ArrowUp);
    let (from, to) = (cel(&harness, "Layer 2", 3), cel(&harness, "Layer 1", 5));
    button(&mut harness, from, true);
    harness.event(Event::PointerMoved(to));
    harness.run();
    save(&mut harness, "cels-moving.png");
    press(&mut harness, Modifiers::NONE, Key::Escape);
    button(&mut harness, to, false);
    let single = cel(&harness, "Layer 2", 3);
    drag_to(&mut harness, single, single);
    type_into(&mut harness, Role::SpinButton, "Cel", "30");
    press(&mut harness, Modifiers::NONE, Key::Enter);
    let pos = cel(&harness, "Layer 1", 5);
    right_click(&mut harness, pos);
    save(&mut harness, "cels-menu.png");
    press(&mut harness, Modifiers::NONE, Key::Escape);

    harness.get_by_label("File").click();
    harness.run();
    save(&mut harness, "menu.png");

    harness.get_by_label_contains("New…").click();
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
    press(&mut harness, Modifiers::COMMAND, Key::T);
    click(&mut harness, "Untitled.aseprite");
    press(&mut harness, Modifiers::COMMAND, Key::W);
    save(&mut harness, "unsaved.png");
    click(&mut harness, "Cancel");
    click(&mut harness, "Untitled 2.aseprite");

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
    click(&mut harness, "Tag Tag 1");
    let size = harness.ctx.content_rect().size();
    harness.set_size(Vec2::new(860.0, 640.0));
    harness.run();
    type_into(&mut harness, Role::MultilineTextInput, "Text", "Loops until the door opens");
    for index in 1..=4 {
        click(&mut harness, "Add property");
        let field = format!("Name of property {index}");
        type_into(&mut harness, Role::TextInput, &field, &format!("value{index}"));
    }
    save(&mut harness, "tag-small.png");
    click(&mut harness, "Cancel");
    harness.set_size(size);
    harness.run();
    click(&mut harness, "New tag");
    click(&mut harness, "Create");
    save(&mut harness, "tilemap-pixels.png");
    click(&mut harness, "Tiles");
    click(&mut harness, "Flip tile vertically");
    save(&mut harness, "tilemap-tiles.png");
    choose(&mut harness, "Blend");
    save(&mut harness, "blend.png");
    press(&mut harness, Modifiers::NONE, Key::Escape);
    click(&mut harness, "Layer 1");
    harness.get_by_label("Tilemap 1").click_modifiers(Modifiers::SHIFT);
    harness.run();
    save(&mut harness, "layers-several.png");
    right_click_on(&mut harness, "Layer 1");
    save(&mut harness, "layers-menu.png");
    press(&mut harness, Modifiers::NONE, Key::Escape);
    convert_to_indexed(&mut harness);
    click(&mut harness, "Pixels");
    save(&mut harness, "indexed.png");
    press(&mut harness, Modifiers::NONE, Key::S);
    stroke(&mut harness, (70, 5), (100, 25));
    stroke(&mut harness, (10, 5), (62, 35));
    click(&mut harness, "9-slice");
    click(&mut harness, "Pivot");
    save(&mut harness, "slices.png");

    for (effect, name) in [
        ("Replace Color", "replace"),
        ("Invert Colors", "invert"),
        ("Brightness and Contrast", "brightness"),
        ("Hue and Saturation", "hue"),
        ("Color Curve", "curve"),
        ("Outline", "outline"),
        ("Blur, Sharpen and More", "matrix"),
        ("Despeckle", "despeckle"),
    ] {
        menu(&mut harness, "Effects", effect);
        save(&mut harness, &format!("effect-{name}.png"));
        if name == "matrix" {
            click(&mut harness, "9 × 9");
            save(&mut harness, "effect-matrix-large.png");
        }
        press(&mut harness, Modifiers::NONE, Key::Escape);
    }
    menu(&mut harness, "Palette", "Palette Presets");
    save(&mut harness, "palette-presets.png");
    click(&mut harness, "Cancel");
    menu(&mut harness, "Palette", "Palette from Sprite");
    save(&mut harness, "palette-from-sprite.png");
    click(&mut harness, "Cancel");
    press(&mut harness, Modifiers::COMMAND | Modifiers::ALT, Key::I);
    save(&mut harness, "resize-sprite.png");
    click(&mut harness, "Cancel");
    press(&mut harness, Modifiers::NONE, Key::C);
    save(&mut harness, "resize-canvas.png");
    type_into(&mut harness, Role::SpinButton, "Width", "75");
    type_into(&mut harness, Role::SpinButton, "Height", "70");
    save(&mut harness, "resize-canvas-tiles.png");
    click(&mut harness, "Cancel");

    // Sections on their way to other places.
    press(&mut harness, Modifiers::NONE, Key::B);
    let from = section(&harness, "Preview").unwrap();
    let pos = harness.get_by_label("Blend").rect().center() - Vec2::new(0.0, 100.0);
    button(&mut harness, from, true);
    harness.event(Event::PointerMoved(from.lerp(pos, 0.5)));
    harness.run();
    harness.event(Event::PointerMoved(pos));
    harness.run();
    save(&mut harness, "moving-onto.png");
    press(&mut harness, Modifiers::NONE, Key::Escape);
    button(&mut harness, pos, false);
    let (from, to) = (section(&harness, "Layers"), section(&harness, "Palette (indexed)"));
    let (from, to) = (from.unwrap(), to.unwrap() + Vec2::new(0.0, 50.0));
    button(&mut harness, from, true);
    for step in 1..=20 {
        harness.event(Event::PointerMoved(from.lerp(to, step as f32 / 20.0)));
        harness.run();
    }
    save(&mut harness, "moving.png");
    button(&mut harness, to, false);
    save(&mut harness, "moved.png");
    layout_menu(&mut harness, "Reset Layout");
    harness.get_by_role_and_label(Role::Button, "View").click();
    harness.run();
    harness.get_by_role_and_label(Role::CheckBox, "Slices").hover();
    harness.run();
    save(&mut harness, "view.png");
    press(&mut harness, Modifiers::NONE, Key::Escape);
    for menu in ["File", "Edit", "Sprite", "Palette", "Layer", "Frame", "Help", "Layers options"] {
        let button = harness.get_all_by_role(Role::Button).find(|node| {
            let label = node.accesskit_node().label().unwrap_or_default();
            label == menu || (menu.ends_with('%') && label.starts_with(menu))
        });
        button.unwrap().click();
        harness.run();
        save(&mut harness, &format!("menu-{}.png", menu.trim_end_matches('%')));
        press(&mut harness, Modifiers::NONE, Key::Escape);
    }
    press(&mut harness, Modifiers::NONE, Key::Escape);

    // Context menus.
    let context = |harness: &mut Harness<'static, Option<App>>, pos: Pos2, name: &str| {
        right_click(harness, pos);
        save(harness, &format!("context-{name}.png"));
        press(harness, Modifiers::NONE, Key::Escape);
    };
    press(&mut harness, Modifiers::NONE, Key::S);
    let pos = at(&harness, 30, 20);
    context(&mut harness, pos, "slice");
    press(&mut harness, Modifiers::NONE, Key::B);
    context(&mut harness, pos, "canvas");
    press(&mut harness, Modifiers::COMMAND, Key::T);
    let layer = app(&harness).document().active_layer();
    let layer = layer_names(&harness)[layer].clone();
    for (label, name) in [
        (layer.as_str(), "layer"),
        ("Frame 2", "frame"),
        ("Tag Tag 1", "tag"),
        ("Untitled 2.aseprite", "tab"),
        ("Left color", "color"),
    ] {
        let pos = harness.get_by_label(label).rect().center();
        context(&mut harness, pos, name);
    }
    press(&mut harness, Modifiers::COMMAND | Modifiers::ALT, Key::E);
    save(&mut harness, "export-gif.png");
    click(&mut harness, "Cancel");
    press(&mut harness, Modifiers::COMMAND, Key::E);
    save(&mut harness, "export-strip.png");
    choose(&mut harness, "Arrange as");
    entry(&mut harness, "Packed");
    choose(&mut harness, "Limit");
    entry(&mut harness, "Width and height");
    click(&mut harness, "Split layers");
    choose(&mut harness, "Trim");
    entry(&mut harness, "Each frame on its own");
    type_into(&mut harness, Role::SpinButton, "Spacing", "2");
    click(&mut harness, "Hash");
    save(&mut harness, "export-sheet.png");
    click(&mut harness, "Cancel");
    press(&mut harness, Modifiers::COMMAND, Key::Slash);
    save(&mut harness, "shortcuts.png");
    click(&mut harness, "Done");

    click(&mut harness, "Color options");
    harness.get_by_label("Stack with Layers and Slices").hover();
    harness.run();
    save(&mut harness, "picker.png");
    press(&mut harness, Modifiers::NONE, Key::Escape);
    menu(&mut harness, "View", "Light Mode");
    save(&mut harness, "light.png");
    click(&mut harness, "Layers options");
    save(&mut harness, "picker-light.png");
    press(&mut harness, Modifiers::NONE, Key::Escape);
    if section(&harness, "Timeline").is_none() {
        press(&mut harness, Modifiers::COMMAND, Key::T);
    }
    click(&mut harness, "Onion skin settings");
    save(&mut harness, "onion-light.png");
    press(&mut harness, Modifiers::NONE, Key::Escape);
    choose(&mut harness, "Blend");
    save(&mut harness, "blend-light.png");
    press(&mut harness, Modifiers::NONE, Key::Escape);
    menu(&mut harness, "View", "Light Mode");

    // The smallest window the app allows.
    harness.set_size(Vec2::new(860.0, 640.0));
    harness.run();
    harness.key_press_modifiers(Modifiers::COMMAND, Key::Num0);
    harness.run();
    save(&mut harness, "small.png");
    press(&mut harness, Modifiers::COMMAND, Key::R);
    save(&mut harness, "effect-small.png");
    click(&mut harness, "Cancel");
    press(&mut harness, Modifiers::COMMAND, Key::E);
    save(&mut harness, "export-small.png");
}

/// The same for backgrounds and references.
#[test]
fn reference_screenshots() {
    let Some(folder) = std::env::var_os("SQB_SCREENSHOTS") else {
        return;
    };
    let folder = std::path::PathBuf::from(folder);
    std::fs::create_dir_all(&folder).unwrap();
    let save = |harness: &mut Harness<'static, Option<App>>, name: &str| {
        harness.render().unwrap().save(folder.join(name)).unwrap();
    };
    let mut harness = with_reference();
    save(&mut harness, "reference.png");
    click(&mut harness, "Onion skin");
    save(&mut harness, "reference-onion.png");
    // While drawing, only a part of what is around the reference is redrawn.
    click(&mut harness, "Layer 1");
    press(&mut harness, Modifiers::NONE, Key::B);
    stroke(&mut harness, (4, 28), (28, 14));
    save(&mut harness, "reference-stroke.png");
    click(&mut harness, "Background");
    click(&mut harness, "Hide Layer 1");
    save(&mut harness, "background.png");
    click(&mut harness, "Show Layer 1");
    press(&mut harness, Modifiers::SHIFT, Key::F7);
    save(&mut harness, "dim-background.png");
    click(&mut harness, "Layer 1");
    stroke(&mut harness, (4, 20), (28, 24));
    click(&mut harness, "Dimming settings");
    save(&mut harness, "dim-layer.png");
    press(&mut harness, Modifiers::NONE, Key::Escape);
    press(&mut harness, Modifiers::SHIFT, Key::F7);
    click(&mut harness, "Background");
    menu(&mut harness, "Layer", "Convert to Tilemap…");
    save(&mut harness, "convert-to-tilemap.png");
    click(&mut harness, "8");
    click(&mut harness, "Convert");
    save(&mut harness, "converted.png");

    // Colors, texts and properties.
    press(&mut harness, Modifiers::COMMAND, Key::G);
    press(&mut harness, Modifiers::SHIFT, Key::F2);
    click(&mut harness, "Layer color 5");
    click(&mut harness, "Apply");
    click(&mut harness, "Layer 1");
    press(&mut harness, Modifiers::SHIFT, Key::F2);
    save(&mut harness, "layer-properties-empty.png");
    click(&mut harness, "Cancel");
    menu(&mut harness, "Sprite", "Unique Layer IDs");
    press(&mut harness, Modifiers::SHIFT, Key::F2);
    click(&mut harness, "Layer color 2");
    type_into(&mut harness, Role::MultilineTextInput, "Text", "Drawn by hand");
    for (index, (name, kind, value)) in
        [("speed", "Whole Number", "12"), ("sound", "Text", "steps.ogg"), ("solid", "Yes or No", "")].into_iter().enumerate()
    {
        click(&mut harness, "Add property");
        type_into(&mut harness, Role::TextInput, &format!("Name of property {}", index + 1), name);
        choose(&mut harness, &format!("Name of property {}", index + 1));
        harness.get_all_by_label(kind).last().unwrap().click();
        harness.run();
        if !value.is_empty() {
            type_into(&mut harness, Role::TextInput, &format!("Value of property {}", index + 1), value);
        }
    }
    save(&mut harness, "layer-properties.png");
    click(&mut harness, "Apply");
    save(&mut harness, "layer-colors.png");

    let folder = art_folder("previewing");
    open_folder(&mut harness, &folder);
    click_file(&mut harness, "hero.aseprite");
    save(&mut harness, "file-preview.png");
    std::fs::remove_dir_all(&folder).unwrap();
}

/// A folder with a few sprites and a palette in it.
fn art_folder(test: &str) -> std::path::PathBuf {
    let folder = std::env::temp_dir().join(format!("sqb-{test}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(folder.join("enemies")).unwrap();
    let mut sprite = sqb_core::Sprite::new(16, 16);
    for file in ["hero.aseprite", "enemies/bat.aseprite"] {
        std::fs::write(folder.join(file), sqb_core::encode_aseprite(&sprite)).unwrap();
        sprite = sqb_core::Sprite::new(24, 24);
    }
    std::fs::write(folder.join("dusk.hex"), "102030\nff8040\n").unwrap();
    std::fs::write(folder.join("notes.txt"), "x").unwrap();
    folder
}

/// The names in the Files section.
fn files(harness: &Harness<'_, Option<App>>) -> Vec<String> {
    let rows = harness.query_all_by_role(Role::TreeItem);
    rows.filter_map(|row| row.accesskit_node().label()).collect()
}

/// Folders are read in the background.
fn wait_for_files(harness: &mut Harness<'_, Option<App>>, names: &[&str]) {
    for _ in 0..200 {
        harness.run();
        if files(harness) == names {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    assert_eq!(files(harness), names);
}

fn click_file(harness: &mut Harness<'_, Option<App>>, name: &str) {
    harness.get_by_role_and_label(Role::TreeItem, name).click();
    harness.run();
}

/// Opens it in a tab that stays.
fn double_click_file(harness: &mut Harness<'_, Option<App>>, name: &str) {
    let pos = harness.get_by_role_and_label(Role::TreeItem, name).rect().center();
    double_click(harness, pos);
}

fn double_click(harness: &mut Harness<'_, Option<App>>, pos: Pos2) {
    for _ in 0..2 {
        button(harness, pos, true);
        button(harness, pos, false);
    }
}

fn right_click_file(harness: &mut Harness<'_, Option<App>>, name: &str) {
    let pos = harness.get_by_role_and_label(Role::TreeItem, name).rect().center();
    right_click(harness, pos);
}

fn open_folder(harness: &mut Harness<'_, Option<App>>, folder: &std::path::Path) {
    harness.state_mut().as_mut().unwrap().open_folder(folder.to_owned());
    wait_for_files(harness, &["enemies", "dusk.hex", "hero.aseprite"]);
}

#[test]
fn a_folder_shows_and_opens_its_files() {
    let folder = art_folder("folder");
    let mut harness = harness();
    assert!(section(&harness, "Files").is_none());
    open_folder(&mut harness, &folder);
    assert!(section(&harness, "Files").is_some());

    double_click_file(&mut harness, "hero.aseprite");
    click_file(&mut harness, "enemies");
    assert_eq!(files(&harness), ["enemies", "bat.aseprite", "dusk.hex", "hero.aseprite"]);
    click_file(&mut harness, "bat.aseprite");
    assert_eq!(app(&harness).document().sprite().width(), 24);
    // Those that are open already have their tab.
    click_file(&mut harness, "hero.aseprite");
    assert_eq!(tabs(&harness), ["hero.aseprite", "bat.aseprite"]);
    assert_eq!(app(&harness).active_project(), 0);

    click_file(&mut harness, "dusk.hex");
    let palette = app(&harness).document().sprite().palette();
    assert!(palette.contains(&[0xff, 0x80, 0x40, 0xff]) && palette.len() <= 3);
    press(&mut harness, Modifiers::COMMAND, Key::Z);
    assert!(app(&harness).document().sprite().palette().len() > 3);

    click_file(&mut harness, "enemies");
    type_into(&mut harness, Role::TextInput, "Filter files", "bat");
    assert_eq!(files(&harness), ["enemies", "bat.aseprite"]);
    type_into(&mut harness, Role::TextInput, "Filter files", "dragon");
    assert!(files(&harness).is_empty());

    menu(&mut harness, "File", "Close Folder");
    assert!(app(&harness).folder().is_none() && section(&harness, "Files").is_none());
    assert_eq!(app(&harness).project_count(), 2);
    std::fs::remove_dir_all(&folder).unwrap();
}

#[test]
fn resetting_the_layout_keeps_an_open_folder_in_view() {
    let folder = art_folder("reset");
    let mut harness = harness();
    layout_menu(&mut harness, "Reset Layout");
    assert!(section(&harness, "Files").is_none());

    open_folder(&mut harness, &folder);
    let before = section(&harness, "Files");
    layout_menu(&mut harness, "Reset Layout");
    assert_eq!(section(&harness, "Files"), before);
    assert!(files(&harness).contains(&"hero.aseprite".to_owned()));
    // Also if it was hidden.
    menu_check(&mut harness, "Files");
    assert!(section(&harness, "Files").is_none());
    layout_menu(&mut harness, "Reset Layout");
    assert_eq!(section(&harness, "Files"), before);

    menu(&mut harness, "File", "Close Folder");
    layout_menu(&mut harness, "Reset Layout");
    assert!(section(&harness, "Files").is_none());
    std::fs::remove_dir_all(&folder).unwrap();
}

#[test]
fn the_list_follows_the_showing_tab() {
    let folder = art_folder("following");
    let sprite = std::fs::read(folder.join("hero.aseprite")).unwrap();
    std::fs::create_dir_all(folder.join("levels/caves")).unwrap();
    std::fs::write(folder.join("levels/caves/deep.aseprite"), &sprite).unwrap();
    // Enough to need scrolling.
    for number in 10..70 {
        std::fs::write(folder.join(format!("tile {number}.aseprite")), &sprite).unwrap();
    }
    let mut harness = harness();
    harness.state_mut().as_mut().unwrap().open_folder(folder.clone());
    let has = |harness: &Harness<'_, Option<App>>, name: &str| {
        harness.query_by_role_and_label(Role::TreeItem, name).is_some()
    };
    let until = |harness: &mut Harness<'_, Option<App>>, name: &str| {
        for _ in 0..200 {
            if has(harness, name) {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
            harness.run();
        }
        panic!("{name} is not in view");
    };
    until(&mut harness, "hero.aseprite");
    assert!(!has(&harness, "tile 69.aseprite"));
    for file in ["levels/caves/deep.aseprite", "tile 69.aseprite"] {
        harness.state_mut().as_mut().unwrap().open(folder.join(file));
    }
    harness.run();
    until(&mut harness, "tile 69.aseprite");
    assert!(!has(&harness, "deep.aseprite"));

    // The folders around it open again, however they were closed.
    click(&mut harness, "Collapse all folders");
    click(&mut harness, "deep.aseprite");
    until(&mut harness, "deep.aseprite");
    click(&mut harness, "Collapse all folders");
    assert!(!has(&harness, "deep.aseprite"));
    harness.get_by_role_and_label(Role::Tab, "deep.aseprite").click();
    harness.run();
    until(&mut harness, "deep.aseprite");
    // It does not get in the way after that.
    click(&mut harness, "Collapse all folders");
    stroke(&mut harness, (3, 3), (4, 4));
    assert!(!has(&harness, "deep.aseprite"));
    std::fs::remove_dir_all(&folder).unwrap();
}

#[test]
fn all_folders_collapse_at_once() {
    let folder = art_folder("collapse");
    std::fs::create_dir_all(folder.join("enemies/bosses")).unwrap();
    std::fs::copy(folder.join("hero.aseprite"), folder.join("enemies/bosses/dragon.aseprite")).unwrap();
    let mut harness = harness();
    open_folder(&mut harness, &folder);
    let closed = files(&harness);
    click_file(&mut harness, "enemies");
    click_file(&mut harness, "bosses");
    assert!(files(&harness).contains(&"dragon.aseprite".to_owned()));
    if let Some(shots) = std::env::var_os("SQB_SCREENSHOTS") {
        harness.render().unwrap().save(std::path::Path::new(&shots).join("files-open.png")).unwrap();
    }
    click(&mut harness, "Collapse all folders");
    assert_eq!(files(&harness), closed);
    // The ones inside are closed too.
    click_file(&mut harness, "enemies");
    assert!(!files(&harness).contains(&"dragon.aseprite".to_owned()));

    // They can all be opened again as well, from the menu of any folder.
    click_file(&mut harness, "enemies");
    right_click_file(&mut harness, "enemies");
    entry(&mut harness, "Expand Recursively");
    let expected = ["enemies", "bosses", "dragon.aseprite", "bat.aseprite", "dusk.hex", "hero.aseprite"];
    assert_eq!(files(&harness), expected);
    right_click_file(&mut harness, "enemies");
    entry(&mut harness, "Collapse All");
    assert_eq!(files(&harness), closed);
    click_file(&mut harness, "enemies");
    assert!(!files(&harness).contains(&"dragon.aseprite".to_owned()));
    click_file(&mut harness, "enemies");
    // There is nothing to collapse in a closed one.
    right_click_file(&mut harness, "enemies");
    assert!(harness.query_by_label_contains("Collapse All").is_none());
    press(&mut harness, Modifiers::NONE, Key::Escape);
    click(&mut harness, &format!("Folder {}", folder.file_name().unwrap().display()));
    entry(&mut harness, "Expand Recursively");
    assert_eq!(files(&harness), expected);
    std::fs::remove_dir_all(&folder).unwrap();
}

#[test]
fn folders_can_have_colors() {
    let folder = art_folder("colors");
    std::fs::create_dir_all(folder.join("enemies/bosses")).unwrap();
    std::fs::copy(folder.join("hero.aseprite"), folder.join("enemies/bosses/dragon.aseprite")).unwrap();
    let mut harness = harness();
    open_folder(&mut harness, &folder);
    click_file(&mut harness, "enemies");
    click_file(&mut harness, "bosses");
    // How it looks between the name and the end of the row.
    let behind = |harness: &mut Harness<'_, Option<App>>, name: &str| {
        harness.hover_at(Pos2::new(600.0, 300.0));
        harness.run();
        let row = harness.get_by_role_and_label(Role::TreeItem, name).rect();
        let scale = harness.ctx.pixels_per_point();
        let picture = harness.render().unwrap();
        let (x, y) = ((row.right() - 20.0) * scale, (row.center().y + 8.0) * scale);
        picture.get_pixel(x as u32, y as u32).0
    };
    let plain = behind(&mut harness, "hero.aseprite");
    assert_eq!(behind(&mut harness, "bat.aseprite"), plain);

    let choose = |harness: &mut Harness<'_, Option<App>>, name: &str, color: &str| {
        right_click_file(harness, name);
        entry(harness, "Folder Color");
        if let (Some(shots), "Blue") = (std::env::var_os("SQB_SCREENSHOTS"), color) {
            harness.render().unwrap().save(std::path::Path::new(&shots).join("folder-color-menu.png")).unwrap();
        }
        click(harness, color);
    };
    choose(&mut harness, "enemies", "Red");
    let red = behind(&mut harness, "bat.aseprite");
    assert!(red[0] > plain[0] && red != plain);
    assert_ne!(behind(&mut harness, "enemies"), red);
    assert_eq!(behind(&mut harness, "dragon.aseprite"), red);
    assert_eq!(behind(&mut harness, "hero.aseprite"), plain);

    choose(&mut harness, "bosses", "Blue");
    let blue = behind(&mut harness, "dragon.aseprite");
    assert!(blue[2] > red[2]);
    assert_eq!(behind(&mut harness, "bat.aseprite"), red);
    if let Some(shots) = std::env::var_os("SQB_SCREENSHOTS") {
        let shots = std::path::Path::new(&shots);
        harness.render().unwrap().save(shots.join("folder-colors.png")).unwrap();
        menu(&mut harness, "View", "Light Mode");
        harness.render().unwrap().save(shots.join("folder-colors-light.png")).unwrap();
        menu(&mut harness, "View", "Light Mode");
    }

    // They are there again in the next run, also after closing the folder.
    menu(&mut harness, "File", "Close Folder");
    let mut settings = Settings::default();
    eframe::App::save(harness.state_mut().as_mut().unwrap(), &mut settings);
    let mut harness = self::harness();
    harness.state_mut().as_mut().unwrap().restore(&settings);
    open_folder(&mut harness, &folder);
    click_file(&mut harness, "enemies");
    assert_eq!(behind(&mut harness, "bat.aseprite"), red);
    choose(&mut harness, "enemies", "Default");
    assert_eq!(behind(&mut harness, "bat.aseprite"), plain);
    std::fs::remove_dir_all(&folder).unwrap();
}

#[test]
fn looking_through_files_takes_one_tab() {
    let folder = art_folder("previews");
    for (name, size) in [("a", 8), ("b", 12), ("c", 20)] {
        let bytes = sqb_core::encode_aseprite(&sqb_core::Sprite::new(size, size));
        std::fs::write(folder.join(format!("{name}.aseprite")), bytes).unwrap();
    }
    let mut harness = harness();
    harness.state_mut().as_mut().unwrap().open_folder(folder.clone());
    let all = ["enemies", "a.aseprite", "b.aseprite", "c.aseprite", "dusk.hex", "hero.aseprite"];
    wait_for_files(&mut harness, &all);
    let state = |harness: &Harness<'_, Option<App>>| (tabs(harness), app(harness).preview_tab());
    let names = |names: &[&str]| names.iter().map(|name| format!("{name}.aseprite")).collect::<Vec<_>>();

    click_file(&mut harness, "a.aseprite");
    click_file(&mut harness, "b.aseprite");
    assert_eq!(state(&harness), (names(&["b"]), Some(0)));
    assert_eq!(app(&harness).document().sprite().width(), 12);
    // A click on its tab does nothing, two keep it.
    let tab = |harness: &Harness<'_, Option<App>>, name: &str| {
        harness.get_by_role_and_label(Role::Tab, name).rect().center()
    };
    let pos = tab(&harness, "b.aseprite");
    button(&mut harness, pos, true);
    button(&mut harness, pos, false);
    assert_eq!(app(&harness).preview_tab(), Some(0));
    double_click(&mut harness, pos);
    assert_eq!(state(&harness), (names(&["b"]), None));

    // Drawing on it keeps it as well, also after undoing that.
    click_file(&mut harness, "a.aseprite");
    assert_eq!(state(&harness), (names(&["b", "a"]), Some(1)));
    stroke(&mut harness, (1, 1), (3, 3));
    press(&mut harness, Modifiers::COMMAND, Key::Z);
    assert_eq!(state(&harness), (names(&["b", "a"]), None));

    // The next one takes the same place, whichever tab is showing.
    click_file(&mut harness, "c.aseprite");
    click_file(&mut harness, "b.aseprite");
    assert_eq!(state(&harness), (names(&["b", "a", "c"]), Some(2)));
    assert_eq!(app(&harness).active_project(), 0);
    click_file(&mut harness, "hero.aseprite");
    assert_eq!(state(&harness), (names(&["b", "a", "hero"]), Some(2)));
    assert_eq!(app(&harness).active_project(), 2);
    // Dragging it somewhere keeps it there.
    let (from, to) = (tab(&harness, "hero.aseprite"), tab(&harness, "b.aseprite"));
    button(&mut harness, from, true);
    for step in 1..=4 {
        harness.event(Event::PointerMoved(from.lerp(to, step as f32 / 4.0)));
        harness.run();
    }
    button(&mut harness, to, false);
    assert_eq!(state(&harness), (names(&["hero", "b", "a"]), None));
    // And so does the menu, for a file and for a tab.
    right_click_file(&mut harness, "c.aseprite");
    // Not "Open With".
    harness.get_by_role_and_label(Role::Button, "Open").click();
    harness.run();
    assert_eq!(state(&harness), (names(&["hero", "b", "a", "c"]), None));
    std::fs::remove_dir_all(&folder).unwrap();
}

#[test]
fn files_are_made_and_renamed_in_the_folder() {
    let folder = art_folder("making");
    let mut harness = harness();
    open_folder(&mut harness, &folder);

    click(&mut harness, "New sprite in folder");
    click(&mut harness, "64");
    click(&mut harness, "Create");
    let all = ["enemies", "dusk.hex", "hero.aseprite", "Untitled.aseprite"];
    wait_for_files(&mut harness, &all);
    assert_eq!(tabs(&harness), ["Untitled.aseprite"]);
    // Its name can be typed right away, without running shortcuts.
    let tool = app(&harness).tool();
    let rename = |harness: &mut Harness<'_, Option<App>>, name: &str, last: Key| {
        press(harness, Modifiers::COMMAND, Key::A);
        harness.event(Event::Text(name.to_owned()));
        harness.run();
        press(harness, Modifiers::NONE, last);
    };
    rename(&mut harness, "tree", Key::Enter);
    wait_for_files(&mut harness, &["enemies", "dusk.hex", "hero.aseprite", "tree.aseprite"]);
    assert_eq!(tabs(&harness), ["tree.aseprite"]);
    assert_eq!(app(&harness).tool(), tool);
    assert!(!app(&harness).is_playing());

    right_click_file(&mut harness, "enemies");
    entry(&mut harness, "New Folder");
    let all = ["enemies", "New Folder", "bat.aseprite", "dusk.hex", "hero.aseprite", "tree.aseprite"];
    wait_for_files(&mut harness, &all);
    rename(&mut harness, "bosses", Key::Escape);
    assert!(folder.join("enemies/New Folder").is_dir());
    right_click_file(&mut harness, "New Folder");
    entry(&mut harness, "Rename");
    harness.run();
    rename(&mut harness, "bosses", Key::Enter);
    assert!(folder.join("enemies/bosses").is_dir());

    // Nothing goes to the trash without asking.
    right_click_file(&mut harness, "hero.aseprite");
    entry(&mut harness, "Move to Trash");
    click(&mut harness, "Cancel");
    assert!(folder.join("hero.aseprite").exists());
    std::fs::remove_dir_all(&folder).unwrap();
}

#[derive(Default)]
struct Settings(std::collections::HashMap<String, String>);

impl eframe::Storage for Settings {
    fn get_string(&self, key: &str) -> Option<String> {
        self.0.get(key).cloned()
    }

    fn set_string(&mut self, key: &str, value: String) {
        self.0.insert(key.to_owned(), value);
    }

    fn remove_string(&mut self, key: &str) {
        self.0.remove(key);
    }

    fn flush(&mut self) {}
}

/// Clicks a file with keys held.
fn click_file_with(harness: &mut Harness<'_, Option<App>>, name: &str, modifiers: Modifiers) {
    let pos = harness.get_by_role_and_label(Role::TreeItem, name).rect().center();
    harness.event(Event::ModifiersChanged(modifiers));
    for pressed in [true, false] {
        harness.event(Event::PointerMoved(pos));
        harness.event(Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers });
        harness.run();
    }
    harness.event(Event::ModifiersChanged(Modifiers::NONE));
    harness.run();
}

/// The names of the selected files.
fn chosen(harness: &Harness<'_, Option<App>>) -> Vec<String> {
    let names = app(harness).selected_files().iter().map(|path| path.file_name().unwrap());
    names.map(|name| name.to_string_lossy().into_owned()).collect()
}

fn shot(harness: &mut Harness<'_, Option<App>>, name: &str) {
    if let Some(shots) = std::env::var_os("SQB_SCREENSHOTS") {
        harness.render().unwrap().save(std::path::Path::new(&shots).join(name)).unwrap();
    }
}

/// With two more files, whose names are the other way around.
fn several_files(test: &str) -> (Harness<'static, Option<App>>, std::path::PathBuf) {
    let folder = art_folder(test);
    for name in ["file test", "test file"] {
        std::fs::copy(folder.join("hero.aseprite"), folder.join(format!("{name}.aseprite"))).unwrap();
    }
    let mut harness = harness();
    harness.state_mut().as_mut().unwrap().open_folder(folder.clone());
    wait_for_files(&mut harness, &SEVERAL_FILES);
    (harness, folder)
}

const SEVERAL_FILES: [&str; 5] = ["enemies", "dusk.hex", "file test.aseprite", "hero.aseprite", "test file.aseprite"];

#[test]
fn selecting_and_renaming_several_files() {
    let (mut harness, folder) = several_files("several");
    // A click alone opens it. More are added without opening them.
    click_file(&mut harness, "file test.aseprite");
    harness.run();
    assert_eq!((chosen(&harness), tabs(&harness)), (vec!["file test.aseprite".to_owned()], vec!["file test.aseprite".to_owned()]));
    click_file_with(&mut harness, "test file.aseprite", Modifiers::COMMAND);
    assert_eq!(chosen(&harness), ["file test.aseprite", "test file.aseprite"]);
    assert_eq!(tabs(&harness).len(), 1);
    // A range starts where the last click was, and can be made shorter.
    click_file_with(&mut harness, "enemies", Modifiers::SHIFT);
    assert_eq!(chosen(&harness), SEVERAL_FILES);
    click_file_with(&mut harness, "hero.aseprite", Modifiers::SHIFT);
    assert_eq!(chosen(&harness), ["hero.aseprite", "test file.aseprite"]);
    click_file_with(&mut harness, "hero.aseprite", Modifiers::COMMAND);
    click_file_with(&mut harness, "file test.aseprite", Modifiers::COMMAND);
    assert_eq!(chosen(&harness), ["file test.aseprite", "test file.aseprite"]);

    right_click_file(&mut harness, "test file.aseprite");
    shot(&mut harness, "files-menu.png");
    entry(&mut harness, "Rename 2 Items");
    harness.run();
    harness.event(Event::Text("new_file.aseprite".into()));
    harness.run();
    shot(&mut harness, "files-rename.png");
    press(&mut harness, Modifiers::NONE, Key::Enter);
    let renamed = ["enemies", "dusk.hex", "hero.aseprite", "new_file_1.aseprite", "new_file_2.aseprite"];
    wait_for_files(&mut harness, &renamed);
    harness.run();
    assert_eq!(chosen(&harness), renamed[3..]);
    assert_eq!(tabs(&harness), ["new_file_1.aseprite"]);
    press(&mut harness, Modifiers::COMMAND, Key::Z);
    wait_for_files(&mut harness, &SEVERAL_FILES);
    press(&mut harness, Modifiers::COMMAND | Modifiers::SHIFT, Key::Z);
    wait_for_files(&mut harness, &renamed);

    // Once something is drawn, the keys are for that.
    stroke(&mut harness, (3, 3), (5, 3));
    press(&mut harness, Modifiers::COMMAND, Key::Z);
    assert!(app(&harness).document().active_cel().is_blank());
    wait_for_files(&mut harness, &renamed);

    // Copies go next to the originals.
    click_file_with(&mut harness, "hero.aseprite", Modifiers::COMMAND);
    click_file_with(&mut harness, "dusk.hex", Modifiers::SHIFT);
    harness.event(Event::Copy);
    harness.run();
    let text = ["dusk.hex", "hero.aseprite"].map(|name| folder.join(name).display().to_string()).join("\n");
    harness.event(Event::Paste(text));
    harness.run();
    wait_for_files(&mut harness, &[
        "enemies", "dusk 2.hex", "dusk.hex", "hero 2.aseprite", "hero.aseprite", "new_file_1.aseprite", "new_file_2.aseprite",
    ]);
    // Everything can be selected, and nothing goes to the trash without asking.
    press(&mut harness, Modifiers::COMMAND, Key::A);
    harness.run();
    assert_eq!(chosen(&harness).len(), 7);
    press(&mut harness, Modifiers::NONE, Key::Delete);
    harness.get_by_label("Move 7 items to the trash?");
    shot(&mut harness, "files-trash.png");
    click(&mut harness, "Cancel");
    assert!(folder.join("hero 2.aseprite").exists());
    std::fs::remove_dir_all(&folder).unwrap();
}

#[test]
fn dragging_files_to_a_folder() {
    let (mut harness, folder) = several_files("dragging");
    let row = |harness: &Harness<'_, Option<App>>, name: &str| {
        harness.get_by_role_and_label(Role::TreeItem, name).rect().center()
    };
    let drag = |harness: &mut Harness<'_, Option<App>>, name: &str, to: Pos2, picture: &str| {
        let from = row(harness, name);
        button(harness, from, true);
        for step in 1..=4 {
            harness.event(Event::PointerMoved(from.lerp(to, step as f32 / 4.0)));
            harness.run();
        }
        shot(harness, picture);
        button(harness, to, false);
    };
    click_file_with(&mut harness, "file test.aseprite", Modifiers::COMMAND);
    click_file_with(&mut harness, "hero.aseprite", Modifiers::SHIFT);
    let to = row(&harness, "enemies");
    drag(&mut harness, "hero.aseprite", to, "files-drag.png");
    click(&mut harness, "Cancel");
    assert!(folder.join("hero.aseprite").exists());

    drag(&mut harness, "hero.aseprite", to, "files-drag.png");
    click(&mut harness, "Don't ask again");
    shot(&mut harness, "files-move.png");
    press(&mut harness, Modifiers::NONE, Key::Enter);
    let moved = ["enemies", "bat.aseprite", "file test.aseprite", "hero.aseprite", "dusk.hex", "test file.aseprite"];
    wait_for_files(&mut harness, &moved);
    press(&mut harness, Modifiers::COMMAND, Key::Z);
    let back = ["enemies", "bat.aseprite", "dusk.hex", "file test.aseprite", "hero.aseprite", "test file.aseprite"];
    wait_for_files(&mut harness, &back);

    // The next time it moves right away. Escape still cancels.
    let (from, to) = (row(&harness, "dusk.hex"), row(&harness, "bat.aseprite"));
    button(&mut harness, from, true);
    harness.event(Event::PointerMoved(to));
    harness.run();
    press(&mut harness, Modifiers::NONE, Key::Escape);
    button(&mut harness, to, false);
    assert!(folder.join("dusk.hex").exists());
    drag(&mut harness, "dusk.hex", to, "files-drag-one.png");
    wait_for_files(&mut harness, &["enemies", "bat.aseprite", "dusk.hex", "file test.aseprite", "hero.aseprite", "test file.aseprite"]);
    assert!(folder.join("enemies/dusk.hex").exists());
    // Next to all others is the open folder itself.
    let below = row(&harness, "test file.aseprite") + Vec2::new(0.0, 40.0);
    drag(&mut harness, "bat.aseprite", below, "files-drag-out.png");
    assert!(folder.join("bat.aseprite").exists());

    let mut settings = Settings::default();
    eframe::App::save(harness.state_mut().as_mut().unwrap(), &mut settings);
    assert!(settings.0["preferences"].contains("moves_files_without_asking\":true"), "{}", settings.0["preferences"]);
    std::fs::remove_dir_all(&folder).unwrap();
}

#[test]
fn dragging_files_to_the_tabs_opens_them() {
    let (mut harness, folder) = several_files("dropping");
    let drag = |harness: &mut Harness<'_, Option<App>>, name: &str, to: Pos2, picture: &str| {
        let from = harness.get_by_role_and_label(Role::TreeItem, name).rect().center();
        button(harness, from, true);
        for step in 1..=4 {
            harness.event(Event::PointerMoved(from.lerp(to, step as f32 / 4.0)));
            harness.run();
        }
        shot(harness, picture);
        button(harness, to, false);
        harness.run();
    };
    let tab = |harness: &Harness<'_, Option<App>>, name: &str| {
        harness.get_by_role_and_label(Role::Tab, name).rect()
    };
    // Into the empty bar. What is no sprite is left out.
    let bar = harness.get_by_label("New sprite").rect().center() + Vec2::new(200.0, 0.0);
    click_file_with(&mut harness, "dusk.hex", Modifiers::COMMAND);
    click_file_with(&mut harness, "hero.aseprite", Modifiers::SHIFT);
    drag(&mut harness, "hero.aseprite", bar, "files-open.png");
    assert_eq!(tabs(&harness), ["file test.aseprite", "hero.aseprite"]);
    assert_eq!(app(&harness).preview_tab(), None);

    // Between two others, and one that is open already moves there.
    let between = tab(&harness, "hero.aseprite").left_center() + Vec2::new(4.0, 0.0);
    drag(&mut harness, "test file.aseprite", between, "files-open-between.png");
    assert_eq!(tabs(&harness), ["file test.aseprite", "test file.aseprite", "hero.aseprite"]);
    assert_eq!(app(&harness).active_project(), 1);
    let first = tab(&harness, "file test.aseprite").left_center() + Vec2::new(4.0, 0.0);
    drag(&mut harness, "hero.aseprite", first, "files-open-first.png");
    assert_eq!(tabs(&harness), ["hero.aseprite", "file test.aseprite", "test file.aseprite"]);
    assert_eq!(app(&harness).active_project(), 0);

    // Nothing was moved, and what cannot be opened does nothing.
    drag(&mut harness, "dusk.hex", first, "files-open-none.png");
    assert_eq!(tabs(&harness).len(), 3);
    assert!(folder.join("dusk.hex").exists() && folder.join("hero.aseprite").exists());

    // Near the end of the bar, it goes on to tabs that are out of view.
    for number in 0..8 {
        let file = folder.join(format!("enemies/more {number}.aseprite"));
        std::fs::copy(folder.join("hero.aseprite"), &file).unwrap();
        harness.state_mut().as_mut().unwrap().open(file);
    }
    harness.run();
    let start = Pos2::new(300.0, first.y);
    let from = harness.get_by_role_and_label(Role::TreeItem, "test file.aseprite").rect().center();
    let before = tab(&harness, "more 7.aseprite").left();
    button(&mut harness, from, true);
    for at in [from.lerp(start, 0.5), Pos2::new(first.x - 2.0, first.y)] {
        harness.event(Event::PointerMoved(at));
        harness.run_steps(8);
    }
    assert!(tab(&harness, "more 7.aseprite").left() > before);
    press(&mut harness, Modifiers::NONE, Key::Escape);
    button(&mut harness, first, false);
    assert_eq!(tabs(&harness).len(), 11);
    std::fs::remove_dir_all(&folder).unwrap();
}

#[test]
fn the_folder_and_its_tabs_come_back() {
    let folder = art_folder("session");
    let mut settings = Settings::default();
    let mut first = harness();
    open_folder(&mut first, &folder);
    click_file(&mut first, "enemies");
    double_click_file(&mut first, "bat.aseprite");
    click_file(&mut first, "hero.aseprite");
    click_file(&mut first, "bat.aseprite");
    eframe::App::save(first.state_mut().as_mut().unwrap(), &mut settings);

    let restored = |settings: &Settings| {
        let mut harness = harness();
        harness.state_mut().as_mut().unwrap().restore(settings);
        harness.run();
        harness
    };
    let mut second = restored(&settings);
    wait_for_files(&mut second, &["enemies", "bat.aseprite", "dusk.hex", "hero.aseprite"]);
    assert_eq!(tabs(&second), ["bat.aseprite", "hero.aseprite"]);
    assert_eq!(app(&second).active_project(), 0);
    assert_eq!(app(&second).preview_tab(), Some(1));

    // The one that was showing may have had no file yet. Then it is the last one.
    let session = settings.0["folder"].clone();
    let (start, _) = session.split_once("active:").unwrap();
    settings.0.insert("folder".into(), format!("{start}active:None)"));
    assert_eq!(app(&restored(&settings)).active_project(), 1);

    // What is gone by then is left out without a word.
    std::fs::remove_file(folder.join("enemies/bat.aseprite")).unwrap();
    let third = restored(&settings);
    assert_eq!(tabs(&third), ["hero.aseprite"]);
    std::fs::remove_dir_all(&folder).unwrap();
    let fourth = restored(&settings);
    assert!(app(&fourth).folder().is_none());
    assert_eq!(app(&fourth).project_count(), 1);
}

#[test]
fn the_folder_waits_when_the_app_is_started_for_a_file() {
    let (folder, elsewhere) = (art_folder("waiting"), art_folder("waiting-elsewhere"));
    let given = elsewhere.join("hero.aseprite");
    let mut first = harness();
    open_folder(&mut first, &folder);
    double_click_file(&mut first, "hero.aseprite");
    let save = |harness: &mut Harness<'_, Option<App>>| {
        let mut settings = Settings::default();
        eframe::App::save(harness.state_mut().as_mut().unwrap(), &mut settings);
        settings
    };
    let start = |settings: &Settings, given: &[std::path::PathBuf]| {
        let mut harness = harness();
        let app = harness.state_mut().as_mut().unwrap();
        app.expect(given);
        app.restore(settings);
        app.use_start_page();
        app.open_given(given.to_vec());
        harness.run();
        harness
    };
    let filter = |harness: &Harness<'_, Option<App>>| harness.query_by_label("Filter files").is_some();
    let settings = save(&mut first);
    assert!(filter(&first));

    // Only the file is there. Closing it offers the folder, and does not open it.
    let mut second = start(&settings, std::slice::from_ref(&given));
    assert_eq!(app(&second).folder(), None);
    assert!(tabs(&second) == ["hero.aseprite"] && !filter(&second));
    let kept = save(&mut second);
    press(&mut second, Modifiers::COMMAND, Key::W);
    assert!(app(&second).shows_start_page() && app(&second).folder().is_none());
    second.get_by_label_contains("Continue in").click();
    second.run();
    assert_eq!(app(&second).folder(), Some(folder.as_path()));
    assert!(tabs(&second) == ["hero.aseprite"] && filter(&second));

    // The next run has it again, however the one in between ended.
    let third = start(&kept, &[]);
    assert_eq!(app(&third).folder(), Some(folder.as_path()));
    assert!(tabs(&third) == ["hero.aseprite"] && filter(&third));

    // A palette is for what was there, and a folder takes its place.
    let palette = start(&settings, &[elsewhere.join("dusk.hex")]);
    assert_eq!(app(&palette).folder(), Some(folder.as_path()));
    let mut other = start(&settings, &[given, elsewhere.clone()]);
    assert_eq!(app(&other).folder(), Some(elsewhere.as_path()));
    menu(&mut other, "File", "Close Folder");
    let last = save(&mut other);
    assert_eq!(app(&start(&last, &[])).folder(), None);
    for folder in [folder, elsewhere] {
        std::fs::remove_dir_all(folder).unwrap();
    }
}

#[test]
fn closed_tabs_know_what_became_of_their_files() {
    let folder = art_folder("closed");
    let mut harness = harness();
    let (hero, moved) = (folder.join("hero.aseprite"), folder.join("knight.aseprite"));
    let open = |harness: &mut Harness<'static, Option<App>>, path: &std::path::Path| {
        harness.state_mut().as_mut().unwrap().open(path.to_owned());
        harness.run();
    };
    let shift = Modifiers::COMMAND | Modifiers::SHIFT;
    open(&mut harness, &hero);
    press(&mut harness, Modifiers::COMMAND, Key::W);
    // It has a tab again already.
    open(&mut harness, &hero);
    press(&mut harness, shift, Key::T);
    assert_eq!(tabs(&harness), ["hero.aseprite"]);
    // The same with changes, which must not end up in the same file.
    stroke(&mut harness, (1, 1), (5, 5));
    press(&mut harness, Modifiers::COMMAND, Key::W);
    click(&mut harness, "Don't Save");
    open(&mut harness, &hero);
    press(&mut harness, shift, Key::T);
    assert_eq!(app(&harness).project_count(), 2);
    assert!(app(&harness).document().is_modified());
    press(&mut harness, shift, Key::W);
    click(&mut harness, "Don't Save");

    // Changed by another program in the meantime.
    let larger = sqb_core::Sprite::new(48, 48);
    std::fs::write(&hero, sqb_core::encode_aseprite(&larger)).unwrap();
    press(&mut harness, shift, Key::T);
    click(&mut harness, "Reload");
    assert_eq!(app(&harness).document().sprite().width(), 48);
    press(&mut harness, Modifiers::COMMAND, Key::W);
    // Gone: what was in it is only here now.
    std::fs::rename(&hero, &moved).unwrap();
    press(&mut harness, shift, Key::T);
    assert_eq!(app(&harness).document().sprite().width(), 48);
    assert!(app(&harness).document().is_modified());
    std::fs::remove_dir_all(&folder).unwrap();
}

#[test]
fn recent_files_and_folders_are_in_the_menu() {
    let folder = art_folder("recent");
    let mut harness = harness();
    harness.get_by_role_and_label(Role::Button, "File").click();
    harness.run();
    assert!(harness.get_by_label_contains("Open Recent").accesskit_node().is_disabled());
    press(&mut harness, Modifiers::NONE, Key::Escape);

    open_folder(&mut harness, &folder);
    // Those that were only looked at are not in there.
    click_file(&mut harness, "hero.aseprite");
    press(&mut harness, Modifiers::COMMAND, Key::W);
    harness.get_by_role_and_label(Role::Button, "File").click();
    harness.run();
    harness.get_by_label_contains("Open Recent").hover();
    harness.run();
    assert!(harness.query_by_role_and_label(Role::Button, "hero.aseprite").is_none());
    press(&mut harness, Modifiers::NONE, Key::Escape);
    press(&mut harness, Modifiers::NONE, Key::Escape);
    double_click_file(&mut harness, "hero.aseprite");
    press(&mut harness, Modifiers::COMMAND, Key::W);
    menu(&mut harness, "File", "Close Folder");
    let recent = |harness: &mut Harness<'_, Option<App>>, name: &str| {
        menu(harness, "File", "Open Recent");
        harness.get_by_role_and_label(Role::Button, name).click();
        harness.run();
    };
    recent(&mut harness, "hero.aseprite");
    assert_eq!(tabs(&harness), ["hero.aseprite"]);
    let name = folder.file_name().unwrap().to_str().unwrap();
    recent(&mut harness, name);
    assert_eq!(app(&harness).folder(), Some(folder.as_path()));
    // None are kept if there is to be no list.
    let mut without = next_run(&mut harness);
    settings(&mut without, "Files");
    type_into(&mut without, Role::SpinButton, "Recent files and folders", "0");
    assert!(without.get_by_label("Clear Recent Files").accesskit_node().is_disabled());

    // One that is gone says so and leaves the list.
    press(&mut harness, Modifiers::COMMAND, Key::W);
    std::fs::remove_file(folder.join("hero.aseprite")).unwrap();
    recent(&mut harness, "hero.aseprite");
    click(&mut harness, "OK");
    menu(&mut harness, "File", "Open Recent");
    assert!(harness.query_by_role_and_label(Role::Button, "hero.aseprite").is_none());
    std::fs::remove_dir_all(&folder).unwrap();
}

#[test]
fn a_start_page_is_there_while_nothing_is_open() {
    let folder = art_folder("start-page");
    let backups = Folder::new("start-page-backups");
    left_backups(&backups);
    let mut harness = harness();
    // Without being asked for, there is a sprite to draw on.
    assert!(!app(&harness).shows_start_page() && harness.query_by_label("Open File…").is_none());
    harness.state_mut().as_mut().unwrap().use_start_page();
    harness.run();
    assert!(app(&harness).shows_start_page() && tabs(&harness).is_empty());
    harness.get_by_label_contains("you open are listed here");
    shot(&mut harness, "start-page-empty.png");
    // It has no sprite to draw on.
    harness.drag_at(eframe::egui::pos2(600.0, 480.0));
    harness.drop_at(eframe::egui::pos2(640.0, 480.0));
    harness.run();
    assert!(app(&harness).shows_start_page());

    click(&mut harness, "New Sprite…");
    click(&mut harness, "Create");
    assert!(!app(&harness).shows_start_page() && tabs(&harness).len() == 1);
    press(&mut harness, Modifiers::COMMAND, Key::W);
    assert!(app(&harness).shows_start_page());
    // A second view needs the sprite, even if that is still empty.
    menu(&mut harness, "View", "Show on Canvas");
    click(&mut harness, "Duplicate View");
    assert!(!app(&harness).shows_start_page() && tabs(&harness).len() == 2);
    press(&mut harness, Modifiers::COMMAND, Key::W);
    assert!(app(&harness).shows_start_page());
    // What was closed can come back.
    press(&mut harness, Modifiers::COMMAND | Modifiers::SHIFT, Key::T);
    assert!(!app(&harness).shows_start_page());
    press(&mut harness, Modifiers::COMMAND, Key::W);

    harness.state_mut().as_mut().unwrap().open_folder(folder.clone());
    for file in ["hero.aseprite", "enemies/bat.aseprite"] {
        harness.state_mut().as_mut().unwrap().open(folder.join(file));
        harness.run();
        press(&mut harness, Modifiers::COMMAND, Key::W);
    }
    menu(&mut harness, "File", "Close Folder");
    shot(&mut harness, "start-page.png");
    harness.get_by_role_and_label(Role::Button, "bat.aseprite").click();
    harness.run();
    assert_eq!(tabs(&harness), ["bat.aseprite"]);
    press(&mut harness, Modifiers::COMMAND, Key::W);
    let name = folder.file_name().unwrap().to_str().unwrap();
    harness.get_by_role_and_label(Role::Button, name).click();
    harness.run();
    assert_eq!(app(&harness).folder(), Some(folder.as_path()));
    menu(&mut harness, "File", "Close Folder");

    // One that is gone says so and leaves the list.
    std::fs::remove_file(folder.join("hero.aseprite")).unwrap();
    harness.get_by_role_and_label(Role::Button, "hero.aseprite").click();
    harness.run();
    click(&mut harness, "OK");
    assert!(harness.query_by_role_and_label(Role::Button, "hero.aseprite").is_none());

    // Unsaved work that was put off.
    assert!(harness.query_by_label("Recover Unsaved Work…").is_none());
    harness.state_mut().as_mut().unwrap().use_backups(backups.0.clone());
    harness.run();
    press(&mut harness, Modifiers::NONE, Key::Escape);
    shot(&mut harness, "start-page-recovery.png");
    click(&mut harness, "Recover Unsaved Work…");
    harness.get_by_label("Recover unsaved work?");
    press(&mut harness, Modifiers::NONE, Key::Escape);

    // The box on the page turns it off once something is opened, so it can be taken back.
    let label = "Show this page when nothing is open";
    click(&mut harness, label);
    shot(&mut harness, "start-page-off.png");
    assert!(app(&harness).shows_start_page());
    click(&mut harness, label);
    let close_new = |harness: &mut Harness<'_, Option<App>>| {
        press(harness, Modifiers::COMMAND, Key::N);
        click(harness, "Create");
        press(harness, Modifiers::COMMAND, Key::W);
    };
    close_new(&mut harness);
    assert!(app(&harness).shows_start_page());
    click(&mut harness, label);
    let mut later = next_run(&mut harness);
    later.state_mut().as_mut().unwrap().use_start_page();
    later.run();
    assert!(!app(&later).shows_start_page());
    close_new(&mut harness);
    assert!(!app(&harness).shows_start_page());
    menu(&mut harness, "File", "Settings…");
    click(&mut harness, "Start page");
    click(&mut harness, "Done");
    assert!(app(&harness).shows_start_page());

    // The settings do it right away, also for the next run.
    menu(&mut harness, "File", "Settings…");
    click(&mut harness, "Start page");
    shot(&mut harness, "start-page-settings.png");
    click(&mut harness, "Done");
    assert!(!app(&harness).shows_start_page() && tabs(&harness).len() == 1);
    let mut settings = Settings::default();
    eframe::App::save(harness.state_mut().as_mut().unwrap(), &mut settings);
    let mut next = App::new(&harness.ctx);
    next.restore(&settings);
    next.use_start_page();
    *harness.state_mut() = Some(next);
    harness.run();
    assert!(!app(&harness).shows_start_page());
    std::fs::remove_dir_all(&folder).unwrap();
}

#[test]
fn files_can_be_opened_with_other_programs() {
    // Tests have none, and nothing to start them with.
    let folder = art_folder("open-with");
    let mut harness = harness();
    menu(&mut harness, "File", "Open With");
    assert!(harness.get_by_label("Default App").accesskit_node().is_disabled());
    press(&mut harness, Modifiers::NONE, Key::Escape);
    press(&mut harness, Modifiers::NONE, Key::Escape);
    open_folder(&mut harness, &folder);
    right_click_file(&mut harness, "dusk.hex");
    entry(&mut harness, "Open With");
    assert!(!harness.get_by_label("Other App…").accesskit_node().is_disabled());
    shot(&mut harness, "open-with.png");
    press(&mut harness, Modifiers::NONE, Key::Escape);
    press(&mut harness, Modifiers::NONE, Key::Escape);
    double_click_file(&mut harness, "hero.aseprite");
    menu(&mut harness, "File", "Open With");
    shot(&mut harness, "open-with-file.png");
    // It says so if it does not work.
    click(&mut harness, "Default App");
    harness.get_by_label_contains("Could not open");
    std::fs::remove_dir_all(&folder).unwrap();
}

/// Goes to another program and back.
fn look_away(harness: &mut Harness<'_, Option<App>>) {
    for focused in [false, true] {
        harness.input_mut().focused = focused;
        harness.run();
    }
}

#[test]
fn changes_by_other_programs_are_noticed() {
    let folder = art_folder("outside");
    let hero = folder.join("hero.aseprite");
    let write = |size| {
        let sprite = sqb_core::Sprite::new(size, size);
        std::fs::write(&hero, sqb_core::encode_aseprite(&sprite)).unwrap();
    };
    let width = |harness: &Harness<'_, Option<App>>| app(harness).document().sprite().width();
    let mut harness = harness();
    harness.state_mut().as_mut().unwrap().open(hero.clone());
    harness.run();
    look_away(&mut harness);
    assert!(harness.query_by_label("Reload").is_none());

    stroke(&mut harness, (1, 1), (5, 5));
    write(20);
    look_away(&mut harness);
    click(&mut harness, "Reload");
    assert!(width(&harness) == 20 && !app(&harness).document().is_modified());
    press(&mut harness, Modifiers::COMMAND, Key::Z);
    assert!(width(&harness) == 16 && app(&harness).document().is_modified());
    press(&mut harness, Modifiers::COMMAND | Modifiers::SHIFT, Key::Z);
    assert_eq!(width(&harness), 20);

    // Keeping it needs saving, which then needs no other question.
    write(24);
    look_away(&mut harness);
    click(&mut harness, "Keep This Version");
    assert!(width(&harness) == 20 && app(&harness).document().is_modified());
    look_away(&mut harness);
    assert!(harness.query_by_label("Reload").is_none());
    press(&mut harness, Modifiers::COMMAND, Key::S);
    assert!(!app(&harness).document().is_modified());

    // Tabs in the back wait until they are gone to.
    new_sprite(&mut harness, "64");
    write(28);
    look_away(&mut harness);
    assert!(harness.query_by_label("Reload").is_none());
    click(&mut harness, "hero.aseprite");
    click(&mut harness, "Reload");
    assert_eq!(width(&harness), 28);

    // Changed while in front: closing and saving goes on after the question.
    stroke(&mut harness, (1, 1), (5, 5));
    write(32);
    press(&mut harness, Modifiers::COMMAND, Key::W);
    click(&mut harness, "Save changes");
    click(&mut harness, "Replace");
    assert!(!tabs(&harness).contains(&"hero.aseprite".to_owned()));
    let saved = sqb_core::decode_aseprite(&std::fs::read(&hero).unwrap()).unwrap();
    assert_eq!(saved.sprite.width(), 28);
    std::fs::remove_dir_all(&folder).unwrap();
}

#[test]
fn help_has_pages_on_the_web_and_what_the_app_is() {
    let opened = |harness: &Harness<'_, Option<App>>| {
        harness.output().platform_output.commands.iter().find_map(|command| match command {
            OutputCommand::OpenUrl(page) => Some((page.url.clone(), page.new_tab)),
            _ => None,
        })
    };
    let mut harness = harness();
    for (item, page) in [
        ("User Guide", "https://github.com/supacode/sqribu#user-guide"),
        ("Release Notes", "https://github.com/supacode/sqribu/releases"),
    ] {
        harness.get_by_label("Help").click();
        harness.run();
        harness.get_by_label_contains(item).click();
        let mut found = None;
        for _ in 0..5 {
            harness.step();
            found = found.or_else(|| opened(&harness));
        }
        // In the tab of the app, the work would be gone.
        assert_eq!(found, Some((page.to_owned(), true)));
    }

    menu(&mut harness, "Help", "About Sqribu");
    let version = format!("Version {}", env!("CARGO_PKG_VERSION"));
    harness.get_by_label_contains(&version);
    harness.get_by_label("Copy version").click();
    let mut text = None;
    for _ in 0..5 {
        harness.step();
        text = text.or_else(|| copied(&harness));
    }
    assert!(text.is_some_and(|text| text.starts_with(&format!("Sqribu {version} for "))));
    click(&mut harness, "Done");
    assert!(harness.query_by_label("Copy version").is_none());
}
