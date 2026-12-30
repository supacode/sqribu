//! Palettes that are set just as they are given.

use crate::{Color, ColorNames, Document, MAX_INDEXED};

impl Document {
    /// Exchanges the palette that a frame has, together with the frames that share
    /// it. That is up to 256 colors, and does nothing without any. Unlike with
    /// [`Self::set_palette`], the entry that means transparent stays where it is,
    /// whatever its color, and pixels keep their places in the palette.
    pub fn put_palette(&mut self, frame: usize, colors: &[Color], names: &ColorNames) {
        let colors = &colors[..colors.len().min(MAX_INDEXED)];
        let names = names.moved(|place| Some(place).filter(|place| *place < colors.len()));
        let sprite = self.sprite();
        if colors.is_empty() || (sprite.palette_of(frame) == colors && *sprite.color_names_of(frame) == names) {
            return;
        }
        self.or_named(t!("core.exact_palette.change_palette")).edit(None, |state| {
            let sprite = &mut state.sprite;
            sprite.use_palette_of(frame);
            let former = sprite.all_former_colors();
            sprite.palette = colors.into();
            sprite.color_names = names;
            sprite.keep_former(former);
            sprite.use_palette_of(state.frame);
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{ColorMode, Image, Sprite};

    const RED: Color = [200, 40, 30, 255];
    const BLUE: Color = [30, 40, 200, 255];
    const BLACK: Color = [0, 0, 0, 255];

    #[test]
    fn everything_stays_in_its_place() {
        let mut doc = Document::from_sprite(Sprite::from_image(Image::new(2, 1)).with_palette(&[RED, BLUE]));
        doc.convert_to_indexed();
        assert_eq!(doc.sprite().color_mode(), ColorMode::Indexed { transparent: 0 });
        let blue = doc.pixel_for(BLUE, None);
        doc.stamp(0, 0, 1, blue);
        doc.commit();
        let names: ColorNames = [(1, "one".to_owned()), (7, "gone".to_owned())].into_iter().collect();
        doc.put_palette(0, &[BLACK, BLUE, RED], &names);
        assert_eq!(doc.sprite().palette(), [BLACK, BLUE, RED]);
        assert_eq!(doc.sprite().color_mode(), ColorMode::Indexed { transparent: 0 });
        assert_eq!((doc.sprite().color_at(0, 0, 0), doc.sprite().color_at(0, 1, 0)), (Some(RED), Some([0; 4])));
        assert_eq!(doc.sprite().color_names().iter().collect::<Vec<_>>(), [(1, "one")]);
        assert!(doc.can_remap_artwork());
        // Pixels can have places that the palette lacks.
        doc.put_palette(0, &[BLACK], &ColorNames::default());
        assert_eq!(doc.sprite().color_at(0, 0, 0), Some(BLACK));
        doc.put_palette(0, &[], &ColorNames::default());
        doc.undo();
        assert_eq!(doc.sprite().color_at(0, 0, 0), Some(RED));
        doc.undo();
        assert_eq!(doc.sprite().color_at(0, 0, 0), Some(BLUE));
    }

    #[test]
    fn frames_with_other_palettes_are_left_alone() {
        let mut doc = Document::from_sprite(Sprite::new(1, 1).with_palette(&[RED]));
        doc.add_frame(true);
        doc.separate_palette(&[1]);
        assert_eq!(doc.active_frame(), 1);
        let colors = vec![BLUE; 300];
        doc.put_palette(0, &colors, &ColorNames::default());
        assert_eq!((doc.sprite().palette_of(0).len(), doc.sprite().palette()), (256, &[RED][..]));
        assert!(!doc.sprite().share_palette(0, 1));
    }
}
