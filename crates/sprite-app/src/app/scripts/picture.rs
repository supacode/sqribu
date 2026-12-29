//! Pixels as scripts see them: numbers that are colors, grays, palette entries or
//! tiles.

use sprite_core::{BlendMode, Bounds, Color, ColorMode, Image, MAX_SIZE, Pixel, Scaling, Sprite, TRANSPARENT, Tile, ToGray};

use super::{
    image_spec::{ImageSpec, Mode},
    parts::error,
};

/// Most pixels of an image that a script makes.
const MOST: i64 = 1 << 26;

const FLIP_X: u32 = 0x8000_0000;
const FLIP_Y: u32 = 0x4000_0000;
const SWAP_AXES: u32 = 0x2000_0000;

/// An image with everything about it.
#[derive(Clone, Debug)]
pub(super) struct Picture {
    pub(super) spec: ImageSpec,
    /// Row by row.
    pub(super) raw: Vec<u32>,
}

pub(super) fn rgba_number([r, g, b, a]: Color) -> u32 {
    u32::from_le_bytes([r, g, b, a])
}

pub(super) fn gray_number(gray: u8, alpha: u8) -> u32 {
    u32::from_le_bytes([gray, alpha, 0, 0])
}

/// The number that scripts know a pixel or tile by.
pub(super) fn number_of(pixel: Pixel, mode: Mode, mask: u32) -> u32 {
    match mode {
        Mode::Rgb => rgba_number(pixel),
        Mode::Gray => gray_number(pixel[0], pixel[3]),
        Mode::Indexed if pixel[3] == 0 => mask,
        Mode::Indexed => pixel[0].into(),
        Mode::Tilemap => {
            let tile = Tile::from_pixel(pixel);
            let flag = |on: bool, flag: u32| if on { flag } else { 0 };
            u32::from(tile.index) | flag(tile.flip_x, FLIP_X) | flag(tile.flip_y, FLIP_Y) | flag(tile.swap_axes, SWAP_AXES)
        }
    }
}

/// The other way around. In something `solid` no palette entry means transparent.
pub(super) fn pixel_of(number: u32, mode: Mode, mask: u32, solid: bool) -> Pixel {
    let [first, second, ..] = number.to_le_bytes();
    match mode {
        Mode::Rgb => match number.to_le_bytes() {
            [.., 0] => TRANSPARENT,
            color => color,
        },
        Mode::Gray if second == 0 => TRANSPARENT,
        Mode::Gray => [first, first, first, second],
        Mode::Indexed if u32::from(first) == mask && !solid => TRANSPARENT,
        Mode::Indexed => [first, 0, 0, 255],
        Mode::Tilemap => match u16::try_from(number & 0x1FFF_FFFF) {
            Ok(index) if index > 0 => {
                let is = |flag: u32| number & flag != 0;
                Tile { index, flip_x: is(FLIP_X), flip_y: is(FLIP_Y), swap_axes: is(SWAP_AXES) }.to_pixel()
            }
            _ => TRANSPARENT,
        },
    }
}

/// As much of a number as a pixel can hold.
fn cut(number: u32, mode: Mode) -> u32 {
    match mode {
        Mode::Rgb | Mode::Tilemap => number,
        Mode::Gray => number & 0xFFFF,
        Mode::Indexed => number & 0xFF,
    }
}

/// How an image is drawn onto another one.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Drawing {
    /// Takes the place of what is there.
    Replace,
    Blend(BlendMode, u8),
}

impl Picture {
    /// All transparent.
    pub(super) fn new(mut spec: ImageSpec) -> mlua::Result<Self> {
        spec.width = spec.width.max(1);
        spec.height = spec.height.max(1);
        let count = i64::from(spec.width) * i64::from(spec.height);
        if count > MOST {
            return Err(error(format!("An image of {} × {} pixels is too large.", spec.width, spec.height)));
        }
        let raw = vec![cut(spec.mask, spec.mode); count as usize];
        Ok(Self { spec, raw })
    }

    pub(super) fn of_image(image: &Image, spec: ImageSpec) -> Self {
        let (mode, mask) = (spec.mode, spec.mask);
        let raw = image.pixels().iter().map(|pixel| number_of(*pixel, mode, mask)).collect();
        Self { spec: ImageSpec { width: image.width() as i32, height: image.height() as i32, ..spec }, raw }
    }

    /// What a frame of a sprite looks like.
    pub(super) fn of_frame(sprite: &Sprite, frame: usize) -> Self {
        let image = if sprite.is_indexed() { sprite.picture(frame) } else { sprite.flatten(frame) };
        Self::of_image(&image, ImageSpec::of_sprite(sprite))
    }

    /// How the app stores it.
    pub(super) fn image(&self, solid: bool) -> mlua::Result<Image> {
        let (width, height) = (self.spec.width as u32, self.spec.height as u32);
        if width.max(height) > MAX_SIZE {
            return Err(error(format!("An image of {width} × {height} pixels is too large for a sprite.")));
        }
        let pixels = self.raw.iter().map(|number| pixel_of(*number, self.spec.mode, self.spec.mask, solid));
        Ok(Image::from_pixels(width, height, pixels.collect()))
    }

    pub(super) fn bounds(&self) -> Bounds {
        Bounds { x: 0, y: 0, width: self.spec.width, height: self.spec.height }
    }

    fn place(&self, x: i32, y: i32) -> Option<usize> {
        let inside = (0..self.spec.width).contains(&x) && (0..self.spec.height).contains(&y);
        inside.then(|| y as usize * self.spec.width as usize + x as usize)
    }

    pub(super) fn get(&self, x: i32, y: i32) -> Option<u32> {
        self.place(x, y).map(|place| self.raw[place])
    }

    pub(super) fn put(&mut self, x: i32, y: i32, number: u32) {
        if let Some(place) = self.place(x, y) {
            self.raw[place] = cut(number, self.spec.mode);
        }
    }

    pub(super) fn fill(&mut self, area: Bounds, number: u32) {
        let area = overlap(self.bounds(), area);
        for y in area.y..area.y + area.height {
            for x in area.x..area.x + area.width {
                self.put(x, y, number);
            }
        }
    }

    /// Another image, of a part of it and what is around, if that is anything.
    pub(super) fn part(&self, area: Bounds) -> mlua::Result<Option<Self>> {
        if area.width < 1 || area.height < 1 {
            return Ok(None);
        }
        let mut part = Self::new(ImageSpec { width: area.width, height: area.height, ..self.spec.clone() })?;
        for y in 0..area.height {
            for x in 0..area.width {
                if let Some(number) = self.get(x.saturating_add(area.x), y.saturating_add(area.y)) {
                    part.put(x, y, number);
                }
            }
        }
        Ok(Some(part))
    }

    /// Whether two pixels look the same. What is transparent has no color.
    fn is_same(&self, a: u32, b: u32) -> bool {
        let clear = |number: u32| match self.spec.mode {
            Mode::Rgb => number >> 24 == 0,
            Mode::Gray => number >> 8 & 0xFF == 0,
            Mode::Indexed | Mode::Tilemap => false,
        };
        a == b || clear(a) && clear(b)
    }

    pub(super) fn is_plain(&self, number: u32) -> bool {
        self.raw.iter().all(|other| self.is_same(*other, number))
    }

    pub(super) fn is_empty(&self) -> bool {
        self.is_plain(if self.spec.mode == Mode::Indexed { self.spec.mask } else { 0 })
    }

    pub(super) fn is_equal(&self, other: &Self) -> bool {
        let shape = |spec: &ImageSpec| (spec.mode, spec.width, spec.height);
        shape(&self.spec) == shape(&other.spec) && std::iter::zip(&self.raw, &other.raw).all(|(a, b)| self.is_same(*a, *b))
    }

    /// The part around all that is something else than `number`.
    pub(super) fn shrunk(&self, number: u32) -> Bounds {
        let width = self.spec.width as usize;
        let mut found: Option<[i32; 4]> = None;
        for (place, _) in self.raw.iter().enumerate().filter(|(_, other)| !self.is_same(**other, number)) {
            let (x, y) = ((place % width) as i32, (place / width) as i32);
            let [left, top, right, bottom] = found.unwrap_or([x, y, x, y]);
            found = Some([left.min(x), top.min(y), right.max(x), bottom.max(y)]);
        }
        found.map_or(Bounds::default(), |[left, top, right, bottom]| Bounds { x: left, y: top, width: right - left + 1, height: bottom - top + 1 })
    }

    pub(super) fn flip(&mut self, how: i64) {
        let (width, height) = (self.spec.width as usize, self.spec.height as usize);
        match how {
            0 => self.raw.chunks_mut(width).for_each(<[u32]>::reverse),
            1 => self.raw = self.raw.rchunks(width).flatten().copied().collect(),
            2 => {
                // Only a square can trade its sides.
                for y in 0..width.min(height) {
                    for x in y + 1..width.min(height) {
                        self.raw.swap(y * width + x, x * width + y);
                    }
                }
            }
            _ => {}
        }
    }

    /// The color of a pixel.
    pub(super) fn color(&self, number: u32, palette: &[Color]) -> Color {
        color_of(number, self.spec.mode, self.spec.mask, palette)
    }

    /// The same image with other kinds of pixels. Tiles can't be made of colors.
    pub(super) fn in_mode(&self, mode: Mode, mask: u32, palette: &[Color]) -> mlua::Result<Self> {
        let spec = ImageSpec { mode, mask, ..self.spec.clone() };
        if mode == self.spec.mode {
            let old = self.spec.mask;
            let same = |number: &u32| if mode == Mode::Indexed && *number == old { mask } else { *number };
            return Ok(Self { spec, raw: self.raw.iter().map(same).collect() });
        }
        if mode == Mode::Tilemap || self.spec.mode == Mode::Tilemap {
            return Err(error("Tiles and pixels can't be turned into each other."));
        }
        let mut known = Closest::default();
        let raw = self.raw.iter().map(|number| known.number_for(self.color(*number, palette), mode, mask, palette));
        Ok(Self { spec, raw: raw.collect() })
    }

    /// All colors as they look.
    pub(super) fn rgba(&self, palette: &[Color]) -> mlua::Result<Image> {
        self.in_mode(Mode::Rgb, 0, palette)?.image(false)
    }

    /// Draws another image with its corner at `x` and `y`.
    pub(super) fn draw(&mut self, other: &Self, (x, y): (i32, i32), how: Drawing, palette: &[Color]) -> mlua::Result<()> {
        let (from, to) = (other.spec.mode, self.spec.mode);
        if (from == Mode::Tilemap) != (to == Mode::Tilemap) {
            return Err(error("Tiles can only be drawn on tilemaps, and pixels on images."));
        }
        let mask = self.spec.mask;
        let mut known = Closest::default();
        let place = Bounds { x, y, width: other.spec.width, height: other.spec.height };
        let area = overlap(self.bounds(), place);
        for at_y in area.y..area.y + area.height {
            for at_x in area.x..area.x + area.width {
                let (Some(number), Some(under)) = (other.get(at_x - x, at_y - y), self.get(at_x, at_y)) else {
                    continue;
                };
                let is_plain_copy = from == to && matches!(how, Drawing::Replace | Drawing::Blend(BlendMode::Normal, 255));
                let is_clear = match from {
                    Mode::Tilemap => number == 0,
                    Mode::Indexed if to == from => number == other.spec.mask,
                    _ => other.color(number, palette)[3] == 0,
                };
                let new = match how {
                    Drawing::Replace if from == to => number,
                    Drawing::Replace => known.number_for(other.color(number, palette), to, mask, palette),
                    Drawing::Blend(..) if is_clear => continue,
                    Drawing::Blend(..) if is_plain_copy && matches!(to, Mode::Indexed | Mode::Tilemap) => number,
                    Drawing::Blend(..) if to == Mode::Tilemap => number,
                    Drawing::Blend(mode, opacity) => {
                        let mut color = other.color(number, palette);
                        if to == Mode::Gray {
                            color = ToGray::Luminance.gray(color);
                        }
                        known.number_for(mode.over(self.color(under, palette), color, opacity), to, mask, palette)
                    }
                };
                self.put(at_x, at_y, new);
            }
        }
        Ok(())
    }

    /// Stretched to another size.
    pub(super) fn resized(&self, width: i32, height: i32, how: Scaling, palette: &[Color]) -> mlua::Result<Self> {
        let spec = Picture::new(ImageSpec { width, height, ..self.spec.clone() })?.spec;
        let too_large = |side: i32| side as u32 > MAX_SIZE;
        if how == Scaling::Nearest || self.spec.mode == Mode::Tilemap || too_large(width) || too_large(height) {
            let from = |to: i32, new: i32, old: i32| (i64::from(to) * i64::from(old) / i64::from(new)) as i32;
            let rows = (0..spec.height).flat_map(|y| (0..spec.width).map(move |x| (x, y)));
            let raw = rows.filter_map(|(x, y)| self.get(from(x, spec.width, self.spec.width), from(y, spec.height, self.spec.height)));
            return Ok(Self { raw: raw.collect(), spec });
        }
        // Palette entries can't be mixed.
        if how == Scaling::Bilinear && self.spec.mode == Mode::Indexed {
            let mixed = self.in_mode(Mode::Rgb, 0, palette)?.resized(width, height, how, palette)?;
            return mixed.in_mode(Mode::Indexed, spec.mask, palette);
        }
        Ok(Self::of_image(&self.image(false)?.resized(width as u32, height as u32, how), spec))
    }

    /// A sprite with only this image.
    pub(super) fn sprite(&self, palette: &[Color]) -> mlua::Result<Sprite> {
        let mode = match self.spec.mode {
            Mode::Rgb => ColorMode::Rgb,
            Mode::Gray => ColorMode::Gray,
            Mode::Indexed => ColorMode::Indexed { transparent: self.spec.mask as u8 },
            Mode::Tilemap => return Err(error("There are no tiles for this image.")),
        };
        let mut sprite = Sprite::from_picture(self.image(false)?, mode, palette).with_whole_cels();
        sprite.set_color_profile(self.spec.profile.clone());
        Ok(sprite)
    }
}

/// What a pixel looks like. Tiles have no color.
pub(super) fn color_of(number: u32, mode: Mode, mask: u32, palette: &[Color]) -> Color {
    match mode {
        Mode::Rgb => number.to_le_bytes(),
        Mode::Gray => {
            let [gray, alpha, ..] = number.to_le_bytes();
            [gray, gray, gray, alpha]
        }
        Mode::Indexed if number == mask => TRANSPARENT,
        Mode::Indexed => palette.get(number as usize).copied().unwrap_or([0, 0, 0, 255]),
        Mode::Tilemap => TRANSPARENT,
    }
}

/// Remembers the entry of the last color, as neighbors are often alike.
#[derive(Default)]
struct Closest(Option<(Color, u32)>);

impl Closest {
    fn number_for(&mut self, color: Color, mode: Mode, mask: u32, palette: &[Color]) -> u32 {
        match mode {
            Mode::Rgb => rgba_number(color),
            Mode::Gray => {
                let [gray, .., alpha] = ToGray::Luminance.gray(color);
                gray_number(gray, alpha)
            }
            Mode::Indexed if color[3] == 0 => mask,
            Mode::Indexed => match self.0 {
                Some((known, number)) if known == color => number,
                _ => {
                    let number = Sprite::entry_like(palette, color).map_or(mask, |entry| entry as u32);
                    self.0 = Some((color, number));
                    number
                }
            },
            Mode::Tilemap => 0,
        }
    }
}

/// What two rectangles share, also if they reach very far.
pub(super) fn overlap(a: Bounds, b: Bounds) -> Bounds {
    let ends = |start: i32, length: i32| (i64::from(start), i64::from(start) + i64::from(length));
    let shared = |(a, a_end): (i64, i64), (b, b_end): (i64, i64)| (a.max(b), a_end.min(b_end));
    let (x, right) = shared(ends(a.x, a.width), ends(b.x, b.width));
    let (y, bottom) = shared(ends(a.y, a.height), ends(b.y, b.height));
    if right <= x || bottom <= y {
        return Bounds::default();
    }
    Bounds { x: x as i32, y: y as i32, width: (right - x) as i32, height: (bottom - y) as i32 }
}
