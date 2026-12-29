//! Brushes for scripts.

use std::sync::Arc;

use mlua::{Lua, MultiValue, UserData, UserDataFields, UserDataMethods, Value};
use sprite_core::{Bounds, Brush as Shape, BrushImage, Image, ImageBrush, Pattern, Selection, Sprite, TRANSPARENT};

use super::{
    super::App,
    geometry::{Point, whole},
    host,
    parts::or_nil,
    pictures::{Mode, Picture, pixel_number, property},
};

/// The widest that something is drawn with.
const MAX_SIZE: i32 = 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Kind {
    Round,
    Square,
    Line,
    Image,
}

impl Kind {
    fn of(number: i32) -> Self {
        let all = [Self::Round, Self::Square, Self::Line, Self::Image];
        all.into_iter().find(|kind| *kind as i32 == number).unwrap_or(Self::Round)
    }

    pub(super) fn shape(self) -> Shape {
        match self {
            Self::Round => Shape::Round,
            Self::Square | Self::Image => Shape::Square,
            Self::Line => Shape::Line,
        }
    }

    pub(super) fn of_shape(shape: Shape) -> Self {
        match shape {
            Shape::Round => Self::Round,
            Shape::Square => Self::Square,
            Shape::Line => Self::Line,
        }
    }
}

/// The picture of a brush, with the colors that were set instead of its own.
#[derive(Clone, Debug)]
struct Painted {
    original: Picture,
    now: Picture,
    main: Option<u32>,
    back: Option<u32>,
}

#[derive(Clone, Debug)]
pub(super) struct Brush {
    pub(super) kind: Kind,
    pub(super) size: i32,
    pub(super) angle: i32,
    painted: Option<Painted>,
    /// What of it is at the pointer. Nothing is the middle.
    center: Option<Point>,
    pattern: Pattern,
    origin: Point,
}

impl Default for Brush {
    /// What there is without a window, as nobody has chosen another one.
    fn default() -> Self {
        Self {
            kind: Kind::Round,
            size: 1,
            angle: 0,
            painted: None,
            center: None,
            pattern: Pattern::Plain,
            origin: Point::default(),
        }
    }
}

const PATTERNS: [Pattern; 3] = [Pattern::FromSource, Pattern::FromStart, Pattern::Plain];

impl Painted {
    fn new(picture: Picture) -> Self {
        Self { now: picture.clone(), original: picture, main: None, back: None }
    }

    /// Puts the colors that were set in place of its own. With anything see-through
    /// in it, the picture is a stamp of one color. Otherwise the first color that it
    /// has is the back, and all the others are the front.
    fn recolor(&mut self) {
        let mode = self.original.mode;
        let is_solid = |pixel: u32| match mode.alpha(pixel) {
            Some((_, alpha)) => alpha == 255,
            None => pixel != 0,
        };
        let pixels = &self.original.pixels;
        self.now = self.original.clone();
        if !pixels.iter().all(|pixel| is_solid(*pixel)) {
            let Some(color) = self.main.or(self.back) else { return };
            for pixel in &mut self.now.pixels {
                match (mode.alpha(*pixel), mode.alpha(color)) {
                    (Some((_, alpha)), Some((color, by))) => *pixel = mode.with_alpha(color, faded(alpha, by)),
                    _ if *pixel != 0 => *pixel = color,
                    _ => {}
                }
            }
            return;
        }
        let first = pixels.first().copied();
        let plain = pixels.iter().all(|pixel| Some(*pixel) == first);
        for pixel in &mut self.now.pixels {
            let is_back = Some(*pixel) == first;
            let color = if is_back && !plain { self.back } else { self.main.or(self.back.filter(|_| is_back)) };
            *pixel = color.unwrap_or(*pixel);
        }
    }
}

fn faded(alpha: u8, by: u8) -> u8 {
    ((u32::from(alpha) * u32::from(by) + 127) / 255) as u8
}

impl Brush {
    /// From anything that stands for one: a brush, an image, a table or its size.
    pub(super) fn of(value: &Value, lua: &Lua) -> mlua::Result<Self> {
        if let Some(brush) = value.as_userdata().and_then(|data| data.borrow::<Self>().ok()) {
            return Ok(Self { painted: brush.painted.as_ref().map(|painted| Painted::new(painted.now.clone())), ..brush.clone() });
        }
        if let Value::UserData(_) = value {
            return Ok(Picture::of(value)?.map(Self::of_picture).unwrap_or_default());
        }
        if !matches!(value, Value::Table(_)) {
            return Ok(Self { size: whole(value).unwrap_or(1).max(1), ..Self::default() });
        }
        let number = |name| Ok::<_, mlua::Error>(whole(&property(value, name)?));
        let point = |name| match property(value, name)? {
            Value::Nil => Ok(None),
            point => Point::of(&MultiValue::from_vec(vec![point]), lua).map(Some),
        };
        let picture = Picture::of(&property(value, "image")?)?;
        let mut brush = picture.map(Self::of_picture).unwrap_or_default();
        if brush.painted.is_none() {
            brush.kind = Kind::of(number("type")?.unwrap_or(0));
        }
        brush.size = number("size")?.unwrap_or(1).max(1);
        brush.angle = number("angle")?.unwrap_or(0);
        brush.center = point("center")?;
        let pattern = number("pattern")?.and_then(|number| usize::try_from(number).ok());
        brush.pattern = pattern.and_then(|number| PATTERNS.get(number)).copied().unwrap_or(Pattern::Plain);
        brush.origin = point("patternOrigin")?.unwrap_or_default();
        Ok(brush)
    }

    fn of_picture(picture: Picture) -> Self {
        Self { kind: Kind::Image, painted: Some(Painted::new(picture)), ..Self::default() }
    }

    /// The one that the app draws with.
    pub(super) fn active(app: &App) -> Self {
        if let Some((image, pattern)) = app.picture_brush() {
            let colors = image.colors();
            let picture = Picture {
                mode: Mode::Rgb,
                width: colors.width() as i32,
                height: colors.height() as i32,
                pixels: colors.pixels().iter().map(|color| u32::from_le_bytes(*color)).collect(),
            };
            let origin = Point { x: image.source().0, y: image.source().1 };
            return Self { pattern, origin, ..Self::of_picture(picture) };
        }
        let (size, angle) = app.brush_look();
        let plain = app.scripts.headless && size == 1;
        Self { kind: if plain { Kind::Round } else { Kind::of_shape(app.brush) }, size, angle, ..Self::default() }
    }

    /// Has the app draw with it.
    pub(super) fn choose(&self, app: &mut App) {
        if let Some(image) = self.image(app.document().sprite(), false) {
            app.use_picture_brush(Arc::new(image), self.pattern);
            return;
        }
        app.use_brush(self.kind.shape());
        app.brush_size = self.size.clamp(1, sprite_core::MAX_BRUSH);
        let angle = (self.angle + 89).rem_euclid(180) - 89;
        match self.kind {
            Kind::Line => app.line_angle = angle,
            _ => app.square_angle = angle,
        }
    }

    /// How wide it is drawn.
    pub(super) fn drawn_size(&self) -> i32 {
        self.size.min(MAX_SIZE)
    }

    pub(super) fn has_picture(&self) -> bool {
        self.painted.is_some()
    }

    fn middle(&self) -> Point {
        let (width, height) = self.painted.as_ref().map_or((self.size, self.size), |painted| (painted.now.width, painted.now.height));
        Point { x: width / 2, y: height / 2 }
    }

    /// Where the middle of it is when it is used at a position.
    pub(super) fn place(&self, at: (i32, i32)) -> (i32, i32) {
        let (middle, center) = (self.middle(), self.center.unwrap_or(self.middle()));
        let moved = |at: i32, middle: i32, center: i32| at.saturating_add(middle.saturating_sub(center));
        (moved(at.0, middle.x, center.x), moved(at.1, middle.y, center.y))
    }

    /// The picture with the colors that it has in a sprite. Palette entries are those
    /// of the sprite, the last one for all that there are not.
    fn image(&self, sprite: &Sprite, on_background: bool) -> Option<BrushImage> {
        let picture = &self.painted.as_ref()?.now;
        let palette = sprite.palette();
        let is_clear = |index: usize| match sprite.is_indexed() {
            true => sprite.is_transparent_index(index) && !on_background,
            false => index == 0,
        };
        let entry = |pixel: u32| Some(pixel as usize).filter(|index| !is_clear(*index)).map(|index| index.min(palette.len().saturating_sub(1)));
        let color = |pixel: &u32| match picture.mode {
            Mode::Rgb => pixel.to_le_bytes(),
            Mode::Gray => {
                let [gray, alpha, ..] = pixel.to_le_bytes();
                [gray, gray, gray, alpha]
            }
            Mode::Indexed => entry(*pixel).and_then(|index| palette.get(index)).copied().unwrap_or(TRANSPARENT),
        };
        let image = |pixels| Image::from_pixels(picture.width as u32, picture.height as u32, pixels);
        let indexed = (picture.mode == Mode::Indexed && sprite.is_indexed()).then(|| {
            image(picture.pixels.iter().map(|pixel| entry(*pixel).map_or(TRANSPARENT, |index| [index as u8, 0, 0, 255])).collect())
        });
        let shape = Selection::rect(Bounds { x: 0, y: 0, width: picture.width, height: picture.height })?;
        let colors = image(picture.pixels.iter().map(color).collect());
        Some(BrushImage::with_indices(colors, indexed, shape, (self.origin.x, self.origin.y)))
    }

    /// The same for drawing, if it has a picture.
    pub(super) fn image_brush(&self, sprite: &Sprite, on_background: bool, own_colors: bool) -> Option<ImageBrush> {
        let image = self.image(sprite, on_background)?;
        Some(ImageBrush { image: Arc::new(image), pattern: self.pattern, own_colors })
    }

    /// A line as a shape to draw with. It goes from the middle to both sides by whole
    /// pixels, so that it is as wide at any angle.
    pub(super) fn line_brush(&self) -> Option<ImageBrush> {
        let size = self.drawn_size();
        if self.kind != Kind::Line || size < 2 {
            return None;
        }
        let (sin, cos) = f64::from(self.angle).to_radians().sin_cos();
        let reach = |by: f64| (f64::from(size) / 2.0 * by) as i32;
        let (right, down) = (reach(cos), reach(-sin));
        let steps = right.abs().max(down.abs());
        let along = |far: i32, step: i32| size / 2 + (f64::from(far * step) / f64::from(steps.max(1))).round() as i32;
        let line: std::collections::HashSet<_> = (-steps..=steps).map(|step| (along(right, step), along(down, step))).collect();
        let shape = Selection::from_fn(Bounds { x: 0, y: 0, width: size, height: size }, |x, y| line.contains(&(x, y)))?;
        let white = Image::from_pixels(size as u32, size as u32, vec![[255; 4]; (size * size) as usize]);
        let image = BrushImage::with_indices(white, None, shape, (0, 0));
        Some(ImageBrush { image: Arc::new(image), pattern: Pattern::Plain, own_colors: false })
    }

    fn set_color(&mut self, values: &MultiValue, lua: &Lua, main: bool) -> mlua::Result<()> {
        if let Some(painted) = &mut self.painted {
            let color = pixel_number(values, painted.original.mode, lua)?;
            *(if main { &mut painted.main } else { &mut painted.back }) = Some(color);
            painted.recolor();
        }
        Ok(())
    }
}

impl UserData for Brush {
    fn add_fields<F: UserDataFields<Self>>(fields: &mut F) {
        fields.add_meta_field("__name", "Brush");
        fields.add_field_method_get("type", |_, this| Ok(this.kind as i32));
        fields.add_field_method_get("size", |_, this| Ok(this.size));
        fields.add_field_method_get("angle", |_, this| Ok(this.angle));
        fields.add_field_method_get("image", |lua, this| {
            or_nil(lua, this.painted.as_ref().map(|painted| painted.now.to_lua(lua)).transpose()?)
        });
        fields.add_field_method_get("center", |_, this| Ok(this.center.unwrap_or(this.middle())));
        fields.add_field_method_get("pattern", |_, this| Ok(PATTERNS.iter().position(|pattern| *pattern == this.pattern)));
        fields.add_field_method_get("patternOrigin", |_, this| Ok(this.origin));
    }

    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        super::lenient(methods);
        methods.add_method_mut("setFgColor", |lua, this, values: MultiValue| this.set_color(&values, lua, true));
        methods.add_method_mut("setBgColor", |lua, this, values: MultiValue| this.set_color(&values, lua, false));
    }
}

/// The active brush, for `app.brush`.
pub(super) fn active() -> mlua::Result<Brush> {
    host::with(|app| Ok(Brush::active(app)))
}

pub(super) fn install(lua: &Lua) -> mlua::Result<()> {
    lua.globals().set("Brush", lua.create_function(|lua, value: Value| Brush::of(&value, lua))?)
}
