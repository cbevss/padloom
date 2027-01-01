//! The columns of the scoreboard: which there are and how wide, what stands in them for a
//! player, what they go by when the rows are put in order, and what each heading means.

use super::Row;
use super::known::{Held, Liked};
use crate::lang::{meant, tr};
use crate::siege::cfg::{Cfg, Col, Column};

/// Where a column stands, from the end of the team's panel.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Place {
    pub what: Col,
    pub l: f32,
    pub r: f32,
}

/// What is left free before the first column: the party's mark is there.
const LEAD: f32 = 22.0;
/// A name is no narrower than this, whatever else is asked for.
const NAME: f32 = 176.0;
const PLAY_NAME: f32 = 236.0;

/// Whether a column counts rounds, which some matches don't have.
fn of_rounds(what: Col) -> bool {
    use Col::*;
    matches!(what, Entries | Opened | Fell | EntryDiff | Kpr | Dpr | Srv | Clutch | Dealt | Taken | Heads | PlayHs | Trades | Apr | Dea | Survived)
}

/// The columns of a match without rounds: what everybody has done comes first, the kills in front,
/// and then whatever else the settings have that isn't about rounds.
pub fn without_rounds(cfg: &Cfg, wide: f32) -> Vec<Place> {
    use Col::*;
    let of = |what: Col, wide: f32| Column { what, on: true, wide };
    let play = &cfg.columns.play;
    let name = play.iter().find(|c| c.what == Name).map_or(PLAY_NAME, |c| c.wide);
    let first = [of(Name, name), of(Kills, 64.0), of(Deaths, 64.0), of(Assists, 64.0), of(PlayKd, 72.0)];
    let more = play.iter().filter(|c| c.on && !of_rounds(c.what) && c.what != Kda && first.iter().all(|f| f.what != c.what));
    spread(first.iter().chain(more).copied().collect(), PLAY_NAME, wide, true)
}

/// The columns of a page, from left to right over so wide a row; `fill` has them take up all
/// of it whatever the settings say.
pub fn places(cfg: &Cfg, career: bool, wide: f32, fill: bool) -> Vec<Place> {
    let c = &cfg.columns;
    let mut all: Vec<Column> = Vec::new();
    for one in if career { &c.career } else { &c.play } {
        if !one.on && one.what != Col::Name {
            continue;
        }
        // One column for all of it, or one for each part.
        let parts: &[Col] = match one.what {
            Col::Kda if !c.kda_one => &[Col::Kills, Col::Deaths, Col::Assists],
            Col::Entries if !c.entries_one => &[Col::Opened, Col::Fell, Col::EntryDiff],
            _ => &[],
        };
        if parts.is_empty() {
            all.push(*one);
        } else {
            all.extend(parts.iter().map(|p| Column { what: *p, on: true, wide: (one.wide / 3.0).max(50.0) }));
        }
    }
    let mut seen = Vec::new();
    all.retain(|c| !seen.contains(&c.what) && { seen.push(c.what); true });
    spread(all, if career { NAME } else { PLAY_NAME }, wide, c.fit || fill)
}

/// Gives each column its part of so wide a row, the name no less than `least`.
fn spread(all: Vec<Column>, least: f32, wide: f32, fill: bool) -> Vec<Place> {
    let room = wide - LEAD;
    let sum: f32 = all.iter().map(|c| c.wide).sum();
    let name = all.iter().position(|c| c.what == Col::Name);
    let mut wides: Vec<f32> = all.iter().map(|c| c.wide).collect();
    if sum > room {
        // The name gives way first, and then all of them alike.
        let mut over = sum - room;
        if let Some(n) = name {
            let gives = (wides[n] - least).clamp(0.0, over);
            wides[n] -= gives;
            over -= gives;
        }
        if over > 0.0 {
            let keep = name.map_or(0.0, |n| wides[n]).min(room * 0.5);
            let rest: f32 = wides.iter().enumerate().filter(|(n, _)| Some(*n) != name).map(|(_, w)| w).sum();
            let by = (room - keep) / rest.max(1.0);
            wides.iter_mut().enumerate().for_each(|(n, w)| if Some(n) == name { *w = keep } else { *w *= by });
        }
    } else if fill && sum > 0.0 {
        let by = room / sum;
        wides.iter_mut().for_each(|w| *w *= by);
    }
    let mut x = LEAD;
    let one = |(c, w): (&Column, &f32)| {
        let l = x;
        x += w;
        Place { what: c.what, l, r: x }
    };
    all.iter().zip(&wides).map(one).collect()
}

/// A heading, as short as the column has it.
pub fn heading(what: Col) -> &'static str {
    match what {
        Col::Name => meant("Player", "Player name"),
        Col::Flex => tr("Flex"),
        Col::Solo => tr("Solo/Duo"),
        Col::Level => tr("Level"),
        Col::Matches => tr("Matches"),
        Col::Wr => tr("WR"),
        Col::Kd | Col::PlayKd => tr("KD"),
        Col::Kpm => tr("KPM"),
        Col::Hs | Col::PlayHs => tr("HS%"),
        Col::Atk => tr("ATK"),
        Col::Def => tr("DEF"),
        Col::Max2 => tr("Max 2.0"),
        Col::Max3 => tr("Max 3.0"),
        Col::Rank => tr("Rank"),
        Col::Max => tr("Max rank"),
        Col::Score => tr("Score"),
        Col::Kda => tr("K / D / A"),
        Col::Kills => meant("K", "Kills"),
        Col::Deaths => meant("D", "Deaths"),
        Col::Assists => meant("A", "Assists"),
        Col::Entries => tr("Entries (+/-)"),
        Col::Opened => tr("Entry K"),
        Col::Fell => tr("Entry D"),
        Col::EntryDiff => tr("Entry +/-"),
        Col::Kpr => tr("KPR"),
        Col::Dpr => tr("DPR"),
        Col::Srv => tr("SRV"),
        Col::Clutch => tr("1vX"),
        Col::Ping => tr("Ping"),
        Col::Dealt => tr("Damage"),
        Col::Taken => tr("Taken"),
        Col::Heads => tr("HS"),
        Col::Apr => tr("APR"),
        Col::Dea => tr("Deaths/R"),
        Col::Trades => tr("Trades"),
        Col::Survived => tr("Lived"),
    }
}

/// What a heading is about, and how its figures are worked out.
pub fn meaning(what: Col) -> &'static str {
    match what {
        Col::Name => tr("The player, with the operator they play and who came with whom."),
        Col::Flex => tr("The rank they have in Ranked Flex this season."),
        Col::Solo => tr("The rank they have in Ranked Solo/Duo this season."),
        Col::Level => tr("Their clearance level."),
        Col::Matches => tr("Matches played this season in the chosen playlist."),
        Col::Wr => tr("Matches won out of all matches played this season."),
        Col::Kd => tr("Kills divided by deaths, this season."),
        Col::Kpm => tr("Kills divided by matches, this season."),
        Col::Hs => tr("Kills by a headshot out of all kills, this season."),
        Col::Atk => tr("The attackers they play most."),
        Col::Def => tr("The defenders they play most."),
        Col::Max2 => tr("The highest rank they ever reached in Ranked 2.0."),
        Col::Max3 => tr("The highest rank they ever reached in Ranked 3.0."),
        Col::Rank => tr("The rank they have this season in the ranked playlist being played. In other matches, or without a rank in it, the highest they have this season."),
        Col::Max => tr("The highest rank they ever reached in Ranked 1.0, 2.0 or 3.0, with the badge of the one it was in. stats.cc knows ranks from Y7S4 on."),
        Col::Score => tr("Points in this match, as the game counts them."),
        Col::Kda => tr("Kills, deaths and assists in this match."),
        Col::Kills => tr("Kills in this match."),
        Col::Deaths => tr("Deaths in this match."),
        Col::Assists => tr("Assists in this match."),
        Col::Entries => tr("Rounds in which they made the first kill, rounds in which they were the first to die, and the difference."),
        Col::Opened => tr("Rounds in which they made the first kill."),
        Col::Fell => tr("Rounds in which they were the first to die."),
        Col::EntryDiff => tr("First kills less first deaths."),
        Col::Kpr => tr("Kills divided by the rounds they played."),
        Col::Dpr => tr("Damage to opponents divided by the rounds they played."),
        Col::Srv => tr("Rounds they survived out of the rounds they played."),
        Col::Clutch => tr("Rounds won as the last of their team alive."),
        Col::Ping => tr("How long the server takes to answer them, in milliseconds."),
        Col::Dealt => tr("Damage done to opponents in this match."),
        Col::Taken => tr("Health lost in this match."),
        Col::Heads => tr("Kills by a headshot in this match."),
        Col::PlayHs => tr("Kills by a headshot out of all kills in this match."),
        Col::PlayKd => tr("Kills divided by deaths in this match."),
        Col::Apr => tr("Assists divided by the rounds they played."),
        Col::Dea => tr("Deaths divided by the rounds they played."),
        Col::Trades => tr("Kills of an opponent who had just killed a teammate."),
        Col::Survived => tr("Rounds they survived."),
    }
}

/// What stands in a column.
#[derive(Clone, PartialEq, Debug)]
pub enum Figure<'a> {
    /// Nobody knows.
    Unknown,
    Words(String),
    Rank(&'a Held),
    /// Known to have none; the badge that says so.
    Unranked(&'static str),
    Operators(&'a [Liked]),
}

fn rate(v: f64) -> String {
    format!("{v:.2}")
}

fn percent(v: f64) -> String {
    format!("{}%", v.round())
}

/// So many more or fewer: "+2", "-1", and "0" for level.
fn more(n: i64) -> String {
    if n == 0 { "0".into() } else { format!("{n:+}") }
}

/// Entries as they are written: "2 / 1 (+1)".
fn entries(r: &Row) -> String {
    format!("{} / {} ({})", r.opened, r.fell, more(r.opened as i64 - r.fell as i64))
}

/// What a column has of a player.
pub fn figure<'a>(cfg: &Cfg, what: Col, r: &'a Row) -> Figure<'a> {
    let (no_ranks, no_stats) = (cfg.hide.streamer && cfg.hide.ranks, cfg.hide.streamer && cfg.hide.stats);
    let career = r.career.as_ref();
    let rank = |h: Option<&'a Held>, none: &'static str| match h {
        Some(h) if !no_ranks => if h.there() { Figure::Rank(h) } else { Figure::Unranked(none) },
        _ => Figure::Unknown,
    };
    match what {
        Col::Flex => rank(career.map(|c| &c.flex), "v7-unranked"),
        Col::Solo => rank(career.map(|c| &c.solo), "v7-unranked"),
        Col::Max2 => rank(career.map(|c| &c.max2), "unranked"),
        Col::Max3 => rank(career.map(|c| &c.max3), "v7-unranked"),
        Col::Rank => rank(career.map(|c| c.current()), "v7-unranked"),
        Col::Max => rank(career.map(|c| &c.max), "v7-unranked"),
        Col::Atk | Col::Def => career.map(|c| &c.liked[(what == Col::Def) as usize][..]).filter(|l| !l.is_empty() && !no_stats).map_or(Figure::Unknown, |l| Figure::Operators(&l[..l.len().min(2)])),
        _ => {
            let of_career = matches!(what, Col::Level | Col::Matches | Col::Wr | Col::Kd | Col::Kpm | Col::Hs);
            let Some(v) = value(what, r).filter(|_| !(of_career && no_stats)) else { return Figure::Unknown };
            Figure::Words(match what {
                Col::Kda => format!("{} / {} / {}", r.sums[1], r.sums[2], r.sums[3]),
                Col::Entries => entries(r),
                Col::EntryDiff => more(v as i64),
                Col::Wr | Col::Hs | Col::Srv | Col::PlayHs => percent(v),
                Col::Kd | Col::Kpm | Col::Kpr | Col::PlayKd | Col::Apr | Col::Dea => rate(v),
                _ => format!("{}", v.round()),
            })
        }
    }
}

/// What the rows are put in order by, larger for more. None where it isn't known; a zero is one
/// that was counted.
pub fn value(what: Col, r: &Row) -> Option<f64> {
    let c = r.career.as_ref();
    let season = c.map(|c| c.season);
    let played = season.filter(|t| t.matches > 0.0);
    let held = |h: Option<&Held>| h.filter(|h| h.there()).map(|h| h.order() as f64);
    let rounds = (r.rounds > 0).then_some(());
    let each = |v: u32| r.per_round(v).map(f64::from);
    let [score, k, d, a] = r.sums.map(f64::from);
    match what {
        Col::Name => None,
        Col::Flex => held(c.map(|c| &c.flex)),
        Col::Solo => held(c.map(|c| &c.solo)),
        Col::Max2 => held(c.map(|c| &c.max2)),
        Col::Max3 => held(c.map(|c| &c.max3)),
        Col::Rank => held(c.map(|c| c.current())),
        Col::Max => held(c.map(|c| &c.max)),
        Col::Atk | Col::Def => c.and_then(|c| c.liked[(what == Col::Def) as usize].first()).map(|l| l.rounds as f64),
        Col::Level => c.map(|c| c.level as f64).filter(|l| *l > 0.0),
        Col::Matches => season.map(|t| t.matches),
        Col::Wr => played.map(|t| t.win_rate()),
        Col::Kd => played.map(|t| t.kd()),
        Col::Kpm => played.map(|t| t.kills / t.matches),
        Col::Hs => played.filter(|t| t.aimed > 0.0).map(|t| t.headshot_rate()),
        Col::Score => Some(score),
        // Kills first, then the fewer deaths, then assists.
        Col::Kda => Some(k * 10_000.0 - d * 100.0 + a),
        Col::Kills => Some(k),
        Col::Deaths => Some(d),
        Col::Assists => Some(a),
        Col::PlayKd => Some(crate::tracker::ratio(k, d)),
        Col::Entries | Col::EntryDiff => rounds.map(|_| r.opened as f64 - r.fell as f64),
        Col::Opened => rounds.map(|_| r.opened as f64),
        Col::Fell => rounds.map(|_| r.fell as f64),
        Col::Kpr => each(r.kills),
        Col::Dpr => each(r.dealt),
        Col::Srv => each(r.lived).map(|v| v * 100.0),
        Col::Survived => rounds.map(|_| r.lived as f64),
        Col::Clutch => rounds.map(|_| r.clutches as f64),
        Col::Ping => r.ping.map(f64::from),
        Col::Dealt => rounds.map(|_| r.dealt as f64),
        Col::Taken => rounds.map(|_| r.taken as f64),
        Col::Heads => rounds.map(|_| r.headshots as f64),
        Col::PlayHs => (r.kills > 0).then(|| 100.0 * r.headshots as f64 / r.kills as f64),
        Col::Apr => each(r.assists),
        Col::Dea => rounds.map(|_| (r.rounds - r.lived) as f64 / r.rounds as f64),
        Col::Trades => rounds.map(|_| r.trades as f64),
    }
}

/// Whether less is better in a column.
pub fn less(what: Col) -> bool {
    matches!(what, Col::Ping | Col::Deaths | Col::Fell | Col::Dea | Col::Taken)
}

/// How a column is first put in order: the most on top, but names and pings from the start.
pub fn falls(what: Col) -> bool {
    !matches!(what, Col::Name | Col::Ping)
}

/// Puts a team in order. Whoever a column says nothing about comes last, whichever way it goes,
/// and those who are level keep their places.
pub fn sort(rows: &mut [Row], by: Option<(Col, bool)>, you_top: bool) {
    use std::cmp::Ordering::Equal;
    if let Some((what, falling)) = by {
        rows.sort_by(|a, b| {
            let turn = |o: std::cmp::Ordering| if falling { o.reverse() } else { o };
            if what == Col::Name {
                return turn(a.name.to_lowercase().cmp(&b.name.to_lowercase()));
            }
            match (value(what, a), value(what, b)) {
                (Some(x), Some(y)) => turn(x.partial_cmp(&y).unwrap_or(Equal)),
                (x, y) => x.is_none().cmp(&y.is_none()),
            }
        });
    }
    if you_top {
        rows.sort_by_key(|r| !r.you);
    }
}
