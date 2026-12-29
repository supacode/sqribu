//! Cels for scripts.

use mlua::{MetaMethod, MultiValue, UserData, UserDataFields, UserDataMethods, Value};
use sprite_core::{Color as Rgba, Document, Image, LayerKind, Sprite};

use super::{
    frames::FrameRef,
    geometry::{Point, Rectangle},
    image_spec::{Mode, mask_of},
    images::ImageRef,
    notes,
    parts::{CelRef, LayerRef, error},
    picture::Picture,
    values::{Listed, frame_place, integer, thing},
};

impl Listed for CelRef {
    const LIST: &'static str = "Cels";
}

/// An image in the way that a layer has them. What is not of the same kind is
/// converted, by the palette that it was made with.
pub(super) fn image_for(sprite: &Sprite, layer: usize, picture: &Picture, palette: &[Rgba]) -> mlua::Result<Image> {
    let mode = match sprite.layers()[layer].kind {
        LayerKind::Tilemap { .. } => Mode::Tilemap,
        LayerKind::Reference => Mode::Rgb,
        _ => Mode::of_sprite(sprite),
    };
    let mask = if mode == Mode::Tilemap { 0 } else { mask_of(sprite) };
    picture.in_mode(mode, mask, palette)?.image(sprite.is_background(layer))
}

/// The same for a tile.
pub(super) fn pixels_for(sprite: &Sprite, picture: &Picture, palette: &[Rgba]) -> mlua::Result<Image> {
    picture.in_mode(Mode::of_sprite(sprite), mask_of(sprite), palette)?.image(false)
}

/// The tile or pixel that is at a pixel of the sprite.
pub(super) fn unit_at(sprite: &Sprite, layer: usize, (x, y): (i32, i32)) -> (i32, i32) {
    match sprite.layers()[layer].tileset() {
        Some(tileset) => {
            let tileset = &sprite.tilesets()[tileset];
            (x.div_euclid(tileset.tile_width() as i32), y.div_euclid(tileset.tile_height() as i32))
        }
        None => (x, y),
    }
}

impl CelRef {
    fn set_image(self, to: &Value) -> mlua::Result<()> {
        if to.is_nil() {
            return self.change(|doc, layer, frame| {
                doc.remove_cel(layer, frame);
                Ok(())
            });
        }
        let Some(image) = thing::<ImageRef>(to) else {
            return Ok(());
        };
        let (picture, palette) = (image.read()?, image.palette()?);
        self.change(|doc, layer, frame| {
            let sprite = doc.sprite();
            let content = image_for(sprite, layer, &picture, &palette)?;
            let at = sprite.cel_box(layer, frame).unwrap_or_default();
            doc.set_cel_image(layer, frame, &content, (at.x, at.y)).map_err(error)
        })
    }

    fn set_frame(self, to: &Value) -> mlua::Result<()> {
        let place = frame_place(to);
        self.change(|doc, layer, frame| {
            let to = usize::try_from(place).ok().filter(|to| *to < doc.sprite().frames().len());
            let to = to.ok_or_else(|| error(format!("frame index out of bounds {}", place.saturating_add(1))))?;
            doc.move_cel(layer, frame, to);
            Ok(())
        })
    }

    /// Where it is now, for telling whether two are the same.
    fn place(self) -> Option<(usize, usize)> {
        self.doc(|_, layer, frame| Ok((layer, frame))).ok()
    }
}

impl UserData for CelRef {
    fn add_fields<F: UserDataFields<Self>>(fields: &mut F) {
        fields.add_meta_field("__name", "Cel");
        fields.add_field_method_get("sprite", |_, this| Ok(this.sprite));
        fields.add_field_method_get("layer", |_, this| this.look(|sprite, layer, _| Ok(LayerRef { sprite: this.sprite, key: sprite.layers()[layer].key().number() })));
        fields.add_field_method_get("frame", |_, this| this.look(|_, _, frame| Ok(FrameRef::new(this.sprite, frame))));
        fields.add_field_method_get("frameNumber", |_, this| this.look(|_, _, frame| Ok(frame + 1)));
        for name in ["frame", "frameNumber"] {
            fields.add_field_method_set(name, |_, this, to: Value| {
                this.set_frame(&to)?;
                // It is what is there now, and not another one linked to it.
                this.frame = usize::try_from(frame_place(&to)).unwrap_or(this.frame);
                Ok(())
            });
        }
        fields.add_field_method_get("image", |_, this| this.look(|_, _, frame| Ok(ImageRef::of_cel(Self { frame, ..*this }))));
        fields.add_field_method_set("image", |_, this, to: Value| this.set_image(&to));
        fields.add_field_method_get("bounds", |_, this| {
            this.look(|sprite, layer, frame| Ok(Rectangle(sprite.cel_bounds(layer, frame).unwrap_or_default())))
        });
        fields.add_field_method_get("position", |_, this| {
            this.look(|sprite, layer, frame| {
                let bounds = sprite.cel_bounds(layer, frame).unwrap_or_default();
                Ok(Point { x: bounds.x, y: bounds.y })
            })
        });
        fields.add_field_method_set("position", |lua, this, to: Value| {
            let to = Point::of(&MultiValue::from_vec(vec![to]), lua)?;
            this.change(|doc: &mut Document, layer, frame| {
                doc.place_cel(layer, frame, (to.x, to.y));
                Ok(())
            })
        });
        fields.add_field_method_get("opacity", |_, this| this.look(|sprite, layer, frame| Ok(sprite.layers()[layer].cel_opacity(frame))));
        fields.add_field_method_set("opacity", |_, this, to: Value| {
            this.change(|doc, layer, frame| {
                doc.set_one_cel_opacity(layer, frame, integer(&to).clamp(0, 255) as u8);
                Ok(())
            })
        });
        fields.add_field_method_get("zIndex", |_, this| this.look(|sprite, layer, frame| Ok(sprite.layers()[layer].z_index(frame))));
        fields.add_field_method_set("zIndex", |_, this, to: Value| {
            this.change(|doc, layer, frame| {
                doc.set_z_index(layer, frame, integer(&to).clamp(i16::MIN.into(), i16::MAX.into()) as i16);
                Ok(())
            })
        });
        notes::fields(fields);
    }

    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        super::lenient(methods);
        methods.add_meta_method(MetaMethod::Eq, |_, this, other: Value| {
            let Some(other) = thing::<Self>(&other).filter(|other| (other.sprite, other.key) == (this.sprite, this.key)) else {
                return Ok(false);
            };
            // Linked cels are told apart by their frames.
            Ok(this.frame == other.frame || this.place().is_some_and(|place| other.place() == Some(place)))
        });
        notes::methods(methods);
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{ran, run};

    #[test]
    fn cels_have_a_place_and_a_size() {
        let (_, text) = ran(
            "local s = Sprite(16, 16) local l = s:newLayer() print(#l.cels, l:cel(1), #s.cels)
             local c = s:newCel(l, 1, Image(4, 3), Point(2, 5)) print(c.bounds, c.position, c == l:cel(1), c.image.width, #l.cels)
             c.image:putPixel(1, 1, 0xFF0000FF) print(c.bounds, c.image:getPixel(1, 1) == 0xFF0000FF)
             c.position = Point(-3, 14) print(c.bounds, c.image:getPixel(1, 1) == 0xFF0000FF)
             c.image = Image(2, 2) print(c.bounds, c.image:isEmpty()) c.opacity = 9 c.zIndex = -4 print(c.opacity, c.zIndex)
             s:newEmptyFrame() c.frame = 2 print(l:cel(1), l:cel(2) == c, c.frameNumber) c.image = nil print(#l.cels)
             print(pcall(function() return c.bounds end)) print(s:newCel(l, 2).bounds)
             s:deleteCel(l, 2) print(select(2, pcall(s.deleteCel, s, l, 2))) print(select(2, pcall(s.newCel, s, l, 3)))
             print(select(2, pcall(s.newCel, s, s:newGroup(), 1)))",
        );
        let expected = "0\tnil\t1\nRectangle{ x=2, y=5, width=4, height=3 }\tPoint{ x=2, y=5 }\ttrue\t4\t1\n\
                        Rectangle{ x=2, y=5, width=4, height=3 }\ttrue\nRectangle{ x=-3, y=14, width=4, height=3 }\ttrue\n\
                        Rectangle{ x=-3, y=14, width=2, height=2 }\ttrue\n9\t-4\nnil\ttrue\t2\n0\n\
                        false\ttest:7: This cel is gone.\nRectangle{ x=0, y=0, width=16, height=16 }\n\
                        test:8: cel not found\ntest:8: frame index out of bounds 3\ntest:9: unexpected kind of layer in Sprite:newCel()";
        assert_eq!(text, expected);
    }

    #[test]
    fn linked_cels_and_backgrounds_hold_what_they_get() {
        let (mut app, _) = ran("s = Sprite(4, 4) app.layer.isContinuous = true s:newFrame() s:newFrame()");
        // A layer that goes on links its new cels.
        let text = run(
            &mut app,
            "local l = s.layers[1] l:cel(1).image:putPixel(0, 0, 0xFFFFFFFF)
             print(l:cel(3).image:getPixel(0, 0) == 0xFFFFFFFF, l:cel(1) == l:cel(3), l:cel(3).frameNumber)",
        );
        assert_eq!(text, "true\tfalse\t3");
        app.project.doc.select_layer(0);
        app.project.doc.make_background(0);
        let text = run(
            &mut app,
            "app.bgColor = Color(255, 0, 0) local l = s.backgroundLayer local i = Image(2, 2) i:clear(Color(0, 0, 255))
             local c = s:newCel(l, 1, i, 1, 1) print(c.bounds, Color(c.image:getPixel(0, 0)), Color(c.image:getPixel(2, 2)))
             s:deleteCel(c) print(l:cel(1).image:isPlain(Color(255, 0, 0)))",
        );
        assert_eq!(text, "Rectangle{ x=0, y=0, width=4, height=4 }\tColor{ r=255, g=0, b=0, a=255 }\tColor{ r=0, g=0, b=255, a=255 }\ntrue");
    }

    #[test]
    fn tilemaps_are_images_of_tiles() {
        let (mut app, _) = ran("s = Sprite(16, 16)");
        app.project.doc.add_tilemap(None, 8, 8);
        let text = run(
            &mut app,
            "local l = app.layer print(l.isTilemap, l.isImage, #l.cels) local c = s:newCel(l, 1) print(c.image.width, c.image.colorMode, c.bounds)
             local i = c.image i:putPixel(1, 0, 0x80000000) i:putPixel(0, 0, 5) print(i:isEmpty(), i:getPixel(0, 0))
             print(pcall(function() c.image = Image(2, 2) end)) c.position = Point(8, 0) print(c.position)",
        );
        let expected = "true\ttrue\t0\n2\t4\tRectangle{ x=0, y=0, width=16, height=16 }\ntrue\t0\n\
                        false\ttest:3: Tiles and pixels can't be turned into each other.\nPoint{ x=8, y=0 }";
        assert_eq!(text, expected);
    }
}
