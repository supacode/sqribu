//! The colors of themes that extensions bring along. Only those are used: this
//! interface has no pictures of buttons, and sizes and letters of its own.

use eframe::egui::{Color32, Ui};
use roxmltree::Document;

use crate::{
    app::{App, menu::Menu, Command},
    theme::{self, Colors, DARK, LIGHT, brightness},
};
use egui_phosphor::regular as icon;

/// What the interface can look like.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::app) enum Look {
    Dark,
    Light,
    /// One of the themes, by its place.
    Given(usize),
}

pub(super) struct GivenTheme {
    /// The names of the extension and of the theme in it.
    pub(super) key: String,
    pub(super) name: String,
    pub(super) colors: Colors,
}

/// The first color with a bit of the second one.
fn mixed(color: Color32, other: Color32, part: f32) -> Color32 {
    let mix = |a: u8, b: u8| (f32::from(a) + (f32::from(b) - f32::from(a)) * part).round() as u8;
    Color32::from_rgb(mix(color.r(), other.r()), mix(color.g(), other.g()), mix(color.b(), other.b()))
}

/// How well two colors can be told apart: 1 is not at all, and 21 is black and white.
fn contrast(one: Color32, other: Color32) -> f32 {
    let (one, other) = (brightness(one), brightness(other));
    (one.max(other) + 0.05) / (one.min(other) + 0.05)
}

/// The colors in the file of a theme, by what they are for. Where ours are combined
/// in other ways, they are changed until everything can be read.
pub(super) fn read_theme(text: &str) -> Result<Colors, String> {
    let document = Document::parse(text).map_err(|e| e.to_string())?;
    let nodes = document.descendants().filter(|node| node.tag_name().name() == "color");
    let colors: Vec<_> = nodes
        .filter_map(|node| {
            let value = node.attribute("value")?.strip_prefix('#')?;
            let number = u32::from_str_radix(value.get(..6)?, 16).ok()?;
            let [_, r, g, b] = number.to_be_bytes();
            Some((node.attribute("id")?, Color32::from_rgb(r, g, b)))
        })
        .collect();
    let get = |names: &[&str]| names.iter().find_map(|name| colors.iter().rfind(|(id, _)| id == name).map(|(_, color)| *color));
    let (Some(text), Some(panel)) = (get(&["text"]), get(&["window_face", "face"])) else {
        return Err(t!("extensions.themes.it_has_no_colors_for_texts_and").to_owned());
    };
    let text = if contrast(text, panel) >= 3.0 {
        text
    } else if contrast(LIGHT.text, panel) > contrast(DARK.text, panel) {
        LIGHT.text
    } else {
        DARK.text
    };
    let is_light = brightness(panel) > brightness(text);
    let usual = if is_light { &LIGHT } else { &DARK };
    let end = if is_light { Color32::BLACK } else { Color32::WHITE };
    // Something that texts are on.
    let ground = |names: &[&str], part: f32| {
        get(names).filter(|color| contrast(text, *color) >= 3.0 && *color != panel).unwrap_or(mixed(panel, text, part))
    };
    // With more and more of the panel in it, until text can be read on it.
    let calmed = |color: Color32| {
        let mut steps = (0..=10).map(|step| mixed(color, panel, step as f32 / 10.0));
        steps.find(|color| contrast(text, *color) >= 3.0).unwrap_or(panel)
    };
    let raised = ground(&["textbox_face"], 0.08);
    let muted = get(&["disabled", "status_bar_text"]).filter(|color| *color != text).unwrap_or(mixed(text, panel, 0.4));
    let muted = if contrast(muted, panel) < 2.5 { mixed(text, panel, 0.3) } else { muted };
    let on = |color, given: Option<Color32>| {
        let given = given.filter(|given| contrast(*given, color) >= 2.5);
        given.unwrap_or(if contrast(Color32::WHITE, color) >= 3.0 { Color32::WHITE } else { Color32::BLACK })
    };
    let selected_text = get(&["selected_text", "listitem_selected_text"]);
    let marks = ["selected", "timeline_active", "link_text", "link_hover"].iter().filter_map(|name| get(&[name]));
    let accent = marks.into_iter().find(|color| contrast(*color, panel) >= 1.5 && contrast(*color, raised) >= 1.3).unwrap_or(usual.accent);
    Ok(Colors {
        window: calmed(get(&["workspace"]).unwrap_or(mixed(panel, Color32::BLACK, 0.2))),
        canvas: calmed(get(&["editor_face"]).unwrap_or(usual.canvas)),
        panel,
        raised,
        hover: ground(&["hot_face", "menuitem_hot_face"], 0.16),
        line: mixed(panel, text, 0.12),
        edge: mixed(panel, text, 0.35),
        grip: mixed(panel, text, 0.25),
        text,
        muted,
        // Chosen entries have this text on other grounds too.
        selection: calmed(get(&["selected", "listitem_selected_face"]).unwrap_or(usual.selection)),
        on_selection: text,
        accent,
        accent_hover: mixed(accent, end, 0.15),
        on_accent: on(accent, selected_text),
        ..*usual
    })
}

impl App {
    /// Uses the theme that was chosen, if it is there.
    pub(super) fn follow_theme(&mut self) {
        let extensions = &self.extensions;
        let chosen = extensions.themes.iter().find(|given| Some(&given.key) == extensions.theme.as_ref());
        theme::set_own(&self.ctx, chosen.map(|given| &given.colors));
    }

    pub(in crate::app) fn use_look(&mut self, look: Look) {
        self.extensions.theme = match look {
            Look::Given(place) => self.extensions.themes.get(place).map(|given| given.key.clone()),
            Look::Dark | Look::Light => {
                theme::set_light(&self.ctx, look == Look::Light);
                None
            }
        };
        self.follow_theme();
    }

    pub(in crate::app) fn use_usual_look(&mut self) {
        self.use_look(Look::Dark);
    }

    /// The choice between all looks, for the settings.
    pub(in crate::app) fn look_row(&mut self, ui: &mut Ui) {
        let own = theme::has_own_colors();
        let mut looks = vec![(Look::Dark, !own && !theme::light_mode()), (Look::Light, !own && theme::light_mode())];
        for (place, given) in self.extensions.themes.iter().enumerate() {
            looks.push((Look::Given(place), own && Some(&given.key) == self.extensions.theme.as_ref()));
        }
        let mut list = Menu::default();
        for (place, (look, chosen)) in looks.iter().enumerate() {
            list.choice(&self.look_name(*look), *chosen, place);
        }
        if let Some(place) = self.choice_row(ui, t!("extensions.themes.theme"), list) {
            self.use_look(looks[place].0);
        }
    }

    /// What the look is called.
    pub(in crate::app) fn look_name(&self, look: Look) -> String {
        match look {
            Look::Dark => t!("extensions.themes.dark").to_owned(),
            Look::Light => t!("extensions.themes.light").to_owned(),
            Look::Given(place) => self.extensions.themes.get(place).map_or_else(String::new, |given| given.name.clone()),
        }
    }

    /// Changes between light and dark mode, or offers the themes as well if there are any.
    pub(in crate::app) fn look_menu(&self, menu: &mut Menu) {
        let themes = &self.extensions.themes;
        if themes.is_empty() {
            return self.check_item(menu, theme::is_light(), Command::ToggleLightMode);
        }
        let mut looks = Menu::default();
        let own = theme::has_own_colors();
        self.check_item(&mut looks, !own && !theme::light_mode(), Command::UseLook(Look::Dark));
        self.check_item(&mut looks, !own && theme::light_mode(), Command::UseLook(Look::Light));
        looks.separator();
        for (place, given) in themes.iter().enumerate() {
            let is_chosen = own && Some(&given.key) == self.extensions.theme.as_ref();
            self.check_item(&mut looks, is_chosen, Command::UseLook(Look::Given(place)));
        }
        menu.submenu(icon::SUN, t!("extensions.themes.theme"), looks);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(colors: &[(&str, &str)]) -> Result<Colors, String> {
        let colors: String = colors.iter().map(|(id, value)| format!("<color id=\"{id}\" value=\"{value}\" />")).collect();
        read_theme(&format!("<theme name=\"x\"><fonts/><colors>{colors}</colors><parts/></theme>"))
    }

    #[test]
    fn colors_by_what_they_are_for() {
        let colors = read(&[
            ("text", "#ffffff"), ("face", "#202830"), ("window_face", "#203040"), ("workspace", "#101820"), ("editor_face", "#304050"),
            ("textbox_face", "#102030"), ("hot_face", "#405060"), ("disabled", "#a0a0a0"), ("selected", "#ff5555"), ("selected_text", "#fffffe"),
        ]);
        let colors = colors.unwrap();
        let rgb = Color32::from_rgb;
        assert_eq!((colors.text, colors.panel, colors.window), (rgb(255, 255, 255), rgb(0x20, 0x30, 0x40), rgb(0x10, 0x18, 0x20)));
        assert_eq!((colors.canvas, colors.raised, colors.hover), (rgb(0x30, 0x40, 0x50), rgb(0x10, 0x20, 0x30), rgb(0x40, 0x50, 0x60)));
        assert_eq!((colors.muted, colors.accent, colors.on_accent), (rgb(0xa0, 0xa0, 0xa0), rgb(0xff, 0x55, 0x55), rgb(0xff, 0xff, 0xfe)));
        assert!(!colors.are_light() && colors.error == DARK.error);
    }

    #[test]
    fn everything_can_be_read_in_any_theme() {
        let odd = ["#000000", "#ffffff", "#808080", "#ff0000", "#ffff00", "#0000ff"];
        let names = ["text", "face", "textbox_face", "hot_face", "disabled", "selected", "selected_text"];
        for start in 0..odd.len().pow(names.len() as u32) {
            // All of them would take long.
            if start % 101 != 0 {
                continue;
            }
            let digit = |place: usize| start / odd.len().pow(place as u32) % odd.len();
            let colors: Vec<_> = names.iter().enumerate().map(|(place, name)| (*name, odd[digit(place)])).collect();
            let look = read(&colors).unwrap();
            for ground in [look.panel, look.raised, look.hover, look.canvas, look.window, look.selection] {
                assert!(contrast(look.text, ground) >= 1.9, "{colors:?} {look:?}");
            }
            assert!(contrast(look.muted, look.panel) >= 1.5, "{colors:?} {look:?}");
            assert!(contrast(look.on_accent, look.accent) >= 2.4, "{colors:?} {look:?}");
        }
    }

    #[test]
    fn files_that_are_no_themes() {
        for text in ["", "<theme/>", "<theme><colors><color id=\"text\" value=\"red\"/></colors></theme>", "PNG"] {
            assert!(read_theme(text).is_err(), "{text}");
        }
        assert!(read(&[("text", "#00000"), ("face", "#ffffff")]).is_err());
        assert!(read(&[("text", "#0000é0"), ("face", "#ffffff")]).is_err());
    }
}
