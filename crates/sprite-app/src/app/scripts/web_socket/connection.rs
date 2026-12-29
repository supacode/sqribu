//! A connection of a script, on a thread of its own. It connects again whenever the
//! connection is lost, until it is told to end.
//!
//! The thread never waits for anything longer than for a moment, but for the system
//! to look up a name. So it notices soon that nobody needs it any more.

use std::{
    collections::VecDeque,
    io::{self, ErrorKind, Read, Write},
    net::{TcpStream, ToSocketAddrs as _},
    sync::{Mutex, MutexGuard, PoisonError, atomic::{AtomicBool, AtomicUsize, Ordering}},
    time::{Duration, Instant},
};

use tungstenite::{Error, HandshakeError, Message, WebSocket, client::client, http::Uri};

/// How long the thread waits for something to arrive until it looks what else there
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

/// What the thread and the script share.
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

    /// Whether the thread is done.
    pub(super) fn has_ended(&self) -> bool {
        self.has_ended.load(Ordering::Acquire)
    }

    pub(super) fn next(&self) -> Option<News> {
        self.news.pop(|news| news.data.len())
    }

    pub(super) fn has_news(&self) -> bool {
        !self.news.lock().0.is_empty()
    }

    /// Has the thread send something. `false` if too much waits already.
    pub(super) fn send(&self, message: Message) -> bool {
        let size = message.len();
        self.unsent.load(Ordering::Relaxed) <= MOST_BYTES && self.outgoing.push(message, size).is_ok()
    }

    /// Waits until there is something else to do or it has to end.
    fn rest(&self, time: Duration) {
        let end = Instant::now() + time;
        while !self.is_closing() && Instant::now() < end {
            std::thread::sleep(TICK.min(end - Instant::now().min(end)));
        }
    }

    /// Hands something over, once there is room for it. What nobody takes makes the
    /// other side wait, instead of filling up the memory.
    fn tell(&self, kind: i64, data: Vec<u8>, error: String, wake: &dyn Fn()) {
        let size = data.len();
        let mut news = News { kind, data, error };
        while !self.is_gone() {
            match self.news.push(news, size) {
                Ok(()) => return wake(),
                Err(back) => news = back,
            }
            std::thread::sleep(TICK);
        }
    }
}

/// Reading and writing that gives up after a moment, which is called the same on all
/// systems.
struct Stream(TcpStream);

fn moment(error: io::Error) -> io::Error {
    if error.kind() == ErrorKind::TimedOut { ErrorKind::WouldBlock.into() } else { error }
}

impl Read for Stream {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        self.0.read(buffer).map_err(moment)
    }
}

impl Write for Stream {
    fn write(&mut self, buffer: &[u8]) -> io::Result<usize> {
        self.0.write(buffer).map_err(moment)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.0.flush().map_err(moment)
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
            Some("wss") => return Err("Encrypted connections (wss://) don't work here, only those with ws://.".to_owned()),
            _ => return Err(is_bad()),
        }
        let is_plain = uri.authority().is_some_and(|authority| !authority.as_str().contains('@') && !authority.host().is_empty());
        if is_plain { Ok(Self(uri)) } else { Err(is_bad()) }
    }

    fn connect(&self, link: &Link) -> Result<WebSocket<Stream>, String> {
        let words = |error: io::Error| format!("Could not connect: {error}");
        let place = format!("{}:{}", self.0.host().unwrap_or_default(), self.0.port_u16().unwrap_or(80));
        let end = Instant::now() + CONNECTING;
        let mut found = Err("Could not connect: there is no such address".to_owned());
        for address in place.to_socket_addrs().map_err(words)? {
            let left = end.saturating_duration_since(Instant::now());
            if link.is_closing() || left.is_zero() {
                break;
            }
            // Short, or closing would have to wait for it.
            found = connect_to(&address, left, link).map_err(words);
            if found.is_ok() {
                break;
            }
        }
        let stream = found?;
        let prepared = stream.set_read_timeout(Some(TICK)).and_then(|()| stream.set_write_timeout(Some(TICK)));
        prepared.and_then(|()| stream.set_nodelay(true)).map_err(words)?;
        let mut shaking = client(self.0.clone(), Stream(stream));
        loop {
            match shaking {
                Ok((socket, _)) => return Ok(socket),
                Err(HandshakeError::Failure(error)) => return Err(error.to_string()),
                Err(HandshakeError::Interrupted(_)) if link.is_closing() || Instant::now() > end => {
                    return Err("Could not connect: there was no answer".to_owned());
                }
                Err(HandshakeError::Interrupted(middle)) => shaking = middle.handshake(),
            }
        }
    }
}

/// Waits on another thread, as that can't be stopped, but ends on its own.
fn connect_to(address: &std::net::SocketAddr, left: Duration, link: &Link) -> io::Result<TcpStream> {
    let (sender, receiver) = std::sync::mpsc::channel();
    let address = *address;
    std::thread::Builder::new().name("connecting".into()).spawn(move || sender.send(TcpStream::connect_timeout(&address, left)))?;
    loop {
        match receiver.recv_timeout(TICK) {
            Ok(result) => return result,
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) if !link.is_closing() => {}
            Err(_) => return Err(ErrorKind::TimedOut.into()),
        }
    }
}

fn is_moment(error: &Error) -> bool {
    matches!(error, Error::Io(error) if matches!(error.kind(), ErrorKind::WouldBlock | ErrorKind::Interrupted))
}

/// Sends and receives until the connection ends. Returns why, if that was no goodbye.
fn talk(socket: &mut WebSocket<Stream>, link: &Link, wake: &dyn Fn()) -> Option<String> {
    let mut goodbye = None;
    loop {
        if link.is_gone() {
            let _ = socket.close(None);
            let _ = socket.flush();
            return None;
        }
        if goodbye.is_some_and(|start: Instant| start.elapsed() > CLOSING) {
            return None;
        }
        // What was sent before it was closed still goes out.
        while link.unsent.load(Ordering::Relaxed) == 0
            && let Some(message) = link.outgoing.pop(Message::len)
        {
            let size = message.len();
            match socket.send(message) {
                Ok(()) => {}
                Err(error) if is_moment(&error) => link.unsent.store(size.max(1), Ordering::Relaxed),
                Err(error) => return Some(error.to_string()),
            }
        }
        if link.unsent.load(Ordering::Relaxed) > 0 {
            match socket.flush() {
                Ok(()) => link.unsent.store(0, Ordering::Relaxed),
                Err(error) if is_moment(&error) => {}
                Err(error) => return Some(error.to_string()),
            }
        }
        if link.is_closing() && goodbye.is_none() && link.unsent.load(Ordering::Relaxed) == 0 {
            goodbye = Some(Instant::now());
            let _ = socket.close(None);
        }
        let (kind, data) = match socket.read() {
            Ok(Message::Text(text)) => (TEXT, text.as_bytes().to_vec()),
            Ok(Message::Binary(data)) => (BINARY, data.to_vec()),
            Ok(Message::Ping(data)) => (PING, data.to_vec()),
            Ok(Message::Pong(data)) => (PONG, data.to_vec()),
            Ok(Message::Close(_) | Message::Frame(_)) => continue,
            Err(Error::ConnectionClosed | Error::AlreadyClosed) => return None,
            Err(error) if is_moment(&error) => continue,
            Err(_) if goodbye.is_some() => return None,
            Err(error) => return Some(error.to_string()),
        };
        link.tell(kind, data, String::new(), wake);
    }
}

/// Connects, again and again if need be, until the link is closed. It waits longer
/// each time, between both times.
fn keep_connected(address: &Address, (shortest, longest): (Duration, Duration), link: &Link, wake: &dyn Fn()) {
    let mut wait = shortest;
    while !link.is_closing() {
        match address.connect(link) {
            Ok(mut socket) => {
                wait = shortest;
                link.is_open.store(true, Ordering::Relaxed);
                link.tell(OPEN, Vec::new(), String::new(), wake);
                let problem = talk(&mut socket, link, wake);
                link.is_open.store(false, Ordering::Relaxed);
                // It was meant for this one.
                while link.outgoing.pop(Message::len).is_some() {}
                link.unsent.store(0, Ordering::Relaxed);
                link.tell(CLOSE, Vec::new(), problem.unwrap_or_default(), wake);
            }
            Err(_) if link.is_closing() => break,
            Err(problem) => link.tell(ERROR, Vec::new(), problem, wake),
        }
        link.rest(wait);
        wait = (wait * 2).min(longest);
    }
}

/// Starts the thread. `wake` is called when there are news.
pub(super) fn start(address: Address, waits: (Duration, Duration), link: std::sync::Arc<Link>, wake: impl Fn() + Send + 'static) -> io::Result<()> {
    std::thread::Builder::new().name("script connection".into()).spawn(move || {
        keep_connected(&address, waits, &link, &wake);
        link.has_ended.store(true, Ordering::Release);
        wake();
    })?;
    Ok(())
}
