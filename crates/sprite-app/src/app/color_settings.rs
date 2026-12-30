//! Settings for color profiles: the one to work with, what to do with those of
//! files, and the one of the window.

use std::path::PathBuf;

use eframe::egui::{Align, Button, Id, Layout, Ui};
use serde::{Deserialize, Serialize};
use sprite_core::{ColorProfile, ProfileRule, Sprite};

use super::{App, Dialog, color_profiles::{ProfileChoice, read_profile}, menu::Menu, projects::Project};
use crate::{shown, widgets::primary_button};

const LIST_WIDTH: f32 = 210.0;

/// A profile the way that settings keep it.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
enum Kept {
    None,
    #[default]
    Srgb,
    Known(String),
    File(PathBuf),
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub(super) struct Space {
    kept: Kept,
    #[serde(skip)]
    profile: ColorProfile,
}

impl Space {
    /// Finds the profile again. If it is gone, this is sRGB until the next start.
    fn load(&mut self) {
        self.profile = match &self.kept {
            Kept::None => ColorProfile::None,
            Kept::Srgb => ColorProfile::Srgb,
            Kept::Known(name) => {
                ColorProfile::well_known().into_iter().find(|profile| profile.name() == *name).unwrap_or_default()
            }
            Kept::File(path) => read_profile(path, false).unwrap_or_default(),
        };
    }

    /// Takes what was picked in a list.
    fn take(&mut self, choice: &ProfileChoice) {
        let profile = choice.chosen().clone();
        self.kept = match &profile {
            ColorProfile::None => Kept::None,
            ColorProfile::Srgb => Kept::Srgb,
            profile if ColorProfile::well_known().contains(profile) => Kept::Known(profile.name()),
            _ => match &choice.file {
                Some(path) => Kept::File(path.clone()),
                None => return,
            },
        };
        self.profile = profile;
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
enum WithProfile {
    #[default]
    Keep,
    Convert,
    Assign,
    Leave,
    Ask,
}

impl WithProfile {
    const ALL: [(Self, &'static str); 5] = [
        (Self::Keep, key!("color_settings.keep_the_profile")),
        (Self::Convert, key!("color_settings.convert_to_working_profile")),
        (Self::Assign, key!("color_settings.assign_working_profile")),
        (Self::Leave, key!("color_settings.remove_the_profile")),
        (Self::Ask, key!("color_settings.ask")),
    ];
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
enum WithoutProfile {
    #[default]
    Assign,
    Leave,
    Ask,
}

impl WithoutProfile {
    const ALL: [(Self, &'static str); 3] =
        [(Self::Assign, key!("color_settings.assign_working_profile")), (Self::Leave, key!("color_settings.leave_without_one")), (Self::Ask, key!("color_settings.ask"))];
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub(super) struct ColorSettings {
    working: Space,
    with_profile: WithProfile,
    without_profile: WithoutProfile,
    window: Space,
    /// Why a file with a profile could not be used.
    #[serde(skip)]
    problem: Option<String>,
}

/// A sprite that was opened, and what to ask about it.
pub(super) struct ProfileQuestion {
    /// Of its tab.
    id: u64,
    has_profile: bool,
}

impl ColorSettings {
    pub(super) fn working(&self) -> &ColorProfile {
        &self.working.profile
    }

    /// What to do with a file, and whether to ask about that. Until there is an
    /// answer, it is what a file usually gets.
    fn rule(&self, profile: &ColorProfile, has_profile: bool) -> (ProfileRule, bool) {
        if !has_profile {
            return match self.without_profile {
                WithoutProfile::Assign => (ProfileRule::Assign, false),
                WithoutProfile::Leave => (ProfileRule::Leave, false),
                WithoutProfile::Ask => (ProfileRule::Assign, true),
            };
        }
        match self.with_profile {
            WithProfile::Keep => (ProfileRule::Keep, false),
            WithProfile::Convert => (ProfileRule::Convert, false),
            WithProfile::Assign => (ProfileRule::Assign, false),
            WithProfile::Leave => (ProfileRule::Leave, false),
            // All answers but one come to the same if it is the working one.
            WithProfile::Ask => (ProfileRule::Keep, profile != self.working()),
        }
    }

    /// Gives a sprite from a file the profile it is to have. Returns whether to ask
    /// about it, and what did not work.
    pub(super) fn settle(&self, sprite: &mut Sprite, has_profile: bool) -> (bool, Option<String>) {
        let (rule, asks) = self.rule(sprite.color_profile(), has_profile);
        let problem = sprite.settle_color_profile(rule, self.working()).err();
        (asks, problem.map(|problem| t!("color_settings.problem_the_colors_were_not_converted", problem = problem)))
    }
}

impl Project {
    /// Has all pictures made again if they were for other profiles. Returns whether
    /// they were.
    pub(super) fn follow_profiles(&mut self, window: &ColorProfile) -> bool {
        let look = shown::follow(self.doc.sprite(), window);
        if self.look.as_ref() == Some(&look) {
            return false;
        }
        self.look = Some(look);
        self.canvas.forget_colors();
        self.cel_pictures = Default::default();
        self.onion = None;
        true
    }
}

impl App {
    /// Brings the profiles back after the settings were loaded.
    pub(super) fn use_color_settings(&mut self, settings: ColorSettings) {
        self.colors = settings;
        self.colors.working.load();
        self.colors.window.load();
        if self.project.is_unused() {
            self.project.doc.start_with_color_profile(self.colors.working.profile.clone());
        }
    }

    pub(super) fn window_profile(&self) -> ColorProfile {
        self.colors.window.profile.clone()
    }

    pub(super) fn color_settings(&mut self, ui: &mut Ui) {
        let mut colors = std::mem::take(&mut self.colors);
        let mut problem = colors.problem.take();
        if let Some(changed) = self.space_row(ui, t!("color_settings.working_profile"), t!("color_settings.new_sprites_have_it"), &mut colors.working) {
            problem = changed;
            if self.project.is_unused() {
                self.project.doc.start_with_color_profile(colors.working.profile.clone());
            }
        }
        self.rule_row(ui, t!("color_settings.files_with_a_profile"), &WithProfile::ALL, &mut colors.with_profile);
        self.rule_row(ui, t!("color_settings.files_without_one"), &WithoutProfile::ALL, &mut colors.without_profile);
        let hint = t!("color_settings.that_of_your_screen_if_you_know");
        if let Some(changed) = self.space_row(ui, t!("color_settings.window"), hint, &mut colors.window) {
            problem = changed;
            self.files.forget_pictures();
            ui.ctx().request_repaint();
        }
        if let Some(problem) = &problem {
            ui.label(problem);
        }
        colors.problem = problem;
        self.colors = colors;
    }

    /// Returns what went wrong, if anything was picked.
    fn space_row(&mut self, ui: &mut Ui, label: &str, hint: &str, space: &mut Space) -> Option<Option<String>> {
        let mut choice = ProfileChoice::of(&space.profile);
        let picked = self.wide_choice(ui, label, Some(hint), choice.menu());
        if !choice.follow(ui.ctx(), Id::unique(("profile in the settings", label)), picked, false) {
            return None;
        }
        if choice.problem.is_none() {
            space.take(&choice);
        }
        Some(choice.problem)
    }

    fn rule_row<T: Copy + PartialEq>(&mut self, ui: &mut Ui, label: &str, all: &[(T, &'static str)], current: &mut T) {
        let mut menu = Menu::default();
        for (index, (rule, name)) in all.iter().enumerate() {
            menu.choice(t!(*name), rule == current, index);
        }
        if let Some(picked) = self.wide_choice(ui, label, None, menu) {
            *current = all[picked].0;
        }
    }

    fn wide_choice(&mut self, ui: &mut Ui, label: &str, hint: Option<&str>, menu: Menu<usize>) -> Option<usize> {
        ui.horizontal(|ui| {
            let mut text = ui.label(label);
            if let Some(hint) = hint {
                text = text.on_hover_text(hint);
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| self.drop_down(ui, label, LIST_WIDTH, text.id, menu))
                .inner
        })
        .inner
    }

    /// Remembers to ask about the showing sprite, which was opened just now.
    pub(super) fn ask_about_profile(&mut self, has_profile: bool) {
        self.profile_questions.push(ProfileQuestion { id: self.project.id(), has_profile });
    }

    /// Asks about the next one, once nothing else is in the way.
    pub(super) fn ask_about_profiles(&mut self) {
        while self.dialog.is_none() && !self.profile_questions.is_empty() {
            let question = self.profile_questions.remove(0);
            // It may be closed by now.
            if let Some(tab) = (0..self.project_count()).find(|tab| self.project_at(*tab).id() == question.id) {
                self.select_project(tab);
                self.dialog = Some(Dialog::ColorProfile(question));
            }
        }
    }

    /// Closing it leaves the sprite as it was opened.
    pub(super) fn color_profile_dialog(&mut self, ui: &mut Ui, question: &ProfileQuestion) -> bool {
        ui.heading(t!("color_settings.color_profile"));
        ui.add_space(8.0);
        let name = self.project.file_name();
        let working = self.colors.working().name();
        let profile = self.project.doc.sprite().color_profile().name();
        ui.label(match question.has_profile {
            true => t!("color_settings.name_has_the_color_profile_profile_your", name = name, profile = profile, working = working),
            false => t!("color_settings.name_has_no_color_profile_your_working", name = name, working = working),
        });
        ui.add_space(12.0);
        let answers: &[(ProfileRule, &str)] = match question.has_profile {
            true => &[
                (ProfileRule::Keep, t!("color_settings.keep_the_profile")),
                (ProfileRule::Convert, t!("color_settings.convert_to_working_profile")),
                (ProfileRule::Assign, t!("color_settings.assign_working_profile")),
                (ProfileRule::Leave, t!("color_settings.remove_the_profile")),
            ],
            false => &[(ProfileRule::Assign, t!("color_settings.assign_working_profile")), (ProfileRule::Leave, t!("color_settings.leave_without_one"))],
        };
        let mut answer = None;
        ui.vertical_centered_justified(|ui| {
            ui.spacing_mut().item_spacing.y = 6.0;
            for (index, (rule, label)) in answers.iter().enumerate() {
                let clicked = if index == 0 { primary_button(ui, label) } else { ui.add(Button::new(*label)) }.clicked();
                if clicked {
                    answer = Some(*rule);
                }
            }
        });
        let Some(rule) = answer else {
            return false;
        };
        if let Err(problem) = self.project.doc.settle_color_profile(rule, self.colors.working()) {
            self.message(t!("color_settings.problem_the_colors_were_not_converted", problem = problem));
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spaces_are_found_again() {
        for profile in [ColorProfile::None, ColorProfile::Srgb].into_iter().chain(ColorProfile::well_known()) {
            let mut space = Space::default();
            space.take(&ProfileChoice::of(&profile));
            let mut again = Space { kept: space.kept.clone(), profile: ColorProfile::default() };
            again.load();
            assert_eq!(again.profile, profile);
        }
        let mut gone = Space { kept: Kept::File("/nowhere/screen.icc".into()), profile: ColorProfile::None };
        gone.load();
        assert_eq!(gone.profile, ColorProfile::Srgb);
        // It may only be out of reach this time.
        assert_ne!(gone.kept, Kept::Srgb);
    }

    #[test]
    fn asking_is_only_for_what_makes_a_difference() {
        let mut settings = ColorSettings::default();
        assert_eq!(settings.rule(&ColorProfile::Srgb, true), (ProfileRule::Keep, false));
        assert_eq!(settings.rule(&ColorProfile::Srgb, false), (ProfileRule::Assign, false));
        settings.with_profile = WithProfile::Ask;
        settings.without_profile = WithoutProfile::Ask;
        assert_eq!(settings.rule(&ColorProfile::Srgb, true), (ProfileRule::Keep, false));
        assert_eq!(settings.rule(&ColorProfile::well_known()[0], true), (ProfileRule::Keep, true));
        assert_eq!(settings.rule(&ColorProfile::Srgb, false), (ProfileRule::Assign, true));
    }
}
