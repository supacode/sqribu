//! The font of the interface: the one that comes with the app, or an installed one.

use eframe::egui::{Align, Button, Layout, RichText, Ui};
use serde::{Deserialize, Serialize};

use super::{App, menu::Menu, text::BUILT_IN, theme};

/// How large letters are, in percent of the usual. The sizes of everything else stay,
/// so there is not much room.
const SIZES: [u32; 4] = [90, 100, 110, 120];

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(super) struct InterfaceFont {
    family: String,
    size: u32,
}

impl Default for InterfaceFont {
    fn default() -> Self {
        Self { family: BUILT_IN.to_owned(), size: 100 }
    }
}

/// Which font is in use, and what was wrong with it.
#[derive(Default)]
pub(super) struct UsedFont {
    font: InterfaceFont,
    problem: Option<&'static str>,
}

impl App {
    /// Uses the font that was chosen. If that is not possible, it is the built-in one.
    pub(super) fn follow_font(&mut self) {
        if self.used_font.font == self.interface_font {
            return;
        }
        let InterfaceFont { family, size } = self.interface_font.clone();
        let found = if family == BUILT_IN { Ok(None) } else { self.text.for_interface(&family).map(Some) };
        let (font, problem) = match found {
            Ok(font) => (font, None),
            Err(problem) => (None, Some(problem)),
        };
        // Whatever is in the file with the settings.
        let size = size.clamp(SIZES[0], SIZES[SIZES.len() - 1]);
        theme::set_font(&self.ctx, font, size as f32 / 100.0);
        self.used_font = UsedFont { font: self.interface_font.clone(), problem };
        self.ctx.request_repaint();
    }

    pub(super) fn font_rows(&mut self, ui: &mut Ui) {
        let mut family = self.interface_font.family.clone();
        ui.horizontal(|ui| {
            ui.label(t!("interface_font.interface_font"));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                self.family_field(ui, "interface font", 160.0, t!("interface_font.interface_font"), &mut family);
            });
        });
        self.interface_font.family = family;
        if let Some(problem) = self.used_font.problem {
            ui.colored_label(theme::colors().muted, t!("interface_font.problem_built_in_is_used_instead", problem = problem, built_in = BUILT_IN));
        }
        let mut menu = Menu::default();
        for (index, size) in SIZES.iter().enumerate() {
            menu.choice(&format!("{size}%"), self.interface_font.size == *size, index);
        }
        if let Some(chosen) = self.choice_row(ui, t!("interface_font.letter_size"), menu) {
            self.interface_font.size = SIZES[chosen];
        }
    }

    /// Goes back to the usual font. The button is always written with that.
    pub(super) fn reset_font_button(&mut self, ui: &mut Ui) {
        let changed = self.interface_font != InterfaceFont::default();
        let text = RichText::new(t!("interface_font.reset_font")).font(theme::built_in(13.0));
        if ui.add_enabled(changed, Button::new(text)).clicked() {
            self.interface_font = InterfaceFont::default();
        }
    }
}

#[cfg(test)]
mod tests {
    use eframe::egui::{Context, RawInput};

    use super::*;

    /// How wide a text is, and how high an icon.
    fn sizes(app: &App) -> (f32, f32) {
        let mut sizes = (0.0, 0.0);
        let mut output = app.ctx.run_ui(RawInput::default(), |ui| {
            let color = theme::colors().text;
            let width = |text: &str, font| ui.painter().layout_no_wrap(text.to_owned(), font, color).size();
            sizes = (width("Interface", theme::semibold(13.0)).x, width(egui_phosphor::regular::X, theme::icons(13.0)).x);
        });
        output.textures_delta.clear();
        sizes
    }

    #[test]
    fn fonts_that_do_not_work_are_not_used() {
        let mut app = App::new(&Context::default());
        let usual = sizes(&app);
        for family in ["No Such Font", ""] {
            app.interface_font.family = family.to_owned();
            app.follow_font();
            assert!(app.used_font.problem.is_some());
            assert_eq!(sizes(&app), usual);
        }
        // One of the installed ones.
        app.text.add_font("Other", theme::INTER.to_vec());
        app.interface_font.family = "Other".to_owned();
        app.follow_font();
        assert_eq!(app.used_font.problem, None);
        assert!(sizes(&app).0 > 0.0 && sizes(&app).1 == usual.1);
        // The start of a file, and one with nothing but icons.
        app.text.add_font("Cut Off", theme::INTER[..theme::INTER.len() / 20].to_vec());
        app.text.add_font("Icons", theme::icon_font());
        for family in ["Cut Off", "Icons"] {
            app.interface_font.family = family.to_owned();
            app.follow_font();
            assert!(app.used_font.problem.is_some(), "{family}");
            assert_eq!(sizes(&app), usual);
        }
        // Larger letters leave the icons as they are.
        app.interface_font = InterfaceFont { size: 120, ..Default::default() };
        app.follow_font();
        assert!(sizes(&app).0 > 1.1 * usual.0 && sizes(&app).1 == usual.1);
        app.interface_font = InterfaceFont::default();
        app.follow_font();
        assert_eq!(sizes(&app), usual);
    }
}
