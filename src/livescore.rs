//! The score, read from the game itself, for the games that offer it officially:
//!
//! - Counter-Strike 2 and Dota 2 have Valve's "Game State Integration": a small settings file in
//!   the game's folder names an address on this PC, and the game sends its state there.
//! - League of Legends answers questions about the match in progress on this PC (port 2999).
//!
//! Nothing here looks inside a game: no memory is read and nothing is injected. A game with no
//! such feed keeps the score kept by hand. It is all off until switched on in the Discord page,
//! since switching it on writes that settings file into the games' folders.

use serde_json::Value;
use std::io::{Read, Write};
use std::path::PathBuf;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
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
}

impl Game {
    pub fn name(self) -> &'static str {
        match self {
            Game::Cs2 => "Counter-Strike 2",
            Game::Dota2 => "Dota 2",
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

static ON: AtomicBool = AtomicBool::new(false);
static LIVE: Mutex<Option<(Instant, Live)>> = Mutex::new(None);
static SETUP: Mutex<Vec<(Game, Setup)>> = Mutex::new(Vec::new());
static LISTENING: Mutex<Option<Result<(), String>>> = Mutex::new(None);
static LEAGUE_RUNNING: AtomicBool = AtomicBool::new(false);

/// The score the game last gave, as [yours, theirs], while it is still fresh.
pub fn current() -> Option<[u32; 2]> {
    if !ON.load(Ordering::Relaxed) {
        return None;
    }
    live().map(|l| l.score)
}

/// The same score written with the game's own teams and their colours, blue side first:
/// "🟦 CT 7 – 4 T 🟧 (you: T)".
pub fn current_line() -> Option<String> {
    live().map(|l| l.line)
}

fn live() -> Option<Live> {
    if !ON.load(Ordering::Relaxed) {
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
    line: String,
}

/// One team as its game shows it: a coloured square and its name.
type Team = (&'static str, &'static str);

/// Both teams in the order their game lists them, each beside its colour, and which is yours
/// when that is known.
fn teams(first: (Team, u32), second: (Team, u32), mine_first: Option<bool>) -> Live {
    let (((sq1, name1), n1), ((sq2, name2), n2)) = (first, second);
    let you = mine_first.map_or(String::new(), |f| format!(" (you: {})", if f { name1 } else { name2 }));
    Live { score: if mine_first == Some(false) { [n2, n1] } else { [n1, n2] }, line: format!("{sq1} {name1} {n1} \u{2013} {n2} {name2} {sq2}{you}") }
}

/// How each Valve game stands, and whether Padloom could open its listening address.
pub fn setup() -> (Vec<(Game, Setup)>, Option<String>) {
    (SETUP.lock().unwrap_or_else(|e| e.into_inner()).clone(), LISTENING.lock().unwrap_or_else(|e| e.into_inner()).clone().and_then(|r| r.err()))
}

/// Called every frame with the setting and the game that is running. Switching on writes the
/// settings files and starts listening; switching off takes the files away again.
pub fn sync(on: bool, game: Option<&str>) {
    LEAGUE_RUNNING.store(on && game.is_some_and(|g| g.eq_ignore_ascii_case("League of Legends")), Ordering::Relaxed);
    if ON.swap(on, Ordering::AcqRel) == on {
        return;
    }
    let _ = std::thread::Builder::new().name("padloom-live-score-setup".into()).spawn(move || {
        let found = if on { install() } else { uninstall() };
        *SETUP.lock().unwrap_or_else(|e| e.into_inner()) = found;
    });
    if on {
        static START: std::sync::Once = std::sync::Once::new();
        START.call_once(|| {
            let _ = std::thread::Builder::new().name("padloom-live-score".into()).spawn(listen);
            let _ = std::thread::Builder::new().name("padloom-league-score".into()).spawn(poll_league);
        });
    } else {
        put(None);
    }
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
        Game::Dota2 => "\"provider\" \"1\"\n        \"map\" \"1\"\n        \"player\" \"1\"",
        Game::Cs2 => "\"provider\" \"1\"\n        \"map\" \"1\"\n        \"player_id\" \"1\"",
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
    };
    let root = steam_root()?;
    let mut libs = vec![root.clone()];
    if let Ok(vdf) = std::fs::read_to_string(root.join("steamapps").join("libraryfolders.vdf")) {
        libs.extend(libraries(&vdf));
    }
    libs.iter().find_map(|lib| {
        let apps = lib.join("steamapps");
        let dir = acf_value(&std::fs::read_to_string(apps.join(format!("appmanifest_{app}.acf"))).ok()?, "installdir")?;
        let game_dir = apps.join("common").join(dir);
        game_dir.is_dir().then(|| sub.iter().fold(game_dir, |p, s| p.join(s)))
    })
}

fn install() -> Vec<(Game, Setup)> {
    let token = token();
    [Game::Cs2, Game::Dota2]
        .into_iter()
        .map(|g| {
            let state = match cfg_dir(g) {
                None => Setup::NotInstalled,
                Some(dir) => match std::fs::create_dir_all(&dir).and_then(|_| std::fs::write(dir.join(CFG_NAME), cfg_text(g, &token))) {
                    Ok(()) => Setup::Ready,
                    Err(e) => Setup::Failed(format!("couldn't write to {}: {e}", dir.display())),
                },
            };
            (g, state)
        })
        .collect()
}

/// Takes Padloom's settings file out of the games' folders. Only ever that one file.
fn uninstall() -> Vec<(Game, Setup)> {
    for g in [Game::Cs2, Game::Dota2] {
        if let Some(dir) = cfg_dir(g) {
            let _ = std::fs::remove_file(dir.join(CFG_NAME));
        }
    }
    Vec::new()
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
            *LISTENING.lock().unwrap_or_else(|e| e.into_inner()) = Some(Err(format!("couldn't listen on this PC's port {PORT}: {e}")));
            return;
        }
    };
    *LISTENING.lock().unwrap_or_else(|e| e.into_inner()) = Some(Ok(()));
    let token = token();
    let mut mine = None;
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
        if !ON.load(Ordering::Relaxed) {
            continue;
        }
        let Some(v) = body_of(&raw).and_then(|b| serde_json::from_slice::<Value>(b).ok()) else { continue };
        if v["auth"]["token"].as_str() != Some(token.as_str()) {
            continue;
        }
        let score = match v["provider"]["appid"].as_u64() {
            Some(730) => cs2_score(&v, &mut mine),
            Some(570) => dota_score(&v),
            _ => continue,
        };
        // In the menus there is no match, and so no score.
        put(score);
    }
}

// ---- League of Legends ----

/// The score in League's match data (each team's kills), as [yours, theirs].
fn league_score(v: &Value) -> Option<Live> {
    let players = v["allPlayers"].as_array()?;
    let me = &v["activePlayer"];
    let names = |p: &Value| -> Vec<String> {
        ["riotId", "riotIdGameName", "summonerName"].iter().filter_map(|k| p[*k].as_str()).filter(|s| !s.is_empty()).map(|s| s.to_lowercase()).collect()
    };
    let mine = names(me);
    let my_team = players.iter().find(|p| names(p).iter().any(|n| mine.contains(n))).and_then(|p| p["team"].as_str())?;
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
    loop {
        std::thread::sleep(Duration::from_secs(5));
        if !ON.load(Ordering::Relaxed) || !LEAGUE_RUNNING.load(Ordering::Relaxed) {
            continue;
        }
        // No answer means no match is being played: the score runs out by itself.
        if let Some(score) = agent.get("https://127.0.0.1:2999/liveclientdata/allgamedata").call().ok().and_then(|r| r.into_json::<Value>().ok()).and_then(|v| league_score(&v)) {
            put(Some(score));
        }
    }
}

/// Dev aid (--live-score-paths): where each game's settings file would go.
pub fn describe() -> String {
    [Game::Cs2, Game::Dota2].into_iter().map(|g| format!("{}: {}", g.name(), cfg_dir(g).map_or("not installed".to_string(), |d| d.join(CFG_NAME).display().to_string()))).collect::<Vec<_>>().join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn counter_strike_gives_your_side_first() {
        let state = |team: &str, watching: &str| json!({ "provider": { "appid": 730, "steamid": "1" }, "map": { "team_ct": { "score": 7 }, "team_t": { "score": 4 } }, "player": { "steamid": watching, "team": team } });
        let mut mine = None;
        let got = cs2_score(&state("T", "1"), &mut mine).unwrap();
        assert_eq!((got.score, got.line.as_str()), ([4, 7], "\u{1F7E6} CT 7 \u{2013} 4 T \u{1F7E7} (you: T)"));
        // Watching an opponent after dying doesn't change whose side you are on.
        assert_eq!(cs2_score(&state("CT", "2"), &mut mine).unwrap().score, [4, 7]);
        assert_eq!(cs2_score(&state("CT", "1"), &mut mine).unwrap().score, [7, 4], "sides swap at half time");
        // Before your side is known the teams are still shown, with no "you".
        assert_eq!(cs2_score(&state("CT", "2"), &mut None).unwrap().line, "\u{1F7E6} CT 7 \u{2013} 4 T \u{1F7E7}");
        assert_eq!(cs2_score(&json!({ "provider": { "appid": 730 } }), &mut mine), None, "no match in the menus");
    }

    #[test]
    fn dota_gives_your_side_first() {
        let state = |team: &str| json!({ "map": { "radiant_score": 21, "dire_score": 30 }, "player": { "team_name": team } });
        assert_eq!(dota_score(&state("radiant")).unwrap().score, [21, 30]);
        let dire = dota_score(&state("dire")).unwrap();
        assert_eq!((dire.score, dire.line.as_str()), ([30, 21], "\u{1F7E9} Radiant 21 \u{2013} 30 Dire \u{1F7E5} (you: Dire)"));
        assert_eq!(dota_score(&json!({})), None);
    }

    #[test]
    fn league_adds_up_each_teams_kills() {
        let p = |name: &str, team: &str, kills: u32| json!({ "riotIdGameName": name, "summonerName": name, "team": team, "scores": { "kills": kills } });
        let v = json!({ "activePlayer": { "riotIdGameName": "Me", "summonerName": "Me#EUW" }, "allPlayers": [p("Ally", "CHAOS", 3), p("me", "CHAOS", 5), p("Foe", "ORDER", 2), p("Foe2", "ORDER", 4)] });
        let got = league_score(&v).unwrap();
        assert_eq!((got.score, got.line.as_str()), ([8, 6], "\u{1F7E6} Blue 6 \u{2013} 8 Red \u{1F7E5} (you: Red)"));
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
        ON.store(false, Ordering::Relaxed);
        put(Some(Live { score: [1, 2], line: String::new() }));
        assert_eq!(current(), None);
    }
}
