//! Images for scripts. Some are only there for the script, and others are those
//! of cels, where every change shows in the sprite.

use std::{
    cell::{Cell, RefCell},
    path::PathBuf,
    rc::Rc,
    sync::atomic::{AtomicI64, Ordering},
};

use mlua::{IntoLuaMulti, Lua, MetaMethod, MultiValue, UserData, UserDataFields, UserDataMethods, Value};
use sprite_core::{Bounds, Color as Rgba, Document, Image, LayerKind, Scaling, Sprite};

use super::{
    access::{Need, READ, WRITE, guard, name_in},
    color::Color,
    geometry::{Point, Rectangle, Size},
    host,
    image_spec::{ImageSpec, Mode, mask_of},
    layers::blend_mode,
    parts::{CelRef, SpriteRef, error, gone, or_nil},
    picture::{Drawing, Picture, number_of, overlap, pixel_of},
    saving,
    tilesets::TileRef,
    values::{Listed, frame_place, integer, raw, short, text, thing},
};

/// Where the pixels of an image are.
trait Source {
    /// The same for everything that is the same image.
    fn id(&self) -> mlua::Result<i64>;

    /// Goes up with every change.
    fn version(&self) -> mlua::Result<u64>;

    fn spec(&self) -> mlua::Result<ImageSpec>;

    fn read(&self) -> mlua::Result<Picture>;

    /// Exchanges everything, and moves it by some pixels or tiles where it is.
    fn write(&self, picture: Picture, by: (i32, i32)) -> mlua::Result<()>;

    /// A pixel, unless it is outside.
    fn get(&self, x: i32, y: i32) -> mlua::Result<Option<u32>>;

    fn put(&self, x: i32, y: i32, number: u32) -> mlua::Result<()>;

    fn cel(&self) -> Option<CelRef> {
        None
    }

    /// The colors that palette entries stand for.
    fn palette(&self) -> mlua::Result<Vec<Rgba>> {
        host::with(|app| Ok(app.document().sprite().palette().to_vec()))
    }
}

/// An image that only a script has.
struct Own {
    id: i64,
    version: Cell<u64>,
    picture: RefCell<Picture>,
}

impl Own {
    fn changed(&self) {
        self.version.set(self.version.get() + 1);
    }
}

impl Source for Own {
    fn id(&self) -> mlua::Result<i64> {
        Ok(self.id)
    }

    fn version(&self) -> mlua::Result<u64> {
        Ok(self.version.get())
    }

    fn spec(&self) -> mlua::Result<ImageSpec> {
        Ok(self.picture.borrow().spec.clone())
    }

    fn read(&self) -> mlua::Result<Picture> {
        Ok(self.picture.borrow().clone())
    }

    fn write(&self, picture: Picture, _: (i32, i32)) -> mlua::Result<()> {
        self.picture.replace(picture);
        self.changed();
        Ok(())
    }

    fn get(&self, x: i32, y: i32) -> mlua::Result<Option<u32>> {
        Ok(self.picture.borrow().get(x, y))
    }

    fn put(&self, x: i32, y: i32, number: u32) -> mlua::Result<()> {
        self.picture.borrow_mut().put(x, y, number);
        self.changed();
        Ok(())
    }
}

/// Where a cel was when it was last looked for, and how its pixels are stored.
#[derive(Clone, Copy)]
struct Seen {
    revision: u64,
    layer: usize,
    frame: usize,
    /// In the image of the layer.
    place: Bounds,
    mode: Mode,
    mask: u32,
    solid: bool,
}

struct OfCel {
    cel: CelRef,
    /// As long as nothing else happens to the sprite, there is no need to look for
    /// the cel again. That is what makes drawing pixel by pixel fast.
    seen: Cell<Option<Seen>>,
}

/// How the pixels of a layer are stored.
fn mode_of(sprite: &Sprite, layer: usize) -> Mode {
    match sprite.layers()[layer].kind {
        LayerKind::Tilemap { .. } => Mode::Tilemap,
        LayerKind::Reference => Mode::Rgb,
        _ => Mode::of_sprite(sprite),
    }
}

impl OfCel {
    fn with<R>(&self, use_it: impl FnOnce(&mut Document, Seen) -> mlua::Result<R>) -> mlua::Result<R> {
        self.cel.sprite.doc(|doc| {
            if let Some(seen) = self.seen.get().filter(|seen| seen.revision == doc.revision()) {
                return use_it(doc, seen);
            }
            doc.settle_writing();
            let (layer, frame) = self.cel.find(doc)?;
            // It has to stay as large as it is, whatever is drawn into it.
            doc.keep_cel_box(layer, frame);
            let sprite = doc.sprite();
            let seen = Seen {
                revision: doc.revision(),
                layer,
                frame,
                place: sprite.cel_box(layer, frame).unwrap_or_default(),
                mode: mode_of(sprite, layer),
                mask: mask_of(sprite),
                solid: sprite.is_background(layer),
            };
            self.seen.set(Some(seen));
            use_it(doc, seen)
        })
    }
}

impl Seen {
    fn at(self, x: i32, y: i32) -> Option<(i32, i32)> {
        let inside = (0..self.place.width).contains(&x) && (0..self.place.height).contains(&y);
        inside.then(|| (x + self.place.x, y + self.place.y))
    }

    fn spec(self, sprite: &Sprite) -> ImageSpec {
        let mask = if self.mode == Mode::Tilemap { 0 } else { self.mask };
        ImageSpec { mode: self.mode, mask, width: self.place.width, height: self.place.height, ..ImageSpec::of_sprite(sprite) }
    }
}

impl Source for OfCel {
    fn id(&self) -> mlua::Result<i64> {
        // The project and the key are far too few for these to meet.
        Ok(((self.cel.sprite.0 << 40 | self.cel.key) as i64).wrapping_mul(2).max(2))
    }

    fn version(&self) -> mlua::Result<u64> {
        self.with(|doc, _| Ok(doc.revision()))
    }

    fn spec(&self) -> mlua::Result<ImageSpec> {
        self.with(|doc, seen| Ok(seen.spec(doc.sprite())))
    }

    fn read(&self) -> mlua::Result<Picture> {
        self.with(|doc, seen| {
            doc.settle_writing();
            let sprite = doc.sprite();
            let image = sprite.cel_image(seen.layer, seen.frame).unwrap_or(Image::new(1, 1));
            Ok(Picture::of_image(&image, seen.spec(sprite)))
        })
    }

    fn write(&self, picture: Picture, by: (i32, i32)) -> mlua::Result<()> {
        self.with(|doc, seen| {
            let image = picture.image(seen.solid)?;
            let at = (seen.place.x.saturating_add(by.0), seen.place.y.saturating_add(by.1));
            doc.commit();
            doc.set_cel_image(seen.layer, seen.frame, &image, at).map_err(error)?;
            doc.commit();
            Ok(())
        })
    }

    fn get(&self, x: i32, y: i32) -> mlua::Result<Option<u32>> {
        self.with(|doc, seen| {
            let pixel = seen.at(x, y).map(|at| doc.read_cel(seen.layer, seen.frame, at));
            Ok(pixel.map(|pixel| number_of(pixel, seen.mode, if seen.mode == Mode::Tilemap { 0 } else { seen.mask })))
        })
    }

    fn put(&self, x: i32, y: i32, number: u32) -> mlua::Result<()> {
        self.with(|doc, seen| {
            if let Some(at) = seen.at(x, y) {
                doc.write_cel(seen.layer, seen.frame, at, pixel_of(number, seen.mode, seen.mask, seen.solid));
                // The first pixel starts an undo step, which moves nothing.
                self.seen.set(Some(Seen { revision: doc.revision(), ..seen }));
            }
            Ok(())
        })
    }

    fn cel(&self) -> Option<CelRef> {
        Some(self.cel)
    }

    fn palette(&self) -> mlua::Result<Vec<Rgba>> {
        self.with(|doc, seen| Ok(doc.sprite().palette_of(seen.frame).to_vec()))
    }
}

/// The image of a tile, which shows wherever the tile is.
struct OfTile(TileRef);

impl OfTile {
    fn with<R>(&self, use_it: impl FnOnce(&mut Document, usize) -> mlua::Result<R>) -> mlua::Result<R> {
        self.0.tileset.doc(|doc, tileset| match self.0.index < doc.sprite().tilesets()[tileset].tiles().len() {
            true => use_it(doc, tileset),
            false => Err(gone("tile")),
        })
    }
}

impl Source for OfTile {
    fn id(&self) -> mlua::Result<i64> {
        // Below 0, where no other images are.
        let TileRef { tileset, index } = self.0;
        Ok(-1 - (tileset.sprite.0 << 48 | (tileset.key & 0xFFFF_FFFF) << 16 | index as u64 & 0xFFFF) as i64)
    }

    fn version(&self) -> mlua::Result<u64> {
        self.with(|doc, _| Ok(doc.revision()))
    }

    fn spec(&self) -> mlua::Result<ImageSpec> {
        self.with(|doc, tileset| {
            let set = &doc.sprite().tilesets()[tileset];
            let (width, height) = (set.tile_width() as i32, set.tile_height() as i32);
            Ok(ImageSpec { width, height, ..ImageSpec::of_sprite(doc.sprite()) })
        })
    }

    fn read(&self) -> mlua::Result<Picture> {
        let spec = self.spec()?;
        self.with(|doc, tileset| Ok(Picture::of_image(&doc.sprite().tilesets()[tileset].tiles()[self.0.index], spec)))
    }

    fn write(&self, picture: Picture, _: (i32, i32)) -> mlua::Result<()> {
        self.with(|doc, tileset| {
            let image = picture.image(false)?;
            doc.commit();
            doc.set_tile_image(tileset, self.0.index, &image);
            doc.commit();
            Ok(())
        })
    }

    fn get(&self, x: i32, y: i32) -> mlua::Result<Option<u32>> {
        self.with(|doc, tileset| {
            let sprite = doc.sprite();
            let pixel = sprite.tilesets()[tileset].tiles()[self.0.index].get(x, y);
            Ok(pixel.map(|pixel| number_of(pixel, Mode::of_sprite(sprite), mask_of(sprite))))
        })
    }

    fn put(&self, x: i32, y: i32, number: u32) -> mlua::Result<()> {
        self.with(|doc, tileset| {
            let pixel = pixel_of(number, Mode::of_sprite(doc.sprite()), mask_of(doc.sprite()), false);
            doc.write_tile(tileset, self.0.index, (x, y), pixel);
            Ok(())
        })
    }

    fn palette(&self) -> mlua::Result<Vec<Rgba>> {
        self.with(|doc, _| Ok(doc.sprite().palette().to_vec()))
    }
}

/// An image, wherever its pixels are.
#[derive(Clone)]
pub(super) struct ImageRef(Rc<dyn Source>);

impl ImageRef {
    pub(super) fn own(picture: Picture) -> Self {
        static COUNT: AtomicI64 = AtomicI64::new(1);
        let id = COUNT.fetch_add(2, Ordering::Relaxed);
        Self(Rc::new(Own { id, version: Cell::new(0), picture: RefCell::new(picture) }))
    }

    pub(super) fn of_cel(cel: CelRef) -> Self {
        Self(Rc::new(OfCel { cel, seen: Cell::new(None) }))
    }

    pub(super) fn of_tile(tile: TileRef) -> Self {
        Self(Rc::new(OfTile(tile)))
    }

    /// What it looks like, in colors.
    pub(super) fn rgba(&self) -> mlua::Result<Image> {
        match self.tiles_shown()? {
            Some(shown) => shown.rgba(&self.0.palette()?),
            None => self.0.read()?.rgba(&self.0.palette()?),
        }
    }

    pub(super) fn read(&self) -> mlua::Result<Picture> {
        self.0.read()
    }

    /// The cel that it is the image of.
    pub(super) fn cel(&self) -> Option<CelRef> {
        self.0.cel()
    }

    pub(super) fn palette(&self) -> mlua::Result<Vec<Rgba>> {
        self.0.palette()
    }

    /// If this is a cel of a tilemap, the pixels of its tiles.
    fn tiles_shown(&self) -> mlua::Result<Option<Picture>> {
        let Some(cel) = self.0.cel() else {
            return Ok(None);
        };
        cel.look(|sprite, layer, frame| {
            let (Some(tileset), Some(tiles)) = (sprite.layers()[layer].tileset(), sprite.cel_image(layer, frame)) else {
                return Ok(None);
            };
            let (width, height) = (sprite.tilesets()[tileset].tile_width() as i32, sprite.tilesets()[tileset].tile_height() as i32);
            let spec = ImageSpec {
                width: tiles.width() as i32 * width,
                height: tiles.height() as i32 * height,
                ..ImageSpec::of_sprite(sprite)
            };
            let mut shown = Picture::new(spec)?;
            for y in 0..shown.spec.height {
                for x in 0..shown.spec.width {
                    let tile = sprite_core::Tile::from_pixel(tiles.get(x / width, y / height).unwrap_or_default());
                    let pixel = sprite.tilesets()[tileset].pixel(tile, (x % width) as u32, (y % height) as u32);
                    shown.put(x, y, number_of(pixel, shown.spec.mode, shown.spec.mask));
                }
            }
            Ok(Some(shown))
        })
    }

    /// Changes the whole image at once, as one undo step in a sprite.
    fn change(&self, change: impl FnOnce(&mut Picture) -> mlua::Result<()>) -> mlua::Result<()> {
        let mut picture = self.0.read()?;
        change(&mut picture)?;
        self.0.write(picture, (0, 0))
    }

    fn resize(&self, values: &MultiValue, lua: &Lua) -> mlua::Result<()> {
        let old = self.0.spec()?;
        let (mut size, mut how, mut pivot) = (Size { width: old.width, height: old.height }, Scaling::Nearest, Point::default());
        match values.front() {
            Some(Value::Table(options)) => {
                match options.get::<Value>("size")? {
                    Value::Nil => {
                        for (name, side) in [("width", &mut size.width), ("height", &mut size.height)] {
                            let given: Value = options.get(name)?;
                            if !given.is_nil() {
                                *side = short(&given);
                            }
                        }
                    }
                    given => size = Size::of(&MultiValue::from_vec(vec![given]), lua)?,
                }
                how = match text(&options.get("method")?).as_deref() {
                    Some("bilinear") => Scaling::Bilinear,
                    Some("rotsprite") => Scaling::RotSprite,
                    _ => Scaling::Nearest,
                };
                pivot = Point::of(&MultiValue::from_vec(vec![options.get("pivot")?]), lua)?;
            }
            Some(thing @ Value::UserData(_)) => size = Size::of(&MultiValue::from_vec(vec![thing.clone()]), lua)?,
            _ => {
                let side = |place: usize| values.get(place).map_or(0, short);
                size = Size { width: side(0), height: side(1) };
            }
        }
        let (width, height) = (size.width.max(1), size.height.max(1));
        let by = |pivot: i32, new: i32, old: i32| {
            let scale = f64::from(new) / f64::from(old);
            (f64::from(pivot) - f64::from(pivot) * scale).round() as i32
        };
        let resized = self.0.read()?.resized(width, height, how, &self.0.palette()?)?;
        self.0.write(resized, (by(pivot.x, width, old.width), by(pivot.y, height, old.height)))
    }

    pub(super) fn save(&self, lua: &Lua, to: &Value) -> mlua::Result<MultiValue> {
        let (path, given) = match to {
            Value::Table(options) => (name_in(&options.get("filename")?)?, palette_in(&options.get("palette")?)?),
            path => (name_in(path)?, None),
        };
        let path = path.filter(|path| !path.is_empty()).ok_or_else(|| error("missing filename in Image:saveAs()"))?;
        let path = saving::absolute(&path)?;
        let picture = match self.tiles_shown()? {
            Some(shown) => shown,
            None => self.0.read()?,
        };
        let palette = match given {
            Some(palette) => palette,
            None if self.0.cel().is_some() => self.0.palette()?,
            // Nobody knows the colors.
            None => (0..256).map(|entry| if entry == 0 { [0; 4] } else { [0, 0, 0, 255] }).collect(),
        };
        guard(lua, Need::files(WRITE, [&path])?, || saving::write(&picture.sprite(&palette)?, &path).map(|()| true))
    }
}

/// The colors of a palette that a script has, which tells them itself.
fn palette_in(value: &Value) -> mlua::Result<Option<Vec<Rgba>>> {
    let Value::UserData(palette) = value else {
        return Ok(None);
    };
    let count = palette.metatable()?.get::<Value>(MetaMethod::Len.name())?;
    let Value::Function(count) = count else {
        return Ok(None);
    };
    let count = integer(&count.call(palette)?).clamp(0, 256);
    let colors = (0..count).map(|entry| mlua::ObjectLike::call_method::<Color>(palette, "getColor", entry)?.rgba());
    colors.collect::<mlua::Result<Vec<_>>>().map(Some)
}

impl Listed for ImageRef {
    const LIST: &'static str = "Images";
}

/// The whole image or a part of it, and what is given after that.
fn area_in(values: &MultiValue, whole: Bounds) -> (Bounds, Vec<Value>) {
    let part = values.front().and_then(thing::<Rectangle>);
    let rest = values.iter().skip(usize::from(part.is_some())).cloned().collect();
    (part.map_or(whole, |part| part.0), rest)
}

/// What a script means by a color, or what is transparent if it says nothing.
fn color_in(values: &[Value], spec: &ImageSpec, lua: &Lua) -> mlua::Result<u32> {
    if values.is_empty() { Ok(spec.mask) } else { Color::pixel_from(values, spec.mode, lua) }
}

/// The position that starts at some place among what was given, and what is
/// after it. It takes two places if it is written as two numbers.
fn position_in(values: &MultiValue, first: usize, lua: &Lua) -> mlua::Result<((i32, i32), Vec<Value>)> {
    let rest: Vec<Value> = values.iter().skip(first).cloned().collect();
    let Some(start) = rest.first() else {
        return Ok(((0, 0), Vec::new()));
    };
    if matches!(start, Value::Integer(_) | Value::Number(_)) {
        let at = (short(start), rest.get(1).map_or(0, short));
        return Ok((at, rest.into_iter().skip(2).collect()));
    }
    let at = Point::of(&MultiValue::from_vec(vec![start.clone()]), lua)?;
    Ok(((at.x, at.y), rest.into_iter().skip(1).collect()))
}

fn image_in(value: Option<&Value>) -> mlua::Result<ImageRef> {
    value.and_then(thing::<ImageRef>).ok_or_else(|| error("Image expected"))
}

impl UserData for ImageRef {
    fn add_fields<F: UserDataFields<Self>>(fields: &mut F) {
        fields.add_meta_field("__name", "Image");
        fields.add_field_method_get("id", |_, this| this.0.id());
        fields.add_field_method_get("version", |_, this| this.0.version());
        fields.add_field_method_get("width", |_, this| Ok(this.0.spec()?.width));
        fields.add_field_method_get("height", |_, this| Ok(this.0.spec()?.height));
        fields.add_field_method_get("bounds", |_, this| {
            let spec = this.0.spec()?;
            Ok(Rectangle(Bounds { x: 0, y: 0, width: spec.width, height: spec.height }))
        });
        fields.add_field_method_get("colorMode", |_, this| Ok(this.0.spec()?.mode.number()));
        fields.add_field_method_get("spec", |_, this| this.0.spec());
        fields.add_field_method_get("cel", |lua, this| or_nil(lua, this.0.cel()));
        fields.add_field_method_get("bytesPerPixel", |_, this| Ok(this.0.spec()?.mode.bytes()));
        fields.add_field_method_get("rowStride", |_, this| {
            let spec = this.0.spec()?;
            Ok(spec.mode.bytes() * spec.width as usize)
        });
        fields.add_field_method_get("bytes", |lua, this| {
            let picture = this.0.read()?;
            let size = picture.spec.mode.bytes();
            let bytes: Vec<u8> = picture.raw.iter().flat_map(|number| number.to_le_bytes().into_iter().take(size)).collect();
            lua.create_string(bytes)
        });
        fields.add_field_method_set("bytes", |_, this, bytes: mlua::LuaString| {
            let spec = this.0.spec()?;
            let (size, bytes) = (spec.mode.bytes(), bytes.as_bytes());
            let needed = size * spec.width as usize * spec.height as usize;
            if bytes.len() != needed {
                return Err(error(format!("Data size does not match: given {}, needed {needed}.", bytes.len())));
            }
            let number = |bytes: &[u8]| bytes.iter().rev().fold(0, |number, byte| number << 8 | u32::from(*byte));
            this.0.write(Picture { raw: bytes.chunks(size).map(number).collect(), spec }, (0, 0))
        });
    }

    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        super::lenient_with(methods, "Image");
        methods.add_meta_method(MetaMethod::Eq, |_, this, other: Value| {
            Ok(match thing::<Self>(&other) {
                Some(other) => this.0.id()? == other.0.id()?,
                None => false,
            })
        });
        methods.add_method("clone", |_, this, ()| Ok(Self::own(this.0.read()?)));
        methods.add_method("getPixel", |_, this, (x, y): (Value, Value)| {
            Ok(this.0.get(short(&x), short(&y))?.unwrap_or(u32::MAX))
        });
        for name in ["putPixel", "drawPixel"] {
            methods.add_method(name, |lua, this, (x, y, color): (Value, Value, MultiValue)| {
                let number = match color.front() {
                    Some(number @ Value::Integer(_)) => raw(number),
                    _ => Color::pixel_from(&color.into_vec(), this.0.spec()?.mode, lua)?,
                };
                this.0.put(short(&x), short(&y), number)
            });
        }
        methods.add_method("clear", |lua, this, values: MultiValue| {
            let spec = this.0.spec()?;
            let whole = Bounds { x: 0, y: 0, width: spec.width, height: spec.height };
            let (area, rest) = area_in(&values, whole);
            let number = color_in(&rest, &spec, lua)?;
            this.change(|picture| {
                picture.fill(area, number);
                Ok(())
            })
        });
        for name in ["drawImage", "putImage"] {
            methods.add_method(name, |lua, this, values: MultiValue| {
                let other = image_in(values.front())?.0.read()?;
                let (at, rest) = position_in(&values, 1, lua)?;
                let opacity = rest.first().filter(|value| value.is_integer()).map_or(255, |value| integer(value).clamp(0, 255) as u8);
                let how = match rest.get(1).filter(|value| value.is_integer()).map(integer) {
                    Some(1) => Drawing::Replace,
                    mode => Drawing::Blend(blend_mode(mode.unwrap_or(3)), opacity),
                };
                let palette = this.0.palette()?;
                this.change(|picture| picture.draw(&other, at, how, &palette))
            });
        }
        for name in ["drawSprite", "putSprite"] {
            methods.add_method(name, |lua, this, values: MultiValue| {
                let sprite = values.front().and_then(thing::<SpriteRef>).ok_or_else(|| error("Sprite expected"))?;
                let frame = usize::try_from(frame_place(values.get(1).unwrap_or(&Value::Nil))).unwrap_or(usize::MAX);
                let (at, _) = position_in(&values, 2, lua)?;
                let (shown, palette) = sprite.look(|sprite| {
                    if frame >= sprite.frames().len() {
                        return Err(error(format!("frame index out of bounds {}", frame.saturating_add(1))));
                    }
                    Ok((Picture::of_frame(sprite, frame), sprite.palette_of(frame).to_vec()))
                })?;
                this.change(|picture| picture.draw(&shown, at, Drawing::Replace, &palette))
            });
        }
        methods.add_method("isEqual", |_, this, other: Value| Ok(this.0.read()?.is_equal(&image_in(Some(&other))?.0.read()?)));
        methods.add_method("isEmpty", |_, this, ()| Ok(this.0.read()?.is_empty()));
        methods.add_method("isPlain", |lua, this, values: MultiValue| {
            let picture = this.0.read()?;
            Ok(picture.is_plain(color_in(&values.into_vec(), &picture.spec, lua)?))
        });
        methods.add_method("shrinkBounds", |lua, this, values: MultiValue| {
            let picture = this.0.read()?;
            Ok(Rectangle(picture.shrunk(color_in(&values.into_vec(), &picture.spec, lua)?)))
        });
        methods.add_method("flip", |_, this, how: Value| {
            this.change(|picture| {
                picture.flip(if how.is_integer() { integer(&how) } else { 0 });
                Ok(())
            })
        });
        methods.add_method("resize", |lua, this, values: MultiValue| this.resize(&values, lua));
        methods.add_method("pixels", |lua, this, values: MultiValue| {
            let spec = this.0.spec()?;
            let whole = Bounds { x: 0, y: 0, width: spec.width, height: spec.height };
            let part = if values.is_empty() { whole } else { Rectangle::of(&values, lua)?.0 };
            let part = if part.is_empty() { whole } else { overlap(whole, part) };
            let at = lua.create_userdata(PixelAt { image: this.clone(), part, passed: None })?;
            lua.create_function(move |_, ()| {
                let goes_on = at.borrow_mut::<PixelAt>()?.go_on();
                Ok(goes_on.then(|| at.clone()))
            })
        });
    }
}

/// Goes through the pixels of a part of an image, row by row.
struct PixelAt {
    image: ImageRef,
    part: Bounds,
    /// How many came before the one that it is at.
    passed: Option<i64>,
}

impl PixelAt {
    fn go_on(&mut self) -> bool {
        let next = self.passed.map_or(0, |passed| passed + 1);
        let goes_on = !self.part.is_empty() && next < i64::from(self.part.width) * i64::from(self.part.height);
        if goes_on {
            self.passed = Some(next);
        }
        goes_on
    }

    fn at(&self) -> (i32, i32) {
        let (passed, width) = (self.passed.unwrap_or(0), i64::from(self.part.width.max(1)));
        (self.part.x + (passed % width) as i32, self.part.y + (passed / width) as i32)
    }
}

impl UserData for PixelAt {
    fn add_fields<F: UserDataFields<Self>>(fields: &mut F) {
        fields.add_meta_field("__name", "ImageIterator");
        fields.add_field_method_get("x", |_, this| Ok(this.at().0));
        fields.add_field_method_get("y", |_, this| Ok(this.at().1));
    }

    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        super::lenient(methods);
        methods.add_meta_method(MetaMethod::Call, |_, this, values: MultiValue| {
            let (x, y) = this.at();
            match values.front() {
                None => this.image.0.get(x, y).map(|number| Some(number.unwrap_or(u32::MAX))),
                Some(number) => this.image.0.put(x, y, raw(number)).map(|()| None),
            }
        });
    }
}

/// `Image(…)`, which is nil for an empty part of another one.
fn new_image(lua: &Lua, values: &MultiValue) -> mlua::Result<MultiValue> {
    let first = values.front().unwrap_or(&Value::Nil);
    if let Some(image) = thing::<ImageRef>(first) {
        let picture = image.0.read()?;
        let part = match values.get(1).and_then(thing::<Rectangle>) {
            Some(part) => picture.part(part.0)?,
            None => Some(picture),
        };
        return part.map(ImageRef::own).into_lua_multi(lua);
    }
    if let Some(sprite) = thing::<SpriteRef>(first) {
        return sprite.look(|sprite| Ok(ImageRef::own(Picture::of_frame(sprite, 0))))?.into_lua_multi(lua);
    }
    let mut spec = ImageSpec::default();
    if let Some(given) = thing::<ImageSpec>(first) {
        spec = given;
    } else if let Value::Table(table) = first {
        if let Some(path) = name_in(&table.get("fromFile")?)? {
            let path: PathBuf = saving::absolute(&path)?;
            return guard(lua, Need::files(READ, [&path])?, || {
                let loaded = host::with(|app| Ok(saving::read(app, &path, true)))?;
                loaded.map(|loaded| Some(ImageRef::own(Picture::of_frame(&loaded.sprite, 0)))).or_else(saving::explain)
            });
        }
        spec = ImageSpec { mask: 0, ..ImageSpec::of(first)? };
    } else if !first.is_nil() {
        spec.width = short(first);
        spec.height = values.get(1).map_or(0, short);
        spec.mode = values.get(2).map_or(Ok(Mode::Rgb), Mode::of)?;
    }
    ImageRef::own(Picture::new(spec)?).into_lua_multi(lua)
}

pub(super) fn install(lua: &Lua) -> mlua::Result<()> {
    lua.globals().set("Image", lua.create_function(|lua, values: MultiValue| new_image(lua, &values))?)
}

#[cfg(test)]
mod tests {
    use super::super::tests::{ran, run};

    #[test]
    fn images_hold_pixels_of_every_kind() {
        let (_, text) = ran(
            "for _, mode in ipairs{ ColorMode.RGB, ColorMode.GRAY, ColorMode.INDEXED, ColorMode.TILEMAP } do
               local i = Image(3, 2, mode) i:putPixel(2, 1, 0x01020304) i:putPixel(3, 1, 1) i:putPixel(-1, 0, 1)
               print(i.bytesPerPixel, i.rowStride, #i.bytes, string.format('%x', i:getPixel(2, 1)), i:getPixel(3, 0) == 0xFFFFFFFF, i:shrinkBounds())
               local j = i:clone() print(i == j, i:isEqual(j), i:isEmpty()) j.bytes = i.bytes j:clear() print(j:isEmpty(), i:isEqual(j))
               print(pcall(function() j.bytes = 'x' end))
             end",
        );
        let of = |bytes: usize, pixel: &str| {
            format!("{bytes}\t{}\t{}\t{pixel}\ttrue\tRectangle{{ x=2, y=1, width=1, height=1 }}\nfalse\ttrue\tfalse\ntrue\tfalse\nfalse\ttest:5: Data size does not match: given 1, needed {}.", bytes * 3, bytes * 6, bytes * 6)
        };
        assert_eq!(text, [of(4, "1020304"), of(2, "304"), of(1, "4"), of(4, "1020304")].join("\n"));
    }

    #[test]
    fn images_are_made_of_other_things() {
        let (_, text) = ran(
            "print(Image().width, Image(Rectangle(0, 0, 0, 0)).width, Image(ImageSpec{ width=4, height=3 }).height)
             local i = Image(3, 3) i:putPixel(1, 1, 0xFFFFFFFF)
             print(Image(i, Rectangle(1, 1, 5, 5)).width, Image(i, Rectangle(0, 0, 0, 5)), Image(i, Rectangle(1, 1, 1, 1)):getPixel(0, 0) == 0xFFFFFFFF)
             local s = Sprite(5, 4, ColorMode.INDEXED) s.cels[1].image:putPixel(2, 2, 129) local r = Image(s)
             print(r.spec == s.spec, r:getPixel(2, 2), r:getPixel(0, 0), r.cel, s.cels[1].image.cel == s.cels[1])
             print(pcall(Image, 1e9, 1e9))",
        );
        assert_eq!(text, "1\t1\t3\n5\tnil\ttrue\ntrue\t129\t0\tnil\ttrue\nfalse\ttest:6: An image of 1000000000 × 1000000000 pixels is too large.");
    }

    #[test]
    fn drawing_mixes_colors() {
        let (mut app, text) = ran(
            "local a = Image(2, 1) a:clear(Color(255, 0, 0)) local b = Image(2, 1) b:putPixel(1, 0, Color(0, 0, 255))
             a:drawImage(b, 0, 0) print(Color(a:getPixel(0, 0)), Color(a:getPixel(1, 0)))
             a:drawImage(b, Point(-1, 0), 128) print(Color(a:getPixel(0, 0)))
             a:drawImage(b, Point(0, 0), 255, BlendMode.SRC) print(a:getPixel(0, 0))
             a:clear(Color(200, 100, 50)) b:clear(Color(255, 255, 255)) a:drawImage(b, 0, 0, 255, BlendMode.DIFFERENCE) print(Color(a:getPixel(0, 0)))
             local g = Image(1, 1, ColorMode.GRAY) g:drawImage(b, 0, 0) print(string.format('%x', g:getPixel(0, 0)))
             print(pcall(a.drawImage, a, Image(1, 1, ColorMode.TILEMAP)))
             a:drawImage(b, 2000000000, -2000000000)",
        );
        let expected = "Color{ r=255, g=0, b=0, a=255 }\tColor{ r=0, g=0, b=255, a=255 }\nColor{ r=127, g=0, b=128, a=255 }\n0\n\
                        Color{ r=55, g=155, b=205, a=255 }\nffff\nfalse\ttest:7: Tiles can only be drawn on tilemaps, and pixels on images.";
        assert_eq!(text, expected);
        // In a sprite, all of it is one step.
        let text = run(
            &mut app,
            "local s = Sprite(4, 4) local i = Image(9, 9) i:clear(Color(1, 2, 3)) app.image:drawImage(i, 2, 2) app.image:drawSprite(s, 1, -2, -2)
             print(s.undoHistory.undoSteps, app.cel.bounds.width, app.image:shrinkBounds()) app.undo() print(app.image:shrinkBounds())",
        );
        assert_eq!(text, "2\t4\tRectangle{ x=0, y=0, width=4, height=4 }\nRectangle{ x=2, y=2, width=2, height=2 }");
    }

    #[test]
    fn images_turn_and_stretch() {
        let (_, text) = ran(
            "local function show(i) local t = {} for it in i:pixels() do t[#t + 1] = it() end return table.concat(t, ' ') end
             local i = Image(3, 2, ColorMode.INDEXED) local n = 0 for it in i:pixels() do n = n + 1 it(n) end print(show(i))
             i:flip() print(show(i)) i:flip(FlipType.VERTICAL) print(show(i)) i:resize(6, 1) print(show(i), i.width, i.height)
             local s = Sprite(4, 4) s.cels[1].image:resize{ width=8, height=2, pivot=Point(2, 2) } print(s.cels[1].bounds, s.undoHistory.undoSteps)
             i:resize{ size=Size(3, 3), method='bilinear' } i:resize(-5, 0) print(i.width, i.height)
             local x = '' for it in Image(4, 4):pixels(Rectangle(3, 2, 9, 9)) do x = x .. it.x .. it.y .. ' ' end print(x)",
        );
        let expected = "1 2 3 4 5 6\n3 2 1 6 5 4\n6 5 4 3 2 1\n6 6 5 5 4 4\t6\t1\nRectangle{ x=-2, y=1, width=8, height=2 }\t1\n1\t1\n32 33 ";
        assert_eq!(text, expected);
    }

    #[test]
    fn many_pixels_are_one_step_and_fast() {
        let (mut app, _) = ran("s = Sprite(320, 320) other = Sprite(4, 4) app.sprite = s");
        let start = std::time::Instant::now();
        let text = run(&mut app, "local i = app.image for y = 0, 319 do for x = 0, 319 do i:putPixel(x, y, 0xFF000000 + x) end end print(s.undoHistory.undoSteps)");
        assert_eq!(text, "1");
        println!("102400 pixels took {:?}", start.elapsed());
        // Far more than it takes, but far less than with a copy for each.
        assert!(start.elapsed().as_secs() < 20);
    }

    #[test]
    fn anyone_can_show_an_image() {
        let (mut app, _) = ran("s = Sprite(8, 8, ColorMode.INDEXED) app.fgColor = Color{ index=2 } app.image:putPixel(1, 1, app.fgColor.index) kept = app.image");
        let color = app.project.doc.sprite().palette()[2];
        let image: super::ImageRef = app.scripts.lua().unwrap().globals().get::<mlua::AnyUserData>("kept").unwrap().borrow::<super::ImageRef>().unwrap().clone();
        let shown = super::host::lend(&mut app, || image.rgba().unwrap());
        assert_eq!((shown.get(1, 1), shown.get(0, 0)), (Some(color), Some([0; 4])));
    }

    #[test]
    fn images_go_to_files_and_back() {
        let folder = std::env::temp_dir().join(format!("sprite-script-images-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let folder_text = folder.to_string_lossy().replace('\\', "/");
        let (_, text) = ran(&format!(
            "local folder = '{folder_text}/'
             local s = Sprite(3, 2) s.cels[1].image:putPixel(1, 1, Color(9, 8, 7)) s:newFrame()
             print(s.cels[1].image:saveAs(folder .. 'a.png')) local i = Image{{ fromFile=folder .. 'a.png' }} print(i.width, Color(i:getPixel(1, 1)))
             s:saveCopyAs(folder .. 'walk.png') print(s.hasAssociatedFile, s.isModified)
             local w = Sprite{{ fromFile=folder .. 'walk1.png' }} print(#w.frames, #app.sprites) print(#Sprite{{ fromFile=folder .. 'walk1.png', oneFrame=true }}.frames)
             s:saveAs(folder .. 's.aseprite') print(s.hasAssociatedFile, s.isModified, s.filename == folder .. 's.aseprite')
             print(app.open(folder .. 's.aseprite') == s, app.open(folder .. 'none.png'))
             local again = Sprite{{ fromFile=folder .. 's.aseprite' }} print(again == s, again.hasAssociatedFile) again:saveAs(folder .. 's.aseprite')
             print(again.hasAssociatedFile, s.hasAssociatedFile, s.isModified)
             print(pcall(i.saveAs, i, '')) print((pcall(i.saveAs, i, folder .. 'x.what')))"
        ));
        std::fs::remove_dir_all(&folder).unwrap();
        let text = text.replace(&*folder_text, "");
        let expected = "true\n3\tColor{ r=9, g=8, b=7, a=255 }\nfalse\ttrue\n2\t2\n1\ntrue\tfalse\ttrue\n\
                        ! Could not open /none.png: No such file or directory (os error 2)\ntrue\tnil\nfalse\tfalse\ntrue\tfalse\ttrue\n\
                        false\ttest:10: missing filename in Image:saveAs()\nfalse";
        assert_eq!(text, expected);
    }
}
