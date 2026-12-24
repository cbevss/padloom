//! Execution: runs scripts in several languages and against several targets, and keeps track of
//! what is running.
//!
//! Three layers, kept apart on purpose:
//!   * languages and their runtimes (this file and `process.rs`): Luau is built in; every other
//!     language is a manifest that names an interpreter installed on the PC;
//!   * targets (this file): where a script runs. Standalone, the simulated Roblox world
//!     (`crate::emulation`), or a game through an adapter;
//!   * game adapters (`adapters.rs`): manifests that connect a game's own documented scripting
//!     interface (RCON, Roblox Open Cloud).
//!
//! Nothing here injects into a game process or works around a game's protections. A target that
//! has no genuine integration says so instead of running something else.

pub mod adapters;
pub mod process;
pub mod rcon;
mod secret;
pub(crate) use secret::{protect, reveal};
#[cfg(test)]
mod tests;

pub use crate::emulation::{Level, LogLine, ScriptKind, State};
use crate::emulation::{self, EmuScript, Limits};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

pub const LUAU: &str = "luau";
pub const STANDALONE: &str = "standalone";
pub const SIMULATION: &str = "roblox-sim";
/// The permission that lets simulated scripts send real input and rumble.
pub const PERMIT_INPUT: &str = "input";

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

fn unix_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
}

// ---------------------------------------------------------------------------------------------
// Saved scripts and settings

fn yes() -> bool {
    true
}
fn luau() -> String {
    LUAU.into()
}
fn simulation() -> String {
    SIMULATION.into()
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
pub struct ExecScript {
    pub name: String,
    #[serde(default = "luau")]
    pub language: String,
    #[serde(default = "simulation")]
    pub target: String,
    /// Script, LocalScript or ModuleScript: only the Roblox simulation uses it.
    #[serde(default)]
    pub kind: ScriptKind,
    pub code: String,
    /// Left out of the Roblox simulation when off.
    #[serde(default = "yes")]
    pub enabled: bool,
}

/// How to reach a game: saved per adapter.
#[derive(Serialize, Deserialize, Clone, PartialEq, Debug, Default)]
#[serde(default)]
pub struct Connection {
    pub host: String,
    pub port: u16,
    /// The RCON password or API key, encrypted for this Windows user.
    pub secret: String,
    pub universe: String,
    pub place: String,
}

impl Connection {
    pub fn secret(&self) -> String {
        secret::reveal(&self.secret).unwrap_or_default()
    }
    pub fn set_secret(&mut self, plain: &str) {
        self.secret = secret::protect(plain);
    }
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
#[serde(default)]
pub struct Settings {
    /// Megabytes a script may use (Luau state, or a program and everything it starts).
    pub memory_mb: u32,
    /// Seconds a Luau task may run without yielding.
    pub luau_timeout_s: u32,
    /// Seconds a standalone program may run in total; 0 for no limit.
    pub time_limit_s: u32,
    /// What the user has allowed: "run:<language>", "connect:<adapter>", "input".
    pub permissions: BTreeSet<String>,
    pub connections: BTreeMap<String, Connection>,
}

impl Default for Settings {
    fn default() -> Self {
        Self { memory_mb: 512, luau_timeout_s: 10, time_limit_s: 0, permissions: BTreeSet::new(), connections: BTreeMap::new() }
    }
}

impl Settings {
    fn luau_limits(&self) -> Limits {
        Limits { memory_mb: self.memory_mb.clamp(16, 4096), timeout_s: self.luau_timeout_s.clamp(1, 600) }
    }
    pub fn allows(&self, permission: &str) -> bool {
        self.permissions.contains(permission)
    }
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Debug, Default)]
#[serde(default)]
pub struct Saved {
    pub scripts: Vec<ExecScript>,
    pub settings: Settings,
}

/// Scripts saved by the Emulation tab of v1.25 become Luau scripts for the Roblox simulation.
pub fn migrate(old: Vec<EmuScript>) -> Saved {
    let scripts = old.into_iter().map(|s| ExecScript { name: s.name, language: LUAU.into(), target: SIMULATION.into(), kind: s.kind, code: s.code, enabled: s.enabled }).collect();
    Saved { scripts, settings: Settings::default() }
}

/// What is on disk. The first time, the v1.25 Emulation scripts are carried over; that file is
/// left where it is, so going back to the older version still finds them.
pub fn load() -> Saved {
    let root = crate::storage::root();
    if let Ok(bytes) = std::fs::read(root.join("execution.json")) {
        return serde_json::from_slice(&bytes).unwrap_or_default();
    }
    match std::fs::read(root.join("emulation.json")).ok().and_then(|b| serde_json::from_slice::<Vec<EmuScript>>(&b).ok()) {
        Some(old) => migrate(old),
        None => Saved::default(),
    }
}

pub fn save(saved: &Saved) -> Result<(), String> {
    let data = serde_json::to_vec_pretty(saved).map_err(|e| e.to_string())?;
    crate::storage::write_atomic(&crate::storage::root().join("execution.json"), &data).map_err(|e| e.to_string())
}

/// Where language and adapter manifests the user adds go.
pub fn manifest_dir(kind: &str) -> PathBuf {
    crate::storage::root().join("execution").join(kind)
}

fn user_manifests<T: for<'a> Deserialize<'a>>(kind: &str) -> Vec<T> {
    #[allow(unused_mut)]
    let mut out = Vec::new();
    #[cfg(test)]
    let _ = kind;
    #[cfg(not(test))]
    if let Ok(dir) = std::fs::read_dir(manifest_dir(kind)) {
        let mut files: Vec<PathBuf> = dir.flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x == "json")).collect();
        files.sort();
        for f in files {
            if let Some(item) = std::fs::read(&f).ok().and_then(|b| serde_json::from_slice::<T>(&b).ok()) {
                out.push(item);
            }
        }
    }
    out
}

// ---------------------------------------------------------------------------------------------
// Languages and their runtimes

/// One way to start a language: the program and its arguments (`{file}` is the script), and the
/// arguments that make it print its version, which is how Padloom checks it really works.
#[derive(Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(default)]
pub struct Candidate {
    pub run: Vec<String>,
    pub version: Vec<String>,
}

#[derive(Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(default)]
pub struct Language {
    pub id: String,
    pub name: String,
    /// File extensions without the dot; the first is used for the file a run is written to.
    pub extensions: Vec<String>,
    /// Interpreters to look for, in order. Empty for Luau (built in) and for languages that only
    /// exist inside a game.
    pub commands: Vec<Candidate>,
    pub env: BTreeMap<String, String>,
    pub line_comments: Vec<String>,
    /// Opening and closing marks of a block comment.
    pub block_comment: Vec<String>,
    /// Characters that open and close a string.
    pub quotes: String,
    pub keywords: Vec<String>,
    pub builtins: Vec<String>,
    /// What a new script starts as.
    pub starter: String,
    pub about: String,
    /// Came from a manifest file the user added.
    #[serde(skip)]
    pub user: bool,
}

const BUILTIN_LANGUAGES: &str = include_str!("execution/languages.json");

pub fn languages() -> &'static [Language] {
    static ALL: OnceLock<Vec<Language>> = OnceLock::new();
    ALL.get_or_init(|| {
        let mut all: Vec<Language> = serde_json::from_str(BUILTIN_LANGUAGES).expect("built-in languages");
        for mut extra in user_manifests::<Language>("languages") {
            extra.user = true;
            // Luau is the built-in engine; a manifest cannot replace it.
            if extra.id.is_empty() || extra.id == LUAU {
                continue;
            }
            match all.iter_mut().find(|l| l.id == extra.id) {
                Some(slot) => *slot = extra,
                None => all.push(extra),
            }
        }
        all
    })
}

pub fn language(id: &str) -> Option<&'static Language> {
    languages().iter().find(|l| l.id == id)
}

/// The language a file with this extension is written in.
pub fn language_for_extension(ext: &str) -> Option<&'static Language> {
    let ext = ext.trim_start_matches('.').to_ascii_lowercase();
    languages().iter().find(|l| l.extensions.iter().any(|e| *e == ext))
}

#[derive(Clone, Debug, PartialEq)]
pub enum Runtime {
    /// Luau, compiled into Padloom.
    Builtin,
    Found { exe: PathBuf, args: Vec<String>, version: String },
    /// None of the language's interpreters is installed.
    Missing,
    /// Still being looked for.
    Checking,
    /// The language has no interpreter of its own: it only runs inside a game.
    GameOnly,
}

fn find_on_path(name: &str) -> Option<PathBuf> {
    let given = PathBuf::from(name);
    if given.is_absolute() {
        return given.is_file().then_some(given);
    }
    let file = if given.extension().is_some() { name.to_string() } else { format!("{name}.exe") };
    std::env::split_paths(&std::env::var_os("PATH")?).map(|dir| dir.join(&file)).find(|p| p.is_file())
}

/// Runs a program that should print something and end quickly. None if it fails or hangs.
fn quick_output(exe: &std::path::Path, args: &[String]) -> Option<String> {
    use std::os::windows::process::CommandExt;
    let mut child = std::process::Command::new(exe)
        .args(args)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .creation_flags(0x0800_0000)
        .spawn()
        .ok()?;
    let began = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(status)) => {
                let out = child.wait_with_output().ok()?;
                if !status.success() {
                    return None;
                }
                let text = format!("{}\n{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
                return text.lines().map(str::trim).find(|l| !l.is_empty()).map(|l| l.chars().take(80).collect());
            }
            Ok(None) if began.elapsed() < Duration::from_secs(8) => std::thread::sleep(Duration::from_millis(20)),
            _ => {
                child.kill().ok();
                return None;
            }
        }
    }
}

fn detect(lang: &Language) -> Runtime {
    if lang.id == LUAU {
        return Runtime::Builtin;
    }
    if lang.commands.is_empty() {
        return Runtime::GameOnly;
    }
    for c in &lang.commands {
        let Some(exe) = c.run.first().and_then(|name| find_on_path(name)) else { continue };
        // Only an interpreter that actually answers counts: the Microsoft Store's python.exe
        // placeholder, for one, is on PATH without Python being installed.
        if let Some(version) = quick_output(&exe, &c.version) {
            return Runtime::Found { exe, args: c.run[1..].to_vec(), version };
        }
    }
    Runtime::Missing
}

static RUNTIMES: Mutex<BTreeMap<String, Runtime>> = Mutex::new(BTreeMap::new());
static DETECTING: AtomicBool = AtomicBool::new(false);

/// Looks for every language's interpreter again, in the background.
pub fn redetect() {
    if DETECTING.swap(true, Ordering::SeqCst) {
        return;
    }
    lock(&RUNTIMES).clear();
    std::thread::Builder::new()
        .name("padloom-runtimes".into())
        .spawn(|| {
            for lang in languages() {
                let found = detect(lang);
                lock(&RUNTIMES).insert(lang.id.clone(), found);
            }
            DETECTING.store(false, Ordering::SeqCst);
        })
        .ok();
}

/// What runs this language here. The first call starts the search and says `Checking`.
pub fn runtime(id: &str) -> Runtime {
    if id == LUAU {
        return Runtime::Builtin;
    }
    static STARTED: std::sync::Once = std::sync::Once::new();
    STARTED.call_once(redetect);
    lock(&RUNTIMES).get(id).cloned().unwrap_or(Runtime::Checking)
}

/// Like `runtime`, but waits for the search to finish.
pub fn runtime_now(id: &str) -> Runtime {
    let began = Instant::now();
    loop {
        match runtime(id) {
            Runtime::Checking if began.elapsed() < Duration::from_secs(40) => std::thread::sleep(Duration::from_millis(20)),
            found => return found,
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Targets

/// What kind of place a script runs in. The page shows this next to every target and every run,
/// so a simulated run is never mistaken for one inside a game.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Class {
    /// Inside Padloom's own Luau engine: no files, network or other programs.
    Sandboxed,
    /// A real program on this PC, with the user's own access.
    Local,
    /// Padloom's stand-in for a game. Nothing reaches a real game.
    Simulated,
    /// The game itself, through an interface the game provides.
    Game,
    /// No genuine way to run there.
    Unavailable,
}

impl Class {
    pub fn label(self) -> &'static str {
        match self {
            Class::Sandboxed => "Sandboxed",
            Class::Local => "Local program",
            Class::Simulated => "Simulated",
            Class::Game => "Live game",
            Class::Unavailable => "Not available",
        }
    }
    pub fn about(self) -> &'static str {
        match self {
            Class::Sandboxed => "Runs inside Padloom's Luau engine. It cannot reach files, the network or other programs.",
            Class::Local => "Runs as a real program on this PC with your Windows account's access to files and the network. It is not sandboxed.",
            Class::Simulated => "Runs in Padloom's simulated world, not in a real game. Game data it returns is the simulation's own.",
            Class::Game => "Runs in the real game, through the scripting interface the game itself provides.",
            Class::Unavailable => "There is no genuine way to run scripts there.",
        }
    }
}

#[derive(Clone, PartialEq, Debug)]
pub struct Target {
    pub id: String,
    pub name: String,
    pub class: Class,
}

/// Where a script in this language can run.
pub fn targets(language_id: &str) -> Vec<Target> {
    let mut out = Vec::new();
    let Some(lang) = language(language_id) else { return out };
    if lang.id == LUAU {
        out.push(Target { id: STANDALONE.into(), name: "Standalone Luau".into(), class: Class::Sandboxed });
        out.push(Target { id: SIMULATION.into(), name: "Roblox simulation".into(), class: Class::Simulated });
    } else if !lang.commands.is_empty() {
        out.push(Target { id: STANDALONE.into(), name: format!("Standalone {}", lang.name), class: Class::Local });
    }
    for a in adapters::adapters().iter().filter(|a| a.languages.iter().any(|l| *l == lang.id)) {
        out.push(Target { id: a.id.clone(), name: a.name.clone(), class: if a.kind == "unavailable" { Class::Unavailable } else { Class::Game } });
    }
    out
}

pub fn target(language_id: &str, id: &str) -> Option<Target> {
    targets(language_id).into_iter().find(|t| t.id == id)
}

// ---------------------------------------------------------------------------------------------
// Runs

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Outcome {
    Finished,
    Failed,
    Stopped,
    TimedOut,
}

impl Outcome {
    pub fn label(self) -> &'static str {
        match self {
            Outcome::Finished => "Finished",
            Outcome::Failed => "Failed",
            Outcome::Stopped => "Stopped",
            Outcome::TimedOut => "Timed out",
        }
    }
}

/// Something that is running a script, whatever runs it.
pub trait Job: Send + Sync {
    fn state(&self) -> State;
    fn stop(&self);
    fn log(&self, from: usize) -> (Vec<LogLine>, usize);
    fn clear_log(&self);
    /// When it ended (ms since the Unix epoch), how, and a short detail.
    fn ended(&self) -> Option<(u64, Outcome, String)>;
    fn can_pause(&self) -> bool {
        false
    }
    fn set_paused(&self, _paused: bool) {}
    /// Whether a line typed into the console's command bar can be run inside it.
    fn takes_commands(&self) -> bool {
        false
    }
    fn command(&self, _code: String) {}
}

/// The log and end result of a run that is not a Luau session.
pub struct Console {
    start: Instant,
    log: Mutex<Vec<LogLine>>,
    end: Mutex<Option<(u64, Outcome, String)>>,
}

impl Console {
    pub fn new() -> Self {
        Self { start: Instant::now(), log: Mutex::new(Vec::new()), end: Mutex::new(None) }
    }
    pub fn push(&self, level: Level, text: String) {
        let mut log = lock(&self.log);
        log.push(LogLine { time: self.start.elapsed().as_secs_f32(), level, text });
        if log.len() > 5000 {
            let extra = log.len() - 5000;
            log.drain(..extra);
        }
    }
    pub fn log(&self, from: usize) -> (Vec<LogLine>, usize) {
        let log = lock(&self.log);
        (log.get(from.min(log.len())..).unwrap_or_default().to_vec(), log.len())
    }
    pub fn clear(&self) {
        lock(&self.log).clear();
    }
    pub fn finish(&self, outcome: Outcome, detail: String) {
        let mut end = lock(&self.end);
        if end.is_none() {
            *end = Some((unix_ms().max(1), outcome, detail));
        }
    }
    pub fn ended(&self) -> Option<(u64, Outcome, String)> {
        lock(&self.end).clone()
    }
}

/// A Luau session: standalone, or the Roblox simulation.
struct LuauJob {
    handle: emulation::Handle,
    simulation: bool,
    stopped: AtomicBool,
}

impl Job for LuauJob {
    fn state(&self) -> State {
        self.handle.state()
    }
    fn stop(&self) {
        self.stopped.store(true, Ordering::Relaxed);
        self.handle.stop();
    }
    fn log(&self, from: usize) -> (Vec<LogLine>, usize) {
        self.handle.log(from)
    }
    fn clear_log(&self) {
        self.handle.clear_log();
    }
    fn ended(&self) -> Option<(u64, Outcome, String)> {
        let at = self.handle.ended()?;
        let errors = self.handle.errors();
        let plural = if errors == 1 { "" } else { "s" };
        Some(if self.stopped.load(Ordering::Relaxed) {
            (at, Outcome::Stopped, if errors > 0 { format!("{errors} error{plural}") } else { String::new() })
        } else if self.handle.timed_out() && !self.simulation {
            (at, Outcome::TimedOut, "a task ran too long without yielding".into())
        } else if errors > 0 {
            (at, Outcome::Failed, format!("{errors} error{plural}"))
        } else if self.simulation {
            // The world only ends by being stopped or replaced by a newer run.
            (at, Outcome::Stopped, String::new())
        } else {
            (at, Outcome::Finished, String::new())
        })
    }
    fn can_pause(&self) -> bool {
        true
    }
    fn set_paused(&self, paused: bool) {
        self.handle.set_paused(paused);
    }
    fn takes_commands(&self) -> bool {
        true
    }
    fn command(&self, code: String) {
        self.handle.command(code);
    }
}

pub struct Run {
    pub id: u64,
    /// The script's name, or "Roblox simulation" for the world and its scripts.
    pub title: String,
    pub language: String,
    pub target: Target,
    pub started_ms: u64,
    started: Instant,
    pub job: Arc<dyn Job>,
    /// What was run, for Restart.
    pub script: ExecScript,
    recorded: AtomicBool,
    scratch: Option<PathBuf>,
}

impl Run {
    pub fn running(&self) -> bool {
        self.job.ended().is_none()
    }
    /// Seconds it has run, or ran.
    pub fn seconds(&self) -> f32 {
        match self.job.ended() {
            Some((at, ..)) => at.saturating_sub(self.started_ms) as f32 / 1000.0,
            None => self.started.elapsed().as_secs_f32(),
        }
    }
}

static RUNS: Mutex<Vec<Arc<Run>>> = Mutex::new(Vec::new());
static NEXT_ID: AtomicU64 = AtomicU64::new(1);

/// Why a script was not started.
#[derive(Clone, PartialEq, Debug)]
pub enum Refusal {
    /// The user has to allow this first. `ask` says what they would be allowing.
    Permission { id: String, ask: String },
    /// It cannot run on that target, and why.
    Compatibility(String),
    Failed(String),
}

impl Refusal {
    pub fn text(&self) -> &str {
        match self {
            Refusal::Permission { ask, .. } => ask,
            Refusal::Compatibility(t) | Refusal::Failed(t) => t,
        }
    }
}

/// The permission this script needs before it can run, if any, and what granting it means.
pub fn permission_for(script: &ExecScript) -> Option<(String, String)> {
    let lang = language(&script.language)?;
    if script.target == STANDALONE && lang.id != LUAU {
        return Some((
            format!("run:{}", lang.id),
            format!("{} scripts run as real programs with your Windows account's access: they can read and change your files, use the network and start other programs. Padloom limits their memory and can stop them, but does not sandbox them. Only run code you trust.", lang.name),
        ));
    }
    let a = adapters::adapter(&script.target)?;
    match a.kind.as_str() {
        "rcon" => Some((format!("connect:{}", a.id), format!("Padloom will connect to the {} server you enter and run each command in this script on it, with the rights of its remote console.", a.game))),
        "roblox-cloud" => Some((format!("connect:{}", a.id), "Padloom will send this script and your API key to Roblox (apis.roblox.com), which runs it on a Roblox server inside the place you enter. It can change that place's data.".to_string())),
        _ => None,
    }
}

fn safe_file_name(name: &str) -> String {
    let cleaned: String = name.chars().map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c } else { '_' }).take(40).collect();
    if cleaned.trim_matches('_').is_empty() { "script".into() } else { cleaned }
}

/// Starts a script. `all` is every saved script: the Roblox simulation runs all of its scripts
/// together in one world.
pub fn execute(script: &ExecScript, all: &[ExecScript], settings: &Settings) -> Result<Arc<Run>, Refusal> {
    let lang = language(&script.language).ok_or_else(|| Refusal::Compatibility(format!("The language \"{}\" is not installed in Padloom.", script.language)))?;
    let target = target(&lang.id, &script.target).ok_or_else(|| Refusal::Compatibility(format!("{} scripts cannot run on the target \"{}\". Pick a target from the list.", lang.name, script.target)))?;
    if let Some((id, ask)) = permission_for(script) {
        if !settings.allows(&id) {
            return Err(Refusal::Permission { id, ask });
        }
    }
    let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
    let mut title = script.name.clone();
    let mut scratch = None;
    let job: Arc<dyn Job> = if target.id == SIMULATION {
        emulation::allow_input(settings.allows(PERMIT_INPUT));
        let scripts: Vec<EmuScript> = all
            .iter()
            .filter(|s| s.language == LUAU && s.target == SIMULATION && (s.enabled || s.name == script.name))
            .map(|s| EmuScript { name: s.name.clone(), kind: s.kind, code: s.code.clone(), enabled: true })
            .collect();
        title = "Roblox simulation".into();
        // One world at a time: starting it again replaces the one that is running.
        for old in active().iter().filter(|r| r.target.id == SIMULATION) {
            old.job.stop();
        }
        Arc::new(LuauJob { handle: emulation::start_with(&scripts, settings.luau_limits()), simulation: true, stopped: AtomicBool::new(false) })
    } else {
        // Running a script that is already running restarts it.
        for old in active().iter().filter(|r| r.title == script.name && r.target.id == target.id && r.language == lang.id) {
            old.job.stop();
        }
        if target.id == STANDALONE && lang.id == LUAU {
            Arc::new(LuauJob { handle: emulation::start_standalone(&script.name, &script.code, settings.luau_limits()), simulation: false, stopped: AtomicBool::new(false) })
        } else if target.id == STANDALONE {
            let (exe, args) = match runtime_now(&lang.id) {
                Runtime::Found { exe, args, .. } => (exe, args),
                _ => {
                    let tried: Vec<&str> = lang.commands.iter().filter_map(|c| c.run.first().map(String::as_str)).collect();
                    return Err(Refusal::Compatibility(format!("{} is not installed on this PC, so Padloom cannot run this script. It looked for: {}. Install it, then press Look again in Settings.", lang.name, tried.join(", "))));
                }
            };
            let dir = std::env::temp_dir().join("padloom-execution").join(format!("{}-{id}", std::process::id()));
            std::fs::create_dir_all(&dir).map_err(|e| Refusal::Failed(format!("Could not make a folder for the run: {e}")))?;
            let ext = lang.extensions.first().map(String::as_str).unwrap_or("txt");
            let file = dir.join(format!("{}.{ext}", safe_file_name(&script.name)));
            std::fs::write(&file, &script.code).map_err(|e| Refusal::Failed(format!("Could not write the script file: {e}")))?;
            let file_text = file.to_string_lossy().into_owned();
            let mut full: Vec<String> = args.iter().map(|a| a.replace("{file}", &file_text)).collect();
            if !args.iter().any(|a| a.contains("{file}")) {
                full.push(file_text);
            }
            let env: Vec<(String, String)> = lang.env.iter().map(|(k, v)| (k.clone(), v.clone())).collect();
            let limits = process::ProcLimits { memory_mb: settings.memory_mb, time_s: settings.time_limit_s };
            scratch = Some(dir.clone());
            match process::spawn(&exe, &full, &dir, &env, limits) {
                Ok(p) => p,
                Err(e) => {
                    std::fs::remove_dir_all(&dir).ok();
                    return Err(Refusal::Failed(e));
                }
            }
        } else {
            let adapter = adapters::adapter(&target.id).ok_or_else(|| Refusal::Compatibility(format!("The game adapter \"{}\" is not installed.", target.id)))?;
            adapters::start(adapter, script, settings)?
        }
    };
    let run = Arc::new(Run { id, title, language: lang.id.clone(), target, started_ms: unix_ms(), started: Instant::now(), job, script: script.clone(), recorded: AtomicBool::new(false), scratch });
    let mut runs = lock(&RUNS);
    runs.push(run.clone());
    // Keep the list short: the oldest finished runs go first (their history entry stays).
    while runs.len() > 24 {
        match runs.iter().position(|r| r.recorded.load(Ordering::Relaxed)) {
            Some(i) => {
                runs.remove(i);
            }
            None => break,
        }
    }
    Ok(run)
}

/// Every run still listed, oldest first: the running ones and the recently finished.
pub fn runs() -> Vec<Arc<Run>> {
    lock(&RUNS).clone()
}

pub fn active() -> Vec<Arc<Run>> {
    lock(&RUNS).iter().filter(|r| r.running()).cloned().collect()
}

pub fn run(id: u64) -> Option<Arc<Run>> {
    lock(&RUNS).iter().find(|r| r.id == id).cloned()
}

/// The newest run of this script (or of the simulation, for a simulation script).
pub fn run_of(script: &ExecScript) -> Option<Arc<Run>> {
    let runs = lock(&RUNS);
    runs.iter().rev().find(|r| if script.target == SIMULATION && script.language == LUAU { r.target.id == SIMULATION } else { r.title == script.name && r.target.id == script.target && r.language == script.language }).cloned()
}

pub fn stop_all() {
    for r in active() {
        r.job.stop();
    }
}

/// Removes finished runs from the list.
pub fn forget_finished() {
    tick();
    lock(&RUNS).retain(|r| r.running());
}

// ---------------------------------------------------------------------------------------------
// History

#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
pub struct Past {
    pub script: String,
    pub language: String,
    pub target: String,
    pub class: String,
    pub started_ms: u64,
    pub seconds: f32,
    pub outcome: String,
    pub detail: String,
}

static HISTORY: Mutex<Option<Vec<Past>>> = Mutex::new(None);

fn history_path() -> PathBuf {
    crate::storage::root().join("execution-history.json")
}

fn with_history<R>(f: impl FnOnce(&mut Vec<Past>) -> R) -> R {
    let mut guard = lock(&HISTORY);
    let list = guard.get_or_insert_with(|| if cfg!(test) { Vec::new() } else { std::fs::read(history_path()).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default() });
    f(list)
}

fn persist_history(list: &[Past]) {
    if cfg!(test) {
        return;
    }
    if let Ok(data) = serde_json::to_vec(list) {
        crate::storage::write_atomic(&history_path(), &data).ok();
    }
}

/// Past runs, newest first.
pub fn history() -> Vec<Past> {
    with_history(|h| h.iter().rev().cloned().collect())
}

pub fn clear_history() {
    with_history(|h| {
        h.clear();
        persist_history(h);
    });
}

/// Notes every run that has ended since the last call in the history, and tidies up after it.
/// The page calls this as it draws; `execute` and the listing functions don't need it.
pub fn tick() {
    let ended: Vec<Arc<Run>> = lock(&RUNS).iter().filter(|r| !r.recorded.load(Ordering::Relaxed) && r.job.ended().is_some()).cloned().collect();
    for r in ended {
        if r.recorded.swap(true, Ordering::SeqCst) {
            continue;
        }
        let Some((at, outcome, detail)) = r.job.ended() else { continue };
        if let Some(dir) = &r.scratch {
            std::fs::remove_dir_all(dir).ok();
        }
        let past = Past {
            script: r.title.clone(),
            language: language(&r.language).map_or(r.language.clone(), |l| l.name.clone()),
            target: r.target.name.clone(),
            class: r.target.class.label().into(),
            started_ms: r.started_ms,
            seconds: at.saturating_sub(r.started_ms) as f32 / 1000.0,
            outcome: outcome.label().into(),
            detail,
        };
        with_history(|h| {
            h.push(past);
            if h.len() > 200 {
                let extra = h.len() - 200;
                h.drain(..extra);
            }
            persist_history(h);
        });
    }
}

// ---------------------------------------------------------------------------------------------
// Diagnostics

/// A problem found in a run's output, with the line of the script it points at when one is named.
#[derive(Clone, PartialEq, Debug)]
pub struct Diagnostic {
    pub line: Option<usize>,
    pub text: String,
}

/// The line number an error message names, in any of the forms the supported runtimes use:
/// `Name:12: message` (Luau, Lua), `line 12` (Python), `file.js:12` (Node), `ps1:12` and
/// `At line:12` (PowerShell).
pub fn line_in(message: &str) -> Option<usize> {
    let lower = message.to_ascii_lowercase();
    let number_at = |from: usize| -> Option<usize> {
        let digits: String = message[from..].chars().take_while(|c| c.is_ascii_digit()).collect();
        digits.parse().ok().filter(|n| *n > 0 && *n < 1_000_000)
    };
    for marker in ["line ", "line:"] {
        if let Some(i) = lower.find(marker) {
            if let Some(n) = number_at(i + marker.len()) {
                return Some(n);
            }
        }
    }
    // "something:12" followed by ':' or the end of the text or a space.
    let bytes = message.as_bytes();
    let mut i = 0;
    while let Some(off) = message[i..].find(':') {
        let at = i + off + 1;
        if at > 1 && !bytes[at - 2].is_ascii_whitespace() {
            if let Some(n) = number_at(at) {
                let end = at + n.to_string().len();
                // A time ("12:30:05") is not a line number: the word before the colon is a number.
                let word_start = message[..at - 1].rfind(|c: char| c.is_whitespace()).map_or(0, |p| p + 1);
                let word = &message[word_start..at - 1];
                let before_is_number = !word.is_empty() && word.chars().all(|c| c.is_ascii_digit());
                if !before_is_number && (end >= bytes.len() || matches!(bytes[end], b':' | b' ' | b')' | b'\r' | b'\n')) {
                    return Some(n);
                }
            }
        }
        i = at;
    }
    None
}

/// The errors in a log, oldest first, each with the script line it names. A program's error
/// output arrives a line at a time, so lines that came together are read as one error. `file` is
/// the name of the script's file, to tell its lines from those of the interpreter's own code.
pub fn diagnostics(log: &[LogLine], file: &str) -> Vec<Diagnostic> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < log.len() {
        if log[i].level != Level::Error {
            i += 1;
            continue;
        }
        let mut j = i + 1;
        while j < log.len() && log[j].level == Level::Error && log[j].time - log[j - 1].time < 0.25 && !log[i].text.contains('\n') && !log[j].text.contains('\n') {
            j += 1;
        }
        if j == i + 1 {
            // One message, perhaps with a stack trace under it: the first line is the error and
            // the first line number named is where it happened.
            let text = log[i].text.lines().next().unwrap_or("").to_string();
            out.push(Diagnostic { line: log[i].text.lines().find_map(line_in), text });
        } else {
            let lines: Vec<&str> = log[i..j].iter().map(|l| l.text.as_str()).collect();
            let flush_left = |l: &&&str| !l.trim().is_empty() && !l.starts_with([' ', '\t']);
            // The message is the line that names the error; failing that, the last one that is
            // not indented.
            let text = lines.iter().filter(flush_left).find(|l| l.contains("Error:") || l.contains("Exception:")).or(lines.iter().rev().find(flush_left)).or(lines.last()).unwrap_or(&"").to_string();
            // Frames in the script itself. Python lists the innermost last, the others first.
            let mine: Vec<usize> = lines.iter().filter(|l| !file.is_empty() && l.contains(file)).filter_map(|l| line_in(l)).collect();
            let line = if lines.iter().any(|l| l.contains("most recent call last")) { mine.last().copied() } else { mine.first().copied() };
            out.push(Diagnostic { line: line.or_else(|| lines.iter().find_map(|l| line_in(l))), text });
        }
        i = j;
    }
    out
}

impl Run {
    /// The name of the file a standalone program's script was written to, as its errors show it.
    pub fn file_name(&self) -> String {
        let ext = language(&self.language).and_then(|l| l.extensions.first().cloned()).unwrap_or_default();
        format!("{}.{ext}", safe_file_name(&self.title))
    }
    pub fn diagnostics(&self) -> Vec<Diagnostic> {
        diagnostics(&self.job.log(0).0, &self.file_name())
    }
}
