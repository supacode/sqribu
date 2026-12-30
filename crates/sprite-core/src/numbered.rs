//! Images with numbers in their names that make up an animation.

use std::{collections::BTreeMap, sync::Arc};

use crate::{Bounds, ColorProfile, Frame, Image, ImportError, MAX_FRAMES, Sprite, TRANSPARENT, cels::Cels, importing::check_frames};

/// Most digits of a number. Longer ones mean something else.
const MOST_DIGITS: usize = 9;

/// A file name such as `walk_01.png` in its parts.
struct Name<'a> {
    before: &'a str,
    digits: &'a str,
    extension: &'a str,
}

impl<'a> Name<'a> {
    fn new(name: &'a str) -> Option<Self> {
        let (title, extension) = name.rsplit_once('.')?;
        let before = title.trim_end_matches(|c: char| c.is_ascii_digit());
        let digits = &title[before.len()..];
        (1..=MOST_DIGITS).contains(&digits.len()).then_some(Self { before, digits, extension })
    }

    fn number(&self) -> u32 {
        self.digits.parse().unwrap_or(0)
    }

    /// Whether the number of another name is written in the same way: with
    /// zeros up to the same length, or without any.
    fn counts_like(&self, other: &Self) -> bool {
        let padded = |name: &Self| name.digits.len() > 1 && name.digits.starts_with('0');
        let same_length = self.digits.len() == other.digits.len();
        same_length || !(padded(self) || padded(other))
    }
}

/// The names that go on from `name` without a gap, down and up, with itself. They
/// only differ in the number at the end, which comes along. Empty if there is none.
pub fn numbered_series<'a>(name: &str, others: impl IntoIterator<Item = &'a str>) -> Vec<(u32, String)> {
    let Some(own) = Name::new(name) else {
        return Vec::new();
    };
    let mut known: BTreeMap<u32, &str> = BTreeMap::new();
    for other in others {
        let Some(parts) = Name::new(other) else {
            continue;
        };
        let same = parts.before == own.before && parts.extension.eq_ignore_ascii_case(own.extension);
        if same && parts.counts_like(&own) {
            // Of several with the same number, the one that is most alike.
            let alike = parts.digits.len() == own.digits.len() && parts.extension == own.extension;
            let place = known.entry(parts.number()).or_insert(other);
            if alike {
                *place = other;
            }
        }
    }
    known.insert(own.number(), name);
    let below = (0..own.number()).rev().map_while(|number| known.get_key_value(&number));
    let mut below: Vec<_> = below.take(MAX_FRAMES).collect();
    below.reverse();
    let above = (own.number()..).map_while(|number| known.get_key_value(&number));
    below.into_iter().chain(above).take(MAX_FRAMES).map(|(number, name)| (*number, (*name).to_owned())).collect()
}

/// What the names of a series have in common, for a name of all of them.
pub fn series_title(name: &str) -> String {
    let before = Name::new(name).map_or(name, |name| name.before);
    let title = before.trim_end_matches(|c: char| c.is_whitespace() || "_-.([#".contains(c));
    if title.is_empty() { t!("core.numbered.animation").to_owned() } else { title.to_owned() }
}

/// Opened images that follow each other in an animation.
#[derive(Default)]
pub struct ImageSeries {
    images: Vec<Sprite>,
    /// As wide as the widest and as high as the highest one.
    size: (u32, u32),
    frames: usize,
}

impl ImageSeries {
    /// Adds an image with all of its frames, unless that gets too large.
    pub fn add(&mut self, image: Sprite) -> Result<(), ImportError> {
        let size = (self.size.0.max(image.width), self.size.1.max(image.height));
        let frames = self.frames + image.frames.len();
        check_frames(frames as u64, size)?;
        (self.size, self.frames) = (size, frames);
        self.images.push(image);
        Ok(())
    }

    /// All of them start in the corner of the canvas. They keep their palettes if
    /// all have one, and the same entry means transparent. `None` if there are no images.
    pub fn sprite(&self, duration_ms: u16) -> Option<Sprite> {
        Some(joined(self.images.first()?, &self.images, self.size, duration_ms))
    }
}

fn joined(first: &Sprite, images: &[Sprite], (width, height): (u32, u32), duration_ms: u16) -> Sprite {
    let alike = |image: &Sprite| image.color_mode == first.color_mode;
    let alike = images.iter().all(alike);
    let same_profile = images.iter().all(|image| image.color_profile == first.color_profile);
    if !same_profile || first.color_profile.is_for_grays() && !alike {
        let images: Vec<Sprite> = images.iter().map(|image| image.in_srgb().into_owned()).collect();
        // Not every one can be converted.
        let images: Vec<Sprite> =
            images.into_iter().map(|image| Sprite { color_profile: ColorProfile::Srgb, ..image }).collect();
        return joined(&images[0], &images, (width, height), duration_ms);
    }
    let keeps_palette = first.is_indexed() && alike;
    let whole = Bounds { x: 0, y: 0, width: width as i32, height: height as i32 };
    let mut cels = Vec::new();
    for image in images {
        for frame in 0..image.frames.len() {
            let picture = if keeps_palette { image.merged_picture(frame) } else { image.flatten(frame) };
            let picture = if (picture.width(), picture.height()) == (width, height) {
                picture
            } else {
                Image::from_fn(whole, |x, y| picture.get(x, y).unwrap_or(TRANSPARENT))
            };
            cels.push(Arc::new(picture));
        }
    }
    let mut sprite = Sprite::new(width, height);
    sprite.frames = vec![Frame { duration_ms, ..Frame::default() }; cels.len()];
    sprite.layers[0].cels = Cels::of(cels);
    if keeps_palette {
        sprite.color_mode = first.color_mode;
        let frames = images.iter().flat_map(|image| (0..image.frames.len()).map(|frame| image.shared_palette_of(frame)));
        sprite.set_palettes(&frames.map(|palette| (Arc::clone(palette), Default::default())).collect::<Vec<_>>());
    } else if first.is_gray() && alike {
        (sprite.color_mode, sprite.palette) = (first.color_mode, Arc::clone(&first.palette));
    }
    sprite.color_profile = first.color_profile.clone();
    sprite
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Color, Document};

    fn only_names(series: Vec<(u32, String)>) -> Vec<String> {
        series.into_iter().map(|(_, name)| name).collect()
    }

    fn sprite_of_images(images: &[Sprite], duration_ms: u16) -> Result<Sprite, ImportError> {
        let mut series = ImageSeries::default();
        images.iter().try_for_each(|image| series.add(image.clone()))?;
        Ok(series.sprite(duration_ms).unwrap())
    }

    #[test]
    fn series_without_gaps() {
        let names = [
            "walk_01.png", "walk_02.png", "walk_03.PNG", "walk_05.png", "walk_3.png", "run_02.png", "walk_04.gif",
            "walk.png", "walk_02 copy.png", "walk_002.png",
        ];
        let series = |name: &str| only_names(numbered_series(name, names));
        assert_eq!(series("walk_02.png"), ["walk_01.png", "walk_02.png", "walk_03.PNG"]);
        assert_eq!(series("walk_05.png"), ["walk_05.png"]);
        assert!(series("walk.png").is_empty() && series("walk").is_empty());
        // Numbers without zeros get longer on the way.
        let names = ["8.png", "9.png", "10.png", "11.png", "012.png"];
        assert_eq!(only_names(numbered_series("10.png", names)), ["8.png", "9.png", "10.png", "11.png"]);
        let names = ["a08.png", "a09.png", "a10.png"];
        assert_eq!(only_names(numbered_series("a10.png", names)), names);
        assert!(numbered_series("20260101120000.png", ["20260101120001.png"]).is_empty());
        assert_eq!(numbered_series("a999999999.png", []), [(999_999_999, "a999999999.png".to_owned())]);
    }

    #[test]
    fn titles() {
        let titles = ["walk_01.png", "walk (1.png", "01.png", "hero-run-7.png", "a.png"].map(series_title);
        assert_eq!(titles, ["walk", "walk", "Animation", "hero-run", "a.png"]);
    }

    fn image(width: u32, height: u32, color: Color) -> Sprite {
        Sprite::from_image(Image::from_pixels(width, height, vec![color; (width * height) as usize]))
    }

    #[test]
    fn images_of_different_sizes() {
        let (a, b) = (image(2, 3, [1, 1, 1, 255]), image(4, 1, [2, 2, 2, 90]));
        let sprite = sprite_of_images(&[a.clone(), b, a.clone()], 40).unwrap();
        assert_eq!((sprite.width(), sprite.height(), sprite.frames().len()), (4, 3, 3));
        assert!(sprite.frames().iter().all(|frame| frame.duration_ms == 40));
        let picture = sprite.flatten(1);
        assert_eq!((picture.get(3, 0), picture.get(0, 1)), (Some([2, 2, 2, 90]), Some(TRANSPARENT)));
        assert!(ImageSeries::default().sprite(40).is_none());
        // Small files can make a huge canvas.
        let (wide, high) = (image(4096, 1, [1; 4]), image(1, 4096, [1; 4]));
        let many = [vec![wide], vec![high; 9]].concat();
        assert_eq!(sprite_of_images(&many, 40), Err(ImportError::TooLarge));
    }

    #[test]
    fn palettes_are_kept() {
        let indexed = |color| {
            let mut doc = Document::from_sprite(image(2, 2, color));
            doc.convert_to_indexed();
            doc.sprite().clone()
        };
        let (a, b) = (indexed([9, 8, 7, 255]), indexed([9, 8, 7, 255]));
        let sprite = sprite_of_images(&[a.clone(), b], 100).unwrap();
        assert!(sprite.is_indexed());
        assert_eq!((sprite.palette(), sprite.flatten(1)), (a.palette(), a.flatten(0)));
        let other = indexed([50, 60, 70, 255]);
        let sprite = sprite_of_images(&[a, other.clone()], 100).unwrap();
        assert_eq!((sprite.palette_of(1), sprite.has_several_palettes()), (other.palette(), true));
        assert_eq!(sprite.flatten(1), other.flatten(0));
        // They can't agree on what is transparent.
        let mut doc = Document::from_sprite(other.clone());
        doc.set_palette(&[[1, 1, 1, 255], TRANSPARENT, [50, 60, 70, 255]], false);
        let sprite = sprite_of_images(&[sprite.clone(), doc.sprite().clone()], 100).unwrap();
        assert!(!sprite.is_indexed());
        assert_eq!(sprite.flatten(2), other.flatten(0));
    }
}
