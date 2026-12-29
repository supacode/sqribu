//! The global `app` of scripts.

use mlua::{Lua, MetaMethod, MultiValue, UserData, UserDataFields, UserDataMethods, Value};

use super::{
    super::{App, Command},
    brushes::{self, Brush},
    color::Color,
    editor::{EditorRef, Window},
    events::{About, EventsRef},
    host,
    images::ImageRef,
    looks::Theme,
    parts::{CelRef, LayerRef, SpriteRef, error, or_nil},
    pixel_color,
    preferences::Section,
    saving,
    site::Site,
    tips,
    tools::{self, ToolRef},
    values::{List, frame_place, text, thing},
};

/// What `app` is made of. Values that are not from here can be added to it, which
/// is how the prelude does it; they are in the table that comes with it.
pub(super) struct AppObject;

fn site() -> mlua::Result<Site> {
    host::with(|app| Ok(Site::active(app)))
}

/// Makes a cel the active one.
fn go_to(cel: CelRef) -> mlua::Result<()> {
    cel.look(|_, _, _| Ok(()))?;
    cel.sprite.select()?;
    cel.change(|doc, layer, frame| {
        doc.select_layer(layer);
        doc.select_frame(frame);
        Ok(())
    })
}

/// What is drawn with, just as a script has set it if that was the last to do so.
fn ink_color(app: &App, secondary: bool) -> Color {
    let ink = if secondary { app.secondary } else { app.primary };
    let own_index = |color: Color| if let Color::Index(index) = color { Some(index) } else { None };
    if let Some((color, looks)) = app.scripts.inks[usize::from(secondary)]
        && (looks, own_index(color)) == (ink.color, ink.index)
    {
        return color;
    }
    let entry = ink.index.filter(|index| app.document().sprite().palette().get(*index) == Some(&ink.color));
    entry.map_or(Color::Rgb(ink.color), Color::Index)
}

impl UserData for AppObject {
    fn add_fields<F: UserDataFields<Self>>(fields: &mut F) {
        fields.add_meta_field("__name", "App");
        super::app_parts::fields(fields);
        // The longer names are what they were called once.
        for name in ["sprite", "activeSprite"] {
            fields.add_field_method_get(name, |lua, _| or_nil(lua, host::with(|app| Ok(SpriteRef::active(app)))?));
            fields.add_field_method_set(name, |_, _, to: Value| match thing::<SpriteRef>(&to) {
                Some(sprite) => sprite.select(),
                None => host::with(|app| {
                    app.scripts.turned_from = Some(app.project.id());
                    Ok(())
                }),
            });
        }
        for name in ["layer", "activeLayer"] {
            fields.add_field_method_get(name, |lua, _| or_nil(lua, site()?.layer));
            fields.add_field_method_set(name, |_, _, to: Value| {
                let layer = thing::<LayerRef>(&to).ok_or_else(|| error("Layer expected"))?;
                layer.look(|_, _| Ok(()))?;
                layer.sprite.select()?;
                layer.change(|doc, layer| {
                    doc.select_layer(layer);
                    Ok(())
                })
            });
        }
        for name in ["frame", "activeFrame"] {
            fields.add_field_method_get(name, |lua, _| or_nil(lua, site()?.frame));
            fields.add_field_method_set(name, |_, _, to: Value| {
                let place = usize::try_from(frame_place(&to)).ok();
                let Some(sprite) = site()?.sprite else {
                    return Ok(());
                };
                sprite.change(|doc| {
                    if let Some(frame) = place.filter(|frame| *frame < doc.sprite().frames().len()) {
                        doc.select_frame(frame);
                    }
                    Ok(())
                })
            });
        }
        for name in ["cel", "activeCel"] {
            fields.add_field_method_get(name, |lua, _| or_nil(lua, site()?.cel));
            fields.add_field_method_set(name, |_, _, to: Value| go_to(thing::<CelRef>(&to).ok_or_else(|| error("Cel expected"))?));
        }
        for name in ["image", "activeImage"] {
            fields.add_field_method_get(name, |lua, _| or_nil(lua, site()?.cel.map(ImageRef::of_cel)));
            fields.add_field_method_set(name, |_, _, to: Value| {
                let image = thing::<ImageRef>(&to).ok_or_else(|| error("Image expected"))?;
                image.cel().map_or(Ok(()), go_to)
            });
        }
        fields.add_field_method_get("site", |_, _| site());
        // The one that was opened last comes first.
        fields.add_field_method_get("sprites", |_, _| {
            host::with(|app| {
                let all = (0..app.project_count()).map(|place| app.project_at(place));
                let mut sprites: Vec<_> = all.filter(|project| !project.is_unused()).map(|project| SpriteRef(project.id())).collect();
                sprites.sort_by_key(|sprite| std::cmp::Reverse(sprite.0));
                Ok(List(sprites))
            })
        });
        for (name, secondary) in [("fgColor", false), ("bgColor", true)] {
            fields.add_field_method_get(name, move |_, _| host::with(|app| Ok(ink_color(app, secondary))));
            fields.add_field_method_set(name, move |lua, _, to: Value| {
                let color = Color::of(&MultiValue::from_vec(vec![to]), lua)?;
                let (looks, index) = (color.rgba()?, if let Color::Index(index) = color { Some(index) } else { None });
                host::with(|app| {
                    let ink = if secondary { &mut app.secondary } else { &mut app.primary };
                    (ink.color, ink.index) = (looks, index);
                    app.scripts.inks[usize::from(secondary)] = Some((color, looks));
                    Ok(())
                })
            });
        }
        for name in ["tool", "activeTool"] {
            fields.add_field_method_get(name, |_, _| host::with(|app| Ok(ToolRef(app.tool))));
            fields.add_field_method_set(name, |_, _, to: Value| {
                let tool = ToolRef::of(&to);
                host::with(|app| {
                    if let Some(ToolRef(tool)) = tool {
                        (app.tool, app.brushes.taking) = (tool, false);
                    }
                    Ok(())
                })
            });
        }
        for name in ["brush", "activeBrush"] {
            fields.add_field_method_get(name, |_, _| brushes::active());
            fields.add_field_method_set(name, |lua, _, to: Value| {
                let brush = Brush::of(&to, lua)?;
                host::with(|app| {
                    brush.choose(app);
                    Ok(())
                })
            });
        }
        fields.add_field_method_get("editor", |lua, _| or_nil(lua, host::with(|app| Ok(EditorRef::active(app)))?));
        fields.add_field_method_get("window", |lua, _| or_nil(lua, host::with(|app| Ok((!app.scripts.headless).then_some(Window)))?));
        fields.add_field_method_get("events", |_, _| Ok(EventsRef(About::App)));
        fields.add_field_method_get("preferences", |_, _| Ok(Section::ALL));
        fields.add_field_method_get("isUIAvailable", |_, _| host::with(|app| Ok(!app.scripts.headless)));
        fields.add_field_method_get("theme", |_, _| Ok(Theme));
        // Dialogs have the same units as the interface, whatever its scale.
        fields.add_field_method_get("uiScale", |_, _| Ok(1));
    }

    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        methods.add_function("useTool", |lua, options: Value| tools::use_tool(&options, lua));
        methods.add_function("undo", |_, ()| {
            host::with(|app| {
                app.project.doc.undo();
                Ok(())
            })
        });
        methods.add_function("redo", |_, ()| {
            host::with(|app| {
                app.project.doc.redo();
                Ok(())
            })
        });
        methods.add_function("refresh", |_, _: MultiValue| {
            host::with(|app| {
                app.ctx.request_repaint();
                Ok(())
            })
        });
        methods.add_function("tip", |_, values: MultiValue| tips::tip(&values));
        methods.add_function("open", |lua, path: Value| {
            let path = text(&path).ok_or_else(|| error("app.open() needs a file name"))?;
            or_nil(lua, saving::open(&path, false, false)?)
        });
        methods.add_function("exit", |_, ()| {
            host::with(|app| {
                app.scripts.ends = true;
                if !app.scripts.headless {
                    app.command = Some(Command::Quit);
                }
                Ok(())
            })
        });
        // What scripts and the prelude have added themselves.
        methods.add_meta_function(MetaMethod::Index, |lua, (_, name): (Value, Value)| added(lua)?.raw_get::<Value>(name));
        methods.add_meta_function(MetaMethod::NewIndex, |lua, (_, name, value): (Value, Value, Value)| {
            added(lua)?.raw_set(name, value)
        });
    }
}

fn added(lua: &Lua) -> mlua::Result<mlua::Table> {
    const KEY: &str = "sprite app additions";
    if let Value::Table(table) = lua.named_registry_value(KEY)? {
        return Ok(table);
    }
    let table = lua.create_table()?;
    lua.set_named_registry_value(KEY, &table)?;
    Ok(table)
}

pub(super) fn install(lua: &Lua) -> mlua::Result<()> {
    added(lua)?.raw_set("pixelColor", pixel_color::table(lua)?)?;
    lua.globals().set("app", AppObject)
}
