//! `app.clipboard`. The system says what is on the clipboard only a moment after it
//! was asked, so scripts wait for that.
//!
//! Without a window there is a clipboard that only scripts know about.

use std::sync::Arc;

use eframe::egui::{ColorImage, Context, Event, ViewportCommand};
use mlua::{IntoLuaMulti, Lua, MultiValue, Table, Value};
use sprite_core::{Clip, Color, ColorNames, Image, Selection};

use super::{
    App, Request, Run, Scripts,
    super::select::is_same,
    access::{self, COPY, Need, PASTE, guard},
    host,
    image_spec::ImageSpec,
    images::ImageRef,
    palettes::Palette,
    parts::error,
    picture::Picture,
    selections::{self, Pixels},
    tilesets::TilesetRef,
    values::thing,
};
use crate::platform::IS_WEB;

/// How many frames the system gets to answer. It says nothing if there is nothing.
/// Browsers may have to ask the user first, but always say something in the end.
const PATIENCE: u32 = if IS_WEB { u32::MAX } else { 5 };

/// A picture with all that belongs to it.
#[derive(Clone)]
struct Held {
    /// What the app pastes.
    clip: Clip,
    picture: Picture,
    selection: Option<Option<Selection>>,
    colors: (Vec<Color>, ColorNames),
    tileset: Option<TilesetRef>,
}

/// What there is on the clipboard.
#[derive(Clone, Default)]
enum Content {
    #[default]
    Nothing,
    Text(String),
    Image(Arc<ColorImage>),
    Held(Box<Held>),
}

#[derive(Default)]
pub(super) struct Clipboard {
    /// What a script has copied last, which the system knows only the looks of.
    held: Content,
    /// What the system has said, and for which Lua. It waits here while the user is
    /// asked whether the script may see it.
    said: Option<(u64, Content)>,
    /// Those that wait for the system, and for how many frames.
    waiting: Vec<(Run, u32)>,
}

impl Clipboard {
    pub(super) fn wait(&mut self, run: Run) {
        self.waiting.push((run, 0));
    }

    /// Nobody will come for it.
    pub(super) fn forget_said(&mut self) {
        self.said = None;
    }
}

impl Scripts {
    /// Something else was copied.
    pub(in crate::app) fn forget_copied(&mut self) {
        self.clipboard.held = Content::Nothing;
    }

    #[cfg(test)]
    pub(super) fn waits_for_clipboard(&self) -> bool {
        !self.clipboard.waiting.is_empty()
    }
}

/// What the app itself has copied.
fn copied_here(clip: &Clip) -> Content {
    let sprite = clip.to_sprite();
    Content::Held(Box::new(Held {
        picture: Picture::of_frame(&sprite, 0),
        selection: Some(Some(clip.selection().clone())),
        colors: (sprite.palette().to_vec(), sprite.color_names_of(0).clone()),
        tileset: None,
        clip: clip.clone(),
    }))
}

impl App {
    /// Asks the system for what is on the clipboard, and goes on with the scripts
    /// that wait for that. Nothing else is to take it for something to paste.
    pub(super) fn follow_script_clipboard(&mut self, ctx: &Context) {
        if self.scripts.clipboard.waiting.is_empty() {
            return;
        }
        ctx.request_repaint();
        let mut said = None;
        if self.scripts.clipboard.waiting.iter().any(|(_, frames)| *frames > 0) {
            ctx.input_mut(|i| {
                i.events.retain(|event| {
                    match event {
                        Event::Paste(text) => said = Some(Content::Text(text.clone())),
                        Event::PasteImage(image) => said = Some(Content::Image(Arc::clone(image))),
                        _ => return true,
                    }
                    false
                });
            });
        }
        let mut asks = false;
        for (run, frames) in std::mem::take(&mut self.scripts.clipboard.waiting) {
            if frames == 0 {
                asks = true;
            } else if said.is_some() || frames > PATIENCE {
                let owner = access::number_of(&run.lua());
                self.scripts.clipboard.said = Some((owner, said.clone().unwrap_or_default()));
                self.scripts.queue_first(run);
                continue;
            }
            self.scripts.clipboard.waiting.push((run, frames + 1));
        }
        if asks {
            ctx.send_viewport_cmd(ViewportCommand::RequestPaste);
        }
    }

    /// What a picture on the clipboard is made of, if it was copied here.
    fn known_picture(&self, image: &ColorImage) -> Content {
        let is_it = |clip: &Clip| is_same(&clip.image_in_srgb(), image);
        if let Content::Held(held) = &self.scripts.clipboard.held
            && is_it(&held.clip)
        {
            return self.scripts.clipboard.held.clone();
        }
        if let Some(clip) = self.clip.as_ref().filter(|clip| is_it(clip)) {
            return copied_here(clip);
        }
        let [width, height] = image.resolution();
        let (Ok(wide), Ok(high), true) = (u32::try_from(width), u32::try_from(height), width > 0 && height > 0) else {
            return Content::Nothing;
        };
        let pixels = image.pixels().iter().map(|pixel| pixel.to_srgba_unmultiplied()).collect();
        let clip = Clip::from_image(Image::from_pixels(wide, high, pixels));
        let spec = ImageSpec { profile: sprite_core::ColorProfile::Srgb, ..ImageSpec::default() };
        let picture = Picture::of_image(clip.image(), spec);
        let sprite = self.document().sprite();
        let colors = (sprite.palette().to_vec(), sprite.color_names_of(0).clone());
        Content::Held(Box::new(Held { clip, picture, selection: None, colors, tileset: None }))
    }

    /// The clipboard of an app without a window, which commands copy to as well.
    fn own_clipboard(&self) -> Content {
        match (&self.scripts.clipboard.held, &self.clip) {
            (Content::Nothing, Some(clip)) => copied_here(clip),
            (held, _) => held.clone(),
        }
    }

    fn put_on_clipboard(&mut self, content: Content) {
        // Commands paste that without asking the system for it.
        self.scripts.copied = matches!(content, Content::Held(_));
        match &content {
            Content::Held(held) => self.keep_clip(held.clip.clone()),
            _ if self.scripts.headless => self.clip = None,
            Content::Text(text) => self.ctx.copy_text(text.clone()),
            _ => self.ctx.copy_text(String::new()),
        }
        self.scripts.clipboard.held = content;
    }
}

/// Reads a part of `app.clipboard`. Whether there is something is no secret, but what
/// it is has to be allowed.
fn see(lua: &Lua, name: &str) -> mlua::Result<MultiValue> {
    if !matches!(name, "hasText" | "hasImage" | "text" | "image" | "content") {
        return Value::Nil.into_lua_multi(lua);
    }
    let owner = access::number_of(lua);
    let content = host::with(|app| {
        if app.scripts.headless {
            return Ok(Some(app.own_clipboard()));
        }
        let said = app.scripts.clipboard.said.as_ref().filter(|(number, _)| *number == owner);
        Ok(said.map(|(_, content)| match content {
            Content::Image(image) => app.known_picture(image),
            content => content.clone(),
        }))
    })?;
    let Some(content) = content else {
        access::can_wait(lua)?;
        return lua.create_userdata(Request::Clipboard)?.into_lua_multi(lua);
    };
    let used_up = || {
        host::with(|app| {
            app.scripts.clipboard.forget_said();
            Ok(())
        })
    };
    let is = match name {
        "hasText" => matches!(content, Content::Text(_)),
        "hasImage" => matches!(content, Content::Held(_)),
        _ => {
            return guard(lua, Need::clipboard(PASTE), || {
                used_up()?;
                given(lua, name, content)
            });
        }
    };
    used_up()?;
    is.into_lua_multi(lua)
}

/// What scripts get of it.
fn given(lua: &Lua, name: &str, content: Content) -> mlua::Result<Value> {
    use mlua::IntoLua;
    let whole = name == "content";
    let table = lua.create_table()?;
    match content {
        Content::Text(text) if whole => table.set("text", text)?,
        Content::Text(text) if name == "text" => return text.into_lua(lua),
        Content::Held(held) if whole => {
            table.set("image", ImageRef::own(held.picture))?;
            if let Some(selection) = held.selection {
                table.set("selection", Pixels::Own(selection))?;
            }
            table.set("palette", Palette::Own(held.colors.0, held.colors.1))?;
            // It may be gone meanwhile.
            if let Some(tileset) = held.tileset.filter(|tileset| tileset.doc(|_, _| Ok(())).is_ok()) {
                table.set("tileset", tileset)?;
            }
        }
        Content::Held(held) if name == "image" => return ImageRef::own(held.picture).into_lua(lua),
        _ => {}
    }
    if whole { table.into_lua(lua) } else { Ok(Value::Nil) }
}

fn held(image: &ImageRef, selection: Option<Option<Selection>>, palette: Option<Palette>, tileset: Option<TilesetRef>) -> mlua::Result<Content> {
    let picture = image.read()?;
    let colors = match palette {
        Some(palette) => palette.colors()?,
        None => (image.palette()?, ColorNames::default()),
    };
    let sprite = picture.sprite(&colors.0)?;
    let mut clip = Clip::from_pixels(&sprite, picture.image(false)?);
    if let Some(Some(selection)) = &selection {
        clip = clip.placed_at(selection);
    }
    Ok(Content::Held(Box::new(Held { clip, picture, selection, colors, tileset })))
}

fn text_in(value: &Value) -> Option<String> {
    let text = match value {
        Value::String(text) => text.to_string_lossy(),
        Value::Integer(_) | Value::Number(_) => value.to_string().ok()?,
        _ => return None,
    };
    Some(text).filter(|text| !text.is_empty())
}

/// What a script wants to put there with `content`.
fn wanted(value: &Value) -> mlua::Result<Content> {
    let table = value.as_table().ok_or_else(|| error("clipboard content must be a table"))?;
    let part = |name: &str| table.get::<Value>(name).map(|value| Some(value).filter(|value| !value.is_nil()));
    let image = part("image")?.map(|value| thing::<ImageRef>(&value).ok_or_else(|| error("invalid image provided"))).transpose()?;
    let selection = part("selection")?;
    let selection = selection.map(|value| selections::given(Some(&value))?.ok_or_else(|| error("invalid selection provided"))).transpose()?;
    let palette = part("palette")?.map(|value| Palette::given(&value).map_err(|_| error("invalid palette provided"))).transpose()?;
    let tileset = part("tileset")?.map(|value| thing::<TilesetRef>(&value).ok_or_else(|| error("invalid tileset provided"))).transpose()?;
    let text = part("text")?.map(|value| text_in(&value).ok_or_else(|| error("invalid text provided"))).transpose()?;
    match (image, text) {
        (Some(_), Some(_)) => Err(error("can't set both image and text at the same time")),
        (Some(image), None) => held(&image, selection, palette, tileset),
        (None, Some(text)) => Ok(Content::Text(text)),
        (None, None) => Ok(Content::Nothing),
    }
}

/// Changes what is on the clipboard.
fn change(lua: &Lua, (name, value): (String, Value)) -> mlua::Result<MultiValue> {
    let content = match name.as_str() {
        "clear" => Content::Nothing,
        "text" => text_in(&value).map_or(Content::Nothing, Content::Text),
        "image" => held(&thing::<ImageRef>(&value).ok_or_else(|| error("invalid image"))?, None, None, None)?,
        "content" => wanted(&value)?,
        _ => return Err(error(format!("The clipboard has no field {name} that can be set."))),
    };
    guard(lua, Need::clipboard(COPY), || {
        host::with(|app| {
            app.put_on_clipboard(content);
            Ok(())
        })
    })
}

pub(super) fn install(lua: &Lua, host: &Table) -> mlua::Result<()> {
    host.set("see_clipboard", lua.create_function(|lua, name: Value| see(lua, &text_in(&name).unwrap_or_default()))?)?;
    host.set("change_clipboard", lua.create_function(change)?)
}

#[cfg(test)]
mod tests;
