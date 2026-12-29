//! What gets exported: which layers, and which frames in what order.

use crate::{Direction, Sprite};

/// Most frames that tags can add up to by repeating.
const MAX_PLAYED: usize = 1 << 14;

impl Sprite {
    /// Like [`Self::only_layer`], but shows the layer even if it is hidden.
    pub fn layer_shown_alone(&self, layer: usize) -> Self {
        let mut sprite = self.clone();
        for index in self.parents(layer).chain([layer]) {
            sprite.layers[index].visible = true;
        }
        sprite.only_layer(layer)
    }

    /// The first and last frame of a tag, or of everything.
    pub(crate) fn frame_range(&self, tag: Option<usize>) -> (usize, usize) {
        match tag.and_then(|tag| self.tags.get(tag)) {
            Some(tag) => (tag.from, tag.to),
            None => (0, self.frames.len() - 1),
        }
    }

    /// The frames of a tag, or all of them, in the order they play in. With
    /// `inner_tags`, the tags inside play in their own direction and as often
    /// as they say, or once if that is endlessly. If it `loops`, a ping-pong
    /// does not end with the frame it starts over with. `None` if it goes on
    /// for unreasonably long.
    pub fn playing_order(
        &self,
        tag: Option<usize>,
        direction: Direction,
        inner_tags: bool,
        loops: bool,
    ) -> Option<Vec<usize>> {
        let mut player = Player {
            sprite: self,
            inner_tags,
            inside: tag.into_iter().collect(),
            order: Vec::new(),
        };
        let range = self.frame_range(tag);
        player.play(range, direction, passes(direction, 0), true)?;
        let mut order = player.order;
        if loops && is_ping_pong(direction) && order.len() > 1 && order.first() == order.last() {
            order.pop();
        }
        Some(order)
    }
}

fn is_ping_pong(direction: Direction) -> bool {
    matches!(direction, Direction::PingPong | Direction::PingPongReverse)
}

/// How many times to go through the frames. There and back is two times.
fn passes(direction: Direction, repeat: u16) -> u16 {
    match repeat {
        0 if is_ping_pong(direction) => 2,
        0 => 1,
        repeat => repeat,
    }
}

struct Player<'a> {
    sprite: &'a Sprite,
    inner_tags: bool,
    /// The tags being played, outermost first.
    inside: Vec<usize>,
    order: Vec<usize>,
}

impl Player<'_> {
    /// `along` is whether what is around goes forward.
    fn play(
        &mut self,
        (from, to): (usize, usize),
        direction: Direction,
        passes: u16,
        along: bool,
    ) -> Option<()> {
        let turns = is_ping_pong(direction);
        // There is nowhere to turn on a single frame.
        let passes = if turns && from == to { 1 } else { passes };
        for pass in 0..passes {
            let mut forward = direction.starts_forward() == along;
            forward ^= turns && pass % 2 == 1;
            let start = self.order.len();
            let mut left = from..to + 1;
            while !left.is_empty() {
                let frame = if forward { left.start } else { left.end - 1 };
                let (first, last) = match self.tag_at(frame, forward, (from, to)) {
                    Some(index) => {
                        let tag = &self.sprite.tags[index];
                        let range = (tag.from, tag.to);
                        self.inside.push(index);
                        self.play(range, tag.direction, self::passes(tag.direction, tag.repeat), forward)?;
                        self.inside.pop();
                        range
                    }
                    None => {
                        self.order.push(frame);
                        (frame, frame)
                    }
                };
                if forward {
                    left.start = last + 1;
                } else {
                    left.end = first;
                }
                if self.order.len() > MAX_PLAYED {
                    return None;
                }
            }
            // It turns around on a frame, which shows only once.
            if turns && pass > 0 && self.order.get(start) == self.order.get(start - 1) {
                self.order.remove(start);
            }
        }
        Some(())
    }

    /// The longest tag that begins at a frame, seen in the direction of play,
    /// and lies within a range.
    fn tag_at(&self, frame: usize, forward: bool, (from, to): (usize, usize)) -> Option<usize> {
        let tags = self.sprite.tags.iter().enumerate();
        let tags = tags.filter(|(index, tag)| {
            let begins = if forward { tag.from } else { tag.to } == frame;
            self.inner_tags
                && begins
                && from <= tag.from
                && tag.to <= to
                && !self.inside.contains(index)
        });
        // Of equally long ones, the first.
        let longest = tags.rev().max_by_key(|(_, tag)| tag.to - tag.from);
        longest.map(|(index, _)| index)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Document, Tag};

    fn sprite(frames: usize, tags: &[(usize, usize, Direction, u16)]) -> Sprite {
        let mut doc = Document::new(2, 2);
        for _ in 1..frames {
            doc.add_frame(false);
        }
        for (from, to, direction, repeat) in tags {
            doc.add_tag(Tag {
                name: String::new(),
                from: *from,
                to: *to,
                direction: *direction,
                repeat: *repeat,
                color: [0; 4],
                text: String::new(),
                properties: Vec::new(),
            });
        }
        doc.sprite().clone()
    }

    #[test]
    fn directions() {
        let sprite = sprite(4, &[]);
        let order = |direction, loops| sprite.playing_order(None, direction, true, loops).unwrap();
        assert_eq!(order(Direction::Forward, true), [0, 1, 2, 3]);
        assert_eq!(order(Direction::Reverse, true), [3, 2, 1, 0]);
        assert_eq!(order(Direction::PingPong, true), [0, 1, 2, 3, 2, 1]);
        assert_eq!(order(Direction::PingPong, false), [0, 1, 2, 3, 2, 1, 0]);
        assert_eq!(order(Direction::PingPongReverse, true), [3, 2, 1, 0, 1, 2]);
    }

    #[test]
    fn tags_inside_play_their_own_way() {
        let tags = [(1, 3, Direction::PingPong, 3), (2, 3, Direction::Reverse, 2)];
        let sprite = sprite(5, &tags);
        let order = |tag, direction, inner| sprite.playing_order(tag, direction, inner, true).unwrap();
        assert_eq!(order(None, Direction::Forward, false), [0, 1, 2, 3, 4]);
        assert_eq!(
            order(None, Direction::Forward, true),
            // Forward, with 3 2 twice; back, with the same as 2 3; forward.
            [0, 1, 3, 2, 3, 2, 3, 2, 3, 1, 3, 2, 3, 2, 4]
        );
        assert_eq!(order(Some(1), Direction::Forward, true), [2, 3]);
        assert_eq!(order(Some(0), Direction::Forward, false), [1, 2, 3]);
    }

    #[test]
    fn a_tag_over_everything_counts_and_endless_ones_play_once() {
        let sprite = sprite(3, &[(0, 2, Direction::Reverse, 0)]);
        assert_eq!(sprite.playing_order(None, Direction::Forward, true, true).unwrap(), [2, 1, 0]);
        assert_eq!(sprite.playing_order(None, Direction::Reverse, true, true).unwrap(), [0, 1, 2]);
    }

    #[test]
    fn too_many_repeats_are_refused() {
        let most = u16::MAX;
        let sprite = sprite(3, &[(0, 2, Direction::Forward, most), (1, 1, Direction::PingPong, most)]);
        assert_eq!(sprite.playing_order(None, Direction::Forward, true, true), None);
    }

    #[test]
    fn one_layer_on_its_own() {
        let mut doc = Document::new(2, 1);
        doc.stamp(0, 0, 1, [255, 0, 0, 255]);
        doc.add_layer();
        doc.stamp(1, 0, 1, [0, 0, 255, 255]);
        doc.group_layer();
        doc.toggle_layer_visible(2);
        let sprite = doc.sprite();
        assert!(sprite.flatten(0).pixels()[1] == [0; 4]);
        let picture = |layer| sprite.layer_shown_alone(layer).flatten(0).pixels().to_vec();
        assert_eq!(picture(0), [[255, 0, 0, 255], [0; 4]]);
        assert_eq!(picture(1), [[0; 4], [0, 0, 255, 255]]);
        // The group has the second one inside.
        assert_eq!(picture(2), picture(1));
    }
}
