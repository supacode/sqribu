//! Turning text into pixels.

use harfrust::{Buffer, ShapeOptions, ShaperFont};
use kurbo::{Affine, BezPath, PathEl, Point};
use skrifa::{
    GlyphId, MetadataProvider as _,
    instance::Size,
    outline::{DrawSettings, HintingInstance, HintingOptions, OutlinePen, Target},
};

use super::fonts::{Face, Fonts};

/// How far curves may be off, in pixels.
const TOLERANCE: f64 = 0.05;
/// How many lines go through each row for smooth edges.
const LINES: usize = 16;
/// How much wider bold letters get, for each pixel of their size, if there is
/// no bold font.
const BOLDER: f64 = 1.0 / 24.0;

/// How letters look, apart from their color.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Look {
    pub(super) family: String,
    /// In pixels.
    pub(super) size: i32,
    pub(super) bold: bool,
    pub(super) italic: bool,
    /// Whether pixels at the edges are only there in part.
    pub(super) smooth: bool,
}

struct Glyph {
    face: usize,
    id: GlyphId,
    /// Where it goes, from the top left corner of the text.
    x: f64,
    y: f64,
}

/// Where the letters of a text go, in pixels from its top left corner.
pub(super) struct Typeset {
    faces: Vec<Face>,
    glyphs: Vec<Glyph>,
    /// For each line, the number of its first character, and where the caret
    /// is before each of them and at the end.
    lines: Vec<(usize, Vec<f32>)>,
    pub(super) line_height: f32,
}

impl Typeset {
    pub(super) fn new(fonts: &mut Fonts, look: &Look, text: &str) -> Option<Self> {
        let main = fonts.face(&look.family, look.bold, look.italic)?;
        let size = f64::from(look.size);
        let metrics = main.font()?.metrics(Size::new(look.size as f32), &location(&main)?);
        let ascent = f64::from(metrics.ascent).round();
        let line_height = ascent + f64::from(-metrics.descent).round().max(0.0) + f64::from(metrics.leading).round();
        let mut set = Self {
            faces: vec![main],
            glyphs: Vec::new(),
            lines: Vec::new(),
            line_height: line_height.max(1.0) as f32,
        };
        let mut first = 0;
        for (row, line) in text.split('\n').enumerate() {
            let baseline = row as f64 * line_height.max(1.0) + ascent;
            let stops = set.add_line(fonts, look, line, size, baseline);
            set.lines.push((first, stops));
            first += line.chars().count() + 1;
        }
        Some(set)
    }

    /// Adds the letters of a line. Returns where the caret can be.
    fn add_line(&mut self, fonts: &mut Fonts, look: &Look, line: &str, size: f64, baseline: f64) -> Vec<f32> {
        let mut stops = Vec::with_capacity(line.len() + 1);
        let mut x = 0.0;
        for (face, part) in self.parts(fonts, look, line) {
            self.add_part(face, &part, (size, look.smooth), &mut x, baseline, &mut stops);
        }
        stops.push(x as f32);
        stops
    }

    /// Splits a line by the fonts that have its letters.
    fn parts(&mut self, fonts: &mut Fonts, look: &Look, line: &str) -> Vec<(usize, String)> {
        let mut parts: Vec<(usize, String)> = Vec::new();
        for letter in line.chars() {
            let letter = if letter == '\t' { ' ' } else { letter };
            let last = parts.last().map(|(face, _)| *face);
            // Such as those that join others, which no font has a picture of.
            let invisible = letter.is_control() || matches!(letter, '\u{200B}'..='\u{200F}' | '\u{FE00}'..='\u{FE0F}');
            let known = if invisible {
                Some(last.unwrap_or(0))
            } else {
                std::iter::once(0).chain(last).chain(1..self.faces.len()).find(|face| self.faces[*face].has(letter))
            };
            let face = known.unwrap_or_else(|| match fonts.fallback(letter, look.bold, look.italic) {
                Some(face) => {
                    self.faces.push(face);
                    self.faces.len() - 1
                }
                // It has a box for what is missing.
                None => 0,
            });
            match parts.last_mut() {
                Some((last, part)) if *last == face => part.push(letter),
                _ => parts.push((face, letter.into())),
            }
        }
        parts
    }

    fn add_part(
        &mut self,
        face: usize,
        text: &str,
        (size, smooth): (f64, bool),
        x: &mut f64,
        baseline: f64,
        stops: &mut Vec<f32>,
    ) {
        let start = *x;
        let count = text.chars().count();
        let shaper = &self.faces[face].shaper;
        let mut buffer = Buffer::new();
        buffer.push_str(text);
        buffer.guess_segment_properties();
        if harfrust::shape(&ShaperFont::new(shaper), &mut buffer, ShapeOptions::new()).is_err() {
            stops.extend(std::iter::repeat_n(start as f32, count));
            return;
        }
        let units = self.faces[face].font().map_or(1000.0, |font| {
            f64::from(font.metrics(Size::unscaled(), skrifa::instance::LocationRef::default()).units_per_em)
        });
        let scale = size / units.max(1.0);
        // The same letter looks the same everywhere if it starts with a pixel.
        let snap = |at: f64| if smooth { at } else { at.round() };
        // Where each group of letters that belong together starts and ends.
        let mut clusters: Vec<(usize, f64, f64)> = Vec::new();
        for (info, position) in buffer.glyph_infos().iter().zip(buffer.glyph_positions()) {
            let shift = [position.x_offset, position.y_offset].map(|shift| snap(f64::from(shift) * scale));
            self.glyphs.push(Glyph {
                face,
                id: GlyphId::new(info.glyph_id),
                x: *x + shift[0],
                y: baseline - shift[1],
            });
            let from = *x;
            *x += snap(f64::from(position.x_advance) * scale);
            let cluster = info.cluster as usize;
            match clusters.last_mut() {
                Some((last, _, end)) if *last == cluster => *end = *x,
                _ => clusters.push((cluster, from, *x)),
            }
        }
        // From right to left, the caret goes the other way.
        let backwards = clusters.first().map(|(at, ..)| *at) > clusters.last().map(|(at, ..)| *at);
        clusters.sort_by_key(|(at, ..)| *at);
        let mut bytes = text.char_indices().map(|(at, _)| at).peekable();
        for (i, (_, from, to)) in clusters.iter().enumerate() {
            let end = clusters.get(i + 1).map_or(text.len(), |(at, ..)| *at);
            let mut letters = 0;
            while bytes.next_if(|at| *at < end).is_some() {
                letters += 1;
            }
            let (from, to) = if backwards { (to, from) } else { (from, to) };
            stops.extend((0..letters).map(|i| (from + (to - from) * f64::from(i) / f64::from(letters)) as f32));
        }
    }

    /// Width and height, at least of a caret.
    pub(super) fn size(&self) -> (f32, f32) {
        let stops = self.lines.iter().flat_map(|(_, stops)| stops);
        (stops.fold(1.0, |width: f32, at| width.max(*at)), self.lines.len() as f32 * self.line_height)
    }

    /// Where the caret is before a character: its position, and its line.
    pub(super) fn caret(&self, index: usize) -> (f32, usize) {
        let line = self.lines.iter().rposition(|(first, _)| *first <= index).unwrap_or(0);
        let (first, stops) = &self.lines[line];
        (stops[(index - first).min(stops.len() - 1)], line)
    }

    /// The character whose start is closest to a position.
    pub(super) fn index_at(&self, (x, y): (f32, f32)) -> usize {
        let line = (y / self.line_height).floor().clamp(0.0, self.lines.len() as f32 - 1.0);
        let (first, stops) = &self.lines[line as usize];
        let far = |i: &usize| (stops[*i] - x).abs();
        first + (0..stops.len()).min_by(|a, b| far(a).total_cmp(&far(b))).unwrap_or(0)
    }

    /// Where each line has what is between two characters.
    pub(super) fn ranges(&self, from: usize, to: usize) -> Vec<(usize, f32, f32)> {
        let lines = self.lines.iter().enumerate().filter_map(|(line, (first, stops))| {
            let end = first + stops.len() - 1;
            let (from, to) = (from.max(*first), to.min(end));
            (from < to).then(|| (line, stops[from - first], stops[to - first]))
        });
        lines.collect()
    }

    /// How much of each pixel the letters cover.
    pub(super) fn cover(&self, look: &Look) -> Cover {
        let mut cover = Cover::default();
        for (index, face) in self.faces.iter().enumerate() {
            // Without outlines, there is nothing to draw.
            if let Some(shapes) = Shapes::new(face, look) {
                for glyph in self.glyphs.iter().filter(|glyph| glyph.face == index) {
                    let path = Affine::translate((glyph.x, glyph.y)) * shapes.path(glyph.id);
                    cover.add(&path, look.smooth);
                    if face.synthesis.embolden() {
                        let width = f64::from(look.size) * BOLDER;
                        // Nothing would happen to small ones.
                        let width = if look.smooth { width } else { width.max(1.0) };
                        let style = kurbo::Stroke::new(width);
                        let edge = kurbo::stroke(&path, &style, &kurbo::StrokeOpts::default(), TOLERANCE);
                        cover.add(&edge, look.smooth);
                    }
                }
            }
        }
        cover
    }
}

fn location(face: &Face) -> Option<skrifa::instance::Location> {
    Some(face.font()?.axes().location(face.variations()))
}

/// The outlines of a font at some size.
struct Shapes<'a> {
    glyphs: skrifa::outline::OutlineGlyphCollection<'a>,
    size: Size,
    location: skrifa::instance::Location,
    /// Fits them to whole pixels, for sharp edges.
    hinting: Option<HintingInstance>,
    /// How much further right they are for each pixel up.
    slant: f64,
}

impl<'a> Shapes<'a> {
    fn new(face: &'a Face, look: &Look) -> Option<Self> {
        let (glyphs, location) = (face.font()?.outline_glyphs(), location(face)?);
        let size = Size::new(look.size as f32);
        let hinting = || HintingInstance::new(&glyphs, size, &location, HintingOptions::from(Target::Mono)).ok();
        Some(Self {
            hinting: if look.smooth { None } else { hinting() },
            slant: face.synthesis.skew().map_or(0.0, |angle| f64::from(angle).to_radians().tan()),
            glyphs,
            size,
            location,
        })
    }

    /// The outline of a letter, with its baseline at 0 and down being positive.
    fn path(&self, id: GlyphId) -> BezPath {
        let draw = |settings: DrawSettings<'_>| {
            let mut pen = Pen(BezPath::new());
            let drawn = self.glyphs.get(id)?.draw(settings, &mut pen);
            drawn.is_ok().then_some(pen.0)
        };
        let hinted = self.hinting.as_ref().and_then(|hinting| draw(DrawSettings::hinted(hinting, false)));
        let path = hinted.or_else(|| draw(DrawSettings::unhinted(self.size, &self.location)));
        Affine::new([1.0, 0.0, self.slant, -1.0, 0.0, 0.0]) * path.unwrap_or_default()
    }
}

struct Pen(BezPath);

impl OutlinePen for Pen {
    fn move_to(&mut self, x: f32, y: f32) {
        self.0.move_to((f64::from(x), f64::from(y)));
    }

    fn line_to(&mut self, x: f32, y: f32) {
        self.0.line_to((f64::from(x), f64::from(y)));
    }

    fn quad_to(&mut self, cx: f32, cy: f32, x: f32, y: f32) {
        self.0.quad_to((f64::from(cx), f64::from(cy)), (f64::from(x), f64::from(y)));
    }

    fn curve_to(&mut self, ax: f32, ay: f32, bx: f32, by: f32, x: f32, y: f32) {
        let [a, b, end] = [(ax, ay), (bx, by), (x, y)].map(|(x, y)| Point::new(x.into(), y.into()));
        self.0.curve_to(a, b, end);
    }

    fn close(&mut self) {
        self.0.close_path();
    }
}

/// How much of each pixel something covers, up to 255.
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Cover {
    pub(super) x: i32,
    pub(super) y: i32,
    pub(super) width: i32,
    pub(super) height: i32,
    pub(super) values: Vec<u8>,
}

impl Cover {
    fn blank(x: i32, y: i32, width: i32, height: i32) -> Self {
        Self { x, y, width, height, values: vec![0; (width * height) as usize] }
    }

    pub(super) fn at(&self, x: i32, y: i32) -> u8 {
        let (x, y) = (x - self.x, y - self.y);
        let inside = (0..self.width).contains(&x) && (0..self.height).contains(&y);
        if inside { self.values[(y * self.width + x) as usize] } else { 0 }
    }

    fn raise(&mut self, x: i32, y: i32, value: u8) {
        let index = ((y - self.y) * self.width + x - self.x) as usize;
        self.values[index] = self.values[index].max(value);
    }

    fn pixels(&self) -> impl Iterator<Item = (i32, i32, u8)> {
        let places = (0..self.height).flat_map(move |y| (0..self.width).map(move |x| (self.x + x, self.y + y)));
        places.zip(&self.values).map(|((x, y), value)| (x, y, *value))
    }

    /// Has room for everything between two corners as well.
    fn grow(&mut self, (left, top): (i32, i32), (right, bottom): (i32, i32)) {
        let (mut corner, mut end) = ((left, top), (right, bottom));
        if !self.values.is_empty() {
            corner = (left.min(self.x), top.min(self.y));
            end = (right.max(self.x + self.width), bottom.max(self.y + self.height));
        }
        if (corner, end) == ((self.x, self.y), (self.x + self.width, self.y + self.height)) {
            return;
        }
        let mut grown = Self::blank(corner.0, corner.1, end.0 - corner.0, end.1 - corner.1);
        for (x, y, value) in self.pixels() {
            grown.raise(x, y, value);
        }
        *self = grown;
    }

    /// Adds what is inside of an outline. Without smooth edges, a pixel counts
    /// if its middle does.
    fn add(&mut self, path: &BezPath, smooth: bool) {
        let edges = edges(path);
        let points = || edges.iter().flat_map(|(a, b)| [a, b]);
        let least = |part: fn(&Point) -> f64| points().map(part).fold(f64::INFINITY, f64::min).floor() as i32;
        let most = |part: fn(&Point) -> f64| points().map(part).fold(f64::NEG_INFINITY, f64::max).ceil() as i32;
        if edges.is_empty() {
            return;
        }
        let (left, top) = (least(|at| at.x), least(|at| at.y));
        let (right, bottom) = (most(|at| at.x).max(left + 1), most(|at| at.y).max(top + 1));
        self.grow((left, top), (right, bottom));

        let lines = if smooth { LINES } else { 1 };
        let mut row = vec![0.0; (right - left) as usize];
        let mut crossings = Vec::new();
        for y in top..bottom {
            row.fill(0.0);
            for line in 0..lines {
                let at = f64::from(y) + (line as f64 + 0.5) / lines as f64;
                cross(&edges, at, &mut crossings);
                for (from, to) in insides(&crossings) {
                    let (from, to) = (from - f64::from(left), to - f64::from(left));
                    if smooth {
                        for (x, sum) in row.iter_mut().enumerate().take(to.ceil() as usize).skip(from as usize) {
                            *sum += (to.min(x as f64 + 1.0) - from.max(x as f64)).max(0.0);
                        }
                    } else {
                        let (from, to) = ((from - 0.5).ceil() as usize, (to - 0.5).ceil() as usize);
                        row[from..to].fill(1.0);
                    }
                }
            }
            for (x, sum) in (left..).zip(&row) {
                self.raise(x, y, (sum / lines as f64 * 255.0).round() as u8);
            }
        }
    }

    /// What is around it, up to a distance.
    pub(super) fn around(&self, distance: i32, smooth: bool) -> Self {
        if self.values.is_empty() {
            return Self::default();
        }
        let reach = distance + i32::from(smooth);
        let mut brush = Vec::new();
        for y in -reach..=reach {
            for x in -reach..=reach {
                let far = f64::from(x * x + y * y).sqrt();
                let part = (f64::from(distance) + 1.0 - far).clamp(0.0, 1.0);
                let part = if smooth || part == 1.0 { part } else { 0.0 };
                if part > 0.0 {
                    brush.push((x, y, (part * 255.0) as u32));
                }
            }
        }
        let mut around =
            Self::blank(self.x - reach, self.y - reach, self.width + 2 * reach, self.height + 2 * reach);
        for (x, y, value) in self.pixels().filter(|(.., value)| *value > 0) {
            for (across, down, part) in &brush {
                around.raise(x + across, y + down, (u32::from(value) * part / 255) as u8);
            }
        }
        // Not where it is itself.
        let inside: Vec<_> = around.pixels().map(|(x, y, _)| self.at(x, y)).collect();
        for (value, inside) in around.values.iter_mut().zip(inside) {
            *value = (*value).min(255 - inside);
        }
        around
    }
}

/// The straight lines that an outline is made of.
fn edges(path: &BezPath) -> Vec<(Point, Point)> {
    let mut edges = Vec::new();
    let (mut start, mut last) = (Point::ZERO, Point::ZERO);
    kurbo::flatten(path, TOLERANCE, |part| match part {
        PathEl::MoveTo(to) => {
            // Outlines are always closed.
            edges.push((last, start));
            (start, last) = (to, to);
        }
        PathEl::LineTo(to) => {
            edges.push((last, to));
            last = to;
        }
        PathEl::ClosePath => {
            edges.push((last, start));
            last = start;
        }
        // There are none left.
        PathEl::QuadTo(..) | PathEl::CurveTo(..) => {}
    });
    edges.push((last, start));
    edges.retain(|(a, b)| a.y != b.y);
    edges
}

/// Where lines cross a height, and whether they go down there, from left to right.
fn cross(edges: &[(Point, Point)], y: f64, crossings: &mut Vec<(f64, i32)>) {
    crossings.clear();
    crossings.extend(edges.iter().filter_map(|(a, b)| {
        let (upper, lower, way) = if a.y < b.y { (a, b, 1) } else { (b, a, -1) };
        let hit = (upper.y..lower.y).contains(&y);
        hit.then(|| (upper.x + (lower.x - upper.x) * (y - upper.y) / (lower.y - upper.y), way))
    }));
    crossings.sort_by(|a, b| a.0.total_cmp(&b.0));
}

/// The parts between crossings that are inside, even where outlines overlap.
fn insides(crossings: &[(f64, i32)]) -> impl Iterator<Item = (f64, f64)> {
    let mut around = 0;
    crossings.windows(2).filter_map(move |pair| {
        around += pair[0].1;
        (around != 0).then_some((pair[0].0, pair[1].0))
    })
}

#[cfg(test)]
mod tests {
    use super::super::fonts::BUILT_IN;
    use super::*;

    fn look(size: i32, smooth: bool) -> Look {
        Look { family: BUILT_IN.into(), size, bold: false, italic: false, smooth }
    }

    fn set(look: &Look, text: &str) -> Typeset {
        Typeset::new(&mut Fonts::default(), look, text).unwrap()
    }

    fn ink(cover: &Cover) -> u32 {
        cover.values.iter().map(|value| u32::from(*value)).sum::<u32>() / 255
    }

    #[test]
    fn outlines_fill_what_is_inside() {
        let mut path = BezPath::new();
        let square = |path: &mut BezPath, from: f64, to: f64| {
            path.move_to((from, from));
            path.line_to((to, from));
            path.line_to((to, to));
            path.line_to((from, to));
            path.close_path();
        };
        square(&mut path, 1.0, 3.5);
        let mut sharp = Cover::default();
        sharp.add(&path, false);
        assert_eq!([0, 1, 2, 3, 4].map(|x| sharp.at(x, 1)), [0, 255, 255, 0, 0]);
        let mut smooth = Cover::default();
        smooth.add(&path, true);
        assert_eq!([0, 1, 2, 3, 4].map(|x| smooth.at(x, 1)), [0, 255, 255, 128, 0]);
        assert_eq!(smooth.at(3, 3), 64);
        // Overlapping parts stay filled.
        square(&mut path, 2.0, 5.0);
        let mut both = Cover::default();
        both.add(&path, false);
        assert_eq!((both.at(2, 2), both.at(4, 4), both.at(4, 1)), (255, 255, 0));
    }

    #[test]
    fn what_is_around() {
        let mut dot = Cover::blank(5, 5, 1, 1);
        dot.values[0] = 255;
        let around = dot.around(1, false);
        let count = |cover: &Cover| cover.values.iter().filter(|value| **value > 0).count();
        assert_eq!((count(&around), around.at(5, 5), around.at(4, 5), around.at(4, 4)), (4, 0, 255, 0));
        assert!((1..255).contains(&dot.around(1, true).at(4, 4)));
        assert_eq!(count(&dot.around(2, false)), 12);
        assert_eq!(Cover::default().around(3, true), Cover::default());
    }

    #[test]
    fn letters_have_sharp_or_smooth_edges() {
        let (sharp, smooth) = (look(16, false), look(16, true));
        let covers = [&sharp, &smooth].map(|look| set(look, "Rag").cover(look));
        assert!(covers[0].values.iter().all(|value| [0, 255].contains(value)));
        assert!(covers[1].values.iter().any(|value| (1..255).contains(value)));
        let [sharp, smooth] = covers.map(|cover| ink(&cover));
        assert!(sharp > 50 && sharp.abs_diff(smooth) < 40, "{sharp} {smooth}");
        // The same letter always looks the same.
        let look = look(11, false);
        let cover = set(&look, "aaaa").cover(&look);
        let step = set(&look, "aaaa").caret(1).0 as i32;
        for (x, y, value) in cover.pixels().filter(|(x, ..)| *x < step) {
            assert_eq!(cover.at(x + 2 * step, y), value);
        }
    }

    #[test]
    fn bold_and_italic() {
        let plain = look(24, true);
        let bold = Look { bold: true, ..plain.clone() };
        let italic = Look { italic: true, ..plain.clone() };
        let [plain, bold, italic] = [plain, bold, italic].map(|look| set(&look, "Hill").cover(&look));
        assert!(ink(&bold) > ink(&plain) * 6 / 5, "{} {}", ink(&bold), ink(&plain));
        assert_ne!(italic, plain);
        // Leaning to the right.
        let first = |cover: &Cover, y: i32| (cover.x..).find(|x| cover.at(*x, y) > 127).unwrap();
        let (top, bottom) = (italic.y + 3, italic.y + italic.height - 3);
        assert!(first(&italic, top) > first(&italic, bottom));
        assert_eq!(first(&plain, top), first(&plain, bottom));
    }

    #[test]
    fn carets_follow_the_letters() {
        let set = set(&look(12, false), "ab\n\ncde");
        assert_eq!(set.caret(0), (0.0, 0));
        assert!(set.caret(1).0 > 0.0 && set.caret(2).0 > set.caret(1).0);
        assert_eq!((set.caret(3), set.caret(4)), ((0.0, 1), (0.0, 2)));
        assert_eq!(set.caret(99).1, 2);
        for index in 0..=7 {
            let (x, line) = set.caret(index);
            assert_eq!(set.index_at((x, (line as f32 + 0.5) * set.line_height)), index);
        }
        assert_eq!(set.index_at((-50.0, -50.0)), 0);
        assert_eq!(set.index_at((900.0, 900.0)), 7);
        let ranges = set.ranges(1, 5);
        assert_eq!(ranges, [(0, set.caret(1).0, set.caret(2).0), (2, 0.0, set.caret(5).0)]);
        assert_eq!(set.size().1, 3.0 * set.line_height);
    }

    #[test]
    fn unknown_families_use_the_one_that_is_there() {
        let look = Look { family: "No such font at all".into(), ..look(12, false) };
        assert!(ink(&set(&look, "a").cover(&look)) > 0);
        assert_eq!(ink(&set(&look, " ").cover(&look)), 0);
    }
}
