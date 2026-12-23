//! The controller as a web page for streaming software: add it in OBS as a Browser source and it
//! draws the controller, lit as you press, on a see-through background. Served from this PC only
//! (127.0.0.1); nothing leaves it.

use crate::health;
use crate::model::Btn;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering};
use std::time::Duration;

/// The port being served, or 0 when off. A thread serves one port and ends when this changes.
static PORT: AtomicU32 = AtomicU32::new(0);
static SENT: AtomicBool = AtomicBool::new(false);
static WATCHERS: AtomicUsize = AtomicUsize::new(0);
static PROBLEM: Mutex<Option<String>> = Mutex::new(None);
/// Most pages fed at once: a stream needs one or two.
const MAX_WATCHERS: usize = 8;

const PAGE: &str = include_str!("../assets/stream.html");

/// The address to give the streaming software.
pub fn address(port: u16) -> String {
    format!("http://127.0.0.1:{port}/")
}

/// Why the page isn't being served, if it should be and isn't.
pub fn problem() -> Option<String> {
    PROBLEM.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

/// How many pages are being fed right now.
pub fn watchers() -> usize {
    WATCHERS.load(Ordering::Relaxed)
}

/// Turns the page on or off, or moves it to another port. Cheap to call every frame.
pub fn set(on: bool, port: u16, sent: bool) {
    SENT.store(sent, Ordering::Relaxed);
    let want = if on { u32::from(port) } else { 0 };
    if PORT.swap(want, Ordering::SeqCst) == want || want == 0 {
        if want == 0 {
            *PROBLEM.lock().unwrap_or_else(|e| e.into_inner()) = None;
        }
        return;
    }
    std::thread::Builder::new().name("padloom-stream".into()).spawn(move || serve(port)).ok();
}

fn serve(port: u16) {
    let mine = u32::from(port);
    let listener = match TcpListener::bind(("127.0.0.1", port)) {
        Ok(l) => l,
        Err(e) => {
            *PROBLEM.lock().unwrap_or_else(|e| e.into_inner()) = Some(e.to_string());
            return;
        }
    };
    *PROBLEM.lock().unwrap_or_else(|e| e.into_inner()) = None;
    let _ = listener.set_nonblocking(true);
    while PORT.load(Ordering::SeqCst) == mine {
        match listener.accept() {
            Ok((stream, _)) => {
                std::thread::Builder::new().name("padloom-stream-page".into()).spawn(move || answer(stream, mine)).ok();
            }
            Err(_) => std::thread::sleep(Duration::from_millis(40)),
        }
    }
}

/// The controller's state as one line of JSON.
pub fn state_json(live: &health::Live, sent: bool) -> String {
    let snap = if sent { live.sent.or(live.real) } else { live.real };
    let Some(s) = snap else { return r#"{"on":false}"#.to_string() };
    let buttons: Vec<String> = Btn::ALL.iter().filter(|b| s.buttons[b.index()]).map(|b| format!("\"{b:?}\"")).collect();
    format!(
        r#"{{"on":true,"kind":"{}","l":[{:.3},{:.3}],"r":[{:.3},{:.3}],"lt":{:.3},"rt":{:.3},"b":[{}]}}"#,
        live.kind,
        s.sticks[0][0],
        s.sticks[0][1],
        s.sticks[1][0],
        s.sticks[1][1],
        s.triggers[0],
        s.triggers[1],
        buttons.join(",")
    )
}

/// Which page a request line asks for: "/" or "/events". None for anything else.
pub fn route(request: &str) -> Option<&'static str> {
    let mut parts = request.lines().next()?.split_whitespace();
    if parts.next()? != "GET" {
        return None;
    }
    match parts.next()?.split('?').next()? {
        "/" | "/index.html" => Some("/"),
        "/events" => Some("/events"),
        _ => None,
    }
}

fn answer(mut stream: TcpStream, mine: u32) {
    let _ = stream.set_nonblocking(false);
    let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(2)));
    let mut buf = [0u8; 2048];
    let n = stream.read(&mut buf).unwrap_or(0);
    let request = String::from_utf8_lossy(&buf[..n]);
    match route(&request) {
        Some("/") => {
            let _ = write!(stream, "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nCache-Control: no-store\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{PAGE}", PAGE.len());
        }
        Some(_) => {
            if WATCHERS.fetch_add(1, Ordering::SeqCst) >= MAX_WATCHERS {
                WATCHERS.fetch_sub(1, Ordering::SeqCst);
                let _ = stream.write_all(b"HTTP/1.1 503 Busy\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
                return;
            }
            let ok = stream.write_all(b"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nCache-Control: no-store\r\nConnection: keep-alive\r\n\r\n").is_ok();
            let mut last = String::new();
            let mut quiet = 0u32;
            // One line each time the controller changes, and a word now and then so a closed page is noticed.
            while ok && PORT.load(Ordering::SeqCst) == mine {
                let now = state_json(&health::live(), SENT.load(Ordering::Relaxed));
                quiet += 1;
                if now != last || quiet >= 120 {
                    quiet = 0;
                    if write!(stream, "data: {now}\n\n").and_then(|()| stream.flush()).is_err() {
                        break;
                    }
                    last = now;
                }
                std::thread::sleep(Duration::from_millis(8));
            }
            WATCHERS.fetch_sub(1, Ordering::SeqCst);
        }
        None => {
            let _ = stream.write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mapping::PadSnapshot;

    #[test]
    fn requests_are_routed() {
        assert_eq!(route("GET / HTTP/1.1\r\nHost: x\r\n\r\n"), Some("/"));
        assert_eq!(route("GET /events?x=1 HTTP/1.1\r\n\r\n"), Some("/events"));
        assert_eq!(route("GET /secret HTTP/1.1\r\n\r\n"), None);
        assert_eq!(route("POST / HTTP/1.1\r\n\r\n"), None);
        assert_eq!(route(""), None);
    }

    #[test]
    fn the_state_is_valid_json() {
        let mut real = PadSnapshot { sticks: [[0.5, -0.25], [0.0, 0.0]], triggers: [0.0, 1.0], ..Default::default() };
        real.buttons[Btn::A.index()] = true;
        let mut sent = real;
        sent.buttons[Btn::A.index()] = false;
        sent.buttons[Btn::DUp.index()] = true;
        let live = health::Live { real: Some(real), sent: Some(sent), kind: "Xbox", ..Default::default() };
        let v: serde_json::Value = serde_json::from_str(&state_json(&live, false)).unwrap();
        assert_eq!((v["on"].as_bool(), v["b"][0].as_str(), v["l"][0].as_f64(), v["rt"].as_f64()), (Some(true), Some("A"), Some(0.5), Some(1.0)));
        let v: serde_json::Value = serde_json::from_str(&state_json(&live, true)).unwrap();
        assert_eq!(v["b"][0].as_str(), Some("DUp"));
        let none: serde_json::Value = serde_json::from_str(&state_json(&health::Live::default(), true)).unwrap();
        assert_eq!(none["on"].as_bool(), Some(false));
    }

    #[test]
    fn the_page_is_served_and_fed() {
        // A port of its own, so it can't meet the real one.
        let port = 47_899;
        set(true, port, false);
        let mut got = String::new();
        for _ in 0..100 {
            if let Ok(mut s) = TcpStream::connect(("127.0.0.1", port)) {
                s.write_all(b"GET / HTTP/1.1\r\nHost: x\r\n\r\n").unwrap();
                s.read_to_string(&mut got).unwrap();
                break;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        assert!(got.starts_with("HTTP/1.1 200 OK") && got.contains("<canvas"));
        let mut s = TcpStream::connect(("127.0.0.1", port)).unwrap();
        s.write_all(b"GET /events HTTP/1.1\r\n\r\n").unwrap();
        s.set_read_timeout(Some(Duration::from_secs(3))).unwrap();
        let mut buf = [0u8; 512];
        let mut text = String::new();
        while !text.contains("data: ") {
            let n = s.read(&mut buf).unwrap();
            assert!(n > 0);
            text.push_str(&String::from_utf8_lossy(&buf[..n]));
        }
        assert!(text.contains("text/event-stream"));
        set(false, port, false);
    }
}
