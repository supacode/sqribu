//! The settings of the app for scripts, by the names that they know: in sections for
//! the whole app, for each tool and for each sprite.
//!
//! What the app has no setting for only keeps what a script puts there, until the
//! app ends.

use std::{collections::HashMap, ops::RangeInclusive, path::PathBuf};

use mlua::{FromLua, IntoLua, Lua, MetaMethod, UserData, UserDataFields, UserDataMethods, Value};
use sqb_core::{Bounds, Combine, FillOptions, Grid, PickSource, Picking, Symmetry, Tiled, TilesetMode};

use super::{
    super::{App, Ink, Tool, dynamics::Sensor, freehand::Freehand, inks::Kind, moving::MoveTarget, new_sprite, onion::MAX_FRAMES, projects::Project, settings::Series},
    brushes, commands,
    color::Color,
    geometry::Rectangle,
    host,
    parts::SpriteRef,
    tools::ToolRef,
};

/// What settings are about.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum About {
    App,
    Tool(Tool),
    /// What sprites have as long as nobody has changed it for one of them.
    AnySprite,
    Sprite(u64),
}

/// The value of a setting.
#[derive(Clone, Debug, PartialEq)]
enum Held {
    Nothing,
    Flag(bool),
    Number(f64),
    Color(Ink),
    Bounds(Bounds),
    Other(Value),
}

/// What a script has set, and what the app made of it, if it has that setting.
/// Many are rougher there.
type Kept = (Held, Option<Held>);

/// What is known about a file, for when it is opened again.
struct Remembered {
    symmetry: Symmetry,
    paused: Option<i32>,
    tiled: Tiled,
    kept: Vec<(String, Kept)>,
}

#[derive(Default)]
pub(super) struct Preferences {
    kept: HashMap<(About, String), Kept>,
    /// Whether symmetry is allowed, even if no sprite has any.
    symmetric: bool,
    /// The lines of symmetry of sprites while it is not.
    paused: HashMap<u64, i32>,
    files: HashMap<PathBuf, Remembered>,
    /// How the magic wand fills. The app itself only has some of it.
    pub(super) wand: FillOptions,
}

impl Preferences {
    /// Whether the grid stops what a tool fills even if nobody sees it.
    pub(super) fn always_stops(&self, tool: Tool) -> bool {
        let kept = self.kept.get(&(About::Tool(tool), "floodfill.stop_at_grid".into()));
        matches!(kept, Some((Held::Number(ALWAYS), _)))
    }
}

const ALWAYS: f64 = 2.0;

fn wrong(text: impl Into<String>) -> mlua::Error {
    mlua::Error::runtime(text.into())
}

impl Held {
    fn of(value: Value, lua: &Lua) -> mlua::Result<Self> {
        Ok(match value {
            Value::Nil => Self::Nothing,
            Value::Boolean(flag) => Self::Flag(flag),
            Value::Integer(number) => Self::Number(number as f64),
            Value::Number(number) => Self::Number(number),
            Value::UserData(ref data) if data.is::<Rectangle>() => Self::Bounds(data.borrow::<Rectangle>()?.0),
            Value::UserData(ref data) if data.is::<Color>() => Self::Color(commands::ink(Color::from_lua(value, lua)?)?),
            other => Self::Other(other),
        })
    }
}

impl IntoLua for Held {
    fn into_lua(self, lua: &Lua) -> mlua::Result<Value> {
        match self {
            Self::Nothing => Ok(Value::Nil),
            Self::Flag(flag) => flag.into_lua(lua),
            Self::Number(number) if number.fract() == 0.0 && number.abs() < 1e15 => (number as i64).into_lua(lua),
            Self::Number(number) => number.into_lua(lua),
            Self::Color(Ink { index: Some(index), .. }) => Color::Index(index).into_lua(lua),
            Self::Color(ink) => Color::Rgb(ink.color).into_lua(lua),
            Self::Bounds(bounds) => Rectangle(bounds).into_lua(lua),
            Self::Other(value) => Ok(value),
        }
    }
}

/// A setting that is about to be read, or to be changed first.
struct Slot<'a> {
    new: Option<&'a Held>,
}

type Found = mlua::Result<Option<Held>>;

impl Slot<'_> {
    /// The number to set, within what is possible.
    fn new_number(&self, range: RangeInclusive<f64>) -> mlua::Result<Option<f64>> {
        match self.new {
            None => Ok(None),
            Some(Held::Number(number)) if !number.is_nan() => Ok(Some(number.clamp(*range.start(), *range.end()))),
            Some(_) => Err(wrong("a number is expected here")),
        }
    }

    fn flag(&self, at: &mut bool) -> Found {
        match self.new {
            None => {}
            Some(Held::Flag(new)) => *at = *new,
            Some(_) => return Err(wrong("true or false is expected here")),
        }
        Ok(Some(Held::Flag(*at)))
    }

    /// A flag that is a number for scripts.
    fn switch(&self, at: &mut bool) -> Found {
        match self.new {
            Some(Held::Flag(_)) => drop(self.flag(at)?),
            _ => *at = self.new_number(0.0..=9.0)?.map_or(*at, |new| new >= 1.0),
        }
        Ok(Some(Held::Number(f64::from(u8::from(*at)))))
    }

    fn number<T: Copy + TryFrom<i64> + TryInto<i64>>(&self, at: &mut T, range: RangeInclusive<i32>) -> Found {
        if let Some(new) = self.new_number(f64::from(*range.start())..=f64::from(*range.end()))? {
            *at = T::try_from(new.round() as i64).unwrap_or(*at);
        }
        let number: i64 = (*at).try_into().unwrap_or_default();
        Ok(Some(Held::Number(number as f64)))
    }

    /// Scripts have up to 255 where the app has percents.
    fn percent(&self, at: &mut u8) -> Found {
        if let Some(new) = self.new_number(0.0..=255.0)? {
            *at = (new * 100.0 / 255.0).round() as u8;
        }
        Ok(Some(Held::Number((f64::from(*at) * 255.0 / 100.0).round())))
    }

    /// Scripts have a part of 1 where the app has percents.
    fn part(&self, at: &mut i32) -> Found {
        if let Some(new) = self.new_number(0.0..=1.0)? {
            *at = (new * 100.0).round() as i32;
        }
        Ok(Some(Held::Number(f64::from(*at) / 100.0)))
    }

    /// One of several, by its number. What is not among them changes nothing.
    fn choice<T: Copy + PartialEq>(&self, at: &mut T, all: &[(i32, T)]) -> Found {
        if let Some(new) = self.new_number(-1e6..=1e6)? {
            *at = all.iter().find(|(number, _)| f64::from(*number) == new).map_or(*at, |(_, choice)| *choice);
        }
        let number = all.iter().find(|(_, choice)| choice == at).map_or(0, |(number, _)| *number);
        Ok(Some(Held::Number(number.into())))
    }

    fn color(&self, at: &mut Ink) -> Found {
        match self.new {
            None => {}
            Some(Held::Color(new)) => *at = *new,
            Some(_) => return Err(wrong("a color is expected here")),
        }
        Ok(Some(Held::Color(*at)))
    }

    fn plain_color(&self, at: &mut sqb_core::Color) -> Found {
        let mut ink = Ink { color: *at, index: None };
        self.color(&mut ink)?;
        *at = ink.color;
        Ok(Some(Held::Color(Ink { index: None, ..ink })))
    }
}

/// As numbers that can be added up.
fn lines_of(symmetry: Symmetry) -> i32 {
    let Symmetry { left_right, top_bottom, rising, falling, .. } = symmetry;
    [left_right, top_bottom, rising, falling].into_iter().enumerate().map(|(bit, on)| i32::from(on) << bit).sum()
}

fn with_lines(symmetry: Symmetry, lines: i32) -> Symmetry {
    let [left_right, top_bottom, rising, falling] = [1, 2, 4, 8].map(|bit| lines & bit != 0);
    Symmetry { left_right, top_bottom, rising, falling, ..symmetry }
}

impl App {
    /// The setting with a name, after changing it to what is new. Nothing if the app
    /// has none like that.
    fn setting(&mut self, about: About, name: &str, new: Option<&Held>) -> Found {
        let slot = Slot { new };
        match about {
            About::App => self.app_setting(name, &slot),
            About::Tool(tool) => self.tool_setting(tool, name, &slot),
            About::AnySprite => self.view_setting(name, &slot),
            About::Sprite(id) => {
                self.project_with(id).ok_or_else(|| wrong("This sprite is gone."))?;
                match self.sprite_setting(id, name, &slot)? {
                    None => self.view_setting(name, &slot),
                    found => Ok(found),
                }
            }
        }
    }

    fn app_setting(&mut self, name: &str, slot: &Slot<'_>) -> Found {
        match name {
            "general.autoshow_timeline" => slot.flag(&mut self.options.shows_timeline),
            "general.show_home" => slot.flag(&mut self.start_page.on),
            "editor.show_scrollbars" => slot.flag(&mut self.display.scroll_bars),
            "editor.zoom_from_center_with_wheel" => slot.flag(&mut self.options.wheel_zooms_center),
            "editor.zoom_from_center_with_keys" => {
                let mut center = !self.options.keys_zoom_pointer;
                let found = slot.flag(&mut center);
                self.options.keys_zoom_pointer = !center;
                found
            }
            "selection.move_edges" => slot.flag(&mut self.selection_settings.drag_edges),
            "selection.keep_selection_after_clear" => {
                let mut keeps = !self.options.clear_deselects;
                let found = slot.flag(&mut keeps);
                self.options.clear_deselects = !keeps;
                found
            }
            "selection.doubleclick_select_tile" => slot.flag(&mut self.options.double_click_selects),
            "eyedropper.discard_brush" => slot.flag(&mut self.options.picking_drops_brush),
            "open_file.open_sequence" => {
                use Series::{Always, Ask, Never};
                slot.choice(&mut self.options.series, &[(0, Ask), (1, Always), (2, Never)])
            }
            "general.rewind_on_stop" => slot.flag(&mut self.playback.returns),
            "undo.allow_nonlinear_history" => slot.flag(&mut self.undo_settings.branches),
            // No limit is 0 for scripts.
            "undo.size_limit" => {
                if let Some(new) = slot.new_number(0.0..=1e6)? {
                    self.undo_settings.limited = new >= 1.0;
                    if new >= 1.0 {
                        self.undo_settings.megabytes = new as usize;
                    }
                }
                let settings = &self.undo_settings;
                Ok(Some(Held::Number(if settings.limited { settings.megabytes as f64 } else { 0.0 })))
            }
            "editor.auto_select_layer" => {
                let mut on = self.move_target == MoveTarget::ClickedLayer;
                let found = slot.flag(&mut on)?;
                if on {
                    self.move_target = MoveTarget::ClickedLayer;
                } else if self.move_target == MoveTarget::ClickedLayer {
                    self.move_target = MoveTarget::ActiveLayer;
                }
                Ok(found)
            }
            "editor.auto_scroll" => slot.flag(&mut self.display.edge_scroll),
            "editor.play_all" => slot.flag(&mut self.playback.all_frames),
            "editor.play_subtags" => slot.flag(&mut self.playback.inner_tags),
            "preview.play_once" => slot.flag(&mut self.viewer.once),
            "preview.play_all" => slot.flag(&mut self.viewer.playback.all_frames),
            "preview.play_subtags" => slot.flag(&mut self.viewer.playback.inner_tags),
            "cursor.snap_to_grid" => slot.flag(&mut self.grid_view.snap),
            "experimental.flash_layer" => slot.flag(&mut self.display.flash),
            "experimental.nonactive_layers_opacity" => {
                let mut percent = if self.dimming.on { self.dimming.percent } else { 100 };
                let found = slot.percent(&mut percent);
                if slot.new.is_some() {
                    self.dimming.on = percent < 100;
                    self.dimming.percent = if self.dimming.on { percent } else { self.dimming.percent };
                }
                found
            }
            "color_bar.fg_color" => slot.color(&mut self.primary),
            "color_bar.bg_color" => slot.color(&mut self.secondary),
            "color_bar.default_tileset_mode" => {
                use TilesetMode::{Add, Automatic, Edit};
                slot.choice(&mut self.tileset_mode, &[(0, Edit), (1, Automatic), (2, Add)])
            }
            "selection.mode" => {
                use Combine::{Add, Intersect, Replace, Subtract};
                slot.choice(&mut self.combine, &[(0, Replace), (1, Add), (2, Subtract), (3, Intersect)])
            }
            "selection.opaque" => slot.flag(&mut self.selection_settings.opaque),
            "eyedropper.channel" => {
                use Picking::{Alpha, Closest, Color, ColorAndAlpha, Gray, GrayAndAlpha};
                // The app has no parts of other kinds of color.
                let all = [
                    (0, ColorAndAlpha), (1, Color), (2, Alpha), (3, ColorAndAlpha), (4, Color), (5, ColorAndAlpha),
                    (6, Color), (7, ColorAndAlpha), (8, Color), (9, GrayAndAlpha), (10, Gray), (11, Closest),
                ];
                slot.choice(&mut self.picking, &all)
            }
            "eyedropper.sample" => {
                use PickSource::{AllLayers, CurrentLayer, Reference};
                slot.choice(&mut self.pick_source, &[(0, AllLayers), (1, CurrentLayer), (2, Reference)])
            }
            "new_file.width" | "new_file.height" => {
                let side = usize::from(name.ends_with("height"));
                let mut size = self.new_sprite.size.unwrap_or([32; 2]);
                let found = slot.number(&mut size[side], 1..=sqb_core::MAX_SIZE as i32);
                if slot.new.is_some() {
                    self.new_sprite.size = Some(size);
                }
                found
            }
            "new_file.color_mode" => {
                use new_sprite::Mode::{Gray, Indexed, Rgb};
                slot.choice(&mut self.new_sprite.mode, &[(0, Rgb), (1, Gray), (2, Indexed)])
            }
            "symmetry_mode.enabled" => {
                let mut on = self.is_symmetric();
                let found = slot.flag(&mut on);
                if slot.new.is_some() {
                    self.allow_symmetry(on);
                }
                found
            }
            _ => Ok(None),
        }
    }

    fn is_symmetric(&self) -> bool {
        let mut open = self.others.iter().chain([&self.project]);
        self.scripts.preferences.symmetric || open.any(|project| project.doc.symmetry().is_on())
    }

    /// Sprites without symmetry still know which lines they had.
    fn allow_symmetry(&mut self, on: bool) {
        let preferences = &mut self.scripts.preferences;
        preferences.symmetric = on;
        for project in self.others.iter_mut().chain([&mut self.project]) {
            let symmetry = project.doc.symmetry();
            if on {
                if let Some(lines) = preferences.paused.remove(&project.id()) {
                    project.doc.set_symmetry(with_lines(symmetry, lines));
                }
            } else if symmetry.is_on() {
                preferences.paused.insert(project.id(), lines_of(symmetry));
                project.doc.set_symmetry(with_lines(symmetry, 0));
            }
        }
    }

    /// The app has most of these for all tools together.
    fn tool_setting(&mut self, tool: Tool, name: &str, slot: &Slot<'_>) -> Found {
        use brushes::Kind::{Line, Round, Square};
        let fill = match tool {
            Tool::Wand => &mut self.scripts.preferences.wand,
            Tool::Gradient => &mut self.gradient.fill,
            _ => &mut self.fill,
        };
        let fills = matches!(tool, Tool::Wand | Tool::Gradient | Tool::Fill);
        match name {
            "opacity" => slot.percent(&mut self.ink.opacity),
            "ink" => {
                use Kind::{Compose, Copy, LockAlpha, Shade, Simple};
                slot.choice(&mut self.ink.kind, &[(0, Simple), (1, Compose), (2, Copy), (3, LockAlpha), (4, Shade)])
            }
            "freehand_algorithm" => {
                use Freehand::{Connected, Dots, PixelPerfect};
                slot.choice(&mut self.freehand, &[(0, Connected), (1, PixelPerfect), (2, Dots)])
            }
            "corner_radius" => slot.number(&mut self.corner_radius, 0..=64),
            "tolerance" if tool == Tool::Wand => slot.number(&mut self.tolerance, 0..=255),
            "contiguous" if tool == Tool::Wand => slot.flag(&mut self.connected),
            "tolerance" if fills => slot.number(&mut fill.tolerance, 0..=255),
            "contiguous" if fills => slot.flag(&mut fill.connected),
            "floodfill.stop_at_grid" if fills => slot.switch(&mut fill.stop_at_grid),
            "floodfill.refer_to" if fills => slot.switch(&mut fill.all_layers),
            "floodfill.pixel_connectivity" if fills => slot.switch(&mut fill.corners),
            "filled" if matches!(tool, Tool::Contour | Tool::Polygon) => slot.flag(&mut self.fill_polygons),
            "brush.type" => {
                let mut kind = brushes::Brush::active(self).kind;
                let old = kind;
                let found = slot.choice(&mut kind, &[(0, Round), (1, Square), (2, Line)]);
                if slot.new.is_some() && old != kind {
                    self.use_brush(kind.shape());
                }
                found
            }
            "brush.size" => slot.number(&mut self.brush_size, 1..=sqb_core::MAX_BRUSH),
            "brush.angle" => {
                let is_line = self.brush == brushes::Kind::Line.shape();
                slot.number(if is_line { &mut self.line_angle } else { &mut self.square_angle }, -180..=180)
            }
            "spray.width" => {
                let mut width = 2 * self.spray.radius;
                let found = slot.number(&mut width, 1..=128);
                if slot.new.is_some() {
                    self.spray.radius = (width + 1) / 2;
                }
                found
            }
            "spray.speed" => slot.number(&mut self.spray.rate, 1..=100),
            "dynamics.stabilizer" => slot.flag(&mut self.stabilizer.on),
            "dynamics.stabilizer_factor" => slot.number(&mut self.stabilizer.strength, 1..=100),
            "dynamics.size" | "dynamics.angle" | "dynamics.gradient" => {
                use Sensor::{Nothing, Pressure, Speed};
                let sensor = match name {
                    "dynamics.size" => &mut self.dynamics.size,
                    "dynamics.angle" => &mut self.dynamics.angle,
                    _ => &mut self.dynamics.color,
                };
                slot.choice(sensor, &[(0, Nothing), (1, Pressure), (2, Speed)])
            }
            "dynamics.min_size" => slot.number(&mut self.dynamics.slow_size, 1..=sqb_core::MAX_BRUSH),
            "dynamics.min_angle" => slot.number(&mut self.dynamics.slow_angle, -180..=180),
            "dynamics.min_velocity_threshold" => slot.part(&mut self.dynamics.speeds[0]),
            "dynamics.max_velocity_threshold" => slot.part(&mut self.dynamics.speeds[1]),
            "dynamics.min_pressure_threshold" => slot.part(&mut self.dynamics.pressures[0]),
            "dynamics.max_pressure_threshold" => slot.part(&mut self.dynamics.pressures[1]),
            _ => Ok(None),
        }
    }

    /// What each sprite has for itself.
    fn sprite_setting(&mut self, id: u64, name: &str, slot: &Slot<'_>) -> Found {
        let enabled = self.is_symmetric();
        let paused = self.scripts.preferences.paused.get(&id).copied().unwrap_or(0);
        let Some(project) = self.project_with(id) else {
            return Ok(None);
        };
        let doc = &mut project.doc;
        match name {
            "grid.bounds" => {
                match slot.new {
                    None => {}
                    Some(Held::Bounds(Bounds { x, y, width, height })) => {
                        doc.set_grid(Grid { x: *x, y: *y, width: *width, height: *height, ..doc.sprite().grid() });
                        doc.commit();
                    }
                    Some(_) => return Err(wrong("a rectangle is expected here")),
                }
                let Grid { x, y, width, height, .. } = doc.sprite().grid();
                Ok(Some(Held::Bounds(Bounds { x, y, width, height })))
            }
            "tiled.mode" => {
                let mut tiled = doc.tiled();
                let all = [(0, false, false), (1, true, false), (2, false, true), (3, true, true)];
                let found = slot.choice(&mut tiled, &all.map(|(number, x, y)| (number, Tiled { x, y })));
                if slot.new.is_some() {
                    doc.set_tiled(tiled);
                }
                found
            }
            "symmetry.x_axis" | "symmetry.y_axis" => {
                let is_x = name.ends_with("x_axis");
                let mut center = doc.symmetry_center();
                if let Some(new) = slot.new_number(0.0..=f64::from(sqb_core::MAX_SIZE))? {
                    *(if is_x { &mut center.0 } else { &mut center.1 }) = (new * 2.0).round() as i32;
                    doc.set_symmetry(Symmetry { center: Some(center), ..doc.symmetry() });
                    center = doc.symmetry_center();
                }
                Ok(Some(Held::Number(f64::from(if is_x { center.0 } else { center.1 }) / 2.0)))
            }
            "symmetry.mode" => {
                let on = lines_of(doc.symmetry());
                let mut lines = if on == 0 { paused } else { on };
                let found = slot.number(&mut lines, 0..=15);
                if slot.new.is_some() && enabled {
                    // It stays allowed after the last line is gone.
                    doc.set_symmetry(with_lines(doc.symmetry(), lines));
                    self.scripts.preferences.symmetric = true;
                } else if slot.new.is_some() {
                    self.scripts.preferences.paused.insert(id, lines);
                }
                found
            }
            _ => Ok(None),
        }
    }

    /// What the app has for all sprites together. That is about how the window looks,
    /// so without one scripts have it to themselves, but filling goes by the grid.
    fn view_setting(&mut self, name: &str, slot: &Slot<'_>) -> Found {
        if self.scripts.headless && !matches!(name, "show.grid" | "grid.snap") {
            return Ok(None);
        }
        let (grid, pixels, onion) = (&mut self.grid_view.grid, &mut self.grid_view.pixels, &mut self.onion);
        match name {
            "grid.snap" => slot.flag(&mut self.grid_view.snap),
            "grid.color" => slot.plain_color(&mut grid.color),
            "grid.opacity" => slot.percent(&mut grid.percent),
            "pixel_grid.color" => slot.plain_color(&mut pixels.color),
            "pixel_grid.opacity" => slot.percent(&mut pixels.percent),
            "show.grid" => slot.flag(&mut grid.on),
            "show.pixel_grid" => slot.flag(&mut pixels.on),
            "show.layer_edges" => slot.flag(&mut self.display.artwork),
            "show.selection_edges" => slot.flag(&mut self.display.selection),
            "show.slices" => slot.flag(&mut self.display.slices),
            "show.auto_guides" => slot.flag(&mut self.display.guides),
            "show.tile_numbers" => slot.flag(&mut self.display.tile_numbers),
            "timeline.first_frame" => slot.number(&mut self.timeline_settings.first, 0..=9999),
            "thumbnails.enabled" => slot.flag(&mut self.timeline_settings.pictures),
            "onionskin.active" => slot.flag(&mut onion.on),
            "onionskin.prev_frames" => slot.number(&mut onion.before, 0..=MAX_FRAMES as i32),
            "onionskin.next_frames" => slot.number(&mut onion.after, 0..=MAX_FRAMES as i32),
            "onionskin.opacity_base" => slot.percent(&mut onion.percent),
            "onionskin.type" => slot.switch(&mut onion.tint),
            "onionskin.loop_tag" => slot.flag(&mut onion.looped),
            "onionskin.current_layer" => slot.flag(&mut onion.only_layer),
            "onionskin.position" => slot.switch(&mut onion.in_front),
            _ => Ok(None),
        }
    }

    fn preference(&mut self, about: About, name: &str) -> mlua::Result<Held> {
        let now = self.setting(about, name, None)?;
        let kept = &self.scripts.preferences.kept;
        if let Some((held, seen)) = kept.get(&(about, name.to_owned())) {
            // The user may have changed it since.
            if now.is_none() || *seen == now {
                return Ok(held.clone());
            }
        }
        if let Some(now) = now {
            return Ok(now);
        }
        let for_all = matches!(about, About::Sprite(_)).then(|| kept.get(&(About::AnySprite, name.to_owned()))).flatten();
        Ok(for_all.map_or_else(|| usual(about, name), |(held, _)| held.clone()))
    }

    fn set_preference(&mut self, about: About, name: &str, new: Held) -> mlua::Result<()> {
        let now = self.setting(about, name, Some(&new)).map_err(|error| wrong(format!("{name}: {error}").replace("runtime error: ", "")))?;
        self.scripts.preferences.kept.insert((about, name.to_owned()), (new, now));
        Ok(())
    }

    /// Has a new or opened sprite start with what scripts have set for all of them.
    pub(in crate::app) fn sprite_with_preferences(&self, sprite: sqb_core::Sprite) -> sqb_core::Sprite {
        match self.scripts.preferences.kept.get(&(About::AnySprite, "grid.bounds".into())) {
            Some((Held::Bounds(Bounds { x, y, width, height }), _)) if sprite.grid() == Grid::default() => {
                sprite.with_grid(Grid { x: *x, y: *y, width: *width, height: *height, isometric: false })
            }
            _ => sprite,
        }
    }

    /// Notes what scripts have set for a sprite that is being closed.
    pub(in crate::app) fn remember_preferences(&mut self, project: &Project) {
        let preferences = &mut self.scripts.preferences;
        let about = About::Sprite(project.id());
        let own = preferences.kept.iter().filter(|((other, _), _)| *other == about);
        let kept: Vec<_> = own.map(|((_, name), kept)| (name.clone(), kept.clone())).collect();
        if let Some(path) = project.path.clone().filter(|_| !kept.is_empty()) {
            let paused = preferences.paused.get(&project.id()).copied();
            let (symmetry, tiled) = (project.doc.symmetry(), project.doc.tiled());
            preferences.files.insert(path, Remembered { symmetry, paused, tiled, kept });
        }
    }

    /// Goes on with that once its file is opened again.
    pub(in crate::app) fn recall_preferences(&mut self, project: &mut Project) {
        let preferences = &mut self.scripts.preferences;
        let Some(known) = project.path.as_ref().and_then(|path| preferences.files.remove(path)) else {
            return;
        };
        project.doc.set_symmetry(known.symmetry);
        project.doc.set_tiled(known.tiled);
        if let Some(lines) = known.paused {
            preferences.paused.insert(project.id(), lines);
        }
        let about = About::Sprite(project.id());
        preferences.kept.extend(known.kept.into_iter().map(|(name, kept)| ((about, name), kept)));
    }
}

/// What scripts expect where the app has nothing of its own.
fn usual(about: About, name: &str) -> Held {
    use Held::{Flag, Number};
    let color = |color| Held::Color(Ink { color, index: None });
    match about {
        About::App => match name {
            "cursor.brush_preview" => Number(2.0),
            "general.ui_scale" | "general.screen_scale" => Number(1.0),
            "general.visible_timeline" | "general.autoshow_timeline" | "general.show_menu_bar" => Flag(true),
            "quantization.with_alpha" | "selection.auto_opaque" | "timeline.select_on_click" => Flag(true),
            "experimental.new_blend" | "experimental.compose_groups" => Flag(name.ends_with("new_blend")),
            "experimental.nonactive_layers_opacity_preview" => Number(255.0),
            "guides.layer_edges_color" | "slices.default_color" => color([0, 0, 255, 255]),
            "guides.auto_guides_color" => color([0, 0, 255, 128]),
            _ => Held::Nothing,
        },
        About::Tool(_) => match name {
            "tolerance" => Number(0.0),
            "contiguous" => Flag(true),
            "filled" | "filled_preview" => Flag(false),
            "floodfill.stop_at_grid" | "floodfill.refer_to" | "floodfill.pixel_connectivity" => Number(0.0),
            "dynamics.color_from_to" => Number(0.0),
            _ => Held::Nothing,
        },
        About::AnySprite | About::Sprite(_) => match name {
            "grid.bounds" => Held::Bounds(Bounds { x: 0, y: 0, width: 16, height: 16 }),
            "grid.color" => color([0, 0, 255, 255]),
            "pixel_grid.color" => color([200, 200, 200, 255]),
            "grid.opacity" | "pixel_grid.opacity" => Number(160.0),
            "grid.auto_opacity" | "pixel_grid.auto_opacity" | "onionskin.loop_tag" => Flag(true),
            "grid.snap" | "show.layer_edges" | "show.grid" | "show.pixel_grid" => Flag(false),
            "show.selection_edges" | "show.brush_preview" | "show.slices" | "show.auto_guides" | "show.tile_numbers" => Flag(true),
            "onionskin.active" | "onionskin.current_layer" | "thumbnails.enabled" => Flag(false),
            "onionskin.prev_frames" | "onionskin.next_frames" | "timeline.first_frame" => Number(1.0),
            "onionskin.opacity_base" => Number(68.0),
            "onionskin.opacity_step" => Number(28.0),
            "onionskin.type" | "onionskin.position" | "tiled.mode" | "symmetry.mode" | "bg.type" => Number(0.0),
            "bg.color1" => color([128, 128, 128, 255]),
            "bg.color2" => color([192, 192, 192, 255]),
            "bg.zoom" => Flag(true),
            _ => Held::Nothing,
        },
    }
}

/// Settings that belong together. Those without a name have the others in them.
pub(super) struct Section {
    about: About,
    name: String,
}

impl Section {
    pub(super) const ALL: Self = Self { about: About::App, name: String::new() };

    /// The whole name of something in it, and whether that is a section as well.
    fn inside(&self, name: &str) -> (String, bool) {
        if !self.name.is_empty() {
            return (format!("{}.{name}", self.name), false);
        }
        let tool = matches!(self.about, About::Tool(_));
        (name.to_owned(), !tool || matches!(name, "brush" | "spray" | "floodfill" | "dynamics"))
    }
}

fn text(value: &Value) -> Option<String> {
    value.as_string().and_then(|name| Some(name.to_str().ok()?.to_owned()))
}

impl UserData for Section {
    fn add_fields<F: UserDataFields<Self>>(fields: &mut F) {
        fields.add_meta_field("__name", "Preferences");
    }

    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        methods.add_meta_method(MetaMethod::Index, |lua, this, name: Value| {
            let Some(name) = text(&name) else {
                return Ok(Value::Nil);
            };
            match name.as_str() {
                "tool" if this.name.is_empty() && this.about == About::App => {
                    let tool = lua.create_function(|_, tool: Value| {
                        let ToolRef(tool) = ToolRef::of(&tool).ok_or_else(|| wrong("tool preferences not found"))?;
                        Ok(Self { about: About::Tool(tool), name: String::new() })
                    });
                    return tool?.into_lua(lua);
                }
                "document" if this.name.is_empty() && this.about == About::App => {
                    let document = lua.create_function(|_, sprite: Value| {
                        let about = match &sprite {
                            Value::Nil => About::AnySprite,
                            Value::UserData(data) if data.is::<SpriteRef>() => {
                                let sprite = *data.borrow::<SpriteRef>()?;
                                sprite.with(|_| Ok(About::Sprite(sprite.0)))?
                            }
                            _ => return Err(wrong("app.preferences.document() needs a sprite")),
                        };
                        Ok(Self { about, name: String::new() })
                    });
                    return document?.into_lua(lua);
                }
                _ => {}
            }
            let (name, is_section) = this.inside(&name);
            if is_section {
                return Self { about: this.about, name }.into_lua(lua);
            }
            let held = host::with(|app| app.preference(this.about, &name))?;
            held.into_lua(lua)
        });
        methods.add_meta_method(MetaMethod::NewIndex, |lua, this, (name, new): (Value, Value)| {
            let name = text(&name).ok_or_else(|| wrong("preferences have names"))?;
            let (name, is_section) = this.inside(&name);
            if is_section {
                return Err(wrong(format!("'{name}' is a section of preferences and can't be set")));
            }
            let new = Held::of(new, lua)?;
            host::with(|app| app.set_preference(this.about, &name, new))
        });
    }
}

#[cfg(test)]
mod tests {
    use eframe::egui::Context;

    use super::{
        super::tests::{ran, run},
        *,
    };

    #[test]
    fn tools_have_settings_of_the_app() {
        let (mut app, text) = ran(
            "local t = app.preferences.tool('pencil')
             print(t.opacity, t.tolerance, t.contiguous, t.brush.type, t.brush.size, t.spray.width, t.spray.speed)
             t.brush.size = 4
             t.opacity = 100
             t.brush.type = 2
             t.brush.angle = 30
             t.odd = 'kept'
             t = app.preferences.tool(app.tool)
             print(t.opacity, t.brush.type, t.brush.size, t.brush.angle, t.odd, t.other)",
        );
        assert_eq!(text, "255\t0\ttrue\t0\t1\t16\t32\n100\t2\t4\t30\tkept\tnil");
        assert_eq!((app.brush_size, app.ink.opacity, app.line_angle), (4, 39, 30));
        // What the user does counts.
        app.ink.opacity = 50;
        assert_eq!(run(&mut app, "print(app.preferences.tool('line').opacity, app.preferences.tool('pencil').opacity)"), "128\t128");
        let source = "local all = app.preferences
             all.editor.zoom_from_center_with_keys = false
             all.selection.keep_selection_after_clear = false
             all.open_file.open_sequence = 2
             print(all.editor.zoom_from_center_with_keys, all.selection.keep_selection_after_clear, all.open_file.open_sequence)";
        assert_eq!(run(&mut app, source), "false\tfalse\t2");
        assert!(app.options.keys_zoom_pointer && app.options.clear_deselects && app.options.series == Series::Never);
        assert_eq!(run(&mut app, "app.preferences.tool('no')"), "! test:1: tool preferences not found");
        assert_eq!(run(&mut app, "app.preferences.tool('pencil').brush = 3"), "! test:1: 'brush' is a section of preferences and can't be set");
        assert_eq!(run(&mut app, "app.preferences.tool('pencil').brush.size = 'x'"), "! test:1: brush.size: a number is expected here");
        // Nothing that is too large, and no numbers that are none.
        assert_eq!(run(&mut app, "app.preferences.tool('pencil').brush.size = 1e300"), "");
        assert_eq!(app.brush_size, sqb_core::MAX_BRUSH);
        assert!(run(&mut app, "app.preferences.tool('pencil').brush.size = 0/0").starts_with("! "));
    }

    #[test]
    fn filling_goes_by_the_settings_of_its_tool() {
        let (app, text) = ran(
            "local wand, bucket = app.preferences.tool('magic_wand'), app.preferences.tool('paint_bucket')
             wand.floodfill.stop_at_grid = 2
             wand.floodfill.pixel_connectivity = 1
             wand.contiguous = false
             bucket.floodfill.refer_to = 1
             print(wand.floodfill.stop_at_grid, wand.floodfill.refer_to, bucket.floodfill.stop_at_grid, bucket.floodfill.refer_to)",
        );
        assert_eq!(text, "2\t0\t0\t1");
        let preferences = &app.scripts.preferences;
        assert!(preferences.always_stops(Tool::Wand) && !preferences.always_stops(Tool::Fill));
        assert!(preferences.wand.corners && !app.connected && app.fill.all_layers && !app.fill.corners);
    }

    #[test]
    fn settings_of_the_app_and_unknown_ones() {
        let (app, text) = ran(
            "local p = app.preferences
             print(p.undo.allow_nonlinear_history, p.experimental.compose_groups, p.nothing.known)
             p.undo.allow_nonlinear_history = true
             p.experimental.compose_groups = true
             p.nothing.known = { 1 }
             p.color_bar.fg_color = Color(1, 2, 3)
             p.selection.mode = 2
             p.eyedropper.channel = 6
             p.new_file.width = 77
             print(p.undo.allow_nonlinear_history, p.experimental.compose_groups, p.nothing.known[1], p.color_bar.fg_color.blue)
             print(p.selection.mode, p.eyedropper.channel, p.new_file.width, p.new_file.height)",
        );
        assert_eq!(text, "false\tfalse\tnil\ntrue\ttrue\t1\t3\n2\t6\t77\t32");
        assert!(app.undo_settings.branches);
        assert_eq!((app.primary.color, app.combine, app.picking), ([1, 2, 3, 255], Combine::Subtract, Picking::Color));
    }

    #[test]
    fn sprites_have_their_own() {
        let (mut app, _) = ran("");
        app.project.doc.add_layer();
        let text = run(
            &mut app,
            "local all, own = app.preferences.document(), app.preferences.document(app.sprite)
             all.grid.bounds = Rectangle(0, 0, 10, 12)
             print(own.grid.bounds, own.grid.color.blue, own.symmetry.x_axis, own.symmetry.mode, app.preferences.symmetry_mode.enabled)
             all.grid.color = Color(9, 0, 0)
             print(own.grid.color.red)
             own.grid.color = Color(7, 0, 0)
             own.grid.bounds = Rectangle(1, 2, 3, 4)
             own.symmetry.x_axis = 4.5
             own.symmetry.mode = 5
             own.tiled.mode = 2
             print(own.grid.color.red, all.grid.color.red, own.grid.bounds, own.symmetry.x_axis, own.symmetry.mode)",
        );
        let grid = "Rectangle{ x=0, y=0, width=16, height=16 }\t255\t16\t0\tfalse\n9\n";
        assert_eq!(text, format!("{grid}7\t9\tRectangle{{ x=1, y=2, width=3, height=4 }}\t4.5\t5"));
        assert_eq!(app.project.doc.tiled(), Tiled { x: false, y: true });
        // The lines only count once symmetry is on at all.
        assert!(!app.project.doc.symmetry().is_on());
        run(&mut app, "app.preferences.symmetry_mode.enabled = true");
        let Symmetry { left_right, top_bottom, rising, falling, center } = app.project.doc.symmetry();
        assert_eq!((left_right, top_bottom, rising, falling, center.unwrap().0), (true, false, true, false, 9));
        assert_eq!(run(&mut app, "app.preferences.symmetry_mode.enabled = false print(app.preferences.document(app.sprite).symmetry.mode)"), "5");
        assert!(!app.project.doc.symmetry().is_on());
        // The grid is part of the sprite, so it can be undone.
        assert_eq!(run(&mut app, "app.undo() print(app.preferences.document(app.sprite).grid.bounds.width)"), "16");

        // Another sprite starts with what is for all of them.
        app.add_project(sqb_core::Sprite::new(8, 8), None, None);
        let text = run(&mut app, "local own = app.preferences.document(app.sprite) print(own.grid.bounds.width, own.grid.color.red, own.symmetry.mode)");
        assert_eq!((text.as_str(), app.project.doc.can_undo()), ("10\t9\t0", false));
    }

    #[test]
    fn files_keep_theirs_until_they_are_opened_again() {
        let path = PathBuf::from("/nowhere/kept.png");
        let (mut app, _) = ran("");
        app.add_project(sqb_core::Sprite::new(8, 8), Some(path.clone()), None);
        run(&mut app, "local own = app.preferences.document(app.sprite) own.grid.color = Color(7, 0, 0) own.symmetry.x_axis = 2 own.bg.odd = 5");
        app.close_project();
        assert_eq!(run(&mut app, "print(pcall(app.preferences.document, 3))"), "false\ttest:1: app.preferences.document() needs a sprite");
        app.add_project(sqb_core::Sprite::new(8, 8), Some(path), None);
        let text = run(&mut app, "local own = app.preferences.document(app.sprite) print(own.grid.color.red, own.symmetry.x_axis, own.symmetry.y_axis, own.bg.odd)");
        assert_eq!(text, "7\t2\t4\t5");
    }

    #[test]
    fn views_are_only_changed_with_a_window() {
        let source = "local all = app.preferences.document() all.show.layer_edges = true all.onionskin.prev_frames = 3 print(all.show.layer_edges)";
        let (app, text) = ran(source);
        assert_eq!((text.as_str(), app.display.artwork, app.onion.before), ("true", false, 1));
        let mut app = App::new(&Context::default());
        app.run_lua(source);
        app.finish_scripts();
        assert_eq!((app.display.artwork, app.onion.before), (true, 3));
    }
}
