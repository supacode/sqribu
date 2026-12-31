use crate::{Color, ExtensionData, Key, Properties, UserData};

/// Furthest a slice may reach from the sprite's corner, so sums cannot overflow.
pub(crate) const MAX_EXTENT: i32 = 1 << 20;

/// A rectangle that may lie outside the sprite.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Bounds {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

impl Bounds {
    /// The smallest bounds holding two pixels.
    pub fn around(a: (i32, i32), b: (i32, i32)) -> Self {
        Self {
            x: a.0.min(b.0),
            y: a.1.min(b.1),
            width: (a.0 - b.0).abs() + 1,
            height: (a.1 - b.1).abs() + 1,
        }
    }

    /// The closest ones that a slice can have.
    fn checked(self) -> Self {
        let near = |at: i32| at.clamp(-MAX_EXTENT, MAX_EXTENT);
        let size = |side: i32| side.clamp(0, MAX_EXTENT);
        Self { x: near(self.x), y: near(self.y), width: size(self.width), height: size(self.height) }
    }

    /// The part that both cover, which may be empty.
    pub fn intersection(self, other: Self) -> Self {
        let (x, y) = (self.x.max(other.x), self.y.max(other.y));
        Self {
            x,
            y,
            width: (self.x + self.width).min(other.x + other.width) - x,
            height: (self.y + self.height).min(other.y + other.height) - y,
        }
    }

    /// The smallest ones around both.
    pub(crate) fn union(self, other: Self) -> Self {
        let (x, y) = (self.x.min(other.x), self.y.min(other.y));
        Self {
            x,
            y,
            width: (self.x + self.width).max(other.x + other.width) - x,
            height: (self.y + self.height).max(other.y + other.height) - y,
        }
    }

    pub fn is_empty(&self) -> bool {
        self.width <= 0 || self.height <= 0
    }

    pub fn contains(&self, x: i32, y: i32) -> bool {
        (self.x..self.x + self.width).contains(&x) && (self.y..self.y + self.height).contains(&y)
    }
}

/// Where a slice is, from one frame until its next key.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SliceKey {
    pub frame: usize,
    /// Empty while the slice is hidden.
    pub bounds: Bounds,
    /// The stretchable middle of a 9-slice, relative to the bounds.
    pub center: Option<Bounds>,
    /// Relative to the bounds.
    pub pivot: Option<(i32, i32)>,
}

/// A named part of the sprite, such as a button in a set of interface art.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Slice {
    pub name: String,
    pub color: Color,
    /// For whatever reads the file, like the properties.
    pub text: String,
    pub properties: Properties,
    pub extensions: ExtensionData,
    /// Sorted by frame. Never empty.
    pub(crate) keys: Vec<SliceKey>,
    pub key: Key,
}

impl Slice {
    /// The color, text and properties. There always is a color.
    pub fn user_data(&self) -> UserData {
        UserData {
            color: Some(self.color),
            text: self.text.clone(),
            properties: self.properties.clone(),
            extensions: self.extensions.clone(),
        }
    }

    /// Without a color, it keeps the one it has.
    pub fn set_user_data(&mut self, data: UserData) {
        self.color = data.color.unwrap_or(self.color);
        (self.text, self.properties, self.extensions) = (data.text, data.properties, data.extensions);
    }

    /// One that is the same on every frame, with bounds that are possible.
    pub fn new(name: String, color: Color, bounds: Bounds) -> Self {
        Self {
            name,
            color,
            text: String::new(),
            properties: Properties::new(),
            extensions: ExtensionData::default(),
            keys: vec![SliceKey { frame: 0, bounds: bounds.checked(), center: None, pivot: None }],
            key: Key::default(),
        }
    }

    /// Whether it was ever put anywhere. Files leave out those that were not.
    pub(crate) fn is_anywhere(&self) -> bool {
        self.keys.iter().any(|key| key.bounds != Bounds::default() || key.center.is_some() || key.pivot.is_some())
    }

    /// Changes where it is on the first frame, until its next key.
    pub fn change_first_key(&mut self, change: impl FnOnce(&mut SliceKey)) {
        let mut key = match self.keys[0] {
            key if key.frame == 0 => key,
            key => {
                let none = SliceKey { frame: 0, bounds: Bounds::default(), ..key };
                self.keys.insert(0, none);
                none
            }
        };
        change(&mut key);
        key.bounds = key.bounds.checked();
        key.center = key.center.map(Bounds::checked).filter(|center| !center.is_empty());
        let near = |at: i32| at.clamp(-MAX_EXTENT, MAX_EXTENT);
        key.pivot = key.pivot.map(|(x, y)| (near(x), near(y)));
        self.set_key(0, key);
    }

    pub fn keys(&self) -> &[SliceKey] {
        &self.keys
    }

    fn position(&self, frame: usize) -> Option<usize> {
        self.keys.iter().rposition(|key| key.frame <= frame)
    }

    /// The key in effect on a frame. There is none before the first one.
    pub fn key(&self, frame: usize) -> Option<&SliceKey> {
        self.position(frame).map(|i| &self.keys[i])
    }

    /// Like [`Self::key`], if the slice is showing.
    pub fn visible_key(&self, frame: usize) -> Option<&SliceKey> {
        self.key(frame).filter(|key| !key.bounds.is_empty())
    }

    /// Changes the key in effect on a frame. Turning the 9-slice or the pivot
    /// on or off applies to every key.
    pub(crate) fn set_key(&mut self, frame: usize, new: SliceKey) {
        let Some(index) = self.position(frame) else {
            return;
        };
        for key in &mut self.keys {
            key.center = new.center.and(key.center.or(new.center));
            key.pivot = new.pivot.and(key.pivot.or(new.pivot));
        }
        let frame = self.keys[index].frame;
        self.keys[index] = SliceKey { frame, ..new };
    }

    /// Lets the slice differ from this frame on.
    pub(crate) fn add_key(&mut self, frame: usize) {
        if let Some(index) = self.position(frame).filter(|i| self.keys[*i].frame != frame) {
            let key = self.keys[index];
            self.keys.insert(index + 1, SliceKey { frame, ..key });
        }
    }

    pub(crate) fn frame_added(&mut self, after: usize) {
        for key in &mut self.keys {
            key.frame += usize::from(key.frame > after);
        }
    }

    /// Returns whether any of the slice is left. `last` is whether the removed
    /// frame was the last one.
    pub(crate) fn frame_removed(&mut self, frame: usize, last: bool) -> bool {
        let next_has_key = self.keys.iter().any(|key| key.frame == frame + 1);
        self.keys
            .retain(|key| key.frame != frame || !(last || next_has_key));
        for key in &mut self.keys {
            key.frame -= usize::from(key.frame > frame);
        }
        !self.keys.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn slice(frames: &[usize]) -> Slice {
        let key = |frame: &usize| SliceKey {
            frame: *frame,
            bounds: Bounds {
                x: *frame as i32,
                y: 0,
                width: 1,
                height: 1,
            },
            center: None,
            pivot: None,
        };
        Slice {
            name: String::new(),
            color: [0; 4],
            text: String::new(),
            properties: Properties::new(),
            extensions: ExtensionData::default(),
            keys: frames.iter().map(key).collect(),
            key: Key::default(),
        }
    }

    #[test]
    fn keys_last_until_the_next() {
        let slice = slice(&[1, 4]);
        let x = |frame| slice.key(frame).map(|key| key.bounds.x);
        assert_eq!([0, 1, 3, 4, 9].map(x), [None, Some(1), Some(1), Some(4), Some(4)]);
    }

    #[test]
    fn removing_a_frame_keeps_what_the_others_show() {
        for (frames, count) in [(&[0][..], 3), (&[0, 1], 3), (&[0, 2], 3), (&[1, 2], 3)] {
            for removed in 0..count {
                let before = slice(frames);
                let shown = |slice: &Slice, count: usize| -> Vec<_> {
                    let bounds = |frame| slice.key(frame).map(|key| key.bounds);
                    (0..count).map(bounds).collect()
                };
                let mut expected = shown(&before, count);
                expected.remove(removed);
                let mut after = before.clone();
                after.frame_removed(removed, removed == count - 1);
                assert_eq!(shown(&after, count - 1), expected, "{frames:?} - {removed}");
            }
        }
    }
}
