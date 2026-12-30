//! Grayscale: pixels that only have a lightness and an opacity. They are kept as
//! colors whose red, green and blue are the same.

use std::borrow::Cow;

use crate::{Adjustment, BlendMode, Color, ColorMode, Document, Effect, Image, Pixel, Sprite, TRANSPARENT};

/// How light the gray for a color is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ToGray {
    /// As light as the color looks: green counts most, and blue least.
    #[default]
    Luminance,
    /// The strongest of red, green and blue.
    Value,
    /// Halfway between the strongest and the weakest.
    Lightness,
}

impl ToGray {
    pub const ALL: [Self; 3] = [Self::Luminance, Self::Value, Self::Lightness];

    pub fn gray(self, color: Color) -> Color {
        let [r, g, b, alpha] = color;
        let (most, least) = (r.max(g).max(b), r.min(g).min(b));
        let value = match self {
            Self::Luminance => {
                let [r, g, b] = [r, g, b].map(u32::from);
                ((r * 2126 + g * 7152 + b * 722) / 10_000) as u8
            }
            Self::Value => most,
            Self::Lightness => most.midpoint(least),
        };
        if alpha == 0 { TRANSPARENT } else { [value, value, value, alpha] }
    }
}

/// All grays from black to white.
pub fn gray_palette() -> Vec<Color> {
    (0..=u8::MAX).map(|value| [value, value, value, 255]).collect()
}

impl BlendMode {
    /// Without hues, the modes that are about them have nothing to go by.
    pub(crate) fn for_grays(self) -> Self {
        match self {
            Self::Hue | Self::Saturation | Self::Color | Self::Luminosity => Self::Normal,
            other => other,
        }
    }
}

impl Sprite {
    pub fn is_gray(&self) -> bool {
        self.color_mode == ColorMode::Gray
    }

    /// A grayscale sprite of a picture that has nothing but grays.
    pub(crate) fn from_grays(image: Image) -> Self {
        Self { color_mode: ColorMode::Gray, palette: gray_palette().into(), ..Self::from_image(image) }
    }

    /// How a layer mixes with those below it.
    pub(crate) fn blend_of(&self, layer: usize) -> BlendMode {
        let blend = self.layers[layer].blend;
        if self.is_gray() { blend.for_grays() } else { blend }
    }

    /// A color the way that this sprite can have it. Indexed ones go by their
    /// palette, which this leaves out.
    pub(crate) fn as_shown(&self, color: Color) -> Color {
        if self.is_gray() { ToGray::default().gray(color) } else { color }
    }

    /// An adjustment that is about grays, if the sprite is.
    pub(crate) fn adjustment_for<'a>(&self, by: &'a Adjustment) -> Cow<'a, Adjustment> {
        if !self.is_gray() {
            return Cow::Borrowed(by);
        }
        let mut by = by.clone();
        let [r, g, b, alpha] = by.channels;
        let any = r || g || b;
        by.channels = [any, any, any, alpha];
        match &mut by.effect {
            Effect::Replace { from: first, to: second, .. } | Effect::Outline { color: first, background: second, .. } => {
                (*first, *second) = (self.as_shown(*first), self.as_shown(*second));
            }
            _ => {}
        }
        Cow::Owned(by)
    }

    fn to_gray(&self, how: ToGray, palette: usize, pixel: Pixel) -> Pixel {
        how.gray(self.resolve_in(self.colors(palette).0, pixel))
    }

    /// Switches to grays, with a palette of them.
    pub(crate) fn make_gray(&mut self, how: ToGray) {
        if self.is_gray() {
            return;
        }
        let old = self.clone();
        self.map_by_palette(|palette, image, _| image.map(|pixel| old.to_gray(how, palette, pixel)));
        self.color_mode = ColorMode::Gray;
        self.use_one_palette(gray_palette().into());
    }

    /// The sprite as it is, but one frame looks the way it would in gray.
    fn as_if_gray(&self, how: ToGray, frame: usize) -> Self {
        let mut new = self.on_frame(frame).into_owned();
        new.make_rgb();
        new.map_images(Some(frame), |image, _| image.map(|pixel| how.gray(pixel)));
        new.color_mode = ColorMode::Gray;
        new
    }
}

impl Document {
    pub fn convert_to_gray(&mut self, how: ToGray) {
        self.end_preview();
        if !self.sprite().is_gray() {
            self.named(t!("core.gray.convert_to_grayscale")).edit(None, |state| state.sprite.make_gray(how));
        }
    }

    /// Shows what [`Self::convert_to_gray`] would do to the active frame, until
    /// [`Self::end_preview`]. That has to come before any other change.
    pub fn preview_gray(&mut self, how: ToGray) {
        if !self.without_preview().is_gray() {
            self.show_instead(|doc| doc.without_preview().as_if_gray(how, doc.active_frame()));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Dab, 
        Bounds, BrushImage, CelRange, Conversion, ImageBrush, Ink, Pattern, Selection, Tiled, decode_aseprite, decode_image,
        encode_aseprite,
    };

    const RED: Color = [200, 40, 20, 255];
    const FAINT: Color = [0, 0, 255, 100];

    fn gray(value: u8) -> Color {
        [value, value, value, 255]
    }

    fn at(doc: &Document, x: i32) -> Color {
        doc.sprite().color_at(doc.active_frame(), x, 0).unwrap()
    }

    /// With pixels of that color in the first column.
    fn document(color: Color) -> Document {
        let mut doc = Document::new(4, 2);
        doc.stamp(0, 0, 1, color);
        doc.commit();
        doc
    }

    #[test]
    fn ways_to_get_a_gray() {
        let grays = |color: Color| ToGray::ALL.map(|how| how.gray(color));
        assert_eq!(grays(RED), [gray(72), gray(200), gray(110)]);
        assert_eq!(grays(FAINT), [[18, 18, 18, 100], [255, 255, 255, 100], [127, 127, 127, 100]]);
        assert_eq!(grays([9, 8, 7, 0]), [TRANSPARENT; 3]);
        for value in 0..=255 {
            assert_eq!(grays(gray(value)), [gray(value); 3]);
        }
    }

    #[test]
    fn converting_there_and_back() {
        for how in ToGray::ALL {
            let mut doc = document(RED);
            let before = doc.sprite().clone();
            doc.preview_gray(how);
            assert_eq!(at(&doc, 0), how.gray(RED));
            doc.convert_to_gray(how);
            assert!(doc.sprite().is_gray() && !doc.sprite().is_indexed());
            assert_eq!((at(&doc, 0), at(&doc, 1)), (how.gray(RED), TRANSPARENT));
            assert_eq!(doc.sprite().palette(), gray_palette());
            // It is one already.
            let steps = doc.step_count();
            doc.convert_to_gray(how);
            assert_eq!(doc.step_count(), steps);

            doc.convert_to_rgb();
            assert_eq!((doc.sprite().color_mode(), at(&doc, 0)), (ColorMode::Rgb, how.gray(RED)));
            doc.undo();
            doc.convert_to_indexed();
            assert!(doc.sprite().is_indexed());
            assert_eq!(at(&doc, 0), how.gray(RED));
            (0..2).for_each(|_| doc.undo());
            assert_eq!(*doc.sprite(), before);
        }
    }

    #[test]
    fn frames_with_other_palettes_get_grays() {
        let mut doc = document(RED);
        doc.convert_to_indexed();
        doc.add_frame(true);
        doc.link_cels(&CelRange::between((0, 0), (0, 1)));
        doc.separate_palette(&[1]);
        let entry = doc.sprite().index_at(0, 1, 0, 0).unwrap();
        doc.set_palette_color(entry, [0, 250, 0, 255]);
        doc.convert_to_gray(ToGray::Value);
        let sprite = doc.sprite();
        assert!(!sprite.has_several_palettes());
        assert_eq!([0, 1].map(|frame| sprite.color_at(frame, 0, 0).unwrap()), [gray(200), gray(250)]);
        doc.undo();
        assert!(doc.sprite().has_several_palettes());
    }

    #[test]
    fn everything_drawn_is_gray() {
        let mut doc = document(RED);
        doc.convert_to_gray(ToGray::default());
        let red = doc.sprite().pixel_for(RED, None);
        assert_eq!(red, gray(72));
        doc.set_ink(Ink::Simple);
        doc.stamp(0, 0, 1, doc.sprite().pixel_for(FAINT, None));
        doc.commit();
        let [r, g, b, alpha] = at(&doc, 0);
        assert!(r == g && g == b && alpha == 255 && r < 72, "{r}");
        // What colors stand for is found by how light it is.
        doc.stamp(1, 0, 1, red);
        doc.set_ink(Ink::Replace { color: RED });
        doc.stamp(1, 0, 1, gray(9));
        doc.commit();
        assert_eq!(at(&doc, 1), gray(9));
        doc.set_ink(Ink::Simple);

        let shape = Selection::rect(Bounds::around((0, 0), (0, 0))).unwrap();
        let image = BrushImage::new(Image::from_pixels(1, 1, vec![RED]), shape, (0, 0)).into();
        doc.set_image_brush(Some(ImageBrush { image, pattern: Pattern::Plain, own_colors: true }));
        let dab = Dab { at: (3, 0), size: 1.0, angle: 0.0, mix: 1.0 };
        let trial = doc.try_brush(Ink::Simple, dab, &red.into(), false);
        let shown = doc.sprite().flatten_trial(0, trial.regions()[0], &trial, None);
        assert_eq!(shown.pixels(), [gray(72)]);
        doc.set_image_brush(None);

        // From another sprite.
        let mut other = document(RED);
        other.select_all();
        let clip = other.copy().unwrap();
        doc.paste(&clip, Bounds { x: 0, y: 0, width: 4, height: 2 });
        doc.commit();
        assert_eq!(at(&doc, 0), gray(72));
        // A sprite from that is gray as well.
        doc.select_all();
        assert!(doc.copy().unwrap().to_sprite().is_gray());
        doc.add_reference("", &Image::from_pixels(1, 1, vec![RED]));
        assert!(doc.sprite().references().all(|image| image.pixels() == [gray(72)]));
    }

    #[test]
    fn effects_make_grays() {
        let mut doc = document(RED);
        doc.convert_to_gray(ToGray::default());
        let mut adjust = |effect: Effect, channels| {
            doc.adjust(&Adjustment { effect, channels, cels: None, palette: false, tiled: Tiled::default() });
            let found = [at(&doc, 0), at(&doc, 1)];
            doc.undo();
            found
        };
        let colors = [true, true, true, false];
        assert_eq!(adjust(Effect::Invert, colors)[0], gray(183));
        // One of the three stands for all of them.
        assert_eq!(adjust(Effect::Invert, [true, false, false, false])[0], gray(183));
        let replace = Effect::Replace { from: RED, to: [0, 255, 0, 255], tolerance: 0 };
        assert_eq!(adjust(replace, [true; 4])[0], gray(182));
        let directions = [true; 9];
        let outline = Effect::Outline { color: RED, background: TRANSPARENT, inside: false, directions };
        assert_eq!(adjust(outline, [true; 4]), [gray(72); 2]);
    }

    #[test]
    fn layers_mix_without_hues() {
        let mut doc = document(gray(100));
        doc.add_layer();
        doc.stamp(0, 0, 1, gray(200));
        doc.commit();
        doc.convert_to_gray(ToGray::default());
        for mode in BlendMode::ALL {
            doc.set_layer_blend(1, mode);
            let [r, g, b, alpha] = at(&doc, 0);
            assert!(r == g && g == b && alpha == 255);
            if mode != mode.for_grays() {
                assert_eq!(r, 200, "{mode:?}");
            }
        }
        doc.set_layer_blend(1, BlendMode::Multiply);
        assert_eq!(at(&doc, 0), gray(78));
        // Merging them looks the same.
        doc.set_layer_blend(1, BlendMode::Hue);
        doc.merge_layers(&[1]);
        assert_eq!(at(&doc, 0), gray(200));
    }

    #[test]
    fn files_keep_it() {
        let mut doc = document(RED);
        doc.stamp(1, 0, 1, FAINT);
        doc.add_tilemap(None, 2, 2);
        doc.stamp(3, 1, 1, RED);
        doc.convert_to_gray(ToGray::default());
        let bytes = encode_aseprite(doc.sprite());
        // Bits per pixel.
        assert_eq!(bytes[12..14], [16, 0]);
        let loaded = decode_aseprite(&bytes).unwrap();
        assert!(loaded.unsupported.is_empty());
        assert_eq!(loaded.sprite, *doc.sprite());

        for opaque in [false, true] {
            let color = if opaque { RED } else { FAINT };
            let mut doc = Document::from_sprite(Sprite::from_image(Image::from_pixels(2, 1, vec![color, RED])));
            doc.convert_to_gray(ToGray::default());
            let bytes = crate::ImageFormat::Png.encode(doc.sprite()).unwrap();
            let (_, loaded) = decode_image(&bytes, "png").unwrap();
            assert_eq!(loaded.sprite, *doc.sprite());
        }
    }

    #[test]
    fn converting_to_indexed_adds_the_grays() {
        let mut doc = document(RED);
        doc.convert_to_gray(ToGray::default());
        doc.set_palette(&[gray(0), gray(255)], false);
        doc.convert_to_indexed_with(&Conversion { add_colors: false, ..Conversion::default() });
        assert_eq!(at(&doc, 0), gray(0));
        doc.undo();
        doc.convert_to_indexed();
        assert_eq!(at(&doc, 0), gray(72));
    }
}
