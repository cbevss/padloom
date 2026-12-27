//! Rainbow Six Siege stats, from stats.cc.
//!
//! Padloom never holds the stats.cc key. It asks padloom.app, which holds the key, asks
//! stats.cc, and passes the answer back (worker/index.js). Answers are kept here for a few
//! minutes too, so moving between the tracker's tabs asks nothing twice. Everything is
//! finished matches and season totals: stats.cc has nothing about a match in progress.

use crate::model::Player;
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const RELAY: &str = "https://padloom.app/api/r6";
/// Where a player's page is on stats.cc, for the credit's link.
pub const SITE: &str = "https://stats.cc";

/// How long an answer is shown before it is asked for again: as the settings of the Siege section
/// have it, for leaderboards and for everything else.
fn fresh(path: &str) -> Duration {
    fresh_by(&crate::siege::now().speed, path)
}

fn fresh_by(speed: &crate::siege::cfg::Speed, path: &str) -> Duration {
    Duration::from_secs_f32(60.0 * if path.starts_with("/leaderboard/") { speed.boards_min } else { speed.stats_min })
}

/// The game's own names and lists change only when the game gets new content.
const FRESH_CONFIG: Duration = Duration::from_secs(6 * 3600);
/// A problem is tried again sooner, but not at once: a look-up that fails mustn't be repeated every frame.
const FRESH_PROBLEM: Duration = Duration::from_secs(20);
/// With an older answer still on the page there is less of a hurry.
const FRESH_AGED: Duration = Duration::from_secs(60);
/// The most answers kept at once. The one asked for longest ago goes first.
const MOST_KEPT: usize = 400;

/// What is known about one question.
#[derive(Clone)]
pub enum Answer {
    Loading,
    Ready(Arc<Value>),
    /// Why there is no answer, in words for the page.
    Problem(String),
}

impl Answer {
    pub fn ready(&self) -> Option<&Value> {
        match self {
            Answer::Ready(v) => Some(v),
            _ => None,
        }
    }
}

/// Why there is no answer: said plainly, and whether that is about what was asked for (a player
/// nobody knows) and so replaces an older answer, or only about the moment (no internet).
struct Failure {
    said: String,
    lasting: bool,
}

/// What is kept about one question: the last good answer with when it came, and what went wrong
/// the last time it was asked.
struct Kept {
    asked: Instant,
    /// To be asked again at the next look, whatever its age.
    due: bool,
    good: Option<(Instant, Arc<Value>)>,
    problem: Option<String>,
}

impl Kept {
    /// How long this stands before it is asked for again.
    fn stands(&self, path: &str) -> Duration {
        match (&self.good, &self.problem) {
            (None, _) => FRESH_PROBLEM,
            (Some(_), Some(_)) => FRESH_AGED,
            // How many stand in each rank is worked out anew only now and then.
            _ if path == "/config" || path.starts_with("/distribution/") => FRESH_CONFIG,
            _ if path.starts_with("/match/") => Duration::from_secs(24 * 3600),
            _ => fresh(path),
        }
    }

    fn answer(&self) -> Option<Answer> {
        self.good.as_ref().map(|(_, v)| Answer::Ready(v.clone())).or_else(|| self.problem.clone().map(Answer::Problem))
    }
}

#[derive(Default)]
struct State {
    kept: HashMap<String, Kept>,
    asking: HashSet<String>,
}

impl State {
    /// Takes an answer in. When asking went wrong only for the moment, the answer from before
    /// stays, and what went wrong is kept beside it.
    fn keep(&mut self, path: &str, got: Result<Arc<Value>, Failure>) {
        let was = self.kept.remove(path).and_then(|k| k.good);
        let now = Instant::now();
        let kept = match got {
            Ok(v) => Kept { asked: now, due: false, good: Some((now, v)), problem: None },
            Err(f) => Kept { asked: now, due: false, good: was.filter(|_| !f.lasting), problem: Some(f.said) },
        };
        if self.kept.len() >= MOST_KEPT {
            let oldest = self.kept.iter().filter(|(p, _)| *p != "/config").min_by_key(|(_, k)| k.asked).map(|(p, _)| p.clone());
            oldest.and_then(|p| self.kept.remove(&p));
        }
        self.kept.insert(path.to_string(), kept);
    }
}

static STATE: OnceLock<Mutex<State>> = OnceLock::new();

fn state() -> std::sync::MutexGuard<'static, State> {
    STATE.get_or_init(Default::default).lock().unwrap_or_else(|e| e.into_inner())
}

/// What went wrong, said plainly.
fn problem(status: u16, kind: &str) -> String {
    match (status, kind) {
        (_, "profile_not_allowed") => "Padloom isn't allowed to look that player up on stats.cc.".to_string(),
        (_, "unknown_profile") => "stats.cc doesn't know that player on that platform. A name it hasn't seen can take a few seconds: try again.".to_string(),
        (_, "quota_exceeded") => "Padloom has used up its stats.cc look-ups for now. They come back by themselves.".to_string(),
        (429, _) => "Too many look-ups in a short time. Try again in a minute.".to_string(),
        (404, _) => "stats.cc has nothing for that.".to_string(),
        (503, "incomplete_leaderboard") => "stats.cc is still working this leaderboard out.".to_string(),
        (0, _) => "Couldn't reach padloom.app. Check the internet connection.".to_string(),
        _ => tf!("stats.cc couldn't answer ({status})."),
    }
}

fn failure(status: u16, kind: &str) -> Failure {
    Failure { said: problem(status, kind), lasting: matches!(status, 403 | 404) || matches!(kind, "profile_not_allowed" | "unknown_profile") }
}

/// What asks padloom.app for things, saying which Padloom it is.
pub(crate) fn site_agent() -> Result<ureq::Agent, String> {
    Ok(ureq::AgentBuilder::new()
        .tls_connector(Arc::new(native_tls::TlsConnector::new().map_err(|_| problem(0, ""))?))
        // Addresses of the older kind first: on a PC whose newer kind goes nowhere, trying
        // those first uses up the whole wait before a working one is reached.
        .resolver(|host: &str| {
            use std::net::ToSocketAddrs;
            let mut found: Vec<std::net::SocketAddr> = host.to_socket_addrs()?.collect();
            found.sort_by_key(|a| a.is_ipv6());
            Ok(found)
        })
        .timeout_connect(Duration::from_secs(5))
        .timeout(Duration::from_secs(25))
        .user_agent(concat!("Padloom/", env!("CARGO_PKG_VERSION")))
        .build())
}

/// Whether padloom.app answered the last time it was asked for anything: 0 is not known yet.
static REACH: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);

fn reached(there: bool) {
    let was = REACH.swap(1 + there as u8, std::sync::atomic::Ordering::AcqRel);
    if was != 1 + there as u8 && (was != 0 || !there) {
        crate::siege::notes::reach(there);
    }
}

pub fn reach() -> Option<bool> {
    match REACH.load(std::sync::atomic::Ordering::Acquire) {
        0 => None,
        n => Some(n == 2),
    }
}

fn fetch(path: &str) -> Result<Value, Failure> {
    // Dev aid: PADLOOM_TRACKER_FILES names a folder of saved answers (profile.json, matches.json
    // and so on), read in place of asking, so a page can be drawn without the internet.
    if let Some(dir) = std::env::var_os("PADLOOM_TRACKER_FILES") {
        let file = ["config", "operators", "maps", "matches", "sessions", "summary", "encounters", "leaderboard", "distribution", "search", "lobby"].into_iter().find(|n| path.contains(&format!("/{n}"))).unwrap_or(if path.starts_with("/match/") { "match" } else { "profile" });
        let dir = std::path::Path::new(&dir);
        // One player's own file, where there is one, comes before the one that stands for everybody.
        let own = path.rsplit('/').next().filter(|_| file == "profile").map(|who| dir.join(format!("profile-{who}.json"))).filter(|p| p.is_file());
        return std::fs::read(own.unwrap_or_else(|| dir.join(format!("{file}.json")))).ok().and_then(|b| serde_json::from_slice(&b).ok()).ok_or_else(|| failure(404, ""));
    }
    let agent = site_agent().map_err(|said| Failure { said, lasting: false })?;
    // Dev aid: PADLOOM_TRACKER_RELAY names another relay to ask, such as one on this PC.
    let relay = std::env::var("PADLOOM_TRACKER_RELAY").unwrap_or_else(|_| RELAY.to_string());
    let answer = agent.get(&format!("{relay}{path}")).call();
    reached(!matches!(answer, Err(ureq::Error::Transport(_))));
    match answer {
        Ok(r) => r.into_json::<Value>().map_err(|_| failure(500, "")),
        Err(ureq::Error::Status(status, r)) => {
            let kind = r.into_json::<Value>().ok().and_then(|v| v["kind"].as_str().map(str::to_string)).unwrap_or_default();
            Err(failure(status, &kind))
        }
        Err(e) => {
            if std::env::var_os("PADLOOM_SNAPSHOT_TRACKER").is_some() {
                eprintln!("tracker: {path}: {e}");
            }
            Err(failure(0, ""))
        }
    }
}

/// Where the questions a page asks while it is drawn are noted, so it can be refreshed alone.
fn noted() -> eframe::egui::Id {
    eframe::egui::Id::new("tracker-asked")
}

/// Starts noting what a page asks for.
pub fn begin(ctx: &eframe::egui::Context) {
    ctx.data_mut(|d| d.insert_temp::<Vec<String>>(noted(), Vec::new()));
}

/// What has been asked for since [`begin`].
pub fn asked(ctx: &eframe::egui::Context) -> Vec<String> {
    ctx.data(|d| d.get_temp::<Vec<String>>(noted())).unwrap_or_default()
}

/// The answer to a question of the relay, such as `/profile/pc/Nordwind`. The first call
/// starts asking and says Loading; the window is drawn again when the answer is in.
pub fn get(ctx: &eframe::egui::Context, path: &str) -> Answer {
    ctx.data_mut(|d| {
        let noted = d.get_temp_mut_or_default::<Vec<String>>(noted());
        if !noted.iter().any(|p| p == path) {
            noted.push(path.to_string());
        }
    });
    let mut s = state();
    let again = s.kept.get(path).is_some_and(|k| k.due && k.good.is_some());
    if let Some(answer) = s.kept.get(path).filter(|k| !k.due && k.asked.elapsed() < k.stands(path)).and_then(Kept::answer) {
        return answer;
    }
    // Dev aid: a snapshot is one picture, so it waits for its answers.
    if std::env::var_os("PADLOOM_SNAPSHOT_TRACKER").is_some() {
        s.keep(path, fetch(path).map(Arc::new));
        return s.kept.get(path).and_then(Kept::answer).unwrap_or(Answer::Loading);
    }
    // While a newer answer is fetched, the one already shown stays.
    let shown = s.kept.get(path).and_then(|k| k.good.as_ref().map(|g| g.1.clone()));
    if s.asking.insert(path.to_string()) {
        let (path, ctx) = (path.to_string(), ctx.clone());
        let _ = std::thread::Builder::new().name("padloom-tracker".into()).spawn(move || {
            let got = fetch(&path).map(Arc::new);
            let mut s = state();
            s.asking.remove(&path);
            let there = got.as_ref().ok().cloned();
            s.keep(&path, got);
            drop(s);
            if let Some(got) = there {
                came(&path, &got, again);
            }
            crate::ui::wake(&ctx);
        });
    }
    shown.map_or(Answer::Loading, Answer::Ready)
}

/// The answer to a question of the relay, waited for unless it is already here. Not for the
/// window's own thread.
pub fn ask(path: &str) -> Result<Arc<Value>, String> {
    if let Some(there) = kept(path) {
        return Ok(there);
    }
    let got = fetch(path).map(Arc::new);
    let said = got.as_ref().map(Arc::clone).map_err(|f| f.said.clone());
    state().keep(path, got);
    said
}

/// The same, but what is kept only does while it is fresh.
pub fn ask_again(path: &str) -> Result<Arc<Value>, String> {
    if let Some((at, there)) = state().kept.get(path).filter(|k| !k.due).and_then(|k| k.good.as_ref())
        && at.elapsed() < fresh(path)
    {
        return Ok(there.clone());
    }
    let got = fetch(path).map(Arc::new);
    let said = got.as_ref().map(Arc::clone).map_err(|f| f.said.clone());
    state().keep(path, got);
    if let Ok(got) = &said {
        came(path, got, false);
    }
    said
}

/// Your own profile, for news of your rank: its id, or its name where that isn't known yet.
static ME: Mutex<Option<Player>> = Mutex::new(None);

/// An answer came in. Your own profile may say that your rank has changed; one that was asked
/// for again by hand is there now.
fn came(path: &str, got: &Value, again: bool) {
    use crate::siege::notes;
    let me = ME.lock().unwrap_or_else(|e| e.into_inner()).clone();
    let mine = |p: &Value| me.as_ref().is_some_and(|m| player_of(p).is_some_and(|p| m.is(&p)));
    let own = if path.starts_with("/lobby?") { got.as_array().and_then(|all| all.iter().find(|p| mine(p))) } else { Some(got).filter(|p| path.starts_with("/profile/") && p["username"].is_string()) };
    let Some(p) = own else { return };
    if again && !path.starts_with("/lobby?") {
        notes::tell(notes::About::Fresh, crate::lang::tr("The profile is up to date"), crate::siege::names::on_page(&crate::siege::now(), p["username"].as_str().unwrap_or(""), mine(p)));
    }
    if mine(p) {
        let config = kept("/config");
        let (now, peak) = crate::board::known::ranks(config.as_deref(), p);
        notes::profile(p["id"].as_str().unwrap_or(""), now, peak);
    }
}

/// Where the relay has a player: by their id when it is known, which outlives a change of name.
pub fn path_of(who: &Player) -> String {
    if crate::avatars::is_id(&who.id) {
        return format!("/profile/{}", who.id);
    }
    format!("/profile/{}/{}", who.platform, clean_name(&who.username).replace(' ', "%20"))
}

/// A player as an answer of stats.cc's describes them.
pub fn player_of(profile: &Value) -> Option<Player> {
    let text = |k: &str| profile[k].as_str().unwrap_or("").to_string();
    let found = Player { platform: text("platform"), username: text("username"), id: text("id"), user_id: text("user_id"), level: n(&profile["level"]) as u32 };
    (!found.username.is_empty() && !found.platform.is_empty() && profile["hidden"].as_bool() != Some(true)).then_some(found)
}

/// An answer already here, without asking for it.
pub fn kept(path: &str) -> Option<Arc<Value>> {
    state().kept.get(path).and_then(|k| k.good.as_ref().map(|g| g.1.clone()))
}

/// Has these asked for again at the next look. What is there stays up until the new answer is in.
pub fn renew(paths: &[String]) {
    let mut s = state();
    for path in paths.iter().filter(|p| *p != "/config") {
        if let Some(k) = s.kept.get_mut(path) {
            k.due = true;
        }
    }
}

/// How long after a match it takes stats.cc to have it.
const TOLD_AFTER: Duration = Duration::from_secs(120);

/// A match somebody was in ended at a time: what these say of them is asked for again, once
/// stats.cc knows of it, unless it was asked for since. What a match or a leaderboard was is left.
pub fn renew_after(paths: &[String], ended: Instant) {
    let since = ended + TOLD_AFTER;
    if Instant::now() < since {
        return;
    }
    let mut s = state();
    for path in paths.iter().filter(|p| p.starts_with("/profile/")) {
        if let Some(k) = s.kept.get_mut(path).filter(|k| k.asked < since) {
            k.due = true;
        }
    }
}

/// What a page that was closed asked for, while that is to be kept up to date.
static LEFT: Mutex<Vec<String>> = Mutex::new(Vec::new());

/// The page over the game was closed, or with nothing opened again.
pub fn leave(paths: Vec<String>) {
    *LEFT.lock().unwrap_or_else(|e| e.into_inner()) = paths;
}

/// Asks again for whatever has got old of the page that was left. Called now and then, by
/// something that can wait for the answers.
pub fn keep_up() {
    let paths = LEFT.lock().unwrap_or_else(|e| e.into_inner()).clone();
    for path in paths {
        let old = state().kept.get(&path).is_some_and(|k| k.due || k.asked.elapsed() >= k.stands(&path));
        // Opened again meanwhile, it asks by itself.
        if old && !LEFT.lock().unwrap_or_else(|e| e.into_inner()).is_empty() && state().asking.insert(path.clone()) {
            let got = fetch(&path).map(Arc::new);
            let mut s = state();
            s.asking.remove(&path);
            s.keep(&path, got);
        }
    }
}

/// Has everything that went wrong asked for again at the next look. Says how much there was.
pub fn retry() -> usize {
    state().kept.values_mut().filter(|k| k.problem.is_some()).map(|k| k.due = true).count()
}

/// Of the answers a page shows, the oldest that couldn't be brought up to date: how old it is,
/// and why.
pub fn aged(paths: &[String]) -> Option<(Duration, String)> {
    let s = state();
    paths.iter().filter_map(|p| s.kept.get(p)).filter_map(|k| Some((k.good.as_ref()?.0.elapsed(), k.problem.clone()?))).max_by_key(|a| a.0)
}

/// Puts an answer there as if it had been asked for.
#[cfg(test)]
pub fn pretend(path: &str, answer: Value) {
    state().keep(path, Ok(Arc::new(answer)));
}

/// Forgets what is kept about one player, so the next look asks again.
pub fn forget(who: &Player) {
    let by_name = path_of(&Player { id: String::new(), ..who.clone() }).to_lowercase();
    state().kept.retain(|path, _| (who.id.is_empty() || !path.contains(&who.id)) && path.to_lowercase() != by_name);
}

/// Forgets who was found by which part of a name, when that has changed.
pub fn forget_searches() {
    state().kept.retain(|path, _| !path.starts_with("/search"));
}

/// Whether anything is being asked right now.
pub fn busy() -> bool {
    !state().asking.is_empty()
}

/// How things stand with the answers, for the list of facts on the settings page: no path and no
/// name is in it.
#[derive(Clone, Default, Debug, PartialEq)]
pub struct Sum {
    pub answers: usize,
    pub failed: usize,
    pub asking: usize,
    /// How long ago the last answer came.
    pub last: Option<Duration>,
    /// What went wrong last, if anything that was asked is still without an answer.
    pub problem: Option<String>,
}

pub fn all_kept() -> Sum {
    let s = state();
    let ready = s.kept.values().filter_map(|k| k.good.as_ref()).map(|g| g.0);
    let failed = s.kept.values().filter_map(|k| k.problem.as_ref().map(|why| (k.asked, why)));
    Sum {
        answers: ready.clone().count(),
        failed: failed.clone().count(),
        asking: s.asking.len(),
        last: ready.max().map(|t| t.elapsed()),
        problem: failed.max_by_key(|f| f.0).map(|f| f.1.clone()),
    }
}

/// Forgets every answer: whatever is shown next is looked up anew.
pub fn forget_all() {
    state().kept.clear();
}

/// A name as an address takes it: Siege names are letters, digits, dots, dashes and
/// underscores, and on Xbox single spaces too.
pub fn clean_name(name: &str) -> String {
    let kept: String = name.chars().filter(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_' | ' ')).collect();
    kept.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(32).collect::<String>().trim_end().to_string()
}

// ---- the card after a match ----

/// Whose matches to watch for; none when the card is off or no player is given.
static WATCH: Mutex<Option<Player>> = Mutex::new(None);
static WATCHING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
/// The matches that have had their card, by id: one read from Siege's replay turns up at stats.cc
/// a while later, and is the same match.
static TOLD: Mutex<Vec<String>> = Mutex::new(Vec::new());
/// How often stats.cc is asked for a new match while Siege runs. Each ask counts against
/// Padloom's daily allowance there, so it is no more often than a match can end.
const LOOK_EVERY: Duration = Duration::from_secs(4 * 60);
/// How long after Siege shuts the last match is still waited for.
const LINGER: Duration = Duration::from_secs(8 * 60);

/// Told the setting, every so often: starts the watching the first time it is wanted.
pub fn watch(cfg: &crate::model::TrackerCfg) {
    *ME.lock().unwrap_or_else(|e| e.into_inner()) = cfg.me();
    let wanted = cfg.card && !cfg.username.is_empty();
    let mut w = WATCH.lock().unwrap_or_else(|e| e.into_inner());
    let same = match &*w {
        Some(p) => wanted && p.platform == cfg.platform && p.username == cfg.username && p.id == cfg.id,
        None => !wanted,
    };
    if !same {
        *w = cfg.me().filter(|_| wanted);
    }
    if wanted && !WATCHING.swap(true, std::sync::atomic::Ordering::AcqRel) {
        let _ = std::thread::Builder::new().name("padloom-siege".into()).spawn(follow);
        follow_rounds();
    }
}

/// Starts reading the rounds Siege saves, the first time the card or the strip is wanted.
pub fn follow_rounds() {
    static START: std::sync::Once = std::sync::Once::new();
    START.call_once(|| {
        let _ = std::thread::Builder::new().name("padloom-replays".into()).spawn(follow_replays);
    });
}

/// How long after a round the next one begins, at the least: with operators to ban, and without.
/// Only where nothing says more exactly that the next round is on.
const NEXT_ROUND: [Duration; 2] = [Duration::from_secs(61), Duration::from_secs(38)];
/// The game saves a round this long after it ended.
const SAVED_AFTER: Duration = Duration::from_millis(10_500);
/// How long the last round's damage report is up before the match's card comes as well.
const REPORT_FIRST: Duration = Duration::from_secs(12);

/// How much longer the time between two rounds lasts, that long after the game saved the first.
fn between(round: &crate::replay::Round, ago: Duration) -> Duration {
    let quick = round.kind == 1 || crate::replay::over(round.score, round.rounds);
    NEXT_ROUND[quick as usize].saturating_sub(SAVED_AFTER + ago)
}

/// Whether no round is on, as far as is known.
fn idle() -> bool {
    use crate::siege::show::{Phase, phase};
    matches!(phase(), Phase::Nothing | Phase::Over)
}

fn told(id: &str) -> bool {
    TOLD.lock().unwrap_or_else(|e| e.into_inner()).iter().any(|t| t == id)
}

fn tell(id: &str) {
    TOLD.lock().unwrap_or_else(|e| e.into_inner()).push(id.to_string());
}

/// Watches the replay Siege saves as each round ends, for the damage report and the scoreboard,
/// and for the card after a match's last one: everything on them is worked out here, nothing is
/// asked of stats.cc.
fn follow_replays() {
    // Reading a round is a moment's work, and it is done behind whatever the game is doing.
    unsafe {
        use windows_sys::Win32::System::Threading::{GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_LOWEST};
        SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_LOWEST);
    }
    let mut reader = crate::replay::Reader::default();
    let mut met = false;
    // Until when it is certain that no round is on, going by the last one saved.
    let mut quiet: Option<Instant> = None;
    // When the last round of a match that is over was saved.
    let mut over: Option<std::time::SystemTime> = None;
    loop {
        std::thread::sleep(Duration::from_millis(1000));
        let player = WATCH.lock().unwrap_or_else(|e| e.into_inner()).clone();
        let (report, board) = (crate::fights::wanted(), crate::board::wanted());
        if !crate::hitlog::live() && quiet.is_some_and(|q| q <= Instant::now()) {
            quiet = None;
            // After a match no round follows until another one has begun.
            use crate::siege::show::{Phase, phase, set_phase};
            if phase() != Phase::Over {
                set_phase(Phase::Prep);
            }
        }
        if player.is_none() && !report && !board {
            continue;
        }
        let Some(folder) = crate::replay::folder(true) else { continue };
        // Where nothing tells of a match as it goes on, a round being taken down says there is one.
        if !crate::hitlog::live() && let Some(began) = Some(()).filter(|_| idle()).and_then(|_| crate::replay::recording(&folder)) {
            if over.take_if(|o| *o < began).is_some() {
                crate::fights::new_match("");
                crate::board::another();
                crate::siege::show::new_match();
            }
            if over.is_none() {
                quiet = None;
                crate::siege::show::set_phase(crate::siege::show::Phase::Prep);
            }
        }
        // With no name given, it is whoever plays on this PC.
        let who = player.clone().unwrap_or_default();
        let ended = player.and_then(|p| reader.look(&folder, &p, told));
        if board && !met {
            // Who you have played with, from the matches still there.
            met = true;
            crate::board::known::remember_all(crate::replay::line_ups(&folder));
        }
        let last = if report || board { reader.just_played(&folder, &who) } else { None };
        if let Some((round, ago)) = &last {
            // Again and again: only a round there was nothing of yet changes anything.
            crate::board::round(round.past.clone(), Some(SAVED_AFTER + *ago));
            if crate::replay::over(round.score, round.rounds) {
                over = std::time::SystemTime::now().checked_sub(*ago);
            }
            let left = between(round, *ago);
            if left.is_zero() {
                crate::fights::keep(round.damage.clone());
            } else {
                if !crate::hitlog::live() && quiet.is_none() {
                    use crate::siege::show::{Phase, set_phase};
                    set_phase(if crate::replay::over(round.score, round.rounds) { Phase::Over } else { Phase::Between });
                    quiet = Some(Instant::now() + left);
                }
                crate::fights::put(round.damage.clone());
            }
            if let Some(before) = reader.earlier(&folder) {
                crate::board::round(before.past, None);
                crate::fights::keep(before.damage);
            }
        }
        if let Some(m) = ended {
            tell(&m.id);
            // The last round's damage first, then how the match went.
            if crate::siege::show::up().report {
                std::thread::sleep(REPORT_FIRST);
            }
            crate::toast::card(played_card(&m, None, &Value::Null), CARD_STAYS);
        }
    }
}

fn follow() {
    let mut config: Option<Value> = None;
    // The player whose profile id is known, and the newest match seen for them.
    let mut known: Option<(Player, String)> = None;
    let mut newest: Option<String> = None;
    let mut played: Option<Instant> = None;
    let mut next = Instant::now();
    loop {
        std::thread::sleep(Duration::from_secs(5));
        let Some(who) = WATCH.lock().unwrap_or_else(|e| e.into_inner()).clone() else {
            (known, newest, played) = (None, None, None);
            continue;
        };
        if crate::platform::running_game().is_some_and(|g| g.to_lowercase().contains("rainbow six")) {
            played = Some(Instant::now());
        }
        // Nothing is asked unless Siege is running, or shut a moment ago.
        if !played.is_some_and(|t| t.elapsed() < LINGER) {
            (newest, played, next) = (None, None, Instant::now());
            continue;
        }
        if Instant::now() < next {
            continue;
        }
        next = Instant::now() + LOOK_EVERY;
        if known.as_ref().map(|k| &k.0) != Some(&who) {
            // The same player, only better known now: the newest match seen still stands.
            if !known.as_ref().is_some_and(|k| k.0.is(&who)) {
                newest = None;
            }
            known = if crate::avatars::is_id(&who.id) { Some((who.clone(), who.id.clone())) } else { fetch(&path_of(&who)).ok().and_then(|p| p["id"].as_str().map(|id| (who.clone(), id.to_string()))) };
        }
        let Some((_, id)) = &known else { continue };
        let Ok(list) = fetch(&format!("/profile/{id}/matches?limit=20")) else { continue };
        let Some(latest) = list[0]["id"].as_str() else { continue };
        // The first look only notes where things stand; a match that is new after it gets the card.
        if newest.as_deref().is_some_and(|seen| seen != latest) {
            if config.is_none() {
                config = fetch("/config").ok();
            }
            if told(latest) {
                // Its card was shown when it ended; only what the match did to the rank is new.
                if let Some(card) = rank_card(config.as_ref(), &list[0]) {
                    crate::toast::card(card, CARD_STAYS);
                }
            } else {
                tell(latest);
                show_card(config.as_ref(), &list[0]);
            }
            forget(&Player { id: id.clone(), ..who });
        }
        newest = Some(latest.to_string());
    }
}

/// A whole number with its thousands apart.
pub fn count(v: f64) -> String {
    let digits = format!("{:.0}", v.abs());
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(c);
    }
    if v < 0.0 { format!("-{out}") } else { out }
}

// The colours of the card, the Tracker tab's own.
pub const TEXT: [u8; 3] = [0xEE, 0xF2, 0xF8];
pub const MUTED: [u8; 3] = [0x98, 0xA5, 0xBA];
pub const GOOD: [u8; 3] = [0x35, 0xD6, 0x9B];
pub const BAD: [u8; 3] = [0xFF, 0x5E, 0x6E];
pub const GOLD: [u8; 3] = [0xFF, 0xC4, 0x4D];
pub const BLUE: [u8; 3] = [0x3D, 0xB4, 0xFF];

/// The top of a card, for one match of a player's list.
fn card_head(config: Option<&Value>, m: &Value) -> crate::toast::Card {
    let me = &m["player_summary"];
    let outcome = me["outcome"].as_str().unwrap_or("");
    let team = (me["team"].as_u64().unwrap_or(0) as usize).min(1);
    let mut card = crate::toast::Card {
        accent: outcome_colour(outcome),
        outcome: name(config, "profile_match_outcomes", outcome).to_uppercase(),
        score: format!("{} \u{2013} {}", n(&m["scores"][team]), n(&m["scores"][1 - team])),
        map: name(config, "maps", m["map"].as_str().unwrap_or("")),
        playlist: name(config, "playlists", m["playlist"].as_str().unwrap_or("")),
        ..Default::default()
    };
    put_rank(&mut card, config, m);
    card
}

pub fn outcome_colour(outcome: &str) -> [u8; 3] {
    match outcome {
        "win" => GOOD,
        "loss" => BAD,
        _ => MUTED,
    }
}

/// What stats.cc says the match did to the player's rank, and the credit that goes with it.
fn put_rank(card: &mut crate::toast::Card, config: Option<&Value>, m: &Value) {
    card.credit = tf!("Powered by stats.cc");
    let hide = &crate::siege::now().hide;
    if hide.streamer && hide.ranks {
        return;
    }
    card.art = card_art(m);
    if let Some(s) = ["ranked_session", "ranked_solo_session", "legend_session"].iter().map(|k| &m[*k]).find(|s| s.is_object()) {
        let rank = s["rank"].as_str().unwrap_or("");
        let (delta, points) = (n(&s["rank_points_delta"]), n(&s["rank_points"]));
        card.rank = name(config, "ranks", rank);
        card.rank_colour = rank_colour(config, rank).unwrap_or(TEXT);
        card.points = format!("{} RP", count(points));
        // A season's first ranked match "gives" every point the player is placed with: no gain.
        if delta != points || points == 0.0 {
            card.change = format!("{} RP", if delta > 0.0 { format!("+{}", count(delta)) } else { count(delta) });
            card.change_colour = if delta >= 0.0 { GOOD } else { BAD };
        }
    }
}

/// A match whose card was already shown, once its rank points are known: they alone, under the
/// result they came from. None for a match that isn't ranked.
pub fn rank_card(config: Option<&Value>, m: &Value) -> Option<crate::toast::Card> {
    Some(card_head(config, m)).filter(|c| !c.rank.is_empty())
}

/// The card for a match read from Siege's own replays. The rank is only on it when stats.cc
/// has already said what it did (`listed`, the same match in the player's list).
pub fn played_card(m: &crate::replay::Match, config: Option<&Value>, listed: &Value) -> crate::toast::Card {
    use crate::lang::tr;
    let outcome = match m.score[0].cmp(&m.score[1]) {
        std::cmp::Ordering::Greater => "win",
        std::cmp::Ordering::Less => "loss",
        std::cmp::Ordering::Equal => "draw",
    };
    let mut card = crate::toast::Card {
        accent: outcome_colour(outcome),
        outcome: name(config, "profile_match_outcomes", outcome).to_uppercase(),
        score: format!("{} \u{2013} {}", m.score[0], m.score[1]),
        map: crate::replay::map_name(m.map).to_string(),
        playlist: crate::replay::kind_name(m.kind).to_string(),
        ..Default::default()
    };
    if listed["id"].as_str() == Some(m.id.as_str()) {
        put_rank(&mut card, config, listed);
    }
    let kd = ratio(m.kills as f64, m.deaths as f64);
    let figure = |label: &str, value: String, colour: [u8; 3]| (tr(label).to_string(), value, colour);
    card.figures = vec![
        figure("Kills", m.kills.to_string(), TEXT),
        figure("Deaths", m.deaths.to_string(), TEXT),
        figure("Assists", m.assists.to_string(), TEXT),
        figure("K/D", format!("{kd:.2}"), kd_colour(kd)),
        figure("Score", count(m.points as f64), TEXT),
        figure("Headshots", format!("{:.0}%", share(m.headshots as f64, m.seen_kills as f64)), TEXT),
        figure("First kills", m.first_kills.to_string(), TEXT),
        figure("Rounds won", format!("{} / {}", m.score[0], m.score[0] + m.score[1]), TEXT),
        figure("Survived", format!("{} / {}", m.survived, m.seen), TEXT),
        figure("Clutches", m.clutches.to_string(), if m.clutches > 0 { GOLD } else { TEXT }),
    ];
    let best = match m.best_round {
        0..=2 => None,
        3 => Some(("3K", BLUE)),
        4 => Some(("4K", GOLD)),
        _ => Some((tr("Ace"), GOLD)),
    };
    card.tags.extend(best.map(|(tag, colour)| (tag.to_string(), colour)));
    if m.clutches > 0 {
        card.tags.push((tr("Clutch").to_string(), GOOD));
    }
    card
}

pub fn kd_colour(kd: f64) -> [u8; 3] {
    if kd >= 1.2 { GOOD } else if kd >= 0.8 { TEXT } else { BAD }
}

/// The card for one match of a player's list.
pub fn card_of(config: Option<&Value>, m: &Value) -> crate::toast::Card {
    use crate::lang::tr;
    let g = |k: &str| n(&m["player_summary"][k]);
    let mut card = card_head(config, m);
    let kd = ratio(g("kills"), g("deaths"));
    let clutches: f64 = (1..=5).map(|i| g(&format!("clutch_1v{i}_wins"))).sum();
    let figure = |label: &str, value: String, colour: [u8; 3]| (tr(label).to_string(), value, colour);
    card.figures = vec![
        figure("Kills", count(g("kills")), TEXT),
        figure("Deaths", count(g("deaths")), TEXT),
        figure("Assists", count(g("assists")), TEXT),
        figure("K/D", format!("{kd:.2}"), kd_colour(kd)),
        figure("Headshots", format!("{:.0}%", share(g("headshots"), g("kills"))), TEXT),
        figure("First kills", count(g("opening_kills")), TEXT),
        figure("Rounds won", format!("{} / {}", count(g("round_wins")), count(g("rounds"))), TEXT),
        figure("Survived", format!("{} / {}", count(g("round_survivals")), count(g("rounds"))), TEXT),
        figure("Trades", count(g("trades")), TEXT),
        figure("Clutches", count(clutches), if clutches > 0.0 { GOLD } else { TEXT }),
    ];
    for (key, tag, colour) in [("kills_5k", tr("Ace"), GOLD), ("kills_4k", "4K", GOLD), ("kills_3k", "3K", BLUE)] {
        if g(key) > 0.0 {
            card.tags.push((tag.to_string(), colour));
        }
    }
    if clutches > 0.0 {
        card.tags.push((tr("Clutch").to_string(), GOOD));
    }
    card
}

/// The picture of the rank a match left the player at, for its card.
pub fn card_art(m: &Value) -> Option<crate::toast::Art> {
    let rank = ["ranked_session", "ranked_solo_session", "legend_session"].iter().find_map(|k| m[*k]["rank"].as_str())?;
    crate::toast::Art::of(crate::ranks::art(crate::ranks::icon_for_slug(rank)?)?)
}

/// How long a card stays on screen.
const CARD_STAYS: Duration = Duration::from_secs(12);

/// Puts the card for a match on screen.
pub fn show_card(config: Option<&Value>, m: &Value) {
    crate::toast::card(card_of(config, m), CARD_STAYS);
}

/// Shows the card of the last match played: from Siege's replays when they have it, with its
/// rank points if stats.cc has listed it, or else the newest one stats.cc has (`listed`).
pub fn show_last(who: Player, config: Option<Arc<Value>>, listed: Option<Arc<Value>>) {
    let _ = std::thread::Builder::new().name("padloom-last-match".into()).spawn(move || {
        let config = config.as_deref();
        let listed = listed.as_deref().map(|l| &l[0]).filter(|m| m.is_object());
        let read = crate::replay::folder(false).and_then(|f| crate::replay::Reader::default().newest(&f, &who));
        // A match stats.cc has that ended well after the last replay was played without one.
        let since = |m: &Value| std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).ok().zip(seconds_of(m["ended_at"].as_str().unwrap_or(""))).map(|(now, ended)| now.as_secs() as i64 - ended);
        match (read, listed) {
            (Some((m, ago)), l) if l.is_none_or(|l| l["id"].as_str() == Some(m.id.as_str()) || since(l).is_none_or(|s| s + 600 > ago.as_secs() as i64)) => crate::toast::card(played_card(&m, config, l.unwrap_or(&Value::Null)), CARD_STAYS),
            (_, Some(l)) => show_card(config, l),
            _ => {}
        }
    });
}

// ---- reading the answers ----

/// The game's own name for a thing: `name(config, "maps", "club-house")` is "Clubhouse".
/// A thing the list doesn't have keeps its short name, tidied.
pub fn name(config: Option<&Value>, list: &str, slug: &str) -> String {
    config.and_then(|c| c[list][slug]["display"].as_str()).map(str::to_string).unwrap_or_else(|| tidy(slug))
}

/// "v7-gold-iv" as "Gold IV", for when the game's list isn't in yet.
fn tidy(slug: &str) -> String {
    slug.split('-')
        .filter(|w| !(w.len() == 2 && w.starts_with('v') && w[1..].chars().all(|c| c.is_ascii_digit())))
        .map(|w| if w.chars().all(|c| matches!(c, 'i' | 'v' | 'x')) { w.to_uppercase() } else { w[..1].to_uppercase() + &w[1..] })
        .collect::<Vec<_>>()
        .join(" ")
}

/// A colour the game's lists give, such as a rank tier's.
pub fn colour(config: Option<&Value>, list: &str, slug: &str) -> Option<[u8; 3]> {
    let hex = config?[list][slug]["color"].as_str()?.trim_start_matches('#');
    (hex.len() == 6).then(|| [0, 2, 4].map(|i| u8::from_str_radix(&hex[i..i + 2], 16).unwrap_or(128)))
}

/// A rank's colour: its tier's.
pub fn rank_colour(config: Option<&Value>, rank: &str) -> Option<[u8; 3]> {
    let tier = config?["ranks"][rank]["tier"].as_str()?;
    colour(config, "rank_tiers", tier)
}

/// The season being played now: the one the ranked leaderboard is for.
pub fn current_season(config: Option<&Value>) -> Option<String> {
    config?["playlists"]["ranked"]["leaderboard_season"].as_str().map(str::to_string)
}

/// The seasons a player has a ranked record in, newest first.
pub fn seasons_of(config: Option<&Value>, profile: &Value) -> Vec<String> {
    let mut seasons: Vec<String> = profile["season_mode_records"].as_object().map(|m| m.keys().cloned().collect()).unwrap_or_default();
    let started = |s: &String| config.and_then(|c| c["seasons"][s.as_str()]["started_at"].as_str()).map(str::to_string).unwrap_or_default();
    seasons.sort_by_key(|s| std::cmp::Reverse(started(s)));
    seasons
}

/// A number from an answer, 0 when it isn't there.
pub fn n(v: &Value) -> f64 {
    v.as_f64().unwrap_or(0.0)
}

/// One number over another, as a ratio that reads sensibly when the second is nothing.
pub fn ratio(a: f64, b: f64) -> f64 {
    if b > 0.0 { a / b } else { a }
}

/// A share as a percentage, 0 when there is nothing to share.
pub fn share(part: f64, whole: f64) -> f64 {
    if whole > 0.0 { 100.0 * part / whole } else { 0.0 }
}

/// A season's totals over the modes of one playlist, or of them all: matches, wins, losses,
/// abandons, kills, deaths, assists, headshots.
#[derive(Default, Clone, Copy, PartialEq, Debug)]
pub struct Totals {
    pub matches: f64,
    pub wins: f64,
    pub losses: f64,
    pub abandons: f64,
    pub kills: f64,
    pub deaths: f64,
    pub assists: f64,
    pub headshots: f64,
    /// The kills of which it is known how many were headshots.
    pub aimed: f64,
}

impl Totals {
    /// These and those, together.
    pub fn and(&self, o: &Totals) -> Totals {
        Totals { matches: self.matches + o.matches, wins: self.wins + o.wins, losses: self.losses + o.losses, abandons: self.abandons + o.abandons, kills: self.kills + o.kills, deaths: self.deaths + o.deaths, assists: self.assists + o.assists, headshots: self.headshots + o.headshots, aimed: self.aimed + o.aimed }
    }
    pub fn win_rate(&self) -> f64 {
        share(self.wins, self.matches)
    }
    pub fn kd(&self) -> f64 {
        ratio(self.kills, self.deaths)
    }
    pub fn headshot_rate(&self) -> f64 {
        share(self.headshots, self.aimed)
    }
}

pub fn totals(config: Option<&Value>, profile: &Value, season: &str, playlist: Option<&str>) -> Totals {
    let mut t = Totals::default();
    for (mode, rec) in profile["season_mode_records"][season].as_object().into_iter().flatten() {
        if playlist.is_some_and(|p| config.and_then(|c| c["modes"][mode.as_str()]["playlist"].as_str()) != Some(p)) {
            continue;
        }
        t.matches += n(&rec["matches"]);
        t.wins += n(&rec["wins"]);
        t.losses += n(&rec["losses"]);
        t.abandons += n(&rec["abandons"]);
        t.kills += n(&rec["kills"]);
        t.deaths += n(&rec["deaths"]);
        t.assists += n(&rec["assists"]);
        // Of some only the share is known, and of others not even that.
        let kills = n(&rec["kills"]);
        if let Some(heads) = rec["headshots"].as_f64().or_else(|| Some(kills * rec["hs"].as_f64()? / 100.0)) {
            t.headshots += heads;
            t.aimed += kills;
        }
    }
    t
}

// ---- time ----

/// A time as stats.cc writes it ("2026-12-22T02:18:54.558Z"), in seconds since 1970.
pub fn seconds_of(stamp: &str) -> Option<i64> {
    let num = |a: usize, b: usize| stamp.get(a..b)?.parse::<i64>().ok();
    let (y, m, d, h, min, s) = (num(0, 4)?, num(5, 7)?, num(8, 10)?, num(11, 13)?, num(14, 16)?, num(17, 19)?);
    // Days since 1970 of a date, the usual way.
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    Some((era * 146097 + doe - 719468) * 86400 + h * 3600 + min * 60 + s)
}

/// How far this PC's clock is from the time stats.cc writes, in seconds.
pub fn clock_offset() -> i64 {
    use windows::Win32::System::SystemInformation::{GetLocalTime, GetSystemTime};
    let (here, there) = unsafe { (GetLocalTime(), GetSystemTime()) };
    let minutes = |t: &windows::Win32::Foundation::SYSTEMTIME| t.wHour as i64 * 60 + t.wMinute as i64;
    let days = match (here.wDay, there.wDay) {
        (a, b) if a == b => 0,
        // The day after the last of a month is the first.
        (a, b) => if a == b + 1 || (a == 1 && b > 1) { 1 } else { -1 },
    };
    // The two are read a moment apart; no clock differs by odd minutes.
    (days * 1440 + minutes(&here) - minutes(&there) + 7).div_euclid(15) * 15 * 60
}

/// The day a time fell on where this PC is, as 2026-12-23.
pub fn local_day(seconds: i64) -> String {
    crate::health::day_of((seconds + clock_offset()).max(0) as u64)
}

/// The time of day it was where this PC is, as 21:04.
pub fn local_time(seconds: i64) -> String {
    let minutes = (seconds + clock_offset()).max(0) / 60;
    format!("{:02}:{:02}", minutes / 60 % 24, minutes % 60)
}

/// How the chosen language writes days, for Windows.
fn day_locale() -> windows::core::HSTRING {
    windows::core::HSTRING::from(match crate::lang::now().code() { "en" | "" => "en-GB", code => code })
}

/// A day such as 2026-12-23 in the chosen language, by one of Windows's patterns for dates:
/// "MMMM yyyy" is "December 2026".
pub fn date_as(day: &str, pattern: &str) -> String {
    use windows::core::{HSTRING, PCWSTR};
    let part = |a: usize, b: usize| day.get(a..b).and_then(|t| t.parse::<u16>().ok()).unwrap_or(1);
    let date = windows::Win32::Foundation::SYSTEMTIME { wYear: part(0, 4), wMonth: part(5, 7), wDay: part(8, 10), ..Default::default() };
    let mut buffer = [0u16; 80];
    let pattern = HSTRING::from(pattern);
    let long = unsafe { windows::Win32::Globalization::GetDateFormatEx(&day_locale(), windows::Win32::Globalization::ENUM_DATE_FORMATS_FLAGS(0), Some(&date), &pattern, Some(&mut buffer), PCWSTR::null()) };
    String::from_utf16_lossy(&buffer[..(long.max(1) - 1) as usize])
}

/// A day such as 2026-12-23 in full, the way the chosen language writes one with its year.
pub fn long_day(day: &str) -> String {
    use windows::core::PCWSTR;
    let part = |a: usize, b: usize| day.get(a..b).and_then(|t| t.parse::<u16>().ok()).unwrap_or(1);
    let date = windows::Win32::Foundation::SYSTEMTIME { wYear: part(0, 4), wMonth: part(5, 7), wDay: part(8, 10), ..Default::default() };
    let mut buffer = [0u16; 120];
    const DATE_LONGDATE: u32 = 2;
    let long = unsafe { windows::Win32::Globalization::GetDateFormatEx(&day_locale(), windows::Win32::Globalization::ENUM_DATE_FORMATS_FLAGS(DATE_LONGDATE), Some(&date), PCWSTR::null(), Some(&mut buffer), PCWSTR::null()) };
    String::from_utf16_lossy(&buffer[..(long.max(1) - 1) as usize])
}

/// A day such as 2026-12-23 in the chosen language: its weekday, and the day and month.
pub fn day_words(day: &str) -> (String, String) {
    let locale = day_locale();
    let say = |format: &str| date_as(day, format);
    // How the language writes a day of a month: "d MMMM", or the month first, or with its own signs.
    const LOCALE_SMONTHDAY: u32 = 0x78;
    let mut pattern = [0u16; 80];
    let long = unsafe { windows::Win32::Globalization::GetLocaleInfoEx(&locale, LOCALE_SMONTHDAY, Some(&mut pattern)) };
    let pattern = String::from_utf16_lossy(&pattern[..(long.max(1) - 1) as usize]);
    (say("dddd"), say(if pattern.is_empty() { "d MMMM" } else { &pattern }))
}

/// How long ago a time was: "12 min ago", "3 h ago", "5 days ago".
pub fn ago(stamp: &str) -> String {
    let now = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64);
    let Some(then) = seconds_of(stamp) else { return String::new() };
    let past = (now - then).max(0);
    match past {
        0..=89 => "just now".to_string(),
        90..=5399 => tf!("{} min ago", past / 60),
        5400..=172_799 => tf!("{} h ago", past / 3600),
        _ => tf!("{} days ago", past / 86400),
    }
}

/// How long a match took, as "24 min".
pub fn length(started: &str, ended: &str) -> String {
    match (seconds_of(started), seconds_of(ended)) {
        (Some(a), Some(b)) if b > a => tf!("{} min", (b - a + 30) / 60),
        _ => String::new(),
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_match_read_from_its_replay_has_a_card_of_its_own() {
        let m = crate::replay::Match { id: "a1".into(), map: 407193663917, kind: 2, score: [4, 2], kills: 9, deaths: 5, assists: 2, points: 4210, seen: 6, seen_kills: 9, headshots: 3, first_kills: 1, survived: 2, clutches: 1, best_round: 3, ..Default::default() };
        let card = super::played_card(&m, None, &serde_json::Value::Null);
        assert_eq!((card.outcome.as_str(), card.score.as_str(), card.map.as_str(), card.playlist.as_str()), ("WIN", "4 \u{2013} 2", "Club House", "Ranked"));
        let figures: Vec<&str> = card.figures.iter().map(|f| f.1.as_str()).collect();
        assert_eq!(figures, ["9", "5", "2", "1.80", "4,210", "33%", "1", "4 / 6", "2 / 6", "1"]);
        assert_eq!(card.tags.iter().map(|t| t.0.as_str()).collect::<Vec<_>>(), ["3K", "Clutch"]);
        // Nothing on it came from stats.cc, so it says nothing of them, and has no rank yet.
        assert!(card.credit.is_empty() && card.rank.is_empty() && card.points.is_empty() && card.art.is_none());
        // Once they have the match, its rank points are known: added to the card, or told alone.
        let listed = serde_json::json!({"id": "a1", "map": "club-house", "playlist": "ranked", "scores": [2, 4], "ranked_session": {"rank": "v7-gold-iv", "rank_points": 2617, "rank_points_delta": 36}, "player_summary": {"team": 1, "outcome": "win"}});
        let whole = super::played_card(&m, None, &listed);
        assert_eq!((whole.change.as_str(), whole.figures.len(), whole.credit.contains("stats.cc")), ("+36 RP", 10, true));
        assert_eq!(super::played_card(&crate::replay::Match { id: "b2".into(), ..m }, None, &listed).change, "");
        let small = super::rank_card(None, &listed).unwrap();
        assert_eq!((small.score.as_str(), small.rank.as_str(), small.change.as_str(), small.figures.len()), ("4 \u{2013} 2", "Gold IV", "+36 RP", 0));
        assert!(small.credit.contains("stats.cc"));
        // Streamer mode keeps the rank off it, and off the one that would only tell of the rank.
        {
            let _one = crate::siege::ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
            let mut c = crate::siege::cfg::Cfg::default();
            (c.hide.streamer, c.hide.ranks) = (true, true);
            crate::siege::set(&c);
            let hidden = super::played_card(&m, None, &listed);
            assert!(hidden.rank.is_empty() && hidden.points.is_empty() && hidden.change.is_empty() && hidden.art.is_none());
            assert_eq!((hidden.figures.len(), super::rank_card(None, &listed).is_none()), (10, true));
            crate::siege::set(&crate::siege::cfg::Cfg::default());
        }
        // Each of them is drawn, the ones with nothing said of a rank too: up to 2.14.1 that
        // closed Padloom.
        for c in [&card, &whole, &small, &crate::toast::Card::default()] {
            let (w, h, dots) = crate::toast::render_card(c, 1.0);
            assert!(w > 200 && h > 80 && dots.len() == (w * h * 4) as usize);
        }
        assert!(super::rank_card(None, &serde_json::json!({"id": "c3", "player_summary": {"outcome": "loss"}})).is_none());
    }

    #[test]
    fn a_finished_match_becomes_a_card() {
        let m = serde_json::json!({
            "map": "club-house", "playlist": "ranked", "scores": [2, 4],
            "ranked_session": {"rank": "v7-gold-iv", "rank_points": 2617, "rank_points_delta": 36},
            "player_summary": {"team": 1, "outcome": "win", "kills": 9, "deaths": 5, "assists": 2, "headshots": 3, "rounds": 6, "round_survivals": 2, "kills_3k": 1, "trades": 1}
        });
        let card = super::card_of(None, &m);
        // Your own team's score comes first, and the rank is said by name even without the game's lists.
        assert_eq!((card.outcome.as_str(), card.score.as_str(), card.rank.as_str(), card.points.as_str(), card.change.as_str()), ("WIN", "4 \u{2013} 2", "Gold IV", "2,617 RP", "+36 RP"));
        let figures: Vec<&str> = card.figures.iter().map(|f| f.1.as_str()).collect();
        assert_eq!(figures, ["9", "5", "2", "1.80", "33%", "0", "0 / 6", "2 / 6", "1", "0"]);
        assert!(card.credit.contains("stats.cc") && card.tags.iter().any(|t| t.0 == "3K") && card.art.is_some());
        assert_eq!(card.accent, [0x35, 0xD6, 0x9B]);
        let (w, h, dots) = crate::toast::render_card(&card, 1.0);
        assert!(w > 200 && h > 120 && dots.len() == (w * h * 4) as usize);
    }

    use super::*;
    use serde_json::json;

    #[test]
    fn times_are_read_as_stats_cc_writes_them() {
        assert_eq!(seconds_of("1970-01-01T00:00:00Z"), Some(0));
        assert_eq!(seconds_of("2026-12-22T02:18:54.558Z"), Some(1_797_905_934));
        assert_eq!(seconds_of("2024-02-29T12:00:00Z"), Some(1_709_208_000));
        assert_eq!(seconds_of("soon"), None);
        assert_eq!(length("2026-12-22T02:18:54.558Z", "2026-12-22T02:44:08.998Z"), "25 min");
    }

    #[test]
    fn names_come_from_the_games_lists_or_are_tidied() {
        let config = json!({"maps": {"club-house": {"display": "Clubhouse"}}, "ranks": {"v7-gold-iv": {"display": "Gold IV", "tier": "gold"}}, "rank_tiers": {"gold": {"color": "#e8c612"}}});
        assert_eq!(name(Some(&config), "maps", "club-house"), "Clubhouse");
        assert_eq!(name(None, "ranks", "v7-gold-iv"), "Gold IV");
        assert_eq!(name(Some(&config), "maps", "nighthaven-labs"), "Nighthaven Labs");
        assert_eq!(rank_colour(Some(&config), "v7-gold-iv"), Some([0xe8, 0xc6, 0x12]));
        assert_eq!(rank_colour(Some(&config), "nothing"), None);
    }

    #[test]
    fn a_seasons_totals_add_up_its_modes() {
        let config = json!({"modes": {"ranked-bomb": {"playlist": "ranked"}, "ranked-solo-bomb": {"playlist": "ranked-solo"}}, "seasons": {"a": {"started_at": "2026-01-01T00:00:00Z"}, "b": {"started_at": "2026-06-01T00:00:00Z"}}});
        let profile = json!({"season_mode_records": {"b": {
            "ranked-bomb": {"matches": 21, "wins": 13, "losses": 6, "abandons": 2, "kills": 132, "deaths": 85, "assists": 28, "headshots": 74},
            "ranked-solo-bomb": {"matches": 4, "wins": 1, "losses": 3, "abandons": 0, "kills": 18, "deaths": 15, "assists": 2, "headshots": 9}}, "a": {}}});
        let all = totals(Some(&config), &profile, "b", None);
        assert_eq!((all.matches, all.wins, all.kills, all.deaths), (25.0, 14.0, 150.0, 100.0));
        assert_eq!((all.win_rate(), all.kd()), (56.0, 1.5));
        let ranked = totals(Some(&config), &profile, "b", Some("ranked"));
        assert_eq!((ranked.matches, ranked.headshots), (21.0, 74.0));
        assert_eq!(totals(Some(&config), &profile, "none", None), Totals::default());
        assert_eq!(seasons_of(Some(&config), &profile), vec!["b".to_string(), "a".to_string()]);
        // Nothing played is nothing, not a division by nothing.
        assert_eq!((Totals::default().win_rate(), Totals::default().kd(), ratio(3.0, 0.0)), (0.0, 0.0, 3.0));
    }

    #[test]
    fn names_are_cleaned_for_an_address() {
        assert_eq!(clean_name("  Nord  wind/../x "), "Nord wind..x");
        assert_eq!(clean_name("tiago.oiled-up_1"), "tiago.oiled-up_1");
    }

    #[test]
    fn a_player_is_looked_up_by_id_once_it_is_known() {
        let mut p = Player { platform: "xbox".into(), username: "Nord wind".into(), ..Default::default() };
        assert_eq!(path_of(&p), "/profile/xbox/Nord%20wind");
        p.id = "0c8784d1-2fb7-4b5b-bad1-ea6d51b1800b".into();
        assert_eq!(path_of(&p), "/profile/0c8784d1-2fb7-4b5b-bad1-ea6d51b1800b");
        p.id = "../../match".into();
        assert_eq!(path_of(&p), "/profile/xbox/Nord%20wind");
    }

    #[test]
    fn a_day_is_said_in_words() {
        let (weekday, date) = day_words("2026-12-23");
        assert!(!weekday.is_empty() && date.contains("23"), "{weekday} {date}");
        assert!(clock_offset().abs() <= 14 * 3600 && clock_offset() % 900 == 0);
    }

    #[test]
    fn one_player_is_claimed_at_a_time() {
        let who = |name: &str, id: &str| Player { platform: "pc".into(), username: name.into(), id: id.into(), ..Default::default() };
        let mut cfg = crate::model::TrackerCfg::default();
        assert!(cfg.claim(&who("Nordwind", "")));
        // Someone else can't be claimed on top of the first, whose own id may still be filled in.
        assert!(!cfg.claim(&who("Rook", "b")));
        assert!(cfg.claim(&who("nordwind", "a")));
        assert!(cfg.claim(&who("Nordwind.2", "a")));
        assert_eq!(cfg.me().map(|p| (p.username, p.id)), Some(("Nordwind.2".into(), "a".into())));
        cfg.unclaim();
        assert!(cfg.me().is_none() && cfg.claim(&who("Rook", "b")));
        // Players looked at are kept newest first, each once, and never yourself.
        for (name, id) in [("One", "1"), ("Two", "2"), ("One", "1"), ("Rook", "b")] {
            cfg.looked_at(&who(name, id));
        }
        assert_eq!(cfg.recent.iter().map(|p| p.username.as_str()).collect::<Vec<_>>(), ["One", "Two"]);
        (3..20).for_each(|i| cfg.looked_at(&who(&format!("P{i}"), &i.to_string())));
        assert_eq!((cfg.recent.len(), cfg.recent[0].username.as_str()), (8, "P19"));
    }

    #[test]
    fn how_long_an_answer_stands_is_what_the_settings_say() {
        let mut speed = crate::siege::cfg::Speed::default();
        let of = |s: &crate::siege::cfg::Speed| [fresh_by(s, "/leaderboard/ranked").as_secs(), fresh_by(s, "/profile/pc/x").as_secs()];
        assert_eq!(of(&speed), [600, 300]);
        (speed.stats_min, speed.boards_min) = (12.0, 45.0);
        assert_eq!(of(&speed), [2700, 720]);
    }

    #[test]
    fn after_a_match_a_profile_is_asked_for_once_more() {
        let paths = ["/profile/pc/renewed-a", "/match/renewed-b"].map(String::from);
        let Some(ended) = Instant::now().checked_sub(Duration::from_secs(600)) else { return };
        paths.iter().for_each(|p| state().keep(p, Ok(Arc::new(json!({})))));
        let due = |i: usize| state().kept[&paths[i]].due;
        // stats.cc doesn't know of a match that has only just ended, and what was asked for since
        // has it already.
        renew_after(&paths, Instant::now());
        renew_after(&paths, ended);
        assert!(!due(0));
        state().kept.get_mut(&paths[0]).unwrap().asked = ended;
        state().kept.get_mut(&paths[1]).unwrap().asked = ended;
        renew_after(&paths, ended);
        // What a match was doesn't change.
        assert!(due(0) && !due(1));
    }

    #[test]
    fn problems_are_said_plainly() {
        assert!(problem(403, "profile_not_allowed").contains("allowed"));
        assert!(problem(404, "unknown_profile").contains("doesn't know"));
        assert!(problem(429, "quota_exceeded").contains("used up"));
        assert!(problem(0, "").contains("padloom.app"));
    }

    #[test]
    fn an_older_answer_stays_while_there_is_no_internet() {
        let mut s = State::default();
        s.keep("/a", Ok(Arc::new(json!({ "n": 1 }))));
        s.keep("/a", Err(failure(0, "")));
        assert!(matches!(s.kept["/a"].answer(), Some(Answer::Ready(v)) if v["n"] == 1) && s.kept["/a"].problem.is_some());
        assert_eq!(s.kept["/a"].stands("/a"), FRESH_AGED);
        // A player who is gone or hidden is no longer shown from before.
        s.keep("/a", Err(failure(404, "unknown_profile")));
        assert!(matches!(s.kept["/a"].answer(), Some(Answer::Problem(_))));
        // A good answer again clears what went wrong.
        s.keep("/a", Ok(Arc::new(json!({ "n": 2 }))));
        assert!(s.kept["/a"].problem.is_none() && s.kept["/a"].good.is_some());
    }

    #[test]
    fn only_so_many_answers_are_kept() {
        let mut s = State::default();
        s.keep("/config", Ok(Arc::new(json!({}))));
        (0..MOST_KEPT + 20).for_each(|i| s.keep(&format!("/{i}"), Ok(Arc::new(json!(i)))));
        assert!(s.kept.len() <= MOST_KEPT && s.kept.contains_key("/config") && !s.kept.contains_key("/3"));
        assert!(s.kept.contains_key(&format!("/{}", MOST_KEPT + 19)));
    }

    #[test]
    fn a_page_is_refreshed_alone() {
        pretend("/page/one", json!(1));
        pretend("/page/two", json!(2));
        renew(&["/page/one".to_string(), "/config".to_string()]);
        assert!(state().kept["/page/one"].due && !state().kept["/page/two"].due);
        // It is still there to be shown until the new one is in.
        assert!(kept("/page/one").is_some() && aged(&["/page/one".to_string()]).is_none());
    }
}

// ---- history kept on this PC ----

/// Where a player stood at the end of a day.
#[derive(serde::Serialize, serde::Deserialize, Clone, Copy, PartialEq, Debug, Default)]
#[serde(default)]
pub struct Day {
    pub rp: f64,
    pub kd: f64,
    pub win: f64,
    pub matches: f64,
}

type History = std::collections::BTreeMap<String, std::collections::BTreeMap<String, Day>>;
static HISTORY: Mutex<Option<History>> = Mutex::new(None);
/// Most days kept for one player: about three years.
const HISTORY_DAYS: usize = 1100;

fn history_path() -> std::path::PathBuf {
    crate::storage::root().join("tracker_history.json")
}

/// Notes where the player stands on `day`. True when that is news (a new day, or changed figures).
pub fn note_day(all: &mut History, id: &str, day: &str, now: Day) -> bool {
    let days = all.entry(id.to_string()).or_default();
    if days.get(day) == Some(&now) {
        return false;
    }
    days.insert(day.to_string(), now);
    while days.len() > HISTORY_DAYS {
        let first = days.keys().next().cloned().unwrap_or_default();
        days.remove(&first);
    }
    true
}

/// Remembers today's figures for a player, in a file on this PC, and gives back every day kept.
pub fn remember(id: &str, now: Day) -> Vec<(String, Day)> {
    let mut g = HISTORY.lock().unwrap_or_else(|e| e.into_inner());
    let all = g.get_or_insert_with(|| std::fs::read(history_path()).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default());
    // Nothing to note before the season's rank is given; and a picture never writes.
    if now.rp > 0.0 && std::env::var_os("PADLOOM_SNAPSHOT_TRACKER").is_none() && note_day(all, id, &crate::health::today(), now) {
        if let Ok(data) = serde_json::to_vec(all) {
            let _ = crate::storage::write_atomic(&history_path(), &data);
        }
    }
    all.get(id).map(|d| d.iter().map(|(k, v)| (k.clone(), *v)).collect()).unwrap_or_default()
}

#[cfg(test)]
mod history_tests {
    use super::*;

    #[test]
    fn a_day_is_noted_once_and_updated_when_it_changes() {
        let mut all = History::new();
        let day = Day { rp: 3100.0, kd: 1.1, win: 52.0, matches: 40.0 };
        assert!(note_day(&mut all, "p1", "2026-12-22", day));
        assert!(!note_day(&mut all, "p1", "2026-12-22", day));
        assert!(note_day(&mut all, "p1", "2026-12-22", Day { rp: 3124.0, ..day }));
        assert!(note_day(&mut all, "p1", "2026-12-23", day));
        assert!(note_day(&mut all, "p2", "2026-12-23", day));
        assert_eq!((all["p1"].len(), all["p1"]["2026-12-22"].rp, all["p2"].len()), (2, 3124.0, 1));
    }
}
