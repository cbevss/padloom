//! Discord Rich Presence: what shows under your name on Discord while Padloom runs. Either the
//! game you are playing (with its score), or a status of your own making.
//!
//! Padloom talks to the Discord app on this PC over its local pipe, and to nothing else. What
//! shows as the title ("Playing ...") is the name of the Discord application whose ID is used.

use crate::model::{ActivityKind, DiscordCfg, PresenceMode, StatusCfg};
use serde_json::{Value, json};
use std::io::{Read, Write};
use std::sync::Mutex;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// Padloom's own Discord application, for "playing a game with Padloom": its name is the title
/// people see. An Application ID is public, not a secret.
pub const PADLOOM_APP_ID: &str = "1584395015256412223";
/// Where a Discord application is made.
pub const PORTAL: &str = "https://discord.com/developers/applications";
const LOGO: &str = "https://raw.githubusercontent.com/cbevss/padloom/main/assets/padloom-icon.png";
/// Always the newest release, whichever that is when the button is pressed.
const DOWNLOAD: &str = "https://github.com/cbevss/padloom/releases/latest";

/// What Discord is asked to show.
#[derive(Clone, PartialEq, Debug, Default)]
pub struct Activity {
    pub kind: ActivityKind,
    pub details: Option<String>,
    pub state: Option<String>,
    pub large_image: Option<String>,
    pub large_text: Option<String>,
    pub small_image: Option<String>,
    pub small_text: Option<String>,
    /// When it began, in seconds since 1970: Discord counts up from it.
    pub start: Option<u64>,
    pub buttons: Vec<(String, String)>,
}

/// What can be written into a line with braces: {game}, {score}, {mine}, {theirs}, {profile}.
pub struct Vars<'a> {
    pub game: Option<&'a str>,
    /// Yours, then theirs: from the game itself, or read off the screen. None until one is read.
    pub score: Option<[u32; 2]>,
    /// The score as the game itself gives it, with its teams and their colours, when it does.
    pub score_line: Option<String>,
    /// The game's own clock, read off the screen, when it is to be shown.
    pub clock: Option<crate::screenscore::Clock>,
    pub profile: &'a str,
}

/// The game's clock as a status says it: "4:12", or "Overtime +0:32".
pub fn clock_text(c: crate::screenscore::Clock) -> String {
    if c.overtime { format!("Overtime {}", c.text()) } else { c.text() }
}

pub fn score_text(score: [u32; 2]) -> String {
    format!("{} \u{2013} {}", score[0], score[1])
}

/// A score read off the screen with each team's coloured square beside its number, yours first:
/// "🟦 3 – 1 🟧". None when no colour is chosen.
pub fn colour_line(cfg: &StatusCfg, score: [u32; 2]) -> Option<String> {
    let (mine, theirs) = (cfg.my_colour.square(), cfg.their_colour.square());
    if mine.is_none() && theirs.is_none() {
        return None;
    }
    Some(format!("{}{} \u{2013} {}{}", mine.map_or(String::new(), |s| format!("{s} ")), score[0], score[1], theirs.map_or(String::new(), |s| format!(" {s}"))))
}

pub fn fill(text: &str, v: &Vars) -> String {
    text.replace("{game}", v.game.unwrap_or("")).replace("{score}", &v.score_line.clone().unwrap_or_else(|| score_text(v.score.unwrap_or_default()))).replace("{mine}", &v.score.unwrap_or_default()[0].to_string()).replace("{theirs}", &v.score.unwrap_or_default()[1].to_string()).replace("{time}", &v.clock.map(clock_text).unwrap_or_default()).replace("{profile}", v.profile)
}

/// A line as Discord takes it: trimmed, no longer than `max`, and nothing at all under `min`.
fn clip(text: &str, min: usize, max: usize) -> Option<String> {
    let t: String = text.trim().chars().take(max).collect();
    (t.chars().count() >= min).then_some(t)
}

/// Whether a button's link is one Discord will take.
pub fn link_ok(url: &str) -> bool {
    let u = url.trim();
    (u.starts_with("https://") || u.starts_with("http://")) && u.len() > 10 && u.len() <= 512 && !u.contains(char::is_whitespace)
}

/// The application ID in use, and why not if there is none.
pub fn app_id(cfg: &StatusCfg) -> Option<String> {
    let own = cfg.app_id.trim();
    let id = if cfg.mode == PresenceMode::Game && !PADLOOM_APP_ID.is_empty() { PADLOOM_APP_ID } else { own };
    (id.len() >= 15 && id.len() <= 22 && id.chars().all(|c| c.is_ascii_digit())).then(|| id.to_string())
}

/// What to show for these settings right now; None shows nothing. `since` is when the game or
/// status began.
pub fn activity_at(cfg: &StatusCfg, v: &Vars, since: u64) -> Option<(String, Activity)> {
    let id = app_id(cfg)?;
    let act = match cfg.mode {
        PresenceMode::Game => {
            if v.game.is_none() && cfg.only_in_game {
                return None;
            }
            Activity {
                kind: ActivityKind::Playing,
                details: clip(&v.game.map_or("Not in a game".to_string(), |g| format!("{g} with Padloom")), 2, 128),
                state: if cfg.show_score && v.game.is_some() {
                    let score = v.score_line.clone().or_else(|| v.score.map(|s| colour_line(cfg, s).unwrap_or_else(|| format!("Score: {}", score_text(s)))));
                    // The game's clock goes after the score, or stands alone until one is read.
                    match (score, v.clock.filter(|_| cfg.show_game_clock).map(clock_text)) {
                        (Some(s), Some(c)) => clip(&format!("{s} \u{00B7} {c}"), 2, 128),
                        (s, c) => s.or(c),
                    }
                } else {
                    None
                },
                large_image: Some(LOGO.to_string()),
                large_text: Some("Padloom".to_string()),
                start: cfg.show_time.then_some(since),
                // Always there: it is how people who see the status find Padloom.
                buttons: vec![("Download Padloom".to_string(), DOWNLOAD.to_string())],
                ..Default::default()
            }
        }
        PresenceMode::Custom => {
            let c = &cfg.custom;
            let large_image = clip(&fill(&c.large_image, v), 1, 300);
            Activity {
                kind: c.kind,
                details: clip(&fill(&c.details, v), 2, 128),
                state: clip(&fill(&c.state, v), 2, 128),
                large_text: large_image.as_ref().and_then(|_| clip(&fill(&c.large_text, v), 2, 128)),
                // Discord shows the small picture on the corner of the large one, never alone.
                small_image: large_image.as_ref().and_then(|_| clip(&c.small_image, 1, 300)),
                small_text: large_image.as_ref().and_then(|_| clip(&fill(&c.small_text, v), 2, 128)),
                large_image,
                start: c.show_time.then_some(since),
                buttons: c.buttons.iter().filter(|b| link_ok(&b.url)).filter_map(|b| Some((clip(&fill(&b.label, v), 1, 32)?, b.url.trim().to_string()))).collect(),
            }
        }
    };
    Some((id, act))
}

/// The command that sets (or, with None, clears) the activity.
pub fn payload(a: Option<&Activity>, pid: u32, nonce: u64) -> Value {
    let activity = a.map(|a| {
        let mut o = json!({ "type": a.kind.code() });
        let mut put = |key: &str, v: &Option<String>| {
            if let Some(v) = v {
                o[key] = json!(v);
            }
        };
        put("details", &a.details);
        put("state", &a.state);
        let mut assets = json!({});
        for (key, v) in [("large_image", &a.large_image), ("large_text", &a.large_text), ("small_image", &a.small_image), ("small_text", &a.small_text)] {
            if let Some(v) = v {
                assets[key] = json!(v);
            }
        }
        if assets.as_object().is_some_and(|m| !m.is_empty()) {
            o["assets"] = assets;
        }
        if let Some(s) = a.start {
            o["timestamps"] = json!({ "start": s * 1000 });
        }
        if !a.buttons.is_empty() {
            o["buttons"] = a.buttons.iter().take(2).map(|(label, url)| json!({ "label": label, "url": url })).collect();
        }
        o
    });
    json!({ "cmd": "SET_ACTIVITY", "args": { "pid": pid, "activity": activity }, "nonce": nonce.to_string() })
}

/// One message on Discord's pipe: what it is, how long, then the JSON.
fn frame(op: u32, body: &Value) -> Vec<u8> {
    let text = body.to_string();
    let mut out = Vec::with_capacity(8 + text.len());
    out.extend_from_slice(&op.to_le_bytes());
    out.extend_from_slice(&(text.len() as u32).to_le_bytes());
    out.extend_from_slice(text.as_bytes());
    out
}

fn read_frame(pipe: &mut std::fs::File) -> std::io::Result<(u32, Value)> {
    let mut head = [0u8; 8];
    pipe.read_exact(&mut head)?;
    let (op, len) = (u32::from_le_bytes([head[0], head[1], head[2], head[3]]), u32::from_le_bytes([head[4], head[5], head[6], head[7]]) as usize);
    if len > 1 << 20 {
        return Err(std::io::Error::other("reply too long"));
    }
    let mut body = vec![0u8; len];
    pipe.read_exact(&mut body)?;
    Ok((op, serde_json::from_slice(&body).unwrap_or(Value::Null)))
}

// ---- When the thing shown began ----

static SINCE: Mutex<(String, u64)> = Mutex::new((String::new(), 0));

fn now_secs() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

/// What to show right now, by the settings of the game running. The clock starts again when the
/// game (or the mode) changes.
pub fn activity(cfg: &DiscordCfg, v: &Vars) -> Option<(String, Activity)> {
    if !cfg.enabled {
        return None;
    }
    let cfg = cfg.of(v.game);
    let key = match cfg.mode {
        PresenceMode::Game => format!("game:{}", v.game.unwrap_or("")),
        // Games that share a status keep its clock going from one to the next.
        PresenceMode::Custom => format!("own:{}", cfg.game),
    };
    let mut since = SINCE.lock().unwrap_or_else(|e| e.into_inner());
    if since.0 != key || since.1 == 0 {
        *since = (key, now_secs());
    }
    activity_at(cfg, v, since.1)
}

/// The same for a game that isn't running, to show how it will look: as if some minutes in. The
/// clock of what is really showing is left alone.
pub fn example(cfg: &StatusCfg, v: &Vars) -> Option<(String, Activity)> {
    activity_at(cfg, v, now_secs().saturating_sub(754))
}

// ---- The connection ----

/// How things stand with Discord, for the page to say.
#[derive(Clone, PartialEq, Debug, Default)]
pub enum Link {
    #[default]
    Off,
    /// The Discord app isn't running on this PC (or isn't answering).
    NoDiscord,
    /// Connected; the name is the Discord account's.
    Connected(String),
    /// Discord said no, in its own words.
    Refused(String),
}

static WANT: Mutex<Option<(String, Activity)>> = Mutex::new(None);
static LINK: Mutex<Link> = Mutex::new(Link::Off);
static START: std::sync::Once = std::sync::Once::new();

pub fn link() -> Link {
    LINK.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

fn set_link(l: Link) {
    *LINK.lock().unwrap_or_else(|e| e.into_inner()) = l;
}

/// Tells the connection what should show from now on. None takes the status down.
pub fn set(want: Option<(String, Activity)>) {
    let wanted = want.is_some();
    *WANT.lock().unwrap_or_else(|e| e.into_inner()) = want;
    if wanted {
        START.call_once(|| {
            std::thread::Builder::new().name("padloom-discord".into()).spawn(run).ok();
        });
    }
}

/// The account as Discord writes it: its @username, never the display name (which anyone can
/// share). Accounts still on the old kind of name keep their number.
fn handle(user: &Value) -> String {
    match (user["username"].as_str().filter(|n| !n.is_empty()), user["discriminator"].as_str()) {
        (Some(name), Some(tag)) if tag != "0" && !tag.is_empty() => format!("{name}#{tag}"),
        (Some(name), _) => format!("@{name}"),
        (None, _) => user["global_name"].as_str().unwrap_or("your account").to_string(),
    }
}

/// Opens Discord's pipe and says hello. Ok gives the account's name.
fn connect(id: &str) -> Result<(std::fs::File, String), Link> {
    for n in 0..10 {
        let Ok(mut pipe) = std::fs::OpenOptions::new().read(true).write(true).open(format!(r"\\.\pipe\discord-ipc-{n}")) else { continue };
        if pipe.write_all(&frame(0, &json!({ "v": 1, "client_id": id }))).is_err() {
            continue;
        }
        return match read_frame(&mut pipe) {
            Ok((1, v)) if v["evt"] == "READY" => {
                Ok((pipe, handle(&v["data"]["user"])))
            }
            Ok((_, v)) => Err(Link::Refused(v["message"].as_str().or_else(|| v["data"]["message"].as_str()).unwrap_or("Discord refused the Application ID").to_string())),
            Err(_) => Err(Link::NoDiscord),
        };
    }
    Err(Link::NoDiscord)
}

/// How often an unchanged status is sent again, which is also how soon a restarted Discord is noticed.
const AGAIN_EVERY: Duration = Duration::from_secs(15);

fn run() {
    let mut pipe: Option<(String, std::fs::File, String)> = None;
    let mut sent: Option<Activity> = None;
    let mut last_try: Option<Instant> = None;
    let mut last_send: Option<Instant> = None;
    let mut nonce = 0u64;
    loop {
        std::thread::sleep(Duration::from_millis(500));
        let want = WANT.lock().unwrap_or_else(|e| e.into_inner()).clone();
        let Some((id, act)) = want else {
            // Closing the pipe takes the status down.
            if pipe.take().is_some() || link() != Link::Off {
                set_link(Link::Off);
            }
            sent = None;
            continue;
        };
        if pipe.as_ref().is_some_and(|p| p.0 != id) {
            pipe = None;
            sent = None;
        }
        if pipe.is_none() {
            if last_try.is_some_and(|t| t.elapsed() < Duration::from_secs(5)) {
                continue;
            }
            last_try = Some(Instant::now());
            match connect(&id) {
                Ok((f, user)) => {
                    set_link(Link::Connected(user.clone()));
                    pipe = Some((id.clone(), f, user));
                }
                Err(l) => {
                    set_link(l);
                    continue;
                }
            }
        }
        // Discord takes a few changes a minute and no more, so they are spaced out. A status that
        // hasn't changed is still sent again now and then: when Discord restarts (it does to update
        // itself) the pipe dies without a word, and writing to it is the only way to find out.
        // Without this the status stayed gone until Padloom was restarted.
        let since_send = last_send.map(|t| t.elapsed());
        let unchanged = sent.as_ref() == Some(&act);
        if since_send.is_some_and(|t| t < Duration::from_secs(4)) || (unchanged && since_send.is_some_and(|t| t < AGAIN_EVERY)) {
            continue;
        }
        let Some((_, f, user)) = pipe.as_mut() else { continue };
        nonce += 1;
        last_send = Some(Instant::now());
        let reply = f.write_all(&frame(1, &payload(Some(&act), std::process::id(), nonce))).and_then(|_| read_frame(f));
        match reply {
            Ok((1, v)) if v["evt"] == "ERROR" => {
                set_link(Link::Refused(v["data"]["message"].as_str().unwrap_or("Discord didn't take the status").to_string()));
                sent = Some(act);
            }
            Ok((1, _)) => {
                set_link(Link::Connected(user.clone()));
                sent = Some(act);
            }
            _ => {
                // Discord was closed: wait for it to come back.
                pipe = None;
                sent = None;
                set_link(Link::NoDiscord);
            }
        }
    }
}

/// For `--discord-test`: puts the game status up for a few seconds and says how Discord took it.
pub fn test_run(secs: u64) -> String {
    let Some(want) = activity_at(&StatusCfg::default(), &Vars { game: Some("Padloom test"), score: Some([3, 1]), score_line: None, clock: None, profile: "" }, now_secs()) else { return "nothing to show".into() };
    set(Some(want));
    let mut seen = Vec::new();
    for _ in 0..secs * 2 {
        std::thread::sleep(Duration::from_millis(500));
        let l = link();
        if seen.last() != Some(&l) {
            seen.push(l);
        }
    }
    set(None);
    std::thread::sleep(Duration::from_millis(1200));
    format!("{seen:?}, then {:?}", link())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::PresenceButton;

    const ID: &str = "123456789012345678";

    fn vars(game: Option<&'static str>) -> Vars<'static> {
        Vars { game, score: Some([3, 1]), score_line: None, clock: None, profile: "Desktop" }
    }

    fn game_cfg() -> StatusCfg {
        StatusCfg { app_id: ID.into(), ..Default::default() }
    }

    #[test]
    fn a_game_shows_with_its_score() {
        let (id, a) = activity_at(&game_cfg(), &vars(Some("Rocket League")), 1000).unwrap();
        assert_eq!(id, PADLOOM_APP_ID);
        assert_eq!((a.details.as_deref(), a.state.as_deref(), a.start), (Some("Rocket League with Padloom"), Some("Score: 3 \u{2013} 1"), Some(1000)));
        assert_eq!(a.kind, ActivityKind::Playing);
        // The download button is there unless switched off, and goes to the latest release.
        assert_eq!(a.buttons, vec![("Download Padloom".to_string(), "https://github.com/cbevss/padloom/releases/latest".to_string())]);
        let plain = StatusCfg { show_score: false, show_time: false, only_in_game: false, ..game_cfg() };
        assert_eq!(activity_at(&plain, &vars(None), 0).unwrap().1.buttons.len(), 1, "the download button is there whatever is switched off");
        // Without the score, and without the clock.
        let a = activity_at(&StatusCfg { show_score: false, show_time: false, ..game_cfg() }, &vars(Some("Rocket League")), 1000).unwrap().1;
        assert_eq!((a.state, a.start), (None, None));
    }

    #[test]
    fn nothing_shows_when_it_is_off_has_no_id_or_no_game() {
        assert!(activity(&DiscordCfg::default(), &vars(Some("X Game"))).is_none());
        // A status of your own needs your own application; the game one has Padloom's.
        assert!(activity_at(&StatusCfg { mode: PresenceMode::Custom, app_id: "abc".into(), ..game_cfg() }, &vars(Some("X Game")), 0).is_none());
        assert!(activity_at(&StatusCfg { app_id: String::new(), ..game_cfg() }, &vars(Some("X Game")), 0).is_some());
        assert!(activity_at(&game_cfg(), &vars(None), 0).is_none());
        // Asked to show outside games too, it says so.
        let a = activity_at(&StatusCfg { only_in_game: false, ..game_cfg() }, &vars(None), 0).unwrap().1;
        assert_eq!((a.details.as_deref(), a.state), (Some("Not in a game"), None));
    }

    #[test]
    fn a_status_of_your_own_is_sent_as_written() {
        let mut cfg = StatusCfg { mode: PresenceMode::Custom, ..game_cfg() };
        cfg.custom.kind = ActivityKind::Competing;
        cfg.custom.details = "Ranked in {game}".into();
        cfg.custom.state = "{mine} wins, {theirs} losses".into();
        cfg.custom.large_image = "https://example.com/me.png".into();
        cfg.custom.large_text = "My picture".into();
        cfg.custom.buttons = [PresenceButton { label: "My channel".into(), url: "https://example.com/me".into() }, PresenceButton { label: "Broken".into(), url: "example.com".into() }];
        let a = activity_at(&cfg, &vars(Some("Siege")), 5).unwrap().1;
        assert_eq!((a.details.as_deref(), a.state.as_deref()), (Some("Ranked in Siege"), Some("3 wins, 1 losses")));
        // A button without a proper link is left out, never sent broken.
        assert_eq!(a.buttons, vec![("My channel".to_string(), "https://example.com/me".to_string())]);
        let p = payload(Some(&a), 42, 7);
        assert_eq!((p["cmd"].as_str(), p["args"]["pid"].as_u64(), p["nonce"].as_str()), (Some("SET_ACTIVITY"), Some(42), Some("7")));
        let act = &p["args"]["activity"];
        assert_eq!((act["type"].as_u64(), act["timestamps"]["start"].as_u64()), (Some(5), Some(5000)));
        assert_eq!((act["assets"]["large_image"].as_str(), act["assets"]["large_text"].as_str()), (Some("https://example.com/me.png"), Some("My picture")));
        assert_eq!(act["buttons"][0]["label"], "My channel");
        assert!(act["assets"].get("small_image").is_none());
    }

    #[test]
    fn lines_discord_would_refuse_are_left_out() {
        let mut cfg = StatusCfg { mode: PresenceMode::Custom, ..game_cfg() };
        cfg.custom.details = " x ".into();
        cfg.custom.state = "y".repeat(300);
        cfg.custom.small_image = "badge".into();
        let a = activity_at(&cfg, &vars(None), 0).unwrap().1;
        // One letter is too short; a long line is cut; a small picture needs a large one.
        assert_eq!((a.details.clone(), a.state.as_ref().map(|s| s.len()), a.small_image.clone()), (None, Some(128), None));
        let p = payload(Some(&a), 1, 1);
        assert!(p["args"]["activity"].get("assets").is_none() && p["args"]["activity"].get("buttons").is_none());
        // Taking the status down sends no activity at all.
        assert!(payload(None, 1, 2)["args"]["activity"].is_null());
        assert!(link_ok("https://twitch.tv/me") && !link_ok("twitch.tv/me") && !link_ok("https://a b.com/x"));
    }

    #[test]
    fn a_message_is_its_kind_its_length_and_its_text() {
        let f = frame(1, &json!({ "a": 1 }));
        assert_eq!(&f[..8], &[1, 0, 0, 0, 7, 0, 0, 0]);
        assert_eq!(&f[8..], br#"{"a":1}"#);
    }

    #[test]
    fn teams_with_colours_show_them_beside_their_scores() {
        let game = vars(Some("Rocket League"));
        let cfg = StatusCfg { my_colour: crate::model::TeamColour::Blue, their_colour: crate::model::TeamColour::Orange, ..game_cfg() };
        assert_eq!(activity_at(&cfg, &game, 0).unwrap().1.state.as_deref(), Some("\u{1F7E6} 3 \u{2013} 1 \u{1F7E7}"));
        let one = StatusCfg { their_colour: crate::model::TeamColour::None, ..cfg.clone() };
        assert_eq!(activity_at(&one, &game, 0).unwrap().1.state.as_deref(), Some("\u{1F7E6} 3 \u{2013} 1"));
        // What the game itself says comes before anything read off the screen.
        let live = Vars { score_line: Some("\u{1F7E7} T 4 \u{2013} 7 CT \u{1F7E6}".into()), ..vars(Some("Counter-Strike 2")) };
        assert_eq!(activity_at(&cfg, &live, 0).unwrap().1.state.as_deref(), Some("\u{1F7E7} T 4 \u{2013} 7 CT \u{1F7E6}"));
        assert_eq!(fill("Now {score}", &live), "Now \u{1F7E7} T 4 \u{2013} 7 CT \u{1F7E6}");
    }

    #[test]
    fn the_account_is_shown_by_its_username() {
        assert_eq!(handle(&json!({ "username": "pad", "global_name": "Pad Loom", "discriminator": "0" })), "@pad");
        assert_eq!(handle(&json!({ "username": "pad", "discriminator": "0042" })), "pad#0042");
        assert_eq!(handle(&json!({ "global_name": "Pad Loom" })), "Pad Loom");
        assert_eq!(handle(&json!({})), "your account");
    }

    #[test]
    fn the_games_clock_follows_the_score_when_it_is_wanted() {
        use crate::screenscore::Clock;
        let with = |c: Clock| Vars { clock: Some(c), ..vars(Some("Rocket League")) };
        let on = StatusCfg { show_game_clock: true, ..game_cfg() };
        let state = |cfg: &StatusCfg, v: &Vars| activity_at(cfg, v, 1000).unwrap().1.state;
        assert_eq!(state(&on, &with(Clock { secs: 252, overtime: false })).as_deref(), Some("Score: 3 \u{2013} 1 \u{00B7} 4:12"));
        assert_eq!(state(&on, &with(Clock { secs: 32, overtime: true })).as_deref(), Some("Score: 3 \u{2013} 1 \u{00B7} Overtime +0:32"));
        // Switched off, or with no clock read, the score stands alone; with no score, the clock does.
        assert_eq!(state(&game_cfg(), &with(Clock { secs: 252, overtime: false })).as_deref(), Some("Score: 3 \u{2013} 1"));
        assert_eq!(state(&on, &vars(Some("Rocket League"))).as_deref(), Some("Score: 3 \u{2013} 1"));
        assert_eq!(state(&on, &Vars { score: None, ..with(Clock { secs: 5, overtime: false }) }).as_deref(), Some("0:05"));
        assert_eq!(fill("{time} left", &with(Clock { secs: 61, overtime: false })), "1:01 left");
    }

    #[test]
    fn no_score_line_shows_until_a_score_is_read() {
        let unread = Vars { score: None, ..vars(Some("Rocket League")) };
        assert_eq!(activity_at(&game_cfg(), &unread, 0).unwrap().1.state, None);
        assert_eq!(fill("{mine} to {theirs}, {score}", &unread), "0 to 0, 0 \u{2013} 0");
    }

    #[test]
    fn each_game_shows_by_its_own_settings() {
        let mut cfg = DiscordCfg { enabled: true, ..Default::default() };
        cfg.of_mut(Some("Rocket League")).show_score = false;
        *cfg.of_mut(None) = StatusCfg { only_in_game: false, ..Default::default() };
        let state = |cfg: &DiscordCfg, game| activity(cfg, &vars(game)).map(|a| (a.1.details.unwrap(), a.1.state));
        assert_eq!(state(&cfg, Some("Rocket League")), Some(("Rocket League with Padloom".into(), None)));
        assert_eq!(state(&cfg, Some("Hades")), Some(("Hades with Padloom".into(), Some("Score: 3 \u{2013} 1".into()))));
        assert_eq!(state(&cfg, None), Some(("Not in a game".into(), None)));
        // One game may have a status of its own making while the others show the game.
        let hades = cfg.of_mut(Some("Hades"));
        (hades.mode, hades.app_id, hades.custom.details) = (PresenceMode::Custom, ID.into(), "Out of {game}".into());
        assert_eq!(activity(&cfg, &vars(Some("Hades"))).map(|a| (a.0, a.1.details)), Some((ID.to_string(), Some("Out of Hades".into()))));
        assert_eq!(activity(&cfg, &vars(Some("Rocket League"))).unwrap().0, PADLOOM_APP_ID);
    }
}
