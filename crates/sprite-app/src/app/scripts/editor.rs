//! The view of a sprite and the window for scripts, and points that scripts ask for.

use eframe::egui::{Color32, Context, CursorIcon, Key, Modifiers, Painter, PointerButton, Rect, Ui, vec2};
use mlua::{FromLua, Function, Lua, MetaMethod, UserData, UserDataFields, UserDataMethods, Value};
use sprite_core::{Bounds, Selection};

use super::{
    super::{App, projects::Project, theme},
    events::{About, EventsRef},
    geometry::{Point, whole},
    host,
    parts::{SpriteRef, is_same},
};

/// A point that the user has to click.
pub(super) struct Asked {
    editor: EditorRef,
    title: String,
    /// The pixel that shows as chosen.
    at: Option<(i32, i32)>,
    /// Whether there are lines through it, and whether all else is darker.
    rulers: bool,
    dimmed: bool,
    pressed: bool,
    on_click: Option<Function>,
    on_change: Option<Function>,
    on_cancel: Option<Function>,
}

/// The view of an open sprite.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct EditorRef(SpriteRef);

impl EditorRef {
    /// There is none without a window.
    pub(super) fn active(app: &App) -> Option<Self> {
        SpriteRef::active(app).filter(|_| !app.scripts.headless).map(Self)
    }

    fn with<R>(self, use_it: impl FnOnce(&mut Project, Rect) -> R) -> mlua::Result<R> {
        host::with(|app| {
            let rect = app.canvas_rect;
            let project = app.project_with(self.0.0).ok_or_else(|| mlua::Error::runtime("This editor is gone."))?;
            Ok(use_it(project, rect))
        })
    }

    fn ask(self, options: &Value, lua: &Lua) -> mlua::Result<()> {
        let Value::Table(options) = options else {
            return Err(mlua::Error::runtime("app.askPoint() must be called with a table as its first argument"));
        };
        let function = |name: &str| Ok::<_, mlua::Error>(options.get::<Value>(name)?.as_function().cloned());
        let decorated = |name: &str| match options.get::<Value>("decorate")? {
            Value::Table(decorate) => Ok(decorate.get::<Value>(name)?.as_boolean().unwrap_or(false)),
            _ => Ok::<_, mlua::Error>(false),
        };
        let at = match options.get::<Value>("point")? {
            Value::Nil => None,
            point => Point::from_lua(point, lua).map(|Point { x, y }| Some((x, y)))?,
        };
        let title = match options.get::<Value>("title")? {
            Value::Nil => String::new(),
            title => title.to_string()?,
        };
        let asked = Asked {
            editor: self,
            title,
            at,
            rulers: decorated("rulers")?,
            dimmed: decorated("dimmed")?,
            pressed: false,
            on_click: function("onclick")?,
            on_change: function("onchange")?,
            on_cancel: function("oncancel")?,
        };
        self.with(|_, _| ())?;
        host::with(|app| {
            // The one before does not count as cancelled, as the script knows.
            app.scripts.point = Some(asked);
            app.ctx.request_repaint();
            Ok(())
        })
    }
}

/// Two numbers with fractions: a point, or a table with names or places.
fn position(value: &Value) -> mlua::Result<(f64, f64)> {
    let number = |value: Value| value.as_f64().or_else(|| whole(&value).map(f64::from)).filter(|number| number.is_finite());
    let found = match value {
        Value::Table(table) => {
            let get = |name: &str, place: usize| match table.get::<Value>(name)? {
                Value::Nil => table.get(place).map(number),
                value => Ok::<_, mlua::Error>(number(value)),
            };
            get("x", 1)?.zip(get("y", 2)?)
        }
        Value::UserData(data) => data.borrow::<Point>().ok().map(|at| (at.x.into(), at.y.into())),
        _ => None,
    };
    found.ok_or_else(|| mlua::Error::runtime("a point is expected here"))
}

impl UserData for EditorRef {
    fn add_fields<F: UserDataFields<Self>>(fields: &mut F) {
        fields.add_meta_field("__name", "Editor");
        fields.add_field_method_get("sprite", |_, this| Ok(this.0));
        fields.add_field_method_get("spritePos", |_, this| {
            let pointer = host::with(|app| Ok(app.pointer_place()))?;
            this.with(|project, rect| project.canvas.pixel_at(pointer, rect)).map(|(x, y)| Point { x, y })
        });
        fields.add_field_method_get("mousePos", |_, _| {
            let pointer = host::with(|app| Ok(app.pointer_place()))?;
            Ok(Point { x: pointer.x as i32, y: pointer.y as i32 })
        });
        fields.add_field_method_get("zoom", |_, this| this.with(|project, _| project.canvas.zoom()));
        fields.add_field_method_set("zoom", |_, this, zoom: f64| {
            this.with(|project, rect| {
                let zoom = zoom as f32;
                if zoom.is_finite() && zoom > 0.0 {
                    project.canvas.zoom_by(zoom / project.canvas.zoom(), rect, rect.center());
                }
            })
        });
        fields.add_field_method_get("scroll", |lua, this| {
            let (x, y) = this.with(|project, rect| project.canvas.position_at(rect.center(), rect))?;
            lua.create_table_from([("x", x), ("y", y)])
        });
        fields.add_field_method_set("scroll", |_, this, to: Value| {
            let to = position(&to)?;
            this.with(|project, rect| {
                // Not so far that numbers get too rough.
                let to = (to.0.clamp(-1e5, 1e5), to.1.clamp(-1e5, 1e5));
                let there = project.canvas.screen_position(to, rect);
                project.canvas.pan_by(rect.center() - there);
            })
        });
    }

    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        super::lenient(methods);
        methods.add_method("askPoint", |lua, this, options: Value| this.ask(&options, lua));
        methods.add_method("cancel", |_, this, ()| {
            host::with(|app| {
                app.scripts.point.take_if(|asked| asked.editor == *this);
                app.ctx.request_repaint();
                Ok(())
            })
        });
        methods.add_meta_method(MetaMethod::Eq, |_, this, other: Value| Ok(is_same(this, &other)));
    }
}

/// `app.window`.
pub(super) struct Window;

impl UserData for Window {
    fn add_fields<F: UserDataFields<Self>>(fields: &mut F) {
        fields.add_meta_field("__name", "Window");
        fields.add_field_method_get("events", |_, _| Ok(EventsRef(About::Window)));
        fields.add_field_method_get("width", |_, _| host::with(|app| Ok(app.ctx.content_rect().width().round() as i32)));
        fields.add_field_method_get("height", |_, _| host::with(|app| Ok(app.ctx.content_rect().height().round() as i32)));
    }

    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        super::lenient(methods);
        methods.add_meta_method(MetaMethod::Eq, |_, _, other: Value| Ok(other.as_userdata().is_some_and(|data| data.is::<Self>())));
    }
}

impl App {
    /// Where the pointer is, or was last.
    fn pointer_place(&self) -> eframe::egui::Pos2 {
        self.ctx.input(|i| i.pointer.latest_pos()).unwrap_or_default()
    }

    /// Whether the next click on the canvas is for a script.
    pub(in crate::app) fn asks_for_point(&mut self) -> bool {
        let editor = self.scripts.point.as_ref().map(|asked| asked.editor.0.0);
        if editor.is_some_and(|id| self.project_with(id).is_none()) {
            self.scripts.point = None;
        }
        editor == Some(self.project.id()) && self.scripts.point.is_some()
    }

    /// What the bar says meanwhile.
    pub(in crate::app) fn point_hint(&self) -> Option<String> {
        let asked = self.scripts.point.as_ref().filter(|asked| asked.editor.0.0 == self.project.id())?;
        let title = if asked.title.is_empty() { t!("scripts.editor.click_a_point") } else { &asked.title };
        let end = if title.ends_with(['.', '?', '!', ':']) { "" } else { "." };
        Some(t!("scripts.editor.title_end_esc_cancels", title = title, end = end))
    }

    fn tell_point(&mut self, function: Option<Function>, at: Option<(i32, i32)>) {
        let Some(function) = function else {
            return;
        };
        let lua = function.weak_lua().upgrade();
        let event = lua.create_table().and_then(|event| {
            if let Some((x, y)) = at {
                event.set("point", Point { x, y })?;
            }
            Ok(event)
        });
        match event {
            Ok(event) => self.run_function("Script", function, event),
            Err(error) => self.script_failed(&error),
        }
    }

    pub(in crate::app) fn cancel_point(&mut self, ctx: &Context) {
        if self.asks_for_point() && ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
            let asked = self.scripts.point.take();
            self.tell_point(asked.and_then(|asked| asked.on_cancel), None);
        }
    }

    /// Follows the pointer for a script. The view can still be moved.
    pub(in crate::app) fn ask_for_point(&mut self, ui: &Ui, may_start: bool) {
        let views = ui.input(|i| i.key_down(Key::Space) || i.pointer.button_down(PointerButton::Middle));
        if views || self.drag.is_some() {
            return self.drag_canvas(ui, may_start);
        }
        let (pos, pressed, released) = ui.input(|i| (i.pointer.interact_pos(), i.pointer.primary_pressed(), i.pointer.primary_released()));
        let at = pos.map(|pos| self.project.canvas.pixel_at(pos, self.canvas_rect));
        let Some(asked) = &mut self.scripts.point else {
            return;
        };
        asked.pressed |= pressed && may_start;
        let at = at.filter(|_| may_start || asked.pressed);
        let changes = at.is_some() && asked.at != at;
        asked.at = at.or(asked.at);
        let (chosen, on_change) = (asked.at, asked.on_change.clone().filter(|_| changes));
        let clicked = released && asked.pressed;
        self.tell_point(on_change, chosen);
        if clicked {
            let asked = self.scripts.point.take();
            self.tell_point(asked.and_then(|asked| asked.on_click), chosen);
            ui.ctx().request_repaint();
        }
    }

    pub(in crate::app) fn paint_point(&self, ui: &Ui, painter: &Painter, hovered: bool) {
        let Some(asked) = self.scripts.point.as_ref().filter(|asked| asked.editor.0.0 == self.project.id()) else {
            return;
        };
        if hovered {
            ui.set_cursor_icon(CursorIcon::Crosshair);
        }
        let Some((x, y)) = asked.at else {
            return;
        };
        let bounds = Bounds { x, y, width: 1, height: 1 };
        let (pixel, view) = (self.project.canvas.screen_rect(bounds, self.canvas_rect), self.canvas_rect);
        let (columns, rows) = (pixel.x_range(), pixel.y_range());
        if asked.dimmed {
            let parts = [
                Rect::from_x_y_ranges(view.x_range(), view.top()..=rows.min),
                Rect::from_x_y_ranges(view.x_range(), rows.max..=view.bottom()),
                Rect::from_x_y_ranges(view.left()..=columns.min, rows),
                Rect::from_x_y_ranges(columns.max..=view.right(), rows),
            ];
            for part in parts.into_iter().filter(|part| part.is_positive()) {
                painter.rect_filled(part, 0.0, Color32::from_black_alpha(110));
            }
        }
        if asked.rulers {
            for x in [columns.min, columns.max] {
                painter.rect_filled(Rect::from_min_size(eframe::egui::pos2(x.floor(), view.top()), vec2(1.0, view.height())), 0.0, theme::colors().accent);
            }
            for y in [rows.min, rows.max] {
                painter.rect_filled(Rect::from_min_size(eframe::egui::pos2(view.left(), y.floor()), vec2(view.width(), 1.0)), 0.0, theme::colors().accent);
            }
        }
        let lines = Selection::rect(bounds).map_or_else(Vec::new, |pixel| pixel.outline());
        self.project.canvas.paint_brush(painter, view, &lines, None);
    }
}

#[cfg(test)]
mod tests {
    use eframe::egui::{Context, pos2};

    use super::{super::tests::{ran, run}, *};

    #[test]
    fn editors_show_a_part_of_the_sprite() {
        assert_eq!(ran("print(app.editor, app.window)").1, "nil\tnil");
        let mut app = App::new(&Context::default());
        app.project.doc.add_layer();
        app.canvas_rect = Rect::from_min_size(pos2(100.0, 50.0), vec2(400.0, 400.0));
        let text = run(
            &mut app,
            "local e = app.editor
             e.zoom = 4
             e.scroll = Point(8, 4)
             print(e.sprite == app.sprite, e == app.editor, e.zoom, e.scroll.x, e.scroll.y)
             e.scroll = { 5.5, 6 }
             print(e.scroll.x, e.scroll.y, e.spritePos, e.mousePos)
             e.zoom = 0/0
             e.zoom = -1
             e.zoom = 1e30
             print(e.zoom < 1000, app.window == app.window, app.window.width > 0)
             print(pcall(e.askPoint, e, 3))
             print(pcall(function() e.scroll = 0/0 end))",
        );
        let lines: Vec<_> = text.lines().collect();
        assert_eq!(lines[0], "true\ttrue\t4.0\t8.0\t4.0");
        // The pointer is in the corner of the window. Views are at whole points.
        assert_eq!(lines[1], "5.5\t6.0\tPoint{ x=-70, y=-57 }\tPoint{ x=0, y=0 }");
        assert_eq!(lines[2], "true\ttrue\ttrue");
        assert_eq!(lines[3], "false\ttest:11: app.askPoint() must be called with a table as its first argument");
        assert!(lines[4].ends_with("a point is expected here"));
    }

    #[test]
    fn asking_ends_with_the_sprite_or_when_scripts_say_so() {
        let mut app = App::new(&Context::default());
        app.project.doc.add_layer();
        run(&mut app, "app.editor:askPoint{ title='Where?', onclick=print }");
        assert!(app.asks_for_point());
        assert_eq!(app.point_hint().unwrap(), "Where? Esc cancels");
        run(&mut app, "app.editor:cancel()");
        assert!(!app.asks_for_point());
        run(&mut app, "kept = app.editor kept:askPoint{}");
        app.close_project();
        assert!(!app.asks_for_point() && app.scripts.point.is_none());
        assert_eq!(run(&mut app, "print(kept.zoom)"), "! test:1: This editor is gone.");
    }
}
