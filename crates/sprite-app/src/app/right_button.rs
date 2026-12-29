//! What dragging with the right mouse button does on the canvas. Most of it is
//! what another tool does, which is borrowed until the button is let go.

use eframe::egui::{Modifiers, Ui};
use serde::{Deserialize, Serialize};

use super::{App, Drag, Tool, inks::Kind, menu::Menu};
use crate::widgets::switch_row;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(super) enum RightButton {
    /// Uses the tool with the right color.
    #[default]
    SecondColor,
    PickColor,
    Erase,
    Pan,
    Select,
    Lasso,
    /// Moves the layer that is there.
    Move,
}

impl RightButton {
    const ALL: [Self; 7] =
        [Self::SecondColor, Self::PickColor, Self::Erase, Self::Pan, Self::Select, Self::Lasso, Self::Move];

    fn name(self) -> &'static str {
        match self {
            Self::SecondColor => "Paint",
            Self::PickColor => "Pick a color",
            Self::Erase => "Erase",
            Self::Pan => "Pan",
            Self::Select => "Select",
            Self::Lasso => "Select with a lasso",
            Self::Move => "Move a layer",
        }
    }

    /// For the menu that is there as long as clicking opens it.
    pub(super) fn instead_of_menu(self) -> &'static str {
        match self {
            Self::SecondColor => "Paint with Right-Click Instead",
            Self::PickColor => "Pick Colors with Right-Click Instead",
            Self::Erase => "Erase with Right-Click Instead",
            Self::Pan => "Pan with Right-Click Instead",
            Self::Select | Self::Lasso => "Select with Right-Click Instead",
            Self::Move => "Move Layers with Right-Click Instead",
        }
    }

    /// For the list of shortcuts.
    pub(super) fn row(self) -> (&'static str, &'static str) {
        let label = if self == Self::SecondColor { "Paint with the right color" } else { self.name() };
        (label, "Right drag")
    }

    fn tool(self) -> Option<Tool> {
        match self {
            Self::Erase => Some(Tool::Eraser),
            Self::Select => Some(Tool::Marquee),
            Self::Lasso => Some(Tool::Lasso),
            Self::Move => Some(Tool::Move),
            Self::SecondColor | Self::PickColor | Self::Pan => None,
        }
    }
}

/// A tool that is only in use for a drag.
#[derive(Clone, Copy)]
pub(super) struct Borrowed {
    tool: Tool,
    /// The one to go back to.
    usual: Tool,
}

impl App {
    /// Whether the right button does something else than the tool would. Some
    /// tools have a use of their own for it.
    fn right_button_replaces(&self, modifiers: Modifiers) -> bool {
        let own = matches!(self.tool, Tool::Eraser | Tool::Eyedropper | Tool::Move | Tool::Slice | Tool::Text | Tool::Zoom)
            || self.tool.selects()
            || self.ink_kind() == Kind::Shade;
        // These go on with what has been started, or pick a color as ever.
        let busy = self.project.corners.is_some() || self.brushes.taking || modifiers.alt;
        !busy
            && match self.right_button {
                RightButton::SecondColor => false,
                RightButton::Pan => true,
                _ => !own,
            }
    }

    /// Prepares a drag with the right button. Returns whether it is one for the
    /// right color, and what is dragged if that is clear already.
    pub(super) fn start_right_drag(&mut self, modifiers: Modifiers) -> (bool, Option<Drag>) {
        if !self.right_button_replaces(modifiers) {
            return (true, None);
        }
        if let Some(tool) = self.right_button.tool() {
            self.borrowed = Some(Borrowed { tool, usual: self.tool });
            self.tool = tool;
        }
        let drag = match self.right_button {
            RightButton::Pan => Some(Drag::Pan),
            RightButton::PickColor => Some(Drag::Pick { secondary: false }),
            _ => None,
        };
        (false, drag)
    }

    /// Goes back to the usual tool, unless another one was chosen meanwhile.
    pub(super) fn give_tool_back(&mut self) {
        if let Some(borrowed) = self.borrowed.take().filter(|borrowed| borrowed.tool == self.tool) {
            self.tool = borrowed.usual;
        }
    }

    pub(super) fn right_button_rows(&mut self, ui: &mut Ui) {
        switch_row(ui, &mut self.right_click_menus, "Right-click opens menus")
            .on_hover_text("If not, the right button is for dragging right away. In lists it takes the right color");
        let mut menu = Menu::default();
        for (place, choice) in RightButton::ALL.iter().enumerate() {
            menu.choice(choice.name(), *choice == self.right_button, place);
        }
        if let Some(place) = self.choice_row(ui, "Right drag", menu) {
            self.right_button = RightButton::ALL[place];
        }
    }
}
