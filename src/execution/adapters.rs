//! Game adapters: each one connects a game's own scripting interface to the Execution page.
//!
//! An adapter is a manifest (the built-in ones are in `adapters.json`; more can be dropped into
//! `%APPDATA%\Padloom\execution\adapters`) that names a game, the languages it takes, how to spot
//! the game on this PC, and which of the connection kinds below it uses:
//!   * `rcon`: the remote console of a server the user runs (Minecraft, Factorio, Source games);
//!   * `roblox-cloud`: Roblox's Open Cloud Luau Execution API, for a place the user owns;
//!   * `unavailable`: a game with no genuine interface. Selecting it explains why and runs nothing.
//!
//! What a script prints here is what the game sent back, never something made up. When the game
//! cannot be reached the run fails with the reason.

use super::rcon::Rcon;
use super::{Connection, Console, ExecScript, Job, Outcome, Refusal, Settings};
use crate::emulation::{Level, LogLine, State};
use serde::Deserialize;
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

#[derive(Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(default)]
pub struct Adapter {
    pub id: String,
    pub game: String,
    /// The name shown in the target list.
    pub name: String,
    pub kind: String,
    /// Language ids this target accepts.
    pub languages: Vec<String>,
    pub default_port: u16,
    /// rcon: send the whole script as one command instead of one command per line.
    pub whole: bool,
    /// rcon: put in front of every command.
    pub prefix: String,
    /// rcon: drop a leading "/" from each line (Minecraft's console takes commands without it).
    pub strip_slash: bool,
    /// rcon: the server answers an empty follow-up packet, so long replies can be read whole.
    pub marker: bool,
    /// rcon: lines starting with this are comments and are not sent.
    pub comment: String,
    /// Folders whose presence means the game is installed (`%NAME%` is an environment variable).
    pub detect: Vec<String>,
    /// Program names that mean the game or its server is running.
    pub processes: Vec<String>,
    /// How to set the game up for this, shown on the page.
    pub setup: String,
    /// unavailable: why.
    pub reason: String,
    #[serde(skip)]
    pub user: bool,
}

const BUILTIN: &str = include_str!("adapters.json");
const KINDS: [&str; 3] = ["rcon", "roblox-cloud", "unavailable"];

pub fn adapters() -> &'static [Adapter] {
    static ALL: OnceLock<Vec<Adapter>> = OnceLock::new();
    ALL.get_or_init(|| {
        let mut all: Vec<Adapter> = serde_json::from_str(BUILTIN).expect("built-in adapters");
        for mut extra in super::user_manifests::<Adapter>("adapters") {
            extra.user = true;
            // A manifest can only use a connection kind Padloom implements.
            if extra.id.is_empty() || !KINDS.contains(&extra.kind.as_str()) || matches!(extra.id.as_str(), super::STANDALONE | super::SIMULATION) {
                continue;
            }
            match all.iter_mut().find(|a| a.id == extra.id) {
                Some(slot) => *slot = extra,
                None => all.push(extra),
            }
        }
        all
    })
}

pub fn adapter(id: &str) -> Option<&'static Adapter> {
    adapters().iter().find(|a| a.id == id)
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// Replaces `%NAME%` with that environment variable. None if one is not set.
fn expand(path: &str) -> Option<String> {
    let mut out = String::new();
    let mut rest = path;
    while let Some(start) = rest.find('%') {
        let Some(len) = rest[start + 1..].find('%') else { break };
        out.push_str(&rest[..start]);
        out.push_str(&std::env::var(&rest[start + 1..start + 1 + len]).ok()?);
        rest = &rest[start + len + 2..];
    }
    out.push_str(rest);
    Some(out)
}

/// The folder the game was found in, if it is installed where the adapter looks.
pub fn installed(a: &Adapter) -> Option<String> {
    a.detect.iter().filter_map(|p| expand(p)).find(|p| std::path::Path::new(p).exists())
}

fn process_names() -> Vec<String> {
    use windows_sys::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE};
    use windows_sys::Win32::System::Diagnostics::ToolHelp::{CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS};
    let mut names = Vec::new();
    unsafe {
        let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if snap == INVALID_HANDLE_VALUE {
            return names;
        }
        let mut entry: PROCESSENTRY32W = std::mem::zeroed();
        entry.dwSize = std::mem::size_of::<PROCESSENTRY32W>() as u32;
        let mut more = Process32FirstW(snap, &mut entry) != 0;
        while more {
            let len = entry.szExeFile.iter().position(|c| *c == 0).unwrap_or(entry.szExeFile.len());
            names.push(String::from_utf16_lossy(&entry.szExeFile[..len]).to_ascii_lowercase());
            more = Process32NextW(snap, &mut entry) != 0;
        }
        CloseHandle(snap);
    }
    names
}

/// Whether one of the adapter's programs is running now. The process list is read at most every
/// three seconds.
pub fn running(a: &Adapter) -> bool {
    static SEEN: Mutex<Option<(Instant, Vec<String>)>> = Mutex::new(None);
    let mut seen = lock(&SEEN);
    if seen.as_ref().is_none_or(|(at, _)| at.elapsed() > Duration::from_secs(3)) {
        *seen = Some((Instant::now(), process_names()));
    }
    let names = &seen.as_ref().unwrap().1;
    a.processes.iter().any(|p| names.contains(&p.to_ascii_lowercase()))
}

/// Whether a script could run on this target right now.
#[derive(Clone, PartialEq, Debug)]
pub enum Link {
    /// Something has to be filled in first.
    NotConfigured(String),
    Checking,
    /// The game answered.
    Connected(String),
    /// Everything is filled in; the connection is made when a script runs.
    Ready(String),
    Failed(String),
    Unavailable(String),
}

/// The connection settings for an adapter, with its defaults filled in.
pub fn connection(a: &Adapter, settings: &Settings) -> Connection {
    let mut c = settings.connections.get(&a.id).cloned().unwrap_or_default();
    if c.host.trim().is_empty() {
        c.host = "127.0.0.1".into();
    }
    if c.port == 0 {
        c.port = a.default_port;
    }
    c
}

fn numeric(id: &str) -> bool {
    let id = id.trim();
    !id.is_empty() && id.len() <= 20 && id.chars().all(|c| c.is_ascii_digit())
}

/// What is missing before this adapter can be used, if anything.
fn missing(a: &Adapter, c: &Connection) -> Option<String> {
    match a.kind.as_str() {
        "rcon" if c.secret.is_empty() => Some("Enter the server's RCON password.".into()),
        "roblox-cloud" if c.secret.is_empty() => Some("Enter an Open Cloud API key.".into()),
        "roblox-cloud" if !numeric(&c.universe) || !numeric(&c.place) => Some("Enter the universe ID and the place ID as numbers.".into()),
        _ => None,
    }
}

struct Probe {
    key: String,
    at: Instant,
    link: Link,
}

static PROBES: Mutex<BTreeMap<String, Probe>> = Mutex::new(BTreeMap::new());

/// The state of the connection to a game. For RCON it is checked for real, in the background, at
/// most every five seconds; the first answer is `Checking`.
pub fn link(a: &'static Adapter, settings: &Settings) -> Link {
    if a.kind == "unavailable" {
        return Link::Unavailable(a.reason.clone());
    }
    let c = connection(a, settings);
    if let Some(what) = missing(a, &c) {
        return Link::NotConfigured(what);
    }
    if a.kind == "roblox-cloud" {
        return Link::Ready(format!("Universe {}, place {}. Roblox checks the key when a script runs.", c.universe.trim(), c.place.trim()));
    }
    let key = format!("{}|{}|{}", c.host, c.port, c.secret);
    let mut probes = lock(&PROBES);
    let fresh = probes.get(&a.id).is_some_and(|p| p.key == key && (p.link == Link::Checking || p.at.elapsed() < Duration::from_secs(5)));
    if !fresh {
        let previous = probes.get(&a.id).filter(|p| p.key == key).map(|p| p.link.clone());
        probes.insert(a.id.clone(), Probe { key: key.clone(), at: Instant::now(), link: Link::Checking });
        let (host, port, password, id) = (c.host.clone(), c.port, c.secret(), a.id.clone());
        std::thread::Builder::new()
            .name("padloom-probe".into())
            .spawn(move || {
                let link = match Rcon::connect(&host, port, &password, Duration::from_secs(3)) {
                    Ok(_) => Link::Connected(format!("{host}:{port} answered and accepted the password")),
                    Err(e) => Link::Failed(e),
                };
                let mut probes = lock(&PROBES);
                if probes.get(&id).is_some_and(|p| p.key == key) {
                    probes.insert(id, Probe { key, at: Instant::now(), link });
                }
            })
            .ok();
        // Keep showing the last answer while it is checked again, so the status does not flicker.
        if let Some(link) = previous.filter(|l| *l != Link::Checking) {
            return link;
        }
    }
    probes.get(&a.id).map_or(Link::Checking, |p| p.link.clone())
}

/// A run that talks to a game over the network.
pub struct Remote {
    console: Console,
    stop: AtomicBool,
}

impl Remote {
    fn new() -> Arc<Self> {
        Arc::new(Self { console: Console::new(), stop: AtomicBool::new(false) })
    }
    fn stopped(&self) -> bool {
        self.stop.load(Ordering::Relaxed)
    }
}

impl Job for Remote {
    fn state(&self) -> State {
        if self.console.ended().is_some() { State::Idle } else { State::Running }
    }
    fn stop(&self) {
        self.stop.store(true, Ordering::Relaxed);
    }
    fn log(&self, from: usize) -> (Vec<LogLine>, usize) {
        self.console.log(from)
    }
    fn clear_log(&self) {
        self.console.clear();
    }
    fn ended(&self) -> Option<(u64, Outcome, String)> {
        self.console.ended()
    }
}

/// The commands a script becomes for an RCON adapter.
pub fn rcon_commands(a: &Adapter, code: &str) -> Vec<String> {
    if a.whole {
        let code = code.trim();
        return if code.is_empty() { Vec::new() } else { vec![format!("{}{code}", a.prefix)] };
    }
    code.lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !(!a.comment.is_empty() && l.starts_with(a.comment.as_str())))
        .map(|l| format!("{}{}", a.prefix, if a.strip_slash { l.strip_prefix('/').unwrap_or(l) } else { l }))
        .collect()
}

fn start_rcon(a: &'static Adapter, c: Connection, code: String) -> Arc<Remote> {
    let job = Remote::new();
    let j = job.clone();
    std::thread::Builder::new()
        .name("padloom-rcon".into())
        .spawn(move || {
            let commands = rcon_commands(a, &code);
            if commands.is_empty() {
                j.console.push(Level::Warn, "The script has no commands to send.".into());
                return j.console.finish(Outcome::Finished, "nothing to send".into());
            }
            let mut rcon = match Rcon::connect(&c.host, c.port, &c.secret(), Duration::from_secs(5)) {
                Ok(r) => r,
                Err(e) => {
                    j.console.push(Level::Error, format!("{}: {e}", a.game));
                    return j.console.finish(Outcome::Failed, "could not connect".into());
                }
            };
            j.console.push(Level::Info, format!("Connected to {} at {}:{}", a.game, c.host, c.port));
            let mut sent = 0;
            for command in &commands {
                if j.stopped() {
                    j.console.push(Level::Warn, format!("Stopped after {sent} of {} commands. Commands already sent are not undone.", commands.len()));
                    return j.console.finish(Outcome::Stopped, format!("{sent} of {} commands sent", commands.len()));
                }
                if !a.whole {
                    j.console.push(Level::Info, format!("> {command}"));
                }
                match rcon.command(command, a.marker) {
                    Ok(reply) => {
                        sent += 1;
                        let reply = reply.trim_end();
                        if !reply.is_empty() {
                            j.console.push(Level::Info, reply.to_string());
                        }
                    }
                    Err(e) => {
                        j.console.push(Level::Error, e);
                        return j.console.finish(Outcome::Failed, format!("{sent} of {} commands sent", commands.len()));
                    }
                }
            }
            j.console.finish(Outcome::Finished, format!("{sent} command{} sent", if sent == 1 { "" } else { "s" }));
        })
        .ok();
    job
}

pub const ROBLOX_API: &str = "https://apis.roblox.com";

/// What an HTTP error from Roblox says, in one line.
fn http_error(e: ureq::Error) -> String {
    match e {
        ureq::Error::Status(code, response) => {
            let body = response.into_string().unwrap_or_default();
            let message = serde_json::from_str::<serde_json::Value>(&body).ok().and_then(|v| v.get("message").and_then(|m| m.as_str()).map(str::to_string)).unwrap_or_else(|| body.chars().take(200).collect());
            let hint = match code {
                401 => " Check the API key.",
                403 => " The key needs write access to Luau execution sessions for this experience.",
                404 => " Check the universe ID and place ID.",
                429 => " Roblox is rate-limiting this key; wait a little.",
                _ => "",
            };
            format!("Roblox answered {code}: {message}.{hint}")
        }
        ureq::Error::Transport(t) => format!("Could not reach Roblox: {t}"),
    }
}

fn show_json(v: &serde_json::Value) -> String {
    match v {
        serde_json::Value::String(s) => s.clone(),
        other => other.to_string(),
    }
}

/// Runs a script through Roblox's Open Cloud Luau Execution API: creates the task, waits for it
/// to finish, then prints its logs and return values. `base` is the API's address (a test points
/// it at a local server) and `poll` how often to ask whether the task is done.
pub fn start_cloud(base: String, key: String, universe: String, place: String, code: String, poll: Duration) -> Arc<Remote> {
    let job = Remote::new();
    let j = job.clone();
    std::thread::Builder::new()
        .name("padloom-roblox-cloud".into())
        .spawn(move || {
            let fail = |text: String, detail: &str| {
                j.console.push(Level::Error, text);
                j.console.finish(Outcome::Failed, detail.to_string());
            };
            let agent = match crate::updater::agent() {
                Ok(a) => a,
                Err(e) => return fail(e, "could not start"),
            };
            let url = format!("{base}/cloud/v2/universes/{}/places/{}/luau-execution-session-tasks", universe.trim(), place.trim());
            let created: serde_json::Value = match agent.post(&url).set("x-api-key", &key).send_json(serde_json::json!({ "script": code })) {
                Ok(r) => match r.into_json() {
                    Ok(v) => v,
                    Err(e) => return fail(format!("Roblox's answer could not be read: {e}"), "bad answer"),
                },
                Err(e) => return fail(http_error(e), "task not created"),
            };
            let Some(path) = created.get("path").and_then(|p| p.as_str()).map(str::to_string) else {
                return fail("Roblox accepted the request but did not name a task.".into(), "bad answer");
            };
            j.console.push(Level::Info, format!("Roblox started the task ({path})"));
            let began = Instant::now();
            let task = loop {
                if j.stopped() {
                    j.console.push(Level::Warn, "Stopped waiting. Roblox has no way to cancel a task, so it may still run to its end on their server (5 minutes at most).".into());
                    return j.console.finish(Outcome::Stopped, "the task may still be running on Roblox".into());
                }
                if began.elapsed() > Duration::from_secs(420) {
                    return fail("Roblox did not finish the task within 7 minutes.".into(), "no result");
                }
                std::thread::sleep(poll);
                match agent.get(&format!("{base}/cloud/v2/{path}")).set("x-api-key", &key).call().map_err(http_error).and_then(|r| r.into_json::<serde_json::Value>().map_err(|e| e.to_string())) {
                    Ok(v) => {
                        let state = v.get("state").and_then(|s| s.as_str()).unwrap_or("");
                        if matches!(state, "COMPLETE" | "FAILED" | "CANCELLED") {
                            break v;
                        }
                    }
                    Err(e) => return fail(e, "lost the task"),
                }
            };
            // What the script printed on Roblox's server.
            match agent.get(&format!("{base}/cloud/v2/{path}/logs")).set("x-api-key", &key).call().map_err(http_error).and_then(|r| r.into_json::<serde_json::Value>().map_err(|e| e.to_string())) {
                Ok(logs) => {
                    for chunk in logs.get("luauExecutionSessionTaskLogs").and_then(|l| l.as_array()).into_iter().flatten() {
                        for message in chunk.get("messages").and_then(|m| m.as_array()).into_iter().flatten() {
                            j.console.push(Level::Info, show_json(message));
                        }
                    }
                }
                Err(e) => j.console.push(Level::Warn, format!("The task's log could not be fetched: {e}")),
            }
            match task.get("state").and_then(|s| s.as_str()).unwrap_or("") {
                "COMPLETE" => {
                    let results = task.pointer("/output/results").and_then(|r| r.as_array()).cloned().unwrap_or_default();
                    if !results.is_empty() {
                        j.console.push(Level::Info, format!("Returned: {}", results.iter().map(show_json).collect::<Vec<_>>().join(", ")));
                    }
                    j.console.finish(Outcome::Finished, "ran on Roblox".into());
                }
                state => {
                    let code = task.pointer("/error/code").map(show_json).unwrap_or_default();
                    let message = task.pointer("/error/message").map(show_json).unwrap_or_else(|| format!("the task ended as {state}"));
                    fail(if code.is_empty() { message } else { format!("{code}: {message}") }, "the script failed on Roblox");
                }
            }
        })
        .ok();
    job
}

/// Starts a script on a game through its adapter, or says why it cannot.
pub fn start(a: &'static Adapter, script: &ExecScript, settings: &Settings) -> Result<Arc<dyn Job>, Refusal> {
    if a.kind == "unavailable" {
        return Err(Refusal::Compatibility(a.reason.clone()));
    }
    let c = connection(a, settings);
    if let Some(what) = missing(a, &c) {
        return Err(Refusal::Compatibility(format!("{} is not set up yet. {what}", a.name)));
    }
    match a.kind.as_str() {
        "rcon" => {
            if let Some(long) = rcon_commands(a, &script.code).iter().find(|c| c.len() > super::rcon::MAX_COMMAND) {
                return Err(Refusal::Compatibility(format!("One command is {} bytes long; a remote console takes at most {} per command.{}", long.len(), super::rcon::MAX_COMMAND, if a.whole { " Shorten the script or split it into several." } else { "" })));
            }
            Ok(start_rcon(a, c, script.code.clone()))
        }
        "roblox-cloud" => Ok(start_cloud(ROBLOX_API.into(), c.secret(), c.universe, c.place, script.code.clone(), Duration::from_secs(2))),
        other => Err(Refusal::Compatibility(format!("This version of Padloom has no \"{other}\" connection."))),
    }
}
