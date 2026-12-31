//! Colors for telling folders apart. They are in the settings, as nothing is
//! added to the folders themselves.

use std::{
    collections::HashMap,
    path::{Path, PathBuf},
};

use eframe::egui::Color32;
use egui_phosphor::regular as icon;
use serde::{Deserialize, Serialize};

use super::{FileAction, join};
use crate::app::{
    menu::{Entry, Menu},
    theme,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(in crate::app) enum FolderColor {
    Red,
    Orange,
    Yellow,
    Green,
    Teal,
    Blue,
    Purple,
    Pink,
    Gray,
}

impl FolderColor {
    const ALL: [Self; 9] = [
        Self::Red,
        Self::Orange,
        Self::Yellow,
        Self::Green,
        Self::Teal,
        Self::Blue,
        Self::Purple,
        Self::Pink,
        Self::Gray,
    ];

    fn label(self) -> &'static str {
        match self {
            Self::Red => t!("files.colors.red"),
            Self::Orange => t!("files.colors.orange"),
            Self::Yellow => t!("files.colors.yellow"),
            Self::Green => t!("files.colors.green"),
            Self::Teal => t!("files.colors.teal"),
            Self::Blue => t!("files.colors.blue"),
            Self::Purple => t!("files.colors.purple"),
            Self::Pink => t!("files.colors.pink"),
            Self::Gray => t!("files.colors.gray"),
        }
    }

    pub(super) fn color(self) -> Color32 {
        theme::FOLDERS[self as usize][usize::from(theme::is_light())]
    }
}

/// The folders that were given a color. What is inside of them has it too.
#[derive(Clone, Default, Serialize, Deserialize)]
pub(in crate::app) struct FolderColors(HashMap<PathBuf, FolderColor>);

impl FolderColors {
    pub(super) fn set(&mut self, folder: PathBuf, color: Option<FolderColor>) {
        match color {
            // The settings are text, and one name that is not would lose all of them.
            Some(color) if folder.to_str().is_some() => {
                self.0.insert(folder, color);
            }
            _ => {
                self.0.remove(&folder);
            }
        }
    }

    /// The color of something in the open folder `root`, and whether it is its
    /// own. Otherwise it is that of the closest folder around it.
    pub(super) fn of(&self, path: &Path, root: &Path) -> Option<(FolderColor, bool)> {
        let mut around = path.ancestors().take_while(|folder| *folder != root);
        around.find_map(|folder| Some((*self.0.get(folder)?, folder == path)))
    }

    /// Leaves out what is gone, along with everything inside.
    /// Returns what those were.
    pub(super) fn forget(&mut self, path: &Path) -> Vec<(PathBuf, FolderColor)> {
        self.0.extract_if(|folder, _| folder.starts_with(path)).collect()
    }

    /// Follows a folder that has moved, along with everything inside.
    pub(super) fn follow(&mut self, from: &Path, to: &Path) {
        let colors = std::mem::take(&mut self.0).into_iter();
        let colors = colors.map(|(folder, color)| match folder.strip_prefix(from) {
            Ok(rest) => (join(to, rest), color),
            Err(_) => (folder, color),
        });
        self.0 = colors.collect();
    }

    /// The colors to choose from for a folder.
    pub(super) fn menu(&self, folder: &Path) -> Menu<FileAction> {
        let own = self.0.get(folder).copied();
        let mut menu = Menu::default();
        let mut add = |label, color: Option<FolderColor>| {
            menu.add(Entry {
                checked: Some(own == color),
                folder: Some(color.map_or(theme::colors().muted, FolderColor::color)),
                ..Entry::new(icon::FOLDER, label, true, FileAction::Color(folder.to_owned(), color))
            });
        };
        add(t!("files.colors.default"), None);
        for color in FolderColor::ALL {
            add(color.label(), Some(color));
        }
        menu
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colors_go_for_everything_inside_and_follow_their_folder() {
        let mut colors = FolderColors::default();
        let root = Path::new("/game/art");
        let own = |color| Some((color, true));
        let inside = |color| Some((color, false));
        colors.set("/game".into(), Some(FolderColor::Gray));
        colors.set("/game/art/enemies".into(), Some(FolderColor::Red));
        colors.set("/game/art/enemies/bosses".into(), Some(FolderColor::Blue));
        let of = |colors: &FolderColors, path: &str| colors.of(&root.join(path), root);
        assert_eq!(of(&colors, "enemies"), own(FolderColor::Red));
        assert_eq!(of(&colors, "enemies/bat.png"), inside(FolderColor::Red));
        assert_eq!(of(&colors, "enemies/bosses/dragon.png"), inside(FolderColor::Blue));
        // Not those around the open folder, or everything would have it.
        assert_eq!(of(&colors, "hero.png"), None);

        colors.follow(&root.join("enemies"), &root.join("monsters"));
        assert_eq!(of(&colors, "enemies"), None);
        assert_eq!(of(&colors, "monsters"), own(FolderColor::Red));
        colors.set("/game/art/monsters/bosses".into(), None);
        assert_eq!(of(&colors, "monsters/bosses"), inside(FolderColor::Red));
        colors.forget(&root.join("monsters"));
        assert_eq!(of(&colors, "monsters/bosses"), None);
    }
}
