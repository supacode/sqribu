//! What scripts draw on canvases with: colors, rectangles, outlines, texts and pictures.

use std::{cell::RefCell, rc::Rc};

use kurbo::{BezPath, Ellipse, Point as At, RoundedRect, RoundedRectRadii, Shape as _};
use mlua::{AnyUserData, FromLua, MultiValue, UserData, UserDataFields, UserDataMethods, Value};
use sprite_core::{Bounds, Image};

use super::{
    color::Color,
    geometry::{Rectangle, Size, whole},
    host,
    looks::Theme,
    surface::{Covered, Mode, Paint, Surface},
    truth,
};

/// How large letters are, like those of the interface.
const LETTERS: f64 = 13.0;
/// Coordinates further away than this do not get any further.
const FAR: f64 = 1e6;
/// How many letters of a text are drawn.
const MOST_LETTERS: usize = 4096;

pub(super) struct Context {
    surface: Rc<RefCell<Surface>>,
    now: State,
    saved: Vec<State>,
    path: BezPath,
}

/// What [`Context::save`] keeps.
#[derive(Clone)]
struct State {
    paint: Paint,
    width: f64,
}

impl Context {
    pub(super) fn new(surface: &Rc<RefCell<Surface>>) -> Self {
        let clip = surface.borrow().everywhere();
        let paint = Paint { color: [0, 0, 0, 255], mode: Mode::OVER, smooth: false, clip };
        Self { surface: Rc::clone(surface), now: State { paint, width: 0.0 }, saved: Vec::new(), path: BezPath::new() }
    }

    /// An outline has to start somewhere.
    fn start(&mut self) {
        if self.path.elements().is_empty() {
            self.path.move_to(At::ZERO);
        }
    }
}

/// Texts and numbers as a number, and 0 for anything else.
fn number(value: Option<&Value>) -> f64 {
    let number = match value {
        Some(Value::Integer(number)) => *number as f64,
        Some(Value::Number(number)) => *number,
        Some(Value::String(text)) => text.to_str().ok().and_then(|text| text.trim().parse().ok()).unwrap_or(0.0),
        _ => 0.0,
    };
    if number.is_nan() { 0.0 } else { number.clamp(-FAR, FAR) }
}

fn numbers<const N: usize>(values: &MultiValue) -> [f64; N] {
    std::array::from_fn(|place| number(values.get(place)))
}

fn wholes<const N: usize>(values: &MultiValue, from: usize) -> [i32; N] {
    std::array::from_fn(|place| values.get(from + place).and_then(whole).unwrap_or(0))
}

fn outline(Bounds { x, y, width, height }: Bounds) -> kurbo::Rect {
    let (x, y) = (f64::from(x).clamp(-FAR, FAR), f64::from(y).clamp(-FAR, FAR));
    kurbo::Rect::new(x, y, x + f64::from(width).clamp(0.0, FAR), y + f64::from(height).clamp(0.0, FAR))
}

/// The text that a function was given, if it was one.
fn text(value: Option<&Value>) -> Option<String> {
    let text = match value? {
        Value::String(text) => text.to_string_lossy(),
        number @ (Value::Integer(_) | Value::Number(_)) => number.to_string().ok()?,
        _ => return None,
    };
    Some(text.chars().take(MOST_LETTERS).map(|letter| if letter.is_control() { ' ' } else { letter }).collect())
}

/// The pixels of an image, a cel or anything else that has some.
fn picture(value: Option<&Value>) -> mlua::Result<Option<Image>> {
    let Some(data) = value.and_then(Value::as_userdata) else {
        return Ok(None);
    };
    #[cfg(test)]
    if let Ok(image) = data.borrow::<tests::Picture>() {
        return Ok(Some(image.0.clone()));
    }
    // There is no other type with pixels yet.
    let _: &AnyUserData = data;
    Ok(None)
}

impl UserData for Context {
    fn add_fields<F: UserDataFields<Self>>(fields: &mut F) {
        fields.add_meta_field("__name", "GraphicsContext");
        let units = |pixels: i32, scale: f64| (f64::from(pixels) / scale).floor() as i32;
        fields.add_field_method_get("width", move |_, this| {
            let surface = this.surface.borrow();
            Ok(units(surface.size().0, surface.scale()))
        });
        fields.add_field_method_get("height", move |_, this| {
            let surface = this.surface.borrow();
            Ok(units(surface.size().1, surface.scale()))
        });
        fields.add_field_method_get("theme", |_, _| Ok(Theme));
        // Pictures bring their own colors along.
        fields.add_field_method_get("palette", |_, _| Ok(Value::Nil));
        fields.add_field_method_set("palette", |_, _, _: Value| Ok(()));
        fields.add_field_method_get("antialias", |_, this| Ok(this.now.paint.smooth));
        fields.add_field_method_set("antialias", |_, this, on: Value| {
            this.now.paint.smooth = truth(&on);
            Ok(())
        });
        fields.add_field_method_get("color", |_, this| Ok(Color::Rgb(this.now.paint.color)));
        fields.add_field_method_set("color", |lua, this, color: Value| {
            let color = Color::of(&MultiValue::from_vec(vec![color]), lua)?;
            this.now.paint.color = color.rgba()?;
            Ok(())
        });
        fields.add_field_method_get("strokeWidth", |_, this| Ok(this.now.width));
        fields.add_field_method_set("strokeWidth", |_, this, width: Value| {
            this.now.width = number(Some(&width)).clamp(0.0, 10_000.0);
            Ok(())
        });
        fields.add_field_method_get("blendMode", |_, this| Ok(this.now.paint.mode.0));
        fields.add_field_method_set("blendMode", |_, this, mode: Value| {
            this.now.paint.mode = Mode(whole(&mode).unwrap_or(0));
            Ok(())
        });
        // It is that of the color.
        fields.add_field_method_get("opacity", |_, this| Ok(this.now.paint.color[3]));
        fields.add_field_method_set("opacity", |_, this, opacity: Value| {
            this.now.paint.color[3] = whole(&opacity).unwrap_or(0).clamp(0, 255) as u8;
            Ok(())
        });
    }

    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        super::lenient(methods);
        methods.add_method_mut("save", |_, this, ()| {
            this.saved.push(this.now.clone());
            Ok(())
        });
        methods.add_method_mut("restore", |_, this, ()| {
            this.now = this.saved.pop().unwrap_or(this.now.clone());
            Ok(())
        });
        methods.add_method_mut("clip", |_, this, ()| {
            this.now.paint.clip = this.surface.borrow().clip(&this.path, &this.now.paint.clip);
            Ok(())
        });
        methods.add_method("fillRect", |lua, this, values: MultiValue| {
            let rect = Rectangle::of(&values, lua)?.0;
            this.surface.borrow_mut().fill_rect(rect, &this.now.paint);
            Ok(())
        });
        methods.add_method("strokeRect", |lua, this, values: MultiValue| {
            let rect = Rectangle::of(&values, lua)?.0;
            if rect.is_empty() {
                return Ok(());
            }
            // Around the pixels at its edges, so that it does not get larger.
            let edge = outline(rect).inset(-0.5);
            let paint = Paint { smooth: this.now.paint.smooth, ..this.now.paint.clone() };
            let width = this.now.width.max(1.0);
            let style = kurbo::Stroke::new(width).with_join(kurbo::Join::Miter);
            let path = kurbo::stroke(edge.path_elements(0.1), &style, &kurbo::StrokeOpts::default(), 0.1);
            this.surface.borrow_mut().fill(&path, &paint);
            Ok(())
        });
        methods.add_method("fillText", |_, this, values: MultiValue| {
            let Some(text) = text(values.front()) else {
                return Ok(());
            };
            let [x, y] = wholes(&values, 1);
            let size = LETTERS * this.surface.borrow().scale();
            host::with(|app| {
                if let Some(line) = app.text.line(&text, size.round() as i32) {
                    let (corner, width, values) = line.covered();
                    let covered = Covered { corner, width, values };
                    this.surface.borrow_mut().letters(&covered, (x, y), &this.now.paint);
                }
                Ok(())
            })
        });
        methods.add_method("measureText", |_, this, values: MultiValue| {
            let Some(text) = text(values.front()) else {
                return Ok(None);
            };
            let scale = this.surface.borrow().scale();
            let (width, height) = host::with(|app| {
                let line = app.text.line(&text, (LETTERS * scale).round() as i32);
                Ok(line.map_or((0.0, 0.0), |line| line.size))
            })?;
            let units = |pixels: f32| (f64::from(pixels) / scale).ceil() as i32;
            Ok(Some(Size { width: if text.is_empty() { 0 } else { units(width) }, height: units(height) }))
        });
        methods.add_method("drawImage", |_, this, values: MultiValue| {
            let Some(image) = picture(values.front())? else {
                return Ok(());
            };
            let whole_image = Bounds { x: 0, y: 0, width: image.width() as i32, height: image.height() as i32 };
            let rect = |place: usize| {
                let data = values.get(place).and_then(Value::as_userdata)?;
                data.borrow::<Rectangle>().ok().map(|rect| rect.0)
            };
            let (from, to) = if values.len() >= 8 {
                let [x, y, width, height, to_x, to_y, to_width, to_height] = wholes(&values, 1);
                (Bounds { x, y, width, height }, Bounds { x: to_x, y: to_y, width: to_width, height: to_height })
            } else if let Some(both) = rect(1).zip(rect(2)) {
                both
            } else if values.len() >= 2 {
                let [x, y] = wholes(&values, 1);
                (whole_image, Bounds { x, y, ..whole_image })
            } else {
                return Ok(());
            };
            this.surface.borrow_mut().image(&image, from, to, &this.now.paint);
            Ok(())
        });
        // The interface has no pictures under such names.
        methods.add_method("drawThemeImage", |_, _, _: MultiValue| Ok(()));
        methods.add_method("drawThemeRect", |lua, this, (name, values): (Value, MultiValue)| {
            if let Value::String(name) = name {
                let rect = Rectangle::of(&values, lua)?.0;
                Theme::draw_rect(&mut this.surface.borrow_mut(), &name.to_string_lossy(), rect, &this.now.paint.clip);
            }
            Ok(())
        });

        // Those for outlines give the context back, so that they can follow each other.
        methods.add_function_mut("beginPath", |_, this: AnyUserData| {
            this.borrow_mut::<Self>()?.path = BezPath::new();
            Ok(this)
        });
        methods.add_function_mut("closePath", |_, this: AnyUserData| {
            {
                let mut context = this.borrow_mut::<Self>()?;
                if !context.path.elements().is_empty() {
                    context.path.close_path();
                }
            }
            Ok(this)
        });
        methods.add_function_mut("moveTo", |_, (this, values): (AnyUserData, MultiValue)| {
            let [x, y] = numbers(&values);
            this.borrow_mut::<Self>()?.path.move_to((x, y));
            Ok(this)
        });
        methods.add_function_mut("lineTo", |_, (this, values): (AnyUserData, MultiValue)| {
            let [x, y] = numbers(&values);
            {
                let mut context = this.borrow_mut::<Self>()?;
                context.start();
                context.path.line_to((x, y));
            }
            Ok(this)
        });
        methods.add_function_mut("cubicTo", |_, (this, values): (AnyUserData, MultiValue)| {
            let [ax, ay, bx, by, x, y] = numbers(&values);
            {
                let mut context = this.borrow_mut::<Self>()?;
                context.start();
                context.path.curve_to((ax, ay), (bx, by), (x, y));
            }
            Ok(this)
        });
        methods.add_method_mut("rect", |lua, this, values: MultiValue| {
            let rect = outline(Rectangle::of(&values, lua)?.0);
            this.path.extend(rect.path_elements(0.1));
            Ok(())
        });
        methods.add_method_mut("oval", |lua, this, values: MultiValue| {
            let rect = outline(Rectangle::of(&values, lua)?.0);
            this.path.extend(Ellipse::from_rect(rect).path_elements(0.05));
            Ok(())
        });
        methods.add_method_mut("roundedRect", |lua, this, values: MultiValue| {
            // The rectangle can be one thing or four numbers, as elsewhere.
            let is_one = !matches!(values.front(), Some(Value::Integer(_) | Value::Number(_)));
            let (rect, rest) = match (is_one, values.front()) {
                (true, Some(first)) => (Rectangle::from_lua(first.clone(), lua)?, 1),
                _ => (Rectangle::of(&values, lua)?, 4),
            };
            let across = number(values.get(rest)).max(0.0);
            let down = values.get(rest + 1).map_or(across, |value| number(Some(value)).max(0.0));
            this.path.extend(rounded(outline(rect.0), across, down).iter());
            Ok(())
        });
        for (name, fills) in [("fill", true), ("stroke", false)] {
            methods.add_function(name, move |_, this: AnyUserData| {
                {
                    let context = this.borrow::<Self>()?;
                    let (mut surface, now) = (context.surface.borrow_mut(), &context.now);
                    if fills {
                        surface.fill(&context.path, &now.paint);
                    } else {
                        surface.stroke(&context.path, now.width, &now.paint);
                    }
                }
                Ok(this)
            });
        }
    }
}

/// A rectangle whose corners are parts of ellipses.
fn rounded(rect: kurbo::Rect, across: f64, down: f64) -> BezPath {
    let (across, down) = (across.min(rect.width() / 2.0), down.min(rect.height() / 2.0));
    if across <= 0.0 || down <= 0.0 {
        return rect.to_path(0.1);
    }
    // One with circles at the corners, stretched.
    let stretch = down / across;
    let flat = kurbo::Rect::new(rect.x0, rect.y0 / stretch, rect.x1, rect.y1 / stretch);
    let path = RoundedRect::from_rect(flat, RoundedRectRadii::from_single_radius(across)).to_path(0.05);
    kurbo::Affine::scale_non_uniform(1.0, stretch) * path
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use crate::app::{App, scripts::host::lend};

    /// Stands for an image of a script.
    pub(in crate::app::scripts) struct Picture(pub(in crate::app::scripts) Image);

    impl UserData for Picture {}

    /// What a script leaves on a canvas of 10 by 8, from above.
    fn drawn(source: &str) -> (mlua::Result<()>, Vec<String>) {
        let mut app = App::new(&eframe::egui::Context::default());
        app.scripts.headless = true;
        let lua = app.scripts.lua().unwrap();
        let surface = Rc::new(RefCell::new(Surface::new(10, 8, 1.0)));
        let picture = Image::from_pixels(2, 1, vec![[255, 0, 0, 255], [0, 0, 255, 255]]);
        let result = lend(&mut app, || {
            lua.globals().set("gc", Context::new(&surface))?;
            lua.globals().set("picture", Picture(picture))?;
            lua.load(source).exec()
        });
        let surface = surface.borrow();
        let letter = |color: &sprite_core::Color| match color {
            [_, _, _, 0] => '.',
            [255, 0, 0, 255] => 'r',
            [0, 0, 255, 255] => 'b',
            [0, 0, 0, 255] => '#',
            // Letters have smooth edges.
            _ => '+',
        };
        (result, surface.pixels().chunks(10).map(|row| row.iter().map(letter).collect()).collect())
    }

    #[test]
    fn rectangles_lines_and_pictures() {
        let (result, rows) = drawn(
            "gc.color = Color(255, 0, 0)
             gc:fillRect(0, 0, 3, 2)
             gc.color = Color{ b=255 }
             gc:strokeRect(Rectangle(4, 0, 5, 4))
             gc:beginPath() gc:moveTo(0, 5) gc:lineTo(4, 5) gc:stroke()
             gc:drawImage(picture, 5, 5)
             gc:drawImage(picture, Rectangle(1, 0, 1, 1), Rectangle(7, 5, 3, 2))
             gc:drawImage(picture, 0, 0, 1, 1, 0, 6, 2, 2)",
        );
        result.unwrap();
        assert_eq!(
            rows,
            ["rrr.bbbbb.", "rrr.b...b.", "....b...b.", "....bbbbb.", "..........", "bbbb.rbbbb", "rr.....bbb", "rr........"]
        );
    }

    #[test]
    fn states_are_kept() {
        let (result, rows) = drawn(
            "gc:save()
             gc:rect(Rectangle(0, 0, 2, 2)) gc:clip()
             gc.color = Color(255, 0, 0) gc.strokeWidth = 3 gc.opacity = 255
             gc:fillRect(0, 0, 10, 1)
             gc:restore() gc:restore()
             assert(gc.strokeWidth == 0 and gc.opacity == 255 and gc.color == Color(0, 0, 0))
             assert(gc.width == 10 and gc.height == 8 and gc.antialias == false and gc.blendMode == 3)
             gc:beginPath():moveTo(4, 0):lineTo(8, 0):lineTo(8, 2):lineTo(4, 2):closePath():fill()
             gc.opacity = 0
             gc:fillRect(0, 4, 10, 4)",
        );
        result.unwrap();
        assert_eq!(rows[..3], ["rr..####..", "....####..", ".........."]);
        assert_eq!(rows[5], "..........");
    }

    #[test]
    fn texts_have_a_size() {
        let (result, rows) = drawn(
            "local a, b = gc:measureText('a'), gc:measureText('aa')
             assert(a.width > 3 and b.width > a.width and a.height > 10 and a.height == b.height)
             assert(gc:measureText('').width == 0 and gc:measureText(nil) == nil)
             gc:fillText('M', 0, -4)",
        );
        result.unwrap();
        assert!(rows.concat().contains(['#', '+']));
    }

    #[test]
    fn nonsense_is_harmless() {
        let (result, _) = drawn(
            "local huge, nan = math.huge, 0 / 0
             gc:lineTo(huge, nan) gc:cubicTo(nan, -huge, 1e300, 5, 6) gc:closePath()
             gc:roundedRect(Rectangle(0, 0, 9, 9), huge) gc:roundedRect(Rectangle(0, 0, 9, 9), 2, nan)
             gc:oval(Rectangle(math.mininteger, 0, math.maxinteger, 4)) gc:rect{ width=-4, height=2 }
             for _, smooth in ipairs{ true, false } do
               gc.antialias = smooth
               gc.strokeWidth = huge gc:stroke() gc:fill()
             end
             gc:clip()
             gc:drawImage(picture, huge, nan) gc:drawImage(picture) gc:drawImage(nil, 1, 2) gc:drawImage(4, 1, 2)
             gc:drawImage(picture, 0, 0, 1, 1, 0, 0, math.maxinteger, 2)
             gc:fillText('x', huge, nan) gc:fillText(string.rep('W\\n', 100000), 0, 0)
             gc.palette = 4 gc.blendMode = -99 gc.opacity = 1e9
             gc:drawThemeRect('no such thing', Rectangle(0, 0, 5, 5)) gc:drawThemeImage('no', 1, 1)
             gc:closePath() gc:beginPath():closePath():stroke():fill()",
        );
        result.unwrap();
    }
}
