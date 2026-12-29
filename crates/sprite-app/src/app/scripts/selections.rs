//! Selections for scripts: that of a sprite, or some on their own.

use mlua::{AnyUserData, Lua, MetaMethod, MultiValue, UserData, UserDataFields, UserDataMethods, Value};
use sprite_core::{Bounds, Combine, Selection};

use super::{
    geometry::{Point, Rectangle},
    parts::SpriteRef,
};

/// How far away from the corner of a sprite, and how large selections can be.
/// Sprites are smaller than that.
const FURTHEST: i32 = 1 << 20;
const MOST_PIXELS: i64 = 1 << 26;

#[derive(Clone)]
pub(super) enum Pixels {
    Own(Option<Selection>),
    Of(SpriteRef),
}

fn checked(bounds: Bounds) -> mlua::Result<Bounds> {
    let is_near = |at: i32, size: i32| (-FURTHEST..=FURTHEST).contains(&at) && size <= 2 * FURTHEST;
    let is_small = i64::from(bounds.width) * i64::from(bounds.height) <= MOST_PIXELS;
    if bounds.is_empty() || (is_near(bounds.x, bounds.width) && is_near(bounds.y, bounds.height) && is_small) {
        return Ok(bounds);
    }
    Err(mlua::Error::runtime("This is too large or too far away for a selection."))
}

fn rectangle(bounds: Bounds) -> mlua::Result<Option<Selection>> {
    Ok(Selection::rect(checked(bounds)?))
}

/// The rectangle around both, as long as that is not too large.
fn check_both(a: Option<&Selection>, b: Option<&Selection>) -> mlua::Result<()> {
    if let (Some(a), Some(b)) = (a, b) {
        let (a, b) = (a.bounds(), b.bounds());
        let (x, y) = (a.x.min(b.x), a.y.min(b.y));
        let (right, bottom) = ((a.x + a.width).max(b.x + b.width), (a.y + a.height).max(b.y + b.height));
        checked(Bounds { x, y, width: right - x, height: bottom - y })?;
    }
    Ok(())
}

impl Pixels {
    fn read(&self) -> mlua::Result<Option<Selection>> {
        match self {
            Self::Own(selection) => Ok(selection.clone()),
            Self::Of(sprite) => sprite.doc(|doc| Ok(doc.selection().map(|selection| (**selection).clone()))),
        }
    }

    fn set(&mut self, new: Option<Selection>) -> mlua::Result<()> {
        match self {
            Self::Own(selection) => *selection = new,
            Self::Of(sprite) => sprite.change(|doc| {
                doc.select(new);
                Ok(())
            })?,
        }
        Ok(())
    }

    fn bounds(&self) -> mlua::Result<Bounds> {
        let bounds = |selection: Option<&Selection>| selection.map_or(Bounds::default(), Selection::bounds);
        match self {
            Self::Own(selection) => Ok(bounds(selection.as_ref())),
            Self::Of(sprite) => sprite.doc(|doc| Ok(bounds(doc.selection().map(|selection| &**selection)))),
        }
    }
}

/// The selection that something in Lua is, if it is one.
pub(super) fn given(value: Option<&Value>) -> mlua::Result<Option<Option<Selection>>> {
    let pixels = value.and_then(Value::as_userdata).and_then(|data| data.borrow::<Pixels>().ok().map(|pixels| pixels.clone()));
    pixels.map(|pixels| pixels.read()).transpose()
}

/// Combines what is selected with another selection, or with a rectangle.
fn combine(lua: &Lua, this: &AnyUserData, other: &MultiValue, how: Combine) -> mlua::Result<()> {
    // It may be the same one, so nothing can be borrowed here for long.
    let new = match given(other.front())? {
        Some(other) => other,
        None => rectangle(Rectangle::of(other, lua)?.0)?,
    };
    let old = this.borrow::<Pixels>()?.read()?;
    if how == Combine::Add {
        check_both(old.as_ref(), new.as_ref())?;
    }
    this.borrow_mut::<Pixels>()?.set(Selection::combine(old.as_ref(), new, how))
}

impl UserData for Pixels {
    fn add_fields<F: UserDataFields<Self>>(fields: &mut F) {
        fields.add_meta_field("__name", "Selection");
        fields.add_field_method_get("bounds", |_, this| Ok(Rectangle(this.bounds()?)));
        fields.add_field_method_get("isEmpty", |_, this| Ok(this.bounds()?.is_empty()));
        fields.add_field_method_get("origin", |_, this| {
            let Bounds { x, y, .. } = this.bounds()?;
            Ok(Point { x, y })
        });
        fields.add_field_method_set("origin", |_, this, to: Point| {
            let Some(selection) = this.read()? else {
                return Ok(());
            };
            checked(Bounds { x: to.x, y: to.y, ..selection.bounds() })?;
            this.set(Some(selection.at((to.x, to.y))))
        });
    }

    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        super::lenient(methods);
        for (name, how) in [
            ("select", Combine::Replace),
            ("add", Combine::Add),
            ("subtract", Combine::Subtract),
            ("intersect", Combine::Intersect),
        ] {
            methods.add_function(name, move |lua, (this, other): (AnyUserData, MultiValue)| combine(lua, &this, &other, how));
        }
        methods.add_method_mut("deselect", |_, this, ()| this.set(None));
        // On its own, there is nothing to say what all of it is but its bounds.
        methods.add_method_mut("selectAll", |_, this, ()| {
            let all = match this {
                Self::Own(_) => this.bounds()?,
                Self::Of(sprite) => sprite.doc(|doc| {
                    let (width, height) = (doc.sprite().width() as i32, doc.sprite().height() as i32);
                    Ok(Bounds { x: 0, y: 0, width, height })
                })?,
            };
            this.set(Selection::rect(all))
        });
        methods.add_method("contains", |lua, this, at: MultiValue| {
            let Point { x, y } = Point::of(&at, lua)?;
            let contains = |selection: Option<&Selection>| selection.is_some_and(|selection| selection.contains(x, y));
            match this {
                Self::Own(selection) => Ok(contains(selection.as_ref())),
                Self::Of(sprite) => sprite.doc(|doc| Ok(contains(doc.selection().map(|selection| &**selection)))),
            }
        });
        methods.add_meta_method(MetaMethod::Eq, |_, this, other: Value| {
            Ok(given(Some(&other))?.is_some_and(|other| this.read().is_ok_and(|this| this == other)))
        });
    }
}

pub(super) fn sprite_fields<F: UserDataFields<SpriteRef>>(fields: &mut F) {
    fields.add_field_method_get("selection", |_, this| {
        this.doc(|_| Ok(()))?;
        Ok(Pixels::Of(*this))
    });
    fields.add_field_method_set("selection", |_, this, value: Value| {
        let new = given(Some(&value))?.ok_or_else(|| mlua::Error::runtime("A selection is needed here."))?;
        Pixels::Of(*this).set(new)
    });
}

pub(super) fn install(lua: &Lua) -> mlua::Result<()> {
    lua.globals().set("Selection", lua.create_function(|lua, bounds: MultiValue| {
        Ok(Pixels::Own(rectangle(Rectangle::of(&bounds, lua)?.0)?))
    })?)
}

#[cfg(test)]
mod tests {
    use super::super::tests::{ran, run, with_frames};

    #[test]
    fn selections_on_their_own() {
        let script = "local a = Selection()
            print(a.isEmpty, a.bounds, a == Selection(), a:contains(0, 0))
            a:select(1, 2, 3, 4) print(a.isEmpty, a.bounds, a:contains(Point(3, 5)), a:contains(4, 6))
            a:subtract(1, 2, 3, 1) a:add(Rectangle(9, 9, 1, 1)) print(a.bounds, a:contains(1, 2), a:contains(9, 9), a:contains(8, 8))
            local b = Selection(1, 3, 2, 2) b:intersect(a) print(b.bounds, a == b)
            b.origin = Point(5, 6) print(b.bounds, b.origin)
            a:subtract(a) print(a.isEmpty) a:add(b) print(a == b) a:selectAll() a:deselect() print(a.isEmpty, a.other)";
        assert_eq!(
            ran(script).1,
            "true\tRectangle{ x=0, y=0, width=0, height=0 }\ttrue\tfalse\n\
             false\tRectangle{ x=1, y=2, width=3, height=4 }\ttrue\tfalse\n\
             Rectangle{ x=1, y=3, width=9, height=7 }\tfalse\ttrue\tfalse\n\
             Rectangle{ x=1, y=3, width=2, height=2 }\tfalse\n\
             Rectangle{ x=5, y=6, width=2, height=2 }\tPoint{ x=5, y=6 }\ntrue\ntrue\ntrue\tnil"
        );
        for script in [
            "Selection(0, 0, 1 << 40, 1 << 40)",
            "Selection(math.huge, 0, 5, 5)",
            "Selection(math.mininteger, 0, math.maxinteger, 1)",
            "local a = Selection(-1000000, -1000000, 1, 1) a:add(1000000, 1000000, 1, 1)",
            "local a = Selection(0, 0, 1, 1) a.origin = Point(1 << 40, 0)",
        ] {
            assert!(ran(script).1.contains("too large or too far away"), "{script}: {}", ran(script).1);
        }
    }

    #[test]
    fn the_selection_of_a_sprite() {
        let mut app = with_frames(1);
        let text = run(&mut app, "local s = app.sprite local sel = s.selection
            print(sel.isEmpty) sel:selectAll() print(sel.bounds.width == s.width, sel.bounds.height == s.height)
            sel:select{ x=2, y=3, width=4, height=5 } sel.origin = { 1, 1 } print(s.selection.bounds)
            app.undo() print(sel.origin) app.undo() app.undo() print(sel.isEmpty)
            s.selection = Selection(5, 5, 2, 2) print(sel.bounds, sel == Selection(5, 5, 2, 2), sel == s.selection)
            sel:add(sel) sel:deselect() print(sel.isEmpty, pcall(function() s.selection = 4 end))");
        assert_eq!(
            text,
            "true\ntrue\ttrue\nRectangle{ x=1, y=1, width=4, height=5 }\nPoint{ x=2, y=3 }\ntrue\n\
             Rectangle{ x=5, y=5, width=2, height=2 }\ttrue\ttrue\ntrue\tfalse\ttest:6: A selection is needed here."
        );
    }
}
