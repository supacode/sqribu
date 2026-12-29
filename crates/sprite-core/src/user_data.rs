//! Notes on parts of a sprite: a color, a text, and named values for whatever
//! reads the file. They change nothing about the artwork.

use std::fmt;

use crate::{Color, Document, Sprite};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct UserData {
    /// Never fully transparent.
    pub color: Option<Color>,
    pub text: String,
    pub properties: Properties,
}

/// Values with their names, which are all different.
pub type Properties = Vec<(String, Value)>;

/// The value of a property. Aseprite's scripts and extensions can make all of
/// these.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Value {
    Bool(bool),
    /// From the smallest `i64` to the largest `u64`.
    Whole(i128),
    Decimal(Decimal),
    Text(String),
    Point([i32; 2]),
    Size([i32; 2]),
    /// The corner, then the size.
    Rect([i32; 4]),
    List(Vec<Value>),
    Map(Properties),
    Uuid([u8; 16]),
}

/// How a decimal number is stored in a file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Precision {
    /// 16 bits before and 16 after the point.
    Fixed,
    Single,
    Double,
}

/// A decimal number that equals another one if it is stored the same.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Decimal {
    bits: u64,
    pub(crate) precision: Precision,
}

impl Decimal {
    pub fn new(value: f64) -> Self {
        Self::with(value, Precision::Double)
    }

    pub(crate) fn with(value: f64, precision: Precision) -> Self {
        Self { bits: value.to_bits(), precision }
    }

    pub fn get(self) -> f64 {
        f64::from_bits(self.bits)
    }
}

impl fmt::Debug for Decimal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.precision {
            // Without the digits that only come from having more room.
            Precision::Single => write!(f, "{:?}", self.get() as f32),
            _ => write!(f, "{:?}", self.get()),
        }
    }
}

impl fmt::Display for Value {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Bool(on) => f.write_str(if *on { "yes" } else { "no" }),
            Self::Whole(value) => write!(f, "{value}"),
            Self::Decimal(value) => write!(f, "{value:?}"),
            Self::Text(text) => f.write_str(text),
            Self::Point([x, y]) => write!(f, "{x}, {y}"),
            Self::Size([width, height]) => write!(f, "{width} × {height}"),
            Self::Rect([x, y, width, height]) => write!(f, "{width} × {height} at {x}, {y}"),
            Self::List(values) => {
                f.write_str("[")?;
                for (index, value) in values.iter().enumerate() {
                    write!(f, "{}{value}", if index > 0 { ", " } else { "" })?;
                }
                f.write_str("]")
            }
            Self::Map(properties) => {
                f.write_str("{")?;
                for (index, (name, value)) in properties.iter().enumerate() {
                    write!(f, "{}{name}: {value}", if index > 0 { ", " } else { "" })?;
                }
                f.write_str("}")
            }
            Self::Uuid(bytes) => {
                for (index, byte) in bytes.iter().enumerate() {
                    write!(f, "{}{byte:02x}", if matches!(index, 4 | 6 | 8 | 10) { "-" } else { "" })?;
                }
                Ok(())
            }
        }
    }
}

/// Adds a property, or gives the one with that name another value.
pub(crate) fn set_property(properties: &mut Properties, name: &str, value: Value) {
    match properties.iter_mut().find(|(other, _)| other == name) {
        Some((_, old)) => *old = value,
        None => properties.push((name.to_owned(), value)),
    }
}

impl UserData {
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }

    /// Does what turned `before` into `after`, leaving everything else alone.
    fn follow(&mut self, before: &Self, after: &Self) {
        if self == before {
            *self = after.clone();
            return;
        }
        if before.color != after.color {
            self.color = after.color;
        }
        if before.text != after.text {
            self.text.clone_from(&after.text);
        }
        let gone = |name: &String| {
            let has = |data: &Self| data.properties.iter().any(|(other, _)| other == name);
            has(before) && !has(after)
        };
        self.properties.retain(|(name, _)| !gone(name));
        for property in after.properties.iter().filter(|property| !before.properties.contains(property)) {
            set_property(&mut self.properties, &property.0, property.1.clone());
        }
    }
}

impl Sprite {
    /// The color of a layer, or else that of the closest group around it that has
    /// one.
    pub fn label_color(&self, layer: usize) -> Option<Color> {
        std::iter::once(layer).chain(self.parents(layer)).find_map(|layer| self.layers[layer].user_data.color)
    }
}

impl Document {
    /// Changes the color, text and properties of layers the way that `before`
    /// was changed to `after`. What is the same in both stays as it is on each.
    pub fn change_user_data(&mut self, layers: &[usize], before: &UserData, after: &UserData) {
        self.change_layers(layers, None, |layer| layer.user_data.follow(before, after));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RED: Color = [200, 40, 30, 255];

    fn data(text: &str, properties: &[(&str, i128)]) -> UserData {
        let properties = properties.iter().map(|(name, value)| ((*name).to_owned(), Value::Whole(*value)));
        UserData { color: None, text: text.into(), properties: properties.collect() }
    }

    #[test]
    fn only_what_was_changed_goes_to_all_layers() {
        let mut doc = Document::new(1, 1);
        doc.add_layer();
        let none = UserData::default();
        let (first, second) = (data("one", &[("a", 1), ("b", 2)]), data("two", &[("b", 3), ("c", 4)]));
        doc.change_user_data(&[0], &none, &first);
        doc.change_user_data(&[1], &none, &second);
        let before = doc.sprite().clone();

        let after = UserData { color: Some(RED), ..data("one", &[("a", 5), ("d", 6)]) };
        doc.change_user_data(&[0, 1], &first, &after);
        let of = |layer: usize| &doc.sprite().layers()[layer].user_data;
        assert_eq!(of(0), &after);
        let expected = UserData { color: Some(RED), ..data("two", &[("c", 4), ("a", 5), ("d", 6)]) };
        assert_eq!(of(1), &expected);
        doc.undo();
        assert_eq!(doc.sprite(), &before);

        // Nothing to do is nothing to undo.
        doc.change_user_data(&[0, 1], &first, &first);
        doc.undo();
        assert_eq!(doc.sprite().layers()[1].user_data, none);
    }

    #[test]
    fn groups_lend_their_color() {
        let mut doc = Document::new(1, 1);
        doc.group_layer();
        let color = |color| UserData { color: Some(color), ..UserData::default() };
        assert_eq!(doc.sprite().label_color(0), None);
        doc.change_user_data(&[1], &UserData::default(), &color(RED));
        assert_eq!(doc.sprite().label_color(0), Some(RED));
        doc.change_user_data(&[0], &UserData::default(), &color([1, 2, 3, 255]));
        assert_eq!(doc.sprite().label_color(0), Some([1, 2, 3, 255]));
    }

    #[test]
    fn values_can_be_read() {
        let list = Value::List(vec![Value::Whole(3), Value::Decimal(Decimal::with(f64::from(0.1_f32), Precision::Single))]);
        assert_eq!(list.to_string(), "[3, 0.1]");
        assert_eq!(Value::Decimal(Decimal::new(2.0)).to_string(), "2.0");
        let map = Value::Map(vec![("on".into(), Value::Bool(true)), ("at".into(), Value::Point([-1, 2]))]);
        assert_eq!(map.to_string(), "{on: yes, at: -1, 2}");
        assert_eq!(Value::Uuid([0xAB; 16]).to_string(), "abababab-abab-abab-abab-abababababab");
    }
}
