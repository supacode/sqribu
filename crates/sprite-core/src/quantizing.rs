//! Making a palette of what is visible, rather than of the artwork of each layer.

use std::collections::HashMap;

use crate::{Color, Document, MAX_INDEXED, Sprite, TRANSPARENT, palette_change::reduced};

impl Sprite {
    /// The colors of all frames, in the order in which they show up, or fewer that
    /// come close if there are more than `limit`. What is empty has the first place,
    /// unless a background is all there is; that is black without `alpha`.
    pub fn visible_colors(&self, limit: usize, alpha: bool) -> Vec<Color> {
        let is_solid = self.layers().len() == 1 && self.layers()[0].background;
        let mut places: HashMap<Color, usize> = HashMap::new();
        let mut counts: Vec<(Color, u64)> = Vec::new();
        for frame in 0..self.frames().len() {
            let image = self.flatten(frame);
            for run in image.pixels().chunk_by(|a, b| a == b) {
                let mut color = run[0];
                if color[3] == 0 {
                    continue;
                }
                if !alpha {
                    color[3] = 255;
                }
                let place = *places.entry(color).or_insert_with(|| {
                    counts.push((color, 0));
                    counts.len() - 1
                });
                counts[place].1 += run.len() as u64;
            }
        }
        let limit = limit.clamp(1, MAX_INDEXED);
        let empty = (!is_solid).then_some(if alpha { TRANSPARENT } else { [0, 0, 0, 255] });
        let rest = limit - usize::from(empty.is_some());
        let colors = if rest == 0 { Vec::new() } else { reduced(counts, rest) };
        empty.into_iter().chain(colors).collect()
    }
}

impl Document {
    /// Makes that the palette, or puts it in the place of some of its colors.
    pub fn palette_from_view(&mut self, limit: usize, alpha: bool, only: &[usize]) {
        self.commit();
        let mut palette = self.sprite().palette().to_vec();
        if only.is_empty() {
            palette = self.sprite().visible_colors(limit, alpha);
        } else {
            let colors = self.sprite().visible_colors(limit.min(only.len()), alpha);
            for (place, color) in only.iter().zip(colors) {
                if let Some(old) = palette.get_mut(*place) {
                    *old = color;
                }
            }
        }
        if !palette.is_empty() {
            self.set_palette(&palette, false);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Image;

    const RED: Color = [255, 0, 0, 255];
    const BLUE: Color = [0, 0, 255, 128];

    fn doc() -> Document {
        let image = Image::from_pixels(4, 1, vec![BLUE, TRANSPARENT, RED, RED]);
        Document::from_sprite(Sprite::from_image(image))
    }

    #[test]
    fn colors_come_in_their_order() {
        let mut doc = doc();
        doc.palette_from_view(256, true, &[]);
        assert_eq!(doc.sprite().palette(), [TRANSPARENT, BLUE, RED]);
        doc.palette_from_view(256, false, &[]);
        assert_eq!(doc.sprite().palette(), [[0, 0, 0, 255], [0, 0, 255, 255], RED]);
        assert_eq!(doc.sprite().visible_colors(1, true), [TRANSPARENT]);
        assert_eq!(doc.sprite().visible_colors(2, true).len(), 2);
        doc.make_background(0);
        assert!(!doc.sprite().visible_colors(9, true).contains(&TRANSPARENT));
        doc.add_layer();
        assert_eq!(doc.sprite().visible_colors(9, true)[0], TRANSPARENT);
    }

    #[test]
    fn some_colors_can_be_replaced() {
        let mut doc = doc();
        doc.set_palette(&[[1, 1, 1, 255], [2, 2, 2, 255], [3, 3, 3, 255]], false);
        doc.palette_from_view(256, true, &[1, 2, 9]);
        assert_eq!(doc.sprite().palette(), [[1, 1, 1, 255], TRANSPARENT, BLUE]);
    }
}
