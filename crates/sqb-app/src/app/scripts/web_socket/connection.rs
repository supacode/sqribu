//! A connection of a script, which goes on next to everything else. It connects again
//! whenever the connection is lost, until it is told to end.

#[cfg_attr(target_arch = "wasm32", path = "connection/browser.rs")]
#[cfg_attr(not(target_arch = "wasm32"), path = "connection/threads.rs")]
mod system;

use std::{
    collections::VecDeque,
    sync::{Mutex, MutexGuard, PoisonError, atomic::{AtomicBool, AtomicUsize, Ordering}},
    time::Duration,
};

use tungstenite::{Message, http::Uri};

use crate::platform::IS_WEB;

pub(super) use system::start;

/// How long it waits for something to arrive until it looks what else there
/// is to do.
const TICK: Duration = Duration::from_millis(20);
/// How long another side may take to answer at first, and to say goodbye.
const CONNECTING: Duration = Duration::from_secs(10);
const CLOSING: Duration = Duration::from_secs(1);
/// How many bytes may wait in either direction, and how many messages.
const MOST_BYTES: usize = 64 << 20;
const MOST_MESSAGES: usize = 1000;

/// What scripts know the kinds of messages by.
pub(super) const TEXT: i64 = 0;
pub(super) const OPEN: i64 = 1;
pub(super) const CLOSE: i64 = 2;
pub(super) const ERROR: i64 = 3;
pub(super) const PING: i64 = 4;
pub(super) const PONG: i64 = 5;
pub(super) const BINARY: i64 = 16;

/// Something that has arrived or happened.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct News {
    pub(super) kind: i64,
    pub(super) data: Vec<u8>,
    pub(super) error: String,
}

/// Messages that wait, with how many bytes they have.
struct Queue<T>(Mutex<(VecDeque<T>, usize)>);

impl<T> Default for Queue<T> {
    fn default() -> Self {
        Self(Mutex::new((VecDeque::new(), 0)))
    }
}

impl<T> Queue<T> {
    fn lock(&self) -> MutexGuard<'_, (VecDeque<T>, usize)> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Gives it back if there is no room. A single one always fits.
    fn push(&self, message: T, size: usize) -> Result<(), T> {
        let mut inside = self.lock();
        let is_full = inside.0.len() >= MOST_MESSAGES || inside.1.saturating_add(size) > MOST_BYTES;
        if is_full && !inside.0.is_empty() {
            return Err(message);
        }
        inside.0.push_back(message);
        inside.1 += size;
        Ok(())
    }

    fn pop(&self, size: impl FnOnce(&T) -> usize) -> Option<T> {
        let mut inside = self.lock();
        let message = inside.0.pop_front()?;
        inside.1 -= size(&message);
        Some(message)
    }
}

/// What the connection and the script share.
#[derive(Default)]
pub(super) struct Link {
    /// Whether to say goodbye and end, and whether to end at once.
    closing: AtomicBool,
    gone: AtomicBool,
    is_open: AtomicBool,
    has_ended: AtomicBool,
    news: Queue<News>,
    outgoing: Queue<Message>,
    /// How much of what was taken from there is not sent yet.
    unsent: AtomicUsize,
}

impl Link {
    pub(super) fn close(&self) {
        self.is_open.store(false, Ordering::Relaxed);
        self.closing.store(true, Ordering::Relaxed);
    }

    /// For when nobody is there any more to listen.
    pub(super) fn leave(&self) {
        self.close();
        self.gone.store(true, Ordering::Relaxed);
    }

    pub(super) fn is_open(&self) -> bool {
        self.is_open.load(Ordering::Relaxed)
    }

    pub(super) fn is_closing(&self) -> bool {
        self.closing.load(Ordering::Relaxed)
    }

    fn is_gone(&self) -> bool {
        self.gone.load(Ordering::Relaxed)
    }

    /// Whether nothing goes on any more.
    pub(super) fn has_ended(&self) -> bool {
        self.has_ended.load(Ordering::Acquire)
    }

    pub(super) fn next(&self) -> Option<News> {
        self.news.pop(|news| news.data.len())
    }

    pub(super) fn has_news(&self) -> bool {
        !self.news.lock().0.is_empty()
    }

    /// Has something sent. `false` if too much waits already.
    pub(super) fn send(&self, message: Message) -> bool {
        let size = message.len();
        self.unsent.load(Ordering::Relaxed) <= MOST_BYTES && self.outgoing.push(message, size).is_ok()
    }
}

/// Where a script wants to connect to.
#[derive(Clone, Debug)]
pub(super) struct Address(Uri);

impl Address {
    /// Only what is shown to the user as it is, with nothing in it to be mistaken for
    /// the name of the other side.
    pub(super) fn new(text: &str) -> Result<Self, String> {
        let is_bad = || format!("This is not an address of a WebSocket: {text}");
        let uri: Uri = text.parse().map_err(|_| is_bad())?;
        match uri.scheme_str() {
            Some("ws") => {}
            Some("wss") if IS_WEB => {}
            Some("wss") => return Err("Encrypted connections (wss://) don't work here, only those with ws://.".to_owned()),
            _ => return Err(is_bad()),
        }
        let is_plain = uri.authority().is_some_and(|authority| !authority.as_str().contains('@') && !authority.host().is_empty());
        if is_plain { Ok(Self(uri)) } else { Err(is_bad()) }
    }
}
