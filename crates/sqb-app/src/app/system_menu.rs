//! The menus of macOS: the bar at the top of the screen, and context menus.
//!
//! They only show shortcuts. The keys themselves still come to the window, as
//! what they do depends on whether something is being typed there.

use std::cell::RefCell;

use eframe::egui::{self, Color32, Key, KeyboardShortcut, Pos2};
use egui_phosphor::regular as icon;
use objc2::{
    DefinedClass, MainThreadMarker, MainThreadOnly, available, define_class, msg_send,
    rc::Retained,
    runtime::{AnyObject, NSObject, NSObjectProtocol, Sel},
    sel,
};
use objc2_app_kit::{
    NSAppearance, NSAppearanceCustomization as _, NSAppearanceNameAqua, NSAppearanceNameDarkAqua,
    NSApplication, NSControlStateValueOff, NSControlStateValueOn, NSEvent, NSEventModifierFlags,
    NSColor, NSImage, NSImageSymbolConfiguration, NSMenu, NSMenuItem, NSWindow,
};
use objc2_foundation::{NSPoint, NSString};
use sqb_core::brand::APP_NAME;

use super::{
    Command,
    menu::{Item, Menu},
    theme,
};

/// The number of the entry for quitting, which is not in one of our menus.
const QUIT: isize = -1;
/// The same for the settings.
const SETTINGS: isize = -2;
/// And for what is about the app.
const ABOUT: isize = -3;
/// The numbers of the entries of each menu in the bar start at a multiple of it.
const PER_MENU: usize = 1000;
/// Context menus have numbers of their own.
const CONTEXT: usize = 1_000_000;

struct Choices {
    ctx: egui::Context,
    /// The numbers of the entries that were chosen.
    chosen: RefCell<Vec<isize>>,
}

define_class!(
    // SAFETY: NSObject can be subclassed freely, and this has no Drop.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "SpriteMenuTarget"]
    #[ivars = Choices]
    struct Target;

    // SAFETY: There is nothing else to uphold.
    unsafe impl NSObjectProtocol for Target {}

    impl Target {
        #[unsafe(method(choose:))]
        fn choose(&self, item: &NSMenuItem) {
            self.ivars().chosen.borrow_mut().push(item.tag());
            self.ivars().ctx.request_repaint();
        }
    }
);

define_class!(
    // SAFETY: Menus are made to be subclassed, and this has no Drop.
    #[unsafe(super(NSMenu))]
    #[thread_kind = MainThreadOnly]
    #[name = "SpriteMenuBar"]
    struct Bar;

    impl Bar {
        /// Leaves the keys of our own menus to the window. Those of the system
        /// are in the first menu and in the one for windows.
        #[unsafe(method(performKeyEquivalent:))]
        fn perform_key_equivalent(&self, event: &NSEvent) -> bool {
            let app = NSApplication::sharedApplication(self.mtm());
            let first = self.itemAtIndex(0).and_then(|item| item.submenu());
            let mut menus = [first, app.windowsMenu()].into_iter().flatten();
            menus.any(|menu| menu.performKeyEquivalent(event))
        }
    }
);

pub(super) struct SystemMenu {
    target: Retained<Target>,
    /// What is in the bar, with the menus that show it.
    bar: Vec<(Menu, Retained<NSMenu>)>,
    /// The mode that the system was told about.
    light: Option<bool>,
    quit: OwnItem,
    settings: OwnItem,
}

/// An entry of ours among those of the system, with the shortcut that it shows.
struct OwnItem {
    item: Retained<NSMenuItem>,
    key: Option<KeyboardShortcut>,
}

impl OwnItem {
    fn new(label: &str, symbol: &str, tag: isize, target: &Retained<Target>) -> Self {
        let item = system_item(label, sel!(choose:), "", symbol, target.mtm());
        item.setTag(tag);
        let target: &AnyObject = target;
        // SAFETY: The target has a method for the action, and is kept in `SystemMenu`.
        unsafe { item.setTarget(Some(target)) };
        Self { item, key: None }
    }

    /// Without Cmd it stays with the window, or it could not be typed.
    fn set_key(&mut self, shortcut: Option<KeyboardShortcut>) {
        let shortcut = shortcut.filter(|shortcut| shortcut.modifiers.command);
        if self.key != shortcut {
            self.key = shortcut;
            let (key, modifiers) = shortcut.and_then(key_equivalent)
                .unwrap_or((String::new(), NSEventModifierFlags::empty()));
            self.item.setKeyEquivalent(&NSString::from_str(&key));
            self.item.setKeyEquivalentModifierMask(modifiers);
        }
    }
}

/// Something chosen from a system menu.
pub(super) enum Choice {
    Command(Command),
    /// The position in the context menu that is open.
    Context(usize),
}

impl SystemMenu {
    /// Fills the bar with the menus of the system. `None` if this is not the
    /// main thread.
    pub(super) fn new(ctx: &egui::Context, titles: &[&str]) -> Option<Self> {
        let mtm = MainThreadMarker::new()?;
        let app = NSApplication::sharedApplication(mtm);
        // Would add entries for tabs that we do not have.
        NSWindow::setAllowsAutomaticWindowTabbing(false, mtm);

        let choices = Choices {
            ctx: ctx.clone(),
            chosen: RefCell::default(),
        };
        let target = Target::alloc(mtm).set_ivars(choices);
        // SAFETY: This is the initializer of NSObject.
        let target: Retained<Target> = unsafe { msg_send![super(target), init] };
        // SAFETY: This is an initializer of NSMenu without arguments.
        let bar: Retained<Bar> = unsafe { msg_send![Bar::alloc(mtm), init] };

        let first = submenu(&bar, APP_NAME, mtm);
        let about = OwnItem::new(&t!("system_menu.about", app_name = APP_NAME), "info.circle", ABOUT, &target);
        first.addItem(&about.item);
        first.addItem(&NSMenuItem::separatorItem(mtm));
        let settings = OwnItem::new(t!("system_menu.settings"), "gear", SETTINGS, &target);
        first.addItem(&settings.item);
        first.addItem(&NSMenuItem::separatorItem(mtm));
        let hide = t!("system_menu.hide", app_name = APP_NAME);
        first.addItem(&system_item(&hide, sel!(hide:), "h", "eye.slash", mtm));
        let others = sel!(hideOtherApplications:);
        let others = system_item(t!("system_menu.hide_others"), others, "h", "", mtm);
        others.setKeyEquivalentModifierMask(
            NSEventModifierFlags::Command | NSEventModifierFlags::Option,
        );
        first.addItem(&others);
        let all = sel!(unhideAllApplications:);
        first.addItem(&system_item(t!("system_menu.show_all"), all, "", "", mtm));
        first.addItem(&NSMenuItem::separatorItem(mtm));
        // Ours, as there may be something to save.
        let quit = OwnItem::new(&t!("system_menu.quit", app_name = APP_NAME), "xmark.rectangle", QUIT, &target);
        first.addItem(&quit.item);

        let mut menus = Vec::new();
        for title in titles {
            if *title == t!("menus.help") {
                window_menu(&bar, &app, mtm);
            }
            let menu = submenu(&bar, title, mtm);
            menu.setAutoenablesItems(false);
            if *title == t!("menus.help") {
                app.setHelpMenu(Some(&menu));
            }
            menus.push((Menu::default(), menu));
        }
        app.setMainMenu(Some(&bar));
        Some(Self { target, bar: menus, light: None, quit, settings })
    }

    /// Makes the bar show these menus, in the order of the titles.
    pub(super) fn update(&mut self, menus: Vec<Menu>) {
        let changed = self.light.replace(theme::is_light()) != Some(theme::is_light());
        if changed {
            self.follow_mode();
        }
        for (index, ((shown, native), menu)) in self.bar.iter_mut().zip(menus).enumerate() {
            // Menus inside of others get their mode when they are made.
            if changed || *shown != menu {
                fill(native, &menu, index * PER_MENU, &self.target);
                *shown = menu;
            }
        }
    }

    /// The shortcuts of the entries that are among those of the system. The system
    /// takes these keys itself.
    pub(super) fn set_own_keys(&mut self, quit: Option<KeyboardShortcut>, settings: Option<KeyboardShortcut>) {
        self.quit.set_key(quit);
        self.settings.set_key(settings);
    }

    /// Shows everything of the system in our mode, whatever its own is.
    fn follow_mode(&self) {
        let app = NSApplication::sharedApplication(self.target.mtm());
        let appearance = appearance();
        // For what is not a menu, such as the dialogs for files.
        app.setAppearance(appearance.as_deref());
        // Those in the bar could still go by the bar, which is up to the system.
        let bar = app.mainMenu();
        let items = bar.iter().flat_map(|bar| bar.itemArray());
        for menu in items.filter_map(|item| item.submenu()) {
            menu.setAppearance(appearance.as_deref());
        }
    }

    /// What has been chosen since the last time.
    pub(super) fn choices(&self) -> Vec<Choice> {
        let chosen = self.target.ivars().chosen.take();
        let choices = chosen.into_iter().filter_map(|tag| {
            if tag == QUIT {
                return Some(Choice::Command(Command::Quit));
            }
            if tag == SETTINGS {
                return Some(Choice::Command(Command::Settings));
            }
            if tag == ABOUT {
                return Some(Choice::Command(Command::About));
            }
            let tag = usize::try_from(tag).ok()?;
            if tag >= CONTEXT {
                return Some(Choice::Context(tag - CONTEXT));
            }
            let (menu, _) = self.bar.get(tag / PER_MENU)?;
            Some(Choice::Command(menu.entries().get(tag % PER_MENU)?.action))
        });
        choices.collect()
    }

    /// Opens a context menu and waits until it is closed. It is at the pointer
    /// if there is no position, which is in the points of the system.
    pub(super) fn open<A: Clone>(&self, menu: &Menu<A>, at: Option<Pos2>) {
        let mtm = self.target.mtm();
        let native = NSMenu::new(mtm);
        native.setAutoenablesItems(false);
        fill(&native, menu, CONTEXT, &self.target);
        native.setAppearance(appearance().as_deref());

        let app = NSApplication::sharedApplication(mtm);
        // The current choice of a list goes on top of its button.
        let current = menu.items().iter().position(|item| {
            matches!(item, Item::Entry(e) if e.icon.is_empty() && e.checked == Some(true))
        });
        let current = current.and_then(|index| native.itemAtIndex(index as isize));
        let view = app.keyWindow().and_then(|window| window.contentView());
        if let (Some(at), Some(view)) = (at, view) {
            let (x, mut y) = (f64::from(at.x), f64::from(at.y));
            if !view.isFlipped() {
                y = view.bounds().size.height - y;
            }
            let at = NSPoint::new(x, y);
            native.popUpMenuPositioningItem_atLocation_inView(current.as_deref(), at, Some(&view));
        } else {
            let at = NSEvent::mouseLocation();
            native.popUpMenuPositioningItem_atLocation_inView(None, at, None);
        }
    }
}

fn appearance() -> Option<Retained<NSAppearance>> {
    // SAFETY: These are constants of the system.
    let name = unsafe {
        if theme::is_light() { NSAppearanceNameAqua } else { NSAppearanceNameDarkAqua }
    };
    NSAppearance::appearanceNamed(name)
}

/// The system adds the open windows to it, and ways to arrange them.
fn window_menu(bar: &NSMenu, app: &NSApplication, mtm: MainThreadMarker) {
    let menu = submenu(bar, t!("system_menu.window"), mtm);
    for (label, action, key, symbol) in [
        (t!("system_menu.minimize"), sel!(performMiniaturize:), "m", "minus.rectangle"),
        (t!("system_menu.zoom"), sel!(performZoom:), "", "arrow.up.left.and.down.right.square"),
    ] {
        menu.addItem(&system_item(label, action, key, symbol, mtm));
    }
    let full = "arrow.up.left.and.arrow.down.right.rectangle";
    let full = system_item(t!("system_menu.enter_full_screen"), sel!(toggleFullScreen:), "f", full, mtm);
    full.setKeyEquivalentModifierMask(
        NSEventModifierFlags::Command | NSEventModifierFlags::Control,
    );
    menu.addItem(&full);
    app.setWindowsMenu(Some(&menu));
}

fn submenu(bar: &NSMenu, title: &str, mtm: MainThreadMarker) -> Retained<NSMenu> {
    let title = NSString::from_str(title);
    let menu = NSMenu::initWithTitle(NSMenu::alloc(mtm), &title);
    let item = NSMenuItem::new(mtm);
    item.setTitle(&title);
    item.setSubmenu(Some(&menu));
    bar.addItem(&item);
    menu
}

fn system_item(
    label: &str,
    action: Sel,
    key: &str,
    symbol: &str,
    mtm: MainThreadMarker,
) -> Retained<NSMenuItem> {
    let (label, key) = (NSString::from_str(label), NSString::from_str(key));
    let item = NSMenuItem::alloc(mtm);
    // SAFETY: These selectors take the sender, as actions have to.
    let item =
        unsafe { NSMenuItem::initWithTitle_action_keyEquivalent(item, &label, Some(action), &key) };
    item.setImage(image(symbol).as_deref());
    item
}

fn image(symbol: &str) -> Option<Retained<NSImage>> {
    // Without a description, as the label says it already.
    NSImage::imageWithSystemSymbolName_accessibilityDescription(&NSString::from_str(symbol), None)
}

/// A folder in a color.
fn folder_image(color: Color32) -> Option<Retained<NSImage>> {
    let folder = image("folder.fill")?;
    // Older systems only have symbols in the color of the text.
    if !available!(macos = 12.0) {
        return Some(folder);
    }
    let [red, green, blue, alpha] = color.to_array().map(|part| f64::from(part) / 255.0);
    let color = NSColor::colorWithSRGBRed_green_blue_alpha(red, green, blue, alpha);
    folder.imageWithSymbolConfiguration(&NSImageSymbolConfiguration::configurationWithHierarchicalColor(&color))
}

/// Replaces the entries of a menu. They are numbered from `first`.
fn fill<A: Clone>(native: &NSMenu, menu: &Menu<A>, first: usize, target: &Retained<Target>) {
    let mtm = target.mtm();
    native.removeAllItems();
    let mut next = first;
    for item in menu.items() {
        let entry = match item {
            Item::Line => {
                native.addItem(&NSMenuItem::separatorItem(mtm));
                continue;
            }
            Item::Entry(entry) => entry,
            Item::Menu { icon, label, menu } => {
                let inside = NSMenu::new(mtm);
                inside.setAutoenablesItems(false);
                inside.setAppearance(appearance().as_deref());
                fill(&inside, menu, next, target);
                next += menu.entries().len();
                let item = NSMenuItem::new(mtm);
                item.setTitle(&NSString::from_str(label));
                item.setImage(image(symbol(icon)).as_deref());
                item.setEnabled(!menu.items().is_empty());
                item.setSubmenu(Some(&inside));
                native.addItem(&item);
                continue;
            }
        };
        let (key, modifiers) = entry
            .shortcut
            .and_then(key_equivalent)
            .unwrap_or((String::new(), NSEventModifierFlags::empty()));
        let symbol = symbol(entry.icon);
        let item = system_item(&entry.label, sel!(choose:), &key, symbol, mtm);
        item.setKeyEquivalentModifierMask(modifiers);
        item.setTag(next as isize);
        next += 1;
        item.setEnabled(entry.enabled);
        if let Some(color) = entry.folder {
            item.setImage(folder_image(color).as_deref());
        }
        item.setState(if entry.checked == Some(true) {
            NSControlStateValueOn
        } else {
            NSControlStateValueOff
        });
        let target: &AnyObject = target;
        // SAFETY: The target has a method for the action. It is not kept alive
        // by the item, but outlives the menus as part of `SystemMenu`.
        unsafe { item.setTarget(Some(target)) };
        native.addItem(&item);
    }
}

/// How the system writes a shortcut.
fn key_equivalent(shortcut: KeyboardShortcut) -> Option<(String, NSEventModifierFlags)> {
    let key = match shortcut.logical_key {
        Key::Backspace => "\u{8}".to_owned(),
        Key::Delete => "\u{F728}".to_owned(),
        Key::Enter => "\r".to_owned(),
        Key::Tab => "\t".to_owned(),
        Key::ArrowUp => "\u{F700}".to_owned(),
        Key::ArrowDown => "\u{F701}".to_owned(),
        Key::ArrowLeft => "\u{F702}".to_owned(),
        Key::ArrowRight => "\u{F703}".to_owned(),
        Key::Home => "\u{F729}".to_owned(),
        Key::End => "\u{F72B}".to_owned(),
        Key::PageUp => "\u{F72C}".to_owned(),
        Key::PageDown => "\u{F72D}".to_owned(),
        Key::Insert => "\u{F727}".to_owned(),
        Key::Space => " ".to_owned(),
        Key::Equals => "=".to_owned(),
        Key::Minus => "-".to_owned(),
        Key::Slash => "/".to_owned(),
        Key::Quote => "'".to_owned(),
        Key::OpenBracket => "[".to_owned(),
        Key::CloseBracket => "]".to_owned(),
        // Capitals would mean Shift.
        key if key.name().len() == 1 => key.name().to_lowercase(),
        key => match key.name().strip_prefix('F').and_then(|number| number.parse::<u32>().ok()) {
            Some(number) => char::from_u32(0xF703 + number)?.to_string(),
            None => key.symbol_or_name().chars().next().filter(char::is_ascii_punctuation)?.to_string(),
        },
    };
    let pressed = shortcut.modifiers;
    let mut modifiers = NSEventModifierFlags::empty();
    for (on, flag) in [
        (pressed.command || pressed.mac_cmd, NSEventModifierFlags::Command),
        (pressed.shift, NSEventModifierFlags::Shift),
        (pressed.alt, NSEventModifierFlags::Option),
        (pressed.ctrl, NSEventModifierFlags::Control),
    ] {
        if on {
            modifiers |= flag;
        }
    }
    Some((key, modifiers))
}

/// The symbol of the system that is closest to one of our icons.
fn symbol(icon: &str) -> &'static str {
    match icon {
        icon::FILE_PLUS => "doc.badge.plus",
        icon::FOLDER_OPEN | icon::FOLDER => "folder",
        icon::FOLDERS => "folder.fill",
        icon::FILE => "doc",
        icon::CLOCK_COUNTER_CLOCKWISE => "clock.arrow.circlepath",
        icon::TREE_VIEW => "list.bullet.indent",
        icon::FLOPPY_DISK => "square.and.arrow.down",
        icon::FLOPPY_DISK_BACK => "square.and.arrow.down.on.square",
        icon::FILE_IMAGE => "photo",
        icon::GIF => "photo.stack",
        icon::REPEAT => "repeat",
        icon::IMAGES => "photo.on.rectangle",
        icon::EXPORT => "square.and.arrow.up",
        icon::SQUARES_FOUR => "square.grid.2x2",
        icon::X => "xmark",
        icon::X_SQUARE => "xmark.square",
        icon::X_CIRCLE => "xmark.circle",
        icon::SIGN_OUT => "xmark.rectangle",
        icon::ARROW_U_UP_LEFT => "arrow.uturn.backward",
        icon::ARROW_U_UP_RIGHT => "arrow.uturn.forward",
        icon::SCISSORS => "scissors",
        icon::ARROWS_MERGE => "arrow.triangle.merge",
        icon::STACK_SIMPLE => "square.2.layers.3d",
        icon::EYEGLASSES => "eyeglasses",
        icon::COPY => "doc.on.doc",
        icon::CAMERA => "camera",
        icon::CLIPBOARD => "doc.on.clipboard",
        icon::ERASER => "eraser",
        icon::SELECTION_ALL => "square.dashed.inset.filled",
        icon::SELECTION_SLASH => "square.slash",
        icon::SELECTION => "square.dashed",
        icon::ARROWS_OUT_SIMPLE => "arrow.up.left.and.arrow.down.right.square",
        icon::ARROWS_IN_SIMPLE => "arrow.down.right.and.arrow.up.left.square",
        icon::SELECTION_BACKGROUND => "inset.filled.square.dashed",
        icon::SELECTION_INVERSE => "circle.lefthalf.filled",
        icon::SELECTION_FOREGROUND => "person.and.background.dotted",
        icon::PAINT_BUCKET => "drop.fill",
        icon::SQUARE => "square",
        icon::ARROW_LEFT => "arrow.left",
        icon::ARROW_RIGHT => "arrow.right",
        icon::ARROW_UP => "arrow.up",
        icon::ARROW_DOWN => "arrow.down",
        icon::ARROWS_OUT_CARDINAL => "arrow.up.and.down.and.arrow.left.and.right",
        icon::FLIP_HORIZONTAL => {
            "arrow.left.and.right.righttriangle.left.righttriangle.right"
        }
        icon::FLIP_VERTICAL => "arrow.up.and.down.righttriangle.up.righttriangle.down",
        icon::ARROW_CLOCKWISE => "rotate.right",
        icon::ARROW_COUNTER_CLOCKWISE => "rotate.left",
        icon::ARROWS_CLOCKWISE => "arrow.triangle.2.circlepath",
        icon::MOUSE_RIGHT_CLICK | icon::MOUSE_LEFT_CLICK => "computermouse",
        icon::ARROWS_LEFT_RIGHT => "arrow.left.arrow.right",
        icon::HASH => "number",
        icon::PLUS => "plus",
        icon::PENCIL_SIMPLE => "pencil",
        icon::PALETTE => "paintpalette",
        icon::DROP_HALF => "drop.halffull",
        icon::GRID_FOUR => "squareshape.split.2x2",
        icon::HASH_STRAIGHT => "number",
        icon::MAGNET_STRAIGHT => "scope",
        icon::PERSPECTIVE => "perspective",
        icon::WAVES => "water.waves",
        icon::GRID_NINE => "rectangle.split.3x3",
        icon::TEXT_T => "textformat",
        icon::TEXTBOX => "character.cursor.ibeam",
        icon::EYE => "eye",
        icon::EYE_CLOSED => "eye.slash",
        icon::EYEDROPPER => "eyedropper",
        icon::LOCK_SIMPLE => "lock",
        icon::LOCK_SIMPLE_OPEN => "lock.open",
        icon::FOLDER_PLUS => "folder.badge.plus",
        icon::FOLDER_MINUS => "folder.badge.minus",
        icon::ARROWS_IN_LINE_VERTICAL => "rectangle.compress.vertical",
        icon::ARROWS_OUT_LINE_VERTICAL => "rectangle.expand.vertical",
        icon::STACK => "square.3.layers.3d",
        icon::TIMER => "timer",
        icon::SKIP_BACK => "backward.end",
        icon::SKIP_FORWARD => "forward.end",
        icon::FILM_STRIP => "film",
        icon::PLAY => "play",
        icon::PAUSE => "pause",
        icon::TAG => "tag",
        icon::CROSSHAIR_SIMPLE => "scope",
        icon::ARROW_LINE_RIGHT => "arrow.right.to.line",
        icon::ARROW_LINE_UP => "arrow.up.to.line",
        icon::ARROW_LINE_DOWN => "arrow.down.to.line",
        icon::SWAP => "arrow.up.arrow.down",
        icon::TRASH => "trash",
        icon::MAGNIFYING_GLASS => "magnifyingglass",
        icon::MAGNIFYING_GLASS_PLUS => "plus.magnifyingglass",
        icon::MAGNIFYING_GLASS_MINUS => "minus.magnifyingglass",
        icon::CORNERS_OUT => "arrow.up.left.and.down.right.magnifyingglass",
        icon::LINK_SIMPLE => "link",
        icon::PUSH_PIN => "pin",
        icon::LINK => "link.badge.plus",
        icon::LINK_SIMPLE_BREAK => "arrow.left.and.right",
        icon::COPY_SIMPLE => "plus.square.on.square",
        icon::CARDS => "square.on.square",
        icon::FLASHLIGHT => "flashlight.on.fill",
        icon::LIGHTNING => "bolt",
        icon::SQUARE_SPLIT_HORIZONTAL => "square.split.2x1",
        icon::SQUARE_SPLIT_VERTICAL => "square.split.1x2",
        icon::DOTS_THREE_OUTLINE => "rectangle.split.3x1",
        icon::DOTS_THREE_OUTLINE_VERTICAL => "rectangle.split.1x2",
        icon::ARROW_UP_RIGHT => "arrow.up.right",
        icon::ARROW_DOWN_RIGHT => "arrow.down.right",
        icon::LAYOUT => "rectangle.3.group",
        icon::SUN => "sun.max",
        icon::KEYBOARD => "keyboard",
        icon::BOOK_OPEN => "book",
        icon::NEWSPAPER => "newspaper",
        icon::INFO => "info.circle",
        icon::PAINT_BRUSH => "paintbrush",
        icon::BOUNDING_BOX | icon::CROP => "crop",
        icon::SWATCHES => "swatchpalette",
        icon::BOOKMARK_SIMPLE => "bookmark",
        icon::IMAGE_SQUARE => "photo",
        icon::IMAGE => "photo.on.rectangle",
        icon::STACK_PLUS => "square.on.square",
        icon::SORT_ASCENDING => "line.3.horizontal.decrease",
        icon::ARROWS_DOWN_UP => "arrow.up.arrow.down",
        icon::RESIZE => "arrow.up.left.and.arrow.down.right",
        icon::FRAME_CORNERS => "viewfinder",
        icon::ARROWS_IN => "arrow.down.right.and.arrow.up.left",
        icon::PAINT_ROLLER => "arrow.triangle.swap",
        icon::GRADIENT => "square.righthalf.filled",
        icon::RAINBOW => "rainbow",
        icon::CIRCLE_HALF => "circle.righthalf.filled",
        icon::SUN_DIM => "sun.min",
        icon::SLIDERS_HORIZONTAL => "slider.horizontal.3",
        icon::RECTANGLE_DASHED => "rectangle.dashed",
        icon::DROP => "drop",
        icon::BROOM => "sparkles",
        icon::CHART_LINE => "chart.xyaxis.line",
        icon::MONITOR_PLAY => "play.rectangle",
        icon::CHECKERBOARD => "checkerboard.rectangle",
        icon::GEAR => "gearshape",
        icon::SCROLL => "scroll",
        icon::PUZZLE_PIECE => "puzzlepiece.extension",
        icon::TERMINAL_WINDOW => "terminal",
        icon::BUG => "ant",
        icon::RULER => "ruler",
        icon::COLUMNS => "rectangle.split.2x1",
        icon::ROWS => "rectangle.split.1x2",
        icon::BROWSERS => "rectangle.on.rectangle",
        icon::LIFEBUOY => "lifepreserver",
        icon::ARROW_SQUARE_OUT => "arrow.up.forward.app",
        icon::APP_WINDOW => "macwindow",
        _ => "",
    }
}

#[cfg(test)]
mod tests {
    use super::super::App;
    use super::*;

    #[test]
    fn every_entry_of_the_bar_has_a_symbol_and_its_shortcut() {
        let app = App::new(&egui::Context::default());
        let menus = app.bar_menus();
        let entries = menus.iter().flat_map(|(_, menu)| menu.entries());
        for entry in entries {
            let symbol = symbol(entry.icon);
            assert!(image(symbol).is_some(), "{}: {symbol:?}", entry.label);
            let shown = entry.shortcut.and_then(key_equivalent);
            assert_eq!(shown.is_some(), entry.shortcut.is_some(), "{}", entry.label);
        }
    }

    #[test]
    fn folders_have_their_color() {
        // The system would draw a template in the color of the text.
        assert!(image("folder.fill").unwrap().isTemplate());
        assert!(!folder_image(Color32::RED).unwrap().isTemplate());
    }

    #[test]
    fn shortcuts_are_written_like_the_system_does() {
        use NSEventModifierFlags as Flags;
        let modifiers = egui::Modifiers::COMMAND | egui::Modifiers::SHIFT;
        let shown = key_equivalent(KeyboardShortcut::new(modifiers, Key::S));
        assert_eq!(shown, Some(("s".into(), Flags::Command | Flags::Shift)));
        let shown = key_equivalent(KeyboardShortcut::new(egui::Modifiers::ALT, Key::N));
        assert_eq!(shown, Some(("n".into(), Flags::Option)));
        // Any key can be chosen for one.
        for (key, text) in [(Key::F1, "\u{F704}"), (Key::F12, "\u{F70F}"), (Key::Comma, ","), (Key::Num7, "7")] {
            let shown = key_equivalent(KeyboardShortcut::new(egui::Modifiers::NONE, key));
            assert_eq!(shown, Some((text.into(), Flags::empty())));
        }
    }
}
