//! Brushes made of part of a picture.

use std::{fmt, sync::Arc};

use crate::{
    Bounds, Color, Document, Image, Ink, Pixel, Selection, TRANSPARENT, Transform, clip::fit,
    document::runs, symmetry::Mirror,
};

/// The longest that a side of such a brush may be, in pixels.
pub const MAX_BRUSH_IMAGE: i32 = 256;

/// What a brush of pixels looks like.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BrushImage {
    colors: Image,
    /// The palette entries, from an indexed sprite.
    indexed: Option<Image>,
    /// Which pixels belong to it. Transparent ones may do too.
    shape: Selection,
    /// Where it was taken from.
    source: (i32, i32),
    /// The painted pixels in rows, and the lines around the shape. Both are
    /// needed again and again.
    rows: Vec<Bounds>,
    outline: Vec<[(i32, i32); 2]>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BrushError {
    Blank,
    TooLarge { width: i32, height: i32 },
}

impl fmt::Display for BrushError {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Self::Blank => write!(f, "There is nothing there on the active layer."),
            Self::TooLarge { width, height } => write!(
                f,
                "It would be {width} × {height} pixels. The most is \
                 {MAX_BRUSH_IMAGE} × {MAX_BRUSH_IMAGE}."
            ),
        }
    }
}

impl std::error::Error for BrushError {}

impl BrushImage {
    /// `shape` has the pixels of the image that belong to the brush.
    pub fn new(colors: Image, shape: Selection, source: (i32, i32)) -> Self {
        Self::with_indices(colors, None, shape, source)
    }

    fn with_indices(colors: Image, indexed: Option<Image>, shape: Selection, source: (i32, i32)) -> Self {
        let painted = |x, y| shape.contains(x, y) && colors.get(x, y).is_some_and(|c| c[3] != 0);
        Self {
            rows: runs(whole(&colors), painted),
            outline: shape.outline(),
            colors,
            indexed,
            shape,
            source,
        }
    }

    pub fn colors(&self) -> &Image {
        &self.colors
    }

    pub fn shape(&self) -> &Selection {
        &self.shape
    }

    pub fn source(&self) -> (i32, i32) {
        self.source
    }

    pub fn size(&self) -> (i32, i32) {
        (self.colors.width() as i32, self.colors.height() as i32)
    }

    /// The widest it can get before a side is too long.
    pub fn max_width(&self) -> i32 {
        let (width, height) = self.size();
        (MAX_BRUSH_IMAGE * width / width.max(height)).max(1)
    }

    /// Made as wide as that, in proportion. Every pixel stays one of its colors.
    pub fn resized(&self, width: i32) -> Self {
        let old = self.size();
        let width = width.clamp(1, self.max_width());
        if width == old.0 {
            return self.clone();
        }
        let height = ((width * old.1 + old.0 / 2) / old.0).clamp(1, MAX_BRUSH_IMAGE);
        let bounds = Bounds { x: 0, y: 0, width, height };
        // From the middle of each pixel.
        let from = |x: i32, y: i32| {
            ((2 * x + 1) * old.0 / (2 * width), (2 * y + 1) * old.1 / (2 * height))
        };
        let resize = |image: &Image| {
            Image::from_fn(bounds, |x, y| {
                let (x, y) = from(x, y);
                image.get(x, y).unwrap_or(TRANSPARENT)
            })
        };
        let shape = Selection::from_fn(bounds, |x, y| {
            let (x, y) = from(x, y);
            self.shape.contains(x, y)
        });
        // Between a few scattered pixels, there may be nothing left.
        let shape = shape.or_else(|| Selection::rect(bounds)).expect("a rectangle");
        let indexed = self.indexed.as_ref().map(resize);
        Self::with_indices(resize(&self.colors), indexed, shape, self.source)
    }

    pub fn transformed(&self, transform: Transform) -> Self {
        let old = self.size();
        let turn = |image: &Image| transform.image(image, false);
        let colors = turn(&self.colors);
        let shape = Selection::from_fn(whole(&colors), |x, y| {
            let (x, y) = transform.source((x, y), old);
            self.shape.contains(x, y)
        });
        let shape = shape.unwrap_or_else(|| self.shape.clone());
        Self::with_indices(colors, self.indexed.as_ref().map(turn), shape, self.source)
    }

    /// The top left corner when it is at a position.
    fn corner(&self, (x, y): (i32, i32)) -> (i32, i32) {
        let (width, height) = self.size();
        (x - width / 2, y - height / 2)
    }

    /// The painted pixels when it is at a position.
    pub(crate) fn parts(&self, at: (i32, i32)) -> impl Iterator<Item = Bounds> {
        let (x, y) = self.corner(at);
        self.rows.iter().map(move |row| Bounds { x: row.x + x, y: row.y + y, ..*row })
    }

    pub(crate) fn outline(&self, at: (i32, i32)) -> Vec<[(i32, i32); 2]> {
        let (x, y) = self.corner(at);
        let lines = self.outline.iter();
        lines.map(|line| line.map(|corner| (corner.0 + x, corner.1 + y))).collect()
    }

    /// The pixel of it at a position, if it is repeated from `origin` on.
    fn repeated(&self, at: (i32, i32), origin: (i32, i32)) -> (i32, i32) {
        let (width, height) = self.size();
        ((at.0 - origin.0).rem_euclid(width), (at.1 - origin.1).rem_euclid(height))
    }
}

fn whole(image: &Image) -> Bounds {
    Bounds { x: 0, y: 0, width: image.width() as i32, height: image.height() as i32 }
}

/// What a brush of pixels leaves behind when it is moved.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Pattern {
    /// Itself, everywhere it goes.
    #[default]
    Plain,
    /// Repetitions of it, starting from where it was taken.
    FromSource,
    /// The same, starting from where the stroke did.
    FromStart,
}

/// Drawing with a picture.
#[derive(Clone, Debug)]
pub struct ImageBrush {
    pub image: Arc<BrushImage>,
    pub pattern: Pattern,
    /// Whether to draw with its colors. Otherwise its shape is drawn with the
    /// given one, and it erases if that is transparent.
    pub own_colors: bool,
}

impl PartialEq for ImageBrush {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.image, &other.image)
            && (self.pattern, self.own_colors) == (other.pattern, other.own_colors)
    }
}

/// A stroke with a picture, from the first use of it to the next commit.
pub(crate) struct Painting {
    brush: ImageBrush,
    /// Its colors as pixels of the sprite.
    pixels: Image,
    /// The corner of it at the start.
    start: Option<(i32, i32)>,
    /// Where it was used last.
    last: Option<(i32, i32)>,
}

impl Painting {
    /// The pixel of the picture for a position to be filled.
    fn repeated(&self, at: (i32, i32)) -> (i32, i32) {
        let image = &self.brush.image;
        let origin = match self.brush.pattern {
            Pattern::FromSource => image.source,
            Pattern::Plain | Pattern::FromStart => self.start.unwrap_or_default(),
        };
        image.repeated(at, origin)
    }
}

impl Document {
    /// Uses a picture instead of the brush from now on, except for tiles.
    /// Filling something uses repetitions of it.
    pub fn set_image_brush(&mut self, brush: Option<ImageBrush>) {
        if self.image_brush != brush {
            self.image_brush = brush;
            self.painting = None;
        }
    }

    pub(crate) fn picture(&self) -> Option<&ImageBrush> {
        self.image_brush.as_ref().filter(|_| !self.places_tiles())
    }

    /// A brush of what is selected on the active layer.
    pub fn take_brush(&self, selection: &Selection) -> Result<BrushImage, BrushError> {
        let sprite = self.sprite();
        let within = selection.bounds().intersection(Bounds {
            x: 0,
            y: 0,
            width: sprite.width() as i32,
            height: sprite.height() as i32,
        });
        let area = Selection::from_fn(within, |x, y| selection.contains(x, y));
        let area = area.ok_or(BrushError::Blank)?;
        let bounds = area.bounds();
        if bounds.width.max(bounds.height) > MAX_BRUSH_IMAGE {
            let Bounds { width, height, .. } = bounds;
            return Err(BrushError::TooLarge { width, height });
        }
        let (layer, frame) = (self.active_layer(), self.active_frame());
        let pixels = Image::from_fn(bounds, |x, y| {
            let pixel = sprite.pixel_at(layer, frame, x, y);
            pixel.filter(|_| area.contains(x, y)).unwrap_or(TRANSPARENT)
        });
        if pixels.is_blank() {
            return Err(BrushError::Blank);
        }
        Ok(BrushImage::with_indices(
            pixels.map(|pixel| sprite.resolve(pixel)),
            sprite.is_indexed().then(|| pixels.clone()),
            area.at((0, 0)),
            (bounds.x, bounds.y),
        ))
    }

    /// Makes an area of the active layer transparent, as one undo step.
    pub fn erase(&mut self, area: &Selection) {
        self.commit();
        let (ink, tiles) = (self.ink().clone(), self.tile_mode);
        self.set_ink(Ink::Copy);
        self.tile_mode = false;
        for (x, y) in area.pixels() {
            self.write(x, y, TRANSPARENT);
        }
        self.commit();
        self.tile_mode = tiles;
        self.set_ink(ink);
    }

    /// Goes on with a stroke. It is taken out for that, as writing into tiles
    /// may commit something in the middle of it.
    fn paint(&mut self, change: impl FnOnce(&mut Self, &mut Painting)) {
        let Some(brush) = self.picture().cloned() else {
            return;
        };
        let mut painting = self.painting.take().unwrap_or_else(|| {
            // Before the first pixel, as only some of them may need it.
            self.remember_before();
            let image = &brush.image;
            Box::new(Painting {
                pixels: fit(&image.colors, image.indexed.as_ref(), self.sprite()),
                brush,
                start: None,
                last: None,
            })
        });
        change(self, &mut painting);
        self.painting = Some(painting);
    }

    /// Says where something to be filled starts.
    pub(crate) fn start_pattern(&mut self, at: (i32, i32)) {
        self.paint(|_, painting| {
            painting.start = Some(painting.brush.image.corner(at));
        });
    }

    /// Puts the picture at a position, once.
    pub(crate) fn stamp_picture(&mut self, at: (i32, i32), pixel: Pixel) {
        self.paint(|doc, painting| {
            // Lines start where the last one has ended.
            if painting.last.replace(at) == Some(at) {
                return;
            }
            let image = Arc::clone(&painting.brush.image);
            let corner = image.corner(at);
            painting.start.get_or_insert(corner);
            let plain = painting.brush.pattern == Pattern::Plain;
            for mirror in doc.mirrors() {
                for (x, y) in image.shape.pixels() {
                    let from = (corner.0 + x, corner.1 + y);
                    let to = doc.wrap(mirror.position(from));
                    if doc.sprite().contains(to.0, to.1) {
                        let source = if plain { (x, y) } else { painting.repeated(doc.wrap(from)) };
                        doc.put(painting, to, source, pixel, plain);
                    }
                }
            }
        });
    }

    /// Fills `bounds` and its images with repetitions of the picture.
    pub(crate) fn fill_with_picture(&mut self, bounds: Bounds, pixel: Pixel) {
        self.paint(|doc, painting| {
            for mirror in doc.mirrors() {
                let back = mirror.inverse();
                for part in doc.on_sprite(mirror.bounds(bounds)) {
                    for y in part.y..part.y + part.height {
                        for x in part.x..part.x + part.width {
                            let source = painting.repeated(doc.wrap(back.position((x, y))));
                            doc.put(painting, (x, y), source, pixel, false);
                        }
                    }
                }
            }
        });
    }

    /// The same for cells that have been found for a mirror image.
    pub(crate) fn fill_cells_with_picture(&mut self, mirror: Mirror, cells: &Selection, pixel: Pixel) {
        let back = mirror.inverse();
        self.paint(|doc, painting| {
            for (x, y) in cells.pixels() {
                let source = painting.repeated(doc.wrap(back.position((x, y))));
                doc.put(painting, (x, y), source, pixel, false);
            }
        });
    }

    /// Draws one pixel of the picture. `on_top` of what the stroke has drawn
    /// already, or of what was there before.
    fn put(
        &mut self,
        painting: &Painting,
        (x, y): (i32, i32),
        (u, v): (i32, i32),
        pixel: Pixel,
        on_top: bool,
    ) {
        let ImageBrush { image, own_colors, .. } = &painting.brush;
        if !image.shape.contains(u, v) {
            return;
        }
        let alpha = image.colors.get(u, v).map_or(0, |color| color[3]);
        let shades = matches!(self.ink(), Ink::Shade { .. });
        if *own_colors && !shades {
            let own = painting.pixels.get(u, v).unwrap_or(TRANSPARENT);
            if own[3] != 0 || *self.ink() == Ink::Copy {
                self.write_over(x, y, own, on_top);
            }
            return;
        }
        if alpha == 0 {
            return;
        }
        if shades || alpha == 255 {
            self.write_over(x, y, pixel, on_top);
        } else if pixel[3] == 0 {
            if matches!(self.ink(), Ink::Copy | Ink::Simple) {
                self.fade(x, y, alpha, on_top);
            }
        } else if !self.sprite().is_indexed() {
            self.write_over(x, y, fainter(pixel, alpha), on_top);
        } else if alpha > 127 {
            self.write_over(x, y, pixel, on_top);
        }
    }

    /// How using the picture at a position would look, without the ink, and
    /// where its corner is. Mirror images are left out.
    pub fn picture_preview(&self, at: (i32, i32), color: Color) -> Option<((i32, i32), Image)> {
        let ImageBrush { image, pattern, own_colors } = self.picture()?;
        let corner = image.corner(at);
        let (width, height) = image.size();
        let bounds = Bounds { x: corner.0, y: corner.1, width, height };
        let preview = Image::from_fn(bounds, |x, y| {
            let on_sprite = self.wrap((x, y));
            let (mut u, mut v) = (x - corner.0, y - corner.1);
            let covered = image.shape.contains(u, v);
            if *pattern == Pattern::FromSource {
                (u, v) = image.repeated(on_sprite, image.source);
            }
            let drawn = covered
                && image.shape.contains(u, v)
                && self.sprite().contains(on_sprite.0, on_sprite.1)
                && self.is_selected(on_sprite.0, on_sprite.1);
            match image.colors.get(u, v) {
                Some(own) if drawn => if *own_colors { own } else { fainter(color, own[3]) },
                _ => TRANSPARENT,
            }
        });
        Some((corner, preview))
    }
}

fn fainter([r, g, b, a]: Color, by: u8) -> Color {
    [r, g, b, ((u32::from(a) * u32::from(by) + 127) / 255) as u8]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{FillOptions, Shape, Symmetry, Tiled};

    const RED: Color = [255, 0, 0, 255];
    const GREEN: Color = [0, 255, 0, 255];
    const BLUE: Color = [0, 0, 255, 255];
    const FAINT: Color = [0, 0, 255, 128];

    fn image(width: u32, colors: &[Color]) -> BrushImage {
        let image = Image::from_pixels(width, colors.len() as u32 / width, colors.to_vec());
        let shape = Selection::rect(whole(&image)).unwrap();
        BrushImage::new(image, shape, (0, 0))
    }

    fn brush(image: BrushImage, pattern: Pattern) -> Option<ImageBrush> {
        Some(ImageBrush { image: Arc::new(image), pattern, own_colors: true })
    }

    /// The first row, with letters for the colors.
    fn row(doc: &Document, y: i32) -> String {
        let letter = |x| match doc.sprite().color_at(0, x, y) {
            Some(RED) => 'r',
            Some(GREEN) => 'g',
            Some(BLUE) => 'b',
            Some(TRANSPARENT) => '.',
            _ => '?',
        };
        (0..doc.sprite().width() as i32).map(letter).collect()
    }

    fn striped() -> BrushImage {
        image(3, &[RED, GREEN, BLUE])
    }

    #[test]
    fn taking_a_brush_and_stamping_it() {
        let mut doc = Document::new(8, 4);
        doc.stamp(1, 1, 1, RED);
        doc.stamp(2, 2, 1, GREEN);
        doc.commit();
        let area = Selection::rect(Bounds::around((1, 1), (2, 2))).unwrap();
        let taken = doc.take_brush(&area).unwrap();
        assert_eq!((taken.size(), taken.source()), ((2, 2), (1, 1)));
        doc.set_image_brush(brush(taken, Pattern::Plain));
        doc.set_ink(Ink::Simple);
        doc.stamp(6, 1, 1, BLUE);
        assert_eq!([row(&doc, 0), row(&doc, 1)], [".....r..", ".r....g."]);
        doc.commit();
        // Copying takes along what is transparent.
        doc.set_ink(Ink::Copy);
        doc.stamp(2, 2, 1, BLUE);
        assert_eq!([row(&doc, 1), row(&doc, 2)], [".r....g.", "..g....."]);
        doc.stamp(3, 2, 1, BLUE);
        assert_eq!([row(&doc, 1), row(&doc, 2)], [".rr...g.", "...g...."]);
    }

    #[test]
    fn there_has_to_be_something_to_take() {
        let mut doc = Document::new(300, 4);
        let all = Selection::rect(Bounds::around((0, 0), (299, 3))).unwrap();
        assert_eq!(doc.take_brush(&all.at((0, 9))), Err(BrushError::Blank));
        let part = Selection::rect(Bounds::around((-5, 0), (3, 3))).unwrap();
        assert_eq!(doc.take_brush(&part), Err(BrushError::Blank));
        doc.stamp(0, 0, 1, RED);
        assert_eq!(doc.take_brush(&all), Err(BrushError::TooLarge { width: 300, height: 4 }));
        assert_eq!(doc.take_brush(&part).unwrap().size(), (4, 4));
    }

    #[test]
    fn patterns_stay_in_place() {
        let drawn = |pattern| {
            let mut doc = Document::new(12, 1);
            let mut stripes = striped();
            stripes.source = (1, 0);
            doc.set_image_brush(brush(stripes, pattern));
            doc.line((3, 0), (8, 0), 1, BLUE);
            row(&doc, 0)
        };
        // Each time, it covers most of what it has left behind.
        assert_eq!(drawn(Pattern::Plain), "..rrrrrrgb..");
        assert_eq!(drawn(Pattern::FromSource), "..gbrgbrgb..");
        assert_eq!(drawn(Pattern::FromStart), "..rgbrgbrg..");
    }

    #[test]
    fn filling_with_a_pattern() {
        let mut doc = Document::new(8, 2);
        doc.set_image_brush(brush(striped(), Pattern::Plain));
        doc.draw_shape(Shape::Rectangle, (1, 0), (6, 0), 1, true, RED);
        assert_eq!(row(&doc, 0), ".gbrgbr.");
        doc.cancel_stroke();
        doc.fill_similar((4, 1), RED, &FillOptions::default());
        // The middle of it is where the click was.
        assert_eq!([row(&doc, 0), row(&doc, 1)], ["rgbrgbrg"; 2]);
        doc.commit();
        doc.undo();
        assert!(doc.active_cel().is_blank());
        doc.set_image_brush(brush(striped(), Pattern::FromSource));
        doc.draw_polygon(&[(1, 0), (6, 0), (6, 1), (1, 1)], 1, true, RED);
        assert_eq!([row(&doc, 0), row(&doc, 1)], [".gbrgbr."; 2]);
    }

    #[test]
    fn one_color_and_erasing() {
        let mut doc = Document::new(4, 1);
        let colors = [RED, TRANSPARENT, FAINT];
        let one_color = Some(ImageBrush {
            image: Arc::new(image(3, &colors)),
            pattern: Pattern::Plain,
            own_colors: false,
        });
        doc.line((0, 0), (3, 0), 1, RED);
        doc.commit();
        doc.set_image_brush(one_color);
        doc.stamp(1, 0, 1, TRANSPARENT);
        assert_eq!(doc.sprite().color_at(0, 2, 0), Some([255, 0, 0, 127]));
        assert_eq!(row(&doc, 0), ".r?r");
        doc.cancel_stroke();
        doc.set_ink(Ink::Simple);
        doc.stamp(1, 0, 1, GREEN);
        assert_eq!(row(&doc, 0), "gr?r");
    }

    #[test]
    fn faint_pixels_add_up_only_where_they_should() {
        let drawn = |pattern| {
            let mut doc = Document::new(4, 1);
            doc.set_ink(Ink::Simple);
            doc.set_image_brush(brush(image(1, &[FAINT]), pattern));
            // Not twice where one line goes on from another.
            doc.line((0, 0), (1, 0), 1, RED);
            doc.line((1, 0), (2, 0), 1, RED);
            let once = [0, 1, 2].map(|x| doc.sprite().color_at(0, x, 0).unwrap()[3]);
            assert_eq!(once, [128; 3]);
            doc.line((2, 0), (0, 0), 1, RED);
            doc.sprite().color_at(0, 0, 0).unwrap()[3]
        };
        assert!(drawn(Pattern::Plain) > 128);
        assert_eq!(drawn(Pattern::FromSource), 128);
    }

    #[test]
    fn mirrored_and_tiled() {
        let mut doc = Document::new(8, 1);
        doc.set_symmetry(Symmetry { left_right: true, ..Default::default() });
        doc.set_image_brush(brush(striped(), Pattern::Plain));
        doc.stamp(1, 0, 1, RED);
        assert_eq!(row(&doc, 0), "rgb..bgr");
        doc.cancel_stroke();
        doc.set_symmetry(Symmetry::default());
        doc.set_tiled(Tiled { x: true, y: false });
        doc.stamp(8, 0, 1, RED);
        assert_eq!(row(&doc, 0), "gb.....r");
    }

    #[test]
    fn flipping_turning_and_resizing() {
        let two = image(2, &[RED, GREEN, BLUE, TRANSPARENT]);
        let flipped = two.transformed(Transform::FlipX);
        assert_eq!(flipped.colors().pixels(), [GREEN, RED, TRANSPARENT, BLUE]);
        let turned = striped().transformed(Transform::Clockwise);
        assert_eq!((turned.size(), turned.colors().pixels()), ((1, 3), &[RED, GREEN, BLUE][..]));
        assert_eq!(turned.transformed(Transform::Counterclockwise), striped());

        let large = two.resized(6);
        assert_eq!(large.size(), (6, 6));
        assert_eq!(large.colors().get(2, 2), Some(RED));
        assert_eq!(large.colors().get(3, 2), Some(GREEN));
        assert_eq!(large.resized(2), two);
        assert_eq!(striped().resized(1).size(), (1, 1));
        assert_eq!(striped().resized(9999).size(), (256, 85));
        // A shape with gaps stays inside of its image.
        let ring = Selection::from_fn(whole(two.colors()), |x, y| x == y).unwrap();
        let ring = BrushImage::new(two.colors().clone(), ring, (0, 0));
        for width in 1..9 {
            assert_eq!(ring.resized(width).size(), (width, width));
        }
    }

    #[test]
    fn indexed_sprites_keep_their_entries() {
        let mut doc = Document::new(4, 1);
        doc.stamp(0, 0, 1, RED);
        doc.commit();
        doc.convert_to_indexed();
        let area = Selection::rect(Bounds::around((0, 0), (0, 0))).unwrap();
        doc.set_image_brush(brush(doc.take_brush(&area).unwrap(), Pattern::Plain));
        doc.set_ink(Ink::Simple);
        doc.stamp(2, 0, 1, TRANSPARENT);
        assert_eq!(doc.active_cel().get(2, 0), doc.active_cel().get(0, 0));
        assert_eq!(row(&doc, 0), "r.r.");
    }

    #[test]
    fn drawing_into_tiles_is_one_step() {
        let mut doc = Document::new(8, 8);
        doc.add_tilemap(None, 4, 4);
        doc.set_tile_mode(false);
        doc.set_image_brush(brush(striped(), Pattern::FromStart));
        doc.line((1, 1), (6, 1), 1, RED);
        assert_eq!(row(&doc, 1), "rgbrgbrg");
        doc.commit();
        doc.undo();
        assert_eq!(row(&doc, 1), "........");
    }

    #[test]
    fn previews_match() {
        for pattern in [Pattern::Plain, Pattern::FromSource] {
            let mut doc = Document::new(6, 2);
            doc.set_image_brush(brush(image(2, &[RED, GREEN, TRANSPARENT, BLUE]), pattern));
            doc.select(doc.rectangle((0, 0), (4, 1)));
            let (corner, preview) = doc.picture_preview((5, 1), RED).unwrap();
            doc.stamp(5, 1, 1, RED);
            assert_eq!(corner, (4, 0));
            for (x, y) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                let drawn = doc.sprite().color_at(0, corner.0 + x, corner.1 + y);
                assert_eq!(preview.get(x, y), drawn, "{pattern:?} {x} {y}");
            }
            doc.cancel_stroke();
            doc.set_ink(Ink::Simple);
            let shown = doc.line_preview((0, 0), (3, 1), 1);
            doc.line((0, 0), (3, 1), 1, RED);
            let drawn = doc.active_cel().pixels().iter().filter(|p| p[3] != 0).count();
            if pattern == Pattern::Plain {
                assert_eq!(shown.iter().map(|part| part.width as usize).sum::<usize>(), drawn);
            }
        }
    }

    #[test]
    fn erasing_an_area() {
        let mut doc = Document::new(4, 1);
        doc.line((0, 0), (3, 0), 1, RED);
        doc.commit();
        doc.set_ink(Ink::LockAlpha { opacity: 255 });
        doc.erase(&Selection::rect(Bounds::around((1, 0), (2, 0))).unwrap());
        assert_eq!(row(&doc, 0), "r..r");
        assert_eq!(*doc.ink(), Ink::LockAlpha { opacity: 255 });
        doc.undo();
        assert_eq!(row(&doc, 0), "rrrr");
    }
}
