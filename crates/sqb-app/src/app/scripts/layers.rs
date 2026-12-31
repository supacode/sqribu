//! Layers and groups for scripts.

use mlua::{MetaMethod, UserData, UserDataFields, UserDataMethods, Value};
use sqb_core::{BlendMode, LayerFlag, LayerKind, Sprite};

use super::{
    host,
    ids::Uuid,
    notes,
    parts::{CelRef, LayerRef, SpriteRef, error, is_same, or_nil},
    tilesets::TilesetRef,
    values::{List, frame_place, integer, is_true, text, thing},
};

/// The number that scripts know a blend mode by.
pub(super) fn blend_number(mode: BlendMode) -> i64 {
    match BlendMode::ALL.iter().position(|other| *other == mode) {
        None | Some(0) => 3,
        Some(place) => 13 + place as i64,
    }
}

/// Numbers that mean something else are the normal one.
pub(super) fn blend_mode(number: i64) -> BlendMode {
    let place = usize::try_from(number.saturating_sub(13)).ok().filter(|place| *place > 0);
    place.and_then(|place| BlendMode::ALL.get(place).copied()).unwrap_or_default()
}

/// The layers right in a group, or those in none, from the bottom up.
pub(super) fn children(sprite: &Sprite, parent: Option<usize>) -> Vec<usize> {
    let (inside, level) = match parent {
        Some(parent) => (sprite.contents(parent), sprite.layers()[parent].level + 1),
        None => (0..sprite.layers().len(), 0),
    };
    inside.filter(|layer| sprite.layers()[*layer].level == level).collect()
}

pub(super) fn refs(sprite: SpriteRef, of: &Sprite, layers: &[usize]) -> List<LayerRef> {
    let key = |layer: &usize| of.layers()[*layer].key().number();
    List(layers.iter().map(|layer| LayerRef { sprite, key: key(layer) }).collect())
}

/// The layers next to this one, with itself, and its place among them.
fn siblings(sprite: &Sprite, layer: usize) -> (Vec<usize>, usize) {
    let all = children(sprite, sprite.parents(layer).next());
    let place = all.iter().position(|other| *other == layer).unwrap_or(0);
    (all, place)
}

/// How a layer is moved, as [`sqb_core::Document::restack_layer`] wants it: in a
/// group or in none, below one that is in there already, or on top.
fn way_to(sprite: &Sprite, layer: usize, parent: Option<usize>, below: Option<usize>) -> (usize, u16) {
    let place = match (below, parent) {
        (Some(below), _) => sprite.contents(below).start,
        (None, Some(parent)) => parent,
        (None, None) => sprite.layers().len(),
    };
    let block = sprite.contents(layer).start..layer + 1;
    let moved = block.filter(|inside| *inside < place).count();
    (place - moved, parent.map_or(0, |parent| sprite.layers()[parent].level + 1))
}

/// Whether the opacity and blend mode of a layer mean something.
fn is_blended(sprite: &Sprite, layer: usize) -> bool {
    !sprite.layers()[layer].is_group() || sprite.blends_groups()
}

impl LayerRef {
    fn beside(self, by: isize) -> mlua::Result<Option<Self>> {
        self.look(|sprite, layer| {
            let (all, place) = siblings(sprite, layer);
            let other = place.checked_add_signed(by).and_then(|place| all.get(place));
            Ok(other.map(|other| Self { sprite: self.sprite, key: sprite.layers()[*other].key().number() }))
        })
    }

    fn set_parent(self, to: &Value) -> mlua::Result<()> {
        let group = match (thing::<SpriteRef>(to), thing::<Self>(to)) {
            (Some(sprite), _) => (sprite, None),
            (None, Some(layer)) => (layer.sprite, Some(layer)),
            (None, None) => return Err(error("parent cannot be nil")),
        };
        if group.1 == Some(self) {
            return Err(error("the parent of a layer cannot be the layer itself"));
        }
        if group.0 != self.sprite {
            return Err(error("you cannot move layers between sprites"));
        }
        self.change(|doc, layer| {
            let sprite = doc.sprite();
            let parent = group.1.map(|group| group.find(doc)).transpose()?;
            if parent.is_some_and(|parent| !sprite.layers()[parent].is_group()) {
                return Err(error("the given parent is not a layer group or sprite"));
            }
            if parent.is_some_and(|parent| sprite.contents(layer).contains(&parent)) {
                return Err(error("the parent of a layer cannot be inside of it"));
            }
            let (to, level) = way_to(sprite, layer, parent, None);
            doc.restack_layer(layer, to, level);
            Ok(())
        })
    }

    fn set_stack_index(self, to: i64) -> mlua::Result<()> {
        self.change(|doc, layer| {
            let sprite = doc.sprite();
            let (all, place) = siblings(sprite, layer);
            let to = usize::try_from(to.saturating_sub(1)).unwrap_or(0);
            // Those above it move down when it leaves.
            let below = all.get(if to > place { to.saturating_add(1) } else { to }).copied();
            if below != Some(layer) {
                let (to, level) = way_to(sprite, layer, sprite.parents(layer).next(), below);
                doc.restack_layer(layer, to, level);
            }
            Ok(())
        })
    }

    fn set_flag(self, flag: LayerFlag, on: bool) -> mlua::Result<()> {
        self.doc(|doc, layer| {
            doc.set_layer_flag(layer, flag, on);
            Ok(())
        })?;
        host::with(|app| {
            if flag == LayerFlag::Visible {
                app.scripts.heard.set_visible(self);
            }
            Ok(())
        })
    }
}

/// Something about a layer that is on or off.
type Check = fn(&Sprite, usize) -> bool;

impl UserData for LayerRef {
    fn add_fields<F: UserDataFields<Self>>(fields: &mut F) {
        fields.add_meta_field("__name", "Layer");
        fields.add_field_method_get("sprite", |_, this| Ok(this.sprite));
        fields.add_field_method_get("id", |_, this| this.look(|_, _| Ok(this.key)));
        fields.add_field_method_get("uuid", |_, this| this.look(|sprite, layer| Ok(Uuid(sprite.layers()[layer].any_id()))));
        fields.add_field_method_get("name", |_, this| this.look(|sprite, layer| Ok(sprite.layers()[layer].name.clone())));
        fields.add_field_method_set("name", |_, this, name: Value| {
            this.change(|doc, layer| {
                if let Some(name) = text(&name) {
                    doc.rename_layer(layer, &name);
                }
                Ok(())
            })
        });

        fields.add_field_method_get("parent", |lua, this| {
            let parent = this.look(|sprite, layer| Ok(sprite.parents(layer).next().map(|parent| sprite.layers()[parent].key().number())))?;
            match parent {
                Some(key) => or_nil(lua, Some(Self { sprite: this.sprite, key })),
                None => or_nil(lua, Some(this.sprite)),
            }
        });
        // It may be given itself, which is why it can't be borrowed for this.
        fields.add_field_function_set("parent", |_, this, to: Value| {
            let this = *this.borrow::<Self>()?;
            this.set_parent(&to)
        });
        fields.add_field_method_get("layers", |lua, this| {
            let layers = this.look(|sprite, layer| {
                let is_group = sprite.layers()[layer].is_group();
                Ok(is_group.then(|| refs(this.sprite, sprite, &children(sprite, Some(layer)))))
            })?;
            or_nil(lua, layers)
        });
        fields.add_field_method_get("stackIndex", |_, this| this.look(|sprite, layer| Ok(siblings(sprite, layer).1 + 1)));
        fields.add_field_method_set("stackIndex", |_, this, to: Value| this.set_stack_index(integer(&to)));
        fields.add_field_method_get("previous", |lua, this| or_nil(lua, this.beside(-1)?));
        fields.add_field_method_get("next", |lua, this| or_nil(lua, this.beside(1)?));

        fields.add_field_method_get("opacity", |_, this| {
            this.look(|sprite, layer| Ok(is_blended(sprite, layer).then(|| sprite.layers()[layer].opacity)))
        });
        fields.add_field_method_set("opacity", |_, this, to: Value| {
            this.change(|doc, layer| {
                doc.set_layer_opacity(layer, integer(&to).clamp(0, 255) as u8);
                Ok(())
            })
        });
        fields.add_field_method_get("blendMode", |_, this| {
            this.look(|sprite, layer| Ok(is_blended(sprite, layer).then(|| blend_number(sprite.layers()[layer].blend))))
        });
        fields.add_field_method_set("blendMode", |_, this, to: Value| {
            this.change(|doc, layer| {
                doc.set_layer_blend(layer, blend_mode(integer(&to)));
                Ok(())
            })
        });

        let checks: [(&str, Check); 12] = [
            ("clipped", |sprite, layer| sprite.layers()[layer].is_clipped()),
            ("isImage", |sprite, layer| !sprite.layers()[layer].is_group()),
            ("isGroup", |sprite, layer| sprite.layers()[layer].is_group()),
            ("isTilemap", |sprite, layer| sprite.layers()[layer].tileset().is_some()),
            ("isTransparent", |sprite, layer| !sprite.layers()[layer].is_group() && !sprite.is_background(layer)),
            ("isBackground", |sprite, layer| sprite.is_background(layer)),
            ("isReference", |sprite, layer| sprite.layers()[layer].kind == LayerKind::Reference),
            ("isVisible", |sprite, layer| sprite.layers()[layer].visible),
            ("isEditable", |sprite, layer| !sprite.layers()[layer].locked),
            ("isContinuous", |sprite, layer| sprite.layers()[layer].continuous),
            ("isCollapsed", |sprite, layer| sprite.layers()[layer].collapsed),
            ("isExpanded", |sprite, layer| !sprite.layers()[layer].collapsed),
        ];
        for (name, check) in checks {
            fields.add_field_method_get(name, move |_, this| this.look(|sprite, layer| Ok(check(sprite, layer))));
        }
        for (name, flag, turned) in [
            ("isVisible", LayerFlag::Visible, false),
            ("isEditable", LayerFlag::Locked, true),
            ("isContinuous", LayerFlag::Continuous, false),
            ("isCollapsed", LayerFlag::Collapsed, false),
            ("isExpanded", LayerFlag::Collapsed, true),
        ] {
            fields.add_field_method_set(name, move |_, this, on: Value| this.set_flag(flag, is_true(&on) != turned));
        }

        // Nothing happens without a layer below that it could be clipped to.
        fields.add_field_method_set("clipped", |_, this, on: Value| {
            this.change(|doc, layer| {
                doc.set_layers_clipped(&[layer], is_true(&on));
                Ok(())
            })
        });

        fields.add_field_method_get("tileset", |lua, this| {
            let tileset = this.look(|sprite, layer| {
                Ok(sprite.layers()[layer].tileset().map(|tileset| TilesetRef::new(this.sprite, &sprite.tilesets()[tileset])))
            })?;
            or_nil(lua, tileset)
        });
        fields.add_field_method_set("tileset", |_, this, to: Value| {
            this.change(|doc, layer| {
                let to = match thing::<TilesetRef>(&to).filter(|to| to.sprite == this.sprite) {
                    Some(to) => Some(to.find(doc)?),
                    None => usize::try_from(integer(&to)).ok().filter(|_| to.is_integer()),
                };
                match to {
                    Some(to) if doc.sprite().layers()[layer].tileset().is_some() => doc.set_layer_tileset(layer, to).map_err(error),
                    _ => Ok(()),
                }
            })
        });

        fields.add_field_method_get("cels", |_, this| {
            this.look(|sprite, layer| {
                Ok(List((0..sprite.frames().len()).filter_map(|frame| CelRef::at(this.sprite, sprite, layer, frame)).collect()))
            })
        });
        notes::fields(fields);
    }

    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        super::lenient(methods);
        methods.add_meta_method(MetaMethod::Eq, |_, this, other: Value| Ok(is_same(this, &other)));
        methods.add_method("cel", |lua, this, frame: Value| {
            let frame = usize::try_from(frame_place(&frame)).ok();
            or_nil(lua, this.look(|sprite, layer| Ok(frame.and_then(|frame| CelRef::at(this.sprite, sprite, layer, frame))))?)
        });
        notes::methods(methods);
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{ran, run};

    #[test]
    fn layers_make_a_tree() {
        let (mut app, text) = ran(
            "s = Sprite(4, 4) a = s.layers[1] a.name = 'a' b = s:newLayer() b.name = 'b' g = s:newGroup() g.name = 'g'
             print(app.layer == g, #s.layers, g.stackIndex, a.next == b, b.previous == a, a.previous, g.isGroup, g.isImage)
             a.parent = g print(#s.layers, #g.layers, a.parent == g, g.parent == s, a.stackIndex, b.layers, s.layers['G'] == g)
             b.parent = g b.stackIndex = 1 print(g.layers[1].name, g.layers[2].name) b.stackIndex = 9 print(g.layers[2].name)
             b.parent = s print(#s.layers, b.stackIndex) app.undo() print(b.parent == g)
             s:deleteLayer('g') print(#s.layers, s.layers[1].name, s.layers[1] == a)",
        );
        let expected = "true\t3\t3\ttrue\ttrue\tnil\ttrue\tfalse\n2\t1\ttrue\ttrue\t1\tnil\ttrue\nb\ta\nb\n2\t2\ntrue\n1\tLayer 1\tfalse";
        assert_eq!(text, expected);
        let wrong = "app.undo()
             local h = s:newGroup() h.parent = g
             for _, to in ipairs{ g, a, h, 5 } do print(select(2, pcall(function() g.parent = to end))) end
             print(select(2, pcall(function() g.parent = Sprite(1, 1) end))) print(select(2, pcall(s.deleteLayer, s, 'none')))";
        let expected = "the parent of a layer cannot be the layer itself\nthe given parent is not a layer group or sprite\n\
                        the parent of a layer cannot be inside of it\nparent cannot be nil\nyou cannot move layers between sprites\nlayer not found";
        assert_eq!(run(&mut app, wrong).replace("test:3: ", "").replace("test:4: ", ""), expected);
    }

    #[test]
    fn layers_are_clipped() {
        let (_, text) = ran(
            "local s = Sprite(4, 4) local a = app.layer local b = s:newLayer() local steps = s.undoHistory.undoSteps
             b.clipped = true b.clipped = true a.clipped = true print(a.clipped, b.clipped, s.undoHistory.undoSteps - steps)
             app.undo() print(b.clipped) app.redo() b.clipped = false print(b.clipped)
             b.clipped = true s:deleteLayer(a) print(b.clipped)",
        );
        assert_eq!(text, "false\ttrue\t1\nfalse\nfalse\nfalse");
    }

    #[test]
    fn layers_have_switches_and_blending() {
        let (_, text) = ran(
            "local s = Sprite(4, 4) local l = app.layer
             l.isVisible = false l.isEditable = false l.isContinuous = true
             print(l.isVisible, l.isEditable, l.isContinuous, s.undoHistory.undoSteps)
             app.transaction(function() l.isVisible = true l.isEditable = true end)
             print(l.isVisible, l.isEditable, s.undoHistory.undoSteps) app.undo() print(l.isVisible, l.isEditable)
             l.opacity = 300 l.blendMode = BlendMode.DIVIDE print(l.opacity, l.blendMode == BlendMode.DIVIDE)
             l.opacity = 7 l.opacity = 9 l.blendMode = BlendMode.CLEAR print(l.opacity, l.blendMode == BlendMode.NORMAL, s.undoHistory.undoSteps)
             local id = l.uuid s.useLayerUuids = true print(l.uuid == id, s:newLayer().uuid == id)
             local g = s:newGroup() print(g.opacity, g.isExpanded) g.isCollapsed = true print(g.isExpanded) g.isExpanded = true print(g.isCollapsed)",
        );
        assert_eq!(text, "false\tfalse\ttrue\t0\ntrue\ttrue\t1\nfalse\tfalse\n255\ttrue\n9\ttrue\t4\ntrue\tfalse\nnil\ttrue\nfalse\nfalse");
    }
}
