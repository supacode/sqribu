//! Copying what is visible, and new sprites and layers from what was copied.

use std::sync::Arc;

use crate::{Bounds, Clip, Document, Image, LayerKind, MAX_LAYERS, Selection, Sprite, TRANSPARENT, document::Merge};

impl Clip {
    /// A sprite with nothing but this, with the palette of the one it is from.
    pub fn to_sprite(&self) -> Sprite {
        let pixels = self.indexed.as_ref().unwrap_or(&self.colors);
        let mut sprite = Sprite::from_image(pixels.clone());
        if let Some((palette, mode)) = &self.origin {
            sprite.palette = Arc::clone(palette);
            sprite.color_mode = *mode;
        }
        sprite
    }
}

impl Document {
    /// Whether there may be anything for [`Self::copy_merged`].
    pub fn can_copy_merged(&self) -> bool {
        let (sprite, frame) = (self.sprite(), self.active_frame());
        let mut layers = sprite.layers().iter().enumerate();
        layers.any(|(index, layer)| layer.is_artwork() && layer.cel(frame).has_inside() && sprite.is_visible(index))
    }

    /// What is selected of everything visible, or all of that. `None` if that is
    /// nothing. It is always made of pixels, also while placing tiles.
    pub fn copy_merged(&self) -> Option<Clip> {
        let sprite = self.sprite();
        let picture = sprite.merged_picture(self.active_frame());
        let painted = |x, y| picture.get(x, y).is_some_and(|pixel| pixel[3] != 0);
        let selection = match self.selected_cells() {
            Some(cells) => {
                let selection = cells.scaled(self.cell_size());
                Selection::from_fn(selection.bounds().intersection(sprite.whole()), |x, y| selection.contains(x, y))?
            }
            None => Selection::rect(Selection::from_fn(sprite.whole(), painted)?.bounds())?,
        };
        if !selection.pixels().any(|(x, y)| painted(x, y)) {
            return None;
        }
        let pixels = Image::from_fn(selection.bounds(), |x, y| {
            picture.get(x, y).filter(|_| selection.contains(x, y)).unwrap_or(TRANSPARENT)
        });
        Some(Clip {
            selection,
            colors: pixels.map(|pixel| sprite.resolve(pixel)),
            indexed: sprite.is_indexed().then_some(pixels),
            tiles: None,
            origin: Some((Arc::clone(&sprite.palette), sprite.color_mode())),
            placed: true,
        })
    }

    pub fn can_make_sprite(&self) -> bool {
        self.selection().is_some() && self.has_artwork()
    }

    /// A sprite with what is selected on the active layer, just large enough for
    /// it. A part of the background without holes is one there, too.
    pub fn sprite_from_selection(&self) -> Option<Sprite> {
        self.selection()?;
        let mut sprite = self.copy()?.to_sprite();
        let layer = self.active_layer();
        if self.sprite().is_background(layer) {
            sprite.layers[0].background = true;
            if sprite.has_proper_background() {
                sprite.layers[0].name.clone_from(&self.sprite().layers()[layer].name);
            } else {
                sprite.layers[0].background = false;
            }
        }
        Some(sprite)
    }

    /// The whole sprite with one layer, as by [`Self::flatten_layers`].
    pub fn flattened_sprite(&self) -> Sprite {
        let mut copy = Self::from_sprite(self.sprite().clone());
        copy.flatten_layers(false);
        copy.state.sprite
    }

    pub fn can_add_layer(&self) -> bool {
        self.sprite().layers().len() < MAX_LAYERS
    }

    /// Like [`Self::paste`], but onto a new layer above the active one. Tiles stay
    /// tiles if there is a tileset that has them. What does not fit on the canvas
    /// is kept past its edges.
    pub fn paste_as_layer(&mut self, clip: &Clip, view: Bounds) {
        if !self.can_add_layer() {
            return;
        }
        self.commit();
        let sprite = self.sprite();
        let tiles = clip.tiles.as_ref().and_then(|tiles| {
            let mut tilesets = self.active_tileset().into_iter().chain(0..sprite.tilesets().len());
            Some((tiles, tilesets.find(|tileset| tiles.fits(sprite, *tileset))?))
        });
        let (content, cells) = self.content_of(clip, tiles.map(|(tiles, _)| tiles), view);
        let (kind, name) = match tiles {
            Some((_, tileset)) => (LayerKind::Tilemap { tileset }, "Tilemap"),
            None => (LayerKind::Image, "Layer"),
        };
        // On other layers this makes no difference.
        self.tile_mode |= tiles.is_some();
        // The same kind of edit as placing it, so that it is one undo step.
        self.edit(Some(Merge::Float), |state| Self::insert(state, kind, name));
        let floating = self.float_above(&self.state, content);
        self.place(Arc::clone(&floating), &cells);
        let (size, corner) = ((self.active_cel().width(), self.active_cel().height()), cells.bounds());
        let whole = Image::placed(size, (corner.x, corner.y), &floating.content);
        if whole.has_outside() {
            self.state.sprite.layers[self.state.layer].cels[self.state.frame] = Arc::new(whole);
        }
        self.commit();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Color, Tile};

    const RED: Color = [255, 0, 0, 255];
    const BLUE: Color = [0, 0, 255, 255];
    const ALL: Bounds = Bounds { x: 0, y: 0, width: 8, height: 8 };

    fn select(doc: &mut Document, from: (i32, i32), to: (i32, i32)) {
        doc.select(doc.rectangle(from, to));
        doc.commit();
    }

    /// Red at 1, 1 with blue next to it on the layer above.
    fn two_layers() -> Document {
        let mut doc = Document::new(8, 8);
        doc.stamp(1, 1, 1, RED);
        doc.add_layer();
        doc.stamp(2, 1, 1, BLUE);
        doc.commit();
        doc
    }

    #[test]
    fn copying_what_is_visible() {
        let mut doc = two_layers();
        let clip = doc.copy_merged().unwrap();
        assert_eq!(clip.image().pixels(), [RED, BLUE]);
        select(&mut doc, (0, 0), (1, 1));
        let clip = doc.copy_merged().unwrap();
        assert_eq!(clip.image().pixels(), [TRANSPARENT, TRANSPARENT, TRANSPARENT, RED]);
        select(&mut doc, (5, 5), (6, 6));
        assert!(doc.copy_merged().is_none());
        doc.select(None);

        // Locked ones show, hidden ones do not. The active one may be a group.
        doc.toggle_layer_locked(0);
        doc.toggle_layer_visible(1);
        doc.group_layers(&[0]);
        assert_eq!(doc.copy_merged().unwrap().image().pixels(), [RED]);
        doc.toggle_layer_visible(1);
        assert!(!doc.can_copy_merged() && doc.copy_merged().is_none());
    }

    #[test]
    fn merged_copies_keep_palette_entries_and_leave_tiles() {
        let mut doc = Document::new(8, 8);
        doc.convert_to_indexed();
        let first = doc.add_palette_color([1, 2, 3, 255]).unwrap();
        let second = doc.add_palette_color([1, 2, 3, 255]).unwrap();
        assert_ne!(first, second);
        doc.stamp(0, 0, 1, doc.sprite().pixel_for([1, 2, 3, 255], Some(second)));
        doc.add_tilemap(None, 4, 4);
        doc.stamp(4, 0, 1, doc.sprite().pixel_for([1, 2, 3, 255], Some(first)));
        doc.commit();
        doc.set_tile_mode(true);
        select(&mut doc, (0, 0), (1, 0));
        let sprite = doc.copy_merged().unwrap().to_sprite();
        assert!(sprite.is_indexed() && sprite.palette() == doc.sprite().palette());
        assert_eq!((sprite.width(), sprite.height()), (8, 4));
        assert_eq!([0, 4].map(|x| sprite.index_at(0, 0, x, 0)), [Some(second), Some(first)]);
    }

    #[test]
    fn sprites_from_what_is_selected() {
        let mut doc = two_layers();
        assert!(!doc.can_make_sprite() && doc.sprite_from_selection().is_none());
        select(&mut doc, (2, 1), (4, 9));
        let sprite = doc.sprite_from_selection().unwrap();
        assert_eq!((sprite.width(), sprite.height(), sprite.layers().len()), (3, 7, 1));
        assert_eq!(sprite.color_at(0, 0, 0), Some(BLUE));

        doc.select_layer(0);
        doc.make_background(0);
        select(&mut doc, (1, 1), (2, 2));
        let sprite = doc.sprite_from_selection().unwrap();
        assert!(sprite.has_background() && sprite.layers()[0].name == "Background");
        assert_eq!(sprite.color_at(0, 0, 0), Some(RED));
        doc.select(doc.ellipse((0, 0), (4, 4)));
        assert!(!doc.sprite_from_selection().unwrap().has_background());
        // Images from elsewhere have no palette.
        let clip = Clip::from_image(Image::from_pixels(1, 1, vec![RED]));
        assert_eq!(clip.to_sprite(), Sprite::from_image(Image::from_pixels(1, 1, vec![RED])));
    }

    #[test]
    fn flattened_copies() {
        let doc = two_layers();
        let flat = doc.flattened_sprite();
        assert_eq!((flat.layers().len(), doc.sprite().layers().len()), (1, 2));
        assert_eq!(flat.flatten(0), doc.sprite().flatten(0));
    }

    #[test]
    fn pasting_onto_a_new_layer() {
        let mut doc = two_layers();
        select(&mut doc, (2, 1), (2, 1));
        let clip = doc.copy().unwrap();
        doc.select_layer(0);
        doc.toggle_layer_locked(0);
        let before = doc.sprite().clone();
        doc.paste_as_layer(&clip, ALL);
        assert_eq!((doc.active_layer(), doc.sprite().layers().len()), (1, 3));
        assert_eq!(doc.active_cel().get(2, 1), Some(BLUE));
        // It can be moved right away.
        doc.nudge((3, 0));
        assert_eq!([2, 5].map(|x| doc.active_cel().get(x, 1).unwrap()), [TRANSPARENT, BLUE]);
        doc.undo();
        doc.undo();
        assert_eq!((doc.sprite(), doc.active_layer()), (&before, 0));

        // Nothing of something larger is lost.
        let large = Clip::from_image(Image::from_pixels(12, 1, vec![RED; 12]));
        doc.paste_as_layer(&large, ALL);
        assert_eq!(doc.active_cel().painted_anywhere(), 12);
        assert!((0..8).all(|x| doc.active_cel().get(x, 3) == Some(RED)));
    }

    #[test]
    fn tiles_stay_tiles_on_a_new_layer() {
        let mut doc = Document::new(8, 8);
        doc.add_tilemap(None, 4, 4);
        doc.stamp(4, 4, 1, RED);
        doc.commit();
        doc.set_tile_mode(true);
        select(&mut doc, (1, 1), (1, 1));
        let clip = doc.copy().unwrap();
        doc.select_layer(0);
        doc.paste_as_layer(&clip, ALL);
        assert_eq!(doc.sprite().layers()[1].tileset(), Some(0));
        let tile = doc.sprite().tile_at(1, 0, 4, 4).unwrap();
        assert!(tile != Tile::EMPTY && doc.places_tiles());
        assert_eq!(doc.sprite().tilesets()[0].tiles().len(), 2);
        doc.undo();
        assert_eq!(doc.sprite().layers().len(), 2);

        // Without the tileset, they are pixels.
        let mut other = Document::new(8, 8);
        other.paste_as_layer(&clip, ALL);
        assert_eq!(other.sprite().layers()[1].tileset(), None);
        assert_eq!(other.sprite().color_at(0, 4, 4), Some(RED));
    }
}
