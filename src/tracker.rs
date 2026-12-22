//! Rainbow Six Siege stats, from stats.cc.
//!
//! Padloom never holds the stats.cc key. It asks padloom.app, which holds the key, asks
//! stats.cc, and passes the answer back (worker/index.js). Answers are kept here for a few
//! minutes too, so moving between the tracker's tabs asks nothing twice. Everything is
//! finished matches and season totals: stats.cc has nothing about a match in progress.

use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const RELAY: &str = "https://padloom.app/api/r6";
/// Where a player's page is on stats.cc, for the credit's link.
pub const SITE: &str = "https://stats.cc";

/// How long an answer is shown before it is asked for again.
const FRESH: Duration = Duration::from_secs(5 * 60);
/// The game's own names and lists change only when the game gets new content.
const FRESH_CONFIG: Duration = Duration::from_secs(6 * 3600);
/// A problem is tried again sooner, but not at once: a look-up that fails mustn't be repeated every frame.
const FRESH_PROBLEM: Duration = Duration::from_secs(20);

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

#[derive(Default)]
struct State {
    kept: HashMap<String, (Instant, Result<Arc<Value>, String>)>,
    asking: HashSet<String>,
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

fn fetch(path: &str) -> Result<Value, String> {
    // Dev aid: PADLOOM_TRACKER_FILES names a folder of saved answers (profile.json, matches.json
    // and so on), read in place of asking, so a page can be drawn without the internet.
    if let Some(dir) = std::env::var_os("PADLOOM_TRACKER_FILES") {
        let file = ["config", "operators", "maps", "matches", "sessions", "summary", "leaderboard", "search"].into_iter().find(|n| path.contains(&format!("/{n}"))).unwrap_or(if path.starts_with("/match/") { "match" } else { "profile" });
        return std::fs::read(std::path::Path::new(&dir).join(format!("{file}.json"))).ok().and_then(|b| serde_json::from_slice(&b).ok()).ok_or_else(|| problem(404, ""));
    }
    let agent = ureq::AgentBuilder::new()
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
        .build();
    // Dev aid: PADLOOM_TRACKER_RELAY names another relay to ask, such as one on this PC.
    let relay = std::env::var("PADLOOM_TRACKER_RELAY").unwrap_or_else(|_| RELAY.to_string());
    match agent.get(&format!("{relay}{path}")).call() {
        Ok(r) => r.into_json::<Value>().map_err(|_| problem(500, "")),
        Err(ureq::Error::Status(status, r)) => {
            let kind = r.into_json::<Value>().ok().and_then(|v| v["kind"].as_str().map(str::to_string)).unwrap_or_default();
            Err(problem(status, &kind))
        }
        Err(e) => {
            if std::env::var_os("PADLOOM_SNAPSHOT_TRACKER").is_some() {
                eprintln!("tracker: {path}: {e}");
            }
            Err(problem(0, ""))
        }
    }
}

/// The answer to a question of the relay, such as `/profile/pc/Nordwind`. The first call
/// starts asking and says Loading; the window is drawn again when the answer is in.
pub fn get(ctx: &eframe::egui::Context, path: &str) -> Answer {
    let mut s = state();
    if let Some((at, kept)) = s.kept.get(path) {
        let fresh = match kept {
            Ok(_) if path == "/config" => FRESH_CONFIG,
            Ok(_) if path.starts_with("/match/") => Duration::from_secs(24 * 3600),
            Ok(_) => FRESH,
            Err(_) => FRESH_PROBLEM,
        };
        if at.elapsed() < fresh {
            return match kept {
                Ok(v) => Answer::Ready(v.clone()),
                Err(why) => Answer::Problem(why.clone()),
            };
        }
    }
    // Dev aid: a snapshot is one picture, so it waits for its answers.
    if std::env::var_os("PADLOOM_SNAPSHOT_TRACKER").is_some() {
        let got = fetch(path).map(Arc::new);
        s.kept.insert(path.to_string(), (Instant::now(), got.clone()));
        return got.map_or_else(Answer::Problem, Answer::Ready);
    }
    // While a newer answer is fetched, the one already shown stays.
    let shown = s.kept.get(path).and_then(|(_, k)| k.as_ref().ok().cloned());
    if s.asking.insert(path.to_string()) {
        let (path, ctx) = (path.to_string(), ctx.clone());
        let _ = std::thread::Builder::new().name("padloom-tracker".into()).spawn(move || {
            let got = fetch(&path).map(Arc::new);
            let mut s = state();
            s.asking.remove(&path);
            s.kept.insert(path, (Instant::now(), got));
            drop(s);
            ctx.request_repaint();
        });
    }
    shown.map_or(Answer::Loading, Answer::Ready)
}

/// Forgets what is kept about one player, so the next look asks again.
pub fn forget(profile_id: &str, platform: &str, username: &str) {
    let by_name = format!("/profile/{platform}/{username}").to_lowercase();
    state().kept.retain(|path, _| !path.contains(profile_id) && path.to_lowercase() != by_name);
}

/// Whether anything is being asked right now.
pub fn busy() -> bool {
    !state().asking.is_empty()
}

/// A name as an address takes it: Siege names are letters, digits, dots, dashes and underscores.
pub fn clean_name(name: &str) -> String {
    name.trim().chars().filter(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_')).take(32).collect()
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
}

impl Totals {
    pub fn win_rate(&self) -> f64 {
        share(self.wins, self.matches)
    }
    pub fn kd(&self) -> f64 {
        ratio(self.kills, self.deaths)
    }
    pub fn headshot_rate(&self) -> f64 {
        share(self.headshots, self.kills)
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
        t.headshots += n(&rec["headshots"]);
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

/// How long ago a time was: "12 min ago", "3 h ago", "5 days ago".
pub fn ago(stamp: &str) -> String {
    let now = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64);
    let Some(then) = seconds_of(stamp) else { return String::new() };
    let past = (now - then).max(0);
    match past {
        0..=89 => "just now".to_string(),
        90..=5399 => tf!("{} min ago", past / 60),
        5400..=129_599 => tf!("{} h ago", past / 3600),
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
        assert_eq!(clean_name("  Nord wind/../x "), "Nordwind..x");
        assert_eq!(clean_name("tiago.oiled-up_1"), "tiago.oiled-up_1");
    }

    #[test]
    fn problems_are_said_plainly() {
        assert!(problem(403, "profile_not_allowed").contains("allowed"));
        assert!(problem(404, "unknown_profile").contains("doesn't know"));
        assert!(problem(429, "quota_exceeded").contains("used up"));
        assert!(problem(0, "").contains("padloom.app"));
    }
}
