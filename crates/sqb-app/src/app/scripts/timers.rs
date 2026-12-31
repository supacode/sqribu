//! Functions of scripts that run again and again.

use eframe::egui::Context;
use mlua::{AnyUserData, Lua, UserData, UserDataFields, UserDataMethods, Value};

use super::{App, dialogs::{self, Event}, host};

/// The shortest and the usual time between two calls, in seconds.
const SHORTEST: f64 = 0.001;
const USUAL: f64 = 0.1;
/// What the function is known by.
const TICK: &str = "ontick";

struct Timer {
    interval: f64,
    /// When it is due next, if it runs.
    next: Option<f64>,
}

fn interval(value: &Value) -> f64 {
    let seconds = match value {
        Value::Integer(number) => *number as f64,
        Value::Number(number) => *number,
        Value::String(text) => text.to_str().ok().and_then(|text| text.trim().parse().ok()).unwrap_or(0.0),
        _ => 0.0,
    };
    // Which no number is too large for, nor none at all.
    if seconds.is_nan() { SHORTEST } else { seconds.clamp(SHORTEST, 1e9) }
}

fn now() -> mlua::Result<f64> {
    host::with(|app| Ok(app.ctx.input(|i| i.time)))
}

impl UserData for Timer {
    fn add_fields<F: UserDataFields<Self>>(fields: &mut F) {
        fields.add_meta_field("__name", "Timer");
        fields.add_field_method_get("interval", |_, this| Ok(this.interval));
        fields.add_field_method_set("interval", |_, this, seconds: Value| {
            let now = now()?;
            this.interval = interval(&seconds);
            this.next = this.next.map(|next| next.min(now + this.interval));
            Ok(())
        });
        fields.add_field_method_get("isRunning", |_, this| Ok(this.next.is_some()));
    }

    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        super::lenient(methods);
        methods.add_function("start", |_, timer: AnyUserData| {
            let now = now()?;
            {
                let mut this = timer.borrow_mut::<Self>()?;
                this.next = Some(now + this.interval);
            }
            host::with(|app| {
                if !app.scripts.timers.contains(&timer) {
                    app.scripts.timers.push(timer);
                }
                app.ctx.request_repaint();
                Ok(())
            })
        });
        methods.add_function("stop", |_, timer: AnyUserData| {
            timer.borrow_mut::<Self>()?.next = None;
            host::with(|app| {
                app.scripts.timers.retain(|other| *other != timer);
                // It may be about to be called.
                app.scripts.events.retain(|event| event.owner != timer);
                Ok(())
            })
        });
    }
}

pub(super) fn install(lua: &Lua) -> mlua::Result<()> {
    let new = lua.create_function(|lua, options: Value| {
        let options = options.as_table();
        let get = |name: &str| options.map_or(Ok(Value::Nil), |options| options.get::<Value>(name));
        let interval = match get("interval")? {
            Value::Nil => USUAL,
            seconds => interval(&seconds),
        };
        let timer = lua.create_userdata(Timer { interval, next: None })?;
        if let function @ Value::Function(_) = get(TICK)? {
            dialogs::functions(lua, &timer)?.raw_set(TICK, function)?;
        }
        Ok(timer)
    })?;
    lua.globals().set("Timer", new)
}

impl App {
    /// Has those timers call their functions that are due. A call that comes too late
    /// for the next one takes its place.
    pub(super) fn follow_timers(&mut self, ctx: &Context) {
        if self.scripts.timers.is_empty() || self.scripts.headless {
            return;
        }
        let now = ctx.input(|i| i.time);
        let mut soonest = f64::INFINITY;
        for owner in self.scripts.timers.clone() {
            let Ok(mut timer) = owner.borrow_mut::<Timer>() else {
                continue;
            };
            let Some(next) = timer.next else {
                continue;
            };
            if next <= now {
                let steps = ((now - next) / timer.interval).floor() + 1.0;
                timer.next = Some(next + steps * timer.interval);
                drop(timer);
                if !self.scripts.events.iter().any(|event| event.owner == owner) {
                    self.scripts.events.push_back(Event { owner, window: None, name: TICK.to_owned(), facts: Vec::new(), key: None });
                }
            } else {
                soonest = soonest.min(next - now);
                continue;
            }
            soonest = 0.0;
        }
        if soonest.is_finite() {
            ctx.request_repaint_after(std::time::Duration::from_secs_f64(soonest));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn timers_need_a_window() {
        let mut app = App::new(&Context::default());
        app.scripts.headless = true;
        let source = "local t = Timer{ interval=0.5, ontick=function() print('no') end }
            assert(t.interval == 0.5 and not t.isRunning and Timer().interval == 0.1)
            t:start() assert(t.isRunning)
            for _, odd in ipairs{ 0 / 0, -1, math.huge, 'x', {} } do t.interval = odd assert(t.interval >= 0.001) end
            t:stop() assert(not t.isRunning)
            t:start()";
        app.run_script("Test", source, "=test", &[]);
        app.finish_scripts();
        app.follow_timers(&app.ctx.clone());
        app.finish_scripts();
        assert!(app.scripts.lines.is_empty() && !app.scripts.failed);
    }

    #[test]
    fn timers_call_until_they_stop() {
        let mut app = App::new(&Context::default());
        let mut time = 0.0;
        let mut pass = |app: &mut App, by: f64| {
            time += by;
            let input = eframe::egui::RawInput { time: Some(time), ..Default::default() };
            let ctx = app.ctx.clone();
            ctx.run_ui(input, |ui| app.follow_scripts(ui.ctx())).textures_delta.clear();
            app.scripts.lines.len()
        };
        let source = "count = 0
            t = Timer{ interval=0.5, ontick=function() count = count + 1 print(count) if count == 3 then t:stop() end end }
            t:start()";
        app.run_script("Test", source, "=test", &[]);
        assert_eq!(pass(&mut app, 0.1), 0);
        assert_eq!(pass(&mut app, 0.3), 0);
        assert_eq!(pass(&mut app, 0.3), 1);
        // Those that were missed are not made up for.
        assert_eq!(pass(&mut app, 5.0), 2);
        assert_eq!(pass(&mut app, 0.1), 2);
        assert_eq!(pass(&mut app, 0.5), 3);
        assert_eq!(pass(&mut app, 0.5), 3);
        assert!(app.scripts.timers.is_empty());

        // An error is said once, and one that waits is not called again meanwhile.
        app.run_script("Test", "t = Timer{ interval=0.1, ontick=function() error('no') end } t:start()", "=test", &[]);
        for _ in 0..5 {
            pass(&mut app, 0.2);
            app.dialog = None;
        }
        assert_eq!(app.scripts.lines.iter().filter(|line| line.is_error).count(), 1);
        app.run_script("Test", "t:stop() t = Timer{ interval=0.1, ontick=function() app.alert('x') end } t:start()", "=test", &[]);
        for _ in 0..5 {
            pass(&mut app, 0.2);
        }
        assert_eq!(app.scripts.asking.len(), 1);
    }
}
