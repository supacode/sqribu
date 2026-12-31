//! Where in the menus the commands of extensions are. They name groups for that,
//! which are parts of menus or menus that they have added themselves.

use std::collections::HashMap;

use egui_phosphor::regular as icon;

use super::running::{Added, Running, What};
use crate::app::{App, Command, menu::Menu};

/// How many menus can be inside each other.
const DEEPEST: usize = 8;
/// How many entries there can be until they get a menu of their own, which is sooner in
/// a menu that is long itself.
const MOST: usize = 4;
const LONG: usize = 15;

/// A menu that takes commands of extensions.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(in crate::app) enum Place {
    Scripts,
    Export,
    PasteSpecial,
    Select,
    Transform,
    Effects,
    Sprite,
    Palette,
    Layer,
    Cel,
    Frame,
    Tag,
    Slice,
    /// What the canvas shows.
    Canvas,
    Screen,
    Help,
    /// For everything else. The menus that would fit are as long as they can be.
    Elsewhere,
}

/// By what the names of groups start with.
const GROUPS: &[(&str, Place)] = &[
    ("file_scripts", Place::Scripts),
    ("file_export", Place::Export),
    ("edit_paste_special", Place::PasteSpecial),
    ("edit_insert", Place::PasteSpecial),
    ("edit_transform", Place::Transform),
    ("edit_fx", Place::Effects),
    ("select_", Place::Select),
    ("sprite_", Place::Sprite),
    ("palette_", Place::Palette),
    ("layer_", Place::Layer),
    ("cel_", Place::Cel),
    ("frame_", Place::Frame),
    ("tag_", Place::Tag),
    ("slice_", Place::Slice),
    ("view_canvas_helpers", Place::Canvas),
    ("view_extras", Place::Canvas),
    ("view_new", Place::Screen),
    ("view_screen", Place::Screen),
    ("help_", Place::Help),
];

fn place(group: &str) -> Place {
    GROUPS.iter().find(|(start, _)| group.starts_with(start)).map_or(Place::Elsewhere, |(_, place)| *place)
}

#[derive(Debug, PartialEq)]
pub(in crate::app) enum Node {
    Line,
    /// A command by its place.
    Command(usize),
    Menu(String, Vec<Node>),
}

/// What is in a list, without lines that have nothing on one side.
fn tidy(mut nodes: Vec<Node>) -> Vec<Node> {
    nodes.dedup_by(|one, other| (&*one, &*other) == (&Node::Line, &Node::Line));
    if nodes.first() == Some(&Node::Line) {
        nodes.remove(0);
    }
    nodes.pop_if(|last| *last == Node::Line);
    nodes
}

fn inside(all: &[&Added], group: &str, depth: usize) -> Vec<Node> {
    if depth == DEEPEST {
        return Vec::new();
    }
    let nodes = all.iter().enumerate().filter(|(_, added)| added.group.as_deref() == Some(group));
    tidy(nodes.filter_map(|(index, added)| node(all, index, added, depth)).collect())
}

/// Several extensions can have a menu with the same name. Only the first one is there,
/// with what belongs to any of them.
fn node(all: &[&Added], index: usize, added: &Added, depth: usize) -> Option<Node> {
    Some(match &added.what {
        What::Line => Node::Line,
        What::Command(command) => Node::Command(command.place),
        What::Menu { id, title } => {
            let is_first = !all[..index].iter().any(|other| matches!(&other.what, What::Menu { id: other, .. } if other == id));
            is_first.then(|| Node::Menu(title.clone(), inside(all, id, depth + 1)))?
        }
    })
}

/// What all extensions have added, by where it is.
pub(super) fn menus(running: &[Running]) -> HashMap<Place, Vec<Node>> {
    sorted(&running.iter().flat_map(|running| &running.added).collect::<Vec<_>>())
}

fn sorted(all: &[&Added]) -> HashMap<Place, Vec<Node>> {
    let mut menus: HashMap<_, Vec<_>> = HashMap::new();
    for (index, added) in all.iter().enumerate() {
        let Some(group) = &added.group else {
            continue;
        };
        // It is inside of that one then.
        if all.iter().any(|other| matches!(&other.what, What::Menu { id, .. } if id == group)) {
            continue;
        }
        if let Some(node) = node(all, index, added, 0) {
            menus.entry(place(group)).or_default().push(node);
        }
    }
    menus.into_iter().map(|(place, nodes)| (place, tidy(nodes))).filter(|(_, nodes)| !nodes.is_empty()).collect()
}

impl App {
    /// Adds what extensions have for a menu to the end of it.
    pub(in crate::app) fn added_items(&self, menu: &mut Menu, place: Place) {
        let Some(nodes) = self.extensions.scripted.menus.get(&place) else {
            return;
        };
        let most = if menu.items().len() > LONG { 1 } else { MOST };
        menu.separator();
        if place == Place::Elsewhere || nodes.len() > most {
            let mut own = Menu::default();
            self.add_nodes(&mut own, nodes);
            menu.submenu(icon::PUZZLE_PIECE, t!("extensions.places.folder_name"), own);
        } else {
            self.add_nodes(menu, nodes);
        }
    }

    fn add_nodes(&self, menu: &mut Menu, nodes: &[Node]) {
        for node in nodes {
            match node {
                Node::Line => menu.separator(),
                Node::Command(place) if self.extensions.scripted.command(*place).is_none() => {}
                Node::Command(place) => self.item(menu, Command::RunExtension(*place)),
                Node::Menu(title, nodes) => {
                    let mut inside = Menu::default();
                    self.add_nodes(&mut inside, nodes);
                    menu.submenu(icon::PUZZLE_PIECE, title, inside);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn menu(id: &str, group: &str) -> Added {
        Added { group: Some(group.into()), what: What::Menu { id: id.into(), title: id.to_uppercase() } }
    }

    fn line(group: &str) -> Added {
        Added { group: Some(group.into()), what: What::Line }
    }

    #[test]
    fn groups_are_menus_or_inside_of_others() {
        assert_eq!([place("sprite_color"), place("cel_popup_new"), place("view_tools"), place("")], [Place::Sprite, Place::Cel, Place::Elsewhere, Place::Elsewhere]);
        let all = [line("sprite_size"), menu("a", "sprite_size"), line("a"), menu("b", "a"), line("a"), line("a"), menu("c", "a"), line("a"), menu("a", "layer_new"), line("other")];
        let menus = sorted(&all.iter().collect::<Vec<_>>());
        let empty = |title: &str| Node::Menu(title.into(), vec![]);
        let expected = Node::Menu("A".into(), vec![empty("B"), Node::Line, empty("C")]);
        assert_eq!(menus, HashMap::from([(Place::Sprite, vec![expected])]));
    }

    #[test]
    fn menus_in_circles_are_left_out() {
        let all = [menu("a", "b"), menu("b", "a"), menu("c", "c"), menu("d", "sprite_size")];
        assert_eq!(sorted(&all.iter().collect::<Vec<_>>()).len(), 1);
        // However deep they are.
        let many: Vec<_> = (0..100).map(|i| menu(&format!("m{i}"), &if i == 0 { "cel_new".into() } else { format!("m{}", i - 1) })).collect();
        let menus = sorted(&many.iter().collect::<Vec<_>>());
        let mut depth = 0;
        let mut nodes = &menus[&Place::Cel];
        while let Some(Node::Menu(_, inside)) = nodes.first() {
            (depth, nodes) = (depth + 1, inside);
        }
        assert_eq!(depth, DEEPEST);
    }
}
