//! The palette entry that means transparent, on the background. That has no holes,
//! so there it is a color like any other. Pixels with it are the only ones that
//! name this entry, as empty ones have no color at all.

use std::{collections::{HashMap, HashSet}, sync::Arc};

use crate::{
    Color, ColorMode, Document, Image, LayerKind, MAX_INDEXED, Pixel, Sprite, background::solid,
    color_mode::index_pixel,
};

impl Image {
    fn has(&self, wanted: Pixel) -> bool {
        self.sheets().flatten().any(|pixel| *pixel == wanted)
    }
}

impl Sprite {
    /// The images that have to do without it. Holding on to them tells which ones
    /// have changed since.
    pub(crate) fn images_with_holes(&self) -> Vec<Arc<Image>> {
        if !self.is_indexed() {
            return Vec::new();
        }
        let layers = self.layers.iter().filter(|layer| layer.kind == LayerKind::Image && !layer.background);
        let tiles = self.tilesets.iter().flat_map(|tileset| &tileset.tiles);
        layers.flat_map(|layer| layer.cels.iter()).chain(tiles).cloned().collect()
    }

    /// Gives artwork that has got off the background another entry of the same
    /// color, which is added if there is room. The `known` images are fine.
    pub(crate) fn settle_solid_index(&mut self, known: &[Arc<Image>]) {
        let ColorMode::Indexed { transparent } = self.color_mode else {
            return;
        };
        let wanted = index_pixel(transparent);
        let mut seen: HashSet<*const Image> = known.iter().map(Arc::as_ptr).collect();
        let images = self.images_with_holes();
        let changed = images.iter().filter(|image| seen.insert(Arc::as_ptr(image)));
        let found: HashSet<*const Image> = changed.filter(|image| image.has(wanted)).map(Arc::as_ptr).collect();
        if found.is_empty() {
            return;
        }
        let mut others: HashMap<usize, Pixel> = HashMap::new();
        let mut done: HashMap<(*const Image, usize), Arc<Image>> = HashMap::new();
        let palettes: Vec<usize> = self.frames.iter().map(|frame| frame.palette).collect();
        let mut layers = std::mem::take(&mut self.layers);
        let mut tilesets = std::mem::take(&mut self.tilesets);
        let mut changed = |image: &Arc<Image>, palette: usize| {
            if !found.contains(&Arc::as_ptr(image)) {
                return Arc::clone(image);
            }
            let other = *others.entry(palette).or_insert_with(|| self.solid_entry(palette, transparent));
            let make = || Arc::new(image.map(|pixel| if pixel == wanted { other } else { pixel }));
            Arc::clone(done.entry((Arc::as_ptr(image), palette)).or_insert_with(make))
        };
        for layer in layers.iter_mut().filter(|layer| layer.kind == LayerKind::Image && !layer.background) {
            layer.cels.map_frames(|frame, image| changed(image, palettes[frame]));
        }
        for tile in tilesets.iter_mut().flat_map(|tileset| &mut tileset.tiles) {
            // They only come from what has just been drawn.
            *tile = changed(tile, palettes[0]);
        }
        (self.layers, self.tilesets) = (layers, tilesets);
    }

    /// An entry of a palette that looks like the transparent one does on the background.
    fn solid_entry(&mut self, number: usize, transparent: u8) -> Pixel {
        let palette = Arc::clone(self.colors(number).0);
        let color = solid(palette.get(usize::from(transparent)).copied().unwrap_or_default());
        let pixel = self.pixel_in(&palette, color, None);
        if (pixel[3] != 0 && self.resolve_in(&palette, pixel) == color) || palette.len() >= MAX_INDEXED {
            return pixel;
        }
        self.extend_palette(number, color);
        index_pixel(palette.len() as u8)
    }

    /// The pixel that draws a color on a layer. `index` settles which entry of the
    /// palette when several look the same. On the background, that can be any.
    pub(crate) fn pixel_on(&self, layer: usize, color: Color, index: Option<usize>) -> Pixel {
        if let (true, Some(index), ColorMode::Indexed { transparent }) = (self.is_background(layer), index, self.color_mode)
            && index == usize::from(transparent)
            && self.resolve(index_pixel(transparent)) == color
        {
            return index_pixel(transparent);
        }
        self.pixel_for(color, index)
    }
}

impl Document {
    /// The pixel that draws a color on the active layer, see [`Sprite::pixel_for`].
    pub fn pixel_for(&self, color: Color, index: Option<usize>) -> Pixel {
        self.sprite().pixel_on(self.active_layer(), color, index)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Bounds, CelRange, Selection, SpriteProperties, TRANSPARENT, decode_aseprite, encode_aseprite};

    const RED: Color = [200, 40, 30, 255];
    const WHITE: Color = [255; 4];
    const BLUE: Color = [30, 40, 200, 255];
    const HIDDEN: Pixel = [1, 0, 0, 255];

    /// A white background whose first pixel is red, which is the entry that means
    /// transparent, and an empty layer above.
    fn sample() -> Document {
        let pixels = vec![HIDDEN, [0, 0, 0, 255], [0, 0, 0, 255], [0, 0, 0, 255]];
        let mut sprite = Sprite::from_image(Image::from_pixels(4, 1, pixels));
        sprite.palette = [WHITE, RED].into();
        sprite.color_mode = ColorMode::Indexed { transparent: 1 };
        sprite.layers[0].background = true;
        let mut doc = Document::from_sprite(sprite);
        doc.add_layer();
        doc
    }

    fn row(doc: &Document) -> Vec<Color> {
        doc.sprite().flatten(doc.active_frame()).pixels().to_vec()
    }

    fn pixel(doc: &Document, layer: usize) -> Pixel {
        doc.sprite().layers()[layer].cel(0).pixels()[0]
    }

    #[test]
    fn files_keep_it() {
        let doc = sample();
        assert_eq!(row(&doc), [RED, WHITE, WHITE, WHITE]);
        let loaded = decode_aseprite(&encode_aseprite(doc.sprite())).unwrap();
        assert!(loaded.unsupported.is_empty(), "{:?}", loaded.unsupported);
        assert_eq!(loaded.sprite, *doc.sprite());
    }

    #[test]
    fn other_layers_get_an_entry_of_their_own() {
        let mut doc = sample();
        doc.duplicate_layers(&[0]);
        assert_eq!(doc.sprite().palette(), [WHITE, RED, RED]);
        assert_eq!((pixel(&doc, 0), pixel(&doc, 1)), (HIDDEN, [2, 0, 0, 255]));
        assert_eq!(row(&doc), [RED, WHITE, WHITE, WHITE]);
        doc.undo();
        assert_eq!(doc.sprite().palette(), [WHITE, RED]);
        doc.select_layer(0);
        doc.free_background();
        assert_eq!((pixel(&doc, 0), row(&doc)[0]), ([2, 0, 0, 255], RED));
        // Without any room it is the closest one.
        let mut doc = sample();
        let mut palette = vec![BLUE; 256];
        (palette[0], palette[1]) = (WHITE, RED);
        let mut full = doc.sprite().clone();
        full.palette = palette.into();
        doc.replace_sprite(full);
        doc.select_layer(0);
        doc.free_background();
        assert_eq!((row(&doc)[0], doc.sprite().palette().len()), (BLUE, 256));
    }

    #[test]
    fn it_can_be_drawn_and_pasted_on_the_background() {
        let mut doc = sample();
        assert_eq!(doc.pixel_for(RED, Some(1)), [0, 0, 0, 255]);
        doc.select_layer(0);
        assert_eq!(doc.pixel_for(RED, Some(1)), HIDDEN);
        doc.stamp(3, 0, 1, HIDDEN);
        doc.commit();
        assert_eq!(row(&doc), [RED, WHITE, WHITE, RED]);
        doc.select(Selection::rect(Bounds { x: 0, y: 0, width: 1, height: 1 }));
        let clip = doc.copy().unwrap();
        doc.select(None);
        doc.paste(&clip, Bounds { x: 1, y: 0, width: 1, height: 1 });
        doc.commit();
        assert!(doc.sprite().layers()[0].cel(0).pixels().iter().filter(|pixel| **pixel == HIDDEN).count() >= 2);
        assert_eq!(doc.sprite().palette(), [WHITE, RED]);
    }

    #[test]
    fn changing_the_palette_keeps_the_look() {
        let before = row(&sample());
        for index in [0, 2] {
            let mut doc = sample();
            doc.add_palette_color(BLUE);
            let new = SpriteProperties { transparent: Some(index), ..doc.sprite().properties() };
            doc.set_sprite_properties(new);
            assert_eq!((row(&doc), doc.sprite().properties().transparent), (before.clone(), Some(index)));
        }
        let mut doc = sample();
        doc.add_palette_color(BLUE);
        doc.reverse_palette();
        assert_eq!(row(&doc), before);
        doc.convert_to_rgb();
        assert_eq!(row(&doc), before);
        // Changing its color changes the background.
        let mut doc = sample();
        doc.set_palette_color(1, BLUE);
        assert_eq!(row(&doc), [BLUE, WHITE, WHITE, WHITE]);
        // It has no holes, even if that color has.
        doc.set_palette_color(1, TRANSPARENT);
        assert_eq!(row(&doc)[0], [0, 0, 0, 255]);
        doc.set_palette_color(0, BLUE);
        doc.remap_artwork();
        assert_eq!(pixel(&doc, 0), HIDDEN);
    }

    #[test]
    fn tilemaps_and_frames_with_it() {
        let mut doc = sample();
        doc.add_frame(true);
        doc.duplicate_cels(&CelRange::between((0, 0), (0, 0)), false);
        doc.select_layer(0);
        doc.free_background();
        doc.convert_to_tilemap(0, None, 2, 1).unwrap();
        for frame in 0..doc.sprite().frames().len() {
            assert_eq!(doc.sprite().flatten(frame).pixels()[0], RED);
        }
    }

    #[test]
    fn images_of_it_look_the_same() {
        let doc = sample();
        let stills = crate::Stills::new(doc.sprite(), None, crate::PixelShape::Square);
        let file = stills.file(0, crate::StillScale::default(), crate::ImageFormat::Png).unwrap();
        assert!(!file.lost_palette);
        let (_, loaded) = crate::decode_image(&file.bytes, "png").unwrap();
        assert_eq!(loaded.sprite.flatten(0).pixels(), row(&doc));
        let gif = crate::encode_gif(doc.sprite(), &[0], &crate::GifOptions::default()).unwrap();
        let (_, loaded) = crate::decode_image(&gif, "gif").unwrap();
        assert_eq!(loaded.sprite.flatten(0).pixels(), row(&doc));
    }
}
