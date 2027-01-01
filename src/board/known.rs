//! What is known of the players on the board from elsewhere: their ranks and careers, looked up
//! once a match when the board is first opened; the matches you were in with them before, from
//! the replays on this PC; and the notes you wrote about them. The notes and the matches are
//! kept in files on this PC and are sent nowhere.

use super::{Past, Sheet, lock};
use crate::ranks::Generation;
use crate::siege::notes::Standing;
use crate::tracker::{self, Totals, n};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// The playlists the averages and careers can be of, as stats.cc calls them; none for all.
pub const PLAYLISTS: [&str; 5] = ["ranked", "ranked-solo", "legend-division", "unranked", "quick-match"];
/// The ranked ones among them, and where a profile has its records of each.
const RANKED: [(&str, &str); 3] = [("ranked", "ranked_season_records"), ("ranked-solo", "ranked_solo_season_records"), ("legend-division", "legend_season_records")];

/// Which of the playlists a match belongs to, by either name it goes by.
pub fn playlist_of(kind: &str) -> Option<usize> {
    let kind = kind.to_lowercase();
    let which = match () {
        _ if kind.contains("legend") => "legend-division",
        _ if kind.contains("solo") => "ranked-solo",
        _ if kind.contains("unranked") || kind.contains("standard") => "unranked",
        _ if kind.contains("ranked") => "ranked",
        _ if kind.contains("quick") => "quick-match",
        _ => return None,
    };
    PLAYLISTS.iter().position(|p| *p == which)
}

/// A rank somebody has or had: as stats.cc writes it and as it is called, the points they had, and
/// the season it is from. Empty where they have none.
#[derive(Clone, PartialEq, Debug, Default)]
pub struct Held {
    pub slug: String,
    pub name: String,
    pub points: u32,
    pub season: String,
    /// Year and season, by which the badge is the one it had then.
    pub when: (u8, u8),
}

impl Held {
    pub fn there(&self) -> bool {
        !self.slug.is_empty()
    }

    /// Its badge, in the style of the Ranked it was reached in.
    pub fn icon(&self) -> Option<&'static str> {
        crate::ranks::icon_in(&self.slug, self.when.0, self.when.1)
    }

    /// "Ranked 2.0", and which season of it.
    pub fn system(&self) -> Option<&'static str> {
        crate::ranks::ranking_system(self.when.0, self.when.1).map(|e| e.name).filter(|_| self.when != (0, 0))
    }

    /// Where it stands among the ranks of all three kinds of Ranked: by the tier, the division
    /// and then the points. Those of Ranked 1.0 were counted differently, and say nothing here.
    pub fn order(&self) -> u32 {
        height(&self.slug, self.points, self.when)
    }
}

/// The same for a rank by itself, reached in a season, or in (0, 0) where that isn't known.
pub fn height(slug: &str, points: u32, when: (u8, u8)) -> u32 {
    let of_old = when != (0, 0) && crate::ranks::ranking_system(when.0, when.1).is_some_and(|e| e.generation == Generation::Ranked1);
    let points = if of_old { 0 } else { points.min(9_999) };
    // The one Champion of 2.0 is as high as its points are among the five of today.
    let place = if slug == "champion" && points > 0 { order("v7-champion-v") + (points.saturating_sub(4500) / 100).min(4) } else { order(slug) };
    place * 10_000 + points
}

/// Unranked, then up the ladder. Division V is the lowest of its tier. A tier that was one rank
/// says no more than that it was reached.
fn order(slug: &str) -> u32 {
    if slug == "legend-division" {
        return 100;
    }
    let slug = slug.strip_prefix("v7-").unwrap_or(slug);
    let (tier, division) = match slug.rsplit_once('-') {
        Some((tier, d)) => (tier, ["v", "iv", "iii", "ii", "i"].iter().position(|r| *r == d).unwrap_or(0) as u32),
        None => (slug, 0),
    };
    ["unranked", "copper", "bronze", "silver", "gold", "platinum", "emerald", "diamond", "champion"].iter().position(|t| *t == tier).unwrap_or(0) as u32 * 5 + division
}

/// An operator somebody plays a lot, and how that goes.
#[derive(Clone, PartialEq, Debug, Default)]
pub struct Liked {
    /// As stats.cc writes it, and as it is called.
    pub slug: String,
    pub name: String,
    pub rounds: u32,
    /// The share of all their rounds on that side.
    pub share: f32,
    pub wins: u32,
    pub losses: u32,
    pub kills: u32,
    pub deaths: u32,
}

/// What stats.cc has of a player, as much of it as the board shows.
#[derive(Clone, PartialEq, Debug, Default)]
pub struct Career {
    /// Whose it is: the Ubisoft account, which their picture goes by, and where they play.
    pub user: String,
    pub platform: String,
    pub level: u32,
    /// The ranks of this season.
    pub flex: Held,
    pub solo: Held,
    pub legend: Held,
    /// Which of the three the board shows as the rank they have now, see `stands`.
    pub now: usize,
    /// The best they ever had in Ranked 2.0, and in Ranked 3.0 since.
    pub max2: Held,
    pub max3: Held,
    /// The best of all, whichever Ranked it was in.
    pub max: Held,
    /// The best of each season they were ranked in, the newest first.
    pub seasons: Vec<Held>,
    /// The operators they play most as attacker and as defender, where that is told.
    pub liked: [Vec<Liked>; 2],
    /// This season in the playlist asked for.
    pub season: Totals,
}

impl Career {
    /// The ranks of this season, in the order of `RANKED`.
    fn ranked(&self) -> [&Held; 3] {
        [&self.flex, &self.solo, &self.legend]
    }

    /// The rank they have now, in the playlist it is of.
    pub fn current(&self) -> &Held {
        self.ranked()[self.now.min(2)]
    }

    /// In a match of so and so a playlist the rank they have now is the one they have in it. In
    /// any other, and for whoever has none there, it is the highest they have this season.
    pub(super) fn stands(&mut self, playlist: Option<usize>) {
        let all = self.ranked();
        let own = playlist.filter(|p| all.get(*p).is_some_and(|h| h.there()));
        let best = || (0..all.len()).rev().max_by_key(|n| if all[*n].there() { all[*n].order() } else { 0 });
        self.now = own.or_else(best).unwrap_or(0);
    }
}

/// Which kind of Ranked a season was, by its place among the seasons.
fn generation(config: Option<&Value>, season: &str) -> Option<Generation> {
    let s = &config?["seasons"][season];
    crate::ranks::ranking_system(n(&s["year"]) as u8, n(&s["season"]) as u8).map(|e| e.generation)
}

fn held(config: Option<&Value>, record: &Value, best: bool, season: &str) -> Held {
    let when = config.map_or((0, 0), |c| (n(&c["seasons"][season]["year"]) as u8, n(&c["seasons"][season]["season"]) as u8));
    let (rank, points) = if best { ("max_rank", "max_rank_points") } else { ("rank", "rank_points") };
    let Some(slug) = record[rank].as_str().filter(|r| !r.is_empty() && !r.ends_with("unranked")) else { return Held::default() };
    Held { slug: slug.to_string(), name: tracker::name(config, "ranks", slug), points: n(&record[points]).max(0.0) as u32, season: tracker::name(config, "seasons", season), when }
}

/// The most played operators of each side out of a list with a row for each of them.
fn liked(config: Option<&Value>, rows: &[&Value]) -> [Vec<Liked>; 2] {
    ["attacker", "defender"].map(|side| {
        let mut all: Vec<Liked> = Vec::new();
        for r in rows {
            let slug = r["operator"].as_str().unwrap_or("");
            if n(&r["rounds_played"]) <= 0.0 || config.and_then(|c| c["operators"][slug]["side"].as_str()) != Some(side) {
                continue;
            }
            let of = |k: &str| n(&r[k]).max(0.0) as u32;
            let one = Liked { slug: slug.to_string(), name: tracker::name(config, "operators", slug), rounds: of("rounds_played"), share: 0.0, wins: of("wins"), losses: of("losses"), kills: of("kills"), deaths: of("deaths") };
            // Told of twice, in two lists: the one that says more, never both together.
            match all.iter_mut().find(|l| l.slug == one.slug) {
                Some(was) if was.rounds >= one.rounds => {}
                Some(was) => *was = one,
                None => all.push(one),
            }
        }
        let whole: u32 = all.iter().map(|l| l.rounds).sum();
        all.iter_mut().for_each(|l| l.share = l.rounds as f32 / whole.max(1) as f32);
        all.sort_by(|a, b| b.rounds.cmp(&a.rounds).then(a.name.cmp(&b.name)));
        all.truncate(3);
        all
    })
}

/// What a profile says, with the season of one playlist, or of all of them. `operators` is the
/// list of a player's operators, for whoever that was asked for.
pub fn career(config: Option<&Value>, profile: &Value, operators: Option<&Value>, playlist: Option<usize>) -> Career {
    let season = tracker::current_season(config).unwrap_or_default();
    let playlist = playlist.and_then(|p| PLAYLISTS.get(p)).copied();
    let now = |key: &str| held(config, &profile[key][season.as_str()], false, &season);
    // Every season's best, whichever of the ranked playlists it was in.
    let mut seasons: Vec<(String, Held, Option<Generation>)> = Vec::new();
    for (key, legend) in RANKED.map(|r| (r.1, r.0 == "legend-division")) {
        for (when, record) in profile[key].as_object().into_iter().flatten() {
            let best = held(config, record, true, when);
            if !best.there() {
                continue;
            }
            // Ranks of today's kind say so themselves. One of before may be of two kinds.
            let kind = if legend || best.slug.starts_with("v7-") { Some(Generation::Ranked3) } else { generation(config, when).filter(|g| *g != Generation::Ranked3) };
            match seasons.iter_mut().find(|s| s.0 == *when) {
                Some(s) if s.1.order() >= best.order() => {}
                Some(s) => (s.1, s.2) = (best, kind),
                None => seasons.push((when.clone(), best, kind)),
            }
        }
    }
    let began = |s: &String| config.and_then(|c| c["seasons"][s.as_str()]["started_at"].as_str()).unwrap_or("").to_string();
    seasons.sort_by_key(|s| std::cmp::Reverse(began(&s.0)));
    // Of two that are level it is the later one.
    let best = |of: Option<Generation>| seasons.iter().rev().filter(|s| of.is_none() || s.2 == of).map(|s| &s.1).max_by_key(|h| h.order()).cloned().unwrap_or_default();
    // One list for each season, or for each playlist: this season's, else the playlist's, else all.
    let top = &profile["top_operators"];
    let lists: Vec<&Value> = match operators {
        Some(o) => vec![o],
        None => [season.as_str(), playlist.unwrap_or("")].iter().find_map(|k| top.get(k)).map_or_else(|| top.as_object().into_iter().flatten().map(|(_, v)| v).collect(), |v| vec![v]),
    };
    let rows: Vec<&Value> = lists.iter().filter_map(|l| l.as_array()).flatten().collect();
    let text = |k: &str| profile[k].as_str().unwrap_or("").to_string();
    Career {
        user: text("user_id"),
        platform: text("platform"),
        level: n(&profile["level"]) as u32,
        flex: now("ranked_season_records"),
        solo: now("ranked_solo_season_records"),
        legend: now("legend_season_records"),
        // Whoever knows the match says which of them counts.
        now: 0,
        max2: best(Some(Generation::Ranked2)),
        max3: best(Some(Generation::Ranked3)),
        max: best(None),
        liked: liked(config, &rows),
        season: tracker::totals(config, profile, &season, playlist),
        seasons: seasons.into_iter().map(|s| s.1).collect(),
    }
}

/// The rank a player has now, the better one where they have two, and the best they ever had.
/// None without the list of seasons, and for whoever has none.
pub fn ranks(config: Option<&Value>, profile: &Value) -> (Option<Standing>, Option<Standing>) {
    let of = |h: &Held| h.there().then(|| Standing { name: h.name.clone(), high: h.order() / 10_000 }).filter(|s| s.high > 0 && config.is_some());
    let c = career(config, profile, None, None);
    ([&c.flex, &c.solo, &c.legend].into_iter().filter_map(of).max_by_key(|s| s.high), of(&c.max))
}

// ---- looking them up ----

#[derive(Default)]
struct Looked {
    config: Option<Arc<Value>>,
    profiles: HashMap<String, Value>,
    /// How often stats.cc has each of them in a match with you, over the last months.
    met: Option<HashMap<String, u32>>,
    /// The player's own operators this season: whose they are, and the list.
    own: Option<(String, Arc<Value>)>,
    /// When each was asked for: those with no profile there aren't asked for again and again.
    asked: HashMap<String, Instant>,
    /// Of those the list of who came together leaves out: whom they keep playing with, and how
    /// often over the last months. And when each of them was asked about.
    mates: HashMap<String, HashMap<String, u32>>,
    asked_mates: HashMap<String, Instant>,
    problem: Option<String>,
    busy: bool,
    turn: u64,
}

static LOOKED: Mutex<Option<Looked>> = Mutex::new(None);

fn looked<T>(f: impl FnOnce(&mut Looked) -> T) -> T {
    f(lock(&LOOKED).get_or_insert_with(Looked::default))
}

/// How long somebody without an answer is left alone.
const AGAIN: Duration = Duration::from_secs(90);
/// The most stats.cc takes in one look-up.
const AT_ONCE: usize = 10;

/// Looks up whoever on the board isn't known yet, all of them in one go. Told over and over
/// while the board is open; costs nothing once they are known. `stands` is how long an answer
/// does before it is looked up again.
pub fn look_up(sheet: &Sheet, stands: Option<Duration>) {
    look_closer(sheet);
    let rows = || sheet.teams.iter().flat_map(|t| &t.rows).filter(|r| open(r));
    let ids = looked(|l| {
        let due = |id: &str| l.asked.get(id).is_none_or(|t| if l.profiles.contains_key(id) { stands.is_some_and(|s| t.elapsed() > s) } else { t.elapsed() > AGAIN });
        let ids: Vec<String> = rows().map(|r| r.id.to_lowercase()).filter(|id| crate::avatars::is_id(id) && due(id)).take(AT_ONCE).collect();
        if l.busy || ids.is_empty() {
            return Vec::new();
        }
        l.busy = true;
        l.asked.extend(ids.iter().map(|id| (id.clone(), Instant::now())));
        ids
    });
    if ids.is_empty() {
        return;
    }
    let me = rows().find(|r| r.you).map(|r| r.id.to_lowercase()).filter(|id| crate::avatars::is_id(id));
    let _ = std::thread::Builder::new().name("padloom-lobby".into()).spawn(move || {
        let config = tracker::ask("/config");
        let now = tracker::current_season(config.as_deref().ok());
        let season = now.as_ref().map(|s| format!("&season={s}")).unwrap_or_default();
        let path = format!("/lobby?ids={}{season}", ids.join(","));
        let found = tracker::ask_again(&path);
        let first = looked(|l| {
            l.busy = false;
            l.turn += 1;
            l.problem = config.as_ref().err().or(found.as_ref().err()).cloned();
            l.config = config.ok().or(l.config.take());
            for p in found.ok().iter().flat_map(|f| f.as_array()).flatten() {
                if let Some(id) = p["id"].as_str() {
                    l.profiles.insert(id.to_lowercase(), p.clone());
                }
            }
            l.met.is_none()
        });
        // Whom you have met is asked once, and only adds to what the replays here say.
        if let (Some(id), Some(season)) = (me.as_ref().filter(|_| first), now)
            && let Ok(own) = tracker::ask(&format!("/profile/{id}/operators?season={season}"))
        {
            looked(|l| {
                l.own = Some((id.clone(), own));
                l.turn += 1;
            });
        }
        if let Some(met) = me.filter(|_| first).and_then(|id| tracker::ask(&format!("/profile/{id}/encounters?limit=100")).ok()) {
            let met = met.as_array().into_iter().flatten().filter_map(|e| Some((e["profile"]["id"].as_str()?.to_lowercase(), n(&e["count"]) as u32))).collect();
            looked(|l| {
                l.met = Some(met);
                l.turn += 1;
            });
        }
    });
}

/// How many of the people somebody plays with are asked for, those they play with most.
const FRIENDS: usize = 40;
/// How long it stands whom somebody plays with, and how long until it is asked again after no answer.
const STANDS: Duration = Duration::from_secs(6 * 3600);
const LATER: Duration = Duration::from_secs(600);

/// Looks up whom those play with whom the list of who came together leaves out. It misses some who
/// haven't been in many matches with the others yet.
fn look_closer(sheet: &Sheet) {
    let ids = looked(|l| {
        let due = |id: &String| l.asked_mates.get(id).is_none_or(|t| t.elapsed() > if l.mates.contains_key(id) { STANDS } else { LATER });
        let ids: Vec<String> = left_out(sheet).into_iter().filter(due).collect();
        l.asked_mates.extend(ids.iter().map(|id| (id.clone(), Instant::now())));
        ids
    });
    if ids.is_empty() {
        return;
    }
    let _ = std::thread::Builder::new().name("padloom-mates".into()).spawn(move || {
        for id in ids {
            if let Ok(list) = tracker::ask_again(&format!("/profile/{id}/encounters?limit={FRIENDS}&type=team")) {
                plays_with(&id, &list);
            }
        }
    });
}

/// Who is said to have come alone though others of their team came together: only they can be
/// missing from a group. Not where nobody can be: a party of Ranked Solo/Duo is two at most, and
/// who is in yours the game itself says.
pub fn left_out(sheet: &Sheet) -> Vec<String> {
    if playlist_of(&sheet.kind).is_some_and(|p| PLAYLISTS[p] == "ranked-solo") {
        return Vec::new();
    }
    let of = |(side, team): (usize, &super::Team)| {
        let groups = came_as(&team.rows, side == 0 || sheet.game == super::Game::Alone);
        let several = groups.iter().flatten().any(|n| *n > 0 && groups.iter().filter(|g| **g == Some(*n)).count() > 1);
        let alone = move |(r, g): (&super::Row, Option<usize>)| (several && g.is_none() && r.came == Some(0) && open(r)).then(|| r.id.to_lowercase()).filter(|id| crate::avatars::is_id(id));
        team.rows.iter().zip(groups).filter_map(alone).collect::<Vec<_>>()
    };
    sheet.teams.iter().enumerate().flat_map(of).collect()
}

/// Notes whom somebody plays with, from stats.cc's list of them: those who were on their side in
/// three matches or more over the last months. Strangers are next to never in it, but for who
/// plays so much, among so few, that the list is full: there only those count who stand out.
pub fn plays_with(id: &str, list: &Value) {
    let all: Vec<(String, u32)> = list.as_array().into_iter().flatten().filter_map(|e| Some((e["profile"]["id"].as_str()?.to_lowercase(), n(&e["count"]) as u32))).collect();
    let least = if all.len() >= FRIENDS { all.iter().map(|m| m.1).min().unwrap_or(0) * 2 } else { 0 }.max(MATES);
    looked(|l| {
        l.mates.insert(id.to_lowercase(), all.into_iter().filter(|m| m.1 >= least).collect());
        l.turn += 1;
    });
}

/// Goes up whenever something was looked up or written.
pub fn turn() -> u64 {
    looked(|l| l.turn)
}

/// Which of `PLAYLISTS` is meant; none is all of them together.
pub fn index(p: crate::siege::cfg::Playlist, kind: &str) -> Option<usize> {
    use crate::siege::cfg::Playlist::*;
    let of = |slug: &str| PLAYLISTS.iter().position(|p| *p == slug);
    match p {
        Match => playlist_of(kind),
        Flex => of("ranked"),
        Solo => of("ranked-solo"),
        Legend => of("legend-division"),
        Unranked => of("unranked"),
        Quick => of("quick-match"),
        All => None,
    }
}

/// Whether an operator attacks, by its name in addresses.
pub fn attacks(slug: &str) -> Option<bool> {
    looked(|l| Some(l.config.as_ref()?["operators"][slug]["side"].as_str()? == "attacker"))
}

/// A picture came in, or something else that is to be drawn.
pub fn came() {
    looked(|l| l.turn += 1);
}

/// Whether a look-up is on its way.
pub fn busy() -> bool {
    looked(|l| l.busy)
}

/// Why the ranks and averages are missing, if they are.
pub fn problem() -> Option<String> {
    looked(|l| l.problem.clone().filter(|_| l.profiles.is_empty()))
}

// ---- matches before ----

/// A match you were in: the profiles of your team, and of the other.
#[derive(Serialize, Deserialize, Clone, PartialEq, Debug, Default)]
#[serde(default)]
pub struct Met {
    pub id: String,
    pub sides: [Vec<String>; 2],
    /// Where and when it was, in seconds since 1970, and whether you won, where that is known.
    pub map: String,
    pub when: u64,
    pub won: Option<bool>,
    /// By profile, what went on between you and them: your kills of them, theirs of you, the
    /// damage you did to them and they to you.
    pub duels: BTreeMap<String, [u32; 4]>,
    /// Which profile you are, what was played, and how many rounds there are figures of with the
    /// damage you did in them.
    pub you: String,
    pub kind: String,
    pub rounds: u32,
    pub dealt: u32,
    /// The profiles that came into it with reverse friendly fire and kept it: see `punished`.
    /// None where nothing says.
    pub punished: Option<Vec<String>>,
}

/// The matches somebody was in with you before the one being played.
#[derive(Clone, PartialEq, Debug, Default)]
pub struct Before {
    pub with: u32,
    pub against: u32,
    /// Won and lost, of those that have a known result: together, then against each other.
    pub together: [u32; 2],
    pub apart: [u32; 2],
    /// The last of them: when, where, and whether on your team.
    pub last: Option<(u64, String, bool)>,
    pub duel: [u32; 4],
    /// How many stats.cc has, which doesn't say on which side they were.
    pub all: u32,
}

impl Before {
    pub fn matches(&self) -> u32 {
        (self.with + self.against).max(self.all)
    }
}

/// The most matches kept: some months of playing.
const KEPT: usize = 600;

/// Notes a match, or adds who came into it later. Says whether that was news.
pub fn note_match(all: &mut Vec<Met>, m: Met) -> bool {
    let Some(was) = all.iter_mut().find(|o| o.id == m.id) else {
        all.push(m);
        let over = all.len().saturating_sub(KEPT);
        all.drain(..over);
        return true;
    };
    let mut news = false;
    for (side, more) in was.sides.iter_mut().zip(m.sides) {
        for id in more {
            if !side.contains(&id) {
                side.push(id);
                news = true;
            }
        }
    }
    if was.map.is_empty() && !m.map.is_empty() {
        (was.map, news) = (m.map, true);
    }
    // The file of a replay may be copied or written again; the later time of a live one is right.
    if m.when > 0 && (was.when == 0 || m.when > was.when) {
        news |= m.when - was.when > 60;
        was.when = m.when;
    }
    if was.won.is_none() && m.won.is_some() {
        (was.won, news) = (m.won, true);
    }
    if m.rounds > was.rounds || m.rounds == was.rounds && m.dealt > was.dealt {
        (was.rounds, was.dealt, news) = (m.rounds, m.dealt, true);
    }
    for (old, new) in [(&mut was.you, m.you), (&mut was.kind, m.kind)] {
        if old.is_empty() && !new.is_empty() {
            (*old, news) = (new, true);
        }
    }
    if m.punished.is_some() && m.punished != was.punished {
        (was.punished, news) = (m.punished, true);
    }
    for (id, d) in m.duels {
        let o = was.duels.entry(id).or_default();
        for k in 0..4 {
            if d[k] > o[k] {
                (o[k], news) = (d[k], true);
            }
        }
    }
    news
}

/// The other matches somebody was in.
pub fn before(all: &[Met], but: &str, id: &str) -> Before {
    let mut b = Before::default();
    for m in all.iter().filter(|m| m.id != but) {
        let Some(side) = m.sides.iter().position(|s| s.iter().any(|p| p == id)) else { continue };
        let (count, ends) = if side == 0 { (&mut b.with, &mut b.together) } else { (&mut b.against, &mut b.apart) };
        *count += 1;
        if let Some(won) = m.won {
            ends[!won as usize] += 1;
        }
        if m.when > 0 && b.last.as_ref().is_none_or(|l| m.when > l.0) {
            b.last = Some((m.when, m.map.clone(), side == 0));
        }
        if let Some(d) = m.duels.get(id) {
            (0..4).for_each(|k| b.duel[k] += d[k]);
        }
    }
    b
}

/// What two players had to do with each other in the matches this PC knows: which those are, with
/// whether both were on the same team, and, where one of them is you, what went on between you:
/// your kills of them, theirs of you, and the damage each way.
#[derive(Clone, PartialEq, Debug, Default)]
pub struct Shared {
    pub matches: Vec<(String, bool)>,
    pub duel: Option<[u32; 4]>,
}

pub fn shared(me: &str, other: &str) -> Shared {
    kept(|k| shared_in(&k.met, &me.to_lowercase(), &other.to_lowercase()))
}

pub fn shared_in(all: &[Met], me: &str, other: &str) -> Shared {
    let mut out = Shared::default();
    for m in all {
        let side = |id: &str| m.sides.iter().position(|s| s.iter().any(|p| p == id));
        let (Some(a), Some(b)) = (side(me), side(other)) else { continue };
        out.matches.push((m.id.clone(), a == b));
        if let Some(d) = m.duels.get(other).filter(|_| m.you == me) {
            let sum = out.duel.get_or_insert_default();
            (0..4).for_each(|n| sum[n] += d[n]);
        }
    }
    out
}

/// The damage you did in the matches this PC knows, and over how many rounds: between two
/// moments, and of one playlist where one is given. None for anybody else, and for no rounds.
pub fn dealt(id: &str, [since, until]: [i64; 2], playlist: Option<&str>) -> Option<[u32; 2]> {
    kept(|k| dealt_in(&k.met, &id.to_lowercase(), [since, until], playlist))
}

pub fn dealt_in(all: &[Met], id: &str, [since, until]: [i64; 2], playlist: Option<&str>) -> Option<[u32; 2]> {
    let of = |m: &&Met| m.you == id && (since..until).contains(&(m.when as i64)) && playlist.is_none_or(|p| playlist_of(&m.kind).and_then(|n| PLAYLISTS.get(n)) == Some(&p));
    let sum = all.iter().filter(of).fold([0, 0], |s, m| [s[0] + m.dealt, s[1] + m.rounds]);
    (sum[1] > 0).then_some(sum)
}

/// Who came into a match with reverse friendly fire and kept it. That is a punishment for so many
/// matches, and goes on into the next one; what somebody only earns during a match ends with it.
/// None where it isn't said how they came in: the first round is missing, or its replay is.
pub fn punished(rounds: &[Past]) -> Option<Vec<String>> {
    let told = |number: u32| rounds.iter().find(|r| r.number == number && r.lines.iter().any(|l| l.reversed.is_some()));
    told(0)?;
    let mut all: Vec<(u32, String, [bool; 2])> = rounds.iter().flat_map(|r| r.lines.iter().filter(|l| !l.id.is_empty()).filter_map(|l| Some((r.number, l.id.to_lowercase(), l.reversed?)))).collect();
    all.sort();
    let mut ids: Vec<String> = all.iter().map(|a| a.1.clone()).collect();
    ids.sort();
    ids.dedup();
    ids.retain(|id| {
        let mut of = all.iter().filter(|a| a.1 == *id);
        let Some(first) = of.next() else { return false };
        // Who comes later has it from outside as well, if the round before was without them.
        let came = first.0.checked_sub(1).is_none_or(|before| told(before).is_some());
        came && first.2[0] && of.next_back().unwrap_or(first).2[1]
    });
    Some(ids)
}

/// How long such a punishment is taken to go on without word of it. It is counted in matches
/// played, and nobody can see how many of them somebody has played since.
const GOES_ON: Duration = Duration::from_secs(7 * 24 * 3600);

/// Whether somebody still has it as a match begins, by the last one they were in that says.
pub fn goes_on(all: &[Met], but: &str, id: &str, now: u64) -> bool {
    let lately = all.iter().filter(|m| m.id != but && now.saturating_sub(m.when) < GOES_ON.as_secs() && m.sides.iter().flatten().any(|p| p == id));
    lately.filter_map(|m| Some((m.when, m.punished.as_ref()?))).max_by_key(|m| m.0).is_some_and(|m| m.1.iter().any(|p| p == id))
}

/// How many other matches two of them were on the same side in.
fn together(all: &[Met], but: &str, a: &str, b: &str) -> u32 {
    all.iter().filter(|m| m.id != but && m.sides.iter().any(|s| s.iter().any(|p| p == a) && s.iter().any(|p| p == b))).count() as u32
}

/// How many matches two have to have been together in before they count as playing together. Your
/// own team is in every match you ever played, so strangers come together in it now and then;
/// two strangers on the other side of two of your matches hardly ever do.
const MATES: u32 = 3;
const FOES: u32 = 1;

/// Who of a team keeps playing together: a number for each group of them, from `first` on.
pub fn squads(all: &[Met], but: &str, ids: &[&str], yours: bool, first: usize) -> Vec<Option<usize>> {
    let enough = if yours { MATES } else { FOES };
    let mut group: Vec<usize> = (0..ids.len()).collect();
    for a in 0..ids.len() {
        for b in a + 1..ids.len() {
            if !ids[a].is_empty() && !ids[b].is_empty() && together(all, but, ids[a], ids[b]) >= enough {
                let (from, to) = (group[b], group[a]);
                group.iter_mut().filter(|g| **g == from).for_each(|g| *g = to);
            }
        }
    }
    let mut named: Vec<usize> = Vec::new();
    group
        .iter()
        .map(|g| {
            (group.iter().filter(|o| *o == g).count() > 1).then(|| {
                first + named.iter().position(|n| n == g).unwrap_or_else(|| {
                    named.push(*g);
                    named.len() - 1
                })
            })
        })
        .collect()
}

/// The number of the group each came in, by the list of who came together and by the game: 0 for
/// your own party, none for who came alone. In your party is whoever the game says is, and whoever
/// came with you: each knows of some the other misses.
fn came_as(rows: &[super::Row], yours: bool) -> Vec<Option<usize>> {
    let with = rows.iter().find(|r| yours && r.you).and_then(|r| r.came).filter(|n| *n > 0);
    let own = |r: &super::Row| yours && (r.you || r.party == Some(true) || with.is_some() && r.came == with);
    rows.iter().map(|r| if own(r) { Some(0) } else { r.came.filter(|n| *n > 0) }).collect()
}

/// The same groups as `squads` where it is known who came together, or None where nothing says so.
/// `often` is how many matches two of the rows played together, of those that were looked up
/// because the list has them alone.
fn parties(rows: &[super::Row], yours: bool, first: usize, often: &dyn Fn(usize, usize) -> u32) -> Option<Vec<Option<usize>>> {
    let you = rows.iter().find(|r| yours && r.you);
    if you.is_none_or(|r| r.party.is_none()) && rows.iter().all(|r| r.came.is_none()) {
        return None;
    }
    let mut of = came_as(rows, yours);
    // Whoever is said to be alone goes to those they keep playing with, and may bring along
    // somebody else who only knows them. Your own party is as the game has it.
    let mut alone: Vec<usize> = (0..rows.len()).filter(|r| of[*r].is_none() && rows[*r].came == Some(0)).collect();
    alone.sort_by(|a, b| rows[*a].id.cmp(&rows[*b].id));
    let mut next = of.iter().flatten().max().map_or(1, |n| n + 1);
    loop {
        let known = |a: usize, b: usize| a != b && of[b] != Some(0) && (of[b].is_some() || alone.contains(&b)) && often(a, b) > 0;
        let pairs = alone.iter().flat_map(|a| (0..rows.len()).map(move |b| (*a, b))).filter(|(a, b)| known(*a, *b));
        let Some((a, b)) = pairs.max_by_key(|(a, b)| (of[*b].is_some(), often(*a, *b))) else { break };
        let n = of[b].unwrap_or(next);
        next = next.max(n + 1);
        (of[a], of[b]) = (Some(n), Some(n));
        alone.retain(|r| *r != a && *r != b);
    }
    // By their own numbers and not by where they stand, so that a party keeps its colour as the
    // rows change places.
    let mut all: Vec<usize> = of.iter().flatten().copied().collect();
    all.sort_unstable();
    let several: Vec<usize> = all.chunk_by(|a, b| a == b).filter(|g| g.len() > 1).map(|g| g[0]).collect();
    Some(of.iter().map(|g| g.and_then(|n| several.iter().position(|s| *s == n)).map(|n| first + n)).collect())
}

/// A note about somebody, with the name they had when it was written.
#[derive(Serialize, Deserialize, Clone, PartialEq, Debug, Default)]
#[serde(default)]
pub struct Note {
    pub name: String,
    pub text: String,
}

/// The longest a note may be: a line on the board.
pub const LONGEST: usize = 60;

#[derive(Default)]
struct Kept {
    met: Vec<Met>,
    notes: BTreeMap<String, Note>,
}

static KEPT_HERE: Mutex<Option<Kept>> = Mutex::new(None);

/// A test, or a picture for a look, reads and writes none of the player's own files.
fn file(name: &str) -> Option<PathBuf> {
    (!cfg!(test) && std::env::var_os("PADLOOM_BOARD_BARE").is_none()).then(|| crate::storage::root().join(name))
}

fn read<T: serde::de::DeserializeOwned + Default>(name: &str) -> T {
    file(name).and_then(|f| std::fs::read(f).ok()).and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}

fn write(name: &str, what: &impl Serialize) {
    if let (Some(f), Ok(data)) = (file(name), serde_json::to_vec(what)) {
        let _ = crate::storage::write_atomic(&f, &data);
    }
}

fn kept<T>(f: impl FnOnce(&mut Kept) -> T) -> T {
    f(lock(&KEPT_HERE).get_or_insert_with(|| Kept { met: read("siege_met.json"), notes: read("siege_notes.json") }))
}

/// Seconds since 1970.
fn now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

/// Looks up who came punished into the matches of the last days, where that isn't known: they were
/// played without Padloom, or before it took note of that. Behind everything else, a match at a time.
pub fn catch_up(folder: PathBuf) {
    let _ = std::thread::Builder::new().name("padloom-before".into()).spawn(move || {
        unsafe {
            use windows_sys::Win32::System::Threading::{GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_LOWEST};
            SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_LOWEST);
        }
        catch_up_now(&folder);
    });
}

pub fn catch_up_now(folder: &std::path::Path) {
    for (id, rounds) in crate::replay::penalties(folder, GOES_ON) {
        let of = |k: &mut Kept| k.met.iter().position(|m| m.id == id && m.punished.is_none());
        if kept(|k| of(k)).is_none() {
            continue;
        }
        let Some(who) = punished(&rounds()) else { continue };
        kept(|k| {
            if let Some(n) = of(k) {
                k.met[n].punished = Some(who);
                write("siege_met.json", &k.met);
            }
        });
        looked(|l| l.turn += 1);
    }
}

/// Remembers who was in a match, from its rounds so far and how long ago the last one ended. Told
/// of the same ones over and over.
pub fn remember(rounds: &[Past], ended: Option<Duration>) {
    let Some(last) = rounds.last() else { return };
    let Some(team) = last.lines.iter().find(|l| l.you).map(|l| l.team) else { return };
    let mut m = Met { id: last.id.clone(), map: last.map.clone(), kind: last.kind.clone(), ..Default::default() };
    for l in rounds.iter().filter_map(|r| r.lines.iter().find(|l| l.you && !l.id.is_empty())) {
        (m.you, m.rounds, m.dealt) = (l.id.to_lowercase(), m.rounds + 1, m.dealt + l.dealt);
    }
    for l in rounds.iter().flat_map(|r| &r.lines).filter(|l| !l.id.is_empty()) {
        let (id, side) = (l.id.to_lowercase(), &mut m.sides[(l.team != team) as usize]);
        if !side.contains(&id) {
            side.push(id.clone());
        }
        if l.duel != [0; 4] {
            let d = m.duels.entry(id).or_default();
            (0..4).for_each(|k| d[k] += l.duel[k]);
        }
    }
    m.punished = punished(rounds);
    m.when = ended.map_or(0, |e| now().saturating_sub(e.as_secs()));
    // The score is only said by the replays; followed live it is counted, if nothing is missing.
    let whole = rounds.iter().enumerate().all(|(n, r)| r.number as usize == n && r.won.is_some());
    let score = last.score.or_else(|| whole.then(|| [0, 1].map(|t| rounds.iter().filter(|r| r.won == Some(t)).count() as u32)));
    m.won = score.filter(|s| crate::replay::over(*s, last.rounds) && s[0] != s[1]).map(|s| s[team] > s[1 - team]);
    remember_all(vec![m]);
}

/// Remembers matches, oldest first: those whose replays are still there, the first time.
pub fn remember_all(matches: Vec<Met>) {
    kept(|k| {
        let mut news = false;
        for m in matches {
            news |= note_match(&mut k.met, m);
        }
        if news {
            write("siege_met.json", &k.met);
        }
    });
}

pub fn note(id: &str) -> Option<Note> {
    kept(|k| k.notes.get(&id.to_lowercase()).cloned())
}

/// Writes a note, or with nothing in it takes the one there was away.
pub fn set_note(id: &str, name: &str, text: &str) {
    let text: String = text.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(LONGEST).collect();
    let news = kept(|k| {
        let id = id.to_lowercase();
        let note = Note { name: name.to_string(), text };
        if k.notes.get(&id).map_or("", |n| &n.text) == note.text {
            return false;
        }
        if note.text.is_empty() { k.notes.remove(&id) } else { k.notes.insert(id, note) };
        write("siege_notes.json", &k.notes);
        true
    });
    if news {
        looked(|l| l.turn += 1);
    }
}

/// Whether a player may be told by who they are. Whoever hides their name isn't: their level and
/// figures, or that you met them before, would give it away.
pub fn open(r: &super::Row) -> bool {
    r.you || !r.hidden
}

/// Whether somebody's profile may be opened from a board: not that of who hides their name, nor
/// while the player has it hidden.
pub fn opens(cfg: &crate::siege::cfg::Cfg, r: &super::Row, team: usize) -> bool {
    use crate::siege::names::{Kin, hidden};
    !r.id.is_empty() && open(r) && !hidden(cfg, Kin::of(r.you, team == 0))
}

/// Puts everything known from elsewhere on a board, with the careers of one playlist.
pub fn fill(sheet: &mut Sheet, playlist: Option<usize>) {
    let mut first = 0;
    // Whichever playlist the figures are asked of, the rank is that of the match.
    let played = playlist_of(&sheet.kind);
    let alone = sheet.game == super::Game::Alone;
    for (side, team) in sheet.teams.iter_mut().enumerate() {
        // Among everybody are also those who came with you.
        let yours = side == 0 || alone;
        let ids: Vec<String> = team.rows.iter().map(|r| if open(r) { r.id.to_lowercase() } else { String::new() }).collect();
        let mates: Vec<HashMap<String, u32>> = looked(|l| ids.iter().map(|id| l.mates.get(id).cloned().unwrap_or_default()).collect());
        let often = |a: usize, b: usize| [(a, b), (b, a)].iter().filter_map(|(a, b)| mates[*a].get(&ids[*b])).max().copied().unwrap_or(0);
        kept(|k| {
            // Where it is said who came together nobody has to be guessed, however often or seldom
            // they played with each other before.
            let guessed = || squads(&k.met, &sheet.id, &ids.iter().map(String::as_str).collect::<Vec<_>>(), yours, first);
            let groups = parties(&team.rows, yours, first, &often).unwrap_or_else(guessed);
            for ((row, id), squad) in team.rows.iter_mut().zip(&ids).zip(groups) {
                first = first.max(squad.map_or(0, |s| s + 1));
                row.squad = squad;
                // Until a round of this match has said so itself.
                if sheet.live && row.reversed == super::Reversed::Unsaid && goes_on(&k.met, &sheet.id, id, now()) {
                    row.reversed = super::Reversed::GoesOn;
                }
                row.met = if row.you || row.hidden { Before::default() } else { before(&k.met, &sheet.id, id) };
                row.note = k.notes.get(id).map(|n| n.text.clone()).unwrap_or_default();
            }
        });
        looked(|l| {
            for (row, id) in team.rows.iter_mut().zip(&ids) {
                let own = l.own.as_ref().filter(|o| o.0 == *id).map(|o| &*o.1);
                row.career = l.profiles.get(id).map(|p| {
                    let mut c = career(l.config.as_deref(), p, own, playlist);
                    c.stands(played);
                    c
                });
                if let Some(met) = l.met.as_ref().and_then(|m| m.get(id)).filter(|_| !row.you && !row.hidden) {
                    // The match being played may be among those stats.cc counts already; it isn't one
                    // of before, and there is no telling, so what is known here goes first.
                    row.met.all = *met;
                }
            }
        });
        let played: Vec<Totals> = team.rows.iter().filter_map(|r| r.career.as_ref()).map(|c| c.season).filter(|t| t.matches > 0.0).collect();
        let mean = |f: &dyn Fn(&Totals) -> f64| played.iter().map(f).sum::<f64>() / played.len() as f64;
        team.counted = played.len();
        team.average = (!played.is_empty()).then(|| [mean(&|t| t.matches), mean(&Totals::kd), mean(&|t| t.kills / t.matches), mean(&Totals::win_rate)]);
    }
}
