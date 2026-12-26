//! The score, read from the game itself, for the games that offer it officially:
//!
//! - Counter-Strike 2 and Dota 2 have Valve's "Game State Integration": a small settings file in
//!   the game's folder names an address on this PC, and the game sends its state there.
//! - League of Legends answers questions about the match in progress on this PC (port 2999).
//! - Rocket League has Psyonix's "Stats API": with one line of a settings file in the game's
//!   folder, the game sends its state to programs on this PC (port 49123), clock included.
//!
//! Nothing here looks inside a game: no memory is read and nothing is injected. A game with no
//! such feed has its score read off the screen. Each game's is off until switched on in the
//! Discord page, since switching it on writes that settings file into the game's folder.

use serde_json::Value;
use std::io::{Read, Write};
use std::path::PathBuf;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::time::{Duration, Instant};

/// Where the games send their state: this PC only.
const PORT: u16 = 47821;
/// A score older than this is no longer the score: the match ended or the game closed.
const FRESH_FOR: Duration = Duration::from_secs(45);
const CFG_NAME: &str = "gamestate_integration_padloom.cfg";

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Game {
    Cs2,
    Dota2,
    RocketLeague,
    League,
}

impl Game {
    pub const ALL: [Game; 4] = [Game::Cs2, Game::Dota2, Game::RocketLeague, Game::League];

    /// The one of them a game is, by its name.
    pub fn of(name: &str) -> Option<Game> {
        let name = name.to_lowercase();
        Game::ALL.into_iter().find(|g| name.starts_with(&g.name().to_lowercase()))
    }

    /// Its place in the set of games switched on.
    fn bit(self) -> u8 {
        1 << self as u8
    }

    /// Whether it sends its clock too.
    pub fn has_clock(self) -> bool {
        self == Game::RocketLeague
    }

    pub fn name(self) -> &'static str {
        match self {
            Game::Cs2 => "Counter-Strike 2",
            Game::Dota2 => "Dota 2",
            Game::RocketLeague => "Rocket League",
            Game::League => "League of Legends",
        }
    }
}

/// How things stand with one game, for the page to say.
#[derive(Clone, PartialEq, Debug)]
pub enum Setup {
    /// Its settings file is in place.
    Ready,
    /// Steam doesn't have it installed.
    NotInstalled,
    Failed(String),
}

/// The games whose score is wanted from them, a bit each.
static ON: AtomicU8 = AtomicU8::new(0);
static LIVE: Mutex<Option<(Instant, Live)>> = Mutex::new(None);
static SETUP: Mutex<Vec<(Game, Setup)>> = Mutex::new(Vec::new());
static LISTENING: Mutex<Option<Result<(), String>>> = Mutex::new(None);
/// Siege's place in that set. It has no feed, but saves a replay as each round ends, and the
/// score is in it: nothing has to be set up or switched on in the game's folder for that.
const SIEGE: u8 = 1 << 7;
static LEAGUE_RUNNING: AtomicBool = AtomicBool::new(false);
static ROCKET_RUNNING: AtomicBool = AtomicBool::new(false);

fn is_on(game: Game) -> bool {
    ON.load(Ordering::Relaxed) & game.bit() != 0
}

/// The score the game last gave, as [yours, theirs], while it is still fresh.
pub fn current() -> Option<[u32; 2]> {
    if ON.load(Ordering::Relaxed) == 0 {
        return None;
    }
    live().filter(|l| !l.training).map(|l| l.score)
}

/// Whether a game gives Padloom its figures itself, with that switched on.
pub fn feeds(game: &str) -> bool {
    Game::of(game).is_some_and(is_on)
}

/// Whether the game says this is training, where there is no match and no score to show.
pub fn training() -> bool {
    live().is_some_and(|l| l.training)
}

/// The score to show: the game's own, or else the one read off the screen. None in training,
/// where the screen has no scoreboard to read.
pub fn score() -> Option<[u32; 2]> {
    if training() { None } else { current().or_else(crate::screenscore::current) }
}

/// The clock to show, chosen the same way.
pub fn clock() -> Option<crate::screenscore::Clock> {
    if training() { None } else { current_clock().or_else(crate::screenscore::current_clock) }
}

/// The same score written with the game's own teams and their colours, your side first:
/// "🟧 T 4 – 7 CT 🟦".
pub fn current_line() -> Option<String> {
    live().map(|l| l.line).filter(|l| !l.is_empty())
}

/// The game's own clock, where the game gives one, while it is only a moment old.
pub fn current_clock() -> Option<crate::screenscore::Clock> {
    if ON.load(Ordering::Relaxed) == 0 {
        return None;
    }
    LIVE.lock().unwrap_or_else(|e| e.into_inner()).as_ref().filter(|(at, l)| !l.training && at.elapsed() < Duration::from_secs(8)).and_then(|(_, l)| l.clock)
}

fn live() -> Option<Live> {
    if ON.load(Ordering::Relaxed) == 0 {
        return None;
    }
    LIVE.lock().unwrap_or_else(|e| e.into_inner()).clone().filter(|(at, _)| at.elapsed() < FRESH_FOR).map(|(_, l)| l)
}

fn put(live: Option<Live>) {
    *LIVE.lock().unwrap_or_else(|e| e.into_inner()) = live.map(|l| (Instant::now(), l));
}

/// A score from a game: [yours, theirs], and the line that names the teams.
#[derive(Clone, PartialEq, Debug)]
struct Live {
    score: [u32; 2],
    /// Empty from a game that doesn't say what its teams are called.
    line: String,
    /// The game's clock, from the games that send it.
    clock: Option<crate::screenscore::Clock>,
    /// Training, where goals are counted but there is no match.
    training: bool,
}

/// Rocket League's playlists that are training: free play, and training packs.
pub const ROCKET_TRAINING: [u64; 2] = [9, 21];

/// One team as its game shows it: a coloured square and its name.
type Team = (&'static str, &'static str);

/// Both teams, each beside its colour, given in the order their game lists them and written
/// with yours first when that is known.
fn teams(first: (Team, u32), second: (Team, u32), mine_first: Option<bool>) -> Live {
    // Your own team stands on the left; until it is known, the game's order is kept.
    let (first, second) = if mine_first == Some(false) { (second, first) } else { (first, second) };
    let (((sq1, name1), n1), ((sq2, name2), n2)) = (first, second);
    Live { score: [n1, n2], line: format!("{sq1} {name1} {n1} \u{2013} {n2} {name2} {sq2}"), clock: None, training: false }
}

/// How a game's own score would read, for a picture of a status while the game isn't running.
pub fn example(game: Game, score: [u32; 2]) -> String {
    let (blue, orange, red) = ("\u{1F7E6}", "\u{1F7E7}", "\u{1F7E5}");
    let (mine, theirs) = match game {
        Game::Cs2 => ((blue, "CT"), (orange, "T")),
        Game::Dota2 => (("\u{1F7E9}", "Radiant"), (red, "Dire")),
        Game::RocketLeague => ((blue, "Blue"), (orange, "Orange")),
        Game::League => ((blue, "Blue"), (red, "Red")),
    };
    teams((mine, score[0]), (theirs, score[1]), None).line
}

/// How each Valve game stands, and whether Padloom could open its listening address.
pub fn setup() -> (Vec<(Game, Setup)>, Option<String>) {
    (SETUP.lock().unwrap_or_else(|e| e.into_inner()).clone(), LISTENING.lock().unwrap_or_else(|e| e.into_inner()).clone().and_then(|r| r.err()))
}

/// Called every frame with the games switched on and the game that is running. Switching one on
/// writes its settings file and starts listening; switching it off takes the file away again.
/// `siege` is whether Siege is running and its score wanted.
pub fn sync(wanted: impl Fn(Game) -> bool, siege: bool, game: Option<&str>) {
    let feeds = Game::ALL.into_iter().filter(|g| wanted(*g)).fold(0, |set, g| set | g.bit());
    let on = feeds | if siege { SIEGE } else { 0 };
    let running = game.and_then(Game::of).filter(|g| on & g.bit() != 0);
    LEAGUE_RUNNING.store(running == Some(Game::League), Ordering::Relaxed);
    ROCKET_RUNNING.store(running == Some(Game::RocketLeague), Ordering::Relaxed);
    let was = ON.swap(on, Ordering::AcqRel);
    if was == on {
        return;
    }
    if (was ^ on) & !SIEGE != 0 {
        let _ = std::thread::Builder::new().name("padloom-live-score-setup".into()).spawn(set_up);
    }
    // What a game just switched off said last no longer counts.
    if was & !on != 0 {
        put(None);
    }
    if siege {
        static START: std::sync::Once = std::sync::Once::new();
        START.call_once(|| {
            let _ = std::thread::Builder::new().name("padloom-siege-score".into()).spawn(follow_siege);
        });
    }
    if feeds != 0 {
        static START: std::sync::Once = std::sync::Once::new();
        START.call_once(|| {
            let _ = std::thread::Builder::new().name("padloom-live-score".into()).spawn(listen);
            let _ = std::thread::Builder::new().name("padloom-league-score".into()).spawn(poll_league);
            let _ = std::thread::Builder::new().name("padloom-rocket-score".into()).spawn(follow_rocket);
        });
    }
}

/// Brings the games' settings files in line with what is switched on: only the games that
/// changed since the last time are touched.
fn set_up() {
    static DONE: Mutex<u8> = Mutex::new(0);
    // One at a time, each going by how the switches stand by then.
    let mut done = DONE.lock().unwrap_or_else(|e| e.into_inner());
    let on = ON.load(Ordering::Acquire);
    for g in Game::ALL.into_iter().filter(|g| (*done ^ on) & g.bit() != 0 && *g != Game::League) {
        let state = if on & g.bit() != 0 {
            Some(install(g))
        } else {
            uninstall(g);
            None
        };
        let mut all = SETUP.lock().unwrap_or_else(|e| e.into_inner());
        all.retain(|s| s.0 != g);
        all.extend(state.map(|s| (g, s)));
    }
    *done = on;
}

// ---- Valve's Game State Integration ----

/// The word the games must send back, so nothing else on this PC can set the score. Made once.
fn token() -> String {
    let path = crate::storage::root().join("live-score-token");
    if let Ok(t) = std::fs::read_to_string(&path) {
        let t = t.trim().to_string();
        if t.len() >= 16 && t.chars().all(|c| c.is_ascii_hexdigit()) {
            return t;
        }
    }
    let seed = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos()) ^ ((std::process::id() as u128) << 64);
    let t = crate::updater::sha256_hex(&seed.to_le_bytes())[..32].to_string();
    let _ = std::fs::write(&path, &t);
    t
}

/// The settings file that makes a Valve game send its state here.
fn cfg_text(game: Game, token: &str) -> String {
    let data = match game {
        Game::Dota2 => "\"provider\" \"1\"\n        \"map\" \"1\"\n        \"player\" \"1\"\n        \"hero\" \"1\"",
        Game::Cs2 => "\"provider\" \"1\"\n        \"map\" \"1\"\n        \"round\" \"1\"\n        \"player_id\" \"1\"\n        \"player_state\" \"1\"\n        \"player_match_stats\" \"1\"",
        // These have feeds of their own, and no such file.
        Game::RocketLeague | Game::League => "",
    };
    format!(
        "\"Padloom\"\n{{\n    \"uri\" \"http://127.0.0.1:{PORT}/\"\n    \"timeout\" \"5.0\"\n    \"buffer\" \"0.5\"\n    \"throttle\" \"1.0\"\n    \"heartbeat\" \"15.0\"\n    \"auth\"\n    {{\n        \"token\" \"{token}\"\n    }}\n    \"data\"\n    {{\n        {data}\n    }}\n}}\n"
    )
}

/// Steam's own folder, from the registry.
fn steam_root() -> Option<PathBuf> {
    use windows_sys::Win32::System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_SZ, RegGetValueW};
    let wide = |s: &str| s.encode_utf16().chain(Some(0)).collect::<Vec<u16>>();
    let (key, value) = (wide(r"Software\Valve\Steam"), wide("SteamPath"));
    let mut buf = [0u16; 1024];
    let mut len = (buf.len() * 2) as u32;
    let rc = unsafe { RegGetValueW(HKEY_CURRENT_USER, key.as_ptr(), value.as_ptr(), RRF_RT_REG_SZ, std::ptr::null_mut(), buf.as_mut_ptr() as _, &mut len) };
    if rc != 0 {
        return None;
    }
    let text = String::from_utf16_lossy(&buf[..(len as usize / 2).min(buf.len())]);
    let text = text.trim_end_matches('\0');
    (!text.is_empty()).then(|| PathBuf::from(text))
}

/// Every Steam library named in `libraryfolders.vdf`.
fn libraries(vdf: &str) -> Vec<PathBuf> {
    vdf.lines()
        .filter_map(|l| {
            let mut parts = l.trim().split('"');
            (parts.nth(1)? == "path").then(|| parts.nth(1)).flatten()
        })
        .map(|p| PathBuf::from(p.replace("\\\\", "\\")))
        .collect()
}

/// One value of a Steam manifest: a line of two quoted words, the key then the value.
fn acf_value(text: &str, key: &str) -> Option<String> {
    text.lines().find_map(|l| {
        let mut parts = l.trim().split('"');
        (parts.nth(1)? == key).then(|| parts.nth(1).map(str::to_string)).flatten().filter(|v| !v.is_empty())
    })
}

/// Where a Valve game keeps such settings files, if Steam has the game installed.
fn cfg_dir(game: Game) -> Option<PathBuf> {
    let (app, sub): (u32, &[&str]) = match game {
        Game::Cs2 => (730, &["game", "csgo", "cfg"]),
        Game::Dota2 => (570, &["game", "dota", "cfg", "gamestate_integration"]),
        Game::RocketLeague => return rocket_cfg_dir(),
        Game::League => return None,
    };
    Some(sub.iter().fold(steam_game_folder(app)?, |p, s| p.join(s)))
}

/// The folder Steam has a game installed in, by the number it knows the game by.
pub fn steam_game_folder(app: u32) -> Option<PathBuf> {
    let root = steam_root()?;
    let mut libs = vec![root.clone()];
    if let Ok(vdf) = std::fs::read_to_string(root.join("steamapps").join("libraryfolders.vdf")) {
        libs.extend(libraries(&vdf));
    }
    libs.iter().find_map(|lib| {
        let apps = lib.join("steamapps");
        let dir = acf_value(&std::fs::read_to_string(apps.join(format!("appmanifest_{app}.acf"))).ok()?, "installdir")?;
        Some(apps.join("common").join(dir)).filter(|d| d.is_dir())
    })
}

/// Puts Padloom's settings file in a game's folder, or switches Rocket League's own feed on.
fn install(g: Game) -> Setup {
    let Some(dir) = cfg_dir(g) else { return Setup::NotInstalled };
    let done = if g == Game::RocketLeague { rocket_switch(&dir, true) } else { std::fs::create_dir_all(&dir).and_then(|_| std::fs::write(dir.join(CFG_NAME), cfg_text(g, &token()))) };
    match done {
        Ok(()) => Setup::Ready,
        Err(e) => Setup::Failed(tf!("couldn't write to {}: {e}", dir.display())),
    }
}

/// Takes it out again. Only ever that one file.
fn uninstall(g: Game) {
    let Some(dir) = cfg_dir(g) else { return };
    if g == Game::RocketLeague {
        let _ = rocket_switch(&dir, false);
    } else {
        let _ = std::fs::remove_file(dir.join(CFG_NAME));
    }
}

/// The score in a Counter-Strike 2 state, as [yours, theirs]. `mine` remembers your side: while
/// you watch a team-mate or an opponent after dying, the state describes them, not you.
fn cs2_score(v: &Value, mine: &mut Option<String>) -> Option<Live> {
    let map = v.get("map")?;
    let (ct, t) = (map["team_ct"]["score"].as_u64()? as u32, map["team_t"]["score"].as_u64()? as u32);
    let player = &v["player"];
    if player["steamid"].is_string() && player["steamid"] == v["provider"]["steamid"] {
        if let Some(team) = player["team"].as_str() {
            *mine = Some(team.to_string());
        }
    }
    Some(teams((("\u{1F7E6}", "CT"), ct), (("\u{1F7E7}", "T"), t), mine.as_deref().map(|m| m != "T")))
}

/// The score in a Dota 2 state (kills), as [yours, theirs].
fn dota_score(v: &Value) -> Option<Live> {
    let map = v.get("map")?;
    let (radiant, dire) = (map["radiant_score"].as_u64()? as u32, map["dire_score"].as_u64()? as u32);
    let mine = v["player"]["team_name"].as_str().filter(|t| ["radiant", "dire"].contains(t)).map(|t| t == "radiant");
    Some(teams((("\u{1F7E9}", "Radiant"), radiant), (("\u{1F7E5}", "Dire"), dire), mine))
}

/// The body of one HTTP request, once all of it has arrived.
fn body_of(raw: &[u8]) -> Option<&[u8]> {
    let end = raw.windows(4).position(|w| w == b"\r\n\r\n")? + 4;
    let head = std::str::from_utf8(&raw[..end]).ok()?;
    let len: usize = head.lines().find_map(|l| l.split_once(':').filter(|(k, _)| k.eq_ignore_ascii_case("content-length")).and_then(|(_, v)| v.trim().parse().ok()))?;
    raw.get(end..end + len)
}

/// Takes the games' state as they send it. This PC only: nothing outside it can connect.
fn listen() {
    let listener = match std::net::TcpListener::bind(("127.0.0.1", PORT)) {
        Ok(l) => l,
        Err(e) => {
            *LISTENING.lock().unwrap_or_else(|e| e.into_inner()) = Some(Err(tf!("couldn't listen on this PC's port {PORT}: {e}")));
            return;
        }
    };
    *LISTENING.lock().unwrap_or_else(|e| e.into_inner()) = Some(Ok(()));
    let token = token();
    let mut mine = None;
    let (mut cs2, mut dota) = (crate::matches::Cs2::default(), crate::matches::Dota::default());
    for stream in listener.incoming() {
        let Ok(mut stream) = stream else { continue };
        let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
        let mut raw = Vec::new();
        let mut buf = [0u8; 8192];
        // A state is a few kilobytes; anything far larger isn't one.
        while body_of(&raw).is_none() && raw.len() < 512 * 1024 {
            match stream.read(&mut buf) {
                Ok(0) | Err(_) => break,
                Ok(n) => raw.extend_from_slice(&buf[..n]),
            }
        }
        let _ = stream.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
        let Some(v) = body_of(&raw).and_then(|b| serde_json::from_slice::<Value>(b).ok()) else { continue };
        if v["auth"]["token"].as_str() != Some(token.as_str()) {
            continue;
        }
        let score = match v["provider"]["appid"].as_u64() {
            Some(730) if is_on(Game::Cs2) => {
                crate::matches::tell("Counter-Strike 2", cs2.take(&v));
                cs2_score(&v, &mut mine)
            }
            Some(570) if is_on(Game::Dota2) => {
                crate::matches::tell("Dota 2", dota.take(&v));
                dota_score(&v)
            }
            _ => continue,
        };
        // In the menus there is no match, and so no score.
        put(score);
    }
}

// ---- League of Legends ----

/// Your own entry in League's match data.
pub fn league_me(v: &Value) -> Option<&Value> {
    let players = v["allPlayers"].as_array()?;
    let me = &v["activePlayer"];
    let names = |p: &Value| -> Vec<String> {
        ["riotId", "riotIdGameName", "summonerName"].iter().filter_map(|k| p[*k].as_str()).filter(|s| !s.is_empty()).map(|s| s.to_lowercase()).collect()
    };
    let mine = names(me);
    players.iter().find(|p| names(p).iter().any(|n| mine.contains(n)))
}

/// The score in League's match data (each team's kills), as [yours, theirs].
fn league_score(v: &Value) -> Option<Live> {
    let players = v["allPlayers"].as_array()?;
    let my_team = league_me(v)?["team"].as_str()?;
    // League calls its blue side ORDER and its red side CHAOS.
    let kills = |team: &str| players.iter().filter(|p| p["team"].as_str() == Some(team)).filter_map(|p| p["scores"]["kills"].as_u64()).sum::<u64>() as u32;
    Some(teams((("\u{1F7E6}", "Blue"), kills("ORDER")), (("\u{1F7E5}", "Red"), kills("CHAOS")), Some(my_team == "ORDER")))
}

/// Asks League for the match in progress every few seconds, while League is running.
fn poll_league() {
    // League answers on this PC with a certificate it signs itself, which is why it can't be
    // checked the usual way. This agent is used for that one address and nothing else.
    let agent = native_tls::TlsConnector::builder().danger_accept_invalid_certs(true).build().ok().map(|tls| ureq::AgentBuilder::new().tls_connector(std::sync::Arc::new(tls)).timeout(Duration::from_secs(3)).build());
    let Some(agent) = agent else { return };
    let mut game = crate::matches::League::default();
    loop {
        // The end of a match shows for some seconds only, and the card is made from it.
        std::thread::sleep(Duration::from_secs(if crate::matches::want().is_some() { 2 } else { 5 }));
        if !LEAGUE_RUNNING.load(Ordering::Relaxed) {
            continue;
        }
        // No answer means no match is being played: the score runs out by itself.
        if let Some(score) = agent.get("https://127.0.0.1:2999/liveclientdata/allgamedata").call().ok().and_then(|r| r.into_json::<Value>().ok()).and_then(|v| {
            crate::matches::tell("League of Legends", game.take(&v));
            league_score(&v)
        }) {
            put(Some(score));
        }
    }
}

// ---- Rainbow Six Siege ----

/// Reads the score from the replay Siege saves as each round ends.
fn follow_siege() {
    let mut given: Option<Instant> = None;
    loop {
        std::thread::sleep(Duration::from_secs(1));
        if ON.load(Ordering::Relaxed) & SIEGE == 0 {
            given = None;
            continue;
        }
        if let Some(score) = crate::replay::folder(true).and_then(|f| crate::replay::standing(&f)) {
            put(Some(Live { score, line: String::new(), clock: None, training: false }));
            given = Some(Instant::now());
        } else if given.is_some_and(|at| at.elapsed() > Duration::from_secs(5)) {
            // Not at once: there is no score to read for the moment a round is being written.
            put(None);
            given = None;
        }
    }
}

// ---- Rocket League ----

/// Where Rocket League listens once its Stats API is on.
const ROCKET_PORT: u16 = 49123;
const ROCKET_WEB_PORT: u16 = 49124;
/// The section and the setting that switch it on: how many times a second the game sends its state.
const ROCKET_SECTION: &str = "[TAGame.MatchStatsExporter_TA]";
const ROCKET_RATE: &str = "PacketSendRate";
/// Twice a second is plenty for a score and a clock.
const ROCKET_OURS: &str = "2";
/// Beside the settings file, while Padloom is the one that switched the feature on: the
/// value the setting had before.
const ROCKET_NOTE: &str = "padloom-stats-api.txt";

/// The game's settings folder, if Steam or the Epic Games launcher has Rocket League installed.
fn rocket_cfg_dir() -> Option<PathBuf> {
    let steam = || {
        let root = steam_root()?;
        let mut libs = vec![root.clone()];
        if let Ok(vdf) = std::fs::read_to_string(root.join("steamapps").join("libraryfolders.vdf")) {
            libs.extend(libraries(&vdf));
        }
        libs.iter().find_map(|lib| {
            let apps = lib.join("steamapps");
            let dir = acf_value(&std::fs::read_to_string(apps.join("appmanifest_252950.acf")).ok()?, "installdir")?;
            Some(apps.join("common").join(dir))
        })
    };
    let epic = || {
        let dir = PathBuf::from(std::env::var_os("ProgramData")?).join("Epic").join("EpicGamesLauncher").join("Data").join("Manifests");
        std::fs::read_dir(dir).ok()?.flatten().find_map(|e| {
            let item: Value = serde_json::from_slice(&std::fs::read(e.path()).ok()?).ok()?;
            (item["DisplayName"].as_str()?.starts_with("Rocket League")).then(|| PathBuf::from(item["InstallLocation"].as_str().unwrap_or_default()))
        })
    };
    steam().or_else(epic).map(|d| d.join("TAGame").join("Config")).filter(|d| d.is_dir())
}

/// The value of the rate setting in the settings file's text.
fn rocket_rate(text: &str) -> Option<&str> {
    text.lines().find_map(|l| l.trim().strip_prefix(ROCKET_RATE)?.trim_start().strip_prefix('=').map(str::trim))
}

/// The settings file's text with the rate set to `rate`. Every other line is kept as it is.
fn rocket_with_rate(text: &str, rate: &str) -> String {
    let line = format!("{ROCKET_RATE}={rate}");
    if rocket_rate(text).is_some() {
        return text.lines().map(|l| if l.trim().strip_prefix(ROCKET_RATE).is_some_and(|r| r.trim_start().starts_with('=')) { line.clone() } else { l.to_string() }).collect::<Vec<_>>().join("\r\n") + "\r\n";
    }
    if text.contains(ROCKET_SECTION) {
        return text.replacen(ROCKET_SECTION, &format!("{ROCKET_SECTION}\r\n{line}"), 1);
    }
    format!("{text}{}{ROCKET_SECTION}\r\n{line}\r\n", if text.is_empty() || text.ends_with('\n') { "" } else { "\r\n" })
}

/// Switches the game's Stats API on, or back to how it was. It is left alone when it is
/// already on (another program of yours may be using it), and switching off only undoes what
/// Padloom itself changed.
fn rocket_switch(dir: &std::path::Path, on: bool) -> std::io::Result<()> {
    // The game's own file where there is one, as its makers say; otherwise the one it starts from.
    let file = [dir.join("TAStatsAPI.ini"), dir.join("DefaultStatsAPI.ini")].into_iter().find(|f| f.is_file()).unwrap_or_else(|| dir.join("TAStatsAPI.ini"));
    let text = std::fs::read_to_string(&file).unwrap_or_default();
    let now = rocket_rate(&text).unwrap_or("0").to_string();
    let note = dir.join(ROCKET_NOTE);
    if on {
        if now.parse::<f32>().is_ok_and(|r| r > 0.0) {
            return Ok(());
        }
        std::fs::write(&note, &now)?;
        std::fs::write(&file, rocket_with_rate(&text, ROCKET_OURS))
    } else {
        let Ok(before) = std::fs::read_to_string(&note) else { return Ok(()) };
        let _ = std::fs::remove_file(&note);
        // Only if it still stands as Padloom set it.
        if now == ROCKET_OURS { std::fs::write(&file, rocket_with_rate(&text, before.trim())) } else { Ok(()) }
    }
}

/// What a message from Rocket League says about the match. `mine` remembers your team: the
/// game names the car being watched, which is yours while you play.
fn rocket_score(v: &Value, mine: &mut Option<u64>) -> Option<Option<Live>> {
    let data = &v["Data"];
    match v["Event"].as_str()? {
        "MatchDestroyed" => {
            *mine = None;
            Some(None)
        }
        "UpdateState" => {
            let game = &data["Game"];
            if game["PlaylistId"].as_u64().is_some_and(|p| ROCKET_TRAINING.contains(&p)) {
                return Some(Some(Live { score: [0, 0], line: "In training".into(), clock: None, training: true }));
            }
            let score = |team: u64| game["Teams"].as_array()?.iter().find(|t| t["TeamNum"].as_u64() == Some(team))?["Score"].as_u64().map(|n| n as u32);
            // A goal's replay may follow someone else's car.
            if game["bHasTarget"].as_bool() == Some(true) && game["bReplay"].as_bool() != Some(true) && !game["Target"]["Name"].as_str().unwrap_or_default().is_empty() {
                *mine = game["Target"]["TeamNum"].as_u64().filter(|t| *t <= 1);
            }
            let mut live = teams((("\u{1F7E6}", "Blue"), score(0)?), (("\u{1F7E7}", "Orange"), score(1)?), mine.map(|t| t == 0));
            live.clock = game["TimeSeconds"].as_u64().map(|secs| crate::screenscore::Clock { secs: secs as u32, overtime: game["bOvertime"].as_bool() == Some(true) });
            Some(Some(live))
        }
        _ => None,
    }
}

/// A message with its body as JSON: the game sends the body as text that holds it.
fn rocket_message(mut v: Value) -> Value {
    if let Some(body) = v["Data"].as_str().and_then(|t| serde_json::from_str::<Value>(t).ok()) {
        v["Data"] = body;
    }
    v
}

/// Listens to Rocket League while it runs: its plain connection first, then its web one.
fn follow_rocket() {
    let mut mine = None;
    let mut game = crate::matches::Rocket::default();
    loop {
        std::thread::sleep(Duration::from_secs(3));
        if !ROCKET_RUNNING.load(Ordering::Relaxed) {
            continue;
        }
        let open = |port: u16| std::net::TcpStream::connect_timeout(&std::net::SocketAddr::from(([127, 0, 0, 1], port)), Duration::from_secs(2)).ok();
        let mut take = |v: Value| {
            let v = rocket_message(v);
            crate::matches::rocket(&mut game, &v);
            if let Some(found) = rocket_score(&v, &mut mine) {
                put(found);
            }
            ROCKET_RUNNING.load(Ordering::Relaxed)
        };
        if let Some(stream) = open(ROCKET_PORT) {
            // Message after message, with nothing between them. Quiet for a while means no
            // match is on: the connection is made afresh.
            let _ = stream.set_read_timeout(Some(Duration::from_secs(20)));
            for v in serde_json::Deserializer::from_reader(std::io::BufReader::new(stream)).into_iter::<Value>() {
                let Ok(v) = v else { break };
                if !take(v) {
                    break;
                }
            }
        } else if let Some(stream) = open(ROCKET_WEB_PORT) {
            let _ = rocket_web(stream, &mut take);
        }
    }
}

/// The same messages over the game's web connection, for when the plain one is not offered.
fn rocket_web(mut stream: std::net::TcpStream, take: &mut dyn FnMut(Value) -> bool) -> std::io::Result<()> {
    stream.set_read_timeout(Some(Duration::from_secs(20)))?;
    write!(stream, "GET / HTTP/1.1\r\nHost: 127.0.0.1:{ROCKET_WEB_PORT}\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Key: cGFkbG9vbS1zY29yZS1rZXk=\r\nSec-WebSocket-Version: 13\r\n\r\n")?;
    let mut stream = std::io::BufReader::new(stream);
    // The answer to the greeting, up to its empty line.
    let mut head = Vec::new();
    while !head.ends_with(b"\r\n\r\n") && head.len() < 8192 {
        let mut one = [0u8; 1];
        stream.read_exact(&mut one)?;
        head.push(one[0]);
    }
    if !head.starts_with(b"HTTP/1.1 101") {
        return Ok(());
    }
    let mut whole = Vec::new();
    loop {
        let mut start = [0u8; 2];
        stream.read_exact(&mut start)?;
        let len = match start[1] & 0x7F {
            126 => {
                let mut n = [0u8; 2];
                stream.read_exact(&mut n)?;
                u16::from_be_bytes(n) as usize
            }
            127 => {
                let mut n = [0u8; 8];
                stream.read_exact(&mut n)?;
                u64::from_be_bytes(n) as usize
            }
            n => n as usize,
        };
        // A state is some kilobytes; anything far larger isn't one.
        if len > 4 * 1024 * 1024 || start[1] & 0x80 != 0 {
            return Ok(());
        }
        let mut body = vec![0u8; len];
        stream.read_exact(&mut body)?;
        match start[0] & 0x0F {
            // Text, whole or in parts.
            0 | 1 | 2 => {
                whole.extend_from_slice(&body);
                if start[0] & 0x80 != 0 {
                    let more = serde_json::from_slice::<Value>(&whole).map_or(true, |v| take(v));
                    whole.clear();
                    if !more {
                        return Ok(());
                    }
                }
            }
            8 => return Ok(()),
            // A ping is answered with what it carried; what is sent to the game is masked, here with noughts.
            9 if len < 126 => {
                let mut pong = vec![0x8A, 0x80 | len as u8, 0, 0, 0, 0];
                pong.extend_from_slice(&body);
                stream.get_mut().write_all(&pong)?;
            }
            _ => {}
        }
    }
}

/// Dev aid (--live-score-paths): where each game's settings file would go.
pub fn describe() -> String {
    let rocket = format!("Rocket League: {}", rocket_cfg_dir().map_or("not installed".to_string(), |d| format!("{} (rate now {:?})", d.display(), ["TAStatsAPI.ini", "DefaultStatsAPI.ini"].iter().find_map(|f| std::fs::read_to_string(d.join(f)).ok()).as_deref().and_then(rocket_rate))));
    [Game::Cs2, Game::Dota2].into_iter().map(|g| format!("{}: {}", g.name(), cfg_dir(g).map_or("not installed".to_string(), |d| d.join(CFG_NAME).display().to_string()))).chain([rocket]).collect::<Vec<_>>().join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_game_with_a_feed_is_known_by_its_name() {
        for g in Game::ALL {
            assert_eq!(Game::of(g.name()), Some(g));
            assert_eq!(Game::of(&g.name().to_uppercase()), Some(g));
        }
        for other in ["Tom Clancy's Rainbow Six Siege", "VALORANT", "Dota", "League", ""] {
            assert_eq!(Game::of(other), None, "{other}");
        }
        // Each has a place of its own among those switched on.
        assert_eq!(Game::ALL.iter().fold(0, |set, g| set | g.bit()).count_ones(), 4);
        assert_eq!(example(Game::RocketLeague, [3, 1]), "\u{1F7E6} Blue 3 \u{2013} 1 Orange \u{1F7E7}");
    }

    #[test]
    fn rocket_league_gives_its_score_clock_and_overtime() {
        let state = |blue: u32, orange: u32, secs: u32, overtime: bool, target: &str| {
            serde_json::json!({"Event": "UpdateState", "Data": {"MatchGuid": "A1", "Players": [], "Game": {
                "Teams": [{"Name": "Blue", "TeamNum": 0, "Score": blue}, {"Name": "Orange", "TeamNum": 1, "Score": orange}],
                "TimeSeconds": secs, "bOvertime": overtime, "bHasTarget": !target.is_empty(), "Target": {"Name": target, "Shortcut": 1, "TeamNum": 1}}}})
        };
        let mut mine = None;
        // Before the game says whose car is watched, blue comes first.
        let live = rocket_score(&state(1, 2, 180, false, ""), &mut mine).unwrap().unwrap();
        assert_eq!((live.score, live.clock.unwrap().text()), ([1, 2], "3:00".to_string()));
        // Playing for orange: yours first, and it is remembered while no car is watched.
        let live = rocket_score(&state(1, 2, 32, true, "PlayerA"), &mut mine).unwrap().unwrap();
        assert_eq!((live.score, live.clock.unwrap().text()), ([2, 1], "+0:32".to_string()));
        assert_eq!(live.line, "\u{1F7E7} Orange 2 \u{2013} 1 Blue \u{1F7E6}");
        assert_eq!(rocket_score(&state(1, 3, 30, true, ""), &mut mine).unwrap().unwrap().score, [3, 1]);
        // Older builds hold the body as text; other messages say nothing of the score; leaving ends it.
        let held = serde_json::json!({"Event": "UpdateState", "Data": state(4, 0, 9, false, "")["Data"].to_string()});
        assert_eq!(rocket_score(&rocket_message(held), &mut mine).unwrap().unwrap().score, [0, 4]);
        assert_eq!(rocket_score(&serde_json::json!({"Event": "BallHit", "Data": {}}), &mut mine), None);
        // Free play counts goals too, but it is no match: it says so by its playlist.
        let mut free = state(11, 0, 747, false, "PlayerA");
        free["Data"]["Game"]["PlaylistId"] = serde_json::json!(9);
        let live = rocket_score(&free, &mut mine).unwrap().unwrap();
        assert_eq!((live.training, live.line.as_str(), live.clock), (true, "In training", None));
        assert_eq!(rocket_score(&serde_json::json!({"Event": "MatchDestroyed", "Data": {}}), &mut mine), Some(None));
        assert_eq!(mine, None);
    }

    #[test]
    fn rocket_leagues_setting_is_switched_on_and_put_back() {
        let shipped = "[TAGame.MatchStatsExporter_TA]\r\n\r\n; Port the client will listen on\r\nPort=49123\r\n\r\n; How many times per second\r\nPacketSendRate=0\r\n";
        assert_eq!(rocket_rate(shipped), Some("0"));
        let on = rocket_with_rate(shipped, "2");
        assert_eq!(rocket_rate(&on), Some("2"));
        assert!(on.contains("Port=49123") && on.contains("; How many times per second"));
        assert_eq!(rocket_with_rate(&on, "0"), shipped);
        // A file without the setting, or without anything, gets it under its section.
        assert_eq!(rocket_rate(&rocket_with_rate("[TAGame.MatchStatsExporter_TA]\r\nPort=49123\r\n", "2")), Some("2"));
        assert_eq!(rocket_with_rate("", "2"), "[TAGame.MatchStatsExporter_TA]\r\nPacketSendRate=2\r\n");

        let dir = std::env::temp_dir().join(format!("padloom-rocket-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("DefaultStatsAPI.ini");
        // Off: switched on, and put back as it was.
        std::fs::write(&file, shipped).unwrap();
        rocket_switch(&dir, true).unwrap();
        assert_eq!(rocket_rate(&std::fs::read_to_string(&file).unwrap()), Some("2"));
        rocket_switch(&dir, false).unwrap();
        assert_eq!(std::fs::read_to_string(&file).unwrap(), shipped);
        assert!(!dir.join(ROCKET_NOTE).exists());
        // Already on for another program: never touched, on or off.
        let theirs = shipped.replace("PacketSendRate=0", "PacketSendRate=60");
        std::fs::write(&file, &theirs).unwrap();
        rocket_switch(&dir, true).unwrap();
        rocket_switch(&dir, false).unwrap();
        assert_eq!(std::fs::read_to_string(&file).unwrap(), theirs);
        let _ = std::fs::remove_dir_all(&dir);
    }
    use serde_json::json;

    #[test]
    fn counter_strike_gives_your_side_first() {
        let state = |team: &str, watching: &str| json!({ "provider": { "appid": 730, "steamid": "1" }, "map": { "team_ct": { "score": 7 }, "team_t": { "score": 4 } }, "player": { "steamid": watching, "team": team } });
        let mut mine = None;
        let got = cs2_score(&state("T", "1"), &mut mine).unwrap();
        assert_eq!((got.score, got.line.as_str()), ([4, 7], "\u{1F7E7} T 4 \u{2013} 7 CT \u{1F7E6}"));
        // Watching an opponent after dying doesn't change whose side you are on.
        assert_eq!(cs2_score(&state("CT", "2"), &mut mine).unwrap().score, [4, 7]);
        assert_eq!(cs2_score(&state("CT", "1"), &mut mine).unwrap().score, [7, 4], "sides swap at half time");
        // Before your side is known the teams are shown in the game's own order.
        assert_eq!(cs2_score(&state("CT", "2"), &mut None).unwrap().line, "\u{1F7E6} CT 7 \u{2013} 4 T \u{1F7E7}");
        assert_eq!(cs2_score(&json!({ "provider": { "appid": 730 } }), &mut mine), None, "no match in the menus");
    }

    #[test]
    fn dota_gives_your_side_first() {
        let state = |team: &str| json!({ "map": { "radiant_score": 21, "dire_score": 30 }, "player": { "team_name": team } });
        assert_eq!(dota_score(&state("radiant")).unwrap().score, [21, 30]);
        let dire = dota_score(&state("dire")).unwrap();
        assert_eq!((dire.score, dire.line.as_str()), ([30, 21], "\u{1F7E5} Dire 30 \u{2013} 21 Radiant \u{1F7E9}"));
        assert_eq!(dota_score(&json!({})), None);
    }

    #[test]
    fn league_adds_up_each_teams_kills() {
        let p = |name: &str, team: &str, kills: u32| json!({ "riotIdGameName": name, "summonerName": name, "team": team, "scores": { "kills": kills } });
        let v = json!({ "activePlayer": { "riotIdGameName": "Me", "summonerName": "Me#EUW" }, "allPlayers": [p("Ally", "CHAOS", 3), p("me", "CHAOS", 5), p("Foe", "ORDER", 2), p("Foe2", "ORDER", 4)] });
        let got = league_score(&v).unwrap();
        assert_eq!((got.score, got.line.as_str()), ([8, 6], "\u{1F7E5} Red 8 \u{2013} 6 Blue \u{1F7E6}"));
        assert_eq!(league_score(&json!({ "activePlayer": { "summonerName": "Nobody" }, "allPlayers": [p("Foe", "ORDER", 2)] })), None);
    }

    #[test]
    fn a_request_is_read_whole_or_not_at_all() {
        let whole = b"POST / HTTP/1.1\r\nHost: x\r\ncontent-length: 7\r\n\r\n{\"a\":1}";
        assert_eq!(body_of(whole), Some(&b"{\"a\":1}"[..]));
        assert_eq!(body_of(&whole[..whole.len() - 2]), None, "still arriving");
        assert_eq!(body_of(b"GET / HTTP/1.1\r\n\r\n"), None, "nothing sent");
    }

    #[test]
    fn the_settings_file_points_at_this_pc_only() {
        let text = cfg_text(Game::Cs2, "abc123");
        assert!(text.contains("\"uri\" \"http://127.0.0.1:47821/\"") && text.contains("\"token\" \"abc123\"") && text.contains("\"player_id\" \"1\""));
        assert!(cfg_text(Game::Dota2, "t").contains("\"player\" \"1\""));
        assert_eq!(text.matches('{').count(), text.matches('}').count());
    }

    #[test]
    fn steam_libraries_are_read_from_its_list() {
        let vdf = "\"libraryfolders\"\n{\n\t\"0\"\n\t{\n\t\t\"path\"\t\t\"C:\\\\Program Files (x86)\\\\Steam\"\n\t}\n\t\"1\"\n\t{\n\t\t\"path\"\t\t\"D:\\\\SteamLibrary\"\n\t}\n}\n";
        assert_eq!(libraries(vdf), vec![PathBuf::from(r"C:\Program Files (x86)\Steam"), PathBuf::from(r"D:\SteamLibrary")]);
        assert_eq!(acf_value("\t\"installdir\"\t\t\"dota 2 beta\"\n", "installdir").as_deref(), Some("dota 2 beta"));
    }

    #[test]
    fn nothing_is_given_while_it_is_off() {
        ON.store(0, Ordering::Relaxed);
        put(Some(Live { score: [1, 2], line: String::new(), clock: None, training: false }));
        assert_eq!(current(), None);
    }
}
