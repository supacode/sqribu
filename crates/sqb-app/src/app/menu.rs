//! What a menu consists of. Our own popups show it, and on macOS the system.

use eframe::egui::{
    self, Atom, Button, Color32, IdSalt, KeyboardShortcut, Rect, ScrollArea, Ui, Vec2, WidgetInfo, accesskit::Role,
    containers::menu::SubMenuButton, pos2, vec2,
};
use egui_phosphor::regular as icon;

use super::{Command, commands::shortcut_text, menu_style, theme};
use crate::widgets::{paint_folder, paint_icon};

/// The frame of a popup.
const AROUND: f32 = 16.0;
/// Enough to see that there is more.
const LEAST: f32 = 80.0;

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
    /// Shows a folder in this color instead of the icon.
    pub(super) folder: Option<Color32>,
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
            folder: None,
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
            folder: self.folder,
            action: action(self.action),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub(super) enum Item<A> {
    /// Between groups of entries.
    Line,
    Entry(Entry<A>),
    /// Another menu, which opens next to this one.
    Menu {
        icon: &'static str,
        label: String,
        menu: Menu<A>,
    },
}

#[derive(Clone, Debug, PartialEq)]
pub(super) struct Menu<A = Command>(Vec<Item<A>>);

impl<A> Default for Menu<A> {
    fn default() -> Self {
        Self(Vec::new())
    }
}

impl<A: Clone> Menu<A> {
    pub(super) fn add(&mut self, entry: Entry<A>) {
        self.0.push(Item::Entry(entry));
    }

    /// Starts another group, if there is anything before it.
    pub(super) fn separator(&mut self) {
        if self.0.last().is_some_and(|item| !matches!(item, Item::Line)) {
            self.0.push(Item::Line);
        }
    }

    /// Adds another menu. It cannot be opened if there is nothing in it.
    pub(super) fn submenu(&mut self, icon: &'static str, label: &str, menu: Self) {
        self.0.push(Item::Menu { icon, label: label.to_owned(), menu });
    }

    /// A list to choose one from, with a mark at the one there is now.
    pub(super) fn choice(&mut self, label: &str, chosen: bool, action: A) {
        let checked = Some(chosen);
        self.add(Entry { checked, ..Entry::new("", label, true, action) });
    }

    pub(super) fn items(&self) -> &[Item<A>] {
        &self.0
    }

    /// All entries from top to bottom, with those of a menu inside in its place.
    pub(super) fn entries(&self) -> Vec<&Entry<A>> {
        let entries = self.0.iter().flat_map(|item| match item {
            Item::Line => Vec::new(),
            Item::Entry(entry) => vec![entry],
            Item::Menu { menu, .. } => menu.entries(),
        });
        entries.collect()
    }

    pub(super) fn entries_mut(&mut self) -> Vec<&mut Entry<A>> {
        let entries = self.0.iter_mut().flat_map(|item| match item {
            Item::Line => Vec::new(),
            Item::Entry(entry) => vec![entry],
            Item::Menu { menu, .. } => menu.entries_mut(),
        });
        entries.collect()
    }

    /// Shows it as the contents of a popup. Returns what was chosen.
    pub(super) fn show(&self, ui: &mut Ui) -> Option<A> {
        let window = ui.ctx().content_rect().height();
        self.scrolled(ui, window, window)
    }

    /// The same for one that opens below a bar. It may only cover the bar if it is a
    /// little too high, but not if it is scrolled anyway.
    pub(super) fn show_below(&self, ui: &mut Ui, bar: f32) -> Option<A> {
        let window = ui.ctx().content_rect().height();
        self.scrolled(ui, window, window - bar)
    }

    /// The same as a list that is never higher than that.
    pub(super) fn show_as_list(&self, ui: &mut Ui, highest: f32) -> Option<A> {
        let highest = highest.min(ui.ctx().content_rect().height());
        self.scrolled(ui, highest, highest)
    }

    /// If it is higher than `most`, it can be scrolled within `room`. Both are with
    /// the frame around it.
    fn scrolled(&self, ui: &mut Ui, most: f32, room: f32) -> Option<A> {
        let (most, room) = ((most - AROUND).max(LEAST), (room - AROUND).max(LEAST));
        let id = ui.scope_id().with("size of the menu");
        let known: Option<Vec2> = ui.data(|data| data.get_temp(id));
        let (chosen, size) = match known.filter(|size| size.y > most) {
            Some(size) => {
                let list = ScrollArea::vertical().id_salt(id).max_height(room).min_scrolled_height(room);
                let shown = list.show(ui, |ui| {
                    // Without the other rows it would be as narrow as those that show.
                    ui.set_min_width(size.x);
                    self.rows(ui)
                });
                (shown.inner, vec2(size.x, shown.content_size.y))
            }
            None => {
                let shown = ui.scope(|ui| self.rows(ui));
                (shown.inner, shown.response.rect.size())
            }
        };
        if known != Some(size) {
            ui.data_mut(|data| data.insert_temp(id, size));
            if size.y > most {
                ui.ctx().request_discard("the menu needs a scroll bar");
            }
        }
        chosen
    }

    fn rows(&self, ui: &mut Ui) -> Option<A> {
        menu_style(ui);
        // If some have a check mark, the others leave room for one, so that
        // the labels line up.
        let checks = self.0.iter().any(|item| {
            matches!(item, Item::Entry(entry) if entry.checked.is_some())
        });
        let icons = self.0.iter().any(|item| match item {
            Item::Line => false,
            Item::Entry(Entry { icon, .. }) | Item::Menu { icon, .. } => !icon.is_empty(),
        });
        let mut chosen = None;
        for item in &self.0 {
            match item {
                Item::Entry(entry) if entry.show(ui, checks, icons) => {
                    chosen = Some(entry.action.clone());
                }
                Item::Entry(_) => {}
                Item::Line => {
                    ui.separator();
                }
                Item::Menu { icon, label, menu } => {
                    let inside = submenu(ui, checks, icons, icon, label, menu);
                    chosen = inside.or(chosen);
                }
            }
        }
        chosen
    }
}

/// Returns what was chosen in it.
fn submenu<A: Clone>(
    ui: &mut Ui,
    checks: bool,
    icons: bool,
    icon: &str,
    label: &str,
    menu: &Menu<A>,
) -> Option<A> {
    let picture = IdSalt::new("picture");
    let space = |id, width| Atom::custom(id, vec2(width, 16.0));
    let mark = space(IdSalt::new("mark"), 14.0);
    let button = match (checks, icons) {
        (true, true) => Button::new((mark, space(picture, 16.0), label)),
        (true, false) => Button::new((mark, label)),
        (false, true) => Button::new((space(picture, 16.0), label)),
        (false, false) => Button::new(label),
    };
    let button = SubMenuButton::from_button(button.gap(8.0).right_text(SubMenuButton::arrow_atom(None)));
    ui.add_enabled_ui(!menu.0.is_empty(), |ui| {
        let (response, inside) = button.ui(ui, |ui| menu.show(ui));
        if icons {
            // Where the picture of an entry would be.
            let padding = ui.spacing().button_padding.x;
            let left = response.rect.left() + padding + if checks { 22.0 } else { 0.0 };
            let middle = pos2(left + 8.0, response.rect.center().y);
            let rect = Rect::from_center_size(middle, Vec2::splat(16.0));
            paint_icon(ui.painter(), rect, icon, 16.0, theme::colors().muted);
        }
        inside.and_then(|inside| inside.inner)
    })
    .inner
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
                match self.folder {
                    Some(color) => paint_folder(ui.painter(), rect, 16.0, false, color),
                    None => paint_icon(ui.painter(), rect, self.icon, 16.0, colors.muted),
                }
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
