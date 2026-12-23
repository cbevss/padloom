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
        let file = ["config", "operators", "maps", "matches", "sessions", "summary", "leaderboard", "distribution", "search"].into_iter().find(|n| path.contains(&format!("/{n}"))).unwrap_or(if path.starts_with("/match/") { "match" } else { "profile" });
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
            // How many stand in each rank is worked out anew only now and then.
            Ok(_) if path == "/config" || path.starts_with("/distribution/") => FRESH_CONFIG,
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

// ---- the card after a match ----

/// Whose matches to watch for; none when the card is off or no player is given.
static WATCH: Mutex<Option<(String, String)>> = Mutex::new(None);
static WATCHING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
/// How often stats.cc is asked for a new match while Siege runs. Each ask counts against
/// Padloom's daily allowance there, so it is no more often than a match can end.
const LOOK_EVERY: Duration = Duration::from_secs(4 * 60);
/// How long after Siege shuts the last match is still waited for.
const LINGER: Duration = Duration::from_secs(8 * 60);

/// Told the setting, every so often: starts the watching the first time it is wanted.
pub fn watch(cfg: &crate::model::TrackerCfg) {
    let wanted = cfg.card && !cfg.username.is_empty();
    let mut w = WATCH.lock().unwrap_or_else(|e| e.into_inner());
    let same = match (&*w, wanted) {
        (Some((p, u)), true) => *p == cfg.platform && *u == cfg.username,
        (None, false) => true,
        _ => false,
    };
    if !same {
        *w = wanted.then(|| (cfg.platform.clone(), cfg.username.clone()));
    }
    if wanted && !WATCHING.swap(true, std::sync::atomic::Ordering::AcqRel) {
        let _ = std::thread::Builder::new().name("padloom-siege".into()).spawn(follow);
    }
}

fn follow() {
    let mut config: Option<Value> = None;
    // The player whose profile id is known, and the newest match seen for them.
    let mut known: Option<((String, String), String)> = None;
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
            newest = None;
            known = fetch(&format!("/profile/{}/{}", who.0, who.1)).ok().and_then(|p| p["id"].as_str().map(|id| (who.clone(), id.to_string())));
        }
        let Some((_, id)) = &known else { continue };
        let Ok(list) = fetch(&format!("/profile/{id}/matches?limit=20")) else { continue };
        let Some(latest) = list[0]["id"].as_str() else { continue };
        // The first look only notes where things stand; a match that is new after it gets the card.
        if newest.as_deref().is_some_and(|seen| seen != latest) {
            if config.is_none() {
                config = fetch("/config").ok();
            }
            show_card(config.as_ref(), &list[0]);
            forget(id, &who.0, &who.1);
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

/// The card for one match of a player's list, in the Tracker tab's colours.
pub fn card_of(config: Option<&Value>, m: &Value) -> crate::toast::Card {
    use crate::lang::tr;
    const TEXT: [u8; 3] = [0xEE, 0xF2, 0xF8];
    const MUTED: [u8; 3] = [0x98, 0xA5, 0xBA];
    const GOOD: [u8; 3] = [0x35, 0xD6, 0x9B];
    const BAD: [u8; 3] = [0xFF, 0x5E, 0x6E];
    const GOLD: [u8; 3] = [0xFF, 0xC4, 0x4D];
    const BLUE: [u8; 3] = [0x3D, 0xB4, 0xFF];
    let me = &m["player_summary"];
    let g = |k: &str| n(&me[k]);
    let outcome = me["outcome"].as_str().unwrap_or("");
    let accent = match outcome {
        "win" => GOOD,
        "loss" => BAD,
        _ => MUTED,
    };
    let team = (me["team"].as_u64().unwrap_or(0) as usize).min(1);
    let mut card = crate::toast::Card {
        accent,
        outcome: name(config, "profile_match_outcomes", outcome).to_uppercase(),
        score: format!("{} \u{2013} {}", n(&m["scores"][team]), n(&m["scores"][1 - team])),
        map: name(config, "maps", m["map"].as_str().unwrap_or("")),
        playlist: name(config, "playlists", m["playlist"].as_str().unwrap_or("")),
        credit: tf!("Powered by stats.cc"),
        art: card_art(m),
        ..Default::default()
    };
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
    let kd = ratio(g("kills"), g("deaths"));
    let clutches: f64 = (1..=5).map(|i| g(&format!("clutch_1v{i}_wins"))).sum();
    let figure = |label: &str, value: String, colour: [u8; 3]| (tr(label).to_string(), value, colour);
    card.figures = vec![
        figure("Kills", count(g("kills")), TEXT),
        figure("Deaths", count(g("deaths")), TEXT),
        figure("Assists", count(g("assists")), TEXT),
        figure("K/D", format!("{kd:.2}"), if kd >= 1.2 { GOOD } else if kd >= 0.8 { TEXT } else { BAD }),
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

/// Puts the card for a match on screen.
pub fn show_card(config: Option<&Value>, m: &Value) {
    crate::toast::card(card_of(config, m), Duration::from_secs(12));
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
