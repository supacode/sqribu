//! Strokes along which the brush changes, and measuring what changes it.

use std::collections::HashSet;

use crate::{
    Bounds, Brush, Color, Document, Pixel,
    brush::Turned,
    gradient::{is_second, meet, mix},
    shape,
};

/// The brush at one place of a stroke.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Dab {
    pub at: (i32, i32),
    pub size: f32,
    /// In degrees, counterclockwise.
    pub angle: f32,
    /// How far it is from the first color to the second one, from 0 to 1.
    pub mix: f32,
}

impl Dab {
    /// What there is on the way to another one.
    fn toward(self, other: Self, at: (i32, i32), t: f32) -> Self {
        let between = |a: f32, b: f32| a + (b - a) * t;
        Self {
            at,
            size: between(self.size, other.size),
            angle: between(self.angle, other.angle),
            mix: between(self.mix, other.mix),
        }
    }

    pub(crate) fn whole_angle(self) -> i32 {
        self.angle.round() as i32
    }

    pub(crate) fn whole_size(self) -> i32 {
        (self.size.round() as i32).max(1)
    }
}

/// What a stroke is drawn with.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Paint {
    pub pixels: [Pixel; 2],
    /// The width of the pattern that mixes the two, instead of using the colors
    /// in between.
    pub dither: Option<u32>,
}

impl From<Pixel> for Paint {
    fn from(pixel: Pixel) -> Self {
        Self { pixels: [pixel; 2], dither: None }
    }
}

impl Document {
    /// Draws from one place to another. The brush changes evenly on the way. Can
    /// leave out the corners of steps, if all of the stroke does.
    pub fn stroke(&mut self, from: Dab, to: Dab, paint: &Paint, pixel_perfect: bool) {
        let path = shape::line(from.at, to.at);
        let steps = (path.len() - 1).max(1) as f32;
        let dabs = path.iter().enumerate().map(|(i, at)| {
            // A click has only one, which is where it ends.
            let t = if path.len() == 1 { 1.0 } else { i as f32 / steps };
            from.toward(to, *at, t)
        });
        let mut last: Option<Dab> = None;
        for dab in dabs {
            if pixel_perfect {
                self.perfect_step(dab, paint);
                continue;
            }
            if let Some(last) = last {
                self.connect(last, dab, paint);
            }
            self.dab(dab, paint);
            last = Some(dab);
        }
    }

    /// Draws what is between two that are next to each other, so that there are
    /// no holes. Only thin lines leave any.
    pub(crate) fn connect(&mut self, from: Dab, to: Dab, paint: &Paint) {
        if self.brush.brush != Brush::Line || self.picture().is_some() {
            return;
        }
        let brush = Turned { angle: to.whole_angle(), ..self.brush };
        let between = brush.between(from.at, to.at, to.whole_size()).map(|at| Dab { at, ..to });
        if (from.whole_angle(), from.whole_size()) == (to.whole_angle(), to.whole_size()) {
            if let Some(dab) = between {
                self.dab(dab, paint);
            }
            return;
        }
        // First it turns and grows where it is, its ends going no further than
        // half a pixel at a time, and then it moves.
        let turn = (to.angle - from.angle).abs().to_radians() * from.size.max(to.size) / 2.0;
        let grow = (to.size - from.size).abs() / 2.0;
        let count = (2.0 * (turn + grow)).ceil().max(1.0) as i32;
        let dabs = (0..=count).map(|i| from.toward(to, from.at, i as f32 / count as f32));
        let mut covered = HashSet::new();
        for dab in dabs.chain(between).chain([to]) {
            let brush = Turned { angle: dab.whole_angle(), ..self.brush };
            for part in brush.parts(dab.at, dab.whole_size()) {
                let (right, bottom) = (part.x + part.width, part.y + part.height);
                covered.extend((part.y..bottom).flat_map(|y| (part.x..right).map(move |x| (x, y))));
            }
            self.dab(dab, paint);
        }
        // Lines at different angles still miss single pixels between them.
        let inside = |(x, y): (i32, i32)| {
            let around = [(x - 1, y), (x + 1, y), (x, y - 1), (x, y + 1)];
            !covered.contains(&(x, y)) && around.iter().all(|at| covered.contains(at))
        };
        let missed: Vec<_> = covered.iter().map(|(x, y)| (x + 1, *y)).filter(|at| inside(*at)).collect();
        for at in missed {
            self.paint_parts(&[Bounds { x: at.0, y: at.1, width: 1, height: 1 }], to.mix, paint);
        }
    }

    /// Uses the brush once.
    pub(crate) fn dab(&mut self, dab: Dab, paint: &Paint) {
        let usual = self.brush.angle;
        self.brush.angle = dab.whole_angle();
        let ((x, y), size) = (dab.at, dab.whole_size());
        if self.picture().is_some() {
            self.stamp(x, y, size, paint.pixels[1]);
        } else {
            if self.jumble_at(dab.at) {
                let parts = self.brush_parts(dab.at, size);
                self.paint_parts(&parts, dab.mix, paint);
            }
        }
        self.brush.angle = usual;
    }

    fn paint_parts(&mut self, parts: &[Bounds], mix: f32, paint: &Paint) {
        let Some(width) = paint.dither.filter(|_| paint.pixels[0] != paint.pixels[1]) else {
            let pixel = self.mixed(paint.pixels, mix);
            for part in parts {
                self.fill(*part, pixel);
            }
            return;
        };
        for part in parts {
            for y in part.y..part.y + part.height {
                for x in part.x..part.x + part.width {
                    let second = is_second(width, f64::from(mix), (x, y));
                    self.fill(Bounds { x, y, width: 1, height: 1 }, paint.pixels[usize::from(second)]);
                }
            }
        }
    }

    fn mixed(&self, pixels: [Pixel; 2], by: f32) -> Pixel {
        if pixels[0] == pixels[1] || by <= 0.0 {
            return pixels[0];
        }
        if by >= 1.0 {
            return pixels[1];
        }
        let colors: [Color; 2] = meet(pixels.map(|pixel| self.sprite().resolve(pixel)));
        self.sprite().pixel_for(mix(colors, f64::from(by)), None)
    }
}

/// How fast something is. It takes a moment to follow, so that a single jerk of
/// the hand does not show.
#[derive(Clone, Copy, Debug, Default)]
pub struct Speed {
    last: Option<(f32, f32)>,
    /// In points for each second.
    speed: f32,
}

/// What counts as full speed.
const FULL_SPEED: f32 = 2000.0;
/// How long it takes to get most of the way to another speed, in seconds.
const DELAY: f32 = 0.05;

impl Speed {
    /// Begins at a standstill.
    pub fn start(&mut self) {
        *self = Self::default();
    }

    /// Says where it is by now, in points on screen, and how long ago the last
    /// time was, in seconds.
    pub fn follow(&mut self, at: (f32, f32), time: f32) {
        let Some(last) = self.last.replace(at).filter(|_| time > 0.0) else {
            return;
        };
        let speed = (at.0 - last.0).hypot(at.1 - last.1) / time;
        self.speed += (speed - self.speed) * (1.0 - (-time / DELAY).exp());
    }

    /// From 0 to 1 at full speed.
    pub fn level(&self) -> f32 {
        (self.speed / FULL_SPEED).clamp(0.0, 1.0)
    }

    /// The same, but everything up to `slow` is 0, and from `fast` on it is 1.
    pub fn between(&self, slow: f32, fast: f32) -> f32 {
        let level = self.level();
        if level <= slow {
            0.0
        } else if level >= fast {
            1.0
        } else {
            (level - slow) / (fast - slow)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{TRANSPARENT, Symmetry};

    const BLACK: Color = [0, 0, 0, 255];
    const WHITE: Color = [255, 255, 255, 255];

    fn dab(at: (i32, i32), size: f32, angle: f32, mix: f32) -> Dab {
        Dab { at, size, angle, mix }
    }

    fn painted(doc: &Document, x: i32, y: i32) -> bool {
        doc.active_cel().get(x, y).is_some_and(|pixel| pixel[3] != 0)
    }

    #[test]
    fn the_size_changes_along_the_way() {
        let mut doc = Document::new(40, 20);
        doc.stroke(dab((5, 10), 1.0, 0.0, 0.0), dab((30, 10), 9.0, 0.0, 0.0), &BLACK.into(), false);
        let heights: Vec<_> = (5..31).map(|x| (0..20).filter(|y| painted(&doc, x, *y)).count()).collect();
        assert!(heights.is_sorted(), "{heights:?}");
        assert_eq!((heights[0], heights[25]), (1, 9));
        doc.commit();
        doc.undo();
        assert!(doc.active_cel().is_blank());
    }

    #[test]
    fn the_same_all_along_is_a_line() {
        for perfect in [false, true] {
            for brush in [Brush::Square, Brush::Round, Brush::Line] {
                let mut docs = [(); 2].map(|()| Document::new(30, 30));
                for doc in &mut docs {
                    doc.set_brush(brush);
                    doc.set_brush_angle(30);
                }
                let ends = [(4, 4), (12, 9), (9, 20), (25, 22)];
                for pair in ends.windows(2) {
                    let (from, to) = (dab(pair[0], 5.0, 30.0, 0.0), dab(pair[1], 5.0, 30.0, 0.0));
                    docs[0].stroke(from, to, &BLACK.into(), perfect);
                    if perfect {
                        docs[1].pixel_perfect(pair[0], pair[1], 5, BLACK);
                    } else {
                        docs[1].line(pair[0], pair[1], 5, BLACK);
                    }
                }
                assert_eq!(docs[0].active_cel(), docs[1].active_cel());
            }
        }
    }

    #[test]
    fn colors_fade_or_are_dithered() {
        let mut doc = Document::new(17, 4);
        let (from, to) = (dab((0, 0), 1.0, 0.0, 0.0), dab((16, 0), 1.0, 0.0, 1.0));
        let mut paint = Paint { pixels: [BLACK, WHITE], dither: None };
        doc.stroke(from, to, &paint, false);
        let row: Vec<_> = (0..17).map(|x| doc.active_cel().get(x, 0).unwrap()[0]).collect();
        assert!(row.is_sorted(), "{row:?}");
        assert_eq!((row[0], row[8], row[16]), (0, 128, 255));
        doc.cancel_stroke();
        paint.dither = Some(2);
        doc.stroke(Dab { size: 4.0, ..from }, Dab { size: 4.0, ..to }, &paint, false);
        let cel = doc.active_cel();
        assert!(cel.pixels().iter().all(|p| [BLACK, WHITE, TRANSPARENT].contains(p)));
        let white = |x| (0..2).filter(|y| cel.get(x, *y) == Some(WHITE)).count();
        assert_eq!((white(0) + white(1), white(15) + white(16)), (0, 4));
        doc.cancel_stroke();
        // Fading out keeps the color.
        paint = Paint { pixels: [WHITE, TRANSPARENT], dither: None };
        doc.stroke(from, to, &paint, false);
        assert_eq!(doc.active_cel().get(8, 0), Some([255, 255, 255, 128]));
    }

    #[test]
    fn turning_lines_leave_no_holes() {
        for (size, angles, to) in [
            (30.0, (0.0, 90.0), (45, 40)),
            (30.0, (90.0, -90.0), (60, 60)),
            (21.0, (45.0, 10.0), (30, 60)),
            (40.0, (-30.0, 60.0), (41, 41)),
        ] {
            let mut doc = Document::new(100, 100);
            doc.set_brush(Brush::Line);
            doc.stroke(dab((40, 40), size, angles.0, 0.0), dab(to, size / 2.0, angles.1, 0.0), &BLACK.into(), false);
            // Lines cross where nothing was meant to be, so a hole is a single
            // pixel with others on all sides.
            let hole = |x, y| {
                let around = [(x - 1, y), (x + 1, y), (x, y - 1), (x, y + 1)];
                !painted(&doc, x, y) && around.iter().all(|(x, y)| painted(&doc, *x, *y))
            };
            let holes = (1..99).flat_map(|y| (1..99).map(move |x| (x, y))).filter(|(x, y)| hole(*x, *y));
            assert_eq!(holes.collect::<Vec<_>>(), [], "{size} {angles:?}");
        }
    }

    #[test]
    fn mirrored_strokes_change_alike() {
        let mut doc = Document::new(20, 6);
        doc.set_symmetry(Symmetry { left_right: true, ..Default::default() });
        doc.set_brush(Brush::Line);
        let paint = Paint { pixels: [BLACK, WHITE], dither: Some(4) };
        doc.stroke(dab((1, 3), 2.0, 80.0, 0.0), dab((8, 3), 6.0, 20.0, 1.0), &paint, true);
        for y in 0..6 {
            for x in 0..10 {
                assert_eq!(doc.active_cel().get(x, y), doc.active_cel().get(19 - x, y));
            }
        }
    }

    #[test]
    fn speed_does_not_depend_on_how_often_it_is_measured() {
        let after = |rate: f32| {
            let mut speed = Speed::default();
            for i in 0..=(rate * 0.2) as i32 {
                speed.follow((i as f32 * 1000.0 / rate, 0.0), 1.0 / rate);
            }
            speed.level()
        };
        assert!((after(60.0) - 0.5).abs() < 0.02);
        assert!((after(60.0) - after(240.0)).abs() < 0.02);

        let mut speed = Speed::default();
        speed.follow((500.0, 0.0), 0.01);
        assert_eq!(speed.level(), 0.0);
        speed.follow((900.0, 0.0), 0.05);
        assert_eq!((speed.between(0.1, 0.9), speed.between(1.0, 1.0)), (1.0, 0.0));
        // After a pause.
        speed.follow((901.0, 0.0), 1.0);
        assert_eq!(speed.between(0.1, 0.9), 0.0);
        speed.start();
        assert_eq!(speed.level(), 0.0);
    }
}
