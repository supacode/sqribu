//! Converting colors from one profile to another, so that they look the same with
//! other numbers.

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::{Arc, LazyLock};

use moxcms::{
    ColorProfile as Icc, DataColorSpace, Layout, LocalizableString, ParsingOptions, ProfileText, ToneReprCurve,
    TransformExecutor, TransformOptions, curve_from_gamma,
};

use crate::{
    Color, ColorMode, ColorProfile, IccProfile, Image, ProfileError, Region, Sprite, TRANSPARENT,
    color_profile::Kind,
};

/// Larger profiles are kept, but not used. Real ones take a few megabytes at most.
const LARGEST: usize = 1 << 24;
/// Most numbers in a table of a profile.
const LARGEST_TABLE: usize = 1 << 22;

/// Pixels to convert at once.
const BATCH: usize = 1 << 12;

/// Going from one profile to another. It never changes the opacity.
#[derive(Clone)]
pub struct ProfileConversion(How);

#[derive(Clone)]
enum How {
    Colors(Arc<dyn TransformExecutor<u8> + Send + Sync>),
    /// What each gray becomes.
    Grays(Arc<[u8; 256]>),
}

/// The profiles come from anywhere. If something about one is unexpected enough to
/// stop the program, then it is just not usable.
fn guarded<T>(work: impl FnOnce() -> Option<T>) -> Option<T> {
    catch_unwind(AssertUnwindSafe(work)).ok().flatten()
}

fn text(text: &str) -> Option<ProfileText> {
    Some(ProfileText::Localizable(vec![LocalizableString::new("en".into(), "US".into(), text.into())]))
}

fn with_curve(profile: &mut Icc, curve: &ToneReprCurve) {
    for channel in [&mut profile.red_trc, &mut profile.green_trc, &mut profile.blue_trc] {
        *channel = Some(curve.clone());
    }
    // It would say something else.
    profile.cicp = None;
}

/// The contents of a file for a profile that was made here. They are always the
/// same ones.
fn to_file(mut profile: Icc, name: &str) -> Option<IccProfile> {
    profile.description = text(name);
    // The colors are given for this white already, whatever white they had.
    profile.media_white_point = Some(moxcms::Xyzd::new(0.9642, 1.0, 0.8249));
    let mut bytes = profile.encode().ok()?;
    // The usual rounding of the same white.
    bytes.get_mut(68..80)?.copy_from_slice(&[0, 0, 0xF6, 0xD6, 0, 1, 0, 0, 0, 0, 0xD3, 0x2D]);
    // Some programs only take whole groups of four bytes.
    bytes.resize(bytes.len().next_multiple_of(4), 0);
    let size = u32::try_from(bytes.len()).ok()?;
    bytes.get_mut(..4)?.copy_from_slice(&size.to_be_bytes());
    // The first day of 2026, instead of today.
    bytes.get_mut(24..36)?.copy_from_slice(&[0x07, 0xEA, 0, 1, 0, 1, 0, 0, 0, 0, 0, 0]);
    Some(IccProfile::new(bytes))
}

impl ColorProfile {
    /// Makes sense of it. The name is for what can go wrong.
    fn read(&self, for_grays: bool) -> Result<Icc, ProfileError> {
        let unusable = || ProfileError::Unusable(self.name());
        match self {
            Self::None | Self::Srgb => Ok(Icc::new_srgb()),
            Self::Gamma(gamma) => {
                let gamma = *gamma as f32 / 65536.0;
                // Others make no sense, and would leave next to nothing of the colors.
                if !(0.1..=10.0).contains(&gamma) {
                    return Err(unusable());
                }
                let mut profile = Icc::new_srgb();
                with_curve(&mut profile, &curve_from_gamma(gamma));
                Ok(profile)
            }
            Self::Icc(profile) => {
                match profile.kind() {
                    Kind::Rgb => {}
                    Kind::Gray if for_grays => {}
                    Kind::Gray => return Err(ProfileError::OnlyGrays(self.name())),
                    Kind::Other if profile.bytes().len() < 128 => return Err(unusable()),
                    Kind::Other => return Err(ProfileError::OtherColors(self.name())),
                }
                let options = ParsingOptions {
                    max_profile_size: LARGEST,
                    max_allowed_clut_size: LARGEST_TABLE,
                    ..ParsingOptions::default()
                };
                guarded(|| Icc::new_from_slice_with_options(profile.bytes(), options).ok()).ok_or_else(unusable)
            }
        }
    }

    /// Whether colors with it can be converted, or why not.
    pub fn check(&self, for_grays: bool) -> Result<(), ProfileError> {
        let to = if *self == Self::Srgb { Self::Gamma(65536) } else { Self::Srgb };
        ProfileConversion::new(self, &to, for_grays)?;
        ProfileConversion::new(&to, self, for_grays).map(|_| ())
    }

    /// The well-known ones besides sRGB.
    pub fn well_known() -> Vec<Self> {
        static KNOWN: LazyLock<Vec<ColorProfile>> = LazyLock::new(ColorProfile::make_well_known);
        KNOWN.clone()
    }

    fn make_well_known() -> Vec<Self> {
        let known = [
            (Icc::new_display_p3(), "Display P3"),
            (Icc::new_adobe_rgb(), "Adobe RGB (1998)"),
            (Icc::new_pro_photo_rgb(), "ProPhoto RGB"),
        ];
        let known = known.into_iter().filter_map(|(mut profile, name)| {
            profile.cicp = None;
            to_file(profile, name)
        });
        known.map(Self::Icc).collect()
    }

    /// The same as a profile for a file, if it is not just sRGB.
    pub(crate) fn as_icc(&self) -> Option<IccProfile> {
        match self {
            Self::None | Self::Srgb => None,
            Self::Gamma(_) => to_file(self.read(false).ok()?, &self.name()),
            Self::Icc(profile) => Some(profile.clone()),
        }
    }

    /// One of other primary colors, given as x and y like the white, with a gamma or
    /// else the curve of sRGB.
    pub(crate) fn of_primaries(white: [f32; 2], primaries: [[f32; 2]; 3], gamma: Option<i32>) -> Option<Self> {
        guarded(|| {
            let mut profile = Icc::new_srgb();
            let point = |[x, y]: [f32; 2]| (x > 0.0 && y > 0.001 && x + y <= 1.001).then_some((x, y));
            let [red, green, blue] = primaries.map(point);
            let (red, green, blue, white) = (red?, green?, blue?, point(white)?);
            let primaries = moxcms::ColorPrimaries {
                red: moxcms::Chromaticity::new(red.0, red.1),
                green: moxcms::Chromaticity::new(green.0, green.1),
                blue: moxcms::Chromaticity::new(blue.0, blue.1),
            };
            let white = moxcms::XyY::new(white.0.into(), white.1.into(), 1.0);
            profile.update_rgb_colorimetry(white, primaries);
            profile.cicp = None;
            let colorants = [profile.red_colorant, profile.green_colorant, profile.blue_colorant];
            if !colorants.iter().all(|color| [color.x, color.y, color.z].iter().all(|part| part.is_finite())) {
                return None;
            }
            if let Some(gamma) = gamma {
                with_curve(&mut profile, &curve_from_gamma(gamma as f32 / 65536.0));
            }
            let profile = Self::Icc(to_file(profile, "Colors of a PNG file")?);
            profile.check(false).is_ok().then_some(profile)
        })
    }
}

impl ProfileConversion {
    /// `None` if there is nothing to change: the two are the same, or as good as
    /// that, or one of them is [`ColorProfile::None`].
    pub fn new(from: &ColorProfile, to: &ColorProfile, for_grays: bool) -> Result<Option<Self>, ProfileError> {
        if from == to || *from == ColorProfile::None || *to == ColorProfile::None {
            return Ok(None);
        }
        let (source, target) = (from.read(for_grays)?, to.read(for_grays)?);
        // It is not known which of the two is to blame. Plain ones never are.
        let failed = || ProfileError::Unusable(if from.is_plain() { to } else { from }.name());
        let conversion = guarded(|| {
            let conversion = if for_grays { Self::for_grays(&source, &target)? } else { Self::for_colors(&source, &target)? };
            Some((conversion.changes_much(), conversion))
        });
        let (changes, conversion) = conversion.ok_or_else(failed)?;
        Ok(changes.then_some(conversion))
    }

    fn for_colors(from: &Icc, to: &Icc) -> Option<Self> {
        let transform = from.create_transform_8bit(Layout::Rgba, to, Layout::Rgba, TransformOptions::default());
        Some(Self(How::Colors(transform.ok()?)))
    }

    fn for_grays(from: &Icc, to: &Icc) -> Option<Self> {
        let is_gray = |profile: &Icc| profile.color_space == DataColorSpace::Gray;
        let layout = |profile: &Icc| if is_gray(profile) { Layout::Gray } else { Layout::Rgb };
        let channels = |profile: &Icc| if is_gray(profile) { 1 } else { 3 };
        let source: Vec<u8> = (0..=u8::MAX).flat_map(|gray| std::iter::repeat_n(gray, channels(from))).collect();
        let mut target = vec![0; 256 * channels(to)];
        let transform = from.create_transform_8bit(layout(from), to, layout(to), TransformOptions::default());
        transform.ok()?.transform(&source, &mut target).ok()?;
        let grays = target.chunks(channels(to)).map(|color| {
            let sum: usize = color.iter().copied().map(usize::from).sum();
            ((sum + color.len() / 2) / color.len()) as u8
        });
        Some(Self(How::Grays(Arc::new(grays.collect::<Vec<u8>>().try_into().ok()?))))
    }

    /// Whether it does more than rounding. Many files have a profile that is just
    /// sRGB in other words.
    fn changes_much(&self) -> bool {
        let steps = || (0..=255_u8).step_by(15);
        let colors: Vec<Color> = steps()
            .flat_map(|r| steps().flat_map(move |g| steps().map(move |b| [r, g, b, 255])))
            .chain((0..=255).map(|gray| [gray, gray, gray, 255]))
            .collect();
        let mut new = colors.clone();
        self.convert(&mut new);
        let apart = |(a, b): (&Color, &Color)| std::iter::zip(a, b).any(|(a, b)| a.abs_diff(*b) > 1);
        colors.iter().zip(&new).any(apart)
    }

    /// Converts colors in place. Those that are fully transparent stay as they are.
    pub fn convert(&self, colors: &mut [Color]) {
        match &self.0 {
            How::Grays(grays) => {
                for color in colors.iter_mut().filter(|color| color[3] != 0) {
                    let [r, g, b, alpha] = *color;
                    let [r, g, b] = [r, g, b].map(|value| grays[usize::from(value)]);
                    *color = [r, g, b, alpha];
                }
            }
            How::Colors(transform) => {
                let mut new = vec![TRANSPARENT; colors.len().min(BATCH)];
                for colors in colors.chunks_mut(BATCH) {
                    if colors.iter().all(|color| color[3] == 0) {
                        continue;
                    }
                    let new = &mut new[..colors.len()];
                    if transform.transform(colors.as_flattened(), new.as_flattened_mut()).is_err() {
                        return;
                    }
                    for (color, new) in colors.iter_mut().zip(new).filter(|(color, _)| color[3] != 0) {
                        *color = [new[0], new[1], new[2], color[3]];
                    }
                }
            }
        }
    }

    pub fn color(&self, color: Color) -> Color {
        let mut colors = [color];
        self.convert(&mut colors);
        colors[0]
    }

    /// The same for one whose opacity may not matter.
    pub(crate) fn solid(&self, color: Color) -> Color {
        let [r, g, b, _] = self.color([color[0], color[1], color[2], 255]);
        [r, g, b, color[3]]
    }

    /// An image of colors.
    pub fn image(&self, image: &Image) -> Image {
        image.map_pixels(|pixels| self.convert(pixels))
    }
}

impl Sprite {
    /// Gives it another profile and changes the colors so that they look the same,
    /// as far as they can. If one of the two profiles is none, only that changes.
    pub fn convert_color_profile(&mut self, profile: &ColorProfile) -> Result<(), ProfileError> {
        let conversion = ProfileConversion::new(&self.color_profile, profile, self.is_gray())?;
        if let Some(conversion) = conversion {
            self.convert_colors(&conversion);
        }
        self.color_profile = profile.clone();
        Ok(())
    }

    fn convert_colors(&mut self, conversion: &ProfileConversion) {
        if !self.is_indexed() {
            self.map_images(None, |image, _| conversion.image(image));
        }
        // The palette of a grayscale sprite is all grays, whatever they stand for.
        if self.is_gray() {
            return;
        }
        let convert = |colors: &mut Arc<[Color]>| {
            // The background can have the entry that means transparent as a color.
            let new: Vec<Color> = colors.iter().map(|color| conversion.solid(*color)).collect();
            *colors = new.into();
        };
        convert(&mut self.palette);
        self.former_colors.iter_mut().for_each(convert);
        for other in self.other_palettes_mut() {
            convert(&mut other.palette);
            other.former.iter_mut().for_each(convert);
        }
    }

    /// What is visible on a part of a frame, with the color profile.
    pub fn region_as_sprite(&self, frame: usize, region: Region) -> Self {
        let picture = self.flatten_region(frame, region);
        // Profiles for grays need a grayscale sprite.
        let for_grays = self.is_gray() && !self.color_profile.is_plain();
        let new = if for_grays { Self::from_grays(picture) } else { Self::from_image(picture) };
        Self { color_profile: self.color_profile.clone(), ..new }
    }

    /// Some profiles are only about grays. Those go before there can be other
    /// colors.
    pub(crate) fn leave_gray_profile(&mut self) {
        if self.is_gray() && self.color_profile.is_for_grays() {
            // One that is of no use has no meaning later either.
            *self = self.in_srgb().into_owned();
        }
    }

    /// For images that are gray without being grayscale sprites, like all in JPEG
    /// files. If they have a profile for grays, it goes, as others have no use for it.
    pub(crate) fn use_gray_profile(&mut self) {
        let is_gray = |image: &Image| image.sheets().flatten().all(|[r, g, b, _]| r == g && g == b);
        let has_only_grays = || self.pictures().all(|image| is_gray(image));
        if self.color_mode == ColorMode::Rgb && self.color_profile.is_for_grays() && has_only_grays() {
            self.color_mode = ColorMode::Gray;
            *self = self.in_srgb().into_owned();
            self.color_mode = ColorMode::Rgb;
        }
    }

    pub(crate) fn color_in_srgb(&self, color: Color) -> Color {
        let conversion = ProfileConversion::new(&self.color_profile, &ColorProfile::Srgb, self.is_gray());
        conversion.ok().flatten().map_or(color, |conversion| conversion.solid(color))
    }

    /// The same in sRGB, for files that can't say anything else. Colors whose
    /// profile is of no use stay as they are.
    pub(crate) fn in_srgb(&self) -> std::borrow::Cow<'_, Self> {
        if self.color_profile.is_plain() {
            return std::borrow::Cow::Borrowed(self);
        }
        let mut new = self.clone();
        if new.convert_color_profile(&ColorProfile::Srgb).is_err() {
            new.color_profile = ColorProfile::Srgb;
        }
        std::borrow::Cow::Owned(new)
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::{ColorMode, Document, Region, SheetOptions, decode_aseprite, encode_aseprite};

    pub(crate) fn display_p3() -> ColorProfile {
        ColorProfile::well_known().remove(0)
    }

    /// One for grays that are as light as their numbers.
    pub(crate) fn linear_gray() -> ColorProfile {
        ColorProfile::Icc(to_file(Icc::new_gray_with_gamma(1.0), "Light").unwrap())
    }

    /// One that has nothing but large tables, which make everything darker.
    pub(crate) fn with_tables() -> ColorProfile {
        let mut bytes = vec![0; 128];
        bytes[8] = 2;
        bytes[12..24].copy_from_slice(b"mntrRGB XYZ ");
        bytes[36..40].copy_from_slice(b"acsp");
        // The white of the space in between.
        for (place, value) in [(68, 0xF6D6_u32), (72, 0x10000), (76, 0xD32D)] {
            bytes[place..place + 4].copy_from_slice(&value.to_be_bytes());
        }
        let mut table = b"mft2\0\0\0\0\x03\x03\x05\0".to_vec();
        for place in 0..9 {
            table.extend(if place % 4 == 0 { 65536_u32 } else { 0 }.to_be_bytes());
        }
        let numbers = |numbers: &[u16]| numbers.iter().flat_map(|number| number.to_be_bytes()).collect::<Vec<u8>>();
        table.extend(numbers(&[2, 2]));
        table.extend(numbers(&[0, 65535].repeat(3)));
        for place in 0..125 {
            let [r, g, b] = [place / 25, place / 5 % 5, place % 5].map(|step| f64::from(step) / 4.0);
            let [r, g, b] = [r, g, b].map(|value| value * value * 0.5);
            let xyz = [0.4361 * r + 0.3851 * g + 0.1431 * b, 0.2225 * r + 0.7169 * g + 0.0606 * b, 0.0139 * r + 0.0971 * g + 0.7141 * b];
            table.extend(numbers(&xyz.map(|value| (value * 32768.0) as u16)));
        }
        table.extend(numbers(&[0, 65535].repeat(3)));
        bytes.extend([0, 0, 0, 2]);
        for name in [b"A2B0", b"B2A0"] {
            bytes.extend(name);
            bytes.extend(156_u32.to_be_bytes());
            bytes.extend((table.len() as u32).to_be_bytes());
        }
        bytes.extend(table);
        let length = (bytes.len() as u32).to_be_bytes();
        bytes[..4].copy_from_slice(&length);
        ColorProfile::Icc(IccProfile::new(bytes))
    }

    fn conversion(from: &ColorProfile, to: &ColorProfile) -> ProfileConversion {
        ProfileConversion::new(from, to, false).unwrap().unwrap()
    }

    #[track_caller]
    fn near(a: Color, b: Color) {
        assert!(std::iter::zip(a, b).all(|(a, b)| a.abs_diff(b) <= 1), "{a:?} is not {b:?}");
    }

    const RED: Color = [255, 0, 0, 255];

    #[test]
    fn colors_get_the_numbers_of_another_profile() {
        let p3 = display_p3();
        assert_eq!(p3.name(), "Display P3");
        let there = conversion(&ColorProfile::Srgb, &p3);
        near(there.color(RED), [234, 51, 35, 255]);
        near(there.color([0, 255, 0, 90]), [117, 251, 76, 90]);
        // Grays stay what they are.
        near(there.color([128, 128, 128, 255]), [128, 128, 128, 255]);
        near(conversion(&p3, &ColorProfile::Srgb).color([234, 51, 35, 255]), RED);
        // Half the light is more than half the number.
        let linear = conversion(&ColorProfile::Gamma(65536), &ColorProfile::Srgb);
        near(linear.color([128, 0, 255, 255]), [188, 0, 255, 255]);
        let darker = conversion(&with_tables(), &ColorProfile::Srgb).color([255; 4]);
        near(darker, [188, 188, 188, 255]);
        // Many at once are the same as one by one.
        let mut many: Vec<Color> = (0..10_000_u32).map(|i| [i as u8, (i / 3) as u8, (i / 7) as u8, (i % 5) as u8 * 60]).collect();
        let single: Vec<Color> = many.iter().map(|color| there.color(*color)).collect();
        there.convert(&mut many);
        assert_eq!(many, single);
        assert_eq!(there.color([9, 8, 7, 0]), [9, 8, 7, 0]);
    }

    #[test]
    fn nothing_to_do_is_known() {
        let p3 = display_p3();
        let same = |from: &ColorProfile, to: &ColorProfile| ProfileConversion::new(from, to, false).unwrap().is_none();
        assert!(same(&p3, &p3) && same(&ColorProfile::None, &p3) && same(&p3, &ColorProfile::None));
        // The same in other words.
        let srgb = ColorProfile::Icc(to_file(Icc::new_srgb(), "Mine").unwrap());
        assert_ne!(srgb, ColorProfile::Srgb);
        assert!(same(&srgb, &ColorProfile::Srgb) && same(&ColorProfile::Srgb, &srgb));
        // They are made the same way every time.
        assert_eq!(ColorProfile::make_well_known(), ColorProfile::well_known());
        assert!(ColorProfile::well_known().iter().all(|profile| profile.check(false).is_ok() && profile.check(true).is_ok()));
    }

    #[test]
    fn some_profiles_are_of_no_use() {
        let error = |profile: &ColorProfile, gray| profile.check(gray).unwrap_err();
        assert_eq!(error(&linear_gray(), false), ProfileError::OnlyGrays("Light".into()));
        assert!(linear_gray().check(true).is_ok());
        let mut inks = vec![0; 200];
        inks[16..20].copy_from_slice(b"CMYK");
        let inks = ColorProfile::Icc(IccProfile::new(inks));
        assert!(matches!(error(&inks, false), ProfileError::OtherColors(_)));
        let short = ColorProfile::Icc(IccProfile::new(vec![1, 2, 3]));
        assert_eq!(error(&short, true), ProfileError::Unusable("Unnamed profile".into()));
        assert!(matches!(error(&ColorProfile::Gamma(0), false), ProfileError::Unusable(_)));
        assert!(ColorProfile::Gamma(i32::MIN).check(false).is_err());
    }

    /// Anything can be in there, and it must neither end nor stop the program.
    #[test]
    fn damaged_profiles_do_no_harm() {
        let mut seed = 7_u32;
        let mut random = move |below: usize| {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (seed >> 8) as usize % below
        };
        let mut colors = [[200, 30, 90, 255], RED, [0, 0, 0, 255], [255; 4]];
        for profile in [display_p3(), linear_gray(), with_tables()] {
            let ColorProfile::Icc(profile) = profile else { panic!() };
            for _ in 0..120 {
                let mut bytes = profile.bytes().to_vec();
                for _ in 0..=random(4) {
                    // Mostly the parts that say how large others are.
                    let end = if random(3) == 0 { bytes.len() } else { bytes.len().min(320) };
                    let place = random(end);
                    bytes[place] = [0, 1, 255, random(256) as u8][random(4)];
                }
                if random(5) == 0 {
                    bytes.truncate(random(bytes.len()));
                }
                let damaged = ColorProfile::Icc(IccProfile::new(bytes));
                for (from, to) in [(&damaged, &ColorProfile::Srgb), (&ColorProfile::Srgb, &damaged)] {
                    for gray in [false, true] {
                        if let Ok(Some(conversion)) = ProfileConversion::new(from, to, gray) {
                            conversion.convert(&mut colors);
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn sheets_have_one_profile() {
        let sprite = |profile: ColorProfile, color| {
            let mut doc = Document::new(2, 2);
            doc.stamp(0, 0, 1, color);
            let mut sprite = doc.sprite().clone();
            sprite.set_color_profile(profile);
            sprite
        };
        let options = SheetOptions::default();
        let (a, b) = (sprite(display_p3(), [234, 51, 35, 255]), sprite(ColorProfile::Srgb, RED));
        let alone = a.sheet(&options).unwrap().sprite();
        assert_eq!((alone.color_profile(), alone.color_at(0, 0, 0)), (&display_p3(), Some([234, 51, 35, 255])));
        let parts = [&a, &b].map(|sprite| crate::SheetPart::new(sprite, &options));
        let both = crate::Sheet::of(&parts, &SheetOptions { merge_duplicates: false, ..options.clone() }).unwrap();
        let places: Vec<Region> = both.frames.iter().map(|frame| frame.place).collect();
        let both = both.sprite();
        assert_eq!(both.color_profile(), &ColorProfile::Srgb);
        for place in places {
            near(both.color_at(0, place.x as i32, place.y as i32).unwrap(), RED);
        }
    }

    #[test]
    fn copies_keep_their_look_in_another_sprite() {
        let mut from = Document::new(2, 2);
        from.stamp(0, 0, 1, [234, 51, 35, 255]);
        let mut sprite = from.sprite().clone();
        sprite.set_color_profile(display_p3());
        let from = Document::from_sprite(sprite);
        let clip = from.copy().unwrap();
        near(clip.image_in_srgb().pixels()[0], RED);
        assert_eq!(clip.to_sprite().color_profile(), &display_p3());
        let whole = Region { x: 0, y: 0, width: 2, height: 2 }.into();
        let mut to = Document::new(2, 2);
        to.paste(&clip, whole);
        near(to.sprite().color_at(0, 0, 0).unwrap(), RED);
        // The same for whole layers.
        let layer = crate::Excerpt::of_layers(from.sprite(), &[0], 0).unwrap();
        let mut to = Document::new(2, 2);
        to.insert_excerpt(&layer, 1).unwrap();
        near(to.sprite().color_at(0, 0, 0).unwrap(), RED);
        // With the same profile, nothing is even rounded.
        let mut same = Document::from_sprite(from.sprite().clone());
        same.add_layer();
        same.paste(&clip, whole);
        assert_eq!(same.sprite().layers()[1].cel(0), from.active_cel());
    }

    #[test]
    fn grays_leave_a_profile_that_is_only_for_them() {
        let mut doc = Document::new(1, 1);
        doc.stamp(0, 0, 1, [128, 128, 128, 255]);
        doc.convert_to_gray(crate::ToGray::Luminance);
        let mut sprite = doc.sprite().clone();
        sprite.set_color_profile(linear_gray());
        let mut doc = Document::from_sprite(sprite);
        doc.convert_to_rgb();
        assert_eq!((doc.sprite().color_mode(), doc.sprite().color_profile()), (ColorMode::Rgb, &ColorProfile::Srgb));
        near(doc.sprite().color_at(0, 0, 0).unwrap(), [188, 188, 188, 255]);
        doc.undo();
        assert_eq!(doc.sprite().color_profile(), &linear_gray());
    }

    #[test]
    fn sprite_files_have_the_profile() {
        let gamma = ColorProfile::Gamma(117_965);
        let broken = ColorProfile::Icc(IccProfile::new(b"not a profile".to_vec()));
        for profile in [ColorProfile::None, ColorProfile::Srgb, gamma, display_p3(), linear_gray(), broken] {
            let mut sprite = Sprite::new(3, 2);
            sprite.set_color_profile(profile.clone());
            let loaded = decode_aseprite(&encode_aseprite(&sprite)).unwrap();
            assert_eq!((&loaded.sprite, loaded.unsupported.len()), (&sprite, 0));
            // Having none on purpose counts as well.
            assert!(loaded.has_profile);
            assert_eq!(loaded.sprite.color_profile(), &profile);
        }
        // Others say nothing about it.
        let mut file = encode_aseprite(&Sprite::new(3, 2));
        let place = file.windows(2).position(|bytes| bytes == [0x07, 0x20]).unwrap();
        file[place] = 0xFF;
        let loaded = decode_aseprite(&file).unwrap();
        assert_eq!((loaded.has_profile, loaded.sprite.color_profile()), (false, &ColorProfile::None));
    }

    #[test]
    fn files_of_known_profiles_are_strict() {
        let known = ColorProfile::well_known();
        assert_eq!(known.len(), 3);
        for profile in known {
            let ColorProfile::Icc(file) = &profile else {
                panic!("{profile:?}");
            };
            let bytes = file.bytes();
            // Other programs refuse those with an odd size.
            assert_eq!(bytes.len() % 4, 0, "{profile:?}");
            assert_eq!(bytes[..4], (bytes.len() as u32).to_be_bytes());
            assert_eq!(bytes[68..80], [0, 0, 0xF6, 0xD6, 0, 1, 0, 0, 0, 0, 0xD3, 0x2D]);
            assert!(profile.check(false).is_ok() && !file.name().starts_with("Unnamed"));
        }
    }
}
