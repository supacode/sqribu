//! Telling scripts what happens.
//!
//! Nothing in the app has to know about this. While anybody listens, what they
//! listen to is compared with how it was: after each thing that a script does, and
//! once in every frame for what the user does. A script that has caused an event
//! takes a break, so that the listeners are done before it goes on.

use std::{collections::HashMap, path::PathBuf};

use mlua::{Function, IntoLua, Lua, MetaMethod, Table, UserData, UserDataFields, UserDataMethods, Value};
use sprite_core::BlendMode;

use super::{
    super::{App, Command, Ink, projects::Project},
    HOST, Run,
    access::number_of,
    commands, host,
    parts::{LayerRef, SpriteRef, is_same},
};

/// What can be listened to, and at what.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) enum About {
    App,
    Window,
    Sprite(u64),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Kind {
    BeforeSite,
    Site,
    FirstColor,
    SecondColor,
    BeforeCommand,
    AfterCommand,
    Resize,
    Change,
    BeforeSave,
    Save,
    FileName,
    AddTile,
    LayerBlend,
    LayerName,
    LayerOpacity,
    LayerVisible,
}

const OF_APP: &[(&str, Kind)] = &[
    ("beforesitechange", Kind::BeforeSite),
    ("sitechange", Kind::Site),
    ("fgcolorchange", Kind::FirstColor),
    ("bgcolorchange", Kind::SecondColor),
    ("beforecommand", Kind::BeforeCommand),
    ("aftercommand", Kind::AfterCommand),
];
const OF_WINDOW: &[(&str, Kind)] = &[("resize", Kind::Resize)];
const OF_SPRITES: &[(&str, Kind)] = &[
    ("change", Kind::Change),
    ("beforesave", Kind::BeforeSave),
    ("save", Kind::Save),
    ("filenamechange", Kind::FileName),
    ("afteraddtile", Kind::AddTile),
    ("layerblendmode", Kind::LayerBlend),
    ("layername", Kind::LayerName),
    ("layeropacity", Kind::LayerOpacity),
    ("layervisibility", Kind::LayerVisible),
];

impl About {
    fn kind(self, name: &str) -> Option<Kind> {
        let names = match self {
            Self::App => OF_APP,
            Self::Window => OF_WINDOW,
            Self::Sprite(_) => OF_SPRITES,
        };
        names.iter().find(|(other, _)| *other == name).map(|(_, kind)| *kind)
    }
}

struct Listener {
    id: i64,
    about: About,
    kind: Kind,
    function: Function,
}

/// What listeners are told.
#[derive(Clone, PartialEq)]
struct Event {
    about: About,
    kind: Kind,
    /// Whether undoing or redoing did it, for those that say so.
    from_undo: Option<bool>,
    layer: Option<LayerRef>,
    /// The frame and the number of a new tile.
    tile: Option<(usize, usize)>,
    size: Option<(i32, i32)>,
    command: Option<&'static str>,
}

impl Event {
    fn new(about: About, kind: Kind) -> Self {
        Self { about, kind, from_undo: None, layer: None, tile: None, size: None, command: None }
    }
}

#[derive(Clone, PartialEq)]
struct SeenLayer {
    name: String,
    opacity: u8,
    blend: BlendMode,
    visible: bool,
}

/// What a sprite was like.
#[derive(Default)]
struct SeenSprite {
    /// Its revision, and the undo steps that there are and that count.
    steps: (u64, usize, usize),
    travels: u64,
    name: (Option<PathBuf>, String),
    layers: Vec<(u64, SeenLayer)>,
    /// How many tiles each tileset has.
    tiles: Vec<usize>,
}

/// A command that waits for listeners.
struct Held {
    number: u64,
    command: Command,
    /// How many scripts have not heard of it yet, and whether all others let it run.
    left: usize,
    runs: bool,
}

/// What everything was like that is listened to.
#[derive(Default)]
struct Seen {
    /// The active sprite, layer and frame.
    site: Option<(u64, u64, usize)>,
    colors: Option<[Ink; 2]>,
    window: (i32, i32),
    sprites: HashMap<u64, SeenSprite>,
}

#[derive(Default)]
pub(super) struct Events {
    listeners: Vec<Listener>,
    last_id: i64,
    seen: Seen,
    /// What has happened, but nobody was told yet, with what led to it.
    waiting: Vec<(Event, Vec<(About, Kind)>)>,
    /// The events that the running script is about, from the first one on. It does
    /// not hear of more of these, as it might never end then.
    pub(super) chain: Vec<(About, Kind)>,
    /// Sprites in the middle of a transaction, which is one change.
    grouping: HashMap<u64, usize>,
    /// Commands of the user whose listeners come first, and those that may run now.
    held: Vec<Held>,
    last_held: u64,
    allowed: Vec<Command>,
}

impl Events {
    /// Nobody listens any more in the Lua with this number.
    pub(super) fn forget_listeners(&mut self, number: u64) {
        self.listeners.retain(|listener| number_of(&listener.function.weak_lua().upgrade()) != number);
    }

    fn hears(&self, about: About, kind: Kind) -> bool {
        self.listeners.iter().any(|listener| (listener.about, listener.kind) == (about, kind))
    }

    pub(super) fn is_waiting(&self) -> bool {
        !self.waiting.is_empty()
    }

    fn happened(&mut self, event: Event) {
        let what = (event.about, event.kind);
        if self.hears(event.about, event.kind) && !self.chain.contains(&what) && !self.waiting.iter().any(|(other, _)| *other == event) {
            self.waiting.push((event, self.chain.clone()));
        }
    }

    pub(super) fn start_group(&mut self, sprite: u64) {
        *self.grouping.entry(sprite).or_default() += 1;
    }

    /// One that did not work has changed nothing.
    pub(super) fn end_group(&mut self, sprite: u64, worked: bool) {
        if !worked {
            self.seen.sprites.remove(&sprite);
        }
        if let Some(count) = self.grouping.get_mut(&sprite) {
            *count -= 1;
            if *count == 0 {
                self.grouping.remove(&sprite);
            }
        }
    }

    /// For when no script can be in the middle of one any more.
    pub(super) fn forget_groups(&mut self) {
        self.grouping.clear();
    }

    /// Something was saved. Scripts only hear of it afterwards.
    pub(in crate::app) fn saved(&mut self, sprite: u64) {
        let about = About::Sprite(sprite);
        self.happened(Event::new(about, Kind::BeforeSave));
        self.happened(Event::new(about, Kind::Save));
    }

    /// A script has shown or hidden a layer, which counts even if it was like that.
    pub(super) fn set_visible(&mut self, layer: LayerRef) {
        let event = Event::new(About::Sprite(layer.sprite.0), Kind::LayerVisible);
        self.happened(Event { layer: Some(layer), ..event });
    }
}

fn seen_layers(project: &Project) -> Vec<(u64, SeenLayer)> {
    let layers = project.doc.sprite().layers().iter();
    layers.map(|layer| {
        let look = SeenLayer { name: layer.name.clone(), opacity: layer.opacity, blend: layer.blend, visible: layer.visible };
        (layer.key().number(), look)
    }).collect()
}

fn seen_tiles(project: &Project) -> Vec<usize> {
    project.doc.sprite().tilesets().iter().map(|tileset| tileset.tiles().len()).collect()
}

impl App {
    /// Finds out what has happened since the last time.
    pub(super) fn notice_events(&mut self) {
        if self.scripts.heard.listeners.is_empty() {
            return;
        }
        let window = self.ctx.content_rect().size();
        let window = (window.x.round() as i32, window.y.round() as i32);
        let site = (!self.project.is_unused()).then(|| {
            let doc = &self.project.doc;
            (self.project.id(), doc.sprite().layers()[doc.active_layer()].key().number(), doc.active_frame())
        });
        let colors = [self.primary, self.secondary];
        let mut seen = std::mem::take(&mut self.scripts.heard.seen);
        let mut found = Vec::new();

        let mut listened: Vec<u64> = Vec::new();
        for listener in &self.scripts.heard.listeners {
            match listener.about {
                About::Sprite(id) if !listened.contains(&id) => listened.push(id),
                _ => {}
            }
        }
        let mut sprites = HashMap::new();
        let mut undone = false;
        for id in listened.into_iter().chain(site.map(|site| site.0)) {
            let old = seen.sprites.remove(&id);
            let events = &self.scripts.heard;
            let Some(project) = std::iter::once(&self.project).chain(&self.others).find(|project| project.id() == id) else {
                continue;
            };
            if sprites.contains_key(&id) {
                continue;
            }
            let about = About::Sprite(id);
            let doc = &project.doc;
            // All that is drawn pixel by pixel is one change, once that is done.
            if doc.is_writing() {
                sprites.extend(old.map(|old| (id, old)));
                continue;
            }
            let hears = |kind| events.hears(about, kind);
            let of_layers = [Kind::LayerBlend, Kind::LayerName, Kind::LayerOpacity, Kind::LayerVisible].into_iter().any(hears);
            let mut now = SeenSprite {
                steps: (doc.revision(), doc.step_count(), doc.current_step()),
                travels: doc.travels(),
                name: if hears(Kind::FileName) { (project.path.clone(), project.name.clone()) } else { Default::default() },
                layers: if of_layers { seen_layers(project) } else { Vec::new() },
                tiles: if hears(Kind::AddTile) { seen_tiles(project) } else { Vec::new() },
            };
            // Nothing has happened to one that nobody has looked at before.
            if let Some(old) = old {
                let from_undo = now.travels != old.travels;
                if Some(id) == site.map(|site| site.0) {
                    undone = from_undo;
                }
                if events.grouping.contains_key(&id) {
                    now.steps = old.steps;
                } else if now.steps != old.steps {
                    found.push(Event { from_undo: Some(from_undo), ..Event::new(about, Kind::Change) });
                }
                if now.name != old.name {
                    found.push(Event::new(about, Kind::FileName));
                }
                for (key, layer) in &now.layers {
                    let Some((_, before)) = old.layers.iter().find(|(other, _)| other == key) else {
                        continue;
                    };
                    let layer_ref = LayerRef { sprite: SpriteRef(id), key: *key };
                    for (differs, kind) in [
                        (layer.blend != before.blend, Kind::LayerBlend),
                        (layer.name != before.name, Kind::LayerName),
                        (layer.opacity != before.opacity, Kind::LayerOpacity),
                        (layer.visible != before.visible, Kind::LayerVisible),
                    ] {
                        if differs {
                            found.push(Event { layer: Some(layer_ref), ..Event::new(about, kind) });
                        }
                    }
                }
                // Going back and forth adds none.
                if now.tiles.len() == old.tiles.len() && !from_undo {
                    let layer = doc.active_tileset().map(|tileset| (tileset, LayerRef::new(SpriteRef(id), doc, doc.active_layer())));
                    for (tileset, (count, before)) in now.tiles.iter().zip(&old.tiles).enumerate() {
                        for tile in *before..*count {
                            let layer = layer.filter(|(own, _)| *own == tileset).map(|(_, layer)| layer);
                            found.push(Event { layer, tile: Some((doc.active_frame(), tile)), ..Event::new(about, Kind::AddTile) });
                        }
                    }
                }
            }
            sprites.insert(id, now);
        }

        if site != seen.site {
            for kind in [Kind::BeforeSite, Kind::Site] {
                found.push(Event { from_undo: Some(undone), ..Event::new(About::App, kind) });
            }
        }
        if let Some(old) = seen.colors {
            for (place, kind) in [Kind::FirstColor, Kind::SecondColor].into_iter().enumerate() {
                if old[place] != colors[place] {
                    found.push(Event::new(About::App, kind));
                }
            }
        }
        if window != seen.window {
            found.push(Event { size: Some(window), ..Event::new(About::Window, Kind::Resize) });
        }
        self.scripts.heard.seen = Seen { site, colors: Some(colors), window, sprites };
        found.into_iter().for_each(|event| self.scripts.heard.happened(event));
    }

    /// Has a script that is running take a break as soon as it can, if it has made
    /// anything happen.
    pub(super) fn notice_events_of_script(&mut self) {
        if self.scripts.heard.listeners.is_empty() {
            return;
        }
        self.notice_events();
        if self.scripts.heard.is_waiting()
            && let Some(lua) = &self.scripts.running_lua
        {
            self.scripts.signals.tells.set(true);
            super::look_after(lua, 1);
        }
    }

    /// Has the listeners of all that has happened run next.
    pub(super) fn queue_listeners(&mut self) {
        self.scripts.signals.tells.set(false);
        // They wait as well for a script that the debugger has stopped.
        if !self.scripts.heard.is_waiting() || self.scripts.debugger.stopped.is_some() {
            return;
        }
        let mut runs = Vec::new();
        for (event, chain) in std::mem::take(&mut self.scripts.heard.waiting) {
            let what = (event.about, event.kind);
            let chain: Vec<_> = chain.into_iter().chain([what]).collect();
            let heard = self.scripts.heard.listeners.iter().filter(|listener| (listener.about, listener.kind) == what);
            let functions: Vec<_> = heard.map(|listener| listener.function.clone()).collect();
            for function in functions {
                match self.listener_run(function, &event) {
                    Ok(run) => runs.push(Run { chain: chain.clone(), ..run }),
                    Err(error) => self.script_failed(&error),
                }
            }
        }
        for run in runs.into_iter().rev() {
            self.scripts.ready.push_front(run);
        }
    }

    fn listener_run(&self, function: Function, event: &Event) -> mlua::Result<Run> {
        let lua = function.weak_lua().upgrade();
        let told = lua.create_table()?;
        if let Some(from_undo) = event.from_undo {
            told.set("fromUndo", from_undo)?;
        }
        if let Some(layer) = event.layer {
            told.set("layer", layer)?;
        }
        if let About::Sprite(id) = event.about
            && let Some((frame, tile)) = event.tile
        {
            told.set("sprite", SpriteRef(id))?;
            told.set("frameNumber", frame + 1)?;
            told.set("tileIndex", tile)?;
        }
        if let Some((width, height)) = event.size {
            told.set("width", width)?;
            told.set("height", height)?;
        }
        if let Some(name) = event.command {
            told.set("name", name)?;
            told.set("params", lua.create_table()?)?;
        }
        let tell: Function = lua.named_registry_value::<Table>(HOST)?.get("tell")?;
        Run::new("Script", lua.create_thread(tell)?, (function, told), &lua)
    }

    /// Tells what the user does, once in every frame.
    pub(super) fn tell_of_user(&mut self) {
        self.notice_events();
        self.queue_listeners();
    }

    /// Runs a command of the user, unless scripts want to hear of it before.
    pub(in crate::app) fn run_told(&mut self, command: Command, ctx: &eframe::egui::Context) {
        let events = &mut self.scripts.heard;
        let name = (!events.listeners.is_empty()).then(|| commands::name_of(command)).flatten();
        let waits = self.scripts.debugger.stopped.is_some();
        let Some(name) = name.filter(|_| events.hears(About::App, Kind::BeforeCommand) && !waits) else {
            self.run(command, ctx);
            return self.scripts.heard.ran(name);
        };
        // Each script has its listeners where it runs.
        let mut luas: Vec<Lua> = Vec::new();
        for listener in events.listeners.iter().filter(|listener| listener.kind == Kind::BeforeCommand) {
            let lua = listener.function.weak_lua().upgrade();
            if !luas.iter().any(|other| number_of(other) == number_of(&lua)) {
                luas.push(lua);
            }
        }
        events.last_held += 1;
        let number = events.last_held;
        events.held.push(Held { number, command, left: luas.len(), runs: true });
        for lua in luas {
            let start = lua.named_registry_value::<Table>(HOST).and_then(|host| host.get::<Function>("user_command"));
            match start {
                Ok(start) => self.run_function("Script", start, (name, number)),
                Err(error) => self.script_failed(&error),
            }
        }
        ctx.request_repaint();
    }

    /// Runs the commands that listeners have let through.
    pub(in crate::app) fn run_allowed(&mut self, ctx: &eframe::egui::Context) {
        for command in std::mem::take(&mut self.scripts.heard.allowed) {
            if self.can_run(command) {
                self.run(command, ctx);
                self.scripts.heard.ran(commands::name_of(command));
            }
        }
    }
}

impl Events {
    fn ran(&mut self, command: Option<&'static str>) {
        if command.is_some() {
            self.happened(Event { command, ..Event::new(About::App, Kind::AfterCommand) });
        }
    }
}

/// The `events` of the app, the window or a sprite.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct EventsRef(pub(super) About);

fn wrong(text: &str) -> mlua::Error {
    mlua::Error::runtime(text)
}

impl UserData for EventsRef {
    fn add_fields<F: UserDataFields<Self>>(fields: &mut F) {
        fields.add_meta_field("__name", "Events");
    }

    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        super::lenient(methods);
        methods.add_method("on", |_, this, (name, function): (Value, Value)| {
            let Some(name) = name.as_string() else {
                return Ok(None);
            };
            let kind = this.0.kind(&name.to_string_lossy()).ok_or_else(|| wrong("invalid event name to listen"))?;
            let Value::Function(function) = function else {
                return Err(wrong("second argument must be a function"));
            };
            host::with(|app| {
                // Only what happens from now on is for this one.
                app.notice_events();
                let events = &mut app.scripts.heard;
                events.last_id += 1;
                let id = events.last_id;
                let listener = Listener { id, about: this.0, kind, function };
                let waiting = std::mem::take(&mut events.waiting);
                events.listeners.push(listener);
                app.notice_events();
                app.scripts.heard.waiting = waiting;
                Ok(Some(id))
            })
        });
        methods.add_method("off", |_, this, which: Value| {
            if !matches!(which, Value::Integer(_) | Value::Function(_)) {
                return Err(wrong("first argument must be a function or a EventListener"));
            }
            host::with(|app| {
                let listeners = &mut app.scripts.heard.listeners;
                let place = listeners.iter().position(|listener| {
                    listener.about == this.0 && match &which {
                        Value::Integer(id) => listener.id == *id,
                        Value::Function(function) => listener.function == *function,
                        _ => false,
                    }
                });
                place.into_iter().for_each(|place| drop(listeners.remove(place)));
                if listeners.is_empty() {
                    app.scripts.heard.seen = Seen::default();
                }
                Ok(())
            })
        });
        methods.add_meta_method(MetaMethod::Eq, |_, this, other: Value| Ok(is_same(this, &other)));
    }
}

pub(super) fn install(lua: &Lua, host: &Table) -> mlua::Result<()> {
    // For the prelude, which tells about commands of scripts itself.
    host.set("listeners", lua.create_function(|lua, before: bool| {
        let (kind, own) = (if before { Kind::BeforeCommand } else { Kind::AfterCommand }, number_of(lua));
        let functions = host::with(|app| {
            let heard = app.scripts.heard.listeners.iter().filter(|listener| listener.kind == kind);
            // Functions can't go from one Lua to another.
            let heard = heard.filter(|listener| number_of(&listener.function.weak_lua().upgrade()) == own);
            Ok(heard.map(|listener| listener.function.clone()).collect::<Vec<_>>())
        })?;
        if functions.is_empty() { Ok(Value::Nil) } else { functions.into_lua(lua) }
    })?)?;
    host.set("print_error", lua.create_function(|_, text: Value| {
        let text = text.to_string()?;
        host::with(|app| {
            app.scripts.print(text, true);
            Ok(())
        })
    })?)?;
    host.set("end_command", lua.create_function(|_, (number, runs): (u64, bool)| {
        host::with(|app| {
            let events = &mut app.scripts.heard;
            if let Some(place) = events.held.iter().position(|held| held.number == number) {
                let held = &mut events.held[place];
                held.left -= 1;
                held.runs &= runs;
                if held.left == 0 {
                    let held = events.held.remove(place);
                    events.allowed.extend(held.runs.then_some(held.command));
                }
            }
            Ok(())
        })
    })?)
}

#[cfg(test)]
mod tests {
    use eframe::egui::Context;

    use super::{super::tests::{follow, ran, run}, *};

    fn with_sprite(source: &str) -> (App, String) {
        let (mut app, _) = ran("");
        app.project.doc.add_layer();
        let text = run(&mut app, source);
        (app, text)
    }

    #[test]
    fn listeners_come_before_the_next_line() {
        let (_, text) = with_sprite(
            "local n = 0
             local id = app.events:on('fgcolorchange', function() n = n + 1 end)
             app.events:on('bgcolorchange', print)
             app.preferences.color_bar.fg_color = Color(1, 2, 3)
             print(n, math.type(id))
             app.preferences.color_bar.fg_color = Color(1, 2, 3)
             print(n)
             local function deep() app.preferences.color_bar.fg_color = Color(3, 2, 1) return n end
             print(coroutine.wrap(function() return coroutine.wrap(deep)() end)())
             print(select(2, pcall(deep)))
             app.events:off(id)
             app.preferences.color_bar.fg_color = Color(5, 2, 3)
             print(n)",
        );
        assert_eq!(text, "1\tinteger\n1\n2\n2\n2");
    }

    #[test]
    fn sprites_tell_of_changes_and_undoing() {
        let (mut app, text) = with_sprite(
            "local layer, log = app.layer, {}
             local function heard(ev) log[#log + 1] = ev.fromUndo and 'undo' or 'new' end
             app.sprite.events:on('change', heard)
             app.sprite.events:on('layername', function(ev) log[#log + 1] = ev.layer.name end)
             layer.name = 'a'
             app.undo()
             app.redo()
             app.transaction(function() layer.name = 'b' layer.name = 'c' end)
             print(table.concat(log, ' '))
             app.events:off(heard)
             app.sprite.events:off(heard)
             log = {}
             layer.name = 'd'
             print(#log, log[1])
             shared = log",
        );
        assert_eq!(text, "new a undo Layer 2 undo a b c new\n1\td");
        // What the user does counts as well.
        app.project.doc.rename_layer(1, "e");
        app.tell_of_user();
        app.finish_scripts();
        assert_eq!(run(&mut app, "print(shared[2])"), "e");
    }

    #[test]
    fn nobody_listens_to_what_they_do_themselves() {
        let (app, text) = with_sprite(
            "local n, layer = 0, app.layer
             app.sprite.events:on('change', function() n = n + 1 layer.name = layer.name .. 'x' end)
             layer.name = 'a'
             print(n, layer.name)
             -- Neither if there is another one in between.
             local bar, m = app.preferences.color_bar, 0
             app.events:on('fgcolorchange', function() m = m + 1 bar.bg_color = Color(m, 0, 0) end)
             app.events:on('bgcolorchange', function() m = m + 1 bar.fg_color = Color(m, 0, 0) end)
             bar.fg_color = Color(99, 0, 0)
             print(m)
             app.events:on('aftercommand', function() app.command.InvertMask() end)
             app.events:on('beforecommand', function() app.command.InvertMask() end)
             app.command.MaskAll()",
        );
        assert_eq!(text, "1\tax\n2");
        assert!(!app.scripts.failed);
    }

    #[test]
    fn a_listener_that_fails_is_not_the_script() {
        let (app, text) = with_sprite("app.sprite.events:on('change', function() error('no') end) app.layer.name = 'a' print('on')\nreturn 5");
        assert_eq!(text, "! test:1: no\non");
        assert_eq!((app.scripts.result, app.scripts.failed), (5, false));
        assert_eq!(with_sprite("app.events:on('change', print)").1, "! test:1: invalid event name to listen");
        assert_eq!(with_sprite("app.events:on('sitechange', 3)").1, "! test:1: second argument must be a function");
        assert_eq!(with_sprite("app.events:off('x')").1, "! test:1: first argument must be a function or a EventListener");
        assert_eq!(with_sprite("app.events:off(33) print(app.events == app.events, app.events == app.sprite.events)").1, "true\tfalse");
    }

    #[test]
    fn commands_can_be_stopped() {
        let (app, text) = with_sprite(
            "local stops = true
             app.events:on('beforecommand', function(ev)
               print('before', ev.name, ev.params.x)
               if stops then ev.stopPropagation() end
             end)
             app.events:on('aftercommand', function(ev) print('after', ev.name) end)
             print(app.command.MaskAll{ x=4 })
             stops = false
             print(app.command.MaskAll())",
        );
        assert_eq!(text, "before\tMaskAll\t4\nfalse\nbefore\tMaskAll\tnil\nafter\tMaskAll\ntrue");
        assert!(app.project.doc.selection().is_some());
    }

    #[test]
    fn commands_of_the_user_wait_for_listeners() {
        let mut app = App::new(&Context::default());
        let ctx = app.ctx.clone();
        app.project.doc.add_layer();
        app.run_told(Command::SelectAll, &ctx);
        assert!(app.project.doc.selection().is_some());
        app.run_lua(
            "app.events:on('beforecommand', function(ev) print(ev.name) if ev.name == 'DeselectMask' then ev.stopPropagation() end end)
             app.events:on('aftercommand', function(ev) print('after ' .. ev.name) end)",
        );
        follow(&mut app);
        for command in [Command::Deselect, Command::InvertSelection] {
            app.run_told(command, &ctx);
            assert!(app.project.doc.selection().is_some());
            follow(&mut app);
            app.run_allowed(&ctx);
            app.tell_of_user();
            follow(&mut app);
        }
        // All of it was selected.
        assert!(app.project.doc.selection().is_none());
        let lines: Vec<_> = app.scripts.lines.iter().map(|line| line.text.as_str()).collect();
        assert_eq!(lines, ["DeselectMask", "InvertMask", "after InvertMask"]);
    }

    #[test]
    fn sites_and_files() {
        let (mut app, _) = with_sprite(
            "log = {}
             app.events:on('beforesitechange', function(ev) log[#log + 1] = 'before' end)
             app.events:on('sitechange', function(ev) log[#log + 1] = 'site' end)
             app.sprite.events:on('filenamechange', function() log[#log + 1] = 'name' end)
             app.sprite.events:on('beforesave', function() log[#log + 1] = 'saving' end)
             app.sprite.events:on('save', function() log[#log + 1] = 'saved' end)
             app.command.GotoPreviousLayer()
             app.command.GotoPreviousLayer()",
        );
        let folder = std::env::temp_dir().join(format!("sprite-events-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let path = folder.join("one.aseprite");
        run(&mut app, &format!("app.command.SaveFileAs{{ ui=false, filename=[[{}]] }}", path.display()));
        std::fs::remove_dir_all(&folder).unwrap();
        assert_eq!(run(&mut app, "print(table.concat(log, ' '))"), "before site saving saved name");
        // A closed one has no more events, but can still be asked for them.
        run(&mut app, "kept = app.sprite function heard() end kept.events:on('change', heard)");
        app.close_project();
        assert_eq!(run(&mut app, "kept.events:off(heard) print(#log)"), "7");
    }

    #[test]
    fn layers_and_tiles() {
        let (mut app, _) = with_sprite("");
        run(
            &mut app,
            "for _, name in ipairs{ 'layeropacity', 'layervisibility', 'layerblendmode' } do
               app.sprite.events:on(name, function(ev) print(name, ev.layer == app.layer) end)
             end
             app.sprite.events:on('afteraddtile', function(ev) print(ev.sprite == app.sprite, ev.frameNumber, ev.tileIndex) end)",
        );
        app.project.doc.set_layer_opacity(1, 9);
        app.project.doc.set_layers_visible(&[1], false);
        app.scripts.lines.clear();
        app.tell_of_user();
        app.finish_scripts();
        let lines: Vec<_> = app.scripts.lines.iter().map(|line| line.text.as_str()).collect();
        assert_eq!(lines, ["layeropacity\ttrue", "layervisibility\ttrue"]);
        // Even if nothing is different.
        let layer = LayerRef::new(SpriteRef::active(&app).unwrap(), &app.project.doc, 1);
        app.scripts.heard.set_visible(layer);
        app.queue_listeners();
        app.finish_scripts();
        assert_eq!(app.scripts.lines.len(), 3);
    }

    #[test]
    fn listeners_that_take_long_can_be_stopped() {
        let mut app = App::new(&Context::default());
        app.project.doc.add_layer();
        app.run_lua("app.sprite.events:on('change', function() while true do end end) app.layer.name = 'a' print('on')");
        for _ in 0..3 {
            app.follow_scripts(&app.ctx.clone());
        }
        assert!(app.scripts.busy.is_some() && app.scripts.lines.is_empty());
        app.close_script_dialog();
        follow(&mut app);
        let lines: Vec<_> = app.scripts.lines.iter().map(|line| line.text.as_str()).collect();
        assert_eq!(lines, ["Stopped", "on"]);
    }

    #[test]
    fn listeners_may_ask_something() {
        let mut app = App::new(&Context::default());
        app.project.doc.add_layer();
        app.run_lua("app.sprite.events:on('change', function() print(app.alert('Changed')) end) app.layer.name = 'a'");
        app.follow_scripts(&app.ctx.clone());
        assert_eq!(app.scripts.asking.len(), 1);
        app.answer_script(Some(1));
        app.dialog = None;
        follow(&mut app);
        assert_eq!(app.scripts.lines.back().unwrap().text, "1");
    }

    #[test]
    fn places_that_cannot_wait_tell_later() {
        let (_, text) = with_sprite(
            "app.sprite.events:on('change', function() print('changed') end)
             table.sort({ 2, 1 }, function(a, b) app.layer.name = 'x' return a < b end)
             print('sorted')",
        );
        assert_eq!(text, "changed\nsorted");
    }

    #[test]
    fn what_is_drawn_pixel_by_pixel_is_one_change() {
        let source = "local s, count = Sprite(8, 8), 0 s.events:on('change', function() count = count + 1 print(count) end)
            local i, before = app.image, s.undoHistory.undoSteps
            for x = 0, 7 do i:putPixel(x, 1, 0xFFFFFFFF) end
            print(count, s.undoHistory.undoSteps - before)";
        // Asking for the steps ends the drawing.
        assert_eq!(ran(source).1, "1\n0\t1");
    }
}
