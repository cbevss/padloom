//! Emulation: a small Roblox-like world that runs Script, LocalScript and ModuleScript code in
//! Luau. The world itself (Instances, services, data types, the task scheduler, the simulation)
//! is written in Luau under `src/emulation/`; this file runs a session on its own thread and
//! gives that Luau code the few things only Rust can do: the clock, real keyboard, mouse and
//! controller input, JSON, the data store file and the log the page shows.
//!
//! One session runs at a time. Scripts are isolated in a fresh Luau state with no file, process
//! or network access, a memory cap, and a watchdog that ends any task that runs for ten seconds
//! without yielding, so a runaway script can never freeze Padloom.

use crate::haptics::Motors;
use crate::mapping::{PadSnapshot, Sink};
use crate::model::{Btn, WheelDir};
use crate::output::WinSink;
use mlua::{Function, Lua, Table, Value};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::atomic::{AtomicBool, AtomicI64, AtomicIsize, AtomicU32, AtomicU64, AtomicU8, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum ScriptKind {
    #[default]
    Script,
    LocalScript,
    ModuleScript,
}

impl ScriptKind {
    pub const ALL: [ScriptKind; 3] = [ScriptKind::Script, ScriptKind::LocalScript, ScriptKind::ModuleScript];
    pub fn label(self) -> &'static str {
        match self {
            ScriptKind::Script => "Script",
            ScriptKind::LocalScript => "LocalScript",
            ScriptKind::ModuleScript => "ModuleScript",
        }
    }
    /// Where a script of this kind lives in the emulated game.
    pub fn home(self) -> &'static str {
        match self {
            ScriptKind::Script => "ServerScriptService",
            ScriptKind::LocalScript => "StarterPlayer.StarterPlayerScripts",
            ScriptKind::ModuleScript => "ReplicatedStorage",
        }
    }
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
#[serde(default)]
pub struct EmuScript {
    pub name: String,
    pub kind: ScriptKind,
    pub code: String,
    pub enabled: bool,
}

impl Default for EmuScript {
    fn default() -> Self {
        Self { name: String::new(), kind: ScriptKind::Script, code: String::new(), enabled: true }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Level {
    Info,
    Warn,
    Error,
}

#[derive(Clone, Debug)]
pub struct LogLine {
    /// Seconds since the session started.
    pub time: f32,
    pub level: Level,
    pub text: String,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum State {
    Idle,
    Running,
    Paused,
}

/// One thing to draw in the preview: a filled polygon or a line of text, in viewport pixels.
#[derive(Clone, Debug)]
pub enum Draw {
    Poly { points: Vec<[f32; 2]>, color: [u8; 4] },
    /// `align`: 0 left, 1 centre, 2 right; always centred vertically on `pos`.
    Text { pos: [f32; 2], size: f32, color: [u8; 4], text: String, align: u8 },
}

#[derive(Default, Debug)]
pub struct Frame {
    pub size: [f32; 2],
    pub draws: Vec<Draw>,
}

struct Session {
    /// Error lines logged so far, cleared log or not.
    errors: AtomicU32,
    /// When the session ended, in ms since the Unix epoch (0 while it runs).
    ended: AtomicU64,
    /// The watchdog ended a task.
    timed_out: AtomicBool,
    stop: AtomicBool,
    paused: AtomicBool,
    done: AtomicBool,
    log: Mutex<Vec<LogLine>>,
    commands: Mutex<Vec<String>>,
    explorer: Mutex<String>,
    properties: Mutex<String>,
    stats: Mutex<String>,
    frame: Mutex<Arc<Frame>>,
    inspect: AtomicI64,
    /// Set while game:BindToClose callbacks run: they must finish by then.
    close_by: Mutex<Option<Instant>>,
    /// Keys a test holds down, and where it put the mouse.
    fake_keys: Mutex<BTreeSet<u16>>,
    fake_mouse: Mutex<(i32, i32)>,
}

impl Session {
    fn new() -> Arc<Self> {
        Arc::new(Self {
            errors: AtomicU32::new(0),
            ended: AtomicU64::new(0),
            timed_out: AtomicBool::new(false),
            stop: AtomicBool::new(false),
            paused: AtomicBool::new(false),
            done: AtomicBool::new(false),
            log: Mutex::new(Vec::new()),
            commands: Mutex::new(Vec::new()),
            explorer: Mutex::new(String::new()),
            properties: Mutex::new(String::new()),
            stats: Mutex::new(String::new()),
            frame: Mutex::new(Arc::new(Frame::default())),
            inspect: AtomicI64::new(0),
            close_by: Mutex::new(None),
            fake_keys: Mutex::new(BTreeSet::new()),
            fake_mouse: Mutex::new((0, 0)),
        })
    }

    fn push(&self, time: f64, level: Level, text: String) {
        if level == Level::Error {
            self.errors.fetch_add(1, Ordering::Relaxed);
        }
        let mut log = lock(&self.log);
        log.push(LogLine { time: time as f32, level, text });
        if log.len() > 2000 {
            let extra = log.len() - 2000;
            log.drain(..extra);
        }
    }
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

static CURRENT: Mutex<Option<Arc<Session>>> = Mutex::new(None);
/// Controller rumble asked for by HapticService, as heavy and light motor strength.
static RUMBLE: [AtomicU8; 2] = [AtomicU8::new(0), AtomicU8::new(0)];
/// When the page last showed the explorer or preview (ms since the Unix epoch).
static WATCHED: AtomicU64 = AtomicU64::new(0);
/// The preview's rectangle inside Padloom's client area, in pixels, and when it was last drawn.
static CANVAS: Mutex<Option<([i32; 4], u64)>> = Mutex::new(None);
/// Padloom's own window.
static OWN_WINDOW: AtomicIsize = AtomicIsize::new(0);
/// The user clicked into the preview, so keys they press there are for the emulated game.
static PREVIEW_FOCUS: AtomicBool = AtomicBool::new(false);

fn unix_ms() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64)
}

fn current() -> Option<Arc<Session>> {
    lock(&CURRENT).clone()
}

pub fn rumble() -> Motors {
    Motors { heavy: RUMBLE[0].load(Ordering::Relaxed), light: RUMBLE[1].load(Ordering::Relaxed) }
}

/// For controllers rumbled in short pulses: the strength to pulse with now, at most every 60 ms.
pub fn rumble_pulse() -> Option<f32> {
    static LAST: AtomicU64 = AtomicU64::new(0);
    let m = rumble();
    let strength = m.heavy.max(m.light);
    let now = unix_ms();
    if strength == 0 || now.saturating_sub(LAST.load(Ordering::Relaxed)) < 60 {
        return None;
    }
    LAST.store(now, Ordering::Relaxed);
    Some(strength as f32 / 255.0)
}

/// The page calls this while the explorer or preview is on screen, so the session publishes them.
pub fn watch() {
    WATCHED.store(unix_ms(), Ordering::Relaxed);
}

/// Where the preview is drawn this frame, so the mouse position scripts see matches what the
/// user sees, and whether the user has clicked into it.
pub fn set_preview(window: isize, rect: [i32; 4], focused: bool) {
    OWN_WINDOW.store(window, Ordering::Relaxed);
    *lock(&CANVAS) = Some((rect, unix_ms()));
    PREVIEW_FOCUS.store(focused, Ordering::Relaxed);
}

/// The preview is not on screen.
pub fn clear_preview(window: isize) {
    OWN_WINDOW.store(window, Ordering::Relaxed);
    *lock(&CANVAS) = None;
    PREVIEW_FOCUS.store(false, Ordering::Relaxed);
}

pub fn state() -> State {
    match current() {
        Some(s) if !s.done.load(Ordering::Relaxed) => {
            if s.paused.load(Ordering::Relaxed) { State::Paused } else { State::Running }
        }
        _ => State::Idle,
    }
}

/// How much a session may use. Zero means the default.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Limits {
    /// Megabytes of Luau memory.
    pub memory_mb: u32,
    /// Seconds a task may run without yielding before the watchdog ends it.
    pub timeout_s: u32,
}

impl Limits {
    fn options(self) -> Options {
        let mut o = Options::default();
        if self.memory_mb > 0 {
            o.memory = self.memory_mb as usize * 1024 * 1024;
        }
        if self.timeout_s > 0 {
            o.timeout = Duration::from_secs(self.timeout_s as u64);
        }
        o
    }
}

/// Whether scripts may send real keyboard and mouse input and rumble the controller. Off until
/// the user allows it on the Execution page.
static INPUT_ALLOWED: AtomicBool = AtomicBool::new(false);

pub fn allow_input(allowed: bool) {
    INPUT_ALLOWED.store(allowed, Ordering::Relaxed);
}

/// One running (or finished) Luau session, for whoever started it.
#[derive(Clone)]
pub struct Handle(Arc<Session>);

impl Handle {
    pub fn state(&self) -> State {
        if self.0.done.load(Ordering::Relaxed) {
            State::Idle
        } else if self.0.paused.load(Ordering::Relaxed) {
            State::Paused
        } else {
            State::Running
        }
    }
    pub fn stop(&self) {
        self.0.stop.store(true, Ordering::Relaxed);
    }
    pub fn set_paused(&self, paused: bool) {
        self.0.paused.store(paused, Ordering::Relaxed);
    }
    pub fn log(&self, from: usize) -> (Vec<LogLine>, usize) {
        let log = lock(&self.0.log);
        (log.get(from.min(log.len())..).unwrap_or_default().to_vec(), log.len())
    }
    pub fn clear_log(&self) {
        lock(&self.0.log).clear();
    }
    pub fn command(&self, code: String) {
        lock(&self.0.commands).push(code);
    }
    pub fn errors(&self) -> u32 {
        self.0.errors.load(Ordering::Relaxed)
    }
    pub fn timed_out(&self) -> bool {
        self.0.timed_out.load(Ordering::Relaxed)
    }
    /// When it ended, in ms since the Unix epoch.
    pub fn ended(&self) -> Option<u64> {
        Some(self.0.ended.load(Ordering::Relaxed)).filter(|t| *t != 0)
    }
}

/// Starts the simulated Roblox world with these scripts. One world runs at a time.
pub fn start_with(scripts: &[EmuScript], limits: Limits) -> Handle {
    stop();
    let session = Session::new();
    *lock(&CURRENT) = Some(session.clone());
    crate::kbm::observe();
    let scripts = scripts.to_vec();
    let s = session.clone();
    std::thread::Builder::new()
        .name("padloom-simulation".into())
        .spawn(move || run_session(&s, &scripts, limits.options()))
        .ok();
    Handle(session)
}

/// Runs one script as plain Luau, with nothing of the simulated world loaded. It ends when the
/// script and every task it started have finished. Any number can run at once.
pub fn start_standalone(name: &str, code: &str, limits: Limits) -> Handle {
    let session = Session::new();
    let scripts = vec![EmuScript { name: name.to_string(), kind: ScriptKind::Script, code: code.to_string(), enabled: true }];
    let s = session.clone();
    let mut opt = limits.options();
    opt.standalone = true;
    opt.end_when_idle = true;
    std::thread::Builder::new()
        .name("padloom-luau".into())
        .spawn(move || run_session(&s, &scripts, opt))
        .ok();
    Handle(session)
}

pub fn stop() {
    if let Some(s) = current() {
        s.stop.store(true, Ordering::Relaxed);
    }
}

pub fn explorer() -> String {
    current().map(|s| lock(&s.explorer).clone()).unwrap_or_default()
}

pub fn properties() -> String {
    current().map(|s| lock(&s.properties).clone()).unwrap_or_default()
}

pub fn stats() -> String {
    current().map(|s| lock(&s.stats).clone()).unwrap_or_default()
}

pub fn frame() -> Arc<Frame> {
    current().map(|s| lock(&s.frame).clone()).unwrap_or_default()
}

/// Which Instance (by the id the explorer lists) to show properties for.
pub fn inspect(id: i64) {
    if let Some(s) = current() {
        s.inspect.store(id, Ordering::Relaxed);
    }
}

/// A syntax error in `code`, as (line, message), or None when it compiles.
pub fn check(code: &str) -> Option<(usize, String)> {
    let err = mlua::Compiler::new().compile(code).err()?;
    let text = err.to_string();
    let text = text.strip_prefix("syntax error: ").unwrap_or(&text);
    // Luau reports ":LINE: message".
    let rest = text.strip_prefix(':').unwrap_or(text);
    match rest.split_once(": ") {
        Some((line, msg)) if line.chars().all(|c| c.is_ascii_digit()) && !line.is_empty() => Some((line.parse().unwrap_or(1), msg.to_string())),
        _ => Some((1, text.to_string())),
    }
}

/// Names of everything the emulation implements, for autocomplete and the reference list.
#[derive(Default, Debug)]
pub struct Api {
    /// Section ("globals", "services", "types", "enums", "classes") to its names.
    pub lists: BTreeMap<String, Vec<String>>,
    /// Class, data type or Enum name to its members.
    pub members: BTreeMap<String, Vec<String>>,
    /// Every member name, for completing after a dot or colon when the type is unknown.
    pub all_members: Vec<String>,
}

pub fn api() -> &'static Api {
    static API: OnceLock<Api> = OnceLock::new();
    API.get_or_init(|| {
        let mut api = Api::default();
        let session = Session::new();
        let built = (|| -> mlua::Result<String> {
            let (_lua, e) = build(&session, &Options { test: true, ..Options::default() }, Arc::new(Clock::new(true)), Arc::new(Mutex::new(BTreeSet::new())))?;
            e.get::<Function>("api")?.call(())
        })();
        if let Ok(text) = built {
            let mut all = BTreeSet::new();
            for line in text.lines() {
                let mut parts = line.splitn(3, '\t');
                let (Some(section), Some(key), Some(names)) = (parts.next(), parts.next(), parts.next()) else { continue };
                let names: Vec<String> = names.split(',').filter(|n| !n.is_empty()).map(str::to_string).collect();
                if section == "list" {
                    api.lists.insert(key.to_string(), names);
                } else {
                    all.extend(names.iter().cloned());
                    api.members.insert(key.to_string(), names);
                }
            }
            api.all_members = all.into_iter().collect();
        }
        api
    })
}

/// Session time: real seconds that stop while paused, or a clock tests advance by hand.
struct Clock {
    start: Instant,
    paused: Mutex<Duration>,
    virt: Option<AtomicU64>,
}

impl Clock {
    fn new(virtual_clock: bool) -> Self {
        Self { start: Instant::now(), paused: Mutex::new(Duration::ZERO), virt: virtual_clock.then(|| AtomicU64::new(0f64.to_bits())) }
    }
    fn now(&self) -> f64 {
        match &self.virt {
            Some(v) => f64::from_bits(v.load(Ordering::Relaxed)),
            None => self.start.elapsed().saturating_sub(*lock(&self.paused)).as_secs_f64(),
        }
    }
    fn advance(&self, seconds: f64) {
        if let Some(v) = &self.virt {
            v.store((f64::from_bits(v.load(Ordering::Relaxed)) + seconds).to_bits(), Ordering::Relaxed);
        }
    }
}

#[derive(Clone)]
struct Options {
    /// Tests: virtual clock, fake input, a fixed 800x600 viewport, nothing sent to Windows.
    test: bool,
    /// End the session once no script task is waiting on anything.
    end_when_idle: bool,
    /// How long a task may run without yielding.
    timeout: Duration,
    /// Give up after this much session time (tests).
    max_time: f64,
    /// Plain Luau: only the scheduler is loaded, not the simulated world.
    standalone: bool,
    /// Bytes of Luau memory the session may use.
    memory: usize,
}

impl Default for Options {
    fn default() -> Self {
        Self { test: false, end_when_idle: false, timeout: Duration::from_secs(10), max_time: f64::INFINITY, standalone: false, memory: 512 * 1024 * 1024 }
    }
}

const STOPPED: &str = "padloom: script stopped";
const PARTS: [(&str, &str); 6] = [
    ("=padloom/core", include_str!("emulation/core.luau")),
    ("=padloom/types", include_str!("emulation/types.luau")),
    ("=padloom/instance", include_str!("emulation/instance.luau")),
    ("=padloom/services", include_str!("emulation/services.luau")),
    ("=padloom/input", include_str!("emulation/input.luau")),
    ("=padloom/world", include_str!("emulation/world.luau")),
];

fn to_json(v: &Value, depth: u8) -> mlua::Result<serde_json::Value> {
    use serde_json::Value as J;
    Ok(match v {
        Value::Nil => J::Null,
        Value::Boolean(b) => J::Bool(*b),
        Value::Integer(n) => J::from(*n as i64),
        Value::Number(n) => {
            if n.fract() == 0.0 && n.abs() < 9.0e15 { J::from(*n as i64) } else { serde_json::Number::from_f64(*n).map_or(J::Null, J::Number) }
        }
        Value::String(s) => J::String(s.to_string_lossy()),
        Value::Table(t) => {
            if depth > 60 {
                return Err(mlua::Error::runtime("tables cannot be cyclic"));
            }
            // Instances and data types have no JSON form: null, as in Roblox.
            if t.metatable().is_some_and(|m| m.raw_get::<Value>("__type").is_ok_and(|v| !v.is_nil())) {
                return Ok(J::Null);
            }
            let len = t.raw_len();
            if len > 0 {
                let mut out = Vec::with_capacity(len);
                for i in 1..=len {
                    out.push(to_json(&t.raw_get::<Value>(i)?, depth + 1)?);
                }
                J::Array(out)
            } else {
                let mut out = serde_json::Map::new();
                for pair in t.pairs::<Value, Value>() {
                    let (k, v) = pair?;
                    let key = match &k {
                        Value::String(s) => s.to_string_lossy(),
                        Value::Integer(n) => n.to_string(),
                        Value::Number(n) => n.to_string(),
                        _ => continue,
                    };
                    out.insert(key, to_json(&v, depth + 1)?);
                }
                if out.is_empty() { J::Array(Vec::new()) } else { J::Object(out) }
            }
        }
        _ => J::Null,
    })
}

fn from_json(lua: &Lua, v: &serde_json::Value) -> mlua::Result<Value> {
    use serde_json::Value as J;
    Ok(match v {
        J::Null => Value::Nil,
        J::Bool(b) => Value::Boolean(*b),
        J::Number(n) => Value::Number(n.as_f64().unwrap_or(0.0)),
        J::String(s) => Value::String(lua.create_string(s)?),
        J::Array(a) => {
            let t = lua.create_table_with_capacity(a.len(), 0)?;
            for (i, item) in a.iter().enumerate() {
                t.raw_set(i + 1, from_json(lua, item)?)?;
            }
            Value::Table(t)
        }
        J::Object(o) => {
            let t = lua.create_table_with_capacity(0, o.len())?;
            for (k, item) in o {
                t.raw_set(k.as_str(), from_json(lua, item)?)?;
            }
            Value::Table(t)
        }
    })
}

fn color(v: &[f32]) -> [u8; 4] {
    let c = |x: f32| (x.clamp(0.0, 1.0) * 255.0).round() as u8;
    [c(v[0]), c(v[1]), c(v[2]), c(v[3])]
}

/// Turns the flat list the Luau side publishes into draw commands.
/// Polygon: 0, n, r, g, b, a, then n x/y pairs. Text: 1, x, y, size, r, g, b, a, text index, align.
fn parse_frame(w: f32, h: f32, nums: &[f32], texts: &[String]) -> Frame {
    let mut draws = Vec::new();
    let mut i = 0;
    while i < nums.len() {
        if nums[i] == 0.0 && i + 6 <= nums.len() {
            let n = nums[i + 1] as usize;
            let end = i + 6 + n * 2;
            if end > nums.len() {
                break;
            }
            let points = nums[i + 6..end].chunks(2).map(|p| [p[0], p[1]]).collect();
            draws.push(Draw::Poly { points, color: color(&nums[i + 2..i + 6]) });
            i = end;
        } else if nums[i] == 1.0 && i + 10 <= nums.len() {
            let text = texts.get(nums[i + 8] as usize).cloned().unwrap_or_default();
            draws.push(Draw::Text { pos: [nums[i + 1], nums[i + 2]], size: nums[i + 3], color: color(&nums[i + 4..i + 8]), text, align: nums[i + 9] as u8 });
            i += 10;
        } else {
            break;
        }
    }
    Frame { size: [w, h], draws }
}

#[cfg(test)]
static TEST_STORE: Mutex<String> = Mutex::new(String::new());

fn store_path() -> std::path::PathBuf {
    crate::storage::root().join("emulation-datastores.json")
}

/// Makes the Luau state and loads the emulation library into it. Returns the state and `E`.
fn build(session: &Arc<Session>, opt: &Options, clock: Arc<Clock>, held: Arc<Mutex<BTreeSet<u16>>>) -> mlua::Result<(Lua, Table)> {
    let lua = Lua::new();
    lua.set_memory_limit(opt.memory)?;
    let g = lua.globals();
    // Nothing that reaches outside the state.
    for name in ["require", "loadstring", "package", "collectgarbage"] {
        g.set(name, Value::Nil)?;
    }

    // Reset by the scheduler each time it resumes a task; the watchdog measures from here.
    let mark = Arc::new(Mutex::new(Instant::now()));
    {
        let (s, clock, mark, timeout) = (session.clone(), clock.clone(), mark.clone(), opt.timeout);
        let calls = AtomicU32::new(0);
        lua.set_interrupt(move |_| {
            if s.stop.load(Ordering::Relaxed) {
                return Err(mlua::Error::runtime(STOPPED));
            }
            if calls.fetch_add(1, Ordering::Relaxed) % 256 != 0 {
                return Ok(mlua::VmState::Continue);
            }
            if s.paused.load(Ordering::Relaxed) {
                let began = Instant::now();
                while s.paused.load(Ordering::Relaxed) && !s.stop.load(Ordering::Relaxed) {
                    std::thread::sleep(Duration::from_millis(10));
                }
                *lock(&clock.paused) += began.elapsed();
                *lock(&mark) += began.elapsed();
            }
            if lock(&s.close_by).is_some_and(|t| Instant::now() > t) {
                return Err(mlua::Error::runtime(STOPPED));
            }
            let mut m = lock(&mark);
            if m.elapsed() > timeout {
                *m = Instant::now();
                s.timed_out.store(true, Ordering::Relaxed);
                return Err(mlua::Error::runtime("Script timeout: exhausted allowed execution time"));
            }
            Ok(mlua::VmState::Continue)
        });
    }

    let sink = Arc::new(Mutex::new(WinSink::default()));
    let test = opt.test;
    // Sending input follows the same rule as the Scripts page ("only in games", mapping paused).
    // It also needs the user's say-so on the Execution page.
    let live = move || !test && INPUT_ALLOWED.load(Ordering::Relaxed) && crate::scripts::allowed();
    // Reading input: with another window in front, the same rule; with Padloom in front, only
    // once the user has clicked into the preview, so typing in the editor moves nothing.
    let listening = Arc::new(AtomicBool::new(false));
    let press = {
        let (sink, held, s) = (sink.clone(), held.clone(), session.clone());
        move |vk: u16, down: bool| {
            // In a test, sending a key presses it for the emulated game instead of for Windows.
            if test {
                let mut keys = lock(&s.fake_keys);
                if down { keys.insert(vk); } else { keys.remove(&vk); }
                return;
            }
            if !live() && down {
                return;
            }
            let mut h = lock(&held);
            if down { h.insert(vk); } else if !h.remove(&vk) { return; }
            lock(&sink).key(vk, down);
        }
    };

    let pl = lua.create_table()?;
    {
        let (s, clock) = (session.clone(), clock.clone());
        pl.set("log", lua.create_function(move |_, (level, text): (String, String)| {
            let level = match level.as_str() { "error" => Level::Error, "warn" => Level::Warn, _ => Level::Info };
            s.push(clock.now(), level, text);
            Ok(())
        })?)?;
    }
    pl.set("now", lua.create_function({ let clock = clock.clone(); move |_, ()| Ok(clock.now()) })?)?;
    pl.set("unix", lua.create_function(|_, ()| Ok(unix_ms() as f64 / 1000.0))?)?;
    pl.set("mark", lua.create_function({ let mark = mark.clone(); move |_, ()| { *lock(&mark) = Instant::now(); Ok(()) } })?)?;
    pl.set("test", opt.test)?;
    pl.set("compile", lua.create_function(|lua, (source, name): (String, String)| {
        match lua.load(source).set_name(name).into_function() {
            Ok(f) => Ok((Some(f), None)),
            Err(e) => {
                let text = e.to_string();
                Ok((None, Some(text.strip_prefix("syntax error: ").unwrap_or(&text).to_string())))
            }
        }
    })?)?;
    {
        let (s, listening) = (session.clone(), listening.clone());
        pl.set("down", lua.create_function(move |_, vk: u16| {
            Ok(if test { lock(&s.fake_keys).contains(&vk) } else { listening.load(Ordering::Relaxed) && crate::kbm::pressed(vk) })
        })?)?;
    }
    pl.set("key", lua.create_function({ let press = press.clone(); move |_, (vk, down): (u16, bool)| { press(vk, down); Ok(()) } })?)?;
    {
        let sink = sink.clone();
        pl.set("move_rel", lua.create_function(move |_, (x, y): (f64, f64)| {
            if live() { lock(&sink).mouse_move(x.round() as i32, y.round() as i32); }
            Ok(())
        })?)?;
    }
    {
        let s = session.clone();
        pl.set("move_abs", lua.create_function(move |_, (x, y): (f64, f64)| {
            if test {
                *lock(&s.fake_mouse) = (x.round() as i32, y.round() as i32);
            } else if live() {
                unsafe { windows_sys::Win32::UI::WindowsAndMessaging::SetCursorPos(x.round() as i32, y.round() as i32); }
            }
            Ok(())
        })?)?;
    }
    {
        let sink = sink.clone();
        pl.set("wheel", lua.create_function(move |_, n: i32| {
            if live() { lock(&sink).wheel(WheelDir::Up, n); }
            Ok(())
        })?)?;
    }
    {
        let s = session.clone();
        pl.set("cursor", lua.create_function(move |_, ()| {
            if test {
                return Ok(*lock(&s.fake_mouse));
            }
            let mut p = windows_sys::Win32::Foundation::POINT { x: 0, y: 0 };
            unsafe { windows_sys::Win32::UI::WindowsAndMessaging::GetCursorPos(&mut p); }
            Ok((p.x, p.y))
        })?)?;
    }
    // The viewport scripts see: left, top, width, height on screen, and which window it is.
    let (view_session, view_listening) = (session.clone(), listening.clone());
    pl.set("view", lua.create_function(move |_, ()| {
        let listening = &view_listening;
        use windows_sys::Win32::UI::WindowsAndMessaging::*;
        if test {
            // Tests switch to "another window" by holding the unassigned key 0xE8.
            let other = lock(&view_session.fake_keys).contains(&0xE8);
            return Ok((0, 0, 800, 600, if other { 2i64 } else { 1 }));
        }
        let mut info: WINDOWINFO = unsafe { std::mem::zeroed() };
        info.cbSize = std::mem::size_of::<WINDOWINFO>() as u32;
        let hwnd = unsafe { GetForegroundWindow() };
        let own = hwnd as isize != 0 && hwnd as isize == OWN_WINDOW.load(Ordering::Relaxed);
        listening.store(if own { PREVIEW_FOCUS.load(Ordering::Relaxed) } else { crate::scripts::allowed() }, Ordering::Relaxed);
        if !hwnd.is_null() && unsafe { GetWindowInfo(hwnd, &mut info) } != 0 && info.rcClient.right > info.rcClient.left {
            let r = info.rcClient;
            // With Padloom in front, the preview on the Emulation page is the viewport.
            if let Some((c, drawn)) = *lock(&CANVAS) {
                if own && c[2] > 0 && c[3] > 0 && unix_ms().saturating_sub(drawn) < 1000 {
                    return Ok((r.left + c[0], r.top + c[1], c[2], c[3], hwnd as i64));
                }
            }
            return Ok((r.left, r.top, r.right - r.left, r.bottom - r.top, hwnd as i64));
        }
        Ok((0, 0, unsafe { GetSystemMetrics(SM_CXSCREEN) }, unsafe { GetSystemMetrics(SM_CYSCREEN) }, 0))
    })?)?;
    // Buttons as a bit per `Btn` index, then LT, RT, LX, LY, RX, RY and whether a pad is there.
    let pad_listening = listening.clone();
    pl.set("pad", lua.create_function(move |_, ()| {
        let snap = if test { None } else { crate::scripts::pad_snapshot() };
        let p = if pad_listening.load(Ordering::Relaxed) { snap.unwrap_or_default() } else { PadSnapshot::default() };
        let bits = Btn::ALL.iter().filter(|b| p.buttons[b.index()]).fold(0u32, |m, b| m | 1 << b.index());
        Ok((bits, p.triggers[0], p.triggers[1], p.sticks[0][0], p.sticks[0][1], p.sticks[1][0], p.sticks[1][1], snap.is_some()))
    })?)?;
    let mut names = vec![""; crate::model::BTN_COUNT];
    for b in Btn::ALL {
        names[b.index()] = crate::scripts::btn_name(b);
    }
    pl.set("pad_names", names)?;
    pl.set("rumble", lua.create_function(move |_, (heavy, light): (f64, f64)| {
        if !test && INPUT_ALLOWED.load(Ordering::Relaxed) {
            RUMBLE[0].store((heavy.clamp(0.0, 1.0) * 255.0) as u8, Ordering::Relaxed);
            RUMBLE[1].store((light.clamp(0.0, 1.0) * 255.0) as u8, Ordering::Relaxed);
        }
        Ok(())
    })?)?;
    pl.set("json_encode", lua.create_function(|_, v: Value| {
        let j = to_json(&v, 0)?;
        serde_json::to_string(&j).map_err(|e| mlua::Error::runtime(e.to_string()))
    })?)?;
    pl.set("json_decode", lua.create_function(|lua, s: String| match serde_json::from_str::<serde_json::Value>(&s) {
        Ok(j) => Ok((from_json(lua, &j)?, None)),
        Err(e) => Ok((Value::Nil, Some(e.to_string()))),
    })?)?;
    pl.set("store_read", lua.create_function(move |_, ()| {
        #[cfg(test)]
        if test {
            return Ok(lock(&TEST_STORE).clone());
        }
        Ok(std::fs::read_to_string(store_path()).unwrap_or_default())
    })?)?;
    pl.set("store_write", lua.create_function(move |_, text: String| {
        #[cfg(test)]
        if test {
            *lock(&TEST_STORE) = text;
            return Ok(());
        }
        let path = store_path();
        let tmp = path.with_extension("json.tmp");
        std::fs::write(&tmp, text).and_then(|_| std::fs::rename(&tmp, &path)).map_err(|e| mlua::Error::runtime(format!("could not save the data store file: {e}")))
    })?)?;
    pl.set("watching", lua.create_function(|_, ()| Ok(unix_ms().saturating_sub(WATCHED.load(Ordering::Relaxed)) < 1000))?)?;
    pl.set("inspect", lua.create_function({ let s = session.clone(); move |_, ()| Ok(s.inspect.load(Ordering::Relaxed)) })?)?;
    pl.set("publish", lua.create_function({ let s = session.clone(); move |_, (explorer, properties, stats): (String, String, String)| {
        *lock(&s.explorer) = explorer;
        *lock(&s.properties) = properties;
        *lock(&s.stats) = stats;
        Ok(())
    } })?)?;
    pl.set("publish_frame", lua.create_function({ let s = session.clone(); move |_, (w, h, nums, texts): (f32, f32, Vec<f32>, Vec<String>)| {
        *lock(&s.frame) = Arc::new(parse_frame(w, h, &nums, &texts));
        Ok(())
    } })?)?;

    let e = lua.create_table()?;
    e.set("pl", pl)?;
    if opt.standalone {
        lua.load(PARTS[0].1).set_name(PARTS[0].0).call::<()>(e.clone())?;
        lua.load(include_str!("emulation/standalone.luau")).set_name("=padloom/standalone").call::<()>(e.clone())?;
        return Ok((lua, e));
    }
    for (name, source) in PARTS {
        lua.load(source).set_name(name).call::<()>(e.clone())?;
    }
    Ok((lua, e))
}

fn run_session(session: &Arc<Session>, scripts: &[EmuScript], opt: Options) {
    let clock = Arc::new(Clock::new(opt.test));
    let held = Arc::new(Mutex::new(BTreeSet::new()));
    let result = run(session, scripts, &opt, clock.clone(), held.clone());
    if let Err(e) = result {
        let text = crate::scripts::why(&e);
        if !session.stop.load(Ordering::Relaxed) && !text.contains(STOPPED) {
            session.push(clock.now(), Level::Error, format!("Stopped: {}", text.strip_prefix("runtime error: ").unwrap_or(&text)));
        }
    }
    // Let go of anything the scripts left pressed, and stop any rumble.
    let mut sink = WinSink::default();
    for vk in lock(&held).iter() {
        sink.key(*vk, false);
    }
    if !opt.test {
        RUMBLE[0].store(0, Ordering::Relaxed);
        RUMBLE[1].store(0, Ordering::Relaxed);
    }
    session.ended.store(unix_ms().max(1), Ordering::Relaxed);
    session.done.store(true, Ordering::Relaxed);
}

fn run(session: &Arc<Session>, scripts: &[EmuScript], opt: &Options, clock: Arc<Clock>, held: Arc<Mutex<BTreeSet<u16>>>) -> mlua::Result<()> {
    let (lua, e) = build(session, opt, clock.clone(), held)?;
    let list = lua.create_table()?;
    for s in scripts.iter().filter(|s| s.enabled) {
        let t = lua.create_table()?;
        t.set("name", s.name.as_str())?;
        t.set("kind", s.kind.label())?;
        t.set("code", s.code.as_str())?;
        list.push(t)?;
    }
    e.get::<Function>("boot")?.call::<()>(list)?;
    let step: Function = e.get("step")?;
    let command: Function = e.get("command")?;
    // Stop was pressed (or a test ran out of work): game:BindToClose callbacks get their moment.
    let close = |e: &Table| {
        *lock(&session.close_by) = Some(Instant::now() + Duration::from_secs(3));
        session.stop.store(false, Ordering::Relaxed);
        let closing = e.get::<Function>("close").and_then(|f| f.call::<()>(()));
        session.stop.store(true, Ordering::Relaxed);
        closing
    };
    loop {
        if session.stop.load(Ordering::Relaxed) {
            return close(&e);
        }
        if session.paused.load(Ordering::Relaxed) {
            let began = Instant::now();
            std::thread::sleep(Duration::from_millis(15));
            *lock(&clock.paused) += began.elapsed();
            continue;
        }
        let pending: Vec<String> = std::mem::take(&mut *lock(&session.commands));
        for code in pending {
            command.call::<()>(code)?;
        }
        let busy: bool = step.call(())?;
        if (opt.end_when_idle && !busy) || clock.now() > opt.max_time {
            return close(&e);
        }
        if opt.test {
            clock.advance(1.0 / 240.0);
        } else {
            std::thread::sleep(Duration::from_millis(1));
        }
    }
}

/// Runs scripts in a test session (virtual clock, no real input or output) and returns its log.
#[cfg(test)]
pub(crate) fn run_for_test(scripts: &[EmuScript], max_time: f64) -> Vec<LogLine> {
    let session = Session::new();
    run_session(&session, scripts, Options { test: true, max_time, ..Options::default() });
    let log = lock(&session.log).clone();
    log
}

#[cfg(test)]
mod tests;
