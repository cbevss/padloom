//! Signing in to Padloom, which is optional: nothing in the app needs it. It is done with Discord,
//! in the browser, by way of padloom.app (worker/accounts.js says how).
//!
//! Padloom listens on a port only this PC can reach, and opens the browser with the hash of a
//! secret it keeps. Once Discord has said who it is, the browser brings a code to that port, and
//! the code and the secret together get a session. The session is kept in Padloom's folder,
//! encrypted for this Windows user, apart from the settings so that no backup has it in it.

use eframe::egui;
use serde_json::{json, Value};
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::{Duration, Instant};

const SITE: &str = "https://padloom.app";
/// How long the browser has to come back.
const WAITS: Duration = Duration::from_secs(10 * 60);

/// Who is signed in, as Discord has them.
#[derive(Clone, PartialEq, Debug, Default)]
pub struct Account {
    pub id: String,
    pub name: String,
    pub shown: String,
    pub avatar: String,
    /// Has the Admin tab. Only ever as padloom.app just said: it isn't kept, and the site goes by
    /// its own list whatever is said here.
    pub admin: bool,
}

#[derive(Clone, Default)]
pub struct Look {
    pub account: Option<Account>,
    /// The browser is open and hasn't come back yet.
    pub waiting: bool,
    /// Why signing in didn't work, or that something else didn't.
    pub problem: Option<String>,
}

struct State {
    look: Look,
    token: String,
    /// Goes up with each try at signing in, so an earlier one gives up.
    turn: u32,
    asked: Option<Instant>,
}

static STATE: Mutex<State> = Mutex::new(State { look: Look { account: None, waiting: false, problem: None }, token: String::new(), turn: 0, asked: None });

fn state() -> std::sync::MutexGuard<'static, State> {
    STATE.lock().unwrap_or_else(|e| e.into_inner())
}

pub fn look() -> Look {
    state().look.clone()
}

pub fn is_admin() -> bool {
    state().look.account.as_ref().is_some_and(|a| a.admin)
}

/// Where accounts are. Dev aid: PADLOOM_ACCOUNT_SITE names another place, such as one on this PC.
fn site() -> String {
    std::env::var("PADLOOM_ACCOUNT_SITE").unwrap_or_else(|_| SITE.to_string())
}

fn file() -> PathBuf {
    crate::storage::root().join("account.json")
}

fn read_account(v: &Value) -> Option<Account> {
    let text = |k: &str| v[k].as_str().unwrap_or("").to_string();
    let a = Account { id: text("id"), name: text("name"), shown: text("shown"), avatar: text("avatar"), admin: v["admin"].as_bool() == Some(true) };
    (!a.id.is_empty()).then_some(a)
}

fn keep(token: &str, a: &Account) {
    let kept = json!({ "session": crate::execution::protect(token), "id": a.id, "name": a.name, "shown": a.shown, "avatar": a.avatar });
    let _ = crate::storage::write_atomic(&file(), kept.to_string().as_bytes());
}

/// Whoever was signed in the last time, and their session. None when it was kept on another PC.
fn kept() -> Option<(String, Account)> {
    let v: Value = serde_json::from_slice(&std::fs::read(file()).ok()?).ok()?;
    let token = crate::execution::reveal(v["session"].as_str()?).filter(|t| !t.is_empty())?;
    Some((token, Account { admin: false, ..read_account(&v)? }))
}

fn forget() {
    let _ = std::fs::remove_file(file());
    let mut s = state();
    s.token.clear();
    s.look.account = None;
}

/// What went wrong when asking padloom.app: the answer's status, 0 when there was none, and its kind.
pub type Failed = (u16, String);

fn ask(token: &str, path: &str, body: Option<Value>) -> Result<Value, Failed> {
    let agent = crate::tracker::site_agent().map_err(|_| (0, String::new()))?;
    let url = format!("{}{path}", site());
    let request = if body.is_some() { agent.post(&url) } else { agent.get(&url) };
    let request = if token.is_empty() { request } else { request.set("authorization", &format!("Bearer {token}")) };
    match body.map_or_else(|| request.clone().call(), |b| request.clone().send_json(b)) {
        Ok(r) => r.into_json().map_err(|_| (500, String::new())),
        Err(ureq::Error::Status(status, r)) => Err((status, r.into_json::<Value>().ok().and_then(|v| v["kind"].as_str().or(v["error"].as_str()).map(str::to_string)).unwrap_or_default())),
        Err(_) => Err((0, String::new())),
    }
}

/// Asks padloom.app for something only someone signed in may have.
pub fn call(path: &str, body: Option<Value>) -> Result<Value, Failed> {
    let token = state().token.clone();
    ask(&token, path, body)
}

/// Asks padloom.app for something anyone may have, without saying who asks.
pub fn ask_openly(path: &str) -> Result<Value, Failed> {
    ask("", path, None)
}

/// Tells padloom.app something without saying who does.
pub fn call_openly(path: &str, body: Value) -> Result<Value, Failed> {
    ask("", path, Some(body))
}

/// When Padloom starts: whoever was signed in still is, unless the site says otherwise.
pub fn start(ctx: &egui::Context) {
    if let Some((token, account)) = kept() {
        let mut s = state();
        s.token = token;
        s.look.account = Some(account);
    }
    freshen(ctx);
}

/// Asks who is signed in again, if that was a while ago.
pub fn freshen(ctx: &egui::Context) {
    let mut s = state();
    if s.token.is_empty() || s.asked.is_some_and(|at| at.elapsed() < Duration::from_secs(60)) {
        return;
    }
    s.asked = Some(Instant::now());
    let (token, ctx) = (s.token.clone(), ctx.clone());
    drop(s);
    let _ = std::thread::Builder::new().name("padloom-account".into()).spawn(move || {
        let said = ask(&token, "/api/account", None);
        // Someone may have signed out, or in as someone else, in the meantime.
        if state().token != token {
            return;
        }
        match said {
            Ok(v) => {
                if let Some(a) = read_account(&v["account"]) {
                    keep(&token, &a);
                    state().look.account = Some(a);
                }
            }
            Err((401, _)) => {
                forget();
                state().look.problem = Some("You have been signed out.".into());
            }
            // Without the internet, they stay signed in.
            Err(_) => {}
        }
        crate::ui::wake(&ctx);
    });
}

/// Text nobody can guess, as it goes in a link.
pub fn secret() -> Option<String> {
    use windows_sys::Win32::Security::Cryptography::{BCryptGenRandom, BCRYPT_USE_SYSTEM_PREFERRED_RNG};
    let mut bytes = [0u8; 32];
    let status = unsafe { BCryptGenRandom(std::ptr::null_mut(), bytes.as_mut_ptr(), bytes.len() as u32, BCRYPT_USE_SYSTEM_PREFERRED_RNG) };
    (status == 0).then(|| crate::report::packed(&bytes))
}

/// Opens Discord's page in the browser and waits for the answer.
pub fn sign_in(ctx: &egui::Context) {
    sign_in_with(ctx, "", |url| crate::platform::open_url(url), |_| {});
}

/// The same to claim a Siege profile: Discord also asks whether padloom.app may see which other
/// accounts are linked there. It says how that went once it is over.
/// Without `linked` it asks for no more than any other sign-in.
pub fn sign_in_to_claim(ctx: &egui::Context, linked: bool, then: impl FnOnce(bool) + Send + 'static) {
    sign_in_with(ctx, if linked { "&for=claim" } else { "" }, |url| crate::platform::open_url(url), then);
}

fn sign_in_with(ctx: &egui::Context, more: &'static str, open: impl FnOnce(&str) + Send + 'static, then: impl FnOnce(bool) + Send + 'static) {
    let turn = {
        let mut s = state();
        s.turn += 1;
        s.look.waiting = true;
        s.look.problem = None;
        s.turn
    };
    let ctx = ctx.clone();
    let _ = std::thread::Builder::new().name("padloom-sign-in".into()).spawn(move || {
        let done = wait_for_browser(turn, more, open);
        let mut s = state();
        if s.turn != turn {
            return;
        }
        s.look.waiting = false;
        let (well, mut before) = (done.is_ok(), String::new());
        match done {
            Ok((token, account)) => {
                keep(&token, &account);
                before = std::mem::replace(&mut s.token, token);
                s.asked = Some(Instant::now());
                s.look.account = Some(account);
            }
            Err(why) => s.look.problem = Some(why.into()),
        }
        drop(s);
        then(well);
        crate::ui::wake(&ctx);
        // The session there was before this one isn't used any more, so it ends.
        if !before.is_empty() {
            let _ = ask(&before, "/api/account/leave", Some(json!({})));
        }
    });
}

/// Stops waiting for the browser.
pub fn cancel() {
    let mut s = state();
    s.turn += 1;
    s.look.waiting = false;
}

const FAILED: &str = "Signing in didn't work. Try again.";

fn wait_for_browser(turn: u32, more: &str, open: impl FnOnce(&str)) -> Result<(String, Account), &'static str> {
    let listener = TcpListener::bind(("127.0.0.1", 0)).map_err(|_| FAILED)?;
    let port = listener.local_addr().map_err(|_| FAILED)?.port();
    listener.set_nonblocking(true).map_err(|_| FAILED)?;
    let secret = secret().ok_or(FAILED)?;
    let site = site();
    open(&format!("{site}/signin?port={port}&secret={}{more}", crate::updater::sha256_hex(secret.as_bytes())));
    let since = Instant::now();
    while since.elapsed() < WAITS && state().turn == turn {
        let Ok((mut stream, _)) = listener.accept() else {
            std::thread::sleep(Duration::from_millis(120));
            continue;
        };
        // Anything else that finds the port is told there is nothing here, and the wait goes on.
        let Some(came) = came_back(&mut stream) else {
            let _ = stream.write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
            continue;
        };
        let (page, done) = match came {
            Came::Code(code) => match ask("", "/api/account/session", Some(json!({ "code": code, "secret": secret }))) {
                Ok(v) => match (v["token"].as_str(), read_account(&v["account"])) {
                    (Some(t), Some(a)) => ("ok", Ok((t.to_string(), a))),
                    _ => ("failed", Err(FAILED)),
                },
                Err((0, _)) => ("failed", Err("Couldn't reach padloom.app. Check the internet connection.")),
                Err(_) => ("failed", Err(FAILED)),
            },
            Came::Denied => ("denied", Err("Discord was told no, so you weren't signed in.")),
            Came::Blocked => ("blocked", Err("This account can't sign in to Padloom.")),
            Came::Failed => ("failed", Err(FAILED)),
        };
        // The browser goes on to a page that says how it went.
        let _ = stream.write_all(format!("HTTP/1.1 302 Found\r\nLocation: {site}/signed-in#{page}\r\nCache-Control: no-store\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").as_bytes());
        return done;
    }
    Err("Signing in wasn't finished in the browser. Try again.")
}

#[derive(PartialEq, Debug)]
enum Came {
    Code(String),
    Denied,
    Blocked,
    Failed,
}

fn came_back(stream: &mut TcpStream) -> Option<Came> {
    let _ = stream.set_nonblocking(false);
    let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
    let (mut raw, mut buf) = (Vec::new(), [0u8; 2048]);
    // All of what the browser says is read, or closing would cut the answer off.
    while !raw.windows(4).any(|w| w == b"\r\n\r\n") && raw.len() < 32 * 1024 {
        match stream.read(&mut buf) {
            Ok(0) | Err(_) => break,
            Ok(n) => raw.extend_from_slice(&buf[..n]),
        }
    }
    read_back(&String::from_utf8_lossy(&raw))
}

/// What the browser brought, from the first line of what it asks for.
fn read_back(request: &str) -> Option<Came> {
    let query = request.lines().next()?.strip_prefix("GET /signin?")?.split(' ').next()?;
    query.split('&').filter_map(|p| p.split_once('=')).find_map(|(k, v)| match (k, v) {
        ("code", v) if v.len() == 43 && v.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_') => Some(Came::Code(v.to_string())),
        ("error", "denied") => Some(Came::Denied),
        ("error", "blocked") => Some(Came::Blocked),
        ("error", _) => Some(Came::Failed),
        _ => None,
    })
}

/// Signs out here, and ends the session at the site.
pub fn sign_out() {
    let token = std::mem::take(&mut state().token);
    forget();
    state().look.problem = None;
    let _ = std::thread::Builder::new().name("padloom-account".into()).spawn(move || ask(&token, "/api/account/leave", Some(json!({}))));
}

/// Deletes the account and everything padloom.app keeps with it.
pub fn delete(ctx: &egui::Context) {
    let ctx = ctx.clone();
    let _ = std::thread::Builder::new().name("padloom-account".into()).spawn(move || {
        match call("/api/account/delete", Some(json!({}))) {
            Ok(_) | Err((401, _)) => {
                forget();
                state().look.problem = Some("Your account was deleted.".into());
            }
            Err(_) => state().look.problem = Some("Couldn't delete the account. Check the internet connection and try again.".into()),
        }
        crate::ui::wake(&ctx);
    });
}

/// Dev aid: PADLOOM_SNAPSHOT_ACCOUNT poses a snapshot as "in", "admin", "waiting" or "problem".
pub fn pose() {
    let Ok(pose) = std::env::var("PADLOOM_SNAPSHOT_ACCOUNT") else { return };
    let mut s = state();
    match pose.as_str() {
        "waiting" => s.look.waiting = true,
        "problem" => s.look.problem = Some(FAILED.into()),
        _ => s.look.account = Some(Account { id: "111111111111111111".into(), name: "nordwind".into(), shown: "Nordwind".into(), avatar: String::new(), admin: pose == "admin" }),
    }
}

/// For a test: is somebody a padloom.app on this PC knows.
#[cfg(test)]
pub fn enter(id: &str, token: &str) {
    assert!(site().starts_with("http://127.0.0.1:"));
    let mut s = state();
    s.token = token.into();
    s.look.account = Some(Account { id: id.into(), ..Default::default() });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_what_the_site_sends_is_taken_from_the_browser() {
        let code = "a".repeat(41) + "-_";
        assert_eq!(read_back(&format!("GET /signin?code={code} HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n")), Some(Came::Code(code.clone())));
        assert_eq!(read_back("GET /signin?error=denied HTTP/1.1\r\n"), Some(Came::Denied));
        assert_eq!(read_back("GET /signin?error=blocked HTTP/1.1\r\n"), Some(Came::Blocked));
        assert_eq!(read_back("GET /signin?error=failed HTTP/1.1\r\n"), Some(Came::Failed));
        for other in ["", "GET /favicon.ico HTTP/1.1", "GET / HTTP/1.1", "POST /signin?code=x HTTP/1.1", "GET /signin?code=short HTTP/1.1", &format!("GET /signin?code={}%22 HTTP/1.1", "a".repeat(40)), "GET /signin HTTP/1.1"] {
            assert_eq!(read_back(other), None, "{other}");
        }
    }

    #[test]
    fn a_secret_is_new_each_time_and_fits_a_link() {
        let (a, b) = (secret().unwrap(), secret().unwrap());
        assert!(a != b && a.len() == 43 && a.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-' || c == b'_'));
    }

    #[test]
    fn an_account_is_read_and_only_the_site_makes_an_admin() {
        let a = read_account(&json!({ "id": "1", "name": "n", "shown": "N", "avatar": "", "admin": true })).unwrap();
        assert!(a.admin && a.shown == "N");
        assert!(!read_account(&json!({ "id": "1", "admin": "true" })).unwrap().admin);
        assert_eq!(read_account(&json!({})), None);
    }

    /// Against a padloom.app on this PC with a pretend Discord behind it, its folder a made-up one:
    /// PADLOOM_ACCOUNT_SITE=http://localhost:8811 APPDATA=... padloom signs_in -- --ignored
    #[test]
    #[ignore]
    fn signs_in_for_real() {
        assert!(site().starts_with("http://localhost:") && std::env::var("APPDATA").unwrap().contains("scratchpad"));
        let ctx = egui::Context::default();
        let until = |what: &dyn Fn(&Look) -> bool| {
            let since = Instant::now();
            while !what(&look()) {
                assert!(since.elapsed() < Duration::from_secs(20), "nothing came of it: {:?}", look().problem);
                std::thread::sleep(Duration::from_millis(50));
            }
        };
        // A browser: goes where it is sent, with the one cookie it is given. It is on its own, as a
        // real one is, since Padloom has to answer it.
        let browse = |url: &str| {
            let (mut at, mut cookie) = (url.to_string(), String::new());
            std::thread::spawn(move || {
                let agent = ureq::AgentBuilder::new().redirects(0).timeout(Duration::from_secs(10)).build();
                for _ in 0..8 {
                    let r = agent.get(&at).set("cookie", &cookie).call().unwrap_or_else(|e| panic!("{at}: {e}"));
                    if let Some(c) = r.header("set-cookie") {
                        cookie = c.split(';').next().unwrap().to_string();
                    }
                    match r.header("location") {
                        Some(to) => at = to.to_string(),
                        None => break,
                    }
                }
                std::fs::write(std::env::var("APPDATA").unwrap() + "/ended.txt", &at).unwrap();
            });
        };
        sign_in_with(&ctx, "", browse, |_| {});
        assert!(look().waiting);
        until(&|l| l.account.is_some());
        let ended = || std::fs::read_to_string(std::env::var("APPDATA").unwrap() + "/ended.txt").unwrap();
        std::thread::sleep(Duration::from_millis(300));
        assert!(ended().contains("/signed-in"), "{}", ended());
        assert!(!look().waiting && look().account.unwrap().shown == "The Boss");

        // It is kept, but not so that anyone could read it, and Padloom starts signed in.
        let (token, who) = kept().unwrap();
        let text = std::fs::read_to_string(file()).unwrap();
        assert!(token.len() == 43 && !text.contains(&token) && who.name == "boss");
        (state().token, state().look, state().asked) = (String::new(), Look::default(), None);
        start(&ctx);
        assert!(look().account.is_some());
        assert!(call("/api/account", None).is_ok());

        // Signing out ends it at the site too.
        sign_out();
        assert!(look().account.is_none() && !file().exists());
        std::thread::sleep(Duration::from_millis(600));
        assert_eq!(ask(&token, "/api/account", None).unwrap_err().0, 401);

        // A session the site has ended signs Padloom out.
        keep(&token, &who);
        state().asked = None;
        start(&ctx);
        until(&|l| l.account.is_none());
        assert!(look().problem.is_some() && !file().exists());

        // Changing one's mind.
        sign_in_with(&ctx, "", |_| {}, |_| {});
        cancel();
        assert!(!look().waiting);
        sign_in_with(&ctx, "", browse, |_| {});
        until(&|l| l.account.is_some());
        delete(&ctx);
        until(&|l| l.account.is_none());
    }
}
