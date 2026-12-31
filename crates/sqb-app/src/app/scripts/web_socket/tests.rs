use std::{net::{TcpListener, TcpStream}, time::Instant};

use tungstenite::{WebSocket, accept};

use super::{super::{Request, tests::ran}, *};

/// Another side on this computer, at a place that the system picks.
struct Server(TcpListener);

impl Server {
    fn new() -> Self {
        Self(TcpListener::bind("127.0.0.1:0").unwrap())
    }

    fn url(&self) -> String {
        format!("ws://{}/x", self.0.local_addr().unwrap())
    }

    /// Runs something with the first one who connects.
    fn serve<R: Send + 'static>(self, serve: impl FnOnce(&Self, WebSocket<TcpStream>) -> R + Send + 'static) -> std::thread::JoinHandle<R> {
        std::thread::spawn(move || {
            let socket = self.take();
            serve(&self, socket)
        })
    }

    fn take(&self) -> WebSocket<TcpStream> {
        let (stream, _) = self.0.accept().unwrap();
        stream.set_read_timeout(Some(Duration::from_secs(20))).unwrap();
        accept(stream).unwrap()
    }
}

fn started(source: &str, url: &str) -> App {
    let mut app = App::new(&Context::default());
    app.run_script("Test", &source.replace("URL", url), "=test", &[]);
    app
}

/// Goes on until something is so.
fn follow(app: &mut App, until: impl Fn(&App) -> bool) {
    let start = Instant::now();
    while !until(app) {
        app.follow_scripts(&app.ctx.clone());
        assert!(start.elapsed() < Duration::from_secs(20), "It takes too long: {}", text(app));
        std::thread::sleep(Duration::from_millis(2));
    }
}

fn asks(app: &App) -> bool {
    matches!(app.scripts.asking.last().and_then(|run| run.waits.as_ref()), Some(Request::Access(_)))
}

fn text(app: &App) -> String {
    app.scripts.lines.iter().map(|line| line.text.as_str()).collect::<Vec<_>>().join("\n")
}

/// Whether the threads have noticed that they are not needed.
fn ends(links: &[Arc<Link>]) -> bool {
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(10) {
        if links.iter().all(|link| link.has_ended()) {
            return true;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    false
}

const NAMES: &str = "names = {} for name, kind in pairs(WebSocketMessageType) do names[kind] = name end\n";

#[test]
fn messages_go_both_ways() {
    let server = Server::new();
    let url = server.url();
    let other = server.serve(|_, mut socket| {
        let mut heard = Vec::new();
        socket.send(Message::text("hello")).unwrap();
        while let Ok(message) = socket.read() {
            if message.is_close() {
                continue;
            }
            heard.push(message.clone());
            if message.is_text() {
                socket.send(Message::binary(vec![0, 255, 7])).unwrap();
            }
        }
        heard
    });
    let source = "ws = WebSocket{ url='URL', deflate=true, onreceive=function(kind, data, err)
            print(names[kind], #data, data:byte(-1), err)
            if kind == WebSocketMessageType.TEXT then ws:sendPing('p') ws:sendText('a', 1, 'ü') end
            if kind == WebSocketMessageType.BINARY then ws:sendBinary('\\0', data) ws:close() end
        end }
        print(ws.url == 'URL', pcall(ws.sendText, ws, 'x'))
        ws:connect() ws:connect()";
    let mut app = started(&format!("{NAMES}{source}"), &url);
    follow(&mut app, asks);
    // Nothing happens before that is allowed.
    assert!(app.scripts.sockets.is_empty());
    app.answer_access(true);
    follow(&mut app, |app| text(app).contains("CLOSE"));
    assert_eq!(
        text(&app),
        "true\tfalse\ttest:7: WebSocket is not connected, can't send text\nOPEN\t0\tnil\t\nTEXT\t5\t111\t\nPONG\t1\t112\t\nBINARY\t3\t7\t\nCLOSE\t0\tnil\t",
    );
    follow(&mut app, |app| app.scripts.sockets.is_empty());
    let heard = other.join().unwrap();
    assert_eq!(heard, [Message::Ping("p".into()), Message::text("a1ü"), Message::binary(vec![0, 0, 255, 7])]);
}

#[test]
fn it_connects_again_until_it_is_closed() {
    let server = Server::new();
    let url = server.url();
    let other = server.serve(|server, socket| {
        // It just goes away.
        drop(socket);
        let mut second = server.take();
        while second.read().is_ok() {}
    });
    let source = "ws = WebSocket{ url='URL', minreconnectwait=0, onreceive=function(kind) print(names[kind]) end } ws:connect()";
    let mut app = started(&format!("{NAMES}{source}"), &url);
    follow(&mut app, asks);
    app.answer_access(true);
    follow(&mut app, |app| text(app).matches("OPEN").count() == 2);
    app.run_script("Test", "ws:close()", "=test", &[]);
    follow(&mut app, |app| app.scripts.sockets.is_empty());
    assert_eq!(text(&app), "OPEN\nCLOSE\nOPEN\nCLOSE");
    other.join().unwrap();
}

#[test]
fn no_thread_stays_behind() {
    // One that is connected, one that gets no answer, and one with nobody there.
    let (server, silent, closed) = (Server::new(), Server::new(), Server::new());
    let urls = [server.url(), silent.url(), closed.url()];
    drop(closed);
    let other = server.serve(|_, mut socket| while socket.read().is_ok() {});
    let list = urls.iter().map(|url| format!("'{url}'")).collect::<Vec<_>>().join(", ");
    let mut app = started(&format!("sockets = {{}} for i, url in ipairs{{ {list} }} do sockets[i] = WebSocket{{ url=url }} sockets[i]:connect() end"), "");
    for _ in 0..3 {
        follow(&mut app, asks);
        app.answer_access(true);
    }
    follow(&mut app, |app| app.scripts.sockets.len() == 3 && app.scripts.sockets[0].link.is_open());
    let links: Vec<_> = app.scripts.sockets.iter().map(|socket| Arc::clone(&socket.link)).collect();
    assert!(links.iter().all(|link| !link.has_ended()));
    drop(app);
    assert!(ends(&links));
    other.join().unwrap();
}

#[test]
fn it_ends_when_nobody_has_it_or_its_function_fails() {
    let server = Server::new();
    let source = "WebSocket{ url='URL' }:connect()";
    let mut app = started(source, &server.url());
    follow(&mut app, asks);
    app.answer_access(true);
    follow(&mut app, |app| app.scripts.sockets.len() == 1 && app.scripts.ready.is_empty() && !app.scripts.needs_dialog());
    let links = [Arc::clone(&app.scripts.sockets[0].link)];
    app.run_script("Test", "collectgarbage() collectgarbage()", "=test", &[]);
    follow(&mut app, |app| app.scripts.sockets.is_empty());
    assert!(ends(&links));

    let server = Server::new();
    let url = server.url();
    let other = server.serve(|_, mut socket| {
        for _ in 0..50 {
            let _ = socket.send(Message::text("x"));
        }
        while socket.read().is_ok() {}
    });
    let mut app = started("ws = WebSocket{ url='URL', onreceive=function(kind) if kind == 0 then error('no') end end } ws:connect()", &url);
    follow(&mut app, asks);
    app.answer_access(true);
    follow(&mut app, |app| app.scripts.failed);
    app.dialog = None;
    follow(&mut app, |app| app.scripts.sockets.is_empty());
    assert_eq!(text(&app), "test:1: no");
    other.join().unwrap();
}

#[test]
fn addresses_are_what_they_look_like() {
    for (url, problem) in [
        ("wss://example.com", "Encrypted connections (wss://) don't work here, only those with ws://."),
        ("http://example.com", "This is not an address"),
        ("ws://", "This is not an address"),
        ("ws://good.com@bad.com/", "This is not an address"),
        ("ws://a b/", "This is not an address"),
        ("ws://good.com\\\\n/", "This is not an address"),
        ("example.com", "This is not an address"),
    ] {
        assert!(ran(&format!("WebSocket{{ url='{url}' }}")).1.contains(problem), "{url}");
    }
    // Without one there is nothing to ask, nor to connect to.
    assert!(ran("local ws = WebSocket() ws:close() ws:connect()").1.ends_with("WebSocket needs a url to connect to"));
    // Odd values do no harm, and there is nothing to be told without a window.
    let source = "for _, odd in ipairs{ 0 / 0, -1, math.huge, 'x', {} } do WebSocket{ url='ws://127.0.0.1:1', minreconnectwait=odd, maxreconnectwait=odd, onreceive=odd } end
        local ws = WebSocket{ url='ws://127.0.0.1:1', onreceive=print } ws:connect() ws:close()
        print(pcall(ws.sendPing, ws, ('x'):rep(200)))";
    assert_eq!(ran(source).1, "false\ttest:3: WebSocket failed to send ping, which can have 125 bytes");
}
