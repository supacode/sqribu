//! Which layers and frames of a sprite are taken.

use sqb_core::{Direction, Sprite};

use super::{Failure, job::Settings, options::Flag, values::numbers};

/// The value of `--frame-range`. The first frame is 0.
pub(super) fn range(value: &str) -> Result<(usize, usize), Failure> {
    let [from, to] = numbers::<usize, 2>(Flag::FrameRange, value)?;
    Ok((from.min(to), from.max(to)))
}

/// The names of a layer and of the groups that it is in, outermost first.
fn path(sprite: &Sprite, layer: usize) -> Vec<&str> {
    let mut path: Vec<&str> = sprite.parents(layer).chain([layer]).map(|i| sprite.layers()[i].name.as_str()).collect();
    // The layer itself comes last.
    let groups = path.len() - 1;
    path[..groups].reverse();
    path
}

/// A name or path of layers, where `*` stands for any name.
struct Filter<'a>(Vec<&'a str>);

impl<'a> Filter<'a> {
    fn all(sprite: &'a Sprite, names: &'a [String]) -> Vec<Self> {
        names.iter().map(|name| Self::new(sprite, name)).collect()
    }

    fn new(sprite: &'a Sprite, text: &'a str) -> Self {
        // A name that there is only once is enough to find a layer in groups.
        let mut called = (0..sprite.layers().len()).filter(|layer| sprite.layers()[*layer].name == text);
        match (called.next(), called.next()) {
            (Some(layer), None) => Self(path(sprite, layer)),
            _ => Self(text.split('/').collect()),
        }
    }

    fn has_star(&self) -> bool {
        self.0.last() == Some(&"*")
    }

    fn starts(&self, path: &[&str]) -> bool {
        std::iter::zip(&self.0, path).all(|(name, part)| name == part || *name == "*")
    }

    /// Exactly these, or also all that is in them after a `*`.
    fn takes(&self, path: &[&str]) -> bool {
        let enough = if self.has_star() { self.0.len() <= path.len() } else { self.0.len() == path.len() };
        enough && self.starts(path)
    }

    /// Always with all that is in them.
    fn leaves_out(&self, path: &[&str]) -> bool {
        self.0.len() <= path.len() && self.starts(path)
    }
}

/// Shows only the layers that are asked for. Groups come with what is visible in
/// them, and `group/*` also with what is hidden.
fn with_layers(sprite: &Sprite, settings: &Settings) -> Result<Sprite, String> {
    let Settings { layers, ignored_layers, .. } = settings;
    let (wanted, ignored) = (Filter::all(sprite, layers), Filter::all(sprite, ignored_layers));
    let count = sprite.layers().len();
    let is_ignored: Vec<bool> = (0..count)
        .map(|layer| ignored.iter().any(|filter| filter.leaves_out(&path(sprite, layer))))
        .collect();
    let mut shown: Vec<bool> = if wanted.is_empty() {
        (0..count).map(|layer| sprite.is_visible(layer)).collect()
    } else {
        (0..count).map(|layer| wanted.iter().any(|filter| filter.takes(&path(sprite, layer)))).collect()
    };
    if !shown.contains(&true) && !wanted.is_empty() {
        return Err(t!("cli.choosing.no_layer", layers = layers.join("” or “")));
    }

    let chosen = shown.clone();
    for group in (0..count).filter(|layer| chosen[*layer] && sprite.layers()[*layer].is_group()) {
        let inside = sprite.contents(group);
        if inside.clone().any(|layer| chosen[layer]) {
            continue;
        }
        for layer in inside {
            let between = sprite.parents(layer).take_while(|parent| *parent != group);
            shown[layer] = between.chain([layer]).all(|i| sprite.layers()[i].visible);
        }
    }
    let mut result = sprite.clone();
    for layer in 0..count {
        shown[layer] &= !is_ignored[layer];
    }
    for layer in 0..count {
        let holds_some = sprite.contents(layer).any(|inside| shown[inside]);
        result.show_layer(layer, shown[layer] || holds_some);
    }
    // Clipped ones are cut the way they are with all layers.
    Ok(result.with_shapes_of(sprite, true))
}

/// The part of a sprite that the options leave.
pub(super) struct Chosen {
    /// All frames, but only the layers that are wanted.
    pub(super) sprite: Sprite,
    /// Whether that is a single layer.
    pub(super) one_layer: bool,
    pub(super) tag: Option<usize>,
}

impl Settings {
    pub(super) fn choose(&self, sprite: &Sprite) -> Result<Chosen, String> {
        let some = !self.layers.is_empty() || !self.ignored_layers.is_empty();
        let sprite = if some { with_layers(sprite, self)? } else { sprite.clone() };
        let shown = |layer: &usize| sprite.is_visible(*layer) && sprite.layers()[*layer].is_artwork();
        let one_layer = !self.layers.is_empty() && (0..sprite.layers().len()).filter(shown).count() == 1;
        let tag = match &self.tag {
            None => None,
            Some(name) => {
                let tag = sprite.tags().iter().position(|tag| tag.name == *name);
                Some(tag.ok_or_else(|| t!("cli.choosing.no_tag", name = name))?)
            }
        };
        if self.range.is_some_and(|(from, _)| tag.is_none() && from >= sprite.frames().len()) {
            return Err(t!("cli.choosing.no_frames_in_range").into());
        }
        Ok(Chosen { sprite, one_layer, tag })
    }

    /// Those in the range. If only one tag is wanted, that counts from its start.
    fn in_range(&self, tag: Option<(usize, usize)>, frame: usize) -> bool {
        self.range.is_none_or(|(from, to)| match tag {
            None => (from..=to).contains(&frame),
            // There always is something left of it.
            Some((first, last)) => ((first + from).min(last)..=(first + to).min(last)).contains(&frame),
        })
    }

    /// The frames of a tag or of all, in the order they are to be saved in.
    pub(super) fn frames(&self, sprite: &Sprite, tag: Option<usize>, only_tag: bool) -> Result<Vec<usize>, String> {
        let ends = tag.map(|tag| (sprite.tags()[tag].from, sprite.tags()[tag].to));
        let (first, last) = ends.unwrap_or((0, sprite.frames().len() - 1));
        let order = if self.play_subtags {
            let direction = tag.map_or(Direction::Forward, |tag| sprite.tags()[tag].direction);
            sprite.playing_order(tag, direction, true, false).ok_or(t!("cli.choosing.subtags_too_long"))?
        } else {
            (first..=last).collect()
        };
        Ok(order.into_iter().filter(|frame| self.in_range(ends.filter(|_| only_tag), *frame)).collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sqb_core::Document;

    /// Bottom to top: a group "items" with "gun" (hidden) and "sword", a group
    /// "hero" with "body" and "gun", and "sky".
    fn sprite() -> Sprite {
        let mut doc = Document::new(1, 1);
        for (layer, name) in ["gun", "sword", "body", "gun", "sky"].into_iter().enumerate() {
            if layer > 0 {
                doc.add_layer();
            }
            doc.rename_layer(layer, name);
        }
        doc.group_layers(&[2, 3]);
        doc.rename_layer(4, "hero");
        doc.group_layers(&[0, 1]);
        doc.rename_layer(2, "items");
        doc.set_layers_visible(&[0], false);
        doc.sprite().clone()
    }

    fn shown(layers: &[&str], ignored: &[&str]) -> String {
        let all = |names: &[&str]| names.iter().map(|name| (*name).to_owned()).collect();
        let settings = Settings { layers: all(layers), ignored_layers: all(ignored), ..Default::default() };
        let sprite = with_layers(&sprite(), &settings).unwrap();
        let shown = (0..sprite.layers().len()).filter(|i| sprite.is_visible(*i) && !sprite.layers()[*i].is_group());
        shown.map(|layer| path(&sprite, layer).join("/")).collect::<Vec<_>>().join(" ")
    }

    #[test]
    fn layers_by_name_and_path() {
        for (layers, ignored, expected) in [
            (&["sky"][..], &[][..], "sky"),
            // A single one is found in its group, also if it is hidden.
            (&["sword"], &[], "items/sword"),
            (&["items/gun"], &[], "items/gun"),
            (&["items"], &[], "items/sword"),
            (&["items/*"], &[], "items/gun items/sword"),
            (&["*/gun"], &[], "items/gun hero/gun"),
            (&["*"], &[], "items/gun items/sword hero/body hero/gun sky"),
            (&["*"], &["items"], "hero/body hero/gun sky"),
            (&["*"], &["items/*", "sky"], "hero/body hero/gun"),
            (&["hero", "sky"], &["hero/gun"], "hero/body sky"),
            // Without any, it is about the visible ones.
            (&[], &["body", "nothing"], "items/sword hero/gun sky"),
        ] {
            assert_eq!(shown(layers, ignored), expected, "{layers:?} {ignored:?}");
        }
        // There are two of these, but not at the top.
        let settings = Settings { layers: vec!["gun".into()], ..Default::default() };
        assert_eq!(with_layers(&sprite(), &settings).unwrap_err(), "There is no layer “gun”.");
    }
}
