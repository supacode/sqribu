//! Turning several layers into one, and artwork into a new layer.

use std::{collections::HashMap, sync::Arc};

use crate::{
    BlendMode, Bounds, CelRange, Document, Image, Layer, LayerKind, MAX_LAYERS, Pixel, Selection, Sprite,
    TRANSPARENT, canvas::picture_of, cels::Cels, document::new_layer, image::reachable, layers::raise,
};

impl Sprite {
    /// Only some layers, without anything around them. What is chosen shows,
    /// whether it does now or not. Tilemaps become plain layers. What is clipped to
    /// something else is cut to its shape, unless that goes for all of them.
    pub(crate) fn part(&self, tops: &[usize]) -> Self {
        let mut part = self.clone();
        let whole = self.common_base(tops).is_some();
        let mut all = tops.to_vec();
        for top in tops {
            part.layers[*top].visible = true;
            match self.base_of(*top) {
                Some(base) if !whole => {
                    part.layers[base].visible = true;
                    if !tops.contains(&base) && !all.contains(&base) {
                        part.layers[base].only_shape = true;
                        all.push(base);
                    }
                }
                _ => part.layers[*top].clipped = false,
            }
        }
        raise(&mut part, &all, 0);
        let within = self.with_contents(&all);
        let mut chosen = within.iter();
        part.layers.retain(|_| chosen.next() == Some(&true));
        let size = (self.width, self.height);
        for layer in &mut part.layers {
            if let Some(tileset) = layer.tileset() {
                let set = &self.tilesets[tileset];
                for cel in layer.cels.iter_mut() {
                    *cel = Arc::new(picture_of(set, cel, size));
                }
                layer.kind = LayerKind::Image;
            }
        }
        part
    }

    /// The same picture with plain layers instead of tilemaps. The hidden ones are
    /// still there, as they count for the order that cels are drawn in.
    pub(crate) fn without_tilemaps(&self) -> Self {
        let all: Vec<usize> = (0..self.layers.len()).filter(|layer| self.layers[*layer].level == 0).collect();
        let mut plain = self.part(&all);
        for (layer, original) in std::iter::zip(&mut plain.layers, &self.layers) {
            layer.visible = original.visible;
        }
        plain
    }

    /// The layers that make up what is visible.
    pub(crate) fn shown_layers(&self) -> Vec<usize> {
        let visible = |layer: &usize| self.is_visible(*layer) && self.layers[*layer].is_artwork();
        (0..self.layers.len()).filter(visible).collect()
    }

    /// All that is visible on a frame, as pixels for this sprite.
    pub(crate) fn merged_picture(&self, frame: usize) -> Image {
        let plain = self.without_tilemaps();
        plain.merged(frame, &plain.shown_layers()).without_outside()
    }

    /// What there is on a frame, as pixels for one layer. That includes what is
    /// outside of the canvas. There must not be any tilemaps. `shown` are the
    /// visible layers.
    pub(crate) fn merged(&self, frame: usize, shown: &[usize]) -> Image {
        let size = (self.width, self.height);
        let mut area = self.whole();
        for layer in shown {
            let cel = &self.layers[*layer].cels[frame];
            if let Some(painted) = cel.painted_bounds().filter(|_| cel.has_outside()) {
                area = area.union(painted);
            }
        }
        let area = reachable(area, size);

        // Large enough for all of that to be inside.
        let mut still = self.clone();
        (still.width, still.height) = (area.width as u32, area.height as u32);
        still.keep_only_frame(frame);
        for layer in &mut still.layers {
            let (opacity, z_index) = (layer.cels.opacity(frame), layer.cels.z_index(frame));
            let cel = &layer.cels[frame];
            let same = area == self.whole() && !cel.has_outside();
            let cel = match layer.kind {
                _ if same => Arc::clone(cel),
                LayerKind::Image => Arc::new(cel.on_canvas(area)),
                _ => Arc::clone(cel),
            };
            layer.cels = Cels::new(cel, 1);
            layer.cels.set_opacity(0, opacity);
            layer.cels.set_z_index(0, z_index);
        }
        let mut picture = still.flatten(0);
        if self.is_indexed() {
            let order: Vec<usize> =
                still.drawing_order(0).into_iter().rev().filter(|layer| shown.contains(layer)).collect();
            let mut known: HashMap<Pixel, Pixel> = HashMap::new();
            let pixels = picture.pixels().iter().enumerate().map(|(index, color)| {
                // Entries that look the same stay apart.
                let drawn = order.iter().map(|layer| still.layers[*layer].cels[0].pixels()[index]);
                let top = drawn.into_iter().find(|pixel| pixel[3] != 0);
                top.filter(|pixel| still.resolve(*pixel) == *color).unwrap_or_else(|| {
                    *known.entry(*color).or_insert_with(|| still.pixel_for(*color, None))
                })
            });
            picture = Image::from_pixels(picture.width(), picture.height(), pixels.collect());
        }
        if area == self.whole() { picture } else { Image::placed(size, (area.x, area.y), &picture) }
    }

    /// The same for all frames that are `wanted`, linked where nothing differs.
    pub(crate) fn merged_cels(&self, wanted: impl Fn(usize) -> bool) -> Cels {
        let shown = self.shown_layers();
        let blank = Arc::new(Image::new(self.width, self.height));
        let mut cels = Cels::new(blank, self.frames.len());
        let mut known: HashMap<(usize, Vec<(usize, i16)>), usize> = HashMap::new();
        for frame in (0..self.frames.len()).filter(|frame| wanted(*frame)) {
            let drawn = shown.iter().map(|layer| &self.layers[*layer]);
            let own = || shown.iter().filter(|layer| !self.layers[**layer].only_shape);
            // Nothing looks the same in all frames.
            let is_empty = |cels: &Cels| cels[frame].is_blank() && cels.user_data(frame).is_empty();
            let look = |layer: &Layer| {
                let first = if is_empty(&layer.cels) { usize::MAX } else { layer.cels.first_link(frame) };
                (first, layer.cels.z_index(frame))
            };
            let look: Vec<_> = drawn.map(look).collect();
            // In front of others as far as all of them are.
            let mut z_indexes = own().map(|layer| self.layers[*layer].cels.z_index(frame));
            let first = z_indexes.next().unwrap_or(0);
            let z_index = if z_indexes.all(|z_index| z_index == first) { first } else { 0 };
            // The same looks different with another palette.
            let look = (if self.is_indexed() { self.frames[frame].palette } else { 0 }, look);
            if let Some(same) = known.get(&look) {
                cels.link(frame, *same);
            } else {
                cels.set(frame, Arc::new(self.merged(frame, &shown)), 255);
                // That of the lowest one that has any.
                let mut data = own().map(|layer| self.layers[*layer].cels.user_data(frame));
                if let Some(data) = data.find(|data| !data.is_empty()) {
                    cels.user_data_mut(frame).clone_from(data);
                }
                known.insert(look, frame);
            }
            cels.set_z_index(frame, z_index);
        }
        cels
    }

    /// The layer below in the same group.
    fn layer_below(&self, layer: usize) -> Option<usize> {
        let below = self.contents(layer).start.checked_sub(1)?;
        (self.layers[below].level == self.layers[layer].level).then_some(below)
    }
}

impl Document {
    /// What to merge: several layers, everything in one group, or a layer with
    /// the one below it. `None` if that is not possible.
    fn to_merge(&self, layers: &[usize]) -> Option<Vec<usize>> {
        let sprite = self.sprite();
        let mut tops = sprite.outermost(layers);
        if let [layer] = tops[..]
            && !sprite.layers[layer].is_group()
        {
            let below = sprite.layer_below(layer)?;
            let alone = sprite.base_of(layer).is_none();
            tops.insert(0, sprite.base_of(below).filter(|_| alone).unwrap_or(below));
        }
        // Whole stacks, unless it is all about one of them.
        let stack = |layer: &usize| sprite.base_of(*layer).unwrap_or(*layer);
        if tops.iter().any(|top| stack(top) != stack(&tops[0])) {
            tops = sprite.with_clipped(&tops);
        }
        let within = sprite.with_contents(&tops);
        let open = (0..within.len())
            .all(|layer| !within[layer] || !(sprite.is_locked(layer) || sprite.layers[layer].is_reference()));
        (open && !tops.is_empty()).then_some(tops)
    }

    pub fn can_merge_layers(&self, layers: &[usize]) -> bool {
        self.to_merge(layers).is_some()
    }

    /// Makes one layer out of several, or of a group. A single layer goes onto
    /// the one below. The result has the name and the blend mode of the lowest
    /// one, and is where the topmost one was, unless that makes it the background.
    /// Hidden layers inside of groups are
    /// left out, and gone.
    pub fn merge_layers(&mut self, layers: &[usize]) {
        let Some(tops) = self.to_merge(layers) else {
            return;
        };
        self.commit();
        let sprite = self.sprite();
        let (lowest, topmost) = (&sprite.layers[tops[0]], tops[tops.len() - 1]);
        let mut part = sprite.part(&tops);
        let applies = !lowest.is_group() || sprite.blend_groups;
        // It can still act on what is below all of them.
        let start = part.layers.iter().position(|layer| layer.level == 0 && !layer.only_shape).unwrap_or(0);
        let clipped = sprite.common_base(&tops).is_some();
        part.layers[start].blend = BlendMode::Normal;
        let merged = Layer {
            kind: LayerKind::Image,
            level: if lowest.background { 0 } else { sprite.layers[topmost].level },
            visible: true,
            locked: false,
            opacity: 255,
            blend: if applies { lowest.blend } else { BlendMode::Normal },
            collapsed: false,
            clipped,
            cels: part.merged_cels(|_| true),
            ..lowest.clone()
        };
        let gone = sprite.with_contents(&tops);
        // Not in the middle of a stack that it has not come from.
        let base = sprite.base_of(topmost).filter(|base| !clipped && !gone[*base]);
        let place = match base {
            _ if merged.background => 0,
            Some(_) => sprite.top_of_stack(topmost) + 1,
            None => topmost,
        };
        self.replace_layers(&gone, place, merged);
    }

    /// Puts a layer where the topmost of some others is, instead of them.
    fn replace_layers(&mut self, gone: &[bool], place: usize, layer: Layer) {
        let below = gone[..place].iter().filter(|gone| !**gone).count();
        self.or_named(t!("undo.merge_layers")).edit(None, |state| {
            state.sprite.drop_layers(gone);
            state.sprite.layers.insert(below, layer);
            state.layer = below;
        });
    }

    /// Whether there is more than one layer that this would merge.
    pub fn can_flatten(&self, visible_only: bool) -> bool {
        let sprite = self.sprite();
        let shown = |layer: &usize| sprite.is_visible(*layer) && sprite.layers[*layer].is_artwork();
        let shown = (0..sprite.layers.len()).filter(shown).count();
        let count = sprite.layers.iter().filter(|layer| !layer.is_reference()).count();
        shown > 1 || (shown == 1 && !visible_only && count > 1)
    }

    pub fn has_hidden_layers(&self) -> bool {
        let sprite = self.sprite();
        (0..sprite.layers.len()).any(|layer| !sprite.is_visible(layer))
    }

    /// Makes one layer that looks like the whole sprite. Hidden layers stay as
    /// they are if it is for the visible ones only. Otherwise they are gone. With
    /// a visible background, that is what it becomes. References always stay.
    pub fn flatten_layers(&mut self, visible_only: bool) {
        if !self.can_flatten(visible_only) {
            return;
        }
        self.commit();
        let sprite = self.sprite();
        let count = sprite.layers.len();
        let mut gone = vec![false; count];
        for layer in 0..count {
            // Groups stay for what is left in them.
            let empty = sprite.contents(layer).all(|inside| gone[inside]);
            let wanted = !visible_only || sprite.is_visible(layer);
            gone[layer] = wanted && empty && !sprite.layers[layer].is_reference();
        }
        let shown = |layer: &usize| sprite.is_visible(*layer) && sprite.layers[*layer].is_artwork();
        let Some(topmost) = (0..count).rev().find(shown) else {
            return;
        };
        // Above the group that it was in, if that is still there.
        let root = sprite.parents(topmost).last().unwrap_or(topmost);
        let place = if gone[root] { root } else { root + 1 };
        let mut flat = new_layer(sprite, LayerKind::Image, t!("names.layer"), 0);
        flat.name = t!("names.flattened").into();
        flat.cels = sprite.without_tilemaps().merged_cels(|_| true);
        // It is alone now, or in front of what does not show.
        (0..sprite.frames.len()).for_each(|frame| flat.cels.set_z_index(frame, 0));
        let mut place = place;
        if sprite.has_background() && sprite.is_visible(0) {
            (flat.background, place) = (true, 0);
            flat.name.clone_from(&sprite.layers[0].name);
        }
        self.replace_layers(&gone, place, flat);
    }

    /// The visible layers that a new one would get artwork from.
    fn sources(&self, layers: &[usize]) -> Vec<usize> {
        let sprite = self.sprite();
        let within = sprite.with_contents(layers);
        let source = |layer: &usize| {
            within[*layer] && sprite.layers[*layer].is_artwork() && sprite.is_visible(*layer)
        };
        (0..within.len()).filter(source).collect()
    }

    /// Whether [`Self::layer_from_selection`] could do anything. Cutting only
    /// works with plain layers.
    pub fn can_make_layer(&self, layers: &[usize], cut: bool) -> bool {
        let sprite = self.sprite();
        let sources = self.sources(layers);
        let open = |layer: &usize| {
            !cut || (sprite.layers[*layer].kind == LayerKind::Image && !sprite.is_locked(*layer))
        };
        self.selection().is_some()
            && !sources.is_empty()
            && sources.iter().all(open)
            && sprite.layers.len() < MAX_LAYERS
    }

    /// Puts what is selected onto a new layer above, copied or cut out. That is
    /// about some frames, but also those linked to them when cutting, as it is
    /// gone there as well. From several layers it is merged.
    pub fn layer_from_selection(&mut self, layers: &[usize], frames: &CelRange, cut: bool) {
        if !self.can_make_layer(layers, cut) {
            return;
        }
        self.commit();
        let Some(selection) = self.selection().cloned() else {
            return;
        };
        let sprite = self.sprite();
        let sources = self.sources(layers);
        let linked = |frame: usize| {
            sources.iter().any(|layer| {
                let cels = &sprite.layers[*layer].cels;
                frames.frames().any(|other| cels.are_linked(frame, other))
            })
        };
        let wanted = |frame: usize| frames.frames().contains(&frame) || (cut && linked(frame));

        let topmost = sprite.outermost(layers).last().copied().unwrap_or(0);
        let mut new = new_layer(sprite, LayerKind::Image, t!("names.layer"), sprite.layers[topmost].level);
        // It would not show in the middle of a stack if it was cut out of the base.
        new.clipped = sprite.common_base(&sprite.outermost(layers)).is_some();
        let place = 1 + if new.clipped { topmost } else { sprite.top_of_stack(topmost) };
        if let [source] = sources[..] {
            // Exactly the same pixels, that look the same for the same reasons.
            let mut part = sprite.part(&[source]);
            let from = &sprite.layers[source];
            let layer = &mut part.layers[0];
            (layer.opacity, layer.blend) = (255, BlendMode::Normal);
            let all = 0..sprite.frames.len();
            all.clone().for_each(|frame| layer.cels.set_opacity(frame, 255));
            new.cels = part.merged_cels(wanted);
            for frame in all.filter(|frame| wanted(*frame)) {
                new.cels.set_opacity(frame, from.cels.opacity(frame));
            }
            (new.opacity, new.blend, new.continuous) = (from.opacity, from.blend, from.continuous);
        } else {
            new.cels = sprite.part(&sprite.outermost(layers)).merged_cels(wanted);
        }
        new.cels.iter_mut().for_each(|cel| *cel = Arc::new(only_selected(cel, &selection)));
        // Only pixels are selected, not what is noted about the cel.
        (0..sprite.frames.len()).for_each(|frame| *new.cels.user_data_mut(frame) = Default::default());
        if new.cels.iter().all(|cel| cel.is_blank()) {
            return;
        }
        let mut changed = Vec::new();
        for layer in sources.iter().filter(|_| cut) {
            let mut cels = sprite.layers[*layer].cels.clone();
            for frame in cels.firsts() {
                if frames.frames().any(|other| cels.are_linked(frame, other)) {
                    let image = Arc::make_mut(&mut cels[frame]);
                    for (x, y) in selection.pixels() {
                        if let Some(index) = image.index(x, y) {
                            image.replace(index, TRANSPARENT);
                        }
                    }
                }
            }
            changed.push((*layer, cels));
        }
        self.or_named(t!("undo.selection_to_new_layer")).edit(None, |state| {
            for (layer, cels) in changed {
                state.sprite.layers[layer].cels = cels;
            }
            state.layer = place;
            state.sprite.layers.insert(state.layer, new);
        });
    }
}

fn only_selected(image: &Image, selection: &Selection) -> Image {
    let (width, height) = (image.width() as i32, image.height() as i32);
    let within = Bounds { x: 0, y: 0, width, height };
    Image::from_fn(within, |x, y| match selection.contains(x, y) {
        true => image.get(x, y).unwrap_or(TRANSPARENT),
        false => TRANSPARENT,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_background_never_gets_into_a_group() {
        let mut doc = Document::new(2, 1);
        doc.make_background(0);
        doc.add_layer();
        doc.stamp(0, 0, 1, [200, 40, 30, 255]);
        doc.commit();
        doc.group_layers(&[1]);
        doc.merge_layers(&[0, 1]);
        let layers = doc.sprite().layers();
        assert!(layers[0].background && layers[0].level == 0);
        assert_eq!(layers[0].cel(0).pixels(), [[200, 40, 30, 255], [0, 0, 0, 255]]);
    }

    use crate::{Color, Tile};

    const RED: Color = [200, 40, 30, 255];
    const BLUE: Color = [30, 40, 200, 255];
    const FAINT: Color = [10, 220, 30, 100];

    fn pictures(doc: &Document) -> Vec<Image> {
        let sprite = doc.sprite();
        (0..sprite.frames().len()).map(|frame| sprite.flatten(frame)).collect()
    }

    fn names(doc: &Document) -> Vec<&str> {
        doc.sprite().layers().iter().map(|layer| layer.name.as_str()).collect()
    }

    fn paint(doc: &mut Document, x: i32, color: Color) {
        doc.stamp(x, 0, 1, color);
        doc.commit();
    }

    /// Three layers with one frame, each reaching one pixel further.
    fn three() -> Document {
        let mut doc = Document::new(6, 1);
        doc.line((0, 0), (5, 0), 1, RED);
        doc.commit();
        doc.add_layer();
        doc.line((1, 0), (3, 0), 1, BLUE);
        doc.commit();
        doc.add_layer();
        doc.line((3, 0), (4, 0), 1, FAINT);
        doc.commit();
        doc
    }

    #[test]
    fn merging_looks_the_same() {
        let mut doc = three();
        doc.set_layer_opacity(0, 130);
        doc.set_layer_opacity(1, 150);
        doc.set_layer_blend(2, BlendMode::Screen);
        let before = pictures(&doc);
        doc.merge_layers(&[1]);
        assert_eq!(pictures(&doc), before);
        assert_eq!(names(&doc), ["Layer 1", "Layer 3"]);
        assert_eq!((doc.active_layer(), doc.sprite().layers()[0].opacity), (0, 255));
        doc.undo();
        doc.merge_layers(&[0, 1, 2]);
        assert_eq!(pictures(&doc), before);
        assert_eq!(names(&doc), ["Layer 1"]);
        assert!(!doc.can_merge_layers(&[0]));
        doc.undo();
        doc.toggle_layer_locked(0);
        assert!(!doc.can_merge_layers(&[1]) && doc.can_merge_layers(&[2]));
    }

    #[test]
    fn the_lowest_blend_mode_still_acts_on_what_is_below() {
        let mut doc = three();
        doc.set_layer_blend(1, BlendMode::Multiply);
        doc.set_layer_blend(2, BlendMode::Multiply);
        doc.select_layer(2);
        doc.clear();
        let before = pictures(&doc);
        doc.merge_layers(&[2]);
        assert_eq!(pictures(&doc), before);
        assert_eq!(doc.sprite().layers()[1].blend, BlendMode::Multiply);
    }

    #[test]
    fn links_stay_where_nothing_differs() {
        let mut doc = Document::new(4, 1);
        paint(&mut doc, 0, RED);
        doc.add_layer();
        paint(&mut doc, 1, BLUE);
        for _ in 0..3 {
            doc.add_frame(true);
        }
        doc.link_cels(&CelRange::between((0, 0), (0, 3)));
        doc.link_cels(&CelRange::between((1, 0), (1, 1)));
        doc.select_layer(1);
        doc.select_frame(3);
        paint(&mut doc, 2, BLUE);
        let before = pictures(&doc);
        doc.merge_layers(&[1]);
        assert_eq!(pictures(&doc), before);
        let layer = &doc.sprite().layers()[0];
        assert!(layer.are_linked(0, 1) && !layer.are_linked(1, 2) && !layer.are_linked(2, 3));
    }

    #[test]
    fn links_stay_around_a_single_cel() {
        let mut doc = Document::new(4, 1);
        paint(&mut doc, 0, RED);
        for _ in 0..3 {
            doc.add_frame(true);
        }
        doc.link_cels(&CelRange::between((0, 0), (0, 3)));
        doc.add_layer();
        doc.select_frame(1);
        paint(&mut doc, 1, BLUE);
        let before = pictures(&doc);
        doc.merge_layers(&[1]);
        assert_eq!(pictures(&doc), before);
        let layer = &doc.sprite().layers()[0];
        assert!(!layer.are_linked(0, 1) && layer.are_linked(0, 2) && layer.are_linked(0, 3));
    }

    #[test]
    fn groups_and_tilemaps_merge_too() {
        let mut doc = three();
        doc.add_tilemap(None, 2, 1);
        doc.set_tile_mode(false);
        paint(&mut doc, 0, BLUE);
        doc.group_layers(&[2, 3]);
        doc.set_layer_opacity(4, 120);
        doc.toggle_layer_visible(2);
        let before = pictures(&doc);
        doc.merge_layers(&[4]);
        assert_eq!(pictures(&doc), before);
        assert_eq!(names(&doc), ["Layer 1", "Layer 2", "Group 1"]);
        // Nothing uses the tiles any more.
        assert!(doc.sprite().tilesets().is_empty());
        doc.undo();
        doc.set_tile_mode(true);
        doc.select_layer(3);
        doc.stamp(2, 0, 1, Tile { index: 1, ..Tile::EMPTY }.to_pixel());
        doc.commit();
        let before = pictures(&doc);
        doc.merge_layers(&[4, 0, 1]);
        assert_eq!(pictures(&doc), before);
        assert_eq!(names(&doc), ["Layer 1"]);
    }

    #[test]
    fn artwork_outside_is_merged_as_well() {
        let mut doc = three();
        doc.set_canvas(Bounds { x: 2, y: 0, width: 2, height: 1 }).unwrap();
        doc.merge_layers(&[0, 1, 2]);
        doc.set_canvas(Bounds { x: -2, y: 0, width: 6, height: 1 }).unwrap();
        assert_eq!(pictures(&doc), pictures(&three()));
    }

    #[test]
    fn indexed_layers_keep_their_entries() {
        let mut doc = Document::new(3, 1);
        doc.convert_to_indexed();
        doc.set_palette(&[TRANSPARENT, RED, RED, BLUE], false);
        let entry = |index: usize| [index as u8, 0, 0, 255];
        paint(&mut doc, 0, entry(2));
        paint(&mut doc, 1, entry(1));
        doc.add_layer();
        paint(&mut doc, 1, entry(2));
        paint(&mut doc, 2, entry(3));
        let index = |doc: &Document, x: i32| doc.sprite().index_at(0, 0, x, 0);
        doc.merge_layers(&[1]);
        assert_eq!([0, 1, 2].map(|x| index(&doc, x)), [Some(2), Some(2), Some(3)]);
    }

    #[test]
    fn flattening() {
        let mut doc = three();
        doc.group_layers(&[1, 2]);
        doc.toggle_layer_visible(1);
        let before = pictures(&doc);
        assert!(doc.can_flatten(true) && doc.has_hidden_layers());
        doc.flatten_layers(true);
        assert_eq!(pictures(&doc), before);
        // The group stays for the hidden one.
        assert_eq!(names(&doc), ["Layer 2", "Group 1", "Flattened"]);
        assert_eq!(doc.active_layer(), 2);
        assert!(!doc.can_flatten(true) && doc.can_flatten(false));
        doc.undo();
        doc.flatten_layers(false);
        assert_eq!(pictures(&doc), before);
        assert_eq!(names(&doc), ["Flattened"]);
        assert!(!doc.can_flatten(false));
    }

    #[test]
    fn new_layers_from_what_is_selected() {
        let mut doc = three();
        let row = |doc: &Document, layer: usize, frame: usize| -> Vec<bool> {
            let cel = doc.sprite().layers()[layer].cel(frame);
            cel.pixels().iter().map(|pixel| pixel[3] != 0).collect()
        };
        doc.set_layer_opacity(1, 90);
        doc.set_layer_blend(1, BlendMode::Multiply);
        doc.select_layer(1);
        let active = CelRange::between((1, 0), (1, 0));
        assert!(!doc.can_make_layer(&[1], false));
        doc.select(Selection::rect(Bounds { x: 2, y: 0, width: 9, height: 1 }));
        doc.layer_from_selection(&[1], &active, false);
        assert_eq!(doc.active_layer(), 2);
        assert_eq!(row(&doc, 2, 0), [false, false, true, true, false, false]);
        assert_eq!(row(&doc, 1, 0), [false, true, true, true, false, false]);
        doc.undo();

        let before = pictures(&doc);
        doc.layer_from_selection(&[1], &active, true);
        assert_eq!(pictures(&doc), before);
        assert_eq!(row(&doc, 1, 0), [false, true, false, false, false, false]);
        assert_eq!(doc.sprite().layers()[2].opacity, 90);
        doc.undo();
        assert_eq!(pictures(&doc), before);

        // From several layers, merged.
        doc.layer_from_selection(&[0, 1, 2], &active, true);
        assert_eq!(names(&doc).len(), 4);
        assert_eq!(pictures(&doc), before);
        assert_eq!(row(&doc, 0, 0), [true, true, false, false, false, false]);
    }

    #[test]
    fn cutting_from_linked_cels_loses_nothing() {
        let mut doc = three();
        doc.select_layer(0);
        doc.add_frame(true);
        doc.add_frame(true);
        doc.link_cels(&CelRange::between((0, 0), (0, 1)));
        doc.select_frame(0);
        doc.select(Selection::rect(Bounds { x: 0, y: 0, width: 2, height: 1 }));
        let before = pictures(&doc);
        doc.layer_from_selection(&[0], &CelRange::between((0, 0), (0, 0)), true);
        // It moved in front of nothing that was there, except on this layer.
        doc.toggle_layer_visible(1);
        doc.undo();
        assert_eq!(pictures(&doc), before);
        let layer = &doc.sprite().layers()[1];
        assert!(layer.are_linked(0, 1) && !layer.cel(1).is_blank());
        assert!(layer.cel(2).is_blank());
    }
}
