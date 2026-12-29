//! The colour being picked, as more than what fits into its pixels.

use sprite_core::{
    HueModel,
    hue::{from_hue, hsl_to_hsv, hsv_to_hsl, to_hue},
};

/// Remembers hue and saturation, which greys, black and white cannot store in RGB.
/// Hues are in degrees, everything else is `0.0..=1.0`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct Shade {
    hsv: [f64; 3],
    hsl: [f64; 3],
}

impl Shade {
    pub(super) fn hsv(&self) -> [f64; 3] {
        self.hsv
    }

    pub(super) fn hsl(&self) -> [f64; 3] {
        self.hsl
    }

    pub(super) fn rgb(&self) -> [u8; 3] {
        from_hsv(self.hsv)
    }

    /// Takes over a colour, except for what it does not say.
    pub(super) fn set_rgb(&mut self, rgb: [u8; 3]) {
        let mut hsv = to_hue(rgb, HueModel::Hsv);
        if hsv[1] == 0.0 {
            hsv[0] = self.hsv[0];
        }
        let hsl = to_hue(rgb, HueModel::Hsl);
        self.hsl = [hsv[0], self.hsl_saturation(hsl), hsl[2]];
        self.hsv = [hsv[0], self.hsv_saturation(hsv), hsv[2]];
    }

    pub(super) fn set_hsv(&mut self, hsv: [f64; 3]) {
        let hsl = hsv_to_hsl(hsv);
        self.hsl = [hsl[0], self.hsl_saturation(hsl), hsl[2]];
        self.hsv = hsv;
    }

    pub(super) fn set_hsl(&mut self, hsl: [f64; 3]) {
        let hsv = hsl_to_hsv(hsl);
        self.hsv = [hsv[0], self.hsv_saturation(hsv), hsv[2]];
        self.hsl = hsl;
    }

    /// Black has no saturation: reuse the previous one.
    fn hsv_saturation(&self, [_, saturation, value]: [f64; 3]) -> f64 {
        if value <= 0.0 { self.hsv[1] } else { saturation }
    }

    /// Neither has white, when it is about lightness.
    fn hsl_saturation(&self, [_, saturation, lightness]: [f64; 3]) -> f64 {
        let lost = lightness <= 0.0 || lightness >= 1.0;
        if lost { self.hsl[1] } else { saturation }
    }
}

pub(super) fn from_hsv(hsv: [f64; 3]) -> [u8; 3] {
    from_hue(hsv, HueModel::Hsv)
}

pub(super) fn from_hsl(hsl: [f64; 3]) -> [u8; 3] {
    from_hue(hsl, HueModel::Hsl)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hue_and_saturation_survive_grey_black_and_white() {
        let mut shade = Shade::default();
        shade.set_hsv([216.0, 0.8, 0.5]);
        let hsl = shade.hsl()[1];
        shade.set_rgb([0; 3]);
        assert_eq!(shade.hsv(), [216.0, 0.8, 0.0]);
        assert_eq!(shade.hsl(), [216.0, hsl, 0.0]);
        shade.set_rgb([255; 3]);
        assert_eq!(shade.hsv(), [216.0, 0.0, 1.0]);
        assert_eq!(shade.hsl(), [216.0, hsl, 1.0]);
        shade.set_rgb([51; 3]);
        assert_eq!(shade.hsv(), [216.0, 0.0, 0.2]);
        assert_eq!(shade.hsl(), [216.0, 0.0, 0.2]);
    }

    #[test]
    fn lightness_and_value_go_to_the_ends_and_back() {
        let mut shade = Shade::default();
        shade.set_hsl([30.0, 0.6, 0.5]);
        let rgb = shade.rgb();
        for end in [0.0, 1.0] {
            shade.set_hsl([30.0, 0.6, end]);
            shade.set_hsl([shade.hsl()[0], shade.hsl()[1], 0.5]);
            assert_eq!(shade.rgb(), rgb);
        }
        let [hue, saturation, value] = shade.hsv();
        shade.set_hsv([hue, saturation, 0.0]);
        shade.set_hsv([shade.hsv()[0], shade.hsv()[1], value]);
        assert_eq!(shade.rgb(), rgb);
    }
}
