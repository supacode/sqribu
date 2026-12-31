//! Changing layers, several at once if need be. Contents of groups come along,
//! whether they are among the given layers or not.

use crate::{
    BlendMode, Document, Layer, LayerKind, MAX_LAYERS, Sprite,
    blend::scale_u8,
    document::{Merge, copy_name, new_layer},
};

/// What [`Document::solo_layers`] did: which layers were on before, and after.
#[derive(Clone, PartialEq)]
pub(crate) struct Solo {
    before: Vec<bool>,
    after: Vec<bool>,
}

impl Sprite {
    /// The given layers from bottom to top, without those that are in a group
    /// which is also given.
    pub fn outermost(&self, layers: &[usize]) -> Vec<usize> {
        let mut found: Vec<usize> =
            layers.iter().copied().filter(|layer| *layer < self.layers.len()).collect();
        found.sort_unstable();
        found.dedup();
        let all = found.clone();
        found.retain(|layer| !self.parents(*layer).any(|parent| all.binary_search(&parent).is_ok()));
        found
    }

    /// For every layer, whether it is one of the given ones or in one of them.
    pub fn with_contents(&self, layers: &[usize]) -> Vec<bool> {
        let mut within = vec![false; self.layers.len()];
        for layer in self.outermost(layers) {
            within[self.contents(layer).start..=layer].fill(true);
        }
        within
    }

    /// The sprite with only the `lit` layers as they are, and the others at a part
    /// of their opacity. Groups are left alone, as it is their contents that fade.
    /// A base fades everything clipped to it, so it stays if one of those is lit.
    pub fn faded(&self, lit: &[bool], opacity: u8) -> Self {
        let mut sprite = self.clone();
        let mut lit = lit.to_vec();
        for base in 0..self.layers.len() {
            let clipped = self.clipped_to(base);
            if clipped.is_empty() {
                continue;
            }
            let (start, all) = (self.contents(base).start, self.with_contents(&clipped));
            let any = (0..all.len()).any(|layer| all[layer] && lit[layer]);
            if any {
                lit[start..=base].fill(true);
            } else if !lit[start..=base].contains(&true) {
                // Not twice.
                std::iter::zip(&mut lit, all).for_each(|(lit, clipped)| *lit |= clipped);
            }
        }
        for (layer, _) in sprite.layers.iter_mut().zip(lit).filter(|(layer, lit)| !*lit && !layer.is_group()) {
            layer.opacity = scale_u8(layer.opacity, opacity);
        }
        sprite
    }

    /// Removes layers, and the tilesets that nothing uses any more.
    pub(crate) fn drop_layers(&mut self, gone: &[bool]) -> Vec<Layer> {
        let all = std::mem::take(&mut self.layers);
        let (mut removed, mut kept) = (Vec::new(), Vec::new());
        for (layer, gone) in all.into_iter().zip(gone) {
            if *gone { removed.push(layer) } else { kept.push(layer) }
        }
        self.layers = kept;
        self.drop_tilesets(removed.iter().filter_map(Layer::tileset).collect());
        removed
    }

    /// Removes those of the given tilesets that no layer uses.
    pub(crate) fn drop_tilesets(&mut self, mut unused: Vec<usize>) {
        unused.sort_unstable();
        unused.dedup();
        unused.retain(|i| self.layers.iter().all(|l| l.tileset() != Some(*i)));
        for index in unused.into_iter().rev() {
            self.tilesets.remove(index);
            for layer in &mut self.layers {
                if let LayerKind::Tilemap { tileset } = &mut layer.kind {
                    *tileset -= usize::from(*tileset > index);
                }
            }
        }
    }

    /// Which layers have their own switch on.
    fn switches(&self) -> Vec<bool> {
        self.layers.iter().map(|layer| layer.visible).collect()
    }
}

impl Document {
    /// Puts layers into a new group where the topmost of them is, and selects
    /// that. The background cannot be in one.
    pub fn group_layers(&mut self, layers: &[usize]) {
        let tops = self.sprite().with_clipped(&self.sprite().without_background(layers));
        let Some(topmost) = tops.last().copied() else {
            return;
        };
        // What is all clipped to the same layer stays so as a group.
        let clipped = self.sprite().common_base(&tops).is_some();
        if self.sprite().layers.len() >= MAX_LAYERS {
            return;
        }
        let within = self.sprite().with_contents(&tops);
        self.named(t!("undo.group_layers")).edit(None, |state| {
            let sprite = &mut state.sprite;
            let level = sprite.layers[topmost].level;
            let mut group = new_layer(sprite, LayerKind::Group, t!("names.group"), level);
            group.clipped = clipped;
            tops.iter().for_each(|top| sprite.layers[*top].clipped &= !clipped);
            raise(sprite, &tops, level + 1);
            let below = within[..topmost].iter().filter(|within| !**within).count();
            let (inside, mut others) = split(std::mem::take(&mut sprite.layers), &within);
            state.layer = below + inside.len();
            others.splice(below..below, inside.into_iter().chain([group]));
            sprite.layers = others;
        });
    }

    pub fn can_group_layers(&self, layers: &[usize]) -> bool {
        !self.sprite().without_background(layers).is_empty()
    }

    pub fn group_layer(&mut self) {
        self.group_layers(&[self.active_layer()]);
    }

    pub fn can_duplicate_layers(&self, layers: &[usize]) -> bool {
        let sprite = self.sprite();
        let count = sprite.with_contents(&sprite.with_clipped(layers)).iter().filter(|within| **within).count();
        self.sprite().layers.len() + count <= MAX_LAYERS
    }

    /// Puts a copy of each layer above it. What is clipped to it comes along, and the
    /// copies go above all of that. Returns those of the given layers, one of which is active.
    pub fn duplicate_layers(&mut self, layers: &[usize]) -> Vec<usize> {
        let sprite = self.sprite();
        let tops = sprite.outermost(layers);
        if tops.is_empty() || !self.can_duplicate_layers(&tops) {
            return Vec::new();
        }
        // Each with what goes along, and the layer that the copies go above.
        let mut blocks: Vec<(usize, Vec<usize>)> = Vec::new();
        for top in &tops {
            if sprite.base_of(*top).is_some_and(|base| tops.contains(&base)) {
                continue;
            }
            let along = sprite.clipped_to(*top);
            let above = along.last().copied().unwrap_or(*top);
            blocks.push((above, std::iter::once(*top).chain(along).collect()));
        }
        blocks.sort_unstable();
        let mut copies = Vec::new();
        self.named(t!("undo.duplicate_layer")).edit(None, |state| {
            let (mut added, mut active) = (0, None);
            for (above, block) in blocks {
                let mut next = above + added + 1;
                for original in block {
                    // As far up as there are copies below. Those of its own block are above it.
                    let layer = original + added;
                    let start = state.sprite.contents(layer).start;
                    let layers = &mut state.sprite.layers;
                    let mut copy = layers[start..=layer].to_vec();
                    copy.iter_mut().for_each(|layer| layer.id = None);
                    if let Some(top) = copy.last_mut() {
                        top.background = false;
                        top.name = copy_name(&top.name, |name| layers.iter().any(|l| l.name == name));
                    }
                    let count = copy.len();
                    layers.splice(next..next, copy);
                    next += count;
                    copies.push((original, next - 1));
                    if original == state.layer {
                        active = Some(next - 1);
                    }
                }
                added = next - above - 1;
            }
            copies.retain(|(original, _)| tops.contains(original));
            state.layer = active.or(copies.last().map(|(_, copy)| *copy)).unwrap_or(state.layer);
        });
        copies.into_iter().map(|(_, copy)| copy).collect()
    }

    pub fn duplicate_layer(&mut self) {
        self.duplicate_layers(&[self.active_layer()]);
    }

    /// Whether anything would be left without them.
    pub fn can_remove_layers(&self, layers: &[usize]) -> bool {
        self.sprite().with_contents(layers).contains(&false)
    }

    pub fn remove_layers(&mut self, layers: &[usize]) {
        let gone = self.sprite().with_contents(layers);
        let first = gone.iter().position(|gone| *gone);
        if let Some(first) = first.filter(|_| gone.contains(&false)) {
            self.named(t!("undo.delete_layer")).edit(None, |state| {
                state.sprite.drop_layers(&gone);
                state.layer = first.saturating_sub(1);
            });
        }
    }

    pub fn remove_layer(&mut self) {
        self.remove_layers(&[self.active_layer()]);
    }

    /// Moves layers next to each other, so that `to` other layers are below
    /// them. `level` says how many groups they should be in, as far as there is
    /// a choice at that position. Returns where they are now. The background is
    /// left out, and nothing goes below it. What is clipped to them comes along, and in
    /// the middle of other clipped layers they are clipped too.
    pub fn move_layers(&mut self, layers: &[usize], to: usize, level: u16) -> Vec<usize> {
        let sprite = self.sprite();
        let given = sprite.outermost(&sprite.without_background(layers));
        let tops = self.layers_to_move(&given);
        let within = sprite.with_contents(&tops);
        // Without those that nobody has counted on.
        let known = sprite.with_contents(&given);
        let along = (0..within.len()).filter(|layer| !known[*layer]).take(to).filter(|layer| within[*layer]).count();
        let to = to - along;
        let others: Vec<&Layer> = std::iter::zip(&sprite.layers, &within)
            .filter_map(|(layer, within)| (!within).then_some(layer))
            .collect();
        let to = to.max(usize::from(sprite.has_background())).min(others.len());
        let highest = others.get(to).map_or(0, |above| above.level + u16::from(above.is_group()));
        let lowest = to.checked_sub(1).map_or(0, |below| others[below].level);
        let level = level.max(lowest).min(highest);

        // How many of those that move are below each one, and itself.
        let mut count = 0;
        let mut place = Vec::with_capacity(within.len());
        for within in &within {
            count += usize::from(*within);
            place.push((to + count).saturating_sub(1));
        }
        let moved: Vec<usize> = given.iter().map(|top| place[*top]).collect();
        let stay = (0..within.len()).all(|layer| !within[layer] || place[layer] == layer);
        if tops.is_empty() || (stay && tops.iter().all(|top| sprite.layers[*top].level == level)) {
            return moved;
        }
        let clipped = self.clipped_before_drag();
        let last = place.iter().zip(&within).filter_map(|(place, within)| within.then_some(*place)).max().unwrap_or(0);
        self.named(t!("undo.move_layer")).edit(Some(Merge::LayerOrder), |state| {
            for layer in &mut state.sprite.layers {
                layer.clipped = clipped.get(&layer.key.number()).copied().unwrap_or(layer.clipped);
            }
            raise(&mut state.sprite, &tops, level);
            let (inside, mut others) = split(std::mem::take(&mut state.sprite.layers), &within);
            others.splice(to..to, inside);
            state.sprite.layers = others;
            state.layer = match within[state.layer] {
                true => place[state.layer],
                false => moved.last().copied().unwrap_or(0),
            };
            let tops: Vec<usize> = tops.iter().map(|top| place[*top]).collect();
            state.sprite.join_stack(&tops, last);
        });
        moved
    }

    pub fn move_layer(&mut self, to: usize, level: u16) {
        self.move_layers(&[self.active_layer()], to, level);
    }

    /// Changes something about each layer, unless it is that way already.
    pub(crate) fn change_layers(&mut self, layers: &[usize], merge: Option<Merge>, change: impl Fn(&mut Layer)) {
        let name = self.name.take().unwrap_or(t!("undo.layer_properties"));
        let differs = |layer: &usize| {
            let old = &self.sprite().layers[*layer];
            let mut new = old.clone();
            change(&mut new);
            new != *old
        };
        if layers.iter().any(differs) {
            self.named(name).edit(merge, |state| {
                layers.iter().for_each(|layer| change(&mut state.sprite.layers[*layer]));
            });
        }
    }

    /// Only their own switches, not those of the groups around them.
    pub fn set_layers_visible(&mut self, layers: &[usize], visible: bool) {
        self.named(t!("undo.show_or_hide_layer")).change_layers(layers, None, |layer| layer.visible = visible);
    }

    pub fn toggle_layer_visible(&mut self, layer: usize) {
        self.set_layers_visible(&[layer], !self.sprite().layers[layer].visible);
    }

    pub fn set_layers_locked(&mut self, layers: &[usize], locked: bool) {
        self.named(t!("undo.lock_or_unlock_layer")).change_layers(layers, None, |layer| layer.locked = locked);
    }

    pub fn toggle_layer_locked(&mut self, layer: usize) {
        self.set_layers_locked(&[layer], !self.sprite().layers[layer].locked);
    }

    /// Whether new frames get links to what a layer has, instead of copies.
    pub fn set_layers_continuous(&mut self, layers: &[usize], continuous: bool) {
        self.named(t!("undo.continuous_layer")).change_layers(layers, None, |layer| layer.continuous = continuous && !layer.is_group());
    }

    pub fn toggle_layer_continuous(&mut self, layer: usize) {
        self.set_layers_continuous(&[layer], !self.sprite().layers[layer].continuous);
    }

    pub fn set_layers_opacity(&mut self, layers: &[usize], opacity: u8) {
        let layers = &self.sprite().without_background(layers);
        let differs = |layer: &usize| self.sprite().layers[*layer].opacity != opacity;
        if let Some(first) = layers.iter().copied().find(differs) {
            // While dragging a slider, it is the same as before.
            let first = layers.first().copied().unwrap_or(first);
            let groups = layers.iter().any(|layer| self.sprite().layers[*layer].is_group());
            self.named(t!("undo.layer_opacity")).edit(Some(Merge::Opacity(first)), |state| {
                layers.iter().for_each(|layer| state.sprite.layers[*layer].opacity = opacity);
                state.sprite.blend_groups |= groups;
            });
        }
    }

    pub fn set_layer_opacity(&mut self, layer: usize, opacity: u8) {
        self.set_layers_opacity(&[layer], opacity);
    }

    pub fn set_layers_blend(&mut self, layers: &[usize], blend: BlendMode) {
        let layers = &self.sprite().without_background(layers);
        if layers.iter().any(|layer| self.sprite().layers[*layer].blend != blend) {
            let groups = layers.iter().any(|layer| self.sprite().layers[*layer].is_group());
            self.named(t!("undo.blend_mode")).edit(None, |state| {
                layers.iter().for_each(|layer| state.sprite.layers[*layer].blend = blend);
                state.sprite.blend_groups |= groups;
            });
        }
    }

    pub fn set_layer_blend(&mut self, layer: usize, blend: BlendMode) {
        self.set_layers_blend(&[layer], blend);
    }

    /// What is on if only some layers show.
    fn solo(&self, layers: &[usize]) -> Vec<bool> {
        let sprite = self.sprite();
        let mut shown = sprite.switches();
        let within = sprite.with_contents(layers);
        std::iter::zip(&mut shown, within).for_each(|(shown, within)| *shown &= within);
        for top in sprite.outermost(layers) {
            shown[top] = true;
            sprite.parents(top).for_each(|parent| shown[parent] = true);
            // There would be nothing to see without what it is clipped to.
            for base in std::iter::once(top).chain(sprite.parents(top)).filter_map(|layer| sprite.base_of(layer)) {
                shown[base] = true;
                sprite.contents(base).for_each(|inside| shown[inside] = sprite.layers[inside].visible);
            }
        }
        shown
    }

    /// Whether [`Self::solo_layers`] would show the others again.
    pub fn is_solo(&self, layers: &[usize]) -> bool {
        let now = self.sprite().switches();
        self.solo.as_ref().is_some_and(|solo| solo.after == now) && self.solo(layers) == now
    }

    /// Hides all other layers, or shows those again that were visible before.
    /// Going from one layer to another does not forget which ones those are.
    pub fn solo_layers(&mut self, layers: &[usize]) {
        let now = self.sprite().switches();
        let known = self.solo.take().filter(|solo| solo.after == now);
        let after = self.solo(layers);
        let shown = match known {
            Some(solo) if after == now => solo.before,
            known => {
                let before = known.map_or(now.clone(), |solo| solo.before);
                self.solo = Some(Solo { before, after: after.clone() });
                after
            }
        };
        if shown != now {
            self.named(t!("undo.show_layers")).edit(None, |state| {
                for (layer, shown) in state.sprite.layers.iter_mut().zip(shown) {
                    layer.visible = shown;
                }
            });
        }
    }
}

/// Puts layers into so many groups, with everything in them.
pub(crate) fn raise(sprite: &mut Sprite, tops: &[usize], level: u16) {
    // All at once, or a raised one would seem to be in the next.
    let moving: Vec<_> = tops.iter().map(|top| (sprite.contents(*top).start..=*top, sprite.layers[*top].level)).collect();
    for (layers, old) in moving {
        for layer in layers {
            sprite.layers[layer].level = sprite.layers[layer].level - old + level;
        }
    }
}

/// Those that are chosen, and the others.
fn split(layers: Vec<Layer>, chosen: &[bool]) -> (Vec<Layer>, Vec<Layer>) {
    let (inside, others): (Vec<_>, Vec<_>) = layers.into_iter().zip(chosen).partition(|(_, chosen)| **chosen);
    let layers = |pairs: Vec<(Layer, &bool)>| pairs.into_iter().map(|(layer, _)| layer).collect();
    (layers(inside), layers(others))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// From bottom to top, each with its level.
    fn tree(doc: &Document) -> String {
        let layers = doc.sprite().layers().iter();
        let names: Vec<String> = layers.map(|layer| format!("{}{}", layer.name, layer.level)).collect();
        names.join(" ")
    }

    /// A, then B and C in the group G, then D.
    fn sample() -> Document {
        let mut doc = Document::new(4, 4);
        for _ in 0..3 {
            doc.add_layer();
        }
        doc.group_layers(&[1, 2]);
        for (layer, name) in ["A", "B", "C", "G", "D"].into_iter().enumerate() {
            doc.rename_layer(layer, name);
        }
        assert_eq!(tree(&doc), "A0 B1 C1 G0 D0");
        doc
    }

    #[test]
    fn all_but_the_lit_layers_fade() {
        const RED: crate::Color = [200, 40, 30, 255];
        let mut doc = Document::new(3, 1);
        for x in 0..3 {
            if x > 0 {
                doc.add_layer();
            }
            doc.stamp(x, 0, 1, RED);
            doc.commit();
        }
        doc.set_layer_opacity(0, 128);
        // Puts the second layer into a group, which goes above it.
        doc.group_layers(&[1]);
        let alphas = |lit: &[usize]| {
            let sprite = doc.sprite();
            let picture = sprite.faded(&sprite.with_contents(lit), 100).flatten(0);
            picture.pixels().iter().map(|pixel| pixel[3]).collect::<Vec<_>>()
        };
        assert_eq!(alphas(&[0]), [128, 100, 100]);
        assert_eq!(alphas(&[1]), [50, 255, 100]);
        // A group stands for what is in it.
        assert_eq!(alphas(&[2]), [50, 255, 100]);
        assert_eq!(alphas(&[0, 3]), [128, 100, 255]);
    }

    #[test]
    fn grouping_and_duplicating_several() {
        let mut doc = sample();
        // From different places: they go where the topmost one is.
        doc.group_layers(&[2, 0]);
        assert_eq!(tree(&doc), "B1 A2 C2 Group 11 G0 D0");
        assert_eq!(doc.active_layer(), 3);
        doc.undo();
        doc.group_layers(&[4, 3, 1]);
        assert_eq!(tree(&doc), "A0 B2 C2 G1 D1 Group 10");
        doc.undo();

        doc.select_layer(3);
        assert_eq!(doc.duplicate_layers(&[0, 2, 3]), [1, 7]);
        assert_eq!(tree(&doc), "A0 A copy0 B1 C1 G0 B1 C1 G copy0 D0");
        assert_eq!(doc.active_layer(), 7);
        doc.undo();
        assert_eq!(tree(&doc), "A0 B1 C1 G0 D0");
    }

    #[test]
    fn moving_several() {
        let mut doc = sample();
        doc.select_layer(4);
        // Into the group, between those in there.
        assert_eq!(doc.move_layers(&[4, 0], 1, 1), [1, 2]);
        assert_eq!(tree(&doc), "B1 A1 D1 C1 G0");
        assert_eq!(doc.active_layer(), 2);
        // Dragging on is the same step.
        assert_eq!(doc.move_layers(&[1, 2], 3, 5), [3, 4]);
        assert_eq!(tree(&doc), "B1 C1 G0 A0 D0");
        doc.undo();
        assert_eq!(tree(&doc), "A0 B1 C1 G0 D0");
        // Where they already are.
        let undone = doc.can_redo();
        assert_eq!(doc.move_layers(&[1, 3], 1, 0), [3]);
        assert_eq!(doc.can_redo(), undone);
        doc.move_layers(&[0, 1], 0, 0);
        assert_eq!(tree(&doc), "A0 B0 C1 G0 D0");
    }

    #[test]
    fn removing_and_changing_several() {
        let mut doc = sample();
        assert!(!doc.can_remove_layers(&[0, 3, 4]));
        doc.remove_layers(&[0, 3, 4]);
        assert_eq!(tree(&doc), "A0 B1 C1 G0 D0");
        doc.remove_layers(&[4, 1]);
        assert_eq!(tree(&doc), "A0 C1 G0");
        assert_eq!(doc.active_layer(), 0);
        doc.undo();

        doc.set_layers_opacity(&[0, 1], 100);
        doc.set_layers_opacity(&[0, 1], 90);
        doc.set_layers_locked(&[0, 1], true);
        let opacity = |doc: &Document| [0, 1, 2].map(|layer: usize| doc.sprite().layers()[layer].opacity);
        assert_eq!(opacity(&doc), [90, 90, 255]);
        doc.undo();
        assert_eq!(opacity(&doc), [90, 90, 255]);
        doc.undo();
        assert_eq!(opacity(&doc), [255; 3]);
    }

    #[test]
    fn showing_only_some_layers() {
        let mut doc = sample();
        doc.toggle_layer_visible(0);
        doc.toggle_layer_visible(3);
        let shown = |doc: &Document| doc.sprite().switches();
        let before = shown(&doc);
        doc.solo_layers(&[1]);
        assert_eq!(shown(&doc), [false, true, false, true, false]);
        assert!(doc.is_solo(&[1]) && !doc.is_solo(&[2]));
        doc.solo_layers(&[0]);
        assert_eq!(shown(&doc), [true, false, false, false, false]);
        doc.solo_layers(&[0]);
        assert_eq!(shown(&doc), before);
        // If something else has been changed meanwhile, that is the new start.
        doc.solo_layers(&[4]);
        doc.toggle_layer_visible(0);
        doc.solo_layers(&[4]);
        assert_eq!(shown(&doc), [false, false, false, false, true]);
        doc.solo_layers(&[4]);
        assert_eq!(shown(&doc), [true, false, false, false, true]);
    }
}
