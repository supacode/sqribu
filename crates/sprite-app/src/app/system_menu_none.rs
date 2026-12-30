//! Where the system has no menus for us, there cannot be a [`SystemMenu`].

use eframe::egui::{KeyboardShortcut, Pos2};

use super::{Command, menu::Menu};

pub(super) enum SystemMenu {}

#[allow(dead_code)]
pub(super) enum Choice {
    Command(Command),
    Context(usize),
}

impl SystemMenu {
    pub(super) fn update(&mut self, _: Vec<Menu>) {
        match *self {}
    }

    pub(super) fn set_own_keys(&mut self, _: Option<KeyboardShortcut>, _: Option<KeyboardShortcut>) {
        match *self {}
    }

    pub(super) fn choices(&self) -> Vec<Choice> {
        match *self {}
    }

    pub(super) fn open<A: Clone>(&self, _: &Menu<A>, _: Option<Pos2>) {
        match *self {}
    }
}
