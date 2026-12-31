use crate::{BlendMode, Color, Image, Sprite, TRANSPARENT, blend::blend, blend::scale_u8};

/// The tints of the frames before and after.
pub const BEFORE: Color = [255, 40, 60, 255];
pub const AFTER: Color = [40, 100, 255, 255];
/// How much of the tint there is, out of 255.
const TINT: u8 = 150;

/// How the frames around the active one shine through.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OnionSkin {
    /// How many frames to show on each side.
    pub before: usize,
    pub after: usize,
    /// Of the closest frames.
    pub opacity: u8,
    /// How much fainter each one further away is than the one before, in percent.
    pub fade: u8,
    /// Whether earlier frames are red and later ones blue.
    pub tint: bool,
    /// What the active frame loops in, if frames from its other end are to show.
    pub within: Option<Around>,
}

/// Frames that loop.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Around {
    /// The first and the last one.
    pub frames: (usize, usize),
    /// Whether it turns at the ends, so that nothing comes from the other one.
    pub turns: bool,
}

impl Default for OnionSkin {
    fn default() -> Self {
        Self {
            before: 1,
            after: 1,
            opacity: 128,
            fade: 50,
            tint: true,
            within: None,
        }
    }
}

impl OnionSkin {
    /// The frames to show around one of `count`, with their distance and whether
    /// they come before it. The closest are last. None is there twice.
    fn around(&self, frame: usize, count: usize) -> Vec<(usize, usize, bool)> {
        let within = self.within.filter(|within| (within.frames.0..=within.frames.1).contains(&frame));
        let (first, last) = within.map_or((0, count - 1), |within| within.frames);
        let wraps = within.is_some_and(|within| !within.turns);
        let length = last - first + 1;
        let mut shown: Vec<(usize, usize, bool)> = Vec::new();
        for distance in 1..=self.before.max(self.after).min(length - 1) {
            let place = frame - first;
            let earlier = place.checked_sub(distance).or_else(|| wraps.then(|| place + length - distance));
            let later = Some(place + distance).filter(|place| *place < length);
            let later = later.or_else(|| wraps.then(|| place + distance - length));
            let earlier = earlier.filter(|_| distance <= self.before).map(|other| (first + other, distance, true));
            let later = later.filter(|_| distance <= self.after).map(|other| (first + other, distance, false));
            // Halfway around, both may be the same one. It is on the side where
            // the timeline has it.
            let both = [earlier, later].into_iter().flatten();
            let twice = matches!((earlier, later), (Some(a), Some(b)) if a.0 == b.0);
            for new in both.filter(|(other, _, before)| !twice || *before == (*other < frame)) {
                if shown.iter().all(|(other, ..)| *other != new.0) {
                    shown.push(new);
                }
            }
        }
        shown.reverse();
        shown
    }

    /// Of a frame at some distance.
    fn opacity_at(&self, distance: usize) -> u8 {
        let kept = 1.0 - f32::from(self.fade.min(100)) / 100.0;
        (f32::from(self.opacity) * kept.powi(distance as i32 - 1)).round() as u8
    }
}

impl Sprite {
    /// The sprite with everything hidden but one layer, or group.
    pub fn only_layer(&self, layer: usize) -> Self {
        let mut sprite = self.clone();
        let shown = self.contents(layer).start..=layer;
        let parents: Vec<usize> = self.parents(layer).collect();
        for (i, other) in sprite.layers.iter_mut().enumerate() {
            other.visible &= shown.contains(&i) || parents.contains(&i);
        }
        sprite.with_shapes_of(self, false)
    }

    /// The frames around `frame`, merged into one picture. `None` if there are
    /// none. The background is left out, as nothing would shine through it.
    pub fn onion_skin(&self, frame: usize, skin: &OnionSkin) -> Option<Image> {
        let mut sprite = self.clone();
        if self.has_background() {
            // It has no holes, so nothing changes for what is clipped to it.
            self.clipped_to(0).into_iter().for_each(|layer| sprite.layers[layer].clipped = false);
            sprite.layers[0].visible = false;
        }
        let mut picture: Option<Vec<Color>> = None;
        // The closest ones go on top.
        for (other, distance, before) in skin.around(frame, self.frames().len()) {
            let tint = if before { BEFORE } else { AFTER };
            let opacity = skin.opacity_at(distance);
            let image = sprite.flatten(other);
            let picture = picture.get_or_insert_with(|| vec![TRANSPARENT; image.pixels().len()]);
            for (under, color) in picture.iter_mut().zip(image.pixels()) {
                if color[3] == 0 {
                    continue;
                }
                let mut color = *color;
                if skin.tint {
                    let alpha = color[3];
                    color[3] = 255;
                    color = blend(color, tint, TINT, BlendMode::Normal);
                    color[3] = alpha;
                }
                color[3] = scale_u8(color[3], opacity);
                *under = blend(*under, color, 255, BlendMode::Normal);
            }
        }
        Some(Image::from_pixels(self.width(), self.height(), picture?))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Document;

    #[test]
    fn loops_go_on_at_the_other_end() {
        let around = |frame, (before, after), within: Option<(usize, usize)>, turns| {
            let within = within.map(|frames| Around { frames, turns });
            let skin = OnionSkin { before, after, within, ..Default::default() };
            let shown = skin.around(frame, 10).into_iter();
            // In the order of the timeline as it plays.
            let mut shown: Vec<_> = shown.map(|(other, distance, before)| {
                let distance = distance as i32;
                (if before { -distance } else { distance }, other)
            }).collect();
            shown.sort_unstable();
            shown.into_iter().map(|(_, other)| other).collect::<Vec<_>>()
        };
        assert_eq!(around(3, (2, 1), Some((3, 7)), false), [6, 7, 4]);
        assert_eq!(around(7, (1, 2), Some((3, 7)), false), [6, 3, 4]);
        assert_eq!(around(0, (1, 1), None, false), [1]);
        // What is around the loop is not next to it.
        assert_eq!(around(3, (2, 1), Some((3, 7)), true), [4]);
        assert_eq!(around(6, (1, 3), Some((3, 7)), true), [5, 7]);
        // Not in the loop at all.
        assert_eq!(around(2, (1, 1), Some((3, 7)), false), [1, 3]);
        // Each only once, where it is closest.
        assert_eq!(around(4, (8, 8), Some((3, 5)), false), [3, 5]);
        assert_eq!(around(3, (8, 8), Some((3, 6)), false), [6, 4, 5]);
        assert_eq!(around(3, (8, 0), Some((3, 6)), false), [4, 5, 6]);
        assert_eq!(around(3, (1, 1), Some((3, 4)), false), [4]);
        assert_eq!(around(4, (1, 1), Some((4, 4)), false), [0; 0]);
    }

    #[test]
    fn frames_further_away_are_fainter() {
        let at = |fade| [1, 2, 3, 4].map(|distance| OnionSkin { opacity: 200, fade, ..Default::default() }.opacity_at(distance));
        assert_eq!(at(50), [200, 100, 50, 25]);
        assert_eq!(at(10), [200, 180, 162, 146]);
        assert_eq!(at(0), [200; 4]);
        assert_eq!(at(100), [200, 0, 0, 0]);
    }

    #[test]
    fn neighbors_shine_through() {
        // Frame n has a white pixel at x = n, and all have one at x = 7.
        let mut doc = Document::new(8, 1);
        for x in 0..5 {
            if x > 0 {
                doc.add_frame(false);
            }
            doc.stamp(x, 0, 1, [255; 4]);
        }
        doc.add_layer();
        for frame in 0..5 {
            doc.select_frame(frame);
            doc.stamp(7, 0, 1, [255; 4]);
        }
        doc.commit();
        let skin = OnionSkin {
            before: 2,
            after: 1,
            opacity: 200,
            fade: 50,
            tint: true,
            within: None,
        };
        let row = |sprite: &Sprite, frame, skin| {
            let image = sprite.onion_skin(frame, &skin).unwrap();
            image.pixels().to_vec()
        };
        let picture = row(doc.sprite(), 2, skin);
        assert_eq!([0, 1, 2, 3, 4].map(|x: usize| picture[x][3]), [100, 200, 0, 200, 0]);
        let ([r, _, b, _], [r2, _, b2, _]) = (picture[1], picture[3]);
        assert!(r > b && b2 > r2);
        let plain = row(doc.sprite(), 2, OnionSkin { tint: false, ..skin });
        assert_eq!(plain[1], [255, 255, 255, 200]);
        let bottom = row(&doc.sprite().only_layer(0), 2, skin);
        assert_eq!((bottom[1][3], bottom[7][3]), (200, 0));

        assert_eq!(row(doc.sprite(), 0, skin)[1][3], 200);
        let none = OnionSkin { after: 0, ..skin };
        assert!(doc.sprite().onion_skin(0, &none).is_none());
    }
}
