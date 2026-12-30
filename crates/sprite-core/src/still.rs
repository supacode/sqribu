//! Single frames as image files, in any format that can be written.

use std::{collections::HashSet, fmt, sync::Arc};

use crate::{Image, ImageError, ImageFormat, PixelShape, Sprite, WriteOptions, scaling::nearest, sheet::{Named, named}};

/// Largest width or height.
const MAX_SIDE: u64 = 16_384;
const MAX_PIXELS: u64 = 1 << 26;
/// What file names had better not end with.
const NO_END: [char; 2] = ['.', ' '];

/// How large an image gets, compared to the sprite.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StillScale {
    Times(u32),
    /// Only one of so many pixels in each direction.
    Part(u32),
}

impl Default for StillScale {
    fn default() -> Self {
        Self::Times(1)
    }
}

impl fmt::Display for StillScale {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Times(1) => f.write_str(t!("core.still.same_size")),
            Self::Times(times) => write!(f, "{times} ×"),
            Self::Part(part) => write!(f, "1/{part}"),
        }
    }
}

impl StillScale {
    /// The size that something gets, or `None` if that is too large.
    pub fn size(self, (width, height): (u32, u32)) -> Option<(u32, u32)> {
        let side = |side: u32| match self {
            Self::Times(times) => u64::from(side) * u64::from(times.max(1)),
            Self::Part(part) => u64::from((side / part.max(1)).max(1)),
        };
        let (width, height) = (side(width), side(height));
        let fits = width.max(height) <= MAX_SIDE && width * height <= MAX_PIXELS;
        fits.then_some((width as u32, height as u32))
    }

    /// The same with pixels of some shape, that become square ones.
    pub(crate) fn shaped_size(self, (width, height): (u32, u32), shape: PixelShape) -> Option<(u32, u32)> {
        let (across, down) = shape.size();
        self.size((width * across, height * down))
    }

    /// Without any new colors. The image has pixels of the given shape, and gets
    /// square ones.
    fn apply(self, image: Image, shape: PixelShape) -> Result<Image, ImageError> {
        let size = self.shaped_size((image.width(), image.height()), shape).ok_or_else(too_large)?;
        if size == (image.width(), image.height()) {
            return Ok(image);
        }
        Ok(nearest(&image, size.0, size.1))
    }
}

pub(crate) fn too_large() -> ImageError {
    ImageError::Other(t!("core.still.the_image_gets_too_large").into())
}

/// Which frames become images.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum StillFrames {
    #[default]
    All,
    Tag(usize),
    Range { from: usize, to: usize },
}

impl StillFrames {
    /// The first and the last one.
    pub fn range(self, sprite: &Sprite) -> (usize, usize) {
        match self {
            Self::All => sprite.frame_range(None),
            Self::Tag(tag) => sprite.frame_range(Some(tag)),
            Self::Range { from, to } => {
                let last = sprite.frames.len() - 1;
                (from.min(last), to.clamp(from.min(last), last))
            }
        }
    }

    /// Where `{frame}` counts from. Parts of an animation keep their numbers,
    /// except for tags.
    fn start(self, sprite: &Sprite) -> usize {
        match self {
            Self::Tag(_) => self.range(sprite).0,
            Self::All | Self::Range { .. } => 0,
        }
    }

    /// What the images are called unless told otherwise: with numbers from 1 that
    /// all have the same length.
    pub fn usual_names(self, sprite: &Sprite) -> String {
        let highest = self.range(sprite).1 - self.start(sprite) + 1;
        let digits = highest.to_string().len();
        let tag = if matches!(self, Self::Tag(_)) { "_{tag}" } else { "" };
        format!("{{title}}{tag}_{{frame{:0digits$}}}", 1)
    }

    /// The file name of each image, by a pattern with marks. `title` is that of
    /// the sprite. Characters that files can't have are replaced.
    pub fn names(
        self,
        sprite: &Sprite,
        layer: Option<usize>,
        pattern: &str,
        title: &str,
        format: ImageFormat,
    ) -> Result<Vec<String>, StillNameError> {
        let extension = format.extensions()[0];
        let file = format!("{title}.{extension}");
        let (from, to) = self.range(sprite);
        let start = self.start(sprite);
        let tag = if let Self::Tag(tag) = self { Some(tag) } else { None };
        let mut taken = HashSet::new();
        let names = (from..=to).map(|frame| {
            let name = named(sprite, pattern, &file, Named { layer, tag, frame, number: frame - start });
            let name = safe(&name);
            let ending = format!(".{extension}");
            let name = name.trim_end_matches(NO_END);
            let name = name.strip_suffix(&ending).unwrap_or(name).trim_end_matches(NO_END);
            if name.is_empty() {
                return Err(StillNameError::Empty);
            }
            let name = format!("{name}{ending}");
            // Many systems take these for the same.
            if !taken.insert(name.to_lowercase()) {
                return Err(StillNameError::Twice(name));
            }
            Ok(name)
        });
        names.collect()
    }
}

/// Without what separates folders or is not allowed on some system.
fn safe(name: &str) -> String {
    let forbidden = |c: char| c.is_control() || "/\\:*?\"<>|".contains(c);
    name.trim().chars().map(|c| if forbidden(c) { '-' } else { c }).collect()
}

/// Why images can't be called like that.
#[derive(Debug, PartialEq, Eq)]
pub enum StillNameError {
    Empty,
    /// This one would come more than once.
    Twice(String),
}

impl fmt::Display for StillNameError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Empty => f.write_str(t!("core.still.some_images_have_no_name")),
            Self::Twice(name) => {
                write!(f, "{}", t!("core.still.several_images_would_be_called_name_put", name = name))
            }
        }
    }
}

impl std::error::Error for StillNameError {}

/// The frames of a sprite, ready to become images.
pub struct Stills {
    /// Only what is exported.
    sprite: Sprite,
    /// The same without tilemaps, if its palette can be kept.
    plain: Option<Sprite>,
    shape: PixelShape,
    options: WriteOptions,
}

/// The contents of an image file.
pub struct StillFile {
    pub bytes: Vec<u8>,
    /// Whether the sprite has a palette, but the file could not get it. It looks
    /// the same without.
    pub lost_palette: bool,
}

impl Stills {
    /// `layer` is a single layer or group, instead of everything visible.
    /// Pixels of that shape become several square ones.
    pub fn new(sprite: &Sprite, layer: Option<usize>, shape: PixelShape) -> Self {
        let sprite = layer.map_or_else(|| sprite.clone(), |layer| sprite.layer_shown_alone(layer));
        let plain = sprite.is_indexed().then(|| sprite.without_tilemaps());
        Self { sprite, plain, shape, options: WriteOptions::default() }
    }

    /// With other choices for what the formats leave open.
    pub fn with(self, options: WriteOptions) -> Self {
        Self { options, ..self }
    }

    /// What a frame looks like.
    pub fn picture(&self, frame: usize, scale: StillScale) -> Result<Image, ImageError> {
        scale.shaped_size((self.sprite.width, self.sprite.height), self.shape).ok_or_else(too_large)?;
        scale.apply(self.sprite.flatten(frame), self.shape)
    }

    /// The same, with the background that some formats need.
    pub fn look(&self, frame: usize, scale: StillScale, format: ImageFormat) -> Result<Image, ImageError> {
        let picture = self.picture(frame, scale)?;
        format.check_size(picture.width(), picture.height())?;
        Ok(if format.needs_background() { picture.on_background(self.options.background) } else { picture })
    }

    /// Keeps the palette if the format can, and if all colors are in there.
    pub fn file(&self, frame: usize, scale: StillScale, format: ImageFormat) -> Result<StillFile, ImageError> {
        let picture = self.picture(frame, scale)?;
        let indexed = self.indexed(frame, scale, &picture)?.filter(|sprite| format.keeps_palette(sprite));
        let lost_palette = self.plain.is_some() && indexed.is_none();
        let colors = if self.sprite.is_gray() { Sprite::from_grays } else { Sprite::from_image };
        let mut sprite = indexed.unwrap_or_else(|| colors(picture));
        sprite.color_profile = self.sprite.color_profile.clone();
        Ok(StillFile { bytes: format.export(&sprite, &self.options)?, lost_palette })
    }

    /// Whether [`Self::file`] has to leave out the palette.
    pub fn loses_palette(&self, frame: usize, scale: StillScale, format: ImageFormat) -> bool {
        self.plain.is_some()
            && self.picture(frame, scale).is_ok_and(|picture| {
                let indexed = self.indexed(frame, scale, &picture);
                !indexed.is_ok_and(|sprite| sprite.is_some_and(|sprite| format.keeps_palette(&sprite)))
            })
    }

    /// A frame with palette entries, unless layers mix to other colors.
    fn indexed(&self, frame: usize, scale: StillScale, picture: &Image) -> Result<Option<Sprite>, ImageError> {
        let Some(plain) = &self.plain else {
            return Ok(None);
        };
        let numbers = scale.apply(plain.merged(frame, &plain.shown_layers()).without_outside(), self.shape)?;
        let mut pixels = std::iter::zip(numbers.pixels(), picture.pixels());
        let palette = plain.shared_palette_of(frame);
        if !pixels.all(|(number, color)| plain.resolve_in(palette, *number) == *color) {
            return Ok(None);
        }
        let mut sprite = Sprite::from_image(numbers);
        sprite.color_mode = plain.color_mode;
        sprite.palette = Arc::clone(palette);
        Ok(Some(sprite))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Color, ColorMode, Document, decode_image};

    const RED: Color = [255, 0, 0, 255];
    const BLUE: Color = [0, 0, 255, 255];

    const WRITTEN: [ImageFormat; 4] = [ImageFormat::Png, ImageFormat::Bmp, ImageFormat::Tga, ImageFormat::Qoi];

    fn opened(file: &StillFile, format: ImageFormat) -> Sprite {
        decode_image(&file.bytes, format.extensions()[0]).unwrap().1.sprite
    }

    /// Red, blue, and nothing in the last pixel.
    fn small() -> Sprite {
        Sprite::from_image(Image::from_pixels(3, 1, vec![RED, BLUE, [0; 4]]))
    }

    #[test]
    fn sizes() {
        let size = |scale: StillScale| scale.size((10, 3));
        assert_eq!(size(StillScale::Times(3)), Some((30, 9)));
        assert_eq!(size(StillScale::Part(4)), Some((2, 1)));
        assert_eq!(size(StillScale::Times(0)), Some((10, 3)));
        assert_eq!(size(StillScale::Part(0)), Some((10, 3)));
        assert_eq!(size(StillScale::Times(u32::MAX)), None);
        assert_eq!(StillScale::Times(20).size((4096, 4096)), None);
        // A long strip is fine, but not one that nothing can show.
        assert!(StillScale::Times(16).size((1024, 1)).is_some());
        assert!(StillScale::Times(17).size((1024, 1)).is_none());
        let huge = Stills::new(&Sprite::new(4096, 4096), None, PixelShape::Square);
        assert_eq!(huge.file(0, StillScale::Times(20), ImageFormat::Png).err(), Some(too_large()));
    }

    #[test]
    fn all_formats_and_sizes_look_the_same() {
        let mut indexed = Document::from_sprite(small());
        indexed.convert_to_indexed();
        for sprite in [&small(), indexed.sprite()] {
            let stills = Stills::new(sprite, None, PixelShape::Square);
            for format in WRITTEN {
                for scale in [StillScale::Times(1), StillScale::Times(3), StillScale::Part(3)] {
                    let file = stills.file(0, scale, format).unwrap();
                    let picture = stills.picture(0, scale).unwrap();
                    assert_eq!(opened(&file, format).flatten(0), picture, "{format:?} {scale}");
                    assert_eq!(file.lost_palette, stills.loses_palette(0, scale, format));
                }
            }
        }
        let stills = Stills::new(&small(), None, PixelShape::Square);
        let picture = stills.picture(0, StillScale::Times(2)).unwrap();
        assert_eq!(picture.pixels()[..6], [RED, RED, BLUE, BLUE, [0; 4], [0; 4]]);
        assert_eq!(picture.pixels()[..6], picture.pixels()[6..]);
        assert_eq!(stills.picture(0, StillScale::Part(3)).unwrap().pixels(), [BLUE]);
        assert!(stills.file(0, StillScale::Times(1), ImageFormat::Gif).is_err());
    }

    #[test]
    fn jpeg_has_a_background() {
        let mut doc = Document::from_sprite(small());
        doc.convert_to_indexed();
        for sprite in [&small(), doc.sprite()] {
            let stills = Stills::new(sprite, None, PixelShape::Square);
            let stills = stills.with(WriteOptions { background: [0, 255, 0, 0], quality: 100, ..Default::default() });
            for (scale, size) in [(StillScale::Times(9), (27, 9)), (StillScale::Part(3), (1, 1))] {
                let file = stills.file(0, scale, ImageFormat::Jpeg).unwrap();
                assert_eq!(file.lost_palette, sprite.is_indexed());
                let image = opened(&file, ImageFormat::Jpeg).flatten(0);
                assert_eq!((image.width(), image.height()), size);
            }
            let image = opened(&stills.file(0, StillScale::Times(8), ImageFormat::Jpeg).unwrap(), ImageFormat::Jpeg).flatten(0);
            for (x, color) in [(3, RED), (11, BLUE), (20, [0, 255, 0, 255])] {
                let found = image.get(x, 4).unwrap();
                assert!(std::iter::zip(found, color).all(|(a, b)| a.abs_diff(b) < 4), "{found:?} {color:?}");
            }
        }
    }

    #[test]
    fn pixels_of_another_shape() {
        let stills = |shape| Stills::new(&small(), None, shape);
        let size = |shape, scale| {
            let picture = stills(shape).picture(0, scale).unwrap();
            (picture.width(), picture.height())
        };
        let wide = stills(PixelShape::Wide).picture(0, StillScale::Times(1)).unwrap();
        assert_eq!(wide.pixels(), [RED, RED, BLUE, BLUE, [0; 4], [0; 4]]);
        assert_eq!(size(PixelShape::Wide, StillScale::Times(3)), (18, 3));
        assert_eq!(size(PixelShape::Wide, StillScale::Part(2)), (3, 1));
        assert_eq!(size(PixelShape::High, StillScale::Times(1)), (3, 2));
        let huge = Stills::new(&Sprite::new(4096, 4096), None, PixelShape::High);
        assert!(huge.picture(0, StillScale::Times(2)).is_err());
    }

    #[test]
    fn palettes_are_kept_where_that_works() {
        let mut doc = Document::from_sprite(small());
        doc.convert_to_indexed();
        let mut sprite = doc.sprite().clone();
        let lost = |sprite: &Sprite| {
            let stills = Stills::new(sprite, None, PixelShape::Square);
            WRITTEN.map(|format| stills.file(0, StillScale::Times(2), format).unwrap().lost_palette)
        };
        // BMP has none with transparency, and QOI none at all.
        assert_eq!(lost(&sprite), [false, true, false, true]);
        let file = Stills::new(&sprite, None, PixelShape::Square).file(0, StillScale::Times(2), ImageFormat::Png).unwrap();
        let back = opened(&file, ImageFormat::Png);
        assert!(matches!(back.color_mode(), ColorMode::Indexed { .. }));
        assert_eq!(back.palette()[..sprite.palette().len()], *sprite.palette());

        // Mixed colors are not in the palette.
        sprite.layers[0].opacity = 100;
        assert_eq!(lost(&sprite), [true; 4]);
        assert_eq!(lost(&small()), [false; 4]);
    }

    #[test]
    fn names_of_a_series() {
        let mut sprite = Sprite::new(1, 1);
        sprite.frames = vec![Default::default(); 12];
        sprite.tags = vec![crate::Tag {
            name: "run/up".into(),
            from: 2,
            to: 4,
            direction: crate::Direction::Forward,
            repeat: 0,
            color: RED,
            text: String::new(),
            properties: crate::Properties::new(),
            extensions: Default::default(),
            key: Default::default(),
        }];
        let names = |frames: StillFrames, pattern: &str| {
            frames.names(&sprite, Some(0), pattern, "he.ro", ImageFormat::Tga)
        };
        let usual = |frames: StillFrames| names(frames, &frames.usual_names(&sprite)).unwrap();
        let all = usual(StillFrames::All);
        assert_eq!((all.len(), all[0].as_str(), all[11].as_str()), (12, "he.ro_01.tga", "he.ro_12.tga"));
        // Tags start over, ranges do not.
        assert_eq!(usual(StillFrames::Tag(0)), ["he.ro_run-up_1.tga", "he.ro_run-up_2.tga", "he.ro_run-up_3.tga"]);
        let range = StillFrames::Range { from: 8, to: 9 };
        assert_eq!(usual(range), ["he.ro_09.tga", "he.ro_10.tga"]);
        assert_eq!(StillFrames::Range { from: 11, to: 40 }.range(&sprite), (11, 11));
        assert_eq!(StillFrames::Range { from: 40, to: 3 }.range(&sprite), (11, 11));

        let one = |pattern: &str| names(StillFrames::Range { from: 3, to: 3 }, pattern);
        assert_eq!(one("../{layer}:{tagframe1}.tga"), Ok(vec!["..-Layer 1-2.tga".into()]));
        assert_eq!(one(" {name} . "), Ok(vec!["he.ro.tga".into()]));
        assert_eq!(one("{group}"), Err(StillNameError::Empty));
        assert_eq!(one(".."), Err(StillNameError::Empty));
        assert_eq!(names(range, "{title}"), Err(StillNameError::Twice("he.ro.tga".into())));
        assert!(names(range, "{frame}{unknown}").is_ok());
    }

    #[test]
    fn a_layer_on_its_own() {
        let mut doc = Document::from_sprite(small());
        doc.add_layer();
        let sprite = doc.sprite();
        let size = StillScale::default();
        assert!(Stills::new(sprite, Some(1), PixelShape::Square).picture(0, size).unwrap().is_blank());
        assert_eq!(Stills::new(sprite, Some(0), PixelShape::Square).picture(0, size), Stills::new(sprite, None, PixelShape::Square).picture(0, size));
    }
}
