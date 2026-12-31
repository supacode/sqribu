//! What a slice shows over time, as a sprite of its own.

use crate::{Bounds, CanvasError, Sprite};

impl Sprite {
    /// Cuts out the part in a slice, on frames in any order. That is as large as
    /// the slice ever gets on them, and follows it if it moves. The frames have
    /// to be ones on which there is something of the slice.
    pub fn along_slice(&self, slice: usize, frames: &[usize]) -> Result<Self, CanvasError> {
        let places: Vec<Bounds> = frames
            .iter()
            .filter_map(|frame| self.slices[slice].visible_key(*frame))
            .map(|key| key.bounds)
            .collect();
        let taken = self.with_frames(frames);
        if places.iter().all(|place| *place == places[0]) {
            return taken.with_canvas(places[0], false);
        }

        let largest = |side: fn(&Bounds) -> i32| places.iter().map(side).max().unwrap_or(1);
        let whole = Bounds { x: 0, y: 0, width: largest(|b| b.width), height: largest(|b| b.height) };
        // Cells of a tilemap can't follow it.
        let plain = taken.without_tilemaps();
        let mut result = plain.with_canvas(whole, true)?;
        for (frame, place) in places.iter().enumerate() {
            let part = plain.with_frames(&[frame]).with_canvas(*place, true)?.with_canvas(whole, true)?;
            for (layer, source) in std::iter::zip(&mut result.layers, &part.layers) {
                layer.cels.put(&source.cels, 0..=0, frame, false);
            }
        }
        result.layers.iter_mut().for_each(|layer| layer.cels.tidy());
        // They would have to move the other way.
        result.slices.clear();
        Ok(result)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Document, TRANSPARENT};

    #[test]
    fn it_follows_the_slice() {
        let red = [255, 0, 0, 255];
        let mut doc = Document::new(8, 8);
        doc.stamp(1, 1, 1, red);
        doc.commit();
        doc.add_frame(false);
        doc.stamp(5, 5, 1, red);
        doc.commit();
        let slice = doc.add_slice(Bounds { x: 1, y: 1, width: 2, height: 2 });
        let same = doc.sprite().along_slice(slice, &[0, 1]).unwrap();
        assert_eq!((same.width(), same.height(), same.slices().len()), (2, 2, 1));

        doc.select_frame(1);
        doc.add_slice_key(slice);
        let key = *doc.sprite().slices()[slice].key(1).unwrap();
        doc.set_slice_key(slice, crate::SliceKey { bounds: Bounds { x: 5, y: 5, width: 1, height: 3 }, ..key });
        let moving = doc.sprite().along_slice(slice, &[1, 0, 1]).unwrap();
        assert_eq!((moving.width(), moving.height(), moving.frames().len()), (2, 3, 3));
        for frame in 0..3 {
            let image = moving.flatten(frame);
            assert_eq!(image.get(0, 0), Some(red));
            assert_eq!(image.pixels().iter().filter(|pixel| **pixel != TRANSPARENT).count(), 1);
        }
    }
}
