//! Sprites for scripts, with what can be done to all of their artwork.

use mlua::{Lua, MetaMethod, MultiValue, UserData, UserDataFields, UserDataMethods, Value};
use sprite_core::{Bounds, ColorMode, Document, Image, PixelShape, Scaling, Sprite, SpriteProperties, gray_palette};

use super::{
    super::palettes::read_palette,
    cels::{image_for, unit_at},
    color_space::ColorSpace,
    events::{About, EventsRef},
    frames::FrameRef,
    geometry::{Point, Rectangle, Size},
    host,
    image_spec::{ImageSpec, Mode, mask_of},
    images::ImageRef,
    layers::{children, refs},
    notes,
    parts::{CelRef, LayerRef, SpriteRef, error, is_same, or_nil},
    saving, sprite_parts,
    values::{List, frame_place, integer, is_true, short, text, thing},
};

/// How many entries the palette of a new indexed sprite has.
const ENTRIES: usize = 256;

fn out_of_bounds(place: i64) -> mlua::Error {
    error(format!("frame index out of bounds {}", place.saturating_add(1)))
}

/// A frame that has to be there.
fn frame_in(sprite: &Sprite, place: i64) -> mlua::Result<usize> {
    let frame = usize::try_from(place).ok().filter(|frame| *frame < sprite.frames().len());
    frame.ok_or_else(|| out_of_bounds(place))
}

/// An empty sprite like that, with the colors that new ones have.
fn blank(spec: &ImageSpec, palette: &[sprite_core::Color]) -> mlua::Result<Sprite> {
    for (name, side) in [("width", spec.width), ("height", spec.height)] {
        if !(1..=sprite_core::MAX_SIZE as i32).contains(&side) {
            return Err(error(format!("invalid {name} value = {side} in Sprite()")));
        }
    }
    let mut palette = palette.to_vec();
    let mode = match spec.mode {
        Mode::Rgb => ColorMode::Rgb,
        Mode::Gray => ColorMode::Gray,
        Mode::Indexed => ColorMode::Indexed { transparent: spec.mask.min(255) as u8 },
        Mode::Tilemap => return Err(error("A sprite can't be made of tiles only.")),
    };
    if spec.mode == Mode::Gray {
        palette = gray_palette();
    } else {
        palette.resize(ENTRIES.max(palette.len()), [0, 0, 0, 255]);
    }
    let picture = Image::new(spec.width as u32, spec.height as u32);
    let mut sprite = Sprite::from_picture(picture, mode, &palette).with_whole_cels();
    sprite.set_color_profile(spec.profile.clone());
    Ok(sprite)
}

/// `Sprite(…)`: a new one in a tab of its own.
fn new_sprite(values: &MultiValue) -> mlua::Result<Option<SpriteRef>> {
    let first = values.front().unwrap_or(&Value::Nil);
    let sprite = if let Some(other) = thing::<SpriteRef>(first) {
        other.change(|doc| Ok(doc.sprite().clone()))?
    } else {
        let spec = if let Some(spec) = thing::<ImageSpec>(first) {
            spec
        } else {
            let mut spec = ImageSpec { width: 0, height: 0, ..ImageSpec::default() };
            if let Value::Table(table) = first {
                if let Some(path) = text(&table.get("fromFile")?) {
                    return saving::open(&path, is_true(&table.get("oneFrame")?), true);
                }
                let mode: Value = table.get("colorMode")?;
                (spec.width, spec.height) = (short(&table.get("width")?), short(&table.get("height")?));
                spec.mode = if mode.is_nil() { Mode::Rgb } else { Mode::of(&mode)? };
            } else {
                (spec.width, spec.height) = (short(first), values.get(1).map_or(0, short));
                spec.mode = values.get(2).map_or(Ok(Mode::Rgb), Mode::of)?;
            }
            spec.profile = host::with(|app| Ok(app.colors.working().clone()))?;
            spec
        };
        host::with(|app| blank(&spec, &app.default_palette))?
    };
    host::with(|app| {
        app.add_project(sprite, None, None);
        app.scripts.turned_from = None;
        Ok(Some(SpriteRef(app.project.id())))
    })
}

impl SpriteRef {
    /// The canvas keeps its corner, and what is no longer on it stays around it.
    fn set_canvas(self, width: Option<i32>, height: Option<i32>) -> mlua::Result<()> {
        self.change(|doc| {
            let (old_width, old_height) = (doc.sprite().width() as i32, doc.sprite().height() as i32);
            let side = |side: Option<i32>, old: i32| side.unwrap_or(old).clamp(1, sprite_core::MAX_SIZE as i32);
            let bounds = Bounds { x: 0, y: 0, width: side(width, old_width), height: side(height, old_height) };
            doc.set_canvas(bounds).map_err(error)
        })
    }

    fn crop(self, values: &MultiValue, lua: &Lua) -> mlua::Result<()> {
        let given = if values.is_empty() { None } else { Some(Rectangle::of(values, lua)?.0) };
        self.change(|doc| {
            let selected = doc.selection().map(|selection| selection.bounds());
            let whole = Bounds { x: 0, y: 0, width: doc.sprite().width() as i32, height: doc.sprite().height() as i32 };
            let bounds = given.or(selected).unwrap_or(whole);
            if bounds.is_empty() {
                return Ok(());
            }
            let most = sprite_core::MAX_SIZE as i32;
            if bounds.width.max(bounds.height) > most || bounds.x.abs().max(bounds.y.abs()) > most * 8 {
                return Err(error("The canvas would be too large, or too far away."));
            }
            doc.set_canvas(bounds).map_err(error)
        })
    }

    fn new_layer(self, group: bool) -> mlua::Result<LayerRef> {
        self.change(|doc| {
            let layer = doc.add_layer_on_top(group).map_err(error)?;
            Ok(LayerRef::new(self, doc, layer))
        })
    }

    /// A layer of this sprite, by itself or by its name.
    fn layer_in(self, value: &Value) -> mlua::Result<LayerRef> {
        if let Some(layer) = thing::<LayerRef>(value) {
            return if layer.sprite == self { Ok(layer) } else { Err(error("the layer doesn't belong to the sprite")) };
        }
        let found = match text(value) {
            Some(name) => self.look(|sprite| Ok(sprite.layers().iter().find(|layer| layer.name == name).map(|layer| layer.key().number())))?,
            None => None,
        };
        found.map(|key| LayerRef { sprite: self, key }).ok_or_else(|| error("layer not found"))
    }

    fn new_frame(self, values: &MultiValue, empty: bool) -> mlua::Result<FrameRef> {
        self.change(|doc| {
            let count = doc.sprite().frames().len();
            let place = match values.front() {
                Some(value) => frame_place(value),
                None => count as i64,
            };
            let frame = usize::try_from(place).ok().filter(|frame| *frame <= count).ok_or_else(|| out_of_bounds(place))?;
            match empty {
                true => doc.insert_empty_frame(frame),
                // The copy comes right after what it is made of.
                false => doc.insert_copy_of_frame(frame.min(count - 1), (frame + 1).min(count)),
            }
            .map_err(error)?;
            Ok(FrameRef::new(self, frame))
        })
    }

    fn new_cel(self, values: &MultiValue, lua: &Lua) -> mlua::Result<CelRef> {
        let nothing = Value::Nil;
        let layer = values.front().and_then(thing::<LayerRef>).ok_or_else(|| error("Layer expected"))?;
        if layer.sprite != self {
            return Err(error("the layer doesn't belong to the sprite"));
        }
        let place = frame_place(values.get(1).unwrap_or(&nothing));
        let picture = match values.get(2).and_then(thing::<ImageRef>) {
            Some(image) => Some((image.read()?, image.palette()?)),
            None => None,
        };
        let at = Point::of(&values.iter().skip(3).cloned().collect(), lua)?;
        layer.change(|doc, layer| {
            let sprite = doc.sprite();
            if sprite.layers()[layer].is_group() {
                return Err(error("unexpected kind of layer in Sprite:newCel()"));
            }
            let frame = frame_in(sprite, place)?;
            let content = match &picture {
                Some((picture, palette)) => image_for(sprite, layer, picture, palette)?,
                None => {
                    let like = sprite.layers()[layer].cel(frame);
                    Image::new(like.width(), like.height())
                }
            };
            let at = unit_at(sprite, layer, (at.x, at.y));
            doc.new_cel(layer, frame, &content, at).map_err(error)?;
            CelRef::at(self, doc.sprite(), layer, frame).ok_or_else(|| error("cel not found"))
        })
    }

    fn delete_cel(self, values: &MultiValue) -> mlua::Result<()> {
        let first = values.front().unwrap_or(&Value::Nil);
        let cel = match (thing::<CelRef>(first), thing::<LayerRef>(first)) {
            (Some(cel), _) if cel.sprite == self => Some(cel),
            (None, Some(_)) => {
                let layer = self.layer_in(first)?;
                let frame = usize::try_from(frame_place(values.get(1).unwrap_or(&Value::Nil))).ok();
                layer.look(|sprite, layer| Ok(frame.and_then(|frame| CelRef::at(self, sprite, layer, frame))))?
            }
            _ => None,
        };
        cel.ok_or_else(|| error("cel not found"))?.change(|doc, layer, frame| {
            doc.remove_cel(layer, frame);
            Ok(())
        })
    }

    fn set_properties(self, change: impl FnOnce(&mut SpriteProperties)) -> mlua::Result<()> {
        self.change(|doc| {
            let mut properties = doc.sprite().properties();
            change(&mut properties);
            doc.set_sprite_properties(properties);
            Ok(())
        })
    }

    fn set_file_name(self, name: &str) -> mlua::Result<()> {
        let path = if name.is_empty() { None } else { Some(saving::absolute(name)?) };
        self.with(|project| {
            if path != project.path {
                project.path = path;
                project.known = None;
                project.preview = None;
            }
            Ok(())
        })
    }
}

/// All cels, layer by layer from the bottom up.
fn cels_of(this: SpriteRef, sprite: &Sprite) -> List<CelRef> {
    let layers = 0..sprite.layers().len();
    let all = layers.flat_map(|layer| (0..sprite.frames().len()).filter_map(move |frame| CelRef::at(this, sprite, layer, frame)));
    List(all.collect())
}

impl UserData for SpriteRef {
    fn add_fields<F: UserDataFields<Self>>(fields: &mut F) {
        fields.add_meta_field("__name", "Sprite");
        fields.add_field_method_get("isValid", |_, this| {
            host::with(|app| Ok((0..app.project_count()).any(|place| app.project_at(place).id() == this.0)))
        });
        fields.add_field_method_get("id", |_, this| this.with(|project| Ok(project.id())));
        fields.add_field_method_get("events", |_, this| Ok(EventsRef(About::Sprite(this.0))));
        fields.add_field_method_get("filename", |_, this| {
            this.with(|project| Ok(project.path.as_ref().map_or(project.name.clone(), |path| path.to_string_lossy().into_owned())))
        });
        fields.add_field_method_set("filename", |_, this, name: Value| this.set_file_name(&text(&name).unwrap_or_default()));
        fields.add_field_method_get("isModified", |_, this| {
            this.doc(|doc| {
                doc.commit();
                Ok(doc.is_modified())
            })
        });
        fields.add_field_method_get("hasAssociatedFile", |_, this| this.with(|project| Ok(project.path.is_some())));
        fields.add_field_method_get("undoHistory", |lua, this| {
            let (undo, redo) = this.doc(|doc| {
                doc.commit();
                Ok((doc.current_step(), doc.step_count() - doc.current_step()))
            })?;
            lua.create_table_from([("undoSteps", undo), ("redoSteps", redo)])
        });

        fields.add_field_method_get("width", |_, this| this.look(|sprite| Ok(sprite.width())));
        fields.add_field_method_set("width", |_, this, width: Value| this.set_canvas(Some(short(&width)), None));
        fields.add_field_method_get("height", |_, this| this.look(|sprite| Ok(sprite.height())));
        fields.add_field_method_set("height", |_, this, height: Value| this.set_canvas(None, Some(short(&height))));
        fields.add_field_method_get("bounds", |_, this| {
            this.look(|sprite| Ok(Rectangle(Bounds { x: 0, y: 0, width: sprite.width() as i32, height: sprite.height() as i32 })))
        });
        fields.add_field_method_get("colorMode", |_, this| this.look(|sprite| Ok(Mode::of_sprite(sprite).number())));
        fields.add_field_method_get("spec", |_, this| this.look(|sprite| Ok(ImageSpec::of_sprite(sprite))));
        fields.add_field_method_get("colorSpace", |_, this| this.look(|sprite| Ok(ColorSpace::new(sprite.color_profile().clone()))));
        fields.add_field_method_set("colorSpace", |_, this, space: Value| assign(*this, &space));
        fields.add_field_method_get("transparentColor", |_, this| this.look(|sprite| Ok(mask_of(sprite))));
        fields.add_field_method_set("transparentColor", |_, this, index: Value| {
            let index = integer(&index).clamp(0, 255) as u8;
            this.set_properties(|properties| properties.transparent = properties.transparent.map(|_| index))
        });
        fields.add_field_method_get("pixelRatio", |_, this| {
            this.look(|sprite| {
                let (width, height) = sprite.pixel_shape().size();
                Ok(Size { width: width as i32, height: height as i32 })
            })
        });
        fields.add_field_method_set("pixelRatio", |lua, this, ratio: Value| {
            let ratio = Size::of(&MultiValue::from_vec(vec![ratio]), lua)?;
            match (u8::try_from(ratio.width), u8::try_from(ratio.height)) {
                (Ok(width @ 1..), Ok(height @ 1..)) => this.set_properties(|properties| properties.pixel_shape = PixelShape::of(width, height)),
                _ => Err(error(format!("invalid pixel ratio = {}:{}", ratio.width, ratio.height))),
            }
        });
        fields.add_field_method_get("useLayerUuids", |_, this| this.look(|sprite| Ok(sprite.has_layer_ids())));
        fields.add_field_method_set("useLayerUuids", |_, this, on: Value| {
            this.change(|doc| {
                if let Value::Boolean(on) = on {
                    doc.set_layer_ids(on);
                }
                Ok(())
            })
        });

        fields.add_field_method_get("layers", |_, this| this.look(|sprite| Ok(refs(*this, sprite, &children(sprite, None)))));
        fields.add_field_method_get("frames", |_, this| {
            this.look(|sprite| Ok(List((0..sprite.frames().len()).map(|frame| FrameRef::new(*this, frame)).collect())))
        });
        fields.add_field_method_get("cels", |_, this| this.look(|sprite| Ok(cels_of(*this, sprite))));
        fields.add_field_method_get("backgroundLayer", |lua, this| {
            let layer = this.look(|sprite| Ok(sprite.has_background().then(|| sprite.layers()[0].key().number())))?;
            or_nil(lua, layer.map(|key| LayerRef { sprite: *this, key }))
        });
        notes::fields(fields);
        sprite_parts::fields(fields);
    }

    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        super::lenient(methods);
        methods.add_meta_method(MetaMethod::Eq, |_, this, other: Value| Ok(is_same(this, &other)));
        methods.add_method("resize", |lua, this, values: MultiValue| {
            let size = Size::of(&values, lua)?;
            this.change(|doc| doc.resize_sprite(size.width.max(1) as u32, size.height.max(1) as u32, Scaling::Nearest).map_err(error))
        });
        methods.add_method("crop", |lua, this, values: MultiValue| this.crop(&values, lua));
        for (name, copy) in [("saveAs", false), ("saveCopyAs", true)] {
            methods.add_method(name, move |_, this, path: Value| {
                let path = text(&path).ok_or_else(|| error("The sprite needs a file name to be saved."))?;
                saving::save(*this, &path, copy)?;
                Ok(true)
            });
        }
        methods.add_method("close", |_, this, ()| {
            this.with(|_| Ok(()))?;
            host::with(|app| {
                app.close_without_asking(this.0);
                Ok(())
            })
        });
        methods.add_method("loadPalette", |_, this, path: Value| {
            let path = saving::absolute(&text(&path).ok_or_else(|| error("loadPalette() needs a file name"))?)?;
            let (colors, _) = read_palette(&path).map_err(|e| error(format!("Could not load {}: {e}", path.display())))?;
            this.change(|doc| {
                doc.exchange_palette(&colors);
                Ok(())
            })
        });
        methods.add_method("assignColorSpace", |_, this, space: Value| assign(*this, &space));
        methods.add_method("convertColorSpace", |_, this, space: Value| {
            let space = thing::<ColorSpace>(&space).ok_or_else(|| error("ColorSpace expected"))?;
            this.change(|doc| doc.convert_color_profile(&space.profile).map_err(error))
        });
        methods.add_method("flatten", |_, this, ()| {
            this.change(|doc: &mut Document| {
                doc.flatten_layers(false);
                Ok(())
            })
        });

        methods.add_method("newLayer", |_, this, ()| this.new_layer(false));
        methods.add_method("newGroup", |_, this, ()| this.new_layer(true));
        methods.add_method("deleteLayer", |_, this, layer: Value| {
            this.layer_in(&layer)?.change(|doc, layer| {
                doc.delete_layer(layer);
                Ok(())
            })
        });
        methods.add_method("newFrame", |_, this, values: MultiValue| this.new_frame(&values, false));
        methods.add_method("newEmptyFrame", |_, this, values: MultiValue| this.new_frame(&values, true));
        methods.add_method("deleteFrame", |_, this, frame: Value| {
            let place = frame_place(&frame);
            this.change(|doc| {
                let frame = frame_in(doc.sprite(), place)?;
                doc.delete_frame(frame);
                Ok(())
            })
        });
        methods.add_method("newCel", |lua, this, values: MultiValue| this.new_cel(&values, lua));
        methods.add_method("deleteCel", |_, this, values: MultiValue| this.delete_cel(&values));
        notes::methods(methods);
        sprite_parts::methods(methods);
    }
}

fn assign(sprite: SpriteRef, space: &Value) -> mlua::Result<()> {
    let space = thing::<ColorSpace>(space).ok_or_else(|| error("ColorSpace expected"))?;
    sprite.change(|doc| {
        doc.assign_color_profile(&space.profile);
        Ok(())
    })
}

pub(super) fn install(lua: &Lua) -> mlua::Result<()> {
    lua.globals().set("Sprite", lua.create_function(|_, values: MultiValue| new_sprite(&values))?)
}

#[cfg(test)]
mod tests {
    use super::super::tests::{ran, run};

    #[test]
    fn sprites_open_in_tabs() {
        let (mut app, text) = ran(
            "local a = Sprite(8, 6) local b = Sprite{ width=3, height=2, colorMode=ColorMode.GRAY }
             print(a == b, a == a, app.sprite == b, #app.sprites, app.sprites[2] == a)
             print(a.width, a.height, a.colorMode, a.bounds, b.colorMode, a.isModified, a.isValid)
             app.sprite = a print(app.sprite == a) a.width = 9 print(a.width, a.isModified, #a.layers, #a.cels)
             local c = Sprite(a) print(c.width, c == a, c.undoHistory.undoSteps, a.undoHistory.undoSteps)
             app.sprite = nil print(app.sprite, app.layer, app.cel, app.site.sprite)
             a:close() print(a.isValid, pcall(function() return a.width end))",
        );
        let expected = "false\ttrue\ttrue\t2\ttrue\n8\t6\t0\tRectangle{ x=0, y=0, width=8, height=6 }\t1\tfalse\ttrue\ntrue\n9\ttrue\t1\t1\n\
                        9\tfalse\t0\t1\nnil\tnil\tnil\tnil\nfalse\tfalse\ttest:7: This sprite is gone.";
        assert_eq!(text, expected);
        // What nothing can be made of is an error.
        for source in ["Sprite(0, 4)", "Sprite(4, 1e9)", "Sprite(4, 4, 9)", "Sprite()", "Sprite(4, 4, ColorMode.TILEMAP)"] {
            assert!(run(&mut app, source).starts_with("! test:1: "), "{source}");
        }
        assert_eq!(run(&mut app, "print(select(2, pcall(Sprite, 0, 4)))"), "test:1: invalid width value = 0 in Sprite()");
    }

    #[test]
    fn frames_come_and_go() {
        let (mut app, text) = ran(
            "s = Sprite(4, 4) s.frames[1].duration = 0.2 local e = s:newEmptyFrame()
             print(e.frameNumber, #s.frames, e.duration, s.layers[1]:cel(e), s.layers[1]:cel(1).frameNumber, app.frame == e)
             local f = s:newFrame(1) print(f.frameNumber, #s.frames, #s.cels, f.next.frameNumber, f.previous, f == s.frames[1])
             s:deleteFrame(3) print(#s.frames, s.frames[3], e.next)
             e.duration = 1e300 print(e.duration) e.duration = 0/0 print(e.duration)",
        );
        assert_eq!(text, "2\t2\t0.2\tnil\t1\ttrue\n1\t3\t2\t2\tnil\ttrue\n2\tnil\tnil\n65.535\n0.001");
        assert_eq!(run(&mut app, "print(select(2, pcall(s.deleteFrame, s, 9))) print(select(2, pcall(s.newFrame, s, -5)))"), "test:1: frame index out of bounds 9\ntest:1: frame index out of bounds -5");
        assert_eq!(run(&mut app, "s:deleteFrame(1) s:deleteFrame(1) print(#s.frames)"), "1");
    }

    #[test]
    fn sprites_have_settings() {
        let (_, text) = ran(
            "local s = Sprite(8, 8, ColorMode.INDEXED)
             print(s.transparentColor, s.pixelRatio, s.gridBounds, s.useLayerUuids, s.colorSpace == ColorSpace{ sRGB=true })
             s.pixelRatio = Size(4, 2) s.gridBounds = Rectangle(1, 2, 3, 4) s.useLayerUuids = true s.transparentColor = 7
             print(s.pixelRatio, s.gridBounds, s.useLayerUuids, s.transparentColor, s.spec.transparentColor, s.undoHistory.undoSteps)
             s.colorSpace = ColorSpace() print(s.colorSpace == ColorSpace(), s.backgroundLayer)
             print(pcall(function() s.pixelRatio = Size(0, 1) end))
             s:crop{ x=2, y=2, width=4, height=5 } s:resize(8, 5) print(s.bounds, s.cels[1].bounds)",
        );
        let expected = "0\tSize{ width=1, height=1 }\tRectangle{ x=0, y=0, width=16, height=16 }\tfalse\ttrue\n\
                        Size{ width=2, height=1 }\tRectangle{ x=1, y=2, width=3, height=4 }\ttrue\t7\t7\t4\ntrue\tnil\n\
                        false\ttest:6: invalid pixel ratio = 0:1\n\
                        Rectangle{ x=0, y=0, width=8, height=5 }\tRectangle{ x=-4, y=-2, width=16, height=8 }";
        assert_eq!(text, expected);
    }
}
