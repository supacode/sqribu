//! Where the artwork of a cel is.

use crate::{Area, Bounds, Sprite};

impl Sprite {
    /// The smallest rectangle around what a layer has on a frame, also past the
    /// edges of the sprite. `None` if there is nothing, and for groups. In a
    /// tilemap, whole tiles count.
    pub fn cel_area(&self, layer: usize, frame: usize) -> Option<Area> {
        let layer = &self.layers[layer];
        if layer.is_reference() {
            return Some(layer.area(frame));
        }
        let Bounds { x, y, width, height } = layer.cel(frame).painted_bounds()?;
        let (across, down) = match layer.tileset() {
            Some(tileset) => (self.tilesets[tileset].tile_width, self.tilesets[tileset].tile_height),
            None => (1, 1),
        };
        Some(Area {
            x: f64::from(x) * f64::from(across),
            y: f64::from(y) * f64::from(down),
            width: f64::from(width) * f64::from(across),
            height: f64::from(height) * f64::from(down),
        })
    }
}

#[cfg(test)]
mod tests {
    use crate::{Area, CelRange, Color, Document, Image};

    const RED: Color = [255, 0, 0, 255];

    fn area(doc: &Document) -> Option<[f64; 4]> {
        let area = doc.sprite().cel_area(doc.active_layer(), doc.active_frame());
        area.map(|Area { x, y, width, height }| [x, y, width, height])
    }

    #[test]
    fn it_goes_around_all_artwork() {
        let mut doc = Document::new(8, 8);
        assert_eq!(area(&doc), None);
        doc.stamp(2, 1, 1, RED);
        doc.stamp(6, 5, 1, RED);
        doc.commit();
        assert_eq!(area(&doc), Some([2.0, 1.0, 5.0, 5.0]));

        // Also around what is past the edges, on any side.
        let cel = CelRange::between((0, 0), (0, 0));
        let shift = doc.grab(&cel).unwrap();
        doc.shift(&shift, (4, 0));
        assert_eq!(area(&doc), Some([6.0, 1.0, 5.0, 5.0]));
        doc.shift(&shift, (0, -5));
        assert_eq!(area(&doc), Some([2.0, -4.0, 5.0, 5.0]));

        doc.add_frame(false);
        assert_eq!(area(&doc), None);
        doc.group_layer();
        doc.select_frame(0);
        doc.select_layer(1);
        assert_eq!(area(&doc), None);
    }

    #[test]
    fn tilemaps_go_by_tiles_and_references_by_their_place() {
        let mut doc = Document::new(16, 16);
        doc.add_tilemap(None, 4, 8);
        doc.set_tile_mode(false);
        doc.stamp(5, 9, 1, RED);
        doc.commit();
        assert_eq!(area(&doc), Some([4.0, 8.0, 4.0, 8.0]));
        doc.add_reference("photo", &Image::from_pixels(2, 1, vec![RED; 2]));
        assert_eq!(area(&doc), Some([0.0, 4.0, 16.0, 8.0]));
    }
}
