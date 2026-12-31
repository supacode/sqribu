//! Properties that extensions of other programs have put on parts of a sprite.
//! Nobody else has to know what they mean.

use std::{collections::BTreeMap, sync::Arc};

use crate::{Properties, Value};

/// Properties by the name of the extension that they belong to. Copies share them,
/// as nothing changes them.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ExtensionData(Option<Arc<Kept>>);

#[derive(Debug, PartialEq, Eq)]
struct Kept {
    maps: BTreeMap<String, Properties>,
    /// How much memory they take. Counting that takes long.
    bytes: usize,
}

impl ExtensionData {
    pub(crate) const NONE: Self = Self(None);

    /// Extensions without any properties are left out.
    pub fn new(mut maps: BTreeMap<String, Properties>) -> Self {
        maps.retain(|_, properties| !properties.is_empty());
        if maps.is_empty() {
            return Self::NONE;
        }
        let bytes = maps.iter().map(|(name, map)| size_of::<(String, Properties)>() + name.len() + size_of_map(map)).sum();
        Self(Some(Arc::new(Kept { maps, bytes })))
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_none()
    }

    pub fn len(&self) -> usize {
        self.iter().count()
    }

    /// Those of one extension.
    pub fn get(&self, extension: &str) -> &[(String, Value)] {
        self.0.as_ref().and_then(|kept| kept.maps.get(extension)).map_or(&[], |map| map)
    }

    /// The same with other properties for one of the extensions.
    pub fn with(&self, extension: &str, properties: Properties) -> Self {
        let mut maps = self.0.as_ref().map(|kept| kept.maps.clone()).unwrap_or_default();
        maps.insert(extension.to_owned(), properties);
        Self::new(maps)
    }

    /// The names of the extensions with their properties, in alphabetical order.
    pub fn iter(&self) -> impl Iterator<Item = (&str, &Properties)> {
        let maps = self.0.iter().flat_map(|kept| &kept.maps);
        maps.map(|(name, properties)| (name.as_str(), properties))
    }

    /// Counts them for the undo steps.
    pub(crate) fn count(&self, parts: &mut crate::memory::Parts) {
        self.0.iter().for_each(|kept| parts.share(kept, kept.bytes));
    }
}

/// What a map has besides itself.
pub(crate) fn size_of_map(map: &Properties) -> usize {
    size_of_val(&map[..]) + map.iter().map(|(name, value)| name.len() + size_of_value(value)).sum::<usize>()
}

fn size_of_value(value: &Value) -> usize {
    match value {
        Value::Text(text) => text.len(),
        Value::List(values) => size_of_val(&values[..]) + values.iter().map(size_of_value).sum::<usize>(),
        Value::Map(map) => size_of_map(map),
        _ => 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        Bounds, CelRange, Document, Excerpt, Sprite, SpriteProperties, TilesetProperties, Transform, UserData, decode_aseprite,
        encode_aseprite,
    };

    /// With the text `text` somewhere inside.
    fn note(text: &str) -> UserData {
        let deep = Value::List(vec![Value::Whole(5), Value::Map(vec![("in".into(), Value::Text(text.into()))])]);
        let maps = [("maker/one".to_owned(), vec![("a".to_owned(), deep)]), ("maker/two".to_owned(), Vec::new())];
        UserData { extensions: ExtensionData::new(maps.into()), ..UserData::default() }
    }

    fn all(doc: &Document) -> CelRange {
        CelRange::between((0, 0), (doc.sprite().layers().len() - 1, doc.sprite().frames().len() - 1))
    }

    /// With something on everything that can have it.
    fn sample() -> Document {
        let mut doc = Document::new(8, 8);
        let none = UserData::default();
        doc.add_tilemap(None, 4, 4);
        doc.stamp(1, 1, 1, [9, 8, 7, 255]);
        doc.commit();
        doc.change_user_data(&[0, 1], &none, &note("layer"));
        doc.change_cel_user_data(&all(&doc), &none, &note("cel"));
        doc.set_sprite_properties(SpriteProperties { user_data: note("sprite"), ..doc.sprite().properties() });
        let set = doc.sprite().tilesets()[0].properties();
        doc.set_tileset_properties(0, TilesetProperties { user_data: note("tileset"), ..set });
        doc.change_tile_user_data(0, &[1], &none, &note("tile"));
        let mut tag = doc.suggest_tag();
        tag.set_user_data(note("tag"));
        doc.add_tag(tag);
        let slice = doc.add_slice(Bounds { x: 0, y: 0, width: 2, height: 2 });
        doc.set_slice_user_data(slice, note("slice"));
        doc
    }

    fn reopened(sprite: &Sprite) -> Sprite {
        let loaded = decode_aseprite(&encode_aseprite(sprite)).unwrap();
        assert!(loaded.unsupported.is_empty(), "{:?}", loaded.unsupported);
        loaded.sprite
    }

    #[test]
    fn properties_of_one_extension_can_be_changed() {
        let one = |value| vec![("a".to_owned(), Value::Whole(value))];
        let data = ExtensionData::default().with("x", one(1)).with("y", one(2)).with("x", one(3));
        assert_eq!((data.get("x"), data.get("y"), data.get("z")), (&one(3)[..], &one(2)[..], &[][..]));
        assert_eq!(data.with("x", Vec::new()).with("y", Vec::new()), ExtensionData::default());
    }

    #[test]
    fn everything_keeps_it_in_files() {
        let doc = sample();
        assert_eq!(&reopened(doc.sprite()), doc.sprite());
        assert_eq!(note("a").extensions.len(), 1);
        // Images have no room for it.
        let mut doc = Document::new(2, 2);
        doc.change_user_data(&[0], &UserData::default(), &note("a"));
        assert!(!doc.sprite().is_flat());
    }

    #[test]
    fn it_goes_where_the_rest_goes() {
        let mut doc = sample();
        doc.duplicate_layer();
        assert_eq!(doc.sprite().layers()[2].user_data, note("layer"));
        doc.add_frame(true);
        assert_eq!(*doc.sprite().layers()[2].cel_user_data(1), note("cel"));
        doc.move_cels(&CelRange::between((0, 1), (0, 1)), &CelRange::between((0, 2), (0, 2)), true).unwrap();
        assert_eq!(*doc.sprite().layers()[0].cel_user_data(2), note("cel"));
        doc.duplicate_tileset(0, None);
        assert_eq!(doc.sprite().tilesets()[1].user_data, note("tileset"));
        assert_eq!(*doc.sprite().tilesets()[1].tile_user_data(1), note("tile"));
        let slice = doc.duplicate_slice(0);
        assert_eq!(doc.sprite().slices()[slice].user_data().extensions, note("slice").extensions);
        doc.transform_sprite(Transform::Clockwise).unwrap();
        assert_eq!(*doc.sprite().layers()[0].cel_user_data(2), note("cel"));
        assert_eq!(&reopened(doc.sprite()), doc.sprite());

        // Also into a sprite that knows nothing of the extension yet.
        let mut other = Document::new(8, 8);
        let layers = Excerpt::of_layers(doc.sprite(), &[1], 0).unwrap();
        other.insert_excerpt(&layers, 1).unwrap();
        assert_eq!(other.sprite().layers()[1].user_data, note("layer"));
        assert_eq!(*other.sprite().tilesets()[0].tile_user_data(1), note("tile"));
        assert_eq!(&reopened(other.sprite()), other.sprite());
    }

    #[test]
    fn changing_the_rest_leaves_it_alone() {
        let mut doc = sample();
        let before = doc.sprite().layers()[0].user_data.clone();
        let after = UserData { text: "arm".into(), ..before.clone() };
        doc.change_user_data(&[0, 1], &before, &after);
        for layer in doc.sprite().layers() {
            assert_eq!(layer.user_data, UserData { text: "arm".into(), ..note("layer") });
        }
    }
}
