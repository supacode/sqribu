//! What is selected in the timeline, the palette and so on, as `app.range` for
//! scripts.

use mlua::{Lua, Table, UserData, UserDataFields, UserDataMethods, Value};
use sprite_core::Document;

use super::{
    super::App,
    geometry::whole,
    host,
    parts::{CelRef, LayerRef, SpriteRef, gone, is_same, or_nil},
    slices::SliceRef,
    stand_in::{cel_image, frame, frame_number, has_cel},
};

/// What was selected, by the number that scripts know it as.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Kind {
    #[default]
    Nothing = 0,
    Cels = 1,
    Frames = 2,
    Layers = 4,
}

/// What the timeline shows as selected, and what is active there.
type Shown = (usize, usize, Vec<usize>, Vec<usize>, Vec<usize>);

/// Layers and frames that a script has selected. The app can only select one of
/// both, so this remembers the other, until the user selects something else.
pub(super) struct Held {
    project: u64,
    kind: Kind,
    layers: Vec<LayerRef>,
    frames: Vec<usize>,
    /// What the timeline showed when the script last ran.
    shown: Option<Shown>,
}

impl App {
    fn shown_selection(&self) -> Shown {
        let doc = &self.project.doc;
        let cels = self.selected_cels();
        let cels = vec![*cels.layers().start(), *cels.layers().end(), *cels.frames().start(), *cels.frames().end()];
        (doc.active_layer(), doc.active_frame(), self.selected_layers(), self.selected_frames(), cels)
    }

    /// Before a script goes on: forgets its selection if there is another one now.
    pub(super) fn check_script_range(&mut self) {
        let is_same = |held: &Held| held.project == self.project.id() && held.shown == Some(self.shown_selection());
        if !self.scripts.range.as_ref().is_none_or(is_same) {
            self.scripts.range = None;
        }
    }

    /// The same for after it has run.
    pub(super) fn keep_script_range(&mut self) {
        if self.scripts.range.is_some() {
            let shown = Some(self.shown_selection());
            self.scripts.range.iter_mut().for_each(|held| held.shown.clone_from(&shown));
        }
    }

    /// The layers and frames for scripts, in order.
    fn script_range(&self) -> (Kind, Vec<usize>, Vec<usize>) {
        let doc = &self.project.doc;
        let (layer, frame) = (vec![doc.active_layer()], vec![doc.active_frame()]);
        let or = |list: Vec<usize>, active: Vec<usize>| if list.is_empty() { active } else { list };
        if let Some(held) = self.scripts.range.as_ref().filter(|held| held.project == self.project.id()) {
            let layers = held.layers.iter().filter_map(|layer| layer.find(doc).ok()).collect();
            let count = doc.sprite().frames().len();
            let frames = held.frames.iter().copied().filter(|frame| *frame < count).collect();
            return (held.kind, or(layers, layer), or(frames, frame));
        }
        let (layers, frames, cels) = (self.selected_layers(), self.selected_frames(), self.selected_cels());
        if self.project.frames.is_some() && self.has_several_frames() {
            (Kind::Frames, layer, frames)
        } else if self.project.cels.is_some() && !cels.is_single() {
            (Kind::Cels, cels.layers().collect(), cels.frames().collect())
        } else if self.project.layers.is_some() && layers != layer {
            (Kind::Layers, layers, frame)
        } else {
            (Kind::Nothing, layer, frame)
        }
    }

    /// Selects layers or frames for a script, and keeps the others. None ends that.
    fn hold_script_range(&mut self, layers: Option<Vec<usize>>, frames: Option<Vec<usize>>) {
        let Some(sprite) = SpriteRef::active(self) else {
            return;
        };
        let (_, old_layers, old_frames) = self.script_range();
        let chosen = layers.as_ref().or(frames.as_ref());
        let kind = match (&layers, chosen.is_none_or(Vec::is_empty)) {
            (_, true) => Kind::Nothing,
            (Some(_), _) => Kind::Layers,
            (None, _) => Kind::Frames,
        };
        self.project.cels = None;
        self.show_layer_selection(layers.clone().unwrap_or_default());
        self.show_frame_selection(frames.clone().unwrap_or_default());
        let doc = &self.project.doc;
        let layers = layers.unwrap_or(old_layers).into_iter().map(|layer| LayerRef::new(sprite, doc, layer)).collect();
        let held = Held { project: self.project.id(), kind, layers, frames: frames.unwrap_or(old_frames), shown: None };
        self.scripts.range = (kind != Kind::Nothing).then_some(held);
    }
}

/// What was selected when a script asked for it.
#[derive(Default)]
struct Range {
    sprite: Option<SpriteRef>,
    kind: Kind,
    layers: Vec<LayerRef>,
    frames: Vec<usize>,
    cels: Vec<CelRef>,
    colors: Vec<usize>,
    tiles: Vec<usize>,
    slices: Vec<SliceRef>,
}

impl Range {
    fn now(app: &App) -> Self {
        let Some(sprite) = SpriteRef::active(app) else {
            return Self::default();
        };
        let doc = app.document();
        let (kind, layers, frames) = app.script_range();
        let places = layers.iter().flat_map(|layer| frames.iter().map(|frame| (*layer, *frame)));
        let cels = places.filter(|(layer, frame)| has_cel(doc, *layer, *frame));
        let colors = doc.sprite().palette().len();
        Self {
            sprite: Some(sprite),
            kind,
            cels: cels.map(|(layer, frame)| CelRef::new(sprite, doc, layer, frame)).collect(),
            layers: layers.iter().map(|layer| LayerRef::new(sprite, doc, *layer)).collect(),
            colors: app.selected_colors().into_iter().filter(|place| *place < colors).collect(),
            tiles: app.selected_tiles(),
            slices: app.selected_slices().into_iter().map(|slice| SliceRef::new(sprite, &doc.sprite().slices()[slice])).collect(),
            frames,
        }
    }

    fn sprite(&self) -> mlua::Result<SpriteRef> {
        self.sprite.ok_or_else(|| gone("sprite"))
    }

    /// Selects something else, and what is selected is what there is after that.
    fn change(&mut self, change: impl FnOnce(&mut App) -> mlua::Result<()>) -> mlua::Result<()> {
        *self = host::with(|app| {
            if SpriteRef::active(app).is_some() {
                change(app)?;
            }
            Ok(Self::now(app))
        })?;
        Ok(())
    }

    /// Pictures of the cels, once for linked ones.
    fn images(&self, lua: &Lua, wanted: impl Fn(&Document, usize) -> bool) -> mlua::Result<Table> {
        let mut known = std::collections::HashSet::new();
        let table = lua.create_table()?;
        for cel in self.cels.iter().filter(|cel| known.insert(cel.key)) {
            if cel.doc(|doc, layer, _| Ok(wanted(doc, layer)))? {
                table.raw_push(cel_image(*cel)?)?;
            }
        }
        Ok(table)
    }
}

/// The values of a table, or none.
fn values(value: &Value) -> mlua::Result<Vec<Value>> {
    match value {
        Value::Table(table) => table.pairs::<Value, Value>().map(|pair| pair.map(|(_, value)| value)).collect(),
        _ => Ok(Vec::new()),
    }
}

/// The places that a table has, in order.
fn places(value: &Value) -> mlua::Result<Vec<usize>> {
    let places = values(value)?;
    Ok(sorted(places.iter().filter_map(|place| usize::try_from(whole(place)?).ok()).collect()))
}

fn sorted(mut places: Vec<usize>) -> Vec<usize> {
    places.sort_unstable();
    places.dedup();
    places
}

fn all_of<T: Copy + 'static>(value: &Value) -> mlua::Result<Vec<T>> {
    let values = values(value)?;
    Ok(values.iter().filter_map(|value| value.as_userdata()?.borrow::<T>().ok().map(|found| *found)).collect())
}

impl UserData for Range {
    fn add_fields<F: UserDataFields<Self>>(fields: &mut F) {
        fields.add_meta_field("__name", "Range");
        fields.add_field_method_get("sprite", |lua, this| or_nil(lua, this.sprite));
        fields.add_field_method_get("type", |_, this| Ok(this.kind as i32));
        fields.add_field_method_get("isEmpty", |_, this| Ok(this.kind == Kind::Nothing));
        fields.add_field_method_get("layers", |_, this| Ok(this.layers.clone()));
        fields.add_field_method_set("layers", |_, this, value: Value| {
            let layers = all_of::<LayerRef>(&value)?;
            this.change(|app| {
                let sprite = SpriteRef::active(app);
                let own = layers.iter().filter(|layer| Some(layer.sprite) == sprite);
                let layers = own.map(|layer| layer.find(app.document())).collect::<mlua::Result<_>>()?;
                app.hold_script_range(Some(sorted(layers)), None);
                Ok(())
            })
        });
        fields.add_field_method_get("frames", |_, this| match this.sprite {
            Some(sprite) => Ok(this.frames.iter().map(|place| frame(sprite, *place)).collect()),
            None => Ok(Vec::new()),
        });
        fields.add_field_method_set("frames", |_, this, value: Value| {
            let frames = values(&value)?.iter().filter_map(|frame| usize::try_from(frame_number(frame)).ok()).collect();
            this.change(|app| {
                let count = app.document().sprite().frames().len();
                let frames = sorted(frames).into_iter().filter(|frame| *frame < count).collect();
                app.hold_script_range(None, Some(frames));
                Ok(())
            })
        });
        fields.add_field_method_get("cels", |_, this| Ok(this.cels.clone()));
        fields.add_field_method_get("images", |lua, this| this.images(lua, |_, _| true));
        fields.add_field_method_get("editableImages", |lua, this| {
            this.images(lua, |doc, layer| doc.sprite().is_visible(layer) && !doc.sprite().is_locked(layer))
        });
        fields.add_field_method_get("colors", |_, this| Ok(this.colors.clone()));
        fields.add_field_method_set("colors", |_, this, value: Value| {
            let colors = places(&value)?;
            this.change(|app| {
                app.select_swatches(colors);
                Ok(())
            })
        });
        fields.add_field_method_get("tiles", |_, this| Ok(this.tiles.clone()));
        fields.add_field_method_set("tiles", |_, this, value: Value| {
            let tiles = places(&value)?;
            this.change(|app| {
                let doc = app.document();
                let count = doc.active_tileset().map_or(0, |set| doc.sprite().tilesets()[set].tiles().len());
                app.select_tiles(tiles.into_iter().filter(|tile| *tile < count));
                // What comes next is still for what it was before.
                app.tile_picks.picks.has_keys = false;
                Ok(())
            })
        });
        fields.add_field_method_get("slices", |_, this| Ok(this.slices.clone()));
        fields.add_field_method_set("slices", |_, this, value: Value| {
            let slices = all_of::<SliceRef>(&value)?;
            this.change(|app| {
                let sprite = SpriteRef::active(app);
                let own = slices.iter().filter(|slice| Some(slice.sprite) == sprite);
                let slices: Vec<_> = own.map(|slice| slice.find(app.document())).collect::<mlua::Result<_>>()?;
                app.select_slices(slices);
                Ok(())
            })
        });
    }

    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        super::lenient(methods);
        methods.add_method("contains", |_, this, what: Value| {
            if let Value::UserData(data) = &what {
                if data.is::<LayerRef>() {
                    return Ok(this.layers.iter().any(|layer| is_same(layer, &what)));
                } else if data.is::<CelRef>() {
                    return Ok(this.cels.iter().any(|cel| is_same(cel, &what)));
                } else if data.is::<SliceRef>() {
                    return Ok(this.slices.iter().any(|slice| is_same(slice, &what)));
                }
            }
            this.sprite()?;
            Ok(usize::try_from(frame_number(&what)).is_ok_and(|frame| this.frames.contains(&frame)))
        });
        let has = |places: &[usize], place: &Value| {
            whole(place).and_then(|place| usize::try_from(place).ok()).is_some_and(|place| places.contains(&place))
        };
        methods.add_method("containsColor", move |_, this, place: Value| Ok(has(&this.colors, &place)));
        methods.add_method("containsTile", move |_, this, place: Value| Ok(has(&this.tiles, &place)));
        methods.add_method_mut("clear", |_, this, ()| {
            this.change(|app| {
                app.hold_script_range(None, None);
                app.deselect_swatches();
                app.select_slices([]);
                Ok(())
            })
        });
    }
}

/// What `app.range` is.
pub(super) fn now(lua: &Lua) -> mlua::Result<Value> {
    or_nil(lua, Some(host::with(|app| Ok(Range::now(app)))?))
}

#[cfg(test)]
mod tests {
    use super::super::tests::{ran, run, with_frames};

    /// With three layers, of which the last one is active, on four frames.
    fn app() -> super::App {
        let mut app = with_frames(4);
        app.project.doc.add_layer();
        app.project.doc.add_layer();
        app.project.doc.stamp(0, 0, 1, [9, 9, 9, 255]);
        app.project.doc.commit();
        app
    }

    const SHOW: &str = "local function show()
            local r, names, frames = app.range, {}, {}
            for i, layer in ipairs(r.layers) do names[i] = layer.name end
            for i, frame in ipairs(r.frames) do frames[i] = frame.frameNumber end
            print(r.type, r.isEmpty, table.concat(names, '+'), table.concat(frames, '+'), #r.cels)
        end\n";

    #[test]
    fn what_the_user_has_selected() {
        let mut app = app();
        let show = format!("{SHOW}show()");
        assert_eq!(run(&mut app, &show), "0\ttrue\tLayer 3\t1\t1");
        app.select_layers(vec![1, 2], 1, 2);
        assert_eq!(run(&mut app, &show), "4\tfalse\tLayer 2+Layer 3\t1\t1");
        app.select_frames(vec![1, 3], 1, 3);
        assert_eq!(run(&mut app, &show), "2\tfalse\tLayer 3\t2+4\t0");
        app.project.doc.select_frame(0);
        assert_eq!(run(&mut app, &show), "0\ttrue\tLayer 3\t1\t1");
        assert_eq!(ran("print(app.range.sprite, app.range.type, #app.range.layers, #app.range.frames)").1, "nil\t0\t0\t0");
    }

    #[test]
    fn scripts_select_layers_and_frames() {
        let mut app = app();
        run(&mut app, "top = app.layer");
        app.project.doc.select_layer(0);
        let text = run(&mut app, &format!("{SHOW}app.range.layers = {{ top, app.layer }} show()
            local r = app.range r.frames = {{ 3, app.range.frames[1], 99 }} show()
            print(r:contains(top), r:contains(3), r:contains(2), r:contains(r.cels[1]), #r.images, #r.editableImages)"));
        assert_eq!(text, "4\tfalse\tLayer 1+Layer 3\t1\t1\n2\tfalse\tLayer 1+Layer 3\t1+3\t1\ntrue\ttrue\tfalse\ttrue\t1\t1");
        assert_eq!((app.selected_frames(), app.document().active_layer()), (vec![0, 2], 0));
        // It stays until something else is selected.
        let show = format!("{SHOW}show()");
        assert_eq!(run(&mut app, &show), "2\tfalse\tLayer 1+Layer 3\t1+3\t1");
        app.project.doc.select_layer(1);
        assert_eq!(run(&mut app, &show), "2\tfalse\tLayer 2\t1+3\t0");
        assert_eq!(run(&mut app, &format!("{SHOW}app.range:clear() show() app.range.layers = {{}} show()")), "0\ttrue\tLayer 2\t1\t0\n0\ttrue\tLayer 2\t1\t0");
        // The active layer does not have to be one of them.
        assert_eq!(run(&mut app, &format!("{SHOW}app.range.layers = {{ top }} show()")), "4\tfalse\tLayer 3\t1\t1");
        assert_eq!((app.selected_layers(), app.document().active_layer()), (vec![2], 1));
    }

    #[test]
    fn colors_tiles_and_slices() {
        let mut app = app();
        app.project.doc.add_tilemap(None, 4, 4);
        let text = run(&mut app, "local s, r = app.sprite, app.range
            r.colors = { 5, 2, 5, -1, 9999, 'x' } print(table.concat(r.colors, ' '), r:containsColor(2), r:containsColor(3))
            local set = s.tilesets[1] s:newTile(set) s:newTile(set)
            r.tiles = { 2, 7 } print(table.concat(r.tiles, ' '), r:containsTile(2), r:containsTile(1))
            local a, b = s:newSlice(0, 0, 1, 1), s:newSlice(0, 0, 2, 2)
            r.slices = { b } print(#r.slices, r.slices[1] == b, r:contains(a), r:contains(b))
            r:clear() print(#r.colors, #r.slices)");
        assert_eq!(text, "2 5\ttrue\tfalse\n2\ttrue\tfalse\n1\ttrue\tfalse\ttrue\n0\t0");
    }
}
