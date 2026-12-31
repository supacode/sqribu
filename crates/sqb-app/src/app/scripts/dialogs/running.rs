//! Goes on with scripts when something happens in their dialogs.

use std::rc::Rc;

use mlua::{IntoLuaMulti, Lua, MultiValue, Table, Value};

use super::{Event, Facts, Open, Shared, show::Told};
use crate::app::{App, scripts::{Request, Scripts}};

/// What Lua runs for an event, by this name.
const DISPATCH: &str = "sprite dialog dispatch";

/// Keeps what `dialogs.lua` made.
pub(in crate::app::scripts) fn keep(lua: &Lua, host: &Table) -> mlua::Result<()> {
    lua.set_named_registry_value(DISPATCH, host.get::<mlua::Function>("dispatch")?)
}

impl Scripts {
    /// The dialog that a script waits for, if nothing else is asked.
    pub(in crate::app) fn modal(&self) -> Option<Shared> {
        match self.asking.last().and_then(|run| run.waits.as_ref()) {
            Some(Request::Window(window)) if self.busy.is_none() => Some(Rc::clone(window)),
            _ => None,
        }
    }
}

impl App {
    /// Closes a dialog, and says so to its script.
    pub(in crate::app) fn close_script_window(&mut self, window: &Shared) {
        let Ok(mut inside) = window.try_borrow_mut() else {
            return;
        };
        if inside.open.take().is_none() {
            return;
        }
        inside.shown_size = None;
        inside.has_focus = false;
        drop(inside);
        let windows = &mut self.scripts.windows;
        if let Some(index) = windows.iter().position(|open| Rc::ptr_eq(&open.window, window)) {
            let owner = windows.remove(index).owner;
            let name = "onclose".to_owned();
            self.scripts.events.push_back(Event { owner, window: None, name, facts: Vec::new(), key: None });
        }
        self.ctx.request_repaint();
    }

    /// Has the script know what happened in a dialog.
    pub(in crate::app) fn tell_scripts(&mut self, open: &Open, told: Told) {
        let mut tell = |name: String, facts: Facts, key| {
            // Only the last place matters if the script can't keep up.
            if let Some(last) = self.scripts.events.back_mut().filter(|last| name.ends_with(".onmousemove") && last.name == name)
                && last.owner == open.owner
            {
                last.facts = facts;
                return;
            }
            // What closes it still counts.
            let (owner, window) = (open.owner.clone(), (!told.closes).then(|| Rc::clone(&open.window)));
            self.scripts.events.push_back(Event { owner, window, name, facts, key });
        };
        if told.resizes {
            tell("onresize".to_owned(), Vec::new(), None);
        }
        if told.paints {
            tell("paint".to_owned(), Vec::new(), None);
        }
        for (name, facts, key) in told.events {
            tell(name, facts, key);
        }
        if told.closes {
            self.close_script_window(&open.window);
        }
        if !self.scripts.events.is_empty() {
            self.ctx.request_repaint();
        }
    }

    /// Starts what is there for the next event, or goes on with a script whose dialog
    /// has closed. Returns whether there was anything.
    pub(in crate::app) fn follow_script_events(&mut self) -> bool {
        while let Some(event) = self.scripts.events.pop_front() {
            if event.window.as_ref().is_some_and(|window| window.borrow().open.is_none()) {
                continue;
            }
            let lua = event.owner.weak_lua().upgrade();
            let given = |lua: &Lua| -> mlua::Result<(mlua::Function, MultiValue)> {
                let facts = lua.create_table()?;
                for (name, fact) in event.facts {
                    facts.raw_set(name, fact)?;
                }
                let key = event.key.map_or(Ok(Value::Nil), |key| lua.create_userdata(key).map(Value::UserData))?;
                Ok((lua.named_registry_value(DISPATCH)?, (event.owner, event.name, facts, key).into_lua_multi(lua)?))
            };
            match given(&lua) {
                Ok((function, given)) => self.run_function("Script", function, given),
                Err(error) => self.script_failed(&error),
            }
            return true;
        }
        let has_closed = self.scripts.modal().is_some_and(|window| window.borrow().open.is_none());
        if has_closed {
            self.scripts.answer(MultiValue::new());
        }
        has_closed
    }
}
