//! Names for the colors of a palette.

use std::{collections::BTreeMap, sync::Arc};

use crate::{Color, Document, Sprite, memory::Parts};

/// The names of some palette entries, by their place.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ColorNames(Arc<BTreeMap<usize, String>>);

impl FromIterator<(usize, String)> for ColorNames {
    /// Empty ones are left out.
    fn from_iter<T: IntoIterator<Item = (usize, String)>>(names: T) -> Self {
        Self(Arc::new(names.into_iter().filter(|(_, name)| !name.is_empty()).collect()))
    }
}

impl ColorNames {
    pub fn get(&self, place: usize) -> Option<&str> {
        self.0.get(&place).map(String::as_str)
    }

    pub fn iter(&self) -> impl Iterator<Item = (usize, &str)> {
        self.0.iter().map(|(place, name)| (*place, name.as_str()))
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// An empty name takes it away.
    pub(crate) fn set(&mut self, place: usize, name: &str) {
        let names = Arc::make_mut(&mut self.0);
        if name.is_empty() {
            names.remove(&place);
        } else {
            names.insert(place, name.to_owned());
        }
    }

    /// Once the entries are elsewhere. Those of entries that are gone go as well.
    pub(crate) fn moved(&self, place: impl Fn(usize) -> Option<usize>) -> Self {
        if self.is_empty() {
            return self.clone();
        }
        self.iter().filter_map(|(old, name)| Some((place(old)?, name.to_owned()))).collect()
    }

    /// For another palette that has much in common with the old one, so that names
    /// stay with their colors.
    pub(crate) fn follow(&self, old: &[Color], new: &[Color]) -> Self {
        let stays = |place: usize| place < old.len() && old.get(place) == new.get(place);
        let mut free: Vec<bool> = (0..new.len()).map(|place| !stays(place)).collect();
        self.iter()
            .filter_map(|(place, name)| {
                let color = old.get(place)?;
                let found = if stays(place) { place } else { (0..new.len()).find(|i| free[*i] && new[*i] == *color)? };
                free[found] = false;
                Some((found, name.to_owned()))
            })
            .collect()
    }

    pub(crate) fn count(&self, parts: &mut Parts) {
        let text: usize = self.0.values().map(String::len).sum();
        parts.share(&self.0, text + self.0.len() * size_of::<(usize, String)>());
    }
}

impl Sprite {
    /// The names of colors in [`Self::palette`].
    pub fn color_names(&self) -> &ColorNames {
        &self.color_names
    }
}

impl Document {
    /// Names a palette entry, or takes the name away if it is empty.
    pub fn set_color_name(&mut self, place: usize, name: &str) {
        let sprite = self.sprite();
        // Line breaks would end it in some files.
        let name = name.trim().replace(char::is_control, " ");
        if place >= sprite.palette().len() || sprite.color_names.get(place).unwrap_or_default() == name {
            return;
        }
        self.named(t!("core.color_names.name_color")).edit(None, |state| state.sprite.color_names.set(place, &name));
    }

    /// Like [`Self::set_palette`], with colors that may have names.
    pub fn set_named_palette(&mut self, colors: &[Color], names: &ColorNames, keep_positions: bool) {
        self.commit();
        let mut sprite = self.sprite().clone();
        if colors.iter().any(|color| color[3] != 0) {
            sprite.replace_palette(colors, keep_positions);
            sprite.color_names = names.follow(colors, &sprite.palette);
        }
        self.change_palette(sprite);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{SpriteProperties, TRANSPARENT, decode_aseprite, encode_aseprite};

    const RED: Color = [200, 40, 30, 255];
    const GREEN: Color = [40, 200, 30, 255];
    const BLUE: Color = [30, 40, 200, 255];

    fn named(doc: &Document) -> Vec<(Color, &str)> {
        let sprite = doc.sprite();
        sprite.color_names().iter().map(|(place, name)| (sprite.palette()[place], name)).collect()
    }

    /// Red and two blues, of which the second has a name.
    fn sample() -> Document {
        let mut doc = Document::new(2, 2);
        doc.set_palette(&[RED, BLUE, BLUE], false);
        doc.set_color_name(0, "Skin");
        doc.set_color_name(2, " Deep\nsea ");
        doc
    }

    #[test]
    fn colors_have_names() {
        let mut doc = sample();
        assert_eq!(named(&doc), [(RED, "Skin"), (BLUE, "Deep sea")]);
        let steps = doc.step_count();
        doc.set_color_name(0, "Skin");
        doc.set_color_name(9, "Nothing");
        assert_eq!(doc.step_count(), steps);
        // It is for the entry, whatever its color.
        doc.set_palette_color(0, GREEN);
        assert_eq!(named(&doc)[0], (GREEN, "Skin"));
        doc.set_color_name(0, "");
        assert_eq!(named(&doc), [(BLUE, "Deep sea")]);
        doc.undo();
        assert_eq!(named(&doc)[0], (GREEN, "Skin"));
    }

    #[test]
    fn names_stay_with_their_colors() {
        let mut doc = sample();
        doc.reverse_palette();
        assert_eq!(doc.sprite().color_names().iter().collect::<Vec<_>>(), [(0, "Deep sea"), (2, "Skin")]);
        doc.remove_palette_colors(&[1, 2]);
        assert_eq!(named(&doc), [(BLUE, "Deep sea")]);

        let mut doc = sample();
        doc.stamp(0, 0, 1, GREEN);
        doc.convert_to_indexed();
        assert_eq!(doc.sprite().palette().len(), 5);
        assert_eq!(named(&doc), [(RED, "Skin"), (BLUE, "Deep sea")]);
        doc.stamp(1, 1, 1, doc.sprite().pixel_for(RED, None));
        doc.set_sprite_properties(SpriteProperties { transparent: Some(1), ..doc.sprite().properties() });
        assert!(doc.sprite().palette()[1] == TRANSPARENT);
        assert_eq!(named(&doc), [(RED, "Skin"), (BLUE, "Deep sea")]);
        doc.convert_to_rgb();
        assert_eq!(named(&doc).len(), 2);
        // Other palettes come with their own.
        doc.set_palette(&[RED, BLUE], false);
        assert!(doc.sprite().color_names().is_empty());
        let names = [(1, "Sea".to_owned())].into_iter().collect();
        doc.set_named_palette(&[RED, BLUE], &names, false);
        assert_eq!(named(&doc), [(BLUE, "Sea")]);
    }

    #[test]
    fn files_keep_them() {
        let mut doc = sample();
        doc.add_frame(true);
        doc.add_frame(true);
        doc.separate_palette(&[1]);
        doc.select_frame(1);
        doc.set_color_name(0, "Lava");
        let loaded = decode_aseprite(&encode_aseprite(doc.sprite())).unwrap();
        assert!(loaded.unsupported.is_empty(), "{:?}", loaded.unsupported);
        assert_eq!(loaded.sprite, *doc.sprite());
        let mut back = Document::from_sprite(loaded.sprite);
        for (frame, name) in [(0, "Skin"), (1, "Lava"), (2, "Skin")] {
            back.select_frame(frame);
            assert_eq!(named(&back)[0], (RED, name));
        }
    }
}
