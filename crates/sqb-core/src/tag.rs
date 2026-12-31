use crate::{Color, ExtensionData, Key, Properties, UserData};

/// The order a tag's frames play in.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Direction {
    #[default]
    Forward,
    Reverse,
    PingPong,
    PingPongReverse,
}

impl Direction {
    pub const ALL: [Self; 4] = [
        Self::Forward,
        Self::Reverse,
        Self::PingPong,
        Self::PingPongReverse,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::Forward => t!("playback.directions.forward"),
            Self::Reverse => t!("playback.directions.reverse"),
            Self::PingPong => t!("playback.directions.ping_pong"),
            Self::PingPongReverse => t!("playback.directions.ping_pong_reverse"),
        }
    }

    pub fn starts_forward(self) -> bool {
        matches!(self, Self::Forward | Self::PingPong)
    }
}

/// A named run of frames.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Tag {
    pub name: String,
    pub from: usize,
    /// The last frame, included.
    pub to: usize,
    pub direction: Direction,
    /// How often the animation is meant to play; 0 for endlessly.
    pub repeat: u16,
    pub color: Color,
    /// For whatever reads the file, like the properties.
    pub text: String,
    pub properties: Properties,
    pub extensions: ExtensionData,
    pub key: Key,
}

impl Tag {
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

    pub fn contains(&self, frame: usize) -> bool {
        (self.from..=self.to).contains(&frame)
    }

    pub(crate) fn frame_added(&mut self, after: usize) {
        self.from += usize::from(self.from > after);
        self.to += usize::from(self.to >= after);
    }

    /// Returns whether any of the tag is left.
    pub(crate) fn frame_removed(&mut self, frame: usize) -> bool {
        if self.from == self.to && self.from == frame {
            return false;
        }
        self.from -= usize::from(self.from > frame);
        self.to -= usize::from(self.to >= frame);
        true
    }

    /// Follows its frames after some of all have been `moved`, by where each was
    /// before. They are now together, and `order` has all in their new order.
    pub(crate) fn frames_moved(&mut self, moved: &[usize], order: &[usize]) {
        let before = self.from..=self.to;
        let inside = moved.iter().any(|frame| before.contains(frame));
        let own = |place: &usize| before.contains(&order[*place]);
        let places = 0..order.len();
        let (from, to) = (places.clone().find(own), places.clone().rfind(own));
        let (Some(from), Some(to)) = (from, to) else {
            return;
        };
        // Changing the order within a tag leaves it where it is, too.
        if to - from == self.to - self.from || !inside {
            (self.from, self.to) = (from, to);
            return;
        }
        // Some have left. The others may have something in between now.
        let left = |place: &usize| own(place) && moved.binary_search(&order[*place]).is_err();
        if let (Some(from), Some(to)) = (places.clone().find(left), places.clone().rfind(left)) {
            (self.from, self.to) = (from, to);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tag(direction: Direction) -> Tag {
        Tag {
            name: String::new(),
            from: 2,
            to: 4,
            direction,
            repeat: 0,
            color: [0; 4],
            text: String::new(),
            properties: Properties::new(),
            extensions: ExtensionData::default(),
            key: Key::default(),
        }
    }

    #[test]
    fn frames_come_and_go() {
        let after = |f: &dyn Fn(&mut Tag)| {
            let mut tag = tag(Direction::Forward);
            f(&mut tag);
            (tag.from, tag.to)
        };
        assert_eq!(after(&|t| t.frame_added(1)), (3, 5));
        assert_eq!(after(&|t| t.frame_added(2)), (2, 5));
        assert_eq!(after(&|t| t.frame_added(4)), (2, 5));
        assert_eq!(after(&|t| t.frame_added(5)), (2, 4));
        assert_eq!(after(&|t| assert!(t.frame_removed(1))), (1, 3));
        assert_eq!(after(&|t| assert!(t.frame_removed(2))), (2, 3));
        assert_eq!(after(&|t| assert!(t.frame_removed(4))), (2, 3));
        assert_eq!(after(&|t| assert!(t.frame_removed(5))), (2, 4));
    }
}
