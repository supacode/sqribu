//! Which frames play in what order, and what of them gets exported.

use std::ops::Range;

use crate::{Direction, Sprite, Tag};

/// Most frames that tags can add up to by repeating.
const MAX_PLAYED: usize = 1 << 14;

impl Sprite {
    /// Like [`Self::only_layer`], but shows the layer even if it is hidden.
    pub fn layer_shown_alone(&self, layer: usize) -> Self {
        let mut sprite = self.clone();
        for index in self.parents(layer).chain([layer]) {
            sprite.layers[index].visible = true;
            if let Some(base) = self.base_of(index) {
                sprite.layers[base].visible = true;
            }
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

    /// The tag that loops when playing from a frame: the shortest around it. If
    /// repeats count, only those that go on for ever do.
    pub fn looped_tag(&self, frame: usize, repeats: bool) -> Option<usize> {
        let tags = self.tags.iter().enumerate();
        let around = tags.filter(|(_, tag)| {
            tag.contains(frame) && tag.from < tag.to && (!repeats || tag.repeat == 0)
        });
        around.min_by_key(|(_, tag)| tag.to - tag.from).map(|(index, _)| index)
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
        let mut playing = Playing::new(self, tag, direction, inner_tags, false);
        playing.rewind();
        let mut order = Vec::new();
        while let Some(frame) = playing.step() {
            if order.len() == MAX_PLAYED {
                return None;
            }
            order.push(frame);
        }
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

/// A run of frames being gone through: everything, or a tag.
#[derive(Clone, Debug)]
struct Run {
    tag: Option<usize>,
    range: (usize, usize),
    direction: Direction,
    /// How many times to go through it, with this one.
    passes: u16,
    /// The way it is going now.
    forward: bool,
    /// What is left of this time.
    left: Range<usize>,
}

impl Run {
    /// `along` is whether what is around goes forward.
    fn new(tag: Option<usize>, range: (usize, usize), direction: Direction, repeat: u16, along: bool) -> Self {
        Self {
            tag,
            range,
            direction,
            // There is nowhere to turn on a single frame.
            passes: if is_ping_pong(direction) && range.0 == range.1 { 1 } else { passes(direction, repeat) },
            forward: direction.starts_forward() == along,
            left: range.0..range.1 + 1,
        }
    }

    fn turns(&self) -> bool {
        is_ping_pong(self.direction) && self.range.0 < self.range.1
    }
}

/// An animation on its way: all frames or a tag, once or for ever. The sprite
/// may change meanwhile.
#[derive(Clone, Debug)]
pub struct Playing {
    tag: Option<usize>,
    /// The first and last frame if it is about some without a tag.
    section: Option<(usize, usize)>,
    direction: Direction,
    /// Whether the tags inside play in their own direction and as often as they
    /// say, or once if that is endlessly.
    inner_tags: bool,
    loops: bool,
    /// What the sprite had when this was made.
    tags: Vec<Tag>,
    count: usize,
    /// What is being gone through, outermost first.
    runs: Vec<Run>,
    /// The frame that shows.
    last: Option<usize>,
    /// Whether it has just turned around. The frame it does that on shows only
    /// once.
    turned: bool,
}

impl Playing {
    /// It has no place yet: see [`Self::start`] and [`Self::start_at`].
    pub fn new(sprite: &Sprite, tag: Option<usize>, direction: Direction, inner_tags: bool, loops: bool) -> Self {
        Self {
            tag: tag.filter(|tag| *tag < sprite.tags.len()),
            section: None,
            direction,
            inner_tags,
            loops,
            tags: sprite.tags.clone(),
            count: sprite.frames.len(),
            runs: Vec::new(),
            last: None,
            turned: false,
        }
    }

    /// The same for all frames from one to another, which need not have a tag.
    pub fn section(sprite: &Sprite, section: (usize, usize), inner_tags: bool, loops: bool) -> Self {
        let section = Some(section).filter(|(from, to)| from <= to && *to < sprite.frames.len());
        Self { section, ..Self::new(sprite, None, Direction::Forward, inner_tags, loops) }
    }

    /// Goes to the beginning. Returns the frame there.
    pub fn start(&mut self) -> usize {
        self.rewind();
        self.step().unwrap_or(0)
    }

    /// Goes on from a frame, as if it had just come there for the first time. If
    /// that is not in the tag or section, all frames play.
    pub fn start_at(&mut self, frame: usize) {
        if self.tag.is_some_and(|tag| !self.tags[tag].contains(frame)) {
            self.tag = None;
            self.direction = Direction::Forward;
        }
        self.section = self.section.filter(|(from, to)| (*from..=*to).contains(&frame));
        self.rewind();
        while let Some((range, tag)) = self.take() {
            if !(range.0..=range.1).contains(&frame) {
                continue;
            }
            match tag {
                Some(tag) => self.enter(tag),
                None => break,
            }
        }
        self.last = Some(frame);
    }

    /// The frame to show after `frame`, or `None` at the end. If the sprite is
    /// another one than before, or that frame is not the one it had got to, it
    /// finds its way from there.
    pub fn next_frame(&mut self, sprite: &Sprite, frame: usize) -> Option<usize> {
        if self.count != sprite.frames.len() || self.tags != sprite.tags {
            self.count = sprite.frames.len();
            self.tags.clone_from(&sprite.tags);
            self.section = self.section.filter(|(_, to)| *to < self.count);
            // The tag may be gone, or play another way now.
            match self.tag.and_then(|tag| self.tags.get(tag)) {
                Some(tag) => self.direction = tag.direction,
                None if self.tag.is_some() => (self.tag, self.direction) = (None, Direction::Forward),
                None => {}
            }
            self.start_at(frame);
        } else if self.last != Some(frame) {
            self.start_at(frame);
        }
        self.step().or_else(|| {
            if !self.loops {
                return None;
            }
            let last = self.last;
            self.rewind();
            // A ping-pong ends with the frame it starts over with.
            self.last = last;
            self.turned = self.runs[0].turns();
            self.step()
        })
    }

    fn rewind(&mut self) {
        let range = match self.tag {
            Some(tag) => (self.tags[tag].from, self.tags[tag].to),
            None => self.section.unwrap_or((0, self.count - 1)),
        };
        self.runs = vec![Run::new(self.tag, range, self.direction, 0, true)];
        self.last = None;
        self.turned = false;
    }

    fn enter(&mut self, index: usize) {
        let tag = &self.tags[index];
        let along = self.runs.last().is_none_or(|run| run.forward);
        self.runs.push(Run::new(Some(index), (tag.from, tag.to), tag.direction, tag.repeat, along));
    }

    /// The next frame, or `None` once everything has played.
    fn step(&mut self) -> Option<usize> {
        loop {
            let ((frame, _), tag) = self.take()?;
            if let Some(tag) = tag {
                self.enter(tag);
            } else if !(std::mem::take(&mut self.turned) && self.last == Some(frame)) {
                self.last = Some(frame);
                return Some(frame);
            }
        }
    }

    /// Takes the next frame or tag off what is left. Returns where that is.
    fn take(&mut self) -> Option<((usize, usize), Option<usize>)> {
        loop {
            let run = self.runs.last_mut()?;
            if run.left.is_empty() {
                if run.passes > 1 {
                    run.passes -= 1;
                    run.left = run.range.0..run.range.1 + 1;
                    run.forward ^= run.turns();
                    self.turned = run.turns();
                } else {
                    self.runs.pop();
                }
                continue;
            }
            let (forward, range) = (run.forward, run.range);
            let frame = if forward { run.left.start } else { run.left.end - 1 };
            let tag = self.tag_at(frame, forward, range);
            let taken = tag.map_or((frame, frame), |tag| (self.tags[tag].from, self.tags[tag].to));
            let run = self.runs.last_mut()?;
            if forward {
                run.left.start = taken.1 + 1;
            } else {
                run.left.end = taken.0;
            }
            return Some((taken, tag));
        }
    }

    /// The longest tag that begins at a frame, seen in the direction of play,
    /// and lies within a range.
    fn tag_at(&self, frame: usize, forward: bool, (from, to): (usize, usize)) -> Option<usize> {
        let tags = self.tags.iter().enumerate();
        let tags = tags.filter(|(index, tag)| {
            let begins = if forward { tag.from } else { tag.to } == frame;
            self.inner_tags
                && begins
                && from <= tag.from
                && tag.to <= to
                && !self.runs.iter().any(|run| run.tag == Some(*index))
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
                extensions: Default::default(),
                key: Default::default(),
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

    /// The frames after `from`, as they show.
    fn after(sprite: &Sprite, playing: &mut Playing, mut from: usize, count: usize) -> Vec<usize> {
        let next = std::iter::from_fn(|| {
            from = playing.next_frame(sprite, from)?;
            Some(from)
        });
        next.take(count).collect()
    }

    #[test]
    fn a_tag_loops_from_any_frame() {
        for (direction, start, expected) in [
            (Direction::Forward, 2, [3, 4, 2, 3, 4]),
            (Direction::Forward, 3, [4, 2, 3, 4, 2]),
            (Direction::Reverse, 4, [3, 2, 4, 3, 2]),
            (Direction::Reverse, 2, [4, 3, 2, 4, 3]),
            (Direction::PingPong, 2, [3, 4, 3, 2, 3]),
            (Direction::PingPong, 4, [3, 2, 3, 4, 3]),
            (Direction::PingPongReverse, 4, [3, 2, 3, 4, 3]),
        ] {
            let sprite = sprite(6, &[(2, 4, direction, 0)]);
            for inner_tags in [false, true] {
                let mut playing = Playing::new(&sprite, Some(0), direction, inner_tags, true);
                playing.start_at(start);
                assert_eq!(after(&sprite, &mut playing, start, 5), expected, "{direction:?}");
            }
        }
        let single = sprite(3, &[(1, 1, Direction::PingPong, 0)]);
        let mut playing = Playing::new(&single, Some(0), Direction::PingPong, true, true);
        assert_eq!(playing.start(), 1);
        assert_eq!(after(&single, &mut playing, 1, 3), [1, 1, 1]);
    }

    #[test]
    fn a_section_loops_without_a_tag() {
        let tags = [(2, 3, Direction::Reverse, 0), (0, 2, Direction::Forward, 0)];
        let before = sprite(6, &tags);
        let mut playing = Playing::section(&before, (1, 3), true, true);
        assert_eq!(playing.start(), 1);
        assert_eq!(after(&before, &mut playing, 1, 5), [3, 2, 1, 3, 2]);
        playing.start_at(2);
        assert_eq!(after(&before, &mut playing, 2, 3), [1, 3, 2]);
        let mut once = Playing::section(&before, (1, 3), false, false);
        once.start();
        assert_eq!(after(&before, &mut once, 1, 9), [2, 3]);
        // From somewhere else, everything plays, and also once it is gone.
        playing.start_at(5);
        assert_eq!(after(&before, &mut playing, 5, 3), [0, 1, 2]);
        let mut playing = Playing::section(&before, (3, 5), false, true);
        playing.start_at(4);
        let shorter = sprite(5, &tags);
        assert_eq!(after(&shorter, &mut playing, 4, 3), [0, 1, 2]);
    }

    #[test]
    fn the_shortest_tag_loops() {
        let tags = [(0, 4, Direction::Forward, 0), (1, 3, Direction::Forward, 2), (2, 2, Direction::Forward, 0)];
        let sprite = sprite(6, &tags);
        assert_eq!(sprite.looped_tag(2, false), Some(1));
        assert_eq!(sprite.looped_tag(2, true), Some(0));
        assert_eq!(sprite.looped_tag(5, false), None);
    }

    #[test]
    fn repeats_count_while_playing() {
        let sprite = sprite(5, &[(1, 2, Direction::Forward, 2), (3, 4, Direction::Reverse, 0)]);
        let mut playing = Playing::new(&sprite, None, Direction::Forward, true, true);
        assert_eq!(playing.start(), 0);
        assert_eq!(after(&sprite, &mut playing, 0, 8), [1, 2, 1, 2, 4, 3, 0, 1]);
        // From the middle, the tag is at its first time.
        playing.start_at(2);
        assert_eq!(after(&sprite, &mut playing, 2, 4), [1, 2, 4, 3]);
        // Also so many that it takes ages.
        let sprite = self::sprite(3, &[(0, 1, Direction::PingPong, u16::MAX)]);
        let mut playing = Playing::new(&sprite, None, Direction::Forward, true, false);
        playing.start();
        let frames = after(&sprite, &mut playing, 0, usize::MAX);
        assert_eq!(frames.len(), usize::from(u16::MAX) + 1);
        assert_eq!(frames.last(), Some(&2));
    }

    #[test]
    fn once_ends() {
        let sprite = sprite(5, &[(1, 3, Direction::PingPong, 0), (2, 3, Direction::Forward, 2)]);
        let mut playing = Playing::new(&sprite, None, Direction::Reverse, false, false);
        assert_eq!(playing.start(), 4);
        assert_eq!(after(&sprite, &mut playing, 4, 9), [3, 2, 1, 0]);
        let mut playing = Playing::new(&sprite, Some(0), Direction::PingPong, true, false);
        assert_eq!(playing.start(), 1);
        assert_eq!(after(&sprite, &mut playing, 1, 9), [2, 3, 2, 3, 2, 3, 2, 1]);
    }

    #[test]
    fn the_sprite_may_change_while_playing() {
        let tags = [(1, 3, Direction::Forward, 0)];
        let before = sprite(6, &tags);
        let start = || {
            let mut playing = Playing::new(&before, Some(0), Direction::Forward, true, true);
            playing.start_at(3);
            playing
        };
        // Another direction.
        let turned = sprite(6, &[(1, 3, Direction::Reverse, 0)]);
        assert_eq!(after(&turned, &mut start(), 3, 4), [2, 1, 3, 2]);
        // No tag any more, or one somewhere else.
        assert_eq!(after(&sprite(6, &[]), &mut start(), 3, 4), [4, 5, 0, 1]);
        let moved = sprite(6, &[(0, 1, Direction::Reverse, 0)]);
        assert_eq!(after(&moved, &mut start(), 3, 5), [4, 5, 1, 0, 2]);
        // Fewer frames.
        assert_eq!(after(&sprite(2, &[]), &mut start(), 1, 3), [0, 1, 0]);
        // Or another frame was chosen.
        assert_eq!(after(&before, &mut start(), 1, 3), [2, 3, 1]);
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
