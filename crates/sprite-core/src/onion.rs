use crate::{BlendMode, Color, Image, Sprite, TRANSPARENT, blend::blend, blend::scale_u8};

/// The tints of the frames before and after.
pub const BEFORE: Color = [255, 40, 60, 255];
pub const AFTER: Color = [40, 100, 255, 255];
/// How much of the tint there is, out of 255.
const TINT: u8 = 150;

/// How the frames around the active one shine through.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OnionSkin {
    /// How many frames to show on each side.
    pub before: usize,
    pub after: usize,
    /// Of the closest frames.
    pub opacity: u8,
    /// How much fainter each one further away is than the one before, in percent.
    pub fade: u8,
    /// Whether earlier frames are red and later ones blue.
    pub tint: bool,
}

impl Default for OnionSkin {
    fn default() -> Self {
        Self {
            before: 1,
            after: 1,
            opacity: 128,
            fade: 50,
            tint: true,
        }
    }
}

impl OnionSkin {
    /// Of a frame at some distance.
    fn opacity_at(&self, distance: usize) -> u8 {
        let kept = 1.0 - f32::from(self.fade.min(100)) / 100.0;
        (f32::from(self.opacity) * kept.powi(distance as i32 - 1)).round() as u8
    }
}

impl Sprite {
    /// The sprite with everything hidden but one layer, or group.
    pub fn only_layer(&self, layer: usize) -> Self {
        let mut sprite = self.clone();
        let shown = self.contents(layer).start..=layer;
        let parents: Vec<usize> = self.parents(layer).collect();
        for (i, other) in sprite.layers.iter_mut().enumerate() {
            other.visible &= shown.contains(&i) || parents.contains(&i);
        }
        sprite
    }

    /// The frames around `frame`, merged into one picture. `None` if there are
    /// none. The background is left out, as nothing would shine through it.
    pub fn onion_skin(&self, frame: usize, skin: &OnionSkin) -> Option<Image> {
        let mut sprite = self.clone();
        sprite.layers[0].visible &= !self.has_background();
        let mut picture: Option<Vec<Color>> = None;
        // The closest ones go on top.
        for distance in (1..=skin.before.max(skin.after)).rev() {
            let later = Some(frame + distance).filter(|i| *i < self.frames().len());
            let earlier = frame.checked_sub(distance);
            for (other, count, tint) in [(later, skin.after, AFTER), (earlier, skin.before, BEFORE)]
            {
                let Some(other) = other.filter(|_| distance <= count) else {
                    continue;
                };
                let opacity = skin.opacity_at(distance);
                let image = sprite.flatten(other);
                let picture =
                    picture.get_or_insert_with(|| vec![TRANSPARENT; image.pixels().len()]);
                for (under, color) in picture.iter_mut().zip(image.pixels()) {
                    if color[3] == 0 {
                        continue;
                    }
                    let mut color = *color;
                    if skin.tint {
                        let alpha = color[3];
                        color[3] = 255;
                        color = blend(color, tint, TINT, BlendMode::Normal);
                        color[3] = alpha;
                    }
                    color[3] = scale_u8(color[3], opacity);
                    *under = blend(*under, color, 255, BlendMode::Normal);
                }
            }
        }
        Some(Image::from_pixels(self.width(), self.height(), picture?))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Document;

    #[test]
    fn frames_further_away_are_fainter() {
        let at = |fade| [1, 2, 3, 4].map(|distance| OnionSkin { opacity: 200, fade, ..Default::default() }.opacity_at(distance));
        assert_eq!(at(50), [200, 100, 50, 25]);
        assert_eq!(at(10), [200, 180, 162, 146]);
        assert_eq!(at(0), [200; 4]);
        assert_eq!(at(100), [200, 0, 0, 0]);
    }

    #[test]
    fn neighbors_shine_through() {
        // Frame n has a white pixel at x = n, and all have one at x = 7.
        let mut doc = Document::new(8, 1);
        for x in 0..5 {
            if x > 0 {
                doc.add_frame(false);
            }
            doc.stamp(x, 0, 1, [255; 4]);
        }
        doc.add_layer();
        for frame in 0..5 {
            doc.select_frame(frame);
            doc.stamp(7, 0, 1, [255; 4]);
        }
        doc.commit();
        let skin = OnionSkin {
            before: 2,
            after: 1,
            opacity: 200,
            fade: 50,
            tint: true,
        };
        let row = |sprite: &Sprite, frame, skin| {
            let image = sprite.onion_skin(frame, &skin).unwrap();
            image.pixels().to_vec()
        };
        let picture = row(doc.sprite(), 2, skin);
        assert_eq!([0, 1, 2, 3, 4].map(|x: usize| picture[x][3]), [100, 200, 0, 200, 0]);
        let ([r, _, b, _], [r2, _, b2, _]) = (picture[1], picture[3]);
        assert!(r > b && b2 > r2);
        let plain = row(doc.sprite(), 2, OnionSkin { tint: false, ..skin });
        assert_eq!(plain[1], [255, 255, 255, 200]);
        let bottom = row(&doc.sprite().only_layer(0), 2, skin);
        assert_eq!((bottom[1][3], bottom[7][3]), (200, 0));

        assert_eq!(row(doc.sprite(), 0, skin)[1][3], 200);
        let none = OnionSkin { after: 0, ..skin };
        assert!(doc.sprite().onion_skin(0, &none).is_none());
    }
}
