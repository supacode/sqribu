//! The connection of a browser, which is asked in short turns how it is doing.

use std::{cell::RefCell, collections::VecDeque, io, rc::Rc, sync::{Arc, atomic::Ordering}, time::Duration};

use tungstenite::Message;
use wasm_bindgen::{JsCast as _, prelude::*};
use wasm_bindgen_futures::spawn_local;
use web_sys::{MessageEvent, WebSocket};
use web_time::Instant;

use super::{Address, BINARY, CLOSE, CLOSING, CONNECTING, ERROR, Link, News, OPEN, TEXT, TICK};
use crate::web::rest;

/// Hands something over, once there is room for it.
async fn tell(link: &Link, kind: i64, data: Vec<u8>, error: String, wake: &dyn Fn()) {
    let size = data.len();
    let mut news = News { kind, data, error };
    while !link.is_gone() {
        match link.news.push(news, size) {
            Ok(()) => return wake(),
            Err(back) => news = back,
        }
        rest(TICK).await;
    }
}

struct Socket {
    socket: WebSocket,
    arrived: Rc<RefCell<VecDeque<(i64, Vec<u8>)>>>,
    /// Has to be there as long as something can arrive.
    _listener: Closure<dyn FnMut(MessageEvent)>,
}

impl Drop for Socket {
    fn drop(&mut self) {
        self.socket.set_onmessage(None);
        let _ = self.socket.close();
    }
}

impl Socket {
    async fn new(address: &Address, link: &Link) -> Result<Self, String> {
        let socket = WebSocket::new(&address.0.to_string()).map_err(|_| "Could not connect: the browser does not allow it".to_owned())?;
        socket.set_binary_type(web_sys::BinaryType::Arraybuffer);
        let arrived = Rc::new(RefCell::new(VecDeque::new()));
        let inside = Rc::clone(&arrived);
        let listener = Closure::new(move |event: MessageEvent| {
            let data = event.data();
            let message = match data.as_string() {
                Some(text) => (TEXT, text.into_bytes()),
                None => (BINARY, js_sys::Uint8Array::new(&data).to_vec()),
            };
            inside.borrow_mut().push_back(message);
        });
        socket.set_onmessage(Some(listener.as_ref().unchecked_ref()));
        let connection = Self { socket, arrived, _listener: listener };
        let end = Instant::now() + CONNECTING;
        loop {
            match connection.socket.ready_state() {
                WebSocket::OPEN => return Ok(connection),
                WebSocket::CONNECTING if !link.is_closing() && Instant::now() < end => rest(TICK).await,
                WebSocket::CONNECTING => return Err("Could not connect: there was no answer".to_owned()),
                // The browser does not say more to pages.
                _ => return Err("Could not connect: there was no answer, or it was refused".to_owned()),
            }
        }
    }

    fn send(&self, message: Message) -> Result<(), String> {
        let sent = match message {
            Message::Text(text) => self.socket.send_with_str(&text),
            Message::Binary(data) => self.socket.send_with_u8_array(&data),
            _ => return Err("Browsers can't send pings".to_owned()),
        };
        sent.map_err(|_| "Could not send it".to_owned())
    }

    /// Sends and receives until the connection ends.
    async fn talk(&self, link: &Link, wake: &dyn Fn()) {
        let mut goodbye: Option<Instant> = None;
        loop {
            if link.is_gone() || goodbye.is_some_and(|start| start.elapsed() > CLOSING) {
                return;
            }
            // What was sent before it was closed still goes out.
            while let Some(message) = link.outgoing.pop(Message::len) {
                if let Err(problem) = self.send(message) {
                    tell(link, ERROR, Vec::new(), problem, wake).await;
                }
            }
            link.unsent.store(self.socket.buffered_amount() as usize, Ordering::Relaxed);
            if link.is_closing() && goodbye.is_none() {
                goodbye = Some(Instant::now());
                let _ = self.socket.close();
            }
            let has_ended = self.socket.ready_state() == WebSocket::CLOSED;
            loop {
                let next = self.arrived.borrow_mut().pop_front();
                let Some((kind, data)) = next else {
                    break;
                };
                tell(link, kind, data, String::new(), wake).await;
            }
            if has_ended {
                return;
            }
            rest(TICK).await;
        }
    }
}

async fn wait(link: &Link, time: Duration) {
    let end = Instant::now() + time;
    while !link.is_closing() && Instant::now() < end {
        rest(TICK).await;
    }
}

/// Connects, again and again if need be, until the link is closed. It waits longer
/// each time, between both times. `wake` is called when there are news.
pub(in super::super) fn start(
    address: Address,
    (shortest, longest): (Duration, Duration),
    link: Arc<Link>,
    wake: impl Fn() + Send + 'static,
) -> io::Result<()> {
    spawn_local(async move {
        let mut pause = shortest;
        while !link.is_closing() {
            match Socket::new(&address, &link).await {
                Ok(socket) => {
                    pause = shortest;
                    link.is_open.store(true, Ordering::Relaxed);
                    tell(&link, OPEN, Vec::new(), String::new(), &wake).await;
                    socket.talk(&link, &wake).await;
                    link.is_open.store(false, Ordering::Relaxed);
                    // It was meant for this one.
                    while link.outgoing.pop(Message::len).is_some() {}
                    link.unsent.store(0, Ordering::Relaxed);
                    tell(&link, CLOSE, Vec::new(), String::new(), &wake).await;
                }
                Err(_) if link.is_closing() => break,
                Err(problem) => tell(&link, ERROR, Vec::new(), problem, &wake).await,
            }
            wait(&link, pause).await;
            pause = (pause * 2).min(longest);
        }
        link.has_ended.store(true, Ordering::Release);
        wake();
    });
    Ok(())
}
