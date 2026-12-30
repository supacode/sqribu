//! What belongs to a sprite as a whole.

use crate::{ColorMode, Document, Sprite, UserData};

/// How pixels are shown, as on old computers whose pixels were not square.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PixelShape {
    #[default]
    Square,
    /// Twice as wide as high.
    Wide,
    /// Twice as high as wide.
    High,
    /// Any other ratio of width and height. Only [`Self::of`] makes these.
    Other(u8, u8),
}

impl PixelShape {
    /// By the ratio of width and height. Without one, pixels are square.
    pub fn of(width: u8, height: u8) -> Self {
        let (mut divisor, mut rest) = (width, height);
        while rest != 0 {
            (divisor, rest) = (rest, divisor % rest);
        }
        match (width, height) {
            (0, _) | (_, 0) => Self::Square,
            _ => match (width / divisor, height / divisor) {
                (1, 1) => Self::Square,
                (2, 1) => Self::Wide,
                (1, 2) => Self::High,
                (width, height) => Self::Other(width, height),
            },
        }
    }

    /// The width and height of a pixel, in the smallest whole numbers.
    pub fn size(self) -> (u32, u32) {
        match self {
            Self::Square => (1, 1),
            Self::Wide => (2, 1),
            Self::High => (1, 2),
            Self::Other(width, height) => (width.into(), height.into()),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SpriteProperties {
    /// The color, text and custom properties.
    pub user_data: UserData,
    /// The palette entry that means transparent, in indexed sprites. The artwork
    /// keeps its look if that changes.
    pub transparent: Option<u8>,
    pub pixel_shape: PixelShape,
}

impl Sprite {
    pub fn pixel_shape(&self) -> PixelShape {
        self.pixel_shape
    }

    pub fn properties(&self) -> SpriteProperties {
        let transparent = match self.color_mode {
            ColorMode::Rgb | ColorMode::Gray => None,
            ColorMode::Indexed { transparent } => Some(transparent),
        };
        SpriteProperties { user_data: UserData::clone(&self.user_data), transparent, pixel_shape: self.pixel_shape }
    }
}

impl Document {
    pub fn set_sprite_properties(&mut self, new: SpriteProperties) {
        if new != self.sprite().properties() {
            self.named(t!("core.sprite_properties.sprite_properties")).edit(None, |state| {
                *state.sprite.user_data = new.user_data;
                state.sprite.pixel_shape = new.pixel_shape;
                if let Some(index) = new.transparent {
                    state.sprite.set_transparent_index(index.into());
                }
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Color, Image, TRANSPARENT};

    #[test]
    fn sprites_have_user_data() {
        let mut doc = Document::new(4, 4);
        let before = doc.sprite().properties();
        let user_data = UserData { text: "hero".into(), ..UserData::default() };
        doc.set_sprite_properties(SpriteProperties { user_data: user_data.clone(), ..before.clone() });
        assert_eq!(doc.sprite().properties().user_data, user_data);
        // Images have no room for it.
        assert!(!doc.sprite().is_flat());
        // Nothing to do is nothing to undo.
        doc.set_sprite_properties(doc.sprite().properties());
        doc.undo();
        assert_eq!(doc.sprite().properties(), before);
        assert!(doc.sprite().is_flat());
    }

    #[test]
    fn pixels_have_a_shape() {
        let mut doc = Document::new(4, 4);
        assert_eq!(doc.sprite().pixel_shape(), PixelShape::Square);
        doc.set_sprite_properties(SpriteProperties { pixel_shape: PixelShape::Wide, ..doc.sprite().properties() });
        assert_eq!(doc.sprite().pixel_shape(), PixelShape::Wide);
        // Images are always about square ones.
        assert!(!doc.sprite().is_flat());
        doc.undo();
        assert_eq!(doc.sprite().pixel_shape(), PixelShape::Square);
    }

    #[test]
    fn ratios_are_as_short_as_they_can_be() {
        assert_eq!([(0, 0), (3, 0), (7, 7), (255, 255)].map(|(w, h)| PixelShape::of(w, h)), [PixelShape::Square; 4]);
        assert_eq!((PixelShape::of(4, 2), PixelShape::of(100, 200)), (PixelShape::Wide, PixelShape::High));
        assert_eq!((PixelShape::of(10, 12), PixelShape::of(255, 1)), (PixelShape::Other(5, 6), PixelShape::Other(255, 1)));
        assert_eq!(PixelShape::of(10, 12).size(), (5, 6));
    }

    const RED: Color = [200, 40, 30, 255];
    const BLUE: Color = [20, 30, 200, 255];

    fn set_transparent(doc: &mut Document, index: u8) {
        doc.set_sprite_properties(SpriteProperties { transparent: Some(index), ..doc.sprite().properties() });
    }

    fn transparent(doc: &Document) -> Option<u8> {
        doc.sprite().properties().transparent
    }

    /// With red and blue pixels on an image layer, another frame and a tilemap.
    fn indexed(palette: &[Color]) -> Document {
        let mut doc = Document::new(8, 8);
        doc.set_palette(palette, false);
        doc.stamp(1, 1, 1, RED);
        doc.add_frame(true);
        doc.stamp(2, 1, 1, BLUE);
        doc.add_tilemap(None, 4, 4);
        doc.stamp(6, 6, 1, RED);
        doc.convert_to_indexed();
        doc
    }

    fn looks(doc: &Document) -> [Image; 2] {
        [0, 1].map(|frame| doc.sprite().flatten(frame))
    }

    #[test]
    fn an_unused_index_can_mean_transparent() {
        let green = [0, 255, 0, 255];
        let mut doc = indexed(&[TRANSPARENT, RED, BLUE, green]);
        let (before, palette) = (looks(&doc), doc.sprite().palette().to_vec());
        set_transparent(&mut doc, 3);
        assert_eq!((transparent(&doc), looks(&doc)), (Some(3), before.clone()));
        assert_eq!(doc.sprite().palette(), palette);
        // Nothing draws with it now.
        assert_ne!(doc.sprite().pixel_for(green, Some(3)), [3, 0, 0, 255]);
        doc.undo();
        assert_eq!((transparent(&doc), looks(&doc)), (Some(0), before));
    }

    #[test]
    fn artwork_makes_way_for_the_transparent_index() {
        // To where it was before, as the entries trade places.
        let mut doc = indexed(&[TRANSPARENT, RED, BLUE]);
        let before = looks(&doc);
        set_transparent(&mut doc, 1);
        assert_eq!((transparent(&doc), looks(&doc)), (Some(1), before.clone()));
        assert_eq!(doc.sprite().palette(), [RED, TRANSPARENT, BLUE]);
        // Files have it that way.
        let loaded = crate::decode_aseprite(&crate::encode_aseprite(doc.sprite())).unwrap();
        assert_eq!(&loaded.sprite, doc.sprite());
        doc.undo();
        assert_eq!(doc.sprite().palette(), [TRANSPARENT, RED, BLUE]);
        assert_eq!(looks(&doc), before);

        // Or to another entry with the same color.
        let mut doc = indexed(&[TRANSPARENT, RED, BLUE, RED]);
        set_transparent(&mut doc, 1);
        assert_eq!((transparent(&doc), looks(&doc)), (Some(1), before));
        assert_eq!(doc.sprite().palette(), [TRANSPARENT, RED, BLUE, RED]);
    }

    #[test]
    fn a_background_stays_solid() {
        let mut doc = Document::new(4, 4);
        doc.set_palette(&[TRANSPARENT, RED, BLUE], false);
        doc.set_background_color(BLUE);
        doc.make_background(0);
        doc.convert_to_indexed();
        set_transparent(&mut doc, 2);
        assert!(doc.sprite().flatten(0).pixels().iter().all(|color| *color == BLUE));
    }

    #[test]
    fn indexes_that_are_not_there_change_nothing() {
        let mut doc = indexed(&[TRANSPARENT, RED, BLUE]);
        set_transparent(&mut doc, 7);
        assert_eq!(transparent(&doc), Some(0));
        doc.convert_to_rgb();
        set_transparent(&mut doc, 1);
        assert_eq!(transparent(&doc), None);
    }
}
