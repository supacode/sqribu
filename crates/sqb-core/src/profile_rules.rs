//! What to do about the color profile of a file that is being opened.

use crate::{ColorProfile, ProfileError, Sprite};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProfileRule {
    /// Goes by what the file says.
    Keep,
    /// Changes the numbers of the colors to the working profile.
    Convert,
    /// Takes the numbers for ones of the working profile.
    Assign,
    /// Shows the numbers as they are, without any profile.
    Leave,
}

impl Sprite {
    /// If converting fails, the profile stays as it was.
    pub fn settle_color_profile(&mut self, rule: ProfileRule, working: &ColorProfile) -> Result<(), ProfileError> {
        match rule {
            ProfileRule::Keep => {}
            ProfileRule::Convert => self.convert_color_profile(working)?,
            ProfileRule::Assign => self.color_profile = working.clone(),
            ProfileRule::Leave => self.color_profile = ColorProfile::None,
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{IccProfile, Image};

    #[test]
    fn files_go_by_the_rules() {
        let wide = ColorProfile::well_known().remove(0);
        let red = [255, 0, 0, 255];
        let mut before = Sprite::from_image(Image::from_pixels(1, 1, vec![red]));
        before.set_color_profile(wide.clone());
        let after = |rule| {
            let mut sprite = before.clone();
            sprite.settle_color_profile(rule, &ColorProfile::well_known()[1]).unwrap();
            (sprite.color_profile().name(), sprite.flatten(0).pixels()[0] == red)
        };
        assert_eq!(after(ProfileRule::Keep), (wide.name(), true));
        assert_eq!(after(ProfileRule::Convert), ("Adobe RGB (1998)".into(), false));
        assert_eq!(after(ProfileRule::Assign), ("Adobe RGB (1998)".into(), true));
        assert_eq!(after(ProfileRule::Leave), ("None".into(), true));

        let broken = ColorProfile::Icc(IccProfile::new(vec![3; 200]));
        before.set_color_profile(broken.clone());
        assert!(before.settle_color_profile(ProfileRule::Convert, &ColorProfile::Srgb).is_err());
        assert_eq!(before.color_profile(), &broken);
    }
}
