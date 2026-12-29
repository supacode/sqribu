//! Choosing color profiles.

use std::path::{Path, PathBuf};

use eframe::egui::{Button, Label, Ui, vec2};
use sprite_core::{ColorProfile, IccProfile};

use super::{App, menu::{Entry, Menu}, theme};

/// The extensions of files with a color profile.
const PROFILES: &[&str] = &["icc", "icm"];
/// Larger files are something else.
const LARGEST_FILE: u64 = 1 << 24;

/// The profiles to choose from, with the one that is chosen.
pub(super) struct ProfileChoice {
    all: Vec<ColorProfile>,
    chosen: usize,
    /// What did not work.
    pub(super) problem: Option<String>,
    /// Where the last one from a file is.
    pub(super) file: Option<PathBuf>,
}

/// Reads a profile that can be used for colors.
pub(super) fn read_profile(path: &Path, or_gray: bool) -> Result<ColorProfile, String> {
    let size = std::fs::metadata(path).map_err(|e| e.to_string())?.len();
    if size > LARGEST_FILE {
        return Err("The file is too large for a color profile.".into());
    }
    let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
    let profile = ColorProfile::Icc(IccProfile::new(bytes));
    // Those for grays are only for grayscale sprites.
    let for_grays = |error| if or_gray { profile.check(true).map_err(|_| error) } else { Err(error) };
    profile.check(false).or_else(for_grays).map_err(|e| e.to_string())?;
    Ok(profile)
}

impl ProfileChoice {
    pub(super) fn of(current: &ColorProfile) -> Self {
        let mut choice = Self { all: vec![ColorProfile::None, ColorProfile::Srgb], chosen: 0, problem: None, file: None };
        choice.all.extend(ColorProfile::well_known());
        choice.choose(current.clone());
        choice
    }

    pub(super) fn chosen(&self) -> &ColorProfile {
        &self.all[self.chosen]
    }

    /// Adds it if it is a new one.
    fn choose(&mut self, profile: ColorProfile) {
        self.chosen = self.all.iter().position(|other| *other == profile).unwrap_or_else(|| {
            self.all.push(profile);
            self.all.len() - 1
        });
    }

    fn load(&mut self, path: &Path, or_gray: bool) {
        match read_profile(path, or_gray) {
            Ok(profile) => {
                (self.problem, self.file) = (None, Some(path.to_owned()));
                self.choose(profile);
            }
            Err(e) => self.problem = Some(e),
        }
    }

    pub(super) fn menu(&self) -> Menu<usize> {
        let mut menu = Menu::default();
        for (index, profile) in self.all.iter().enumerate() {
            menu.choice(&profile.name(), index == self.chosen, index);
        }
        menu.separator();
        menu.add(Entry::new("", "From File…", true, self.all.len()));
        menu
    }

    /// Takes what was picked from the menu, which can be a file. Whether that may
    /// have a profile that is only for grays is up to `or_gray`.
    pub(super) fn pick(&mut self, picked: usize, or_gray: bool) {
        if picked < self.all.len() {
            (self.chosen, self.problem) = (picked, None);
        } else {
            let dialog = rfd::FileDialog::new().set_title("Choose a color profile").add_filter("Color profiles", PROFILES);
            if let Some(path) = dialog.pick_file() {
                self.load(&path, or_gray);
            }
        }
    }

    pub(super) fn show_problem(&self, ui: &mut Ui) {
        if let Some(problem) = &self.problem {
            ui.add(Label::new(problem).wrap());
        }
    }
}

impl App {
    /// The profile of the sprite, and buttons for giving it another one. These work
    /// right away, each as a step of its own.
    pub(super) fn color_profile_row(&mut self, ui: &mut Ui, choice: &mut ProfileChoice) {
        let label = ui.colored_label(theme::colors().muted, "Color profile")
            .on_hover_text("What the numbers of the colors stand for");
        ui.horizontal(|ui| {
            if let Some(picked) = self.drop_down(ui, "Color profile", 200.0, label.id, choice.menu()) {
                choice.pick(picked, true);
            }
            let sprite = self.project.doc.sprite();
            let (current, is_gray) = (sprite.color_profile(), sprite.is_gray());
            let other = choice.chosen() != current;
            let known = *choice.chosen() != ColorProfile::None && *current != ColorProfile::None;
            let button = |text| Button::new(text).min_size(vec2(72.0, 28.0));
            let assign = ui.add_enabled(other, button("Assign"));
            if assign.on_hover_text("Keeps the numbers of all colors, so they may look different").clicked() {
                self.project.doc.assign_color_profile(choice.chosen());
                // Without a sprite that could use it, it is only kept.
                choice.problem = choice.chosen().check(is_gray).err().map(|e| e.to_string());
            }
            let convert = ui.add_enabled(other && known, button("Convert"));
            if convert.on_hover_text("Changes the numbers of all colors, so they look the same").clicked() {
                choice.problem = self.project.doc.convert_color_profile(choice.chosen()).err().map(|e| e.to_string());
            }
        });
        choice.show_problem(ui);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn profiles_come_from_files() {
        let folder = std::env::temp_dir().join(format!("sprite-color-profile-choice-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let mut choice = ProfileChoice::of(&ColorProfile::Srgb);
        assert_eq!(choice.chosen(), &ColorProfile::Srgb);
        let count = choice.all.len();

        let bad = folder.join("bad.icc");
        std::fs::write(&bad, [9; 500]).unwrap();
        choice.load(&bad, true);
        assert!(choice.problem.is_some());
        assert_eq!((choice.chosen(), choice.all.len()), (&ColorProfile::Srgb, count));

        // One that is there already is not added again.
        let Some(ColorProfile::Icc(known)) = ColorProfile::well_known().pop() else {
            panic!("no profile");
        };
        let good = folder.join("good.icc");
        std::fs::write(&good, known.bytes()).unwrap();
        choice.load(&good, false);
        assert_eq!((choice.problem.is_none(), choice.all.len()), (true, count));
        assert_eq!(choice.chosen(), &ColorProfile::Icc(known));
        std::fs::remove_dir_all(&folder).unwrap();
    }
}
