//! What scripts draw on in dialogs: pixels, and shapes that turn into them.

use std::rc::Rc;

use kurbo::{Affine, BezPath, PathEl, Point};
use sprite_core::{BlendMode, Bounds, Color, Image};

/// How far curves may be off, in pixels.
const TOLERANCE: f64 = 0.1;
/// How many lines go through each row for smooth edges.
const LINES: usize = 8;
/// More pixels than this to a side are not made.
pub(super) const MOST: i32 = 4096;

/// Where drawing has an effect.
#[derive(Clone, Debug)]
pub(super) struct Clip {
    bounds: Bounds,
    /// How much of each pixel, if it is not all of the bounds.
    mask: Option<Rc<Vec<u8>>>,
}

impl Clip {
    fn at(&self, x: i32, y: i32) -> u8 {
        let Bounds { x: left, y: top, width, .. } = self.bounds;
        self.mask.as_ref().map_or(255, |mask| mask[((y - top) * width + x - left) as usize])
    }
}

/// How something is mixed with what is there, by the numbers that scripts know.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Mode(pub(super) i32);

impl Mode {
    pub(super) const OVER: Self = Self(3);

    /// How much of the source and of what is there is left, by the opacity of both.
    fn parts(self, source: f32, under: f32) -> Option<(f32, f32)> {
        Some(match self.0 {
            0 => (0.0, 0.0),
            1 => (1.0, 0.0),
            2 => (0.0, 1.0),
            4 => (1.0 - under, 1.0),
            5 => (under, 0.0),
            6 => (0.0, source),
            7 => (1.0 - under, 0.0),
            8 => (0.0, 1.0 - source),
            9 => (under, 1.0 - source),
            10 => (1.0 - under, source),
            11 => (1.0 - under, 1.0 - source),
            12 | 29 => (1.0, 1.0),
            _ => return None,
        })
    }

    fn mix(self) -> BlendMode {
        match self.0 {
            13 | 14 => BlendMode::Multiply,
            15 => BlendMode::Screen,
            16 => BlendMode::Overlay,
            17 => BlendMode::Darken,
            18 => BlendMode::Lighten,
            19 => BlendMode::ColorDodge,
            20 => BlendMode::ColorBurn,
            21 => BlendMode::HardLight,
            22 => BlendMode::SoftLight,
            23 => BlendMode::Difference,
            24 => BlendMode::Exclusion,
            25 => BlendMode::Hue,
            26 => BlendMode::Saturation,
            27 => BlendMode::Color,
            28 => BlendMode::Luminosity,
            _ => BlendMode::Normal,
        }
    }

    /// A color over another one, which it only covers in part.
    fn blend(self, under: Color, source: Color, cover: u8) -> Color {
        if cover == 0 {
            return under;
        }
        if cover == 255 && (self == Self(1) || (self == Self::OVER && source[3] == 255)) {
            return source;
        }
        let [below, above] = [under[3], source[3]].map(|alpha| f32::from(alpha) / 255.0);
        let (parts, source) = match self.parts(above, below) {
            Some(parts) => (parts, source),
            None => {
                // The mode only counts as far as there is something underneath.
                let mixed = self.mix().mix([under[0], under[1], under[2]], [source[0], source[1], source[2]]);
                let toward = |i: usize| (f32::from(source[i]) * (1.0 - below) + f32::from(mixed[i]) * below).round() as u8;
                ((1.0, 1.0 - above), [toward(0), toward(1), toward(2), source[3]])
            }
        };
        let cover = f32::from(cover) / 255.0;
        // What is not covered stays.
        let part = above * parts.0 * cover;
        let rest = below * (parts.1 * cover + 1.0 - cover);
        let alpha = part + rest;
        if alpha <= 0.0 {
            return [0; 4];
        }
        // Only adding can come to more than all.
        let all = if alpha > 1.0 { 1.0 } else { alpha };
        let channel = |i: usize| ((f32::from(source[i]) * part + f32::from(under[i]) * rest) / all).round().min(255.0) as u8;
        [channel(0), channel(1), channel(2), (all * 255.0).round() as u8]
    }
}

/// What to draw with.
#[derive(Clone, Debug)]
pub(super) struct Paint {
    pub(super) color: Color,
    pub(super) mode: Mode,
    pub(super) smooth: bool,
    pub(super) clip: Clip,
}

/// How much of the pixels something covers, with its place.
pub(in crate::app) struct Covered<'a> {
    pub(in crate::app) corner: (i32, i32),
    pub(in crate::app) width: i32,
    pub(in crate::app) values: &'a [u8],
}

/// The pixels, of which there can be several for each unit that scripts count in.
pub(super) struct Surface {
    width: i32,
    height: i32,
    scale: f64,
    pixels: Vec<Color>,
    /// Goes up with each change.
    pub(super) version: u64,
}

impl Surface {
    /// In units.
    pub(super) fn new(width: i32, height: i32, scale: f64) -> Self {
        let pixels = |units: i32| ((f64::from(units) * scale).ceil() as i32).clamp(1, MOST);
        let (width, height) = (pixels(width), pixels(height));
        Self { width, height, scale, pixels: vec![[0; 4]; (width * height) as usize], version: 0 }
    }

    pub(super) fn fits(&self, width: i32, height: i32, scale: f64) -> bool {
        let pixels = |units: i32| ((f64::from(units) * scale).ceil() as i32).clamp(1, MOST);
        self.scale == scale && (self.width, self.height) == (pixels(width), pixels(height))
    }

    pub(super) fn clear(&mut self, color: Color) {
        self.pixels.fill(color);
        self.version += 1;
    }

    pub(super) fn scale(&self) -> f64 {
        self.scale
    }

    pub(super) fn size(&self) -> (i32, i32) {
        (self.width, self.height)
    }

    pub(super) fn pixels(&self) -> &[Color] {
        &self.pixels
    }

    pub(super) fn everywhere(&self) -> Clip {
        Clip { bounds: Bounds { x: 0, y: 0, width: self.width, height: self.height }, mask: None }
    }

    fn put(&mut self, x: i32, y: i32, paint: &Paint, color: Color, cover: u8) {
        let cover = match paint.clip.at(x, y) {
            255 => cover,
            part => (u16::from(part) * u16::from(cover) / 255) as u8,
        };
        let pixel = &mut self.pixels[(y * self.width + x) as usize];
        *pixel = paint.mode.blend(*pixel, color, cover);
    }

    /// Fills a rectangle, in units. Its edges are always sharp.
    pub(super) fn fill_rect(&mut self, rect: Bounds, paint: &Paint) {
        self.version += 1;
        let area = self.area(rect).intersection(paint.clip.bounds);
        for y in area.y..area.y + area.height {
            for x in area.x..area.x + area.width {
                self.put(x, y, paint, paint.color, 255);
            }
        }
    }

    /// The pixels of a rectangle, which are only those close by if it is a large one.
    fn area(&self, rect: Bounds) -> Bounds {
        let pixel = |unit: i64| (unit as f64 * self.scale).round().clamp(-1.0, f64::from(MOST) + 1.0) as i32;
        let (x, y) = (i64::from(rect.x), i64::from(rect.y));
        let (left, top) = (pixel(x), pixel(y));
        let (right, bottom) = (pixel(x + i64::from(rect.width)), pixel(y + i64::from(rect.height)));
        Bounds { x: left, y: top, width: (right - left).max(0), height: (bottom - top).max(0) }
    }

    /// Fills what is inside of an outline, in units.
    pub(super) fn fill(&mut self, path: &BezPath, paint: &Paint) {
        self.version += 1;
        let path = Affine::scale(self.scale) * path;
        rows(&path, paint.smooth, paint.clip.bounds, |x, y, cover| self.put(x, y, paint, paint.color, cover));
    }

    pub(super) fn stroke(&mut self, path: &BezPath, width: f64, paint: &Paint) {
        // The thinnest there is still shows.
        let width = if width > 0.0 { width } else { 1.0 };
        // Lines between pixels would be on both of them in part, or next to where
        // they are expected. A little less than half, so that they start with the pixel
        // that they are at.
        let shift = if !paint.smooth && width.round() as i64 % 2 == 1 { 0.499 } else { 0.0 };
        let style = kurbo::Stroke::new(width).with_caps(kurbo::Cap::Butt).with_join(kurbo::Join::Miter);
        let edge = kurbo::stroke(Affine::translate((shift, shift)) * path, &style, &kurbo::StrokeOpts::default(), TOLERANCE);
        self.fill(&edge, paint);
    }

    /// The part of an area that is inside of an outline too.
    pub(super) fn clip(&self, path: &BezPath, clip: &Clip) -> Clip {
        let Bounds { x: left, y: top, width, height } = clip.bounds;
        let mut mask = vec![0; (width * height).max(0) as usize];
        rows(&(Affine::scale(self.scale) * path), false, clip.bounds, |x, y, _| {
            mask[((y - top) * width + x - left) as usize] = clip.at(x, y);
        });
        Clip { bounds: clip.bounds, mask: Some(Rc::new(mask)) }
    }

    /// Draws letters with their corner at a place, which is in units.
    pub(super) fn letters(&mut self, covered: &Covered<'_>, at: (i32, i32), paint: &Paint) {
        self.version += 1;
        let place = |unit: i32, by: i32| (f64::from(unit) * self.scale).round() as i64 + i64::from(by);
        let (left, top) = (place(at.0, covered.corner.0), place(at.1, covered.corner.1));
        let Bounds { x, y, width, height } = paint.clip.bounds;
        let (columns, lines) = (i64::from(x)..i64::from(x + width), i64::from(y)..i64::from(y + height));
        for (line, row) in covered.values.chunks(covered.width.max(1) as usize).enumerate() {
            let y = top + line as i64;
            if !lines.contains(&y) {
                continue;
            }
            for (column, cover) in row.iter().enumerate().filter(|(_, cover)| **cover > 0) {
                let x = left + column as i64;
                if columns.contains(&x) {
                    self.put(x as i32, y as i32, paint, paint.color, *cover);
                }
            }
        }
    }

    /// Draws a part of a picture, as large as another rectangle. Only the opacity of
    /// the color counts.
    pub(super) fn image(&mut self, image: &Image, from: Bounds, to: Bounds, paint: &Paint) {
        if from.is_empty() || to.is_empty() {
            return;
        }
        self.version += 1;
        // Not from the area, as that is cut off.
        let size = |units: i32| f64::from(units) * self.scale;
        let steps = (f64::from(from.width) / size(to.width), f64::from(from.height) / size(to.height));
        let (left, top) = (size(to.x).round(), size(to.y).round());
        let area = self.area(to).intersection(paint.clip.bounds);
        let source = |at: i32, start: f64, step: f64, first: i32| {
            (f64::from(first) + ((f64::from(at) + 0.5 - start) * step).floor()).clamp(-1.0, f64::from(u16::MAX)) as i32
        };
        for y in area.y..area.y + area.height {
            let row = source(y, top, steps.1, from.y);
            for x in area.x..area.x + area.width {
                let Some([r, g, b, alpha]) = image.get(source(x, left, steps.0, from.x), row) else {
                    continue;
                };
                let alpha = (u16::from(alpha) * u16::from(paint.color[3]) / 255) as u8;
                self.put(x, y, paint, [r, g, b, alpha], 255);
            }
        }
    }
}

struct Edge {
    top: Point,
    bottom: Point,
    /// Whether the outline goes down there.
    way: i32,
}

/// Goes through the pixels inside of an outline, with how much of them it covers.
fn rows(path: &BezPath, smooth: bool, bounds: Bounds, mut put: impl FnMut(i32, i32, u8)) {
    if bounds.is_empty() {
        return;
    }
    let (first, last) = (f64::from(bounds.y), f64::from(bounds.y + bounds.height));
    let mut edges = Vec::new();
    let mut add = |a: Point, b: Point| {
        let (top, bottom, way) = if a.y < b.y { (a, b, 1) } else { (b, a, -1) };
        if top.y < bottom.y && bottom.y >= first && top.y <= last {
            edges.push(Edge { top, bottom, way });
        }
    };
    let (mut start, mut at) = (Point::ZERO, Point::ZERO);
    kurbo::flatten(path, TOLERANCE, |part| match part {
        PathEl::MoveTo(to) => {
            // Outlines are always closed.
            add(at, start);
            (start, at) = (to, to);
        }
        PathEl::LineTo(to) => {
            add(at, to);
            at = to;
        }
        PathEl::ClosePath => {
            add(at, start);
            at = start;
        }
        // There are none left.
        PathEl::QuadTo(..) | PathEl::CurveTo(..) => {}
    });
    add(at, start);
    edges.sort_by(|a, b| a.top.y.total_cmp(&b.top.y));

    let (left, width) = (f64::from(bounds.x), bounds.width as usize);
    let lines = if smooth { LINES } else { 1 };
    let mut waiting = edges.into_iter().peekable();
    let mut near: Vec<Edge> = Vec::new();
    let mut crossings: Vec<(f64, i32)> = Vec::new();
    let mut row = vec![0.0_f32; width];
    for y in bounds.y..bounds.y + bounds.height {
        near.retain(|edge| edge.bottom.y >= f64::from(y));
        while let Some(edge) = waiting.next_if(|edge| edge.top.y <= f64::from(y + 1)) {
            near.push(edge);
        }
        if near.is_empty() {
            if waiting.peek().is_none() {
                break;
            }
            continue;
        }
        row.fill(0.0);
        for line in 0..lines {
            let height = f64::from(y) + (line as f64 + 0.5) / lines as f64;
            crossings.clear();
            crossings.extend(near.iter().filter(|edge| edge.top.y < height && height <= edge.bottom.y).map(|edge| {
                let part = (height - edge.top.y) / (edge.bottom.y - edge.top.y);
                (edge.top.x + (edge.bottom.x - edge.top.x) * part - left, edge.way)
            }));
            crossings.sort_by(|a, b| a.0.total_cmp(&b.0));
            let mut around = 0;
            for pair in crossings.windows(2) {
                around += pair[0].1;
                let [from, to] = [pair[0].0, pair[1].0].map(|x| x.clamp(0.0, width as f64));
                if around == 0 || from >= to {
                    continue;
                }
                if smooth {
                    for (x, sum) in row.iter_mut().enumerate().take(to.ceil() as usize).skip(from as usize) {
                        *sum += (to.min(x as f64 + 1.0) - from.max(x as f64)).max(0.0) as f32;
                    }
                } else {
                    // Those whose middle is inside.
                    let [from, to] = [from, to].map(|x| (x + 0.5).floor() as usize);
                    row.iter_mut().take(to).skip(from).for_each(|sum| *sum = 1.0);
                }
            }
        }
        for (x, sum) in row.iter().enumerate().filter(|(_, sum)| **sum > 0.0) {
            let cover = (sum / lines as f32 * 255.0).round().min(255.0) as u8;
            put(bounds.x + x as i32, y, cover);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use kurbo::Shape as _;

    const RED: Color = [255, 0, 0, 255];
    const BLUE: Color = [0, 0, 255, 255];

    fn surface(scale: f64) -> (Surface, Paint) {
        let surface = Surface::new(8, 6, scale);
        let paint = Paint { color: RED, mode: Mode::OVER, smooth: false, clip: surface.everywhere() };
        (surface, paint)
    }

    fn count(surface: &Surface, color: Color) -> usize {
        surface.pixels.iter().filter(|pixel| **pixel == color).count()
    }

    fn rect(x: i32, y: i32, width: i32, height: i32) -> Bounds {
        Bounds { x, y, width, height }
    }

    #[test]
    fn rectangles_and_outlines_cover_the_same() {
        for scale in [1.0, 2.0] {
            let (mut a, paint) = surface(scale);
            a.fill_rect(rect(1, 1, 3, 2), &paint);
            assert_eq!(count(&a, RED), 6 * (scale * scale) as usize);
            for smooth in [false, true] {
                let (mut b, _) = surface(scale);
                b.fill(&kurbo::Rect::new(1.0, 1.0, 4.0, 3.0).to_path(0.1), &Paint { smooth, ..paint.clone() });
                assert_eq!(a.pixels, b.pixels, "{scale} {smooth}");
            }
        }
    }

    #[test]
    fn thin_lines_are_one_pixel() {
        for (scale, pixels) in [(1.0, 5), (2.0, 20)] {
            for width in [0.0, 1.0] {
                let (mut surface, paint) = surface(scale);
                let mut path = BezPath::new();
                path.move_to((1.0, 0.0));
                path.line_to((6.0, 0.0));
                surface.stroke(&path, width, &paint);
                assert_eq!(count(&surface, RED), pixels);
                assert_eq!(surface.pixels[(1.5 * scale) as usize], RED);
            }
        }
    }

    #[test]
    fn holes_and_overlaps() {
        let (mut surface, paint) = surface(1.0);
        let mut path = kurbo::Rect::new(0.0, 0.0, 6.0, 6.0).to_path(0.1);
        path.extend(kurbo::Rect::new(2.0, 2.0, 4.0, 4.0).to_path(0.1).reverse_subpaths().iter());
        surface.fill(&path, &paint);
        assert_eq!(count(&surface, RED), 32);
        path.extend(kurbo::Rect::new(0.0, 0.0, 8.0, 1.0).to_path(0.1).iter());
        surface.fill(&path, &paint);
        assert_eq!(count(&surface, RED), 34);
    }

    #[test]
    fn clips_add_up() {
        let (mut surface, mut paint) = surface(1.0);
        let area = |x: f64| kurbo::Rect::new(x, 0.0, x + 4.0, 2.0).to_path(0.1);
        paint.clip = surface.clip(&area(0.0), &paint.clip);
        paint.clip = surface.clip(&area(2.0), &paint.clip);
        surface.fill_rect(rect(-5, -5, 100, 100), &paint);
        assert_eq!(count(&surface, RED), 4);
        assert_eq!(surface.pixels[2], RED);
    }

    #[test]
    fn colors_mix() {
        let half = [255, 0, 0, 128];
        assert_eq!(Mode::OVER.blend(BLUE, half, 255), [128, 0, 127, 255]);
        assert_eq!(Mode::OVER.blend([0; 4], half, 255), half);
        assert_eq!(Mode::OVER.blend(BLUE, RED, 128), [128, 0, 127, 255]);
        assert_eq!(Mode(0).blend(BLUE, RED, 255), [0; 4]);
        assert_eq!(Mode(1).blend(BLUE, [9, 9, 9, 0], 255), [9, 9, 9, 0]);
        assert_eq!(Mode(14).blend([255, 255, 0, 255], [0, 255, 255, 255], 255), [0, 255, 0, 255]);
        assert_eq!(Mode(12).blend(BLUE, RED, 255), [255, 0, 255, 255]);
        assert_eq!(Mode(8).blend(BLUE, half, 255), [0, 0, 255, 127]);
        // Whatever number a script comes up with.
        assert_eq!(Mode(-7).blend(BLUE, RED, 255), RED);
    }

    #[test]
    fn pictures_get_larger_and_are_cut_off() {
        let image = Image::from_pixels(2, 1, vec![RED, BLUE]);
        let (mut surface, paint) = surface(2.0);
        surface.image(&image, rect(0, 0, 2, 1), rect(-1, 0, 4, 2), &paint);
        // Three units are left, of which one is red.
        assert_eq!((count(&surface, RED), count(&surface, BLUE)), (8, 16));
        surface.clear([0; 4]);
        surface.image(&image, rect(1, 0, 5, 1), rect(0, 0, 5, 1), &paint);
        assert_eq!((count(&surface, RED), count(&surface, BLUE)), (0, 4));
        let half = Paint { color: [0, 0, 0, 128], ..paint };
        surface.image(&image, rect(0, 0, 1, 1), rect(4, 4, 1, 1), &half);
        assert_eq!(count(&surface, [255, 0, 0, 128]), 4);
    }

    #[test]
    fn nothing_is_too_large() {
        let (mut surface, paint) = surface(2.0);
        let all = rect(i32::MIN, i32::MIN, i32::MAX, i32::MAX);
        surface.fill_rect(all, &paint);
        surface.fill_rect(rect(i32::MAX, 0, i32::MAX, 1), &paint);
        surface.image(&Image::new(1, 1), all, all, &paint);
        surface.letters(&Covered { corner: (i32::MAX, 0), width: 1, values: &[255] }, (i32::MAX, 0), &paint);
        let mut path = BezPath::new();
        path.move_to((-1e6, -1e6));
        path.curve_to((1e6, 0.0), (0.0, 1e6), (1e6, 1e6));
        surface.stroke(&path, 1e5, &paint);
        surface.fill(&BezPath::new(), &paint);
        assert_eq!(Surface::new(i32::MAX, -4, 2.0).size(), (MOST, 1));
    }
}
