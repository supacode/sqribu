use crate::{Color, Properties, UserData};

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
            Self::Forward => "Forward",
            Self::Reverse => "Reverse",
            Self::PingPong => "Ping-pong",
            Self::PingPongReverse => "Ping-pong reverse",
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
}

impl Tag {
    /// The color, text and properties. There always is a color.
    pub fn user_data(&self) -> UserData {
        UserData { color: Some(self.color), text: self.text.clone(), properties: self.properties.clone() }
    }

    /// Without a color, it keeps the one it has.
    pub fn set_user_data(&mut self, data: UserData) {
        self.color = data.color.unwrap_or(self.color);
        (self.text, self.properties) = (data.text, data.properties);
    }

    pub fn contains(&self, frame: usize) -> bool {
        (self.from..=self.to).contains(&frame)
    }

    /// The frame after `frame`, looping for ever. `forward` is the way it is
    /// going, which changes at the ends of a ping-pong.
    pub fn next_frame(&self, frame: usize, forward: &mut bool) -> usize {
        let frame = frame.clamp(self.from, self.to);
        if self.from == self.to {
            return frame;
        }
        let at_end = frame == if *forward { self.to } else { self.from };
        match self.direction {
            Direction::Forward | Direction::Reverse if at_end => {
                return if *forward { self.from } else { self.to };
            }
            Direction::PingPong | Direction::PingPongReverse if at_end => *forward = !*forward,
            _ => {}
        }
        if *forward { frame + 1 } else { frame - 1 }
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
        }
    }

    #[test]
    fn directions() {
        for (direction, start, expected) in [
            (Direction::Forward, 2, [3, 4, 2, 3, 4]),
            (Direction::Reverse, 4, [3, 2, 4, 3, 2]),
            (Direction::PingPong, 2, [3, 4, 3, 2, 3]),
            (Direction::PingPongReverse, 4, [3, 2, 3, 4, 3]),
        ] {
            let tag = tag(direction);
            let mut forward = direction.starts_forward();
            let mut frame = start;
            let seen = expected.map(|_| {
                frame = tag.next_frame(frame, &mut forward);
                frame
            });
            assert_eq!(seen, expected, "{direction:?}");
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
