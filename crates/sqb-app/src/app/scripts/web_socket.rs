//! `WebSocket`: connections to other programs, which are asked for first. What
//! arrives is given to a function of the script, one after the other.

mod connection;

use std::{sync::Arc, time::Duration};

use eframe::egui::Context;
use mlua::{AnyUserData, Function, Lua, MultiValue, Table, UserData, UserDataFields, UserDataMethods, Value};
use tungstenite::Message;

use super::{
    App, HOST, Scripts,
    access::{Need, guard, number_of},
    dialogs, host,
    parts::error,
};
use connection::{Address, BINARY, CLOSE, ERROR, Link, OPEN, PING, PONG, TEXT};

/// What the function is known by.
const RECEIVE: &str = "onreceive";
/// How long it waits before it connects again, at first and at most, in seconds.
const WAITS: (f64, f64) = (1.0, 10.0);
/// What pings can hold.
const MOST_PINGED: usize = 125;
/// How much may wait for scripts until no more is given to them.
const MOST_WAITING: usize = 100;

struct Socket {
    /// What the script has given, and what that means. There may be none.
    url: String,
    address: Option<Address>,
    waits: (Duration, Duration),
    link: Option<Arc<Link>>,
}

/// One that is connected or tries to be.
pub(super) struct Connected {
    link: Arc<Link>,
    /// What scripts can tell it from others by.
    number: u64,
    receive: Option<Function>,
}

impl Drop for Socket {
    /// Nobody can reach it any more, or the app closes.
    fn drop(&mut self) {
        if let Some(link) = &self.link {
            link.leave();
        }
    }
}

impl Socket {
    fn send(&self, message: Message, what: &str) -> mlua::Result<()> {
        let link = self.link.as_ref().filter(|link| link.is_open());
        let link = link.ok_or_else(|| error(format!("WebSocket is not connected, can't send {what}")))?;
        if link.send(message) { Ok(()) } else { Err(error(format!("WebSocket failed to send {what}"))) }
    }
}

/// All that was given in one piece.
fn joined(parts: &MultiValue) -> mlua::Result<Vec<u8>> {
    let mut data = Vec::new();
    for part in parts {
        match part {
            Value::String(text) => data.extend_from_slice(&text.as_bytes()),
            Value::Integer(_) | Value::Number(_) => data.extend_from_slice(part.to_string()?.as_bytes()),
            _ => return Err(error("WebSocket can only send texts")),
        }
    }
    Ok(data)
}

impl Scripts {
    /// Ends the connections of the Lua with this number that tell it something.
    pub(super) fn leave_sockets(&mut self, number: u64) {
        self.sockets.retain(|socket| {
            let is_own = socket.receive.as_ref().is_some_and(|receive| number_of(&receive.weak_lua().upgrade()) == number);
            if is_own {
                socket.link.leave();
            }
            !is_own
        });
    }
}

impl UserData for Socket {
    fn add_fields<F: UserDataFields<Self>>(fields: &mut F) {
        fields.add_meta_field("__name", "WebSocket");
        fields.add_field_method_get("url", |_, this| Ok(this.url.clone()));
    }

    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        super::lenient(methods);
        methods.add_function("connect", |lua, socket: AnyUserData| {
            let receive = dialogs::functions(lua, &socket)?.raw_get::<Option<Function>>(RECEIVE)?;
            let mut this = socket.borrow_mut::<Self>()?;
            if this.link.as_ref().is_some_and(|link| !link.is_closing()) {
                return Ok(());
            }
            let address = this.address.clone().ok_or_else(|| error("WebSocket needs a url to connect to"))?;
            let link = Arc::new(Link::default());
            let (waits, own) = (this.waits, Arc::clone(&link));
            host::with(|app| {
                let ctx = app.ctx.clone();
                connection::start(address, waits, own, move || ctx.request_repaint()).map_err(error)?;
                app.scripts.socket_count += 1;
                app.scripts.sockets.push(Connected { link: Arc::clone(&link), number: app.scripts.socket_count, receive });
                Ok(())
            })?;
            this.link = Some(link);
            Ok(())
        });
        methods.add_method("close", |_, this, ()| {
            if let Some(link) = &this.link {
                link.close();
            }
            Ok(())
        });
        methods.add_method("sendText", |_, this, parts: MultiValue| {
            let text = String::from_utf8(joined(&parts)?).map_err(|_| error("WebSocket failed to send text, as it is no UTF-8"))?;
            this.send(Message::text(text), "text")
        });
        methods.add_method("sendBinary", |_, this, parts: MultiValue| this.send(Message::binary(joined(&parts)?), "data"));
        methods.add_method("sendPing", |_, this, parts: MultiValue| {
            let data = joined(&parts)?;
            if data.len() > MOST_PINGED {
                return Err(error(format!("WebSocket failed to send ping, which can have {MOST_PINGED} bytes")));
            }
            this.send(Message::Ping(data.into()), "ping")
        });
    }
}

fn seconds(value: &Value, usual: f64) -> Duration {
    let seconds = match value {
        Value::Integer(number) => *number as f64,
        Value::Number(number) => *number,
        _ => usual,
    };
    // Often enough, and no number is too large.
    Duration::from_secs_f64(if seconds.is_nan() { usual } else { seconds.clamp(0.1, 3600.0) })
}

/// `WebSocket{ … }`. Whoever has one may connect to its address and no other.
fn new(lua: &Lua, options: &Value) -> mlua::Result<MultiValue> {
    let get = |name: &str| options.as_table().map_or(Ok(Value::Nil), |options| options.get::<Value>(name));
    let url = match get("url")? {
        Value::String(url) => url.to_str().map_err(|_| error("The url of a WebSocket has to be UTF-8"))?.to_owned(),
        _ => String::new(),
    };
    let address = if url.is_empty() { None } else { Some(Address::new(&url).map_err(error)?) };
    let shortest = seconds(&get("minreconnectwait")?, WAITS.0);
    let longest = seconds(&get("maxreconnectwait")?, WAITS.1).max(shortest);
    let receive = get(RECEIVE)?;
    let need = address.is_some().then(|| Need::address(&url));
    let make = || {
        let socket = lua.create_userdata(Socket { url, address, waits: (shortest, longest), link: None })?;
        if receive.is_function() {
            dialogs::functions(lua, &socket)?.raw_set(RECEIVE, receive)?;
        }
        Ok(socket)
    };
    match need {
        Some(need) => guard(lua, need, make),
        None => Ok(MultiValue::from_vec(vec![Value::UserData(make()?)])),
    }
}

pub(super) fn install(lua: &Lua, host: &Table) -> mlua::Result<()> {
    host.set("new_socket", lua.create_function(|lua, options: Value| new(lua, &options))?)?;
    host.set("socket_listens", lua.create_function(|_, number: u64| {
        host::with(|app| Ok(app.scripts.sockets.iter().any(|socket| socket.number == number && socket.receive.is_some())))
    })?)?;
    // It hears nothing any more.
    host.set("stop_socket", lua.create_function(|_, number: u64| {
        host::with(|app| {
            if let Some(socket) = app.scripts.sockets.iter_mut().find(|socket| socket.number == number) {
                socket.receive = None;
                socket.link.close();
            }
            Ok(())
        })
    })?)?;
    let kinds = [
        ("TEXT", TEXT), ("OPEN", OPEN), ("CLOSE", CLOSE), ("ERROR", ERROR), ("PING", PING), ("PONG", PONG),
        // Those only arrive as a whole here.
        ("FRAGMENT", 6),
        ("BINARY", BINARY),
    ];
    lua.globals().set("WebSocketMessageType", lua.create_table_from(kinds)?)
}

impl App {
    /// Has scripts know what has arrived.
    pub(super) fn follow_sockets(&mut self, ctx: &Context) {
        if self.scripts.sockets.is_empty() || self.scripts.headless {
            return;
        }
        for place in 0..self.scripts.sockets.len() {
            // The rest waits, and at some point the other side does.
            while self.scripts.ready.len() < MOST_WAITING {
                let socket = &self.scripts.sockets[place];
                let Some(news) = socket.link.next() else {
                    break;
                };
                let (Some(receive), number) = (socket.receive.clone(), socket.number) else {
                    continue;
                };
                let lua = receive.weak_lua().upgrade();
                let given = || Ok((lua.named_registry_value::<Table>(HOST)?.get::<Function>("receive")?, (number, receive, news.kind, lua.create_string(&news.data)?, news.error)));
                match { given }() {
                    Ok((function, given)) => self.run_function("Script", function, given),
                    Err(error) => self.script_failed(&error),
                }
            }
        }
        if self.scripts.ready.len() >= MOST_WAITING {
            ctx.request_repaint();
        }
        // Once the last ones have been told that it is over.
        if self.scripts.ready.is_empty() {
            self.scripts.sockets.retain(|socket| !socket.link.has_ended() || socket.link.has_news());
        }
    }
}

#[cfg(test)]
mod tests;
