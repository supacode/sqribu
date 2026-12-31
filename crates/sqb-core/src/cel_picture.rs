//! Small pictures of what is on single cels.

use crate::{Bounds, Color, Image, Region, Sprite, TRANSPARENT};

/// How many pixels in a row are mixed into one at most. More would take too long
/// with large sprites, and hardly look different.
const MIXED: u32 = 4;

impl Sprite {
    /// What one layer has on a frame, in plain colors and without its opacity. It
    /// is made smaller to fit into `most`, but never larger. If it is `cropped`,
    /// only the part with artwork shows, or for tilemaps, with tiles. None if
    /// there is nothing.
    pub fn cel_picture(&self, layer: usize, frame: usize, most: (u32, u32), cropped: bool) -> Option<Image> {
        let region = self.cel_region(layer, frame, cropped)?;
        let scale = |size: u32, most: u32| f64::from(most.max(1)) / f64::from(size);
        let scale = scale(region.width, most.0).min(scale(region.height, most.1)).min(1.0);
        let smaller = |size: u32| ((f64::from(size) * scale).round() as u32).max(1);
        let (width, height) = (smaller(region.width), smaller(region.height));
        // The pixels that make up one of the smaller ones.
        let parts = |at: u32, size: u32, all: u32| -> Vec<u32> {
            let start = |at: u32| (u64::from(at) * u64::from(all) / u64::from(size)) as u32;
            let (from, to) = (start(at), start(at + 1).max(start(at) + 1));
            let count = (to - from).min(MIXED);
            (0..count).map(|part| from + (2 * part + 1) * (to - from) / (2 * count)).collect()
        };
        let columns: Vec<_> = (0..width).map(|x| parts(x, width, region.width)).collect();
        let mut pixels = Vec::with_capacity(width as usize * height as usize);
        for y in 0..height {
            let rows = parts(y, height, region.height);
            for columns in &columns {
                let places = rows.iter().flat_map(|y| columns.iter().map(move |x| (region.x + x, region.y + y)));
                pixels.push(mix(places.map(|(x, y)| self.cel_color(layer, frame, x, y))));
            }
        }
        Some(Image::from_pixels(width, height, pixels))
    }

    /// The part of the sprite to show.
    fn cel_region(&self, index: usize, frame: usize, cropped: bool) -> Option<Region> {
        let layer = &self.layers[index];
        let cel = &layer.cels[frame];
        if layer.is_group() || cel.is_blank() {
            return None;
        }
        if !cropped {
            return Some(self.full_region());
        }
        let bounds = if layer.is_reference() {
            layer.area(frame).bounds()
        } else {
            let painted = Bounds::from(cel.painted_region()?);
            match layer.tileset().map(|index| &self.tilesets[index]) {
                Some(set) => {
                    let (width, height) = (set.tile_width as i32, set.tile_height as i32);
                    Bounds {
                        x: painted.x * width,
                        y: painted.y * height,
                        width: painted.width * width,
                        height: painted.height * height,
                    }
                }
                None => painted,
            }
        };
        let bounds = bounds.intersection(self.whole());
        (!bounds.is_empty()).then_some(Region {
            x: bounds.x as u32,
            y: bounds.y as u32,
            width: bounds.width as u32,
            height: bounds.height as u32,
        })
    }

    fn cel_color(&self, index: usize, frame: usize, x: u32, y: u32) -> Color {
        let layer = &self.layers[index];
        let pixel = if layer.is_reference() {
            let (area, image) = (layer.area(frame), &layer.cels[frame]);
            let part = |at: u32, start: f64, size: f64, count: u32| {
                ((f64::from(at) + 0.5 - start) / size * f64::from(count)).floor() as i32
            };
            image.get(part(x, area.x, area.width, image.width()), part(y, area.y, area.height, image.height()))
        } else {
            self.pixel_at(index, frame, x as i32, y as i32)
        };
        pixel.map_or(TRANSPARENT, |pixel| self.resolve_in(self.palette_of(frame), pixel))
    }
}

/// The average of some colors, of which the transparent ones have none.
fn mix(colors: impl Iterator<Item = Color>) -> Color {
    let (mut sum, mut alpha, mut count) = ([0_u32; 3], 0, 0);
    for [r, g, b, a] in colors {
        let a = u32::from(a);
        for (sum, channel) in std::iter::zip(&mut sum, [r, g, b]) {
            *sum += u32::from(channel) * a;
        }
        alpha += a;
        count += 1;
    }
    if alpha == 0 {
        return TRANSPARENT;
    }
    let [r, g, b] = sum.map(|sum| ((sum + alpha / 2) / alpha) as u8);
    [r, g, b, ((alpha + count / 2) / count) as u8]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Document;

    const RED: Color = [255, 0, 0, 255];
    const BLUE: Color = [0, 0, 255, 255];

    #[test]
    fn small_sprites_stay_as_they_are() {
        let mut doc = Document::new(4, 3);
        assert_eq!(doc.sprite().cel_picture(0, 0, (32, 32), false), None);
        doc.stamp(1, 1, 1, RED);
        doc.stamp(2, 2, 1, BLUE);
        doc.commit();
        let sprite = doc.sprite();
        assert_eq!(sprite.cel_picture(0, 0, (32, 32), false).as_ref(), Some(sprite.layers()[0].cel(0)));
        let cropped = sprite.cel_picture(0, 0, (32, 32), true).unwrap();
        assert_eq!((cropped.width(), cropped.pixels()), (2, &[RED, TRANSPARENT, TRANSPARENT, BLUE][..]));
        doc.group_layer();
        assert_eq!(doc.sprite().cel_picture(1, 0, (32, 32), false), None);
    }

    #[test]
    fn large_ones_are_mixed() {
        let mut doc = Document::new(64, 16);
        // Every other column on the left half.
        for x in (0..32).step_by(2) {
            doc.draw_shape(crate::Shape::Line, (x, 0), (x, 15), 1, false, RED);
        }
        doc.commit();
        let picture = doc.sprite().cel_picture(0, 0, (16, 16), false).unwrap();
        assert_eq!((picture.width(), picture.height()), (16, 4));
        assert_eq!((picture.get(0, 0), picture.get(8, 0)), (Some([255, 0, 0, 128]), Some(TRANSPARENT)));
        // Something very narrow still shows.
        let mut doc = Document::new(1000, 1);
        doc.stamp(500, 0, 1000, BLUE);
        let picture = doc.sprite().cel_picture(0, 0, (10, 10), false).unwrap();
        assert_eq!((picture.pixels(), picture.height()), (&[BLUE; 10][..], 1));
    }

    #[test]
    fn tilemaps_and_references() {
        let mut doc = Document::new(8, 8);
        doc.convert_to_indexed();
        doc.add_tilemap(None, 2, 2);
        let red = doc.sprite().pixel_for(RED, None);
        doc.stamp(5, 4, 1, red);
        doc.commit();
        let red = doc.sprite().resolve(red);
        let picture = doc.sprite().cel_picture(1, 0, (32, 32), true).unwrap();
        assert_eq!(picture.pixels(), [TRANSPARENT, red, TRANSPARENT, TRANSPARENT]);

        let mut doc = Document::new(8, 4);
        doc.add_reference("", &Image::from_pixels(1, 1, vec![BLUE]));
        doc.set_reference_area(crate::Area::new(-2.0, 1.0, 4.0, 2.0));
        let picture = |cropped| doc.sprite().cel_picture(0, 0, (32, 32), cropped).unwrap();
        let whole = picture(false);
        assert_eq!((whole.get(0, 0), whole.get(1, 2), whole.get(2, 2)), (Some(TRANSPARENT), Some(BLUE), Some(TRANSPARENT)));
        assert_eq!((picture(true).width(), picture(true).pixels()), (2, &[BLUE; 4][..]));
    }
}
