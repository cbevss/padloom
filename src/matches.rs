//! The card after a match for every game, and the strip of figures during one.
//!
//! Rocket League, Counter-Strike 2, Dota 2 and League of Legends give Padloom their figures
//! themselves (see `livescore`); any other game's are read off its scoreboard while that is on
//! screen (see `scoreboard`). Siege's are in the replay it saves as each round ends (see
//! `replay`), and its card is made in `tracker`.
//! What is collected stays on this PC and is forgotten when Padloom closes.

use crate::lang::tr;
use crate::model::{Config, During, MatchCardCfg};
use crate::toast::Card;
use crate::tracker::{BAD, BLUE, GOLD, GOOD, MUTED, TEXT, count, kd_colour, n, outcome_colour, ratio, share};
use serde_json::Value;
use std::sync::Mutex;
use std::time::Duration;

/// What is wanted, and the names you go by in games.
#[derive(Clone, PartialEq, Debug, Default)]
pub struct Want {
    pub cfg: MatchCardCfg,
    pub names: Vec<String>,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Outcome {
    Win,
    Loss,
    Draw,
    /// It ended, and who won isn't known.
    Over,
}

/// What a game's message means for the card.
#[derive(Clone)]
pub enum News {
    Nothing,
    /// How things stand, as a strip.
    Now(Card),
    /// The same, right after a goal or a round.
    Moment(Card),
    /// The match ended.
    Over(Outcome, Card),
    /// The match was left.
    Gone,
}

static WANT: Mutex<Option<Want>> = Mutex::new(None);
/// The last match's card, to show again.
static LAST: Mutex<Option<Card>> = Mutex::new(None);
/// Matches won and lost since Padloom started, and how many wins the last ones make in a row.
static TALLY: Mutex<Vec<(String, Tally)>> = Mutex::new(Vec::new());

#[derive(Clone, Copy, Default, PartialEq, Debug)]
struct Tally {
    won: u32,
    lost: u32,
    row: u32,
}

const CARD_STAYS: Duration = Duration::from_secs(12);
const MOMENT_STAYS: Duration = Duration::from_secs(6);
/// How long the strip stays when a game says nothing more; some only speak when something changes.
const NOW_STAYS: Duration = Duration::from_secs(20);

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// Told the settings, over and over: costs nothing while they stay the same.
pub fn sync(config: &Config) {
    let names = || config.match_card.names.split([',', ';']).chain(Some(config.tracker.username.as_str())).map(str::trim).filter(|n| !n.is_empty());
    let mut want = lock(&WANT);
    let same = match &*want {
        Some(w) => w.cfg == config.match_card && w.names.iter().map(String::as_str).eq(names()),
        None => !config.match_card.on,
    };
    if !same {
        *want = config.match_card.on.then(|| Want { cfg: config.match_card.clone(), names: names().map(str::to_string).collect() });
    }
    if config.match_card.on && config.match_card.during != During::Off {
        crate::tracker::follow_rounds();
    }
    crate::fights::set(config.match_card.damage);
    if config.match_card.on && config.match_card.boards {
        crate::scoreboard::start();
    }
}

/// What is wanted, while the card is on.
pub fn want() -> Option<Want> {
    lock(&WANT).clone()
}

fn names() -> Vec<String> {
    lock(&WANT).as_ref().map(|w| w.names.clone()).unwrap_or_default()
}

/// Shows what a game's message means, as the settings have it.
pub fn tell(game: &str, news: News) {
    let Some(want) = want() else { return };
    let during = want.cfg.during;
    match news {
        News::Nothing => {}
        News::Gone => crate::toast::drop_strip(),
        News::Now(card) if during == During::Always && crate::platform::foreground_is_game() => crate::toast::strip(card, NOW_STAYS),
        News::Moment(card) if during != During::Off => crate::toast::strip(card, if during == During::Always { NOW_STAYS } else { MOMENT_STAYS }),
        News::Now(_) | News::Moment(_) => {}
        News::Over(outcome, mut card) => {
            let tally = {
                let mut all = lock(&TALLY);
                let at = all.iter().position(|t| t.0 == game).unwrap_or_else(|| {
                    all.push((game.to_string(), Tally::default()));
                    all.len() - 1
                });
                all[at].1.add(outcome);
                all[at].1
            };
            card.tags.extend(tally.tags());
            *lock(&LAST) = Some(card.clone());
            crate::toast::card(card, CARD_STAYS);
        }
    }
}

/// Shows the last match's card again, or made-up figures when there was none yet.
pub fn show_last() {
    let card = lock(&LAST).clone().unwrap_or_else(example);
    crate::toast::card(card, CARD_STAYS);
}

/// Whether a match has had its card since Padloom started.
pub fn has_last() -> bool {
    lock(&LAST).is_some()
}

impl Tally {
    fn add(&mut self, outcome: Outcome) {
        match outcome {
            Outcome::Win => (self.won, self.row) = (self.won + 1, self.row + 1),
            Outcome::Loss => (self.lost, self.row) = (self.lost + 1, 0),
            Outcome::Draw | Outcome::Over => {}
        }
    }

    /// Said once there is more than this one match to tell of.
    fn tags(self) -> Vec<(String, [u8; 3])> {
        let mut tags = Vec::new();
        if self.row >= 3 {
            tags.push((tf!("{} wins in a row", self.row), GOOD));
        }
        if self.won + self.lost > 1 {
            tags.push((tf!("This session {} \u{2013} {}", self.won, self.lost), MUTED));
        }
        tags
    }
}

type Figure = (String, String, [u8; 3]);

fn figure(label: &str, value: String, colour: [u8; 3]) -> Figure {
    (tr(label).to_string(), value, colour)
}

fn plain(label: &str, value: f64) -> Figure {
    figure(label, count(value), TEXT)
}

/// A share of something in percent; a dash when there was nothing to take a share of.
fn percent(part: f64, whole: f64) -> String {
    if whole > 0.0 { format!("{:.0}%", share(part, whole).min(100.0)) } else { "\u{2013}".into() }
}

/// The shots that went in, with the colour of how good that is.
fn shooting(goals: f64, shots: f64) -> Figure {
    let hit = share(goals, shots);
    figure("Shooting", percent(goals, shots), if shots <= 0.0 { MUTED } else if hit >= 40.0 { GOOD } else if hit >= 20.0 { GOLD } else { TEXT })
}

fn kda(kills: f64, deaths: f64, assists: f64) -> Figure {
    let v = ratio(kills + assists, deaths);
    figure("KDA", format!("{v:.2}"), if v >= 3.0 { GOOD } else if v >= 1.5 { TEXT } else { BAD })
}

fn kd(kills: f64, deaths: f64) -> Figure {
    let v = ratio(kills, deaths);
    figure("K/D", format!("{v:.2}"), kd_colour(v))
}

/// The top of a card: how it ended, the score with yours first, where and what was played.
pub fn head(outcome: Outcome, score: Option<[u32; 2]>, map: String, playlist: String) -> Card {
    let (word, colour) = match outcome {
        Outcome::Win => ("Win", outcome_colour("win")),
        Outcome::Loss => ("Loss", outcome_colour("loss")),
        Outcome::Draw => ("Draw", MUTED),
        Outcome::Over => ("Match over", BLUE),
    };
    Card { accent: colour, outcome: tr(word).to_uppercase(), score: score.map_or(String::new(), |s| format!("{} \u{2013} {}", s[0], s[1])), map, playlist, ..Default::default() }
}

/// The outcome a score has, yours first.
pub fn by_score(s: [u32; 2]) -> Outcome {
    match s[0].cmp(&s[1]) {
        std::cmp::Ordering::Greater => Outcome::Win,
        std::cmp::Ordering::Less => Outcome::Loss,
        std::cmp::Ordering::Equal => Outcome::Draw,
    }
}

fn strip(accent: [u8; 3], figures: Vec<Figure>) -> Card {
    Card { strip: true, accent, figures, ..Default::default() }
}

/// "de_dust2" or "phantom_assassin" as words.
fn titled(name: &str) -> String {
    let word = |w: &str| {
        let mut rest = w.chars();
        rest.next().map(|first| first.to_uppercase().chain(rest).collect::<String>())
    };
    name.split(['_', ' ', '-']).filter_map(word).collect::<Vec<_>>().join(" ")
}

fn text<'a>(v: &'a Value, k: &str) -> &'a str {
    v[k].as_str().unwrap_or("")
}

/// The made-up card shown before there is a real one.
fn example() -> Card {
    let mut game = Rocket::default();
    let state = serde_json::json!({"Event": "UpdateState", "Data": {"MatchGuid": "example",
        "Players": [
            {"Name": "You", "TeamNum": 0, "Score": 482, "Goals": 2, "Shots": 4, "Assists": 1, "Saves": 2, "Touches": 31, "Demos": 1, "bHasCar": true, "Speed": 52.0, "Boost": 41},
            {"Name": "Nordwind", "TeamNum": 1, "Score": 301, "Goals": 1, "Shots": 3, "Assists": 0, "Saves": 1, "Touches": 24, "Demos": 0}],
        "Game": {"Teams": [{"TeamNum": 0, "Score": 3}, {"TeamNum": 1, "Score": 1}], "PlaylistId": 11, "Arena": "Stadium_P", "Ball": {"Speed": 40.0}, "bHasTarget": true, "Target": {"Name": "You", "TeamNum": 0}}}});
    game.take(&state, &[]);
    let mut ground = state.clone();
    ground["Data"]["Players"][0]["bOnGround"] = true.into();
    (0..2).for_each(|_| drop(game.take(&ground, &[])));
    game.take(&serde_json::json!({"Event": "GoalScored", "Data": {"GoalSpeed": 104.0, "Scorer": {"Name": "You"}}}), &[]);
    game.take(&serde_json::json!({"Event": "MatchEnded", "Data": {"WinnerTeamNum": 0}}), &[]);
    match game.take(&state, &[]) {
        News::Over(_, mut card) => {
            card.tags.push((tr("Example").to_string(), MUTED));
            card
        }
        _ => head(Outcome::Win, Some([3, 1]), String::new(), String::new()),
    }
}

// ---- Rocket League ----

/// A Rocket League match as its feed tells it.
#[derive(Default)]
pub struct Rocket {
    id: String,
    /// The players and the game as last sent.
    state: Value,
    /// How often each player was the one the camera followed, goal replays left out: while you
    /// play that is you.
    followed: Vec<(String, u32)>,
    /// A saved replay is being looked at: nobody is playing.
    saved: bool,
    /// Your car over the match: looks taken, and what they add up to.
    looks: f64,
    boost: f64,
    speed: f64,
    air: f64,
    /// Who scored each goal, and how fast the ball went in (km/h).
    goals: Vec<(String, f64)>,
    /// What the game called out, for whom, and as what in the game's own language.
    feats: Vec<(String, String, String)>,
    winner: Option<u64>,
    told: bool,
}

/// What Rocket League calls out that is worth a tag; shots, saves and the like are figures already.
const ROCKET_FEATS: [&str; 13] = ["hattrick", "playmaker", "savior", "epicsave", "aerialgoal", "longgoal", "backwardsgoal", "bicyclegoal", "overtimegoal", "turtlegoal", "poolshot", "flipreset", "swishgoal"];

impl Rocket {
    pub fn take(&mut self, v: &Value, names: &[String]) -> News {
        let data = &v["Data"];
        match text(v, "Event") {
            "MatchCreated" => *self = Self::default(),
            "ReplayCreated" => self.saved = true,
            "MatchDestroyed" => {
                // Left before the last state came: what is known by then has to do.
                let last = if self.winner.is_some() { self.over(names) } else { News::Nothing };
                *self = Self::default();
                return if matches!(last, News::Over(..)) { last } else { News::Gone };
            }
            "GoalScored" => self.goals.push((text(&data["Scorer"], "Name").to_string(), n(&data["GoalSpeed"]))),
            "StatfeedEvent" => self.feats.push((text(&data["MainTarget"], "Name").to_string(), text(data, "EventName").to_string(), text(data, "Type").to_string())),
            "MatchEnded" => self.winner = data["WinnerTeamNum"].as_u64(),
            "UpdateState" => return self.state(data, names),
            _ => {}
        }
        News::Nothing
    }

    fn state(&mut self, data: &Value, names: &[String]) -> News {
        let game = &data["Game"];
        if self.saved || game["PlaylistId"].as_u64().is_some_and(|p| crate::livescore::ROCKET_TRAINING.contains(&p)) {
            return News::Nothing;
        }
        if text(data, "MatchGuid") != self.id {
            *self = Self { id: text(data, "MatchGuid").to_string(), ..Self::default() };
        }
        let before = self.total();
        let playing = game["bReplay"].as_bool() != Some(true) && game["bHasWinner"].as_bool() != Some(true);
        let followed = text(&game["Target"], "Name");
        if playing && game["bHasTarget"].as_bool() == Some(true) && !followed.is_empty() {
            match self.followed.iter_mut().find(|f| f.0 == followed) {
                Some(f) => f.1 += 1,
                None => self.followed.push((followed.to_string(), 1)),
            }
        }
        self.state = data.clone();
        if self.winner.is_none() && game["bHasWinner"].as_bool() == Some(true) {
            self.winner = game["Teams"].as_array().and_then(|t| t.iter().find(|t| t["Name"] == game["Winner"])).and_then(|t| t["TeamNum"].as_u64());
        }
        if self.winner.is_some() {
            return self.over(names);
        }
        let Some(me) = self.me(names).cloned() else { return News::Nothing };
        // A value that is nought is left out by the game. Before the kick-off nothing moves.
        if playing && me["bHasCar"].as_bool() == Some(true) && (n(&me["Speed"]) > 1.0 || n(&game["Ball"]["Speed"]) > 0.0) {
            self.looks += 1.0;
            self.boost += n(&me["Boost"]);
            self.speed += n(&me["Speed"]);
            self.air += (me["bOnGround"].as_bool() != Some(true) && me["bOnWall"].as_bool() != Some(true)) as u8 as f64;
        }
        let now = strip(if me["TeamNum"].as_u64() == Some(1) { [0xFF, 0x8A, 0x2B] } else { BLUE }, Self::main_figures(&me));
        match (before, self.total()) {
            (Some(was), Some(is)) if is > was => News::Moment(now),
            _ => News::Now(now),
        }
    }

    /// The goals of both teams.
    fn total(&self) -> Option<u64> {
        self.state["Game"]["Teams"].as_array().map(|t| t.iter().filter_map(|t| t["Score"].as_u64()).sum())
    }

    /// Your row: by a name you go by, or else the player the camera followed most of the time.
    fn me(&self, names: &[String]) -> Option<&Value> {
        let players = self.state["Players"].as_array()?;
        if let Some(p) = players.iter().find(|p| names.iter().any(|n| n.eq_ignore_ascii_case(text(p, "Name")))) {
            return Some(p);
        }
        let all: u32 = self.followed.iter().map(|f| f.1).sum();
        let (name, times) = self.followed.iter().max_by_key(|f| f.1)?;
        if *times * 10 < all * 6 {
            return None;
        }
        players.iter().find(|p| text(p, "Name") == name)
    }

    fn main_figures(me: &Value) -> Vec<Figure> {
        let (goals, shots) = (n(&me["Goals"]), n(&me["Shots"]));
        vec![plain("Goals", goals), plain("Shots", shots), shooting(goals, shots), plain("Assists", n(&me["Assists"])), plain("Saves", n(&me["Saves"]))]
    }

    fn over(&mut self, names: &[String]) -> News {
        if self.told {
            return News::Nothing;
        }
        let (Some(me), Some(winner)) = (self.me(names), self.winner) else { return News::Nothing };
        let (game, name) = (&self.state["Game"], text(me, "Name"));
        let team = me["TeamNum"].as_u64().unwrap_or(0);
        let score = |mine: bool| game["Teams"].as_array().and_then(|t| t.iter().find(|t| (t["TeamNum"].as_u64() == Some(team)) == mine)).map_or(0.0, |t| n(&t["Score"]));
        let of_team = |key: &str, mine: bool| self.state["Players"].as_array().map_or(0.0, |p| p.iter().filter(|p| (p["TeamNum"].as_u64() == Some(team)) == mine).map(|p| n(&p[key])).fold(0.0, |a, b| a + b));
        let outcome = if winner == team { Outcome::Win } else { Outcome::Loss };
        let overtime = game["bOvertime"].as_bool() == Some(true);
        let mode = rocket_mode(game["PlaylistId"].as_u64());
        let mut card = head(outcome, Some([score(true) as u32, score(false) as u32]), rocket_arena(text(game, "Arena")), mode.to_string());
        card.figures = Self::main_figures(me);
        let mean = |sum: f64| if self.looks > 0.0 { format!("{:.0}", sum / self.looks) } else { "\u{2013}".into() };
        let fastest = self.goals.iter().filter(|g| g.0 == name).map(|g| g.1).fold(0.0, f64::max);
        let part = n(&me["Goals"]) + n(&me["Assists"]);
        card.figures.extend([
            plain("Score", n(&me["Score"])),
            plain("Touches", n(&me["Touches"])),
            plain("Demos", n(&me["Demos"])),
            figure("Part in goals", percent(part, score(true)), if part > 0.0 && part >= score(true) { GOOD } else { TEXT }),
            figure("Team shots", format!("{:.0} \u{2013} {:.0}", of_team("Shots", true), of_team("Shots", false)), TEXT),
            figure("Average boost", mean(self.boost), TEXT),
            figure("Average km/h", mean(self.speed), TEXT),
            figure("In the air", if self.looks > 0.0 { percent(self.air, self.looks) } else { "\u{2013}".into() }, TEXT),
            figure("Goal km/h", if fastest > 0.0 { format!("{fastest:.0}") } else { "\u{2013}".into() }, TEXT),
            figure("Ball touches", percent(of_team("Touches", true), of_team("Touches", true) + of_team("Touches", false)), TEXT),
        ]);
        let plain_name = |s: &str| s.chars().filter(|c| c.is_ascii_alphanumeric()).collect::<String>().to_lowercase();
        if self.feats.iter().any(|f| f.0 == name && plain_name(&f.1) == "mvp") {
            card.tags.push((tr("MVP").to_string(), GOLD));
        }
        for feat in ROCKET_FEATS {
            let mut of: Vec<&str> = self.feats.iter().filter(|f| f.0 == name && plain_name(&f.1) == feat).map(|f| f.2.as_str()).collect();
            if let Some(label) = of.pop().filter(|l| !l.is_empty()) {
                card.tags.push((if of.is_empty() { label.to_string() } else { format!("{label} \u{d7}{}", of.len() + 1) }, BLUE));
            }
        }
        if overtime {
            card.tags.push((tr("Overtime").to_string(), GOLD));
        }
        self.told = true;
        News::Over(outcome, card)
    }
}

/// Rocket League's playlists by the number its feed gives them.
fn rocket_mode(id: Option<u64>) -> &'static str {
    match id {
        Some(1) => "Duel",
        Some(2) => "Doubles",
        Some(3) => "Standard",
        Some(4) => "Chaos",
        Some(6) => "Private match",
        Some(7) => "Season",
        Some(8) => "Exhibition",
        Some(10) => "Ranked Duel",
        Some(11) => "Ranked Doubles",
        Some(13) => "Ranked Standard",
        Some(15) => "Snow Day",
        Some(17) => "Hoops",
        Some(18) => "Rumble",
        Some(22 | 34) => "Tournament",
        Some(23) => "Dropshot",
        Some(27) => "Ranked Hoops",
        Some(28) => "Ranked Rumble",
        Some(29) => "Ranked Dropshot",
        Some(30) => "Ranked Snow Day",
        _ => "Rocket League",
    }
}

/// An arena by the name of its file, whichever weather or time of day it has.
fn rocket_arena(file: &str) -> String {
    const KNOWN: [(&str, &str); 21] = [
        ("eurostadium", "Mannfield"), ("stadium", "DFH Stadium"), ("trainstation", "Urban Central"), ("park", "Beckwith Park"), ("utopiastadium", "Utopia Coliseum"),
        ("neotokyo", "Neo Tokyo"), ("cs_", "Champions Field"), ("farm", "Farmstead"), ("beach", "Salty Shores"), ("wasteland", "Wasteland"), ("arc", "Starbase ARC"),
        ("underwater", "AquaDome"), ("music", "Neon Fields"), ("outlaw", "Deadeye Canyon"), ("street", "Sovereign Heights"), ("chn_stadium", "Forbidden Temple"),
        ("throwback", "Throwback Stadium"), ("hoopsstadium", "Dunk House"), ("shattershot", "Core 707"), ("bb_", "Champions Field"), ("uf_", "Futura Garden"),
    ];
    let lower = file.to_lowercase();
    if let Some((_, name)) = KNOWN.iter().find(|(start, _)| lower.starts_with(start)) {
        return name.to_string();
    }
    titled(lower.trim_end_matches("_p"))
}

// ---- Counter-Strike 2 ----

/// A Counter-Strike 2 match as Valve's game state tells it.
#[derive(Default)]
pub struct Cs2 {
    /// Your own row as last sent: while you watch someone after dying, theirs is sent instead.
    me: Value,
    ct: bool,
    /// Your kills and headshots so far in the round being played.
    round: (u64, u64),
    /// Every finished round's kills and headshots.
    rounds: Vec<(u64, u64)>,
    phase: String,
    told: bool,
}

impl Cs2 {
    pub fn take(&mut self, v: &Value) -> News {
        let map = &v["map"];
        let phase = text(map, "phase").to_string();
        if phase.is_empty() {
            let was = std::mem::take(self);
            return if was.phase.is_empty() { News::Nothing } else { News::Gone };
        }
        // A new match on the same map starts from its warm-up, or from no rounds at all.
        if phase == "warmup" || (self.told && phase != "gameover") {
            *self = Self::default();
        }
        // Nothing done in the warm-up counts.
        if phase == "warmup" {
            self.phase = phase;
            return News::Nothing;
        }
        let player = &v["player"];
        if player["steamid"].is_string() && player["steamid"] == v["provider"]["steamid"] {
            self.ct = text(player, "team") != "T";
            if player["match_stats"].is_object() {
                self.me = player["match_stats"].clone();
            }
            let state = &player["state"];
            let (kills, heads) = (state["round_kills"].as_u64().unwrap_or(0), state["round_killhs"].as_u64().unwrap_or(0));
            // Kills fall back to none when the next round starts.
            if kills < self.round.0 {
                self.rounds.push(self.round);
            }
            self.round = (kills, heads);
        }
        let round_over = text(&v["round"], "phase") == "over" && self.phase != "over";
        self.phase = if phase == "gameover" { phase.clone() } else { text(&v["round"], "phase").to_string() };
        if self.phase.is_empty() {
            self.phase = phase.clone();
        }
        if !self.me.is_object() {
            return News::Nothing;
        }
        if phase != "gameover" {
            let now = strip(if self.ct { BLUE } else { GOLD }, self.main_figures());
            return if round_over { News::Moment(now) } else { News::Now(now) };
        }
        if std::mem::replace(&mut self.told, true) {
            return News::Nothing;
        }
        let score = |team: &str| map[team]["score"].as_u64().unwrap_or(0) as u32;
        let mode = text(map, "mode");
        let score = if self.ct { [score("team_ct"), score("team_t")] } else { [score("team_t"), score("team_ct")] };
        // Everyone for themselves: the teams' scores say nothing of how you did.
        let alone = matches!(mode, "deathmatch" | "gungameprogressive");
        let outcome = if alone { Outcome::Over } else { by_score(score) };
        let mut card = head(outcome, (!alone).then_some(score), cs2_map(text(map, "name")), cs2_mode(mode).to_string());
        card.figures = self.main_figures();
        let played = (score[0] + score[1]).max(1) as f64;
        card.figures.extend([plain("Score", n(&self.me["score"])), plain("MVP rounds", n(&self.me["mvps"])), figure("Kills a round", if alone { "\u{2013}".into() } else { format!("{:.2}", n(&self.me["kills"]) / played) }, TEXT), figure("Rounds won", if alone { "\u{2013}".into() } else { format!("{} / {}", score[0], score[0] + score[1]) }, TEXT)]);
        let best = self.rounds.iter().map(|r| r.0).chain(Some(self.round.0));
        let many = best.clone().filter(|k| *k >= 2).count();
        card.figures.push(plain("Multi-kills", many as f64));
        if !alone {
            card.tags.extend(match best.max().unwrap_or(0) {
                0..=2 => None,
                3 => Some(("3K".to_string(), BLUE)),
                4 => Some(("4K".to_string(), GOLD)),
                _ => Some((tr("Ace").to_string(), GOLD)),
            });
        }
        News::Over(outcome, card)
    }

    fn main_figures(&self) -> Vec<Figure> {
        let (kills, deaths) = (n(&self.me["kills"]), n(&self.me["deaths"]));
        let heads: u64 = self.rounds.iter().map(|r| r.1).sum::<u64>() + self.round.1;
        // Counted from the kills Padloom saw, which are all of them unless it joined late.
        let seen: u64 = self.rounds.iter().map(|r| r.0).sum::<u64>() + self.round.0;
        vec![plain("Kills", kills), plain("Deaths", deaths), plain("Assists", n(&self.me["assists"])), kd(kills, deaths), figure("Headshots", percent(heads as f64, seen as f64), TEXT)]
    }
}

fn cs2_mode(mode: &str) -> &str {
    match mode {
        "competitive" => "Competitive",
        "casual" => "Casual",
        "deathmatch" => "Deathmatch",
        "gungameprogressive" => "Arms Race",
        "scrimcomp2v2" => "Wingman",
        "" => "Counter-Strike 2",
        other => other,
    }
}

fn cs2_map(file: &str) -> String {
    // Workshop maps come with their folder.
    let file = file.rsplit('/').next().unwrap_or(file);
    let name = file.split_once('_').filter(|(kind, _)| kind.len() == 2).map_or(file, |(_, name)| name);
    if name == "dust2" { "Dust II".into() } else { titled(name) }
}

// ---- Dota 2 ----

#[derive(Default)]
pub struct Dota {
    on: bool,
    told: bool,
}

impl Dota {
    pub fn take(&mut self, v: &Value) -> News {
        let (map, me) = (&v["map"], &v["player"]);
        let stage = text(map, "game_state");
        let over = stage.ends_with("POST_GAME");
        let side = text(me, "team_name");
        if !matches!(side, "radiant" | "dire") || !(over || stage.ends_with("GAME_IN_PROGRESS")) {
            // The menus, picking heroes, or watching someone else's match.
            let was = std::mem::take(self);
            return if was.on { News::Gone } else { News::Nothing };
        }
        self.on = true;
        let k = |key: &str| n(&me[key]);
        let main = vec![plain("Kills", k("kills")), plain("Deaths", k("deaths")), plain("Assists", k("assists")), kda(k("kills"), k("deaths"), k("assists")), plain("Last hits", k("last_hits"))];
        if !over {
            self.told = false;
            return News::Now(strip(if side == "radiant" { GOOD } else { BAD }, main));
        }
        if std::mem::replace(&mut self.told, true) {
            return News::Nothing;
        }
        let outcome = match text(map, "win_team") {
            "" | "none" => Outcome::Over,
            won if won == side => Outcome::Win,
            _ => Outcome::Loss,
        };
        let score = |s: &str| n(&map[format!("{s}_score")]) as u32;
        let other = if side == "radiant" { "dire" } else { "radiant" };
        let hero = titled(text(&v["hero"], "name").trim_start_matches("npc_dota_hero_"));
        let mut card = head(outcome, Some([score(side), score(other)]), hero, format!("Dota 2  \u{b7}  {}", clock(n(&map["clock_time"]))));
        card.figures = main;
        card.figures.extend([plain("Denies", k("denies")), plain("Gold a minute", k("gpm")), plain("XP a minute", k("xpm")), plain("Level", n(&v["hero"]["level"])), figure("Part in kills", percent(k("kills") + k("assists"), score(side) as f64), TEXT)]);
        News::Over(outcome, card)
    }
}

/// Seconds as minutes and seconds.
fn clock(secs: f64) -> String {
    let secs = secs.max(0.0) as u64;
    format!("{}:{:02}", secs / 60, secs % 60)
}

// ---- League of Legends ----

#[derive(Default)]
pub struct League {
    told: bool,
}

impl League {
    pub fn take(&mut self, v: &Value) -> News {
        let Some(players) = v["allPlayers"].as_array() else { return News::Nothing };
        let Some(me) = crate::livescore::league_me(v) else { return News::Nothing };
        let s = |key: &str| n(&me["scores"][key]);
        let events = v["events"]["Events"].as_array().map_or(&[][..], |e| e);
        let ended = events.iter().find(|e| text(e, "EventName") == "GameEnd");
        let time = n(&v["gameData"]["gameTime"]);
        let main = vec![plain("Kills", s("kills")), plain("Deaths", s("deaths")), plain("Assists", s("assists")), kda(s("kills"), s("deaths"), s("assists")), plain("Minions", s("creepScore"))];
        let blue = text(me, "team") == "ORDER";
        let Some(ended) = ended else {
            self.told = false;
            return News::Now(strip(if blue { BLUE } else { BAD }, main));
        };
        if std::mem::replace(&mut self.told, true) {
            return News::Nothing;
        }
        let outcome = match text(ended, "Result") {
            "Win" => Outcome::Win,
            "Lose" => Outcome::Loss,
            _ => Outcome::Over,
        };
        let kills = |mine: bool| players.iter().filter(|p| (p["team"] == me["team"]) == mine).map(|p| n(&p["scores"]["kills"])).sum::<f64>();
        let mode = match text(&v["gameData"], "gameMode") {
            "CLASSIC" => "Summoner's Rift".to_string(),
            "ARAM" => "ARAM".to_string(),
            other => titled(&other.to_lowercase()),
        };
        let mut card = head(outcome, Some([kills(true) as u32, kills(false) as u32]), text(me, "championName").to_string(), format!("{mode}  \u{b7}  {}", clock(time)));
        card.figures = main;
        card.figures.extend([
            figure("Minions a minute", if time > 0.0 { format!("{:.1}", s("creepScore") * 60.0 / time) } else { "\u{2013}".into() }, TEXT),
            figure("Part in kills", percent(s("kills") + s("assists"), kills(true)), TEXT),
            plain("Wards", s("wardScore")),
            plain("Level", n(&me["level"])),
            figure("Kills a minute", if time > 0.0 { format!("{:.2}", s("kills") * 60.0 / time) } else { "\u{2013}".into() }, TEXT),
        ]);
        let mine = [text(me, "riotIdGameName"), text(me, "summonerName")];
        let streak = events.iter().filter(|e| text(e, "EventName") == "Multikill" && mine.contains(&text(e, "KillerName"))).map(|e| n(&e["KillStreak"]) as u32).max().unwrap_or(0);
        card.tags.extend(match streak {
            0..=2 => None,
            3 => Some((tr("Triple kill").to_string(), BLUE)),
            4 => Some((tr("Quadra kill").to_string(), GOLD)),
            _ => Some((tr("Pentakill").to_string(), GOLD)),
        });
        News::Over(outcome, card)
    }
}

// ---- any other game, from its scoreboard ----

/// The card for a match read off a game's scoreboard.
pub fn from_board(game: &str, outcome: Outcome, score: Option<[u32; 2]>, row: &crate::scoreboard::Row) -> Card {
    use crate::scoreboard::Stat;
    let mut card = head(outcome, score, game.to_string(), String::new());
    let of = |s: Stat| row.iter().find(|r| r.0 == s).map(|r| r.1 as f64);
    for (stat, value) in row {
        card.figures.push(plain(stat.label(), *value as f64));
        match stat {
            Stat::Shots if of(Stat::Goals).is_some() => card.figures.push(shooting(of(Stat::Goals).unwrap_or(0.0), *value as f64)),
            Stat::Deaths if of(Stat::Kills).is_some() => card.figures.push(kd(of(Stat::Kills).unwrap_or(0.0), *value as f64)),
            _ => {}
        }
    }
    card
}

/// The strip for a scoreboard's row.
pub fn board_strip(row: &crate::scoreboard::Row) -> Card {
    let mut card = from_board("", Outcome::Over, None, row);
    card.figures.truncate(6);
    strip(BLUE, card.figures)
}

/// The strip for a Siege match, as its last round left your row of the scoreboard.
pub fn siege_strip(r: &crate::replay::Round) -> Card {
    let (kills, deaths) = (r.kills as f64, r.deaths as f64);
    strip(BLUE, vec![plain("Kills", kills), plain("Deaths", deaths), plain("Assists", r.assists as f64), kd(kills, deaths), plain("Score", r.points as f64)])
}

/// Dev aid: runs a recorded Rocket League match through the collector and draws what it gives.
pub fn draw(file: &str, card_to: &str, strip_to: &str) -> String {
    let save = |card: &Card, to: &str| {
        let (w, h, mut dots) = crate::toast::render_card(card, 1.5);
        dots.chunks_exact_mut(4).for_each(|p| p.swap(0, 2));
        image::save_buffer(to, &dots, w as u32, h as u32, image::ColorType::Rgba8).map_or_else(|e| e.to_string(), |_| format!("{to}: {w} x {h}"))
    };
    let Ok(text) = std::fs::read_to_string(file) else { return save(&example(), card_to) };
    let mut game = Rocket::default();
    let mut said = Vec::new();
    for line in text.lines().filter_map(|l| serde_json::from_str::<Value>(l).ok()) {
        match game.take(&serde_json::json!({"Event": line["e"], "Data": line["d"]}), &[]) {
            News::Moment(c) => said.push(format!("moment {}", save(&c, strip_to))),
            News::Now(c) if said.is_empty() => said.push(format!("now {}", save(&c, strip_to))),
            News::Over(how, c) => said.push(format!("{how:?} {} {:?}", save(&c, card_to), c.figures.iter().map(|f| format!("{} {}", f.0, f.1)).collect::<Vec<_>>())),
            News::Gone => said.push("gone".into()),
            _ => {}
        }
    }
    said.join("\n")
}

/// Rocket League's messages, for its card.
pub fn rocket(game: &mut Rocket, v: &Value) {
    if lock(&WANT).is_some() {
        tell("Rocket League", game.take(v, &names()));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn sieges_strip_is_your_row_as_the_last_round_left_it() {
        crate::lang::set(crate::lang::Lang::English);
        let card = siege_strip(&crate::replay::Round { kills: 9, deaths: 6, assists: 2, points: 3140, ..Default::default() });
        assert!(card.strip);
        assert_eq!(values(&card), [("Kills", "9"), ("Deaths", "6"), ("Assists", "2"), ("K/D", "1.50"), ("Score", "3,140")].map(|(a, b)| (a.to_string(), b.to_string())));
    }

    fn values(card: &Card) -> Vec<(String, String)> {
        card.figures.iter().map(|f| (f.0.clone(), f.1.clone())).collect()
    }

    fn value(card: &Card, label: &str) -> String {
        values(card).into_iter().find(|f| f.0 == label).unwrap_or_else(|| panic!("no {label}")).1
    }

    /// A state of a made-up Rocket League match: you play for orange.
    fn rocket(goals: u64, shots: u64, team: u64, theirs: u64, more: Value) -> Value {
        let mut v = json!({"Event": "UpdateState", "Data": {"MatchGuid": "A1", "Players": [
            {"Name": "Kestrel", "TeamNum": 1, "Score": 300, "Goals": goals, "Shots": shots, "Assists": 1, "Saves": 2, "Touches": 30, "Demos": 0, "bHasCar": true, "Speed": 60.0, "Boost": 40},
            {"Name": "Birch", "TeamNum": 1, "Score": 100, "Goals": 0, "Shots": 1, "Touches": 10},
            {"Name": "Nordwind", "TeamNum": 0, "Score": 200, "Goals": theirs, "Shots": 6, "Touches": 40}],
            "Game": {"Teams": [{"Name": "Blue", "TeamNum": 0, "Score": theirs}, {"Name": "Orange", "TeamNum": 1, "Score": team}],
                "PlaylistId": 11, "TimeSeconds": 100, "bOvertime": false, "Ball": {"Speed": 50.0}, "bReplay": false, "bHasWinner": false, "Winner": "", "Arena": "NeoTokyo_Toon_p", "bHasTarget": true, "Target": {"Name": "Kestrel", "TeamNum": 1}}}});
        for (k, x) in more.as_object().unwrap() {
            v["Data"]["Game"][k] = x.clone();
        }
        v
    }

    #[test]
    fn rocket_league_tells_of_shots_and_goals_during_the_match_and_after_it() {
        let mut game = Rocket::default();
        let News::Now(strip) = game.take(&rocket(0, 1, 0, 0, json!({})), &[]) else { panic!() };
        assert!(strip.strip);
        assert_eq!(values(&strip)[..3], [("Goals".into(), "0".into()), ("Shots".into(), "1".into()), ("Shooting".into(), "0%".into())]);
        // A goal shows the strip for a moment. The goal's replay follows the scorer, who isn't you.
        let News::Moment(strip) = game.take(&rocket(1, 2, 1, 0, json!({})), &[]) else { panic!() };
        assert_eq!(value(&strip, "Shooting"), "50%");
        for _ in 0..9 {
            game.take(&rocket(1, 2, 1, 1, json!({"bReplay": true, "Target": {"Name": "Nordwind", "TeamNum": 0}})), &[]);
        }
        game.take(&json!({"Event": "GoalScored", "Data": {"GoalSpeed": 81.4, "Scorer": {"Name": "Kestrel"}}}), &[]);
        game.take(&json!({"Event": "GoalScored", "Data": {"GoalSpeed": 120.0, "Scorer": {"Name": "Nordwind"}}}), &[]);
        for name in ["FlipReset", "MVP", "Shot"] {
            game.take(&json!({"Event": "StatfeedEvent", "Data": {"EventName": name, "Type": name, "MainTarget": {"Name": "Kestrel"}}}), &[]);
        }
        assert!(matches!(game.take(&json!({"Event": "MatchEnded", "Data": {"WinnerTeamNum": 1}}), &[]), News::Nothing));
        // The figures of the state after the end are the final ones.
        let last = rocket(2, 3, 2, 1, json!({"bHasWinner": true, "Winner": "Orange", "bOvertime": true}));
        let News::Over(Outcome::Win, card) = game.take(&last, &[]) else { panic!() };
        assert_eq!((card.outcome.as_str(), card.score.as_str(), card.map.as_str(), card.playlist.as_str()), ("WIN", "2 \u{2013} 1", "Neo Tokyo", "Ranked Doubles"));
        let got: Vec<String> = ["Goals", "Shots", "Shooting", "Assists", "Saves", "Score", "Part in goals", "Team shots", "Average boost", "Average km/h", "In the air", "Goal km/h", "Ball touches"].iter().map(|l| value(&card, l)).collect();
        assert_eq!(got, ["2", "3", "67%", "1", "2", "300", "100%", "4 \u{2013} 6", "40", "60", "100%", "81", "50%"]);
        assert_eq!(card.tags.iter().map(|t| t.0.as_str()).collect::<Vec<_>>(), ["MVP", "FlipReset", "Overtime"]);
        // Told once, and forgotten when the match is left.
        assert!(matches!(game.take(&last, &[]), News::Nothing));
        assert!(matches!(game.take(&json!({"Event": "MatchDestroyed", "Data": {}}), &[]), News::Gone));
        assert!(matches!(game.take(&rocket(0, 0, 0, 0, json!({"PlaylistId": 9})), &[]), News::Nothing), "free play is no match");
    }

    #[test]
    fn your_rocket_league_row_goes_by_your_name_first() {
        let mut game = Rocket::default();
        let names = vec!["nordwind".to_string()];
        game.take(&rocket(1, 2, 1, 3, json!({})), &names);
        // Left on the end screen before another state came: what was known has to do.
        game.take(&json!({"Event": "MatchEnded", "Data": {"WinnerTeamNum": 0}}), &names);
        let News::Over(Outcome::Win, card) = game.take(&json!({"Event": "MatchDestroyed", "Data": {}}), &names) else { panic!() };
        assert_eq!((card.score.as_str(), value(&card, "Shooting").as_str(), value(&card, "Goal km/h").as_str()), ("3 \u{2013} 1", "50%", "\u{2013}"));
        // Leaving without an end is no result.
        game.take(&rocket(1, 2, 1, 3, json!({})), &names);
        assert!(matches!(game.take(&json!({"Event": "MatchDestroyed", "Data": {}}), &names), News::Gone));
        // Watching others, now this one and now that one: nobody's card.
        for who in ["Birch", "Kestrel", "Nordwind", "Birch", "Kestrel"] {
            assert!(matches!(game.take(&rocket(1, 2, 1, 3, json!({"Target": {"Name": who}})), &["Rook1".into()]), News::Now(_) | News::Nothing));
        }
        assert!(matches!(game.take(&rocket(1, 2, 1, 3, json!({"bHasWinner": true, "Winner": "Blue"})), &["Rook1".into()]), News::Nothing));
    }

    #[test]
    fn counter_strike_counts_headshots_round_by_round() {
        let state = |phase: &str, round: &str, me: bool, kills: u64, deaths: u64, now: (u64, u64), score: (u64, u64)| {
            json!({"provider": {"appid": 730, "steamid": "1"}, "map": {"name": "de_dust2", "mode": "competitive", "phase": phase, "team_ct": {"score": score.0}, "team_t": {"score": score.1}},
                "round": {"phase": round}, "player": {"steamid": if me { "1" } else { "2" }, "team": "T", "match_stats": {"kills": kills, "deaths": deaths, "assists": 3, "mvps": 2, "score": 40}, "state": {"round_kills": now.0, "round_killhs": now.1}}})
        };
        let mut game = Cs2::default();
        assert!(matches!(game.take(&state("warmup", "live", true, 9, 0, (9, 9), (0, 0))), News::Nothing));
        assert!(matches!(game.take(&state("live", "live", true, 3, 0, (3, 1), (0, 0))), News::Now(_)));
        let News::Moment(strip) = game.take(&state("live", "over", true, 3, 0, (3, 1), (0, 1))) else { panic!() };
        assert_eq!(value(&strip, "Headshots"), "33%");
        // Next round: one kill, then death; a team-mate is watched and theirs is not yours.
        game.take(&state("live", "freezetime", true, 3, 0, (0, 0), (0, 1)));
        game.take(&state("live", "live", true, 4, 1, (1, 1), (0, 1)));
        game.take(&state("live", "live", false, 20, 0, (5, 5), (0, 1)));
        let News::Over(Outcome::Win, card) = game.take(&state("gameover", "over", false, 20, 0, (5, 5), (1, 13))) else { panic!() };
        assert_eq!((card.score.as_str(), card.map.as_str(), card.playlist.as_str()), ("13 \u{2013} 1", "Dust II", "Competitive"));
        let got: Vec<String> = ["Kills", "Deaths", "Assists", "K/D", "Headshots", "MVP rounds", "Kills a round", "Rounds won", "Multi-kills"].iter().map(|l| value(&card, l)).collect();
        assert_eq!(got, ["4", "1", "3", "4.00", "50%", "2", "0.29", "13 / 14", "1"]);
        assert_eq!(card.tags[0].0, "3K");
        assert!(matches!(game.take(&state("gameover", "over", true, 4, 1, (0, 0), (1, 13))), News::Nothing), "told once");
        assert!(matches!(game.take(&json!({"provider": {"appid": 730}})), News::Gone));
    }

    #[test]
    fn dota_and_league_say_who_won() {
        let dota = |stage: &str, won: &str| json!({"map": {"game_state": format!("DOTA_GAMERULES_STATE_{stage}"), "win_team": won, "radiant_score": 20, "dire_score": 31, "clock_time": 2105}, "hero": {"name": "npc_dota_hero_phantom_assassin", "level": 24},
            "player": {"team_name": "dire", "kills": 11, "deaths": 4, "assists": 9, "last_hits": 254, "denies": 8, "gpm": 612, "xpm": 701}});
        let mut game = Dota::default();
        assert!(matches!(game.take(&dota("HERO_SELECTION", "none")), News::Nothing));
        assert!(matches!(game.take(&dota("GAME_IN_PROGRESS", "none")), News::Now(_)));
        let News::Over(Outcome::Win, card) = game.take(&dota("POST_GAME", "dire")) else { panic!() };
        assert_eq!((card.score.as_str(), card.map.as_str(), card.playlist.as_str()), ("31 \u{2013} 20", "Phantom Assassin", "Dota 2  \u{b7}  35:05"));
        assert_eq!((value(&card, "KDA"), value(&card, "Part in kills"), value(&card, "Gold a minute")), ("5.00".into(), "65%".into(), "612".into()));
        assert!(matches!(game.take(&dota("POST_GAME", "dire")), News::Nothing));

        let league = |events: Value| json!({"activePlayer": {"riotId": "Kestrel#EU"}, "events": {"Events": events}, "gameData": {"gameMode": "CLASSIC", "gameTime": 1500.0}, "allPlayers": [
            {"riotId": "Kestrel#EU", "riotIdGameName": "Kestrel", "team": "CHAOS", "championName": "Ahri", "level": 15, "scores": {"kills": 8, "deaths": 2, "assists": 6, "creepScore": 200, "wardScore": 21.5}},
            {"riotId": "Birch#EU", "team": "CHAOS", "scores": {"kills": 12}}, {"riotId": "Rook1#EU", "team": "ORDER", "scores": {"kills": 14}}]});
        let mut game = League::default();
        assert!(matches!(game.take(&league(json!([]))), News::Now(_)));
        let ended = league(json!([{"EventName": "Multikill", "KillerName": "Kestrel", "KillStreak": 3}, {"EventName": "GameEnd", "Result": "Lose"}]));
        let News::Over(Outcome::Loss, card) = game.take(&ended) else { panic!() };
        assert_eq!((card.outcome.as_str(), card.score.as_str(), card.map.as_str(), card.playlist.as_str()), ("LOSS", "20 \u{2013} 14", "Ahri", "Summoner's Rift  \u{b7}  25:00"));
        assert_eq!((value(&card, "KDA"), value(&card, "Minions a minute"), value(&card, "Part in kills")), ("7.00".into(), "8.0".into(), "70%".into()));
        assert_eq!(card.tags[0].0, "Triple kill");
        assert!(matches!(game.take(&ended), News::Nothing));
    }

    #[test]
    fn a_scoreboards_row_makes_a_card_with_what_can_be_worked_out() {
        use crate::scoreboard::Stat;
        let card = from_board("Some Game", Outcome::Win, Some([5, 2]), &vec![(Stat::Goals, 2), (Stat::Shots, 5), (Stat::Kills, 12), (Stat::Deaths, 8), (Stat::Score, 2210)]);
        assert_eq!(values(&card), [("Goals", "2"), ("Shots", "5"), ("Shooting", "40%"), ("Kills", "12"), ("Deaths", "8"), ("K/D", "1.50"), ("Score", "2,210")].map(|(a, b)| (a.to_string(), b.to_string())));
        // Every kind of card is drawn, the ones with nothing on them too.
        for c in [&card, &board_strip(&vec![(Stat::Kills, 3), (Stat::Deaths, 0)]), &example(), &from_board("Some Game", Outcome::Over, None, &vec![])] {
            let (w, h, dots) = crate::toast::render_card(c, 1.0);
            assert!(w > 100 && h > 40 && dots.len() == (w * h * 4) as usize);
        }
    }

    #[test]
    fn names_from_a_games_files_read_as_words() {
        assert_eq!((titled("phantom_assassin"), titled("été__x"), titled("")), ("Phantom Assassin".into(), "Été X".into(), String::new()));
    }

    #[test]
    fn wins_and_losses_add_up_over_a_session() {
        let mut t = Tally::default();
        t.add(Outcome::Win);
        assert!(t.tags().is_empty());
        t.add(Outcome::Win);
        t.add(Outcome::Win);
        assert_eq!(t.tags().iter().map(|t| t.0.clone()).collect::<Vec<_>>(), ["3 wins in a row", "This session 3 \u{2013} 0"]);
        t.add(Outcome::Draw);
        t.add(Outcome::Loss);
        assert_eq!(t.tags().iter().map(|t| t.0.clone()).collect::<Vec<_>>(), ["This session 3 \u{2013} 1"]);
    }
}
