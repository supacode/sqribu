//! What the user has set, kept between runs.
//!
//! A new setting needs a line in [`Prefs`]. It does not compile then until
//! [`App::prefs`] and [`App::use_prefs`] have it too.

use std::collections::{BTreeMap, BTreeSet};

use eframe::Storage;
use ron::value::RawValue;
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use sqb_core::{Color, TilesetMode};

use super::{
    App, backups::BackupSettings, brushes::SavedBrush, color_settings::ColorSettings, converting::ConversionSettings, dimming::Dimming, display::Display,
    files::FolderColors, grid::GridView, interface_font::InterfaceFont, keymap::Changes, layout::{Layout, Layouts}, moving::MoveTarget, new_sprite::NewSettings,
    onion::Onion, palettes::OwnPreset, playback::PlaybackSettings, right_button::RightButton, scale::Scale, scripts::access::Trusted,
    selection_settings::SelectionSettings, settings::{Options, UndoSettings}, swatches::SwatchSize, text::TextSettings, tilesets,
    timeline_settings::TimelineSettings, value_drag::DragSettings, viewer::ViewerSettings, wheel::WheelSettings,
};
use crate::theme;

/// Where all of them are.
const KEY: &str = "preferences";
/// To be raised when what is stored means something else than before, which
/// [`Stored::updated`] then takes care of. Settings can be added without that.
const VERSION: u32 = 1;
/// Before there were several things to move, there was only this for it.
const AUTO_SELECT_KEY: &str = "auto-select layer";

/// How they are stored. Each value is read on its own, so that one that can't be
/// read any more does not take the others with it.
#[derive(Default, Serialize, Deserialize)]
struct Stored {
    version: u32,
    values: BTreeMap<String, Box<RawValue>>,
}

impl Stored {
    fn read(storage: &dyn Storage) -> Option<Self> {
        eframe::get_value(storage, KEY).map(Self::updated)
    }

    /// Brings what older versions have stored to what it is now.
    fn updated(mut self) -> Self {
        self.version = VERSION;
        self
    }

    fn load<T: DeserializeOwned>(&self, name: &str, value: &mut T) {
        if let Some(Ok(stored)) = self.values.get(name).map(|stored| stored.into_rust()) {
            *value = stored;
        }
    }

    fn keep<T: Serialize>(&mut self, name: &str, value: &T) {
        if let Ok(value) = RawValue::from_rust(value) {
            self.values.insert(name.to_owned(), value);
        }
    }
}

/// The settings, each with its type and the key that it had when all of them were
/// stored on their own, up to version 0.1.1. Newer ones have none. What is still there
/// under those keys is left alone, for whoever goes back to such a version.
macro_rules! prefs {
    ($($(#[$about:meta])* $name:ident: $kind:ty $(= $key:literal)?,)*) => {
        #[derive(Clone)]
        pub(super) struct Prefs {
            $($(#[$about])* $name: $kind,)*
        }

        impl Prefs {
            fn load(&mut self, stored: &Stored) {
                $(stored.load(stringify!($name), &mut self.$name);)*
            }

            fn load_earlier(&mut self, storage: &dyn Storage) {
                $($(
                    if let Some(value) = eframe::get_value(storage, $key) {
                        self.$name = value;
                    }
                )?)*
            }

            fn stored(&self) -> Stored {
                let mut stored = Stored { version: VERSION, ..Stored::default() };
                $(stored.keep(stringify!($name), &self.$name);)*
                stored
            }

            #[cfg(test)]
            const NAMES: &[&str] = &[$(stringify!($name)),*];
        }
    };
}

prefs! {
    /// The arrangement of the sections, and those with a name.
    layout: Layout = "sections",
    layouts: Layouts = "layouts",
    light_mode: bool = "light mode",
    /// Whether right-clicking the canvas and the palette opens menus.
    right_click_menus: bool = "right-click menus",
    /// Whether it has been said that other programs show clipped layers whole.
    knows_clipping: bool,
    onion: Onion = "onion skin",
    timeline: TimelineSettings = "timeline",
    /// What the move tool goes for.
    move_target: MoveTarget = "what the move tool goes for",
    playback: PlaybackSettings = "playback",
    preview: ViewerSettings = "preview",
    dimming: Dimming = "dim other layers",
    grid: GridView = "grid",
    display: Display = "display",
    picker: crate::color_picker::PickerView = "color picker",
    text: TextSettings = "text",
    conversion: ConversionSettings = "conversion",
    new_sprite: NewSettings = "new sprite",
    /// The palettes that the user has kept.
    palettes: Vec<OwnPreset> = "palette presets",
    default_palette: Vec<Color> = "default palette",
    swatch_size: SwatchSize = "swatch size",
    /// Its place in the list of them.
    tileset_mode: usize = "tileset mode",
    tile_shelf: bool,
    slices_with_artwork: bool = "slices with artwork",
    /// When moving colors.
    keeps_artwork: bool = "keep artwork when moving colors",
    /// The lists of colors for shading that the user has kept.
    shades: Vec<Vec<Color>> = "shades",
    brushes: Vec<Option<SavedBrush>> = "brushes",
    selection: SelectionSettings = "moving what is selected",
    folder_colors: FolderColors = "folder colors",
    moves_files_without_asking: bool = "move files without asking",
    backups: BackupSettings = "backups",
    undo: UndoSettings = "undo",
    options: Options = "options",
    colors: ColorSettings = "color profiles",
    start_page: bool = "start page",
    shortcuts: Changes = "shortcuts",
    theme: Option<String> = "theme",
    /// Those that are turned off.
    extensions_off: BTreeSet<String> = "extensions turned off",
    interface_font: InterfaceFont = "interface font",
    interface_size: Scale = "interface size",
    wheel: WheelSettings = "mouse wheel",
    value_drags: DragSettings = "value drags",
    trusted_scripts: Trusted = "trusted scripts",
    right_button: RightButton = "right mouse button",
}

impl App {
    /// As they are now.
    fn prefs(&self) -> Prefs {
        Prefs {
            layout: self.layout_to_keep(),
            layouts: self.layouts.clone(),
            light_mode: theme::light_mode(),
            right_click_menus: self.right_click_menus,
            knows_clipping: self.knows_clipping,
            onion: self.onion.clone(),
            timeline: self.timeline_settings.clone(),
            move_target: self.move_target,
            playback: self.playback.clone(),
            preview: self.viewer.clone(),
            dimming: self.dimming.clone(),
            grid: self.grid_view.clone(),
            display: self.display.clone(),
            picker: self.picker.view.clone(),
            text: self.text.settings.clone(),
            conversion: self.conversion.clone(),
            new_sprite: self.new_sprite.clone(),
            palettes: self.presets.clone(),
            default_palette: self.default_palette.clone(),
            swatch_size: self.swatch_size,
            tileset_mode: tilesets::mode_number(self.tileset_mode),
            tile_shelf: self.shows_shelf,
            slices_with_artwork: self.move_slice_art,
            keeps_artwork: self.keeps_artwork,
            shades: self.ink.saved.clone(),
            brushes: self.brushes.saved.clone(),
            selection: self.selection_settings.clone(),
            folder_colors: self.folder_colors.clone(),
            moves_files_without_asking: self.moves_without_asking,
            backups: self.backups.settings.clone(),
            undo: self.undo_settings.clone(),
            options: self.options.clone(),
            colors: self.colors.clone(),
            start_page: self.start_page.on,
            shortcuts: self.changed_shortcuts().clone(),
            theme: self.extensions.theme.clone(),
            extensions_off: self.extensions.off.clone(),
            interface_font: self.interface_font.clone(),
            interface_size: self.scale.clone(),
            wheel: self.wheel.clone(),
            value_drags: self.value_drags.clone(),
            trusted_scripts: self.scripts.access.trusted.clone(),
            right_button: self.right_button,
        }
    }

    fn use_prefs(&mut self, prefs: Prefs) {
        // Without `..`, so that none is forgotten.
        let Prefs {
            layout, layouts, light_mode, right_click_menus, knows_clipping, onion, timeline, move_target, playback, preview, dimming, grid, display, picker, text,
            conversion, new_sprite, palettes, default_palette, swatch_size, tileset_mode, tile_shelf, slices_with_artwork, keeps_artwork, shades,
            brushes, selection, folder_colors, moves_files_without_asking, backups, undo, options, colors, start_page, shortcuts, theme,
            extensions_off, interface_font, interface_size, wheel, value_drags, trusted_scripts, right_button,
        } = prefs;
        let layout = layout.updated();
        if layout.is_complete() {
            self.layout = layout;
        }
        self.layouts = layouts.updated();
        theme::set_light(&self.ctx, light_mode);
        self.right_click_menus = right_click_menus;
        self.knows_clipping = knows_clipping;
        self.onion = onion;
        self.timeline_settings = timeline;
        self.move_target = move_target;
        self.playback = playback;
        self.viewer = preview;
        self.dimming = dimming;
        self.grid_view = grid;
        self.display = display;
        self.picker.view = picker;
        self.text.settings = text;
        self.conversion = conversion;
        self.new_sprite = new_sprite;
        self.presets = palettes;
        self.default_palette = default_palette;
        self.start_with_default_palette();
        self.swatch_size = swatch_size;
        self.tileset_mode = TilesetMode::ALL.get(tileset_mode).copied().unwrap_or_default();
        self.shows_shelf = tile_shelf;
        self.move_slice_art = slices_with_artwork;
        self.keeps_artwork = keeps_artwork;
        self.ink.saved = shades;
        self.brushes.saved = brushes;
        self.selection_settings = selection;
        self.folder_colors = folder_colors;
        self.moves_without_asking = moves_files_without_asking;
        self.backups.settings = backups;
        self.undo_settings = undo;
        self.options = options;
        self.use_color_settings(colors);
        self.start_page.on = start_page;
        self.restore_shortcuts(shortcuts);
        self.extensions.theme = theme;
        self.extensions.off = extensions_off;
        self.interface_font = interface_font;
        self.follow_font();
        self.scale = interface_size;
        self.wheel = wheel;
        self.value_drags = value_drags;
        self.scripts.access.trusted = trusted_scripts;
        self.right_button = right_button;
    }

    pub(super) fn load_prefs(&mut self, storage: &dyn Storage) {
        // What is not stored stays as it is at first.
        let mut prefs = self.prefs();
        match Stored::read(storage) {
            Some(stored) => prefs.load(&stored),
            None => {
                if eframe::get_value(storage, AUTO_SELECT_KEY) == Some(true) {
                    prefs.move_target = MoveTarget::ClickedLayer;
                }
                prefs.load_earlier(storage);
            }
        }
        self.use_prefs(prefs);
    }

    pub(super) fn keep_prefs(&self, storage: &mut dyn Storage) {
        eframe::set_value(storage, KEY, &self.prefs().stored());
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use eframe::egui;

    use super::*;

    #[derive(Default)]
    struct Memory(HashMap<String, String>);

    impl Storage for Memory {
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

    /// Far from what everything is at first.
    fn changed() -> App {
        let mut app = App::new(&egui::Context::default());
        app.right_click_menus ^= true;
        app.shows_shelf ^= true;
        app.move_slice_art ^= true;
        app.move_target = MoveTarget::ClickedLayer;
        app.tileset_mode = TilesetMode::Add;
        app.default_palette = vec![[1, 2, 3, 255], [4, 5, 6, 255]];
        app.ink.saved = vec![vec![[7, 8, 9, 255]]];
        app.extensions.off.insert("some \"extension\"".to_owned());
        app.extensions.theme = Some("Dusk".to_owned());
        app
    }

    fn restored(storage: &Memory) -> App {
        let mut app = App::new(&egui::Context::default());
        app.load_prefs(storage);
        app
    }

    /// Without the layout, whose parts are in a different order each time.
    fn texts(app: &App) -> BTreeMap<String, String> {
        let mut stored = app.prefs().stored();
        assert!(stored.values.remove("layout").is_some());
        stored.values.into_iter().map(|(name, value)| (name, value.get_ron().to_owned())).collect()
    }

    #[test]
    fn everything_comes_back_as_it_was() {
        let (app, mut storage) = (changed(), Memory::default());
        app.keep_prefs(&mut storage);
        let new = restored(&storage);
        assert_eq!(texts(&new), texts(&app));
        assert_ne!(texts(&new), texts(&App::new(&egui::Context::default())));
        // None is left out because it can't be written.
        assert_eq!(texts(&app).len(), Prefs::NAMES.len() - 1);
    }

    #[test]
    fn a_value_that_cannot_be_read_does_not_take_others_with_it() {
        let mut stored = changed().prefs().stored();
        stored.keep("onion", &"what is this?");
        stored.keep("from a newer version", &(1, 2));
        stored.values.remove("theme");
        let mut storage = Memory::default();
        eframe::set_value(&mut storage, KEY, &stored);
        let (new, first) = (texts(&restored(&storage)), texts(&App::new(&egui::Context::default())));
        assert_eq!((&new["onion"], &new["theme"]), (&first["onion"], &first["theme"]));
        assert_eq!(new["default_palette"], texts(&changed())["default_palette"]);
    }

    #[test]
    fn settings_of_older_versions_are_taken_over() {
        let mut storage = Memory::default();
        eframe::set_value(&mut storage, "right-click menus", &false);
        eframe::set_value(&mut storage, "tileset mode", &tilesets::mode_number(TilesetMode::Add));
        eframe::set_value(&mut storage, "onion skin", &"what is this?");
        eframe::set_value(&mut storage, AUTO_SELECT_KEY, &true);
        let mut app = restored(&storage);
        assert!(!app.right_click_menus);
        assert_eq!((app.tileset_mode, app.move_target), (TilesetMode::Add, MoveTarget::ClickedLayer));
        // From then on, the new ones count.
        app.right_click_menus = true;
        app.move_target = MoveTarget::default();
        app.keep_prefs(&mut storage);
        let again = restored(&storage);
        assert!(again.right_click_menus);
        assert_eq!(again.move_target, MoveTarget::default());
        assert_eq!(eframe::get_value::<bool>(&storage, "right-click menus"), Some(false));
    }
}
