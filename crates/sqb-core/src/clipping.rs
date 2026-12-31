//! Clipped layers only show where the layer below them has something. That one is
//! their base, and together they are a stack. Only the order of the layers says
//! which base a layer has, so that nothing can refer to one that is gone.

use std::collections::HashMap;

use crate::{Document, ExtensionData, Layer, Properties, Sprite, Value, document::{Edit, Merge}};

/// Whose properties ours are in files. Files have it, so it stays even if the app
/// gets another name.
pub(crate) const OWNER: &str = "sqribu";
const PROPERTY: &str = "clipped";

/// The same with another value for one of our own properties, or without it.
pub(crate) fn with_property(data: &ExtensionData, property: &str, value: Option<Value>) -> ExtensionData {
    let mut own: Properties = data.get(OWNER).to_vec();
    own.retain(|(name, _)| name != property);
    own.extend(value.map(|value| (property.to_owned(), value)));
    data.with(OWNER, own)
}

/// Which base every clipped layer had, by their keys.
#[derive(Default)]
pub(crate) struct Stacks {
    bases: HashMap<u64, u64>,
    /// All layers there were.
    known: Vec<u64>,
}

impl Layer {
    /// Whether it is meant to show only where the layer below has something. That
    /// does nothing without one, see [`Sprite::base_of`].
    pub fn is_clipped(&self) -> bool {
        self.clipped
    }

    /// Takes the switch out of the properties again. What is not one stays.
    pub(crate) fn find_clipping(&mut self) {
        let is_on = |(name, value): &(String, Value)| name == PROPERTY && *value == Value::Bool(true);
        if !self.background && !self.is_reference() && self.user_data.extensions.get(OWNER).iter().any(is_on) {
            self.clipped = true;
            self.user_data.extensions = with_property(&self.user_data.extensions, PROPERTY, None);
        }
    }
}

impl Sprite {
    pub(crate) fn has_clipping(&self) -> bool {
        self.layers.iter().any(|layer| layer.clipped)
    }

    /// For files, which have it among the properties of the layers.
    pub(crate) fn clipping_as_data(&mut self) {
        for layer in self.layers.iter_mut().filter(|layer| layer.clipped) {
            layer.user_data.extensions = with_property(&layer.user_data.extensions, PROPERTY, Some(Value::Bool(true)));
        }
    }

    /// The closest layer below in the same group that is not clipped itself.
    fn possible_base(&self, layer: usize) -> Option<usize> {
        let level = self.layers[layer].level;
        let mut next = layer;
        loop {
            next = self.contents(next).start.checked_sub(1)?;
            let below = &self.layers[next];
            if below.level != level {
                return None;
            }
            if !below.clipped && !below.is_reference() {
                return Some(next);
            }
        }
    }

    /// The layer that a clipped one goes by, if it is clipped and there is one.
    pub fn base_of(&self, layer: usize) -> Option<usize> {
        if self.layers[layer].clipped { self.possible_base(layer) } else { None }
    }

    /// The layers that are clipped to one, from bottom to top.
    pub fn clipped_to(&self, base: usize) -> Vec<usize> {
        let level = self.layers[base].level;
        if self.layers[base].clipped || self.layers[base].is_reference() {
            return Vec::new();
        }
        let above = (base + 1..self.layers.len()).take_while(|layer| self.layers[*layer].level >= level);
        above
            .filter(|layer| self.layers[*layer].level == level && !self.layers[*layer].is_reference())
            .take_while(|layer| self.layers[*layer].clipped)
            .collect()
    }

    /// The topmost layer of the stack that one is in, which can be itself.
    pub(crate) fn top_of_stack(&self, layer: usize) -> usize {
        self.clipped_to(self.base_of(layer).unwrap_or(layer)).last().copied().unwrap_or(layer)
    }

    /// The given layers together with those that are clipped to them.
    pub fn with_clipped(&self, layers: &[usize]) -> Vec<usize> {
        let mut all = self.outermost(layers);
        if self.has_clipping() {
            all.extend(all.clone().into_iter().flat_map(|layer| self.clipped_to(layer)));
        }
        self.outermost(&all)
    }

    /// The base of all of them, if they are clipped to the same one.
    pub(crate) fn common_base(&self, layers: &[usize]) -> Option<usize> {
        let first = self.base_of(*layers.first()?)?;
        layers.iter().all(|layer| self.base_of(*layer) == Some(first)).then_some(first)
    }

    /// Whether a layer could be clipped, or already is.
    pub fn can_clip(&self, layer: usize) -> bool {
        let clips = &self.layers[layer];
        clips.clipped || (!clips.background && !clips.is_reference() && self.possible_base(layer).is_some())
    }

    /// Whether any artwork of a layer shows, as far as it and what is in it goes.
    fn shows_any(&self, layer: usize) -> bool {
        (self.contents(layer).start..=layer).any(|inside| {
            let mut around = self.parents(inside).take_while(|parent| *parent <= layer);
            self.layers[inside].is_artwork() && self.layers[inside].visible && around.all(|parent| self.layers[parent].visible)
        })
    }

    /// After some layers of a sprite have been hidden, brings back the bases of
    /// those that still show, but only their shape. Even if they were hidden before,
    /// if that is `forced`.
    #[must_use]
    pub fn with_shapes_of(mut self, original: &Self, forced: bool) -> Self {
        if !self.has_clipping() {
            return self;
        }
        for layer in 0..self.layers.len() {
            let Some(base) = self.base_of(layer).filter(|base| self.shows_any(layer) && !self.shows_any(*base)) else {
                continue;
            };
            for inside in self.contents(base).start..=base {
                self.layers[inside].visible = original.layers[inside].visible;
            }
            self.layers[base].visible |= forced;
            self.layers[base].only_shape = true;
        }
        self
    }

    /// Whether a base covers a pixel on a frame.
    fn covers(&self, base: usize, frame: usize, x: i32, y: i32) -> bool {
        (self.contents(base).start..=base).any(|layer| {
            let shown = self.layers[layer].is_artwork() && self.is_visible(layer);
            shown && self.has_artwork_at(layer, frame, x, y) && !self.is_clipped_away(layer, frame, x, y)
        })
    }

    /// Whether what a layer has at a pixel does not show because the base of it, or
    /// of a group around it, has nothing there.
    pub fn is_clipped_away(&self, layer: usize, frame: usize, x: i32, y: i32) -> bool {
        let mut around = std::iter::once(layer).chain(self.parents(layer));
        around.any(|layer| self.base_of(layer).is_some_and(|base| !self.covers(base, frame, x, y)))
    }

    /// Clips layers that have been put next to each other, up to the one at `last`, if
    /// that is in the middle of a stack.
    pub(crate) fn join_stack(&mut self, tops: &[usize], last: usize) {
        let Some(first) = tops.first().copied().filter(|_| self.has_clipping()) else {
            return;
        };
        let level = self.layers[first].level;
        let mut above = (last + 1..self.layers.len()).take_while(|layer| self.layers[*layer].level >= level);
        let next = above.find(|layer| self.layers[*layer].level == level && !self.layers[*layer].is_reference());
        if next.is_some_and(|next| self.layers[next].clipped) && self.possible_base(first).is_some() {
            for top in tops.iter().filter(|top| !self.layers[**top].is_reference()).copied().collect::<Vec<_>>() {
                self.layers[top].clipped = true;
            }
        }
    }

    pub(crate) fn stacks(&self) -> Stacks {
        if !self.has_clipping() {
            return Stacks::default();
        }
        let key = |layer: usize| self.layers[layer].key.number();
        let bases = (0..self.layers.len()).filter_map(|layer| Some((key(layer), key(self.base_of(layer)?))));
        Stacks { bases: bases.collect(), known: self.layers.iter().map(|layer| layer.key.number()).collect() }
    }

    /// Makes sure that no layer has got another base by accident: what is new in the
    /// middle of a stack becomes a part of it, and layers that have lost
    /// their base are released.
    pub(crate) fn settle_stacks(&mut self, before: &Stacks) {
        if before.bases.is_empty() {
            return;
        }
        let key = |sprite: &Self, layer: usize| sprite.layers[layer].key.number();
        for layer in 0..self.layers.len() {
            let Some(old) = before.bases.get(&key(self, layer)).filter(|_| self.layers[layer].clipped) else {
                continue;
            };
            let place = self.layers.iter().position(|other| other.key.number() == *old);
            // A base that has been clipped itself takes everything along.
            let kept = place.filter(|base| *base < layer && self.layers[*base].level == self.layers[layer].level);
            if kept.is_some_and(|base| self.layers[base].clipped) {
                continue;
            }
            while let Some(base) = self.base_of(layer).filter(|base| key(self, *base) != *old) {
                let is_new = !before.known.contains(&key(self, base));
                if kept.is_some() && is_new && !self.layers[base].background {
                    self.layers[base].clipped = true;
                } else {
                    self.layers[layer].clipped = false;
                }
            }
            if self.base_of(layer).is_none() {
                self.layers[layer].clipped = false;
            }
        }
    }
}

impl Document {
    /// Clips layers to what is below them, or releases them. Those that have
    /// nothing below are left out.
    pub fn set_layers_clipped(&mut self, layers: &[usize], clipped: bool) {
        let layers: Vec<usize> = layers.iter().copied().filter(|layer| self.sprite().can_clip(*layer)).collect();
        let name = if clipped { t!("undo.clip_layer") } else { t!("undo.release_layer") };
        self.named(name).change_layers(&layers, None, |layer| layer.clipped = clipped);
    }

    /// The sprite before the layers that are being dragged have been moved. While they
    /// go through a stack they are a part of it, but not for good.
    fn before_drag(&self) -> Option<&Sprite> {
        let step = self.steps.iter().next_back().filter(|_| self.merge == Some(Merge::LayerOrder))?;
        match &step.edit {
            Edit::Structure(state) => Some(&state.sprite),
            _ => None,
        }
    }

    /// Which layers are clipped, by their keys, as far as dragging has not changed it.
    pub(crate) fn clipped_before_drag(&self) -> HashMap<u64, bool> {
        let sprite = self.before_drag().unwrap_or(self.sprite());
        sprite.layers.iter().map(|layer| (layer.key.number(), layer.clipped)).collect()
    }

    /// The given layers with what is clipped to them, which comes along when they
    /// move.
    pub fn layers_to_move(&self, layers: &[usize]) -> Vec<usize> {
        let sprite = self.sprite();
        let layers = sprite.outermost(&sprite.without_background(layers));
        let Some(before) = self.before_drag() else {
            return sprite.with_clipped(&layers);
        };
        let same = |from: &Sprite, to: &Sprite, layers: &[usize]| -> Vec<usize> {
            let place = |layer: &usize| to.layers.iter().position(|other| other.key.number() == from.layers[*layer].key.number());
            layers.iter().filter_map(place).collect()
        };
        let all = before.with_clipped(&same(sprite, before, &layers));
        sprite.outermost(&same(before, sprite, &all))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        BlendMode, CelRange, Color, Excerpt, Image, LayerPlace, NewLayer, Piece, Region, TRANSPARENT, UserData, decode_aseprite, encode_aseprite,
    };

    const RED: Color = [200, 40, 30, 255];
    const BLUE: Color = [30, 40, 200, 255];
    const GREEN: Color = [20, 200, 40, 255];
    const NONE: Color = TRANSPARENT;

    fn paint(doc: &mut Document, xs: std::ops::RangeInclusive<i32>, color: Color) {
        doc.line((*xs.start(), 0), (*xs.end(), 0), 1, color);
        doc.commit();
    }

    /// Four pixels: A at the first two in red, B clipped to it at the middle two in
    /// blue, and C clipped to it at the last three in green.
    fn sample() -> Document {
        let mut doc = Document::new(4, 1);
        paint(&mut doc, 0..=1, RED);
        doc.add_layer();
        paint(&mut doc, 1..=2, BLUE);
        doc.add_layer();
        paint(&mut doc, 3..=3, GREEN);
        for (layer, name) in ["A", "B", "C"].into_iter().enumerate() {
            doc.rename_layer(layer, name);
        }
        doc.set_layers_clipped(&[1, 2], true);
        doc
    }

    fn row(doc: &Document) -> Vec<Color> {
        doc.sprite().flatten(0).pixels().to_vec()
    }

    /// From bottom to top, with the level of each, and `<` for clipped ones.
    fn tree(doc: &Document) -> String {
        let layers = doc.sprite().layers().iter();
        let names: Vec<_> = layers.map(|l| format!("{}{}{}", if l.clipped { "<" } else { "" }, l.name, l.level)).collect();
        names.join(" ")
    }

    fn reopened(sprite: &Sprite) -> Sprite {
        let loaded = decode_aseprite(&encode_aseprite(sprite)).unwrap();
        assert!(loaded.unsupported.is_empty(), "{:?}", loaded.unsupported);
        loaded.sprite
    }

    #[test]
    fn only_shows_on_its_base() {
        let mut doc = sample();
        assert_eq!(tree(&doc), "A0 <B0 <C0");
        assert_eq!(row(&doc), [RED, BLUE, NONE, NONE]);
        assert_eq!((doc.sprite().base_of(2), doc.sprite().clipped_to(0)), (Some(0), vec![1, 2]));
        // Nothing is gone, and it shows once there is something below.
        doc.select_layer(0);
        paint(&mut doc, 3..=3, RED);
        assert_eq!(row(&doc), [RED, BLUE, NONE, GREEN]);
        doc.set_layers_clipped(&[1, 2], false);
        assert_eq!(row(&doc), [RED, BLUE, BLUE, GREEN]);
        doc.undo();
        assert_eq!(tree(&doc), "A0 <B0 <C0");
        // The lowest has nothing to be clipped to.
        assert!(!doc.sprite().can_clip(0) && doc.sprite().can_clip(1));
        doc.set_layers_clipped(&[0], true);
        assert_eq!(tree(&doc), "A0 <B0 <C0");
    }

    #[test]
    fn strength_and_blend_modes() {
        let mut doc = sample();
        // The base fades all of it, evenly.
        doc.set_layer_opacity(0, 100);
        assert_eq!(row(&doc), [[200, 40, 30, 100], [30, 40, 200, 100], NONE, NONE]);
        doc.set_layer_opacity(0, 255);
        // A clipped one acts on the base as if that was solid.
        doc.set_layer_blend(1, BlendMode::Multiply);
        assert_eq!(row(&doc)[1], BlendMode::Multiply.over(RED, BLUE, 255));
        doc.set_layer_opacity(1, 90);
        let mixed = BlendMode::Multiply.over(RED, BLUE, 90);
        assert_eq!(row(&doc)[1], mixed);
        doc.set_layer_opacity(0, 100);
        assert_eq!(row(&doc)[1], [mixed[0], mixed[1], mixed[2], 100]);
        // The mode of the base is for what is below the stack.
        doc.set_layer_opacity(0, 255);
        doc.set_layer_blend(0, BlendMode::Screen);
        doc.add_layer_at(NewLayer::Image, None, LayerPlace::Below(0));
        paint(&mut doc, 0..=3, GREEN);
        assert_eq!(row(&doc), [BlendMode::Screen.over(GREEN, RED, 255), BlendMode::Screen.over(GREEN, mixed, 255), GREEN, GREEN]);
    }

    #[test]
    fn faint_bases_have_a_faint_stack() {
        let mut doc = sample();
        doc.select_layer(0);
        doc.clear();
        paint(&mut doc, 0..=1, [200, 40, 30, 60]);
        let shown = row(&doc);
        assert_eq!((shown[0], shown[1]), ([200, 40, 30, 60], [30, 40, 200, 60]));
    }

    #[test]
    fn hidden_and_empty_bases_show_nothing() {
        let mut doc = sample();
        doc.toggle_layer_visible(0);
        assert_eq!(row(&doc), [NONE; 4]);
        assert!(!doc.sprite().is_visible(1) && !doc.has_hidden_only_by_itself(1));
        doc.toggle_layer_visible(0);
        doc.select_layer(0);
        doc.clear();
        assert_eq!(row(&doc), [NONE; 4]);
        // Without any base it is as if it was not clipped.
        doc.set_layers_clipped(&[1, 2], false);
        doc.state.sprite.layers[0].clipped = true;
        paint(&mut doc, 0..=0, RED);
        assert_eq!(doc.sprite().base_of(0), None);
        assert_eq!(row(&doc), [RED, BLUE, BLUE, GREEN]);
    }

    impl Document {
        fn has_hidden_only_by_itself(&self, layer: usize) -> bool {
            !self.sprite().layers[layer].visible
        }
    }

    /// Both ways of putting groups together.
    #[test]
    fn groups_are_bases_and_clipped() {
        for blends in [false, true] {
            // X and A in a group as the base.
            let mut doc = sample();
            doc.add_layer_at(NewLayer::Image, Some("X"), LayerPlace::Below(0));
            paint(&mut doc, 2..=2, GREEN);
            doc.state.sprite.layers.iter_mut().for_each(|layer| layer.clipped = false);
            doc.group_layers(&[0, 1]);
            doc.set_layers_clipped(&[3, 4], true);
            doc.state.sprite.blend_groups = blends;
            assert_eq!(tree(&doc), "X1 A1 Group 10 <B0 <C0");
            assert_eq!(row(&doc), [RED, BLUE, BLUE, NONE], "{blends}");
            // The two that are clipped as a group.
            doc.group_layers(&[3, 4]);
            assert_eq!(tree(&doc), "X1 A1 Group 10 B1 C1 <Group 20");
            assert_eq!(row(&doc), [RED, BLUE, BLUE, NONE], "{blends}");
            doc.select_layer(5);
            doc.ungroup();
            assert_eq!(tree(&doc), "X1 A1 Group 10 <B0 <C0");
            // A stack inside of a group that is not clipped.
            doc.group_layers(&[2]);
            assert_eq!(tree(&doc), "X2 A2 Group 11 <B1 <C1 Group 20");
            assert_eq!(row(&doc), [RED, BLUE, BLUE, NONE], "{blends}");
        }
    }

    #[test]
    fn stacks_stay_together_with_z_indexes() {
        for blends in [false, true] {
            let mut doc = sample();
            doc.add_layer_on_top(false).unwrap();
            paint(&mut doc, 0..=3, GREEN);
            doc.state.sprite.blend_groups = blends;
            let order = |doc: &Document| doc.sprite().drawing_order(0);
            assert_eq!(order(&doc), [0, 1, 2, 3]);
            doc.state.sprite.layers[0].cels.set_z_index(0, 5);
            assert_eq!(order(&doc), [3, 0, 1, 2]);
            assert_eq!(row(&doc), [RED, BLUE, GREEN, GREEN]);
            // Never behind the base.
            doc.state.sprite.layers[2].cels.set_z_index(0, -9);
            assert_eq!(order(&doc), [3, 0, 2, 1]);
        }
    }

    #[test]
    fn parts_look_like_the_whole() {
        let mut doc = sample();
        doc.set_layer_opacity(0, 77);
        doc.set_layer_blend(1, BlendMode::Difference);
        let whole = doc.sprite().flatten(0);
        for x in 0..4 {
            let part = doc.sprite().flatten_region(0, Region { x, y: 0, width: 1, height: 1 });
            assert_eq!(part.pixels()[0], whole.pixels()[x as usize]);
        }
        assert_eq!(doc.sprite().picture(0), whole);
    }

    #[test]
    fn layers_on_their_own_are_cut() {
        let mut doc = sample();
        let alone = |doc: &Document, layer| doc.sprite().only_layer(layer).flatten(0).pixels().to_vec();
        assert_eq!(alone(&doc, 0), [RED, RED, NONE, NONE]);
        assert_eq!(alone(&doc, 1), [NONE, BLUE, NONE, NONE]);
        assert_eq!(alone(&doc, 2), [NONE; 4]);
        let sprite = doc.sprite().with_only(&[false, true, true]);
        assert_eq!(sprite.flatten(0).pixels(), [NONE, BLUE, NONE, NONE]);
        // A hidden base hides them, unless they are asked for.
        doc.toggle_layer_visible(0);
        assert_eq!(alone(&doc, 1), [NONE; 4]);
        assert_eq!(doc.sprite().layer_shown_alone(1).flatten(0).pixels(), [NONE, BLUE, NONE, NONE]);
        let excerpt = Excerpt::of_layers(doc.sprite(), &[1], 0).unwrap();
        assert_eq!(excerpt.picture().pixels(), [NONE, BLUE, NONE, NONE]);
        // Solo shows the base too.
        doc.toggle_layer_visible(0);
        doc.solo_layers(&[1]);
        assert_eq!(row(&doc), [RED, BLUE, NONE, NONE]);
        assert!(doc.is_solo(&[1]));
    }

    #[test]
    fn picking_and_dimming() {
        let doc = sample();
        let at = |x| doc.sprite().layer_at(0, x, 0);
        assert_eq!([at(0), at(1), at(2), at(3)], [Some(0), Some(1), None, None]);
        let dimmed = |lit: &[usize]| {
            let sprite = doc.sprite();
            sprite.faded(&sprite.with_contents(lit), 100).flatten(0).pixels()[..2].iter().map(|pixel| pixel[3]).collect::<Vec<_>>()
        };
        // Lit ones are not dimmed by their base, and nothing is dimmed twice.
        assert_eq!(dimmed(&[1]), [255, 255]);
        assert_eq!(dimmed(&[]), [100, 100]);
    }

    #[test]
    fn references_do_not_cut_through() {
        let mut doc = sample();
        let mut layer = doc.sprite().layers[0].clone();
        (layer.kind, layer.key) = (crate::LayerKind::Reference, Default::default());
        doc.state.sprite.layers.insert(1, layer);
        assert_eq!(doc.sprite().base_of(2), Some(0));
        assert!(!doc.sprite().can_clip(1));
        let pieces = doc.sprite().pieces(0);
        assert_eq!(pieces, [Piece::Artwork(vec![true, false, true, true]), Piece::Reference(1)]);
    }

    #[test]
    fn files_keep_it() {
        let mut doc = sample();
        let sprite = reopened(doc.sprite());
        assert_eq!(&sprite, doc.sprite());
        assert!(sprite.layers[1].user_data.is_empty() && !sprite.layers[0].clipped);
        // What others have put there stays, also of a kind that we do not know.
        let ours = |value| vec![("other".to_owned(), Value::Whole(5)), (PROPERTY.to_owned(), value)];
        let note = |value| UserData { extensions: ExtensionData::default().with("maker/one", ours(Value::Whole(1))).with(OWNER, ours(value)), ..UserData::default() };
        doc.set_layers_clipped(&[1], false);
        doc.state.sprite.layers[1].user_data = note(Value::Text("yes".into()));
        doc.state.sprite.layers[2].clipped = false;
        assert_eq!(&reopened(doc.sprite()), doc.sprite());
        doc.state.sprite.layers[1].user_data = note(Value::Bool(true));
        let sprite = reopened(doc.sprite());
        assert!(sprite.layers[1].clipped);
        assert_eq!(sprite.layers[1].user_data.extensions.get(OWNER), [("other".to_owned(), Value::Whole(5))]);
        assert_eq!(&reopened(&sprite), &sprite);
    }

    #[test]
    fn files_without_it_stay_the_same() {
        let mut doc = sample();
        doc.set_layers_clipped(&[1, 2], false);
        let file = encode_aseprite(doc.sprite());
        assert!(!file.windows(PROPERTY.len()).any(|part| part == PROPERTY.as_bytes()));
        doc.set_layers_clipped(&[1], true);
        doc.set_layers_clipped(&[1], false);
        assert_eq!(encode_aseprite(doc.sprite()), file);
    }

    #[test]
    fn new_layers_in_the_middle_join() {
        let mut doc = sample();
        doc.select_layer(0);
        doc.add_layer();
        assert_eq!(tree(&doc), "A0 <Layer 40 <B0 <C0");
        doc.undo();
        doc.select_layer(1);
        doc.add_tilemap(None, 1, 1);
        assert_eq!(tree(&doc), "A0 <B0 <Tilemap 10 <C0");
        doc.undo();
        doc.select_layer(2);
        doc.add_layer();
        assert_eq!(tree(&doc), "A0 <B0 <C0 Layer 40");
    }

    #[test]
    fn deleting_a_base_releases() {
        let mut doc = sample();
        doc.add_layer_at(NewLayer::Image, Some("X"), LayerPlace::Below(0));
        doc.remove_layers(&[1]);
        assert_eq!(tree(&doc), "X0 B0 C0");
        doc.undo();
        assert_eq!(tree(&doc), "X0 A0 <B0 <C0");
        doc.delete_layer(1);
        assert_eq!(tree(&doc), "X0 B0 C0");
        doc.undo();
        // Releasing one releases those above it, or they would go by that one.
        doc.set_layers_clipped(&[2], false);
        assert_eq!(tree(&doc), "X0 A0 B0 C0");
        doc.undo();
        doc.set_layers_clipped(&[1], true);
        assert_eq!(tree(&doc), "X0 <A0 <B0 <C0");
        doc.undo();
        // A new background takes nothing along.
        doc.make_background(1);
        assert_eq!(tree(&doc), "A0 X0 B0 C0".replace('A', &doc.sprite().layers[0].name));
    }

    #[test]
    fn moving_and_copying_a_base_takes_all_along() {
        let mut doc = sample();
        doc.add_layer_on_top(false).unwrap();
        doc.rename_layer(3, "X");
        assert_eq!(doc.move_layers(&[0], 3, 0), [1]);
        assert_eq!(tree(&doc), "X0 A0 <B0 <C0");
        doc.undo();
        // Counting without those that nobody knew of: above B and C, below X.
        assert_eq!(doc.move_layers(&[0], 2, 0), [0]);
        assert_eq!(tree(&doc), "A0 <B0 <C0 X0");

        assert_eq!(doc.duplicate_layers(&[0]), [3]);
        assert_eq!(tree(&doc), "A0 <B0 <C0 A copy0 <B copy0 <C copy0 X0");
        doc.undo();
        assert_eq!(doc.duplicate_layers(&[0, 1, 3]), [3, 4, 7]);
        assert_eq!(tree(&doc), "A0 <B0 <C0 A copy0 <B copy0 <C copy0 X0 X copy0");
        doc.undo();
        assert_eq!(doc.duplicate_layers(&[1]), [2]);
        assert_eq!(tree(&doc), "A0 <B0 <B copy0 <C0 X0");
        doc.undo();

        doc.group_layers(&[0]);
        assert_eq!(tree(&doc), "A1 <B1 <C1 Group 10 X0");
        doc.undo();
        let excerpt = Excerpt::of_layers(doc.sprite(), &[0], 0).unwrap();
        doc.select_layer(3);
        doc.insert_excerpt(&excerpt, 0).unwrap();
        assert_eq!(tree(&doc), "A0 <B0 <C0 X0 A copy0 <B copy0 <C copy0");
        doc.undo();
        // Pasted into the middle it all joins.
        doc.select_layer(1);
        doc.insert_excerpt(&excerpt, 0).unwrap();
        assert_eq!(tree(&doc), "A0 <B0 <A copy0 <B copy0 <C copy0 <C0 X0");
    }

    #[test]
    fn dragging_through_a_stack_leaves_no_trace() {
        let mut doc = sample();
        doc.add_layer_on_top(false).unwrap();
        doc.rename_layer(3, "X");
        doc.commit();
        let before = doc.step_count();
        assert_eq!(doc.move_layers(&[3], 2, 0), [2]);
        assert_eq!(tree(&doc), "A0 <B0 <X0 <C0");
        doc.move_layers(&[2], 1, 0);
        assert_eq!(tree(&doc), "A0 <X0 <B0 <C0");
        doc.move_layers(&[1], 0, 0);
        assert_eq!((tree(&doc).as_str(), doc.step_count()), ("X0 A0 <B0 <C0", before + 1));
        doc.commit();

        // A stack keeps what is its own on the way through another one.
        let mut doc = sample();
        for name in ["X", "Y"] {
            let layer = doc.add_layer_on_top(false).unwrap();
            doc.rename_layer(layer, name);
        }
        doc.set_layers_clipped(&[4], true);
        doc.commit();
        assert_eq!(doc.move_layers(&[3], 1, 0), [1]);
        assert_eq!(tree(&doc), "A0 <X0 <Y0 <B0 <C0");
        assert_eq!(doc.layers_to_move(&[1]), [1, 2]);
        assert_eq!(doc.move_layers(&[1], 0, 0), [0]);
        assert_eq!(tree(&doc), "X0 <Y0 A0 <B0 <C0");
        // A clipped one that goes elsewhere belongs to what is there.
        doc.commit();
        doc.move_layers(&[4], 1, 0);
        assert_eq!(tree(&doc), "X0 <C0 <Y0 A0 <B0");
    }

    #[test]
    fn merging() {
        let with_x = || {
            let mut doc = sample();
            doc.add_layer_at(NewLayer::Image, Some("X"), LayerPlace::Below(0));
            paint(&mut doc, 2..=2, GREEN);
            doc
        };
        let layers: [(&[usize], &str); 7] = [
            // Onto its base, and two of the same stack.
            (&[2], "X0 A0 <C0"),
            (&[1, 2, 3], "X0 A0"),
            (&[2, 3], "X0 A0 <B0"),
            (&[3], "X0 A0 <B0"),
            // The whole stack goes along onto what is below.
            (&[1], "X0"),
            (&[0, 1], "X0"),
            // Something else, cut to the shape. The rest of the stack stays.
            (&[0, 2], "A0 <C0 X0"),
        ];
        for (chosen, expected) in layers {
            let mut doc = with_x();
            let before = row(&doc);
            doc.merge_layers(chosen);
            assert_eq!((tree(&doc).as_str(), row(&doc)), (expected, before), "{chosen:?}");
            doc.undo();
            assert_eq!(tree(&doc), "X0 A0 <B0 <C0");
        }
        // Merged clipped layers keep what does not show.
        let mut doc = with_x();
        doc.merge_layers(&[2, 3]);
        assert_eq!(doc.sprite().layers[2].cel(0).pixels(), [NONE, BLUE, BLUE, GREEN]);
        // A layer onto the topmost one of a stack takes all of that.
        let mut doc = sample();
        doc.add_layer_on_top(false).unwrap();
        paint(&mut doc, 3..=3, BLUE);
        doc.merge_layers(&[3]);
        assert_eq!((tree(&doc).as_str(), row(&doc)), ("A0", vec![RED, BLUE, NONE, BLUE]));

        let mut doc = with_x();
        doc.add_layer_on_top(false).unwrap();
        paint(&mut doc, 0..=0, BLUE);
        doc.toggle_layer_visible(1);
        doc.flatten_layers(true);
        assert_eq!(tree(&doc), "A0 <B0 <C0 Flattened0");
        assert_eq!(row(&doc), [BLUE, NONE, GREEN, NONE]);
        doc.undo();
        doc.toggle_layer_visible(1);
        let before = row(&doc);
        doc.flatten_layers(false);
        assert_eq!((tree(&doc).as_str(), row(&doc)), ("Flattened0", before));
    }

    #[test]
    fn indexed_sprites_and_tilemaps() {
        let mut doc = sample();
        let before = row(&doc);
        doc.convert_to_indexed();
        assert_eq!(row(&doc), before);
        doc.merge_layers(&[0, 1, 2]);
        assert_eq!(row(&doc), before);
        // Tiles as the shape.
        let mut doc = Document::new(4, 1);
        doc.add_tilemap(None, 1, 1);
        doc.stamp(1, 0, 1, RED);
        doc.commit();
        doc.add_layer();
        paint(&mut doc, 0..=3, BLUE);
        doc.set_layers_clipped(&[2], true);
        assert_eq!(row(&doc), [NONE, BLUE, NONE, NONE]);
    }

    #[test]
    fn new_layers_of_what_is_selected() {
        let mut doc = sample();
        doc.select_all();
        let frames = CelRange::between((0, 0), (2, 0));
        // It would be clipped to the hole that it leaves.
        doc.layer_from_selection(&[0], &frames, true);
        assert_eq!(tree(&doc), "A0 <B0 <C0 Layer 40");
        assert_eq!(doc.sprite().layers[3].cel(0).pixels(), [RED, RED, NONE, NONE]);
        doc.undo();
        doc.layer_from_selection(&[1], &frames, false);
        assert_eq!(tree(&doc), "A0 <B0 <Layer 40 <C0");
        assert_eq!(doc.sprite().layers[2].cel(0).pixels(), [NONE, BLUE, BLUE, NONE]);
    }

    #[test]
    fn a_background_as_the_base() {
        let mut doc = sample();
        doc.make_background(0);
        doc.set_layers_clipped(&[1, 2], true);
        assert_eq!(row(&doc)[1..], [BLUE, BLUE, GREEN]);
        // The onion skin leaves the background out.
        let skin = crate::OnionSkin { before: 1, after: 0, opacity: 200, fade: 0, tint: false, within: None };
        doc.add_frame(true);
        let onion: Option<Image> = doc.sprite().onion_skin(1, &skin);
        assert!(onion.is_some_and(|onion| onion.pixels()[3][3] > 0 && onion.pixels()[0][3] == 0));
    }

    /// Prints how long it takes: `cargo test --release -p sqb-core speed_of -- --ignored --nocapture`.
    #[test]
    #[ignore = "it is about time"]
    fn speed_of_a_large_stack() {
        let mut doc = Document::new(2048, 2048);
        for layer in 0..11 {
            if layer > 0 {
                doc.add_layer();
            }
            let pixels = (0..2048 * 2048).map(|i| if i / 2048 % 2 == layer % 2 { RED } else { BLUE });
            let picture = Image::from_pixels(2048, 2048, pixels.collect());
            doc.state.sprite.layers[layer].cels.set(0, std::sync::Arc::new(picture), 255);
        }
        for clipped in [false, true] {
            doc.set_layers_clipped(&(1..11).collect::<Vec<_>>(), clipped);
            let region = Region { x: 500, y: 500, width: 64, height: 64 };
            let time = |times: u32, work: &dyn Fn() -> Image| {
                let start = std::time::Instant::now();
                (0..times).for_each(|_| drop(std::hint::black_box(work())));
                start.elapsed() / times
            };
            let whole = time(5, &|| doc.sprite().flatten(0));
            let part = time(200, &|| doc.sprite().flatten_region(0, region));
            println!("clipped: {clipped}, whole: {whole:?}, 64 x 64: {part:?}");
        }
    }
}
