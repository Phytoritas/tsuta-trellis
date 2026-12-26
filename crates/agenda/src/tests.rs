//! Only a loopback listener is reachable in test builds. No browser is launched.
use super::*;
use crate::clock::{Span, Window, now, today};
use crate::http::{Http, Options};
use crate::store::{Book, Item, Login, Saved, Tokens};
use serde_json::{Value, json};
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::AtomicUsize;
use std::time::Duration;

mod accounts;
mod events;

const GOOGLE: Service = Service::Google;
const KAKAO: Service = Service::Kakao;

fn keys() -> Keys {
    Keys { id: "a test app".to_owned(), secret: "invented-test-secret".to_owned() }
}

fn saved() -> Saved {
    let tokens = Tokens { access: "access-value".to_owned(), refresh: "refresh-value".to_owned(), until: now() + 3600 };
    Saved { keys: Some(keys()), login: Some(Login { tokens, account: String::new(), books: Vec::new(), heard: None }) }
}

fn draft() -> Draft {
    Draft {
        title: "식물 광합성".to_owned(), memo: "07:30 & 09:30".to_owned(), time: Time::Days { first: today(), count: 2 }
    }
}

fn google_row() -> Value {
    let span = Span::written(draft().time).unwrap();
    json!({
        "id": "one", "summary":draft().title, "description":draft().memo,
        "start":{"date": clock::iso(span.start, true)}, "end":{"date": clock::iso(span.end, true)},
        "etag": "\"1\"", "recurringEventId":"parent"
    })
}

fn daybook() -> Book {
    let item = Item {
        title: Some(draft().title),
        memo: draft().memo,
        span: Span::written(draft().time).unwrap(),
        editable: true,
        repeats: true,
        etag: Some("\"1\"".to_owned()),
    };
    Book {
        calendar: Calendar { id: "primary".to_owned(), name: "Research".to_owned(), colour: None, writable: true, shown: true },
        events: [("one".to_owned(), item)].into(),
        cursors: Vec::new(),
    }
}

fn id(service: Service) -> EventId {
    EventId { service, calendar: "primary".to_owned(), id: "one".to_owned() }
}

struct Folder(PathBuf);

impl Folder {
    fn new() -> Self {
        static NO: AtomicUsize = AtomicUsize::new(0);
        let no = NO.fetch_add(1, Ordering::Relaxed);
        let name = format!("tsuta-agenda-{}-{no}-{}", std::process::id(), now());
        let path = std::env::temp_dir().join(name);
        std::fs::create_dir(&path).unwrap();
        Self(path)
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(self.0.join("agenda.dat"));
        let _ = std::fs::remove_file(self.0.join("agenda.dat.new"));
        let _ = std::fs::remove_dir(&self.0);
    }
}

fn ok(value: Value) -> String {
    response(200, &value.to_string())
}

fn response(status: u32, body: &str) -> String {
    format!(
        "HTTP/1.1 {status} Reply\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\
             Connection: close\r\n\r\n{body}",
        body.len()
    )
}

fn receive(stream: &mut TcpStream) -> Option<String> {
    stream.set_nonblocking(false).ok()?;
    stream.set_read_timeout(Some(Duration::from_secs(3))).ok()?;
    let mut bytes = Vec::new();
    let mut buf = [0_u8; 4096];
    loop {
        let read = stream.read(&mut buf).ok()?;
        if read == 0 || bytes.len() > 1024 * 1024 {
            return None;
        }
        bytes.extend_from_slice(&buf[..read]);
        if let Some(split) = bytes.windows(4).position(|s| s == b"\r\n\r\n") {
            let head = std::str::from_utf8(&bytes[..split]).ok()?;
            let size = head
                .lines()
                .find_map(|s| {
                    let (k, v) = s.split_once(':')?;
                    k.eq_ignore_ascii_case("content-length").then(|| v.trim().parse::<usize>().ok()).flatten()
                })
                .unwrap_or(0);
            if bytes.len() >= split + 4 + size {
                return String::from_utf8(bytes).ok();
            }
        }
    }
}

struct Server {
    port: u16,
    requests: mpsc::Receiver<String>,
    stop: Arc<AtomicBool>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl Server {
    fn new(replies: Vec<String>) -> Self {
        let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let port = listener.local_addr().unwrap().port();
        listener.set_nonblocking(true).unwrap();
        let (send, requests) = mpsc::channel();
        let stop = Arc::new(AtomicBool::new(false));
        let done = stop.clone();
        let thread = std::thread::spawn(move || {
            let mut replies = replies.into_iter();
            while !done.load(Ordering::Acquire) {
                let Ok((mut stream, _)) = listener.accept() else {
                    std::thread::sleep(Duration::from_millis(3));
                    continue;
                };
                let Some(request) = receive(&mut stream) else { continue };
                if send.send(request).is_err() {
                    break;
                }
                let reply = replies.next().unwrap_or_else(|| response(500, ""));
                if reply == "pause" {
                    while !done.load(Ordering::Acquire) {
                        std::thread::sleep(Duration::from_millis(5));
                    }
                } else {
                    let _ = stream.write_all(reply.as_bytes());
                }
            }
        });
        Self { port, requests, stop, thread: Some(thread) }
    }

    fn http(&self) -> Http {
        Http::new(Options { port: Some(self.port), opened: None }, Arc::new(AtomicBool::new(false)))
    }

    fn request(&self) -> String {
        self.requests.recv_timeout(Duration::from_secs(5)).unwrap()
    }

    fn start(&self, folder: &Folder) -> (Agenda, mpsc::Receiver<News>, mpsc::Receiver<String>) {
        let (link, links) = mpsc::channel();
        let (send, news) = mpsc::channel();
        let sink = Arc::new(move |update| {
            let _ = send.send(update);
        });
        let options = Options { port: Some(self.port), opened: Some(link) };
        (worker::start(folder.0.clone(), sink, options), news, links)
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        if let Some(thread) = self.thread.take() {
            thread.join().unwrap();
        }
    }
}

fn next(news: &mpsc::Receiver<News>) -> News {
    news.recv_timeout(Duration::from_secs(5)).unwrap()
}

fn argument(request: &str, key: &str) -> String {
    request
        .split('&')
        .find_map(|p| {
            let (k, value) = p.split_once('=')?;
            (k == key).then(|| browser::decode(value)).flatten()
        })
        .unwrap()
}
