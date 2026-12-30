//! Changing the color profile of the open sprite.

use crate::{ColorProfile, Document, ProfileError, ProfileRule};

impl Document {
    /// Changes what the colors stand for. Their numbers stay the same, so they may
    /// look different.
    pub fn assign_color_profile(&mut self, profile: &ColorProfile) {
        self.commit();
        if profile != self.sprite().color_profile() {
            self.named(t!("core.profile_edits.assign_color_profile")).edit(None, |state| state.sprite.set_color_profile(profile.clone()));
        }
    }

    /// Changes the profile and all colors, so that they look the same. Does nothing
    /// if they can't be converted.
    pub fn convert_color_profile(&mut self, profile: &ColorProfile) -> Result<(), ProfileError> {
        self.commit();
        if profile == self.sprite().color_profile() {
            return Ok(());
        }
        let mut sprite = self.sprite().clone();
        sprite.convert_color_profile(profile)?;
        self.named(t!("core.profile_edits.convert_color_profile")).edit(None, |state| state.sprite = sprite);
        Ok(())
    }

    /// Goes by a rule for files. That belongs to opening the file, so it is only an
    /// undo step if something else has been done by now.
    pub fn settle_color_profile(&mut self, rule: ProfileRule, working: &ColorProfile) -> Result<(), ProfileError> {
        self.commit();
        if !self.is_modified() && !self.can_undo() && !self.can_redo() {
            self.state.sprite.settle_color_profile(rule, working)?;
            self.everything_changed();
            return Ok(());
        }
        match rule {
            ProfileRule::Keep => {}
            ProfileRule::Convert => self.convert_color_profile(working)?,
            ProfileRule::Assign => self.assign_color_profile(working),
            ProfileRule::Leave => self.assign_color_profile(&ColorProfile::None),
        }
        Ok(())
    }

    /// For a new sprite that nothing has been done with.
    pub fn start_with_color_profile(&mut self, profile: ColorProfile) {
        self.state.sprite.color_profile = profile;
        self.everything_changed();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Color, Image, IccProfile, ProfileConversion, Sprite};

    const RED: Color = [255, 0, 0, 255];
    const GREEN: Color = [20, 200, 40, 128];

    fn wide() -> ColorProfile {
        ColorProfile::well_known().remove(0)
    }

    fn converted(color: Color) -> Color {
        ProfileConversion::new(&ColorProfile::Srgb, &wide(), false).unwrap().unwrap().color(color)
    }

    #[test]
    fn assigning_keeps_the_numbers() {
        let mut doc = Document::from_sprite(Sprite::from_image(Image::from_pixels(2, 1, vec![RED, GREEN])));
        doc.assign_color_profile(&ColorProfile::Srgb);
        assert!(!doc.can_undo());
        doc.assign_color_profile(&wide());
        assert_eq!(doc.sprite().color_profile(), &wide());
        assert_eq!(doc.sprite().flatten(0).pixels(), [RED, GREEN]);
        assert!(doc.is_modified());
        doc.undo();
        assert_eq!(doc.sprite().color_profile(), &ColorProfile::Srgb);
        assert!(!doc.can_undo());
        doc.redo();
        assert_eq!(doc.sprite().color_profile(), &wide());
    }

    #[test]
    fn converting_covers_everything_in_one_step() {
        let mut doc = Document::from_sprite(Sprite::from_image(Image::from_pixels(2, 1, vec![RED, GREEN])));
        doc.set_palette(&[RED, GREEN], false);
        doc.add_reference("", &Image::from_pixels(1, 1, vec![RED]));
        doc.add_frame(true);
        doc.separate_palette(&[1]);
        doc.set_palette(&[GREEN], false);
        let before = doc.sprite().clone();
        let steps = doc.step_count();
        doc.convert_color_profile(&wide()).unwrap();
        assert_eq!(doc.step_count(), steps + 1);
        let sprite = doc.sprite();
        assert_ne!(converted(RED), RED);
        for (layer, was) in sprite.layers().iter().zip(before.layers()) {
            for frame in 0..2 {
                let new: Vec<Color> = was.cel(frame).pixels().iter().map(|color| converted(*color)).collect();
                assert_eq!(layer.cel(frame).pixels(), new);
                assert!(layer.links(frame).eq(was.links(frame)));
            }
        }
        assert_eq!(sprite.palette_of(0)[..2], [RED, GREEN].map(converted));
        assert_eq!(sprite.palette_of(1), [converted(GREEN)]);
        doc.undo();
        assert_eq!(*doc.sprite(), before);
    }

    #[test]
    fn indexed_sprites_only_convert_their_palettes() {
        let mut doc = Document::from_sprite(Sprite::from_image(Image::from_pixels(2, 1, vec![RED, [9, 9, 200, 255]])));
        doc.set_palette(&[[0; 4], RED, [9, 9, 200, 255]], false);
        doc.convert_to_indexed();
        assert!(doc.sprite().is_indexed());
        let pixels = doc.sprite().layers()[0].cel(0).pixels().to_vec();
        let look = doc.sprite().flatten(0);
        doc.convert_color_profile(&wide()).unwrap();
        assert_eq!(doc.sprite().layers()[0].cel(0).pixels(), pixels);
        let new: Vec<Color> = look.pixels().iter().map(|color| converted(*color)).collect();
        assert_eq!(doc.sprite().flatten(0).pixels(), new);
    }

    #[test]
    fn rules_for_files_are_only_steps_later() {
        let mut doc = Document::from_sprite(Sprite::from_image(Image::from_pixels(1, 1, vec![RED])));
        doc.settle_color_profile(ProfileRule::Convert, &wide()).unwrap();
        assert_eq!(doc.sprite().flatten(0).pixels(), [converted(RED)]);
        assert!(!doc.can_undo() && !doc.is_modified());
        doc.rename_layer(0, "a");
        doc.settle_color_profile(ProfileRule::Leave, &wide()).unwrap();
        assert_eq!(doc.sprite().color_profile(), &ColorProfile::None);
        doc.undo();
        assert_eq!(doc.sprite().color_profile(), &wide());
    }

    #[test]
    fn tiles_are_converted_too() {
        let mut doc = Document::new(4, 4);
        doc.add_tilemap(None, 2, 2);
        doc.stamp(0, 0, 1, RED);
        doc.commit();
        assert_eq!(doc.sprite().tile_image(0, 1).get(0, 0), Some(RED));
        doc.convert_color_profile(&wide()).unwrap();
        assert_eq!(doc.sprite().tile_image(0, 1).get(0, 0), Some(converted(RED)));
        assert_eq!(doc.sprite().flatten(0).get(0, 0), Some(converted(RED)));
    }

    #[test]
    fn what_cannot_be_converted_stays() {
        let mut doc = Document::from_sprite(Sprite::from_image(Image::from_pixels(1, 1, vec![RED])));
        let broken = ColorProfile::Icc(IccProfile::new(vec![1; 300]));
        assert!(doc.convert_color_profile(&broken).is_err());
        assert!(!doc.can_undo());
        // It can still be said to be in it, and taken off again.
        doc.assign_color_profile(&broken);
        assert!(doc.convert_color_profile(&ColorProfile::Srgb).is_err());
        doc.convert_color_profile(&ColorProfile::None).unwrap();
        assert_eq!(doc.sprite().color_profile(), &ColorProfile::None);
        assert_eq!(doc.sprite().flatten(0).pixels(), [RED]);
    }
}
