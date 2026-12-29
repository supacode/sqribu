//! Prints what is in a file, one name in each line.

use sprite_core::Sprite;

use super::{job::Job, options::Flag};

/// What to print about each file.
#[derive(Clone, Copy, Default)]
pub(super) struct Lists {
    pub(super) layers: bool,
    pub(super) hierarchy: bool,
    pub(super) tags: bool,
    pub(super) slices: bool,
}

impl Job<'_> {
    /// Prints the lists for the file that was just opened.
    pub(super) fn list(&mut self) {
        let Some(sprite) = self.opened.last().map(|open| open.doc.sprite()) else {
            return;
        };
        let lists = self.settings.lists;
        let mut text = String::new();
        if lists.layers {
            lines(&mut text, visible(sprite).map(|layer| sprite.layers()[layer].name.as_str()));
        }
        if lists.hierarchy {
            hierarchy(&mut text, sprite, 0..sprite.layers().len(), 0);
            text.push('\n');
        }
        if lists.tags {
            lines(&mut text, sprite.tags().iter().map(|tag| tag.name.as_str()));
        }
        if lists.slices {
            lines(&mut text, sprite.slices().iter().map(|slice| slice.name.as_str()));
        }
        self.print(&text);
        self.used_settings(|flag| {
            matches!(flag, Flag::ListLayers | Flag::ListLayerHierarchy | Flag::ListTags | Flag::ListSlices)
        });
    }
}

fn lines<'a>(text: &mut String, names: impl Iterator<Item = &'a str>) {
    for name in names {
        text.push_str(name);
        text.push('\n');
    }
}

/// From bottom to top, each group after what is in it.
fn visible(sprite: &Sprite) -> impl Iterator<Item = usize> {
    (0..sprite.layers().len()).filter(|layer| sprite.is_visible(*layer))
}

/// The same with each group before what is in it, which is further to the right.
fn hierarchy(text: &mut String, sprite: &Sprite, layers: std::ops::Range<usize>, level: usize) {
    let parent = |layer: usize| sprite.parents(layer).count() == level;
    for layer in layers.filter(|layer| parent(*layer) && sprite.is_visible(*layer)) {
        let slash = if sprite.layers()[layer].is_group() { "/" } else { "" };
        *text += &format!("{}{}{slash}\n", "  ".repeat(level), sprite.layers()[layer].name);
        hierarchy(text, sprite, sprite.contents(layer), level + 1);
    }
}

#[cfg(test)]
mod tests {
    use crate::cli::testing::{Folder, walk};
    use sprite_core::{Bounds, Tag};

    #[test]
    fn names_are_printed() {
        let folder = Folder::new("lists");
        let mut doc = walk();
        for (layer, name) in ["sky", "arm", "hand", "sketch"].into_iter().enumerate() {
            if layer > 0 {
                doc.add_layer();
            }
            doc.rename_layer(layer, name);
        }
        doc.group_layers(&[1, 2]);
        doc.rename_layer(3, "hero");
        doc.set_layers_visible(&[4], false);
        for name in ["b", "a"] {
            doc.add_tag(Tag { name: name.into(), ..doc.suggest_tag() });
        }
        let slice = doc.add_slice(Bounds { x: 0, y: 0, width: 1, height: 1 });
        doc.rename_slice(slice, "head");
        folder.add("a.aseprite", &doc);
        folder.add("b.aseprite", &walk());

        assert_eq!(folder.batch("--list-layers @a.aseprite"), "sky\narm\nhand\nhero\n");
        assert_eq!(folder.batch("--all-layers --list-layer-hierarchy @a.aseprite"), "sky\nhero/\n  arm\n  hand\nsketch\n\n");
        // For all files behind it.
        assert_eq!(folder.batch("--list-slices --list-tags @a.aseprite @b.aseprite --list-layers @b.aseprite"), "b\na\nhead\nLayer 1\n");
        let (_, out, err) = folder.run("-b @a.aseprite --list-tags");
        assert_eq!((out.as_str(), err.contains("--list-tags changed nothing")), ("", true));
    }
}
