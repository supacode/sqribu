//! The colors of the sprite as the window needs them. Both can have a color
//! profile, and colors are converted from one to the other on their way to the
//! screen. Those of the interface itself always stay as they are.

use std::{borrow::Cow, cell::RefCell};

use eframe::egui::{Color32, ColorImage};
use sprite_core::{Color, ColorProfile, Image, ProfileConversion, Sprite};

use crate::widgets::color32;

/// What the colors on screen were made for: the profile of the sprite, whether
/// it is grayscale, and the profile of the window.
#[derive(Clone, Debug, PartialEq)]
pub struct Look {
    sprite: ColorProfile,
    gray: bool,
    window: ColorProfile,
}

#[derive(Default)]
struct Shown {
    look: Option<Look>,
    /// `None` if colors can be shown as they are, which is how it mostly is.
    from_sprite: Option<ProfileConversion>,
    from_srgb: Option<ProfileConversion>,
}

thread_local! {
    static SHOWN: RefCell<Shown> = RefCell::default();
}

/// `None` as well if one of the two is of no use.
fn conversion(from: &ColorProfile, to: &ColorProfile, gray: bool) -> Option<ProfileConversion> {
    ProfileConversion::new(from, to, gray).ok().flatten()
}

/// Has everything after this shown for that sprite in a window with that profile.
pub fn follow(sprite: &Sprite, window: &ColorProfile) -> Look {
    let look = Look { sprite: sprite.color_profile().clone(), gray: sprite.is_gray(), window: window.clone() };
    SHOWN.with_borrow_mut(|shown| {
        if shown.look.as_ref() != Some(&look) {
            shown.from_sprite = conversion(&look.sprite, window, look.gray);
            shown.from_srgb = conversion(&ColorProfile::Srgb, window, false);
            shown.look = Some(look.clone());
        }
    });
    look
}

fn from_sprite() -> Option<ProfileConversion> {
    SHOWN.with_borrow(|shown| shown.from_sprite.clone())
}

fn from_srgb() -> Option<ProfileConversion> {
    SHOWN.with_borrow(|shown| shown.from_srgb.clone())
}

/// Whether the colors of the sprite are changed for the window.
pub fn converts() -> bool {
    SHOWN.with_borrow(|shown| shown.from_sprite.is_some())
}

/// Runs something with colors that belong to the interface instead of the sprite.
pub fn as_interface<T>(run: impl FnOnce() -> T) -> T {
    let usual = SHOWN.with_borrow_mut(|shown| shown.from_sprite.take());
    let result = run();
    SHOWN.with_borrow_mut(|shown| shown.from_sprite = usual);
    result
}

/// A color of the sprite.
pub fn sprite_color(color: Color) -> Color32 {
    color32(from_sprite().map_or(color, |conversion| conversion.color(color)))
}

/// One from elsewhere.
pub fn srgb_color(color: Color) -> Color32 {
    color32(from_srgb().map_or(color, |conversion| conversion.color(color)))
}

/// A picture of the sprite.
pub fn sprite_image(image: &Image) -> Cow<'_, Image> {
    from_sprite().map_or(Cow::Borrowed(image), |conversion| Cow::Owned(conversion.image(image)))
}

/// A picture with a profile of its own, in the numbers of the open sprite, so that
/// it shows right along with that.
pub fn like_sprite<'a>(image: &'a Image, from: &ColorProfile, gray: bool) -> Cow<'a, Image> {
    let conversion = SHOWN.with_borrow(|shown| {
        let look = shown.look.as_ref()?;
        // A sprite without one is shown as it is, and then so is this.
        let to = if look.sprite.check(look.gray).is_ok() && !look.sprite.is_plain() { &look.sprite } else { &ColorProfile::Srgb };
        conversion(from, to, gray)
    });
    conversion.map_or(Cow::Borrowed(image), |conversion| Cow::Owned(conversion.image(image)))
}

fn map(image: &ColorImage, conversion: &ProfileConversion) -> ColorImage {
    let mut colors: Vec<Color> = image.pixels().iter().map(|pixel| pixel.to_srgba_unmultiplied()).collect();
    conversion.convert(&mut colors);
    ColorImage::new(image.resolution(), colors.into_iter().map(color32).collect())
}

/// A picture that was made in sRGB.
pub fn srgb_picture(image: ColorImage) -> ColorImage {
    match from_srgb() {
        Some(conversion) => map(&image, &conversion),
        None => image,
    }
}

/// What the window shows, the way that others need it.
pub fn window_in_srgb(image: &ColorImage) -> Cow<'_, ColorImage> {
    let back = SHOWN.with_borrow(|shown| conversion(&shown.look.as_ref()?.window, &ColorProfile::Srgb, false));
    back.map_or(Cow::Borrowed(image), |conversion| Cow::Owned(map(image, &conversion)))
}

#[cfg(test)]
mod tests {
    use super::*;

    const RED: Color = [200, 60, 40, 255];

    #[test]
    fn plain_sprites_show_as_they_are() {
        for profile in [ColorProfile::None, ColorProfile::Srgb] {
            let mut sprite = Sprite::new(2, 2);
            sprite.set_color_profile(profile);
            follow(&sprite, &ColorProfile::Srgb);
            assert!(!converts());
            assert!(matches!(sprite_image(&sprite.flatten(0)), Cow::Borrowed(_)));
            assert_eq!(sprite_color(RED), color32(RED));
        }
    }

    #[test]
    fn colors_go_from_the_sprite_to_the_window() {
        let wide = ColorProfile::well_known().remove(0);
        let mut sprite = Sprite::new(2, 2);
        sprite.set_color_profile(wide.clone());
        let in_srgb = |color| ProfileConversion::new(&wide, &ColorProfile::Srgb, false).unwrap().unwrap().color(color);
        let first = follow(&sprite, &ColorProfile::Srgb);
        assert_eq!(sprite_color(RED), color32(in_srgb(RED)));
        assert_eq!(as_interface(|| sprite_color(RED)), color32(RED));
        assert!(converts());
        assert_eq!(srgb_color(RED), color32(RED));

        // The window has the same one.
        assert_ne!(follow(&sprite, &wide), first);
        assert_eq!(sprite_color(RED), color32(RED));
        assert_ne!(srgb_color(RED), color32(RED));
        // Without a profile nothing is known about the colors.
        sprite.set_color_profile(ColorProfile::None);
        follow(&sprite, &wide);
        assert_eq!(sprite_color(RED), color32(RED));
    }
}
