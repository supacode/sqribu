//! Scaling and turning what is selected by any amount.
//!
//! The pixels always come from what was selected at first, however often it is
//! changed. So nothing gets worse on the way, and going back gives back the same
//! picture.

use std::{collections::HashMap, f64::consts::PI, sync::Arc};

use crate::{
    Document, Image, MAX_SIZE, Pixel, Scaling, Selection, TRANSPARENT,
    document::Merge,
    scaling::{self, MAX_STEP},
};

/// Angles that give even steps, in degrees: 1:2 and 1:1 lines, and straight ones.
const EVEN_ANGLES: [f64; 5] = [0.0, 26.565, 45.0, 63.435, 90.0];

/// Where a box around some pixels ends up, in pixels of the sprite. Positions
/// within the box are fractions of its size, from the middle: its corners are at
/// ±0.5.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Placement {
    pub center: (f64, f64),
    /// Negative if flipped, never 0.
    pub width: f64,
    pub height: f64,
    /// Clockwise, in radians.
    pub angle: f64,
}

impl Placement {
    fn around(selection: &Selection) -> Self {
        let bounds = selection.bounds();
        let (width, height) = (f64::from(bounds.width), f64::from(bounds.height));
        Self {
            center: (f64::from(bounds.x) + width / 2.0, f64::from(bounds.y) + height / 2.0),
            width,
            height,
            angle: 0.0,
        }
    }

    fn moved(self, x: f64, y: f64) -> Self {
        Self {
            center: (self.center.0 + x, self.center.1 + y),
            ..self
        }
    }

    /// Where a position within the box is in the sprite.
    pub fn point(&self, (across, down): (f64, f64)) -> (f64, f64) {
        let (x, y) = rotate((across * self.width, down * self.height), self.angle);
        (self.center.0 + x, self.center.1 + y)
    }

    /// The other way around.
    pub fn within(&self, (x, y): (f64, f64)) -> (f64, f64) {
        let (x, y) = rotate((x - self.center.0, y - self.center.1), -self.angle);
        (x / self.width, y / self.height)
    }

    /// Turned by an angle around a position in the sprite.
    pub fn turned(&self, pivot: (f64, f64), by: f64) -> Self {
        let (x, y) = rotate((self.center.0 - pivot.0, self.center.1 - pivot.1), by);
        // From -180° up to 180°.
        let angle = PI - (PI - self.angle - by).rem_euclid(2.0 * PI);
        Self {
            center: (pivot.0 + x, pivot.1 + y),
            // Back where it was really is, in spite of rounding errors.
            angle: if angle.abs() < 1e-9 { 0.0 } else { angle },
            ..*self
        }
    }

    /// Whether another one is the same, except for rounding errors.
    fn is_close(&self, other: &Self) -> bool {
        let numbers = |p: &Self| [p.center.0, p.center.1, p.width, p.height, p.angle];
        std::iter::zip(numbers(self), numbers(other)).all(|(a, b)| (a - b).abs() < 1e-9)
    }

    /// The closest angle that looks good with pixels.
    pub fn even_angle(angle: f64) -> f64 {
        let degrees = angle.to_degrees();
        let quarter = (degrees / 90.0).floor() * 90.0;
        let distance = |even: &f64| (quarter + even - degrees).abs();
        let closest = EVEN_ANGLES.into_iter().min_by(|a, b| distance(a).total_cmp(&distance(b)));
        (quarter + closest.unwrap_or(0.0)).to_radians()
    }

    /// With another size, and a position within the box staying where it is.
    pub fn resized(&self, (width, height): (f64, f64), fixed: (f64, f64)) -> Self {
        let most = f64::from(MAX_SIZE);
        // Passing through 0 flips it.
        let limit = |new: f64, old: f64| {
            let sign = if new == 0.0 { old.signum() } else { new.signum() };
            sign * new.abs().clamp(1.0, most)
        };
        let new = Self {
            width: limit(width, self.width),
            height: limit(height, self.height),
            ..*self
        };
        let (before, after) = (self.point(fixed), new.point(fixed));
        new.moved(before.0 - after.0, before.1 - after.1)
    }

    /// After dragging one of the handles around the box by some way in the
    /// sprite. `handle` is -1, 0 or 1 in both directions, and 0 where it does
    /// not pull. `fixed` is the position within the box that stays.
    pub fn pulled(
        &self,
        handle: (i8, i8),
        by: (f64, f64),
        fixed: (f64, f64),
        keep_proportions: bool,
    ) -> Self {
        let by = rotate(by, -self.angle);
        let by = (by.0.round(), by.1.round());
        // How far each side is from what stays, and so how much moving it by a
        // pixel matters.
        let reach = (
            (f64::from(handle.0) / 2.0 - fixed.0) * self.width,
            (f64::from(handle.1) / 2.0 - fixed.1) * self.height,
        );
        let scale = |handle: i8, by: f64, reach: f64| {
            if handle == 0 || reach.abs() < 0.25 { 1.0 } else { 1.0 + by / reach }
        };
        let scales = (scale(handle.0, by.0, reach.0), scale(handle.1, by.1, reach.1));
        if !keep_proportions {
            return self.resized((self.width * scales.0, self.height * scales.1), fixed);
        }
        let scale = match handle {
            (_, 0) => scales.0,
            (0, _) => scales.1,
            // As far as the pointer went along the diagonal.
            _ => {
                let length = reach.0 * reach.0 + reach.1 * reach.1;
                1.0 + (by.0 * reach.0 + by.1 * reach.1) / length.max(1.0)
            }
        };
        self.resized(((self.width * scale).round(), (self.height * scale).round()), fixed)
    }
}

fn rotate((x, y): (f64, f64), angle: f64) -> (f64, f64) {
    let (sin, cos) = angle.sin_cos();
    (x * cos - y * sin, x * sin + y * cos)
}

/// What was selected at first.
pub(crate) struct Original {
    /// The pixels of each cel, and where they start, seen from the corner.
    parts: Vec<(Arc<Image>, (i32, i32))>,
    /// Which pixels were selected, from 0, 0 on.
    shape: Selection,
}

/// How floating pixels came about.
#[derive(Clone)]
pub(crate) struct Placed {
    original: Arc<Original>,
    /// Seen from the corner of the selection, so that it can be moved.
    placement: Placement,
    how: Scaling,
}

/// Enlarged parts of an original, for [`Scaling::RotSprite`].
pub(crate) struct Enlarged {
    original: Arc<Original>,
    images: HashMap<usize, Image>,
}

impl Original {
    /// Its size without any scaling.
    fn size(&self) -> (f64, f64) {
        let bounds = self.shape.bounds();
        (bounds.width.into(), bounds.height.into())
    }

    /// Whether nothing has to be made up, as for right angles without scaling.
    fn is_exact(&self, at: &Placement) -> bool {
        let straight = (at.angle / (PI / 2.0)).fract().abs();
        straight.min(1.0 - straight) < 1e-6 && (at.width.abs(), at.height.abs()) == self.size()
    }

    /// An enlarged copy of a part, if that is needed.
    fn enlarged(&self, part: usize, at: &Placement, how: Scaling) -> Option<Image> {
        let needed = how == Scaling::RotSprite && !self.is_exact(at);
        needed.then(|| scaling::enlarged(&self.parts[part].0, MAX_STEP / 4))
    }

    /// The pixels of a part as they look somewhere else, and which of them are
    /// selected. `large` is an enlarged copy to take them from instead. `None` if
    /// nothing is left.
    fn placed(&self, part: usize, at: &Placement, large: Option<&Image>) -> Option<(Selection, Image)> {
        let (content, offset) = &self.parts[part];
        let size = self.size();
        let own = content.bounds_at(*offset).union(self.shape.bounds());
        let side = |at: i32, size: f64| f64::from(at) / size - 0.5;
        let (left, right) = (side(own.x, size.0), side(own.x + own.width, size.0));
        let (top, bottom) = (side(own.y, size.1), side(own.y + own.height, size.1));
        let corners = [(left, top), (right, top), (right, bottom), (left, bottom)].map(|c| at.point(c));
        let least = |side: fn((f64, f64)) -> f64| corners.map(side).into_iter().fold(f64::MAX, f64::min);
        let most = |side: fn((f64, f64)) -> f64| corners.map(side).into_iter().fold(f64::MIN, f64::max);
        let (left, top) = (least(|c| c.0).floor() as i32, least(|c| c.1).floor() as i32);
        let (right, bottom) = (most(|c| c.0).ceil() as i32, most(|c| c.1).ceil() as i32);
        let area = crate::Bounds {
            x: left,
            y: top,
            width: right - left,
            height: bottom - top,
        };

        let from = large.unwrap_or(content);
        let scale = f64::from(from.width()) / f64::from(content.width());
        let start = (f64::from(offset.0), f64::from(offset.1));
        // A middle right between two pixels has to go to the same side
        // everywhere, so this must not depend on rounding errors.
        let index = |position: f64| (position + 1e-6).floor() as i32;
        let (sin, cos) = at.angle.sin_cos();
        let mut found = Vec::with_capacity(area.width as usize * area.height as usize);
        for y in top..bottom {
            let y = f64::from(y) + 0.5 - at.center.1;
            for x in left..right {
                let x = f64::from(x) + 0.5 - at.center.0;
                let across = ((x * cos + y * sin) / at.width + 0.5) * size.0;
                let down = ((y * cos - x * sin) / at.height + 0.5) * size.1;
                let selected = self.shape.contains(index(across), index(down));
                let pixel = from.get(index((across - start.0) * scale), index((down - start.1) * scale));
                let pixel: Pixel = pixel.unwrap_or(TRANSPARENT);
                // Smoothing may go a little beyond the shape.
                found.push((selected || pixel[3] != 0, pixel));
            }
        }
        let at = |x: i32, y: i32| found[((y - top) * area.width + x - left) as usize];
        let selection = Selection::from_fn(area, |x, y| at(x, y).0)?;
        let content = Image::from_fn(selection.bounds(), |x, y| at(x, y).1);
        Some((selection, content))
    }

    /// The same without which pixels are selected, but with where it starts.
    /// `None` if there is nothing to see anyway.
    fn look(&self, part: usize, at: &Placement, large: Option<&Image>) -> Option<(Image, (i32, i32))> {
        if self.parts[part].0.is_blank() {
            return None;
        }
        let (selection, content) = self.placed(part, at, large)?;
        Some((content, (selection.bounds().x, selection.bounds().y)))
    }
}

impl Placed {
    /// What a part looks like, seen from the corner of the selection.
    pub(crate) fn look(&self, part: usize) -> Option<(Image, (i32, i32))> {
        let large = self.original.enlarged(part, &self.placement, self.how);
        self.original.look(part, &self.placement, large.as_ref())
    }
}

impl Document {
    /// The box around what is selected, for scaling and turning it. `None` if
    /// that is not possible, as for tiles.
    pub fn placement(&self) -> Option<Placement> {
        if self.places_tiles() || !self.can_draw() {
            return None;
        }
        let selection = self.selection()?;
        let bounds = selection.bounds();
        let placed = self.floating().and_then(|floating| floating.placed.clone());
        Some(match placed {
            Some(placed) => placed.placement.moved(bounds.x.into(), bounds.y.into()),
            None => Placement::around(selection),
        })
    }

    /// Whether what is selected has been picked up, by moving or changing it.
    pub fn is_floating(&self) -> bool {
        self.floating().is_some()
    }

    /// Scales and turns what is selected so that its box ends up at `to`. Does
    /// nothing if there would be nothing left inside the sprite. Repeated calls
    /// are one undo step until the next commit.
    pub fn set_placement(&mut self, to: Placement, how: Scaling) {
        let (Some(from), Some(selection)) = (self.placement(), self.selection().cloned()) else {
            return;
        };
        let known = self.floating().and_then(|floating| floating.placed.clone());
        if to.is_close(&from) && known.as_ref().is_none_or(|placed| placed.how == how) {
            return;
        }
        if self.merge != Some(Merge::Float) {
            self.commit();
        }
        let floating = self.floating().unwrap_or_else(|| self.lift(&selection));
        let original = known.map_or_else(
            || {
                let parts = floating.parts.iter().map(|part| (Arc::clone(&part.content), part.offset));
                Arc::new(Original {
                    parts: parts.collect(),
                    shape: selection.at((0, 0)),
                })
            },
            |placed| placed.original,
        );
        let kept = self.enlarged.take().filter(|large| Arc::ptr_eq(&large.original, &original));
        let mut images = kept.map_or_else(HashMap::new, |large| large.images);
        for (index, part) in floating.parts.iter().enumerate() {
            if !images.contains_key(&index)
                && floating.is_live(part)
                && let Some(image) = original.enlarged(index, &to, how)
            {
                images.insert(index, image);
            }
        }
        let uses_large = how == Scaling::RotSprite && !original.is_exact(&to);
        let large = |part: usize| images.get(&part).filter(|_| uses_large);
        let found = original.placed(0, &to, large(0));
        let found = found.filter(|(selection, _)| !selection.bounds().intersection(self.grid()).is_empty());
        if let Some((selection, content)) = found {
            let bounds = selection.bounds();
            let placement = to.moved((-bounds.x).into(), (-bounds.y).into());
            let placed = Placed {
                original: Arc::clone(&original),
                placement,
                how,
            };
            let look = |part: usize| original.look(part, &placement, large(part));
            self.place(Arc::new(floating.placed(content, placed, look)), &selection);
        }
        self.enlarged = Some(Enlarged { original, images });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Color, Transform};

    const RED: Color = [255, 0, 0, 255];
    const BLUE: Color = [0, 0, 255, 255];
    const OPPOSITE: (f64, f64) = (-0.5, -0.5);

    /// A red bar three pixels wide with a blue end, selected.
    fn bar() -> Document {
        let mut doc = Document::new(12, 12);
        doc.line((4, 4), (6, 4), 1, RED);
        doc.stamp(6, 4, 1, BLUE);
        doc.commit();
        doc.select(doc.rectangle((4, 4), (6, 4)));
        doc.commit();
        doc
    }

    /// The painted pixels, R or B, by position.
    fn painted(doc: &Document) -> Vec<(i32, i32, char)> {
        let cel = doc.active_cel();
        let all = (0..12).flat_map(|y| (0..12).map(move |x| (x, y)));
        all.filter_map(|(x, y)| match cel.get(x, y)? {
            RED => Some((x, y, 'R')),
            BLUE => Some((x, y, 'B')),
            _ => None,
        })
        .collect()
    }

    #[test]
    fn scaling_with_handles() {
        let mut doc = bar();
        let start = doc.placement().unwrap();
        assert_eq!((start.center, start.width, start.height), ((5.5, 4.5), 3.0, 1.0));
        let to = start.pulled((1, 1), (3.2, 0.9), OPPOSITE, false);
        doc.set_placement(to, Scaling::Nearest);
        assert_eq!((to.width, to.height), (6.0, 2.0));
        let row = |y| [(4, y, 'R'), (5, y, 'R'), (6, y, 'R'), (7, y, 'R'), (8, y, 'B'), (9, y, 'B')];
        assert_eq!(painted(&doc), [row(4), row(5)].concat());
        // Past the other side it is flipped.
        doc.set_placement(start.pulled((1, 0), (-6.0, 5.0), (-0.5, 0.0), false), Scaling::Nearest);
        assert_eq!(painted(&doc), [(1, 4, 'B'), (2, 4, 'R'), (3, 4, 'R')]);
        doc.commit();
        // All of that is one step.
        doc.undo();
        assert_eq!(painted(&doc), [(4, 4, 'R'), (5, 4, 'R'), (6, 4, 'B')]);

        let double = start.pulled((1, 1), (3.0, 1.0), OPPOSITE, true);
        assert_eq!((double.width, double.height), (6.0, 2.0));
        let middle = start.pulled((1, 0), (1.0, 0.0), (0.0, 0.0), false);
        assert_eq!((middle.width, middle.center), (5.0, start.center));
        // It never vanishes.
        assert_eq!(start.pulled((0, 1), (0.0, -1.0), (0.0, -0.5), false).height, 1.0);
    }

    #[test]
    fn turning_loses_nothing() {
        let mut doc = bar();
        let start = doc.placement().unwrap();
        doc.set_placement(start.turned(start.center, PI / 2.0), Scaling::RotSprite);
        let quarter: Vec<char> = painted(&doc).iter().map(|p| p.2).collect();
        assert_eq!(quarter, ['R', 'R', 'B']);
        assert_eq!(doc.selection().unwrap().bounds().height, 3);
        doc.commit();
        for how in Scaling::ALL.into_iter().filter(|how| *how != Scaling::Bilinear) {
            for _ in 0..7 {
                let now = doc.placement().unwrap();
                doc.set_placement(now.turned(now.center, 0.3), how);
                doc.commit();
            }
        }
        // Going back the same way really ends there.
        let now = doc.placement().unwrap();
        assert_eq!(now.turned(now.center, -now.angle).angle, 0.0);
        // Moving in between goes along.
        doc.nudge((1, 0));
        let to = Placement { center: (6.5, 4.5), ..start };
        doc.set_placement(to, Scaling::RotSprite);
        assert_eq!(painted(&doc), [(5, 4, 'R'), (6, 4, 'R'), (7, 4, 'B')]);
        assert_eq!(doc.placement(), Some(to));
    }

    #[test]
    fn positions_within_the_box() {
        let start = bar().placement().unwrap();
        let turned = start.turned((4.0, 4.0), 0.7);
        let point = turned.point((0.5, -0.5));
        let within = turned.within(point);
        assert!((within.0 - 0.5).abs() < 1e-9 && (within.1 + 0.5).abs() < 1e-9);
        // The pivot stays, and so does what a handle leaves alone.
        let corner = turned.point(OPPOSITE);
        assert!((corner.0 - 4.0).abs() < 1e-9 && (corner.1 - 4.0).abs() < 1e-9);
        let pulled = turned.pulled((1, 1), (9.0, 7.0), OPPOSITE, false).point(OPPOSITE);
        assert!((corner.0 - pulled.0).abs() < 1e-9 && (corner.1 - pulled.1).abs() < 1e-9);

        let even = |degrees: f64| Placement::even_angle(degrees.to_radians()).to_degrees().round();
        assert_eq!([10.0, 30.0, -50.0, 88.0, -178.0].map(even), [0.0, 27.0, -45.0, 90.0, -180.0]);
        assert!((start.turned((0.0, 0.0), 4.0).angle - (4.0 - 2.0 * PI)).abs() < 1e-9);
    }

    #[test]
    fn what_can_be_placed() {
        let mut doc = bar();
        let start = doc.placement().unwrap();
        // Not out of sight.
        let far = Placement { center: (90.0, 4.5), ..start };
        doc.set_placement(far, Scaling::Nearest);
        assert!(!doc.is_floating());
        doc.set_placement(start.turned(start.center, 0.4), Scaling::Nearest);
        assert!(doc.is_floating());
        // Flipping starts over from what there is.
        doc.transform(Transform::FlipX);
        assert_eq!(doc.placement().unwrap().angle, 0.0);
        doc.select(None);
        assert_eq!(doc.placement(), None);
        doc.add_tilemap(None, 4, 4);
        doc.select_all();
        doc.set_tile_mode(true);
        assert_eq!(doc.placement(), None);
        doc.set_tile_mode(false);
        assert!(doc.placement().is_some());
    }
}
