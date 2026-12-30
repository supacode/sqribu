//! Choosing color profiles.

use std::path::{Path, PathBuf};

use eframe::egui::{Button, Context, Id, Label, Ui, vec2};
use sprite_core::{ColorProfile, IccProfile};

use super::{App, asking::{answer_for, ask_for_field}, menu::{Entry, Menu}, theme};
use crate::disk::{self, FileDialog, Wanted};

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
    let size = disk::fs::metadata(path).map_err(|e| e.to_string())?.len();
    if size > LARGEST_FILE {
        return Err(t!("color_profiles.the_file_is_too_large_for_a").into());
    }
    let bytes = disk::fs::read(path).map_err(|e| e.to_string())?;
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
            let name = if *profile == ColorProfile::None { t!("color_profiles.none").to_owned() } else { profile.name() };
            menu.choice(&name, index == self.chosen, index);
        }
        menu.separator();
        menu.add(Entry::new("", t!("color_profiles.from_file"), true, self.all.len()));
        menu
    }

    /// Takes what was `picked` from the menu of a `field`, which can be a file. Whether
    /// that may have a profile that is only for grays is up to `or_gray`. Has to be
    /// called each time, as files may come later. Returns whether there is anything new.
    pub(super) fn follow(&mut self, ctx: &Context, field: Id, picked: Option<usize>, or_gray: bool) -> bool {
        if let Some(picked) = picked {
            if picked < self.all.len() {
                (self.chosen, self.problem) = (picked, None);
                return true;
            }
            let dialog = FileDialog::new().set_title(t!("color_profiles.choose_a_color_profile")).add_filter(t!("color_profiles.color_profiles"), PROFILES);
            ask_for_field(ctx, field, dialog, Wanted::File);
        }
        let Some(path) = answer_for(ctx, field) else {
            return false;
        };
        self.load(&path, or_gray);
        true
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
        let label = ui.colored_label(theme::colors().muted, t!("color_profiles.color_profile"))
            .on_hover_text(t!("color_profiles.what_the_numbers_of_the_colors_stand"));
        ui.horizontal(|ui| {
            let picked = self.drop_down(ui, t!("color_profiles.color_profile"), 200.0, label.id, choice.menu());
            choice.follow(ui.ctx(), Id::unique("profile of the sprite"), picked, true);
            let sprite = self.project.doc.sprite();
            let (current, is_gray) = (sprite.color_profile(), sprite.is_gray());
            let other = choice.chosen() != current;
            let known = *choice.chosen() != ColorProfile::None && *current != ColorProfile::None;
            let button = |text| Button::new(text).min_size(vec2(72.0, 28.0));
            let assign = ui.add_enabled(other, button(t!("color_profiles.assign")));
            if assign.on_hover_text(t!("color_profiles.keeps_the_numbers_of_all_colors_so")).clicked() {
                self.project.doc.assign_color_profile(choice.chosen());
                // Without a sprite that could use it, it is only kept.
                choice.problem = choice.chosen().check(is_gray).err().map(|e| e.to_string());
            }
            let convert = ui.add_enabled(other && known, button(t!("color_profiles.convert")));
            if convert.on_hover_text(t!("color_profiles.changes_the_numbers_of_all_colors_so")).clicked() {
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
