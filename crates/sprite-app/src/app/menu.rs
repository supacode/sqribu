//! What a menu consists of. Our own popups show it, and on macOS the system.

use eframe::egui::{self, Atom, Button, IdSalt, KeyboardShortcut, Ui, WidgetInfo, accesskit::Role, vec2};
use egui_phosphor::regular as icon;

use super::{Command, commands::shortcut_text, menu_style, theme};
use crate::widgets::paint_icon;

/// An entry of a menu.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Entry<A> {
    pub(super) icon: &'static str,
    pub(super) label: String,
    /// The shortcut to show next to it.
    pub(super) shortcut: Option<KeyboardShortcut>,
    pub(super) enabled: bool,
    /// Whether it is on, if it is something that can be.
    pub(super) checked: Option<bool>,
    pub(super) action: A,
}

impl<A> Entry<A> {
    pub(super) fn new(icon: &'static str, label: &str, enabled: bool, action: A) -> Self {
        Self {
            icon,
            label: label.to_owned(),
            shortcut: None,
            enabled,
            checked: None,
            action,
        }
    }

    pub(super) fn map<B>(self, action: impl FnOnce(A) -> B) -> Entry<B> {
        Entry {
            icon: self.icon,
            label: self.label,
            shortcut: self.shortcut,
            enabled: self.enabled,
            checked: self.checked,
            action: action(self.action),
        }
    }
}

/// `None` is a line between groups of entries.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Menu<A = Command>(Vec<Option<Entry<A>>>);

impl<A> Default for Menu<A> {
    fn default() -> Self {
        Self(Vec::new())
    }
}

impl<A: Clone> Menu<A> {
    pub(super) fn add(&mut self, entry: Entry<A>) {
        self.0.push(Some(entry));
    }

    /// Starts another group, if there is anything before it.
    pub(super) fn separator(&mut self) {
        if self.0.last().is_some_and(Option::is_some) {
            self.0.push(None);
        }
    }

    /// A list to choose one from, with a mark at the one there is now.
    pub(super) fn choice(&mut self, label: &str, chosen: bool, action: A) {
        let checked = Some(chosen);
        self.add(Entry { checked, ..Entry::new("", label, true, action) });
    }

    pub(super) fn entries(&self) -> &[Option<Entry<A>>] {
        &self.0
    }

    pub(super) fn entries_mut(&mut self) -> impl Iterator<Item = &mut Entry<A>> {
        self.0.iter_mut().flatten()
    }

    /// Shows it as the contents of a popup. Returns what was chosen.
    pub(super) fn show(&self, ui: &mut Ui) -> Option<A> {
        menu_style(ui);
        // If some have a check mark, the others leave room for one, so that
        // the labels line up.
        let checks = self.0.iter().flatten().any(|entry| entry.checked.is_some());
        let icons = self.0.iter().flatten().any(|entry| !entry.icon.is_empty());
        let mut chosen = None;
        for entry in &self.0 {
            match entry {
                Some(entry) if entry.show(ui, checks, icons) => chosen = Some(entry.action.clone()),
                Some(_) => {}
                None => {
                    ui.separator();
                }
            }
        }
        chosen
    }
}

impl<A> Entry<A> {
    fn show(&self, ui: &mut Ui, checks: bool, icons: bool) -> bool {
        // The icons are painted separately, to be in the middle of the row.
        let (mark, picture) = (IdSalt::new("mark"), IdSalt::new("picture"));
        let space = |id, width| Atom::custom(id, vec2(width, 16.0));
        let label = self.label.as_str();
        let button = match (checks, icons) {
            (true, true) => Button::new((space(mark, 14.0), space(picture, 16.0), label)),
            (true, false) => Button::new((space(mark, 14.0), label)),
            (false, true) => Button::new((space(picture, 16.0), label)),
            (false, false) => Button::new(label),
        };
        let hint = self.shortcut.map(|shortcut| shortcut_text(ui.ctx(), &shortcut));
        let button = button.gap(8.0).shortcut_text(hint.unwrap_or_default());
        let response = ui.add_enabled_ui(self.enabled, |ui| {
            let button = button.atom_ui(ui);
            let colors = theme::colors();
            if let Some(rect) = button.rect(mark)
                && self.checked == Some(true)
            {
                paint_icon(ui.painter(), rect, icon::CHECK, 14.0, colors.text);
            }
            if let Some(rect) = button.rect(picture) {
                paint_icon(ui.painter(), rect, self.icon, 16.0, colors.muted);
            }
            button.response
        });
        let response: egui::Response = response.inner;
        response.widget_info(|| match self.checked {
            Some(on) => WidgetInfo::selected(Role::CheckBox, self.enabled, on, label),
            None => WidgetInfo::labeled(Role::Button, self.enabled, label),
        });
        response.clicked()
    }
}
