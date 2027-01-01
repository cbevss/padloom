//! Siege's own match replays, read for the numbers on its scoreboard. With Match Replay on, the
//! game writes a file as each round ends, and in it is every player's row: kills, deaths,
//! assists and score, with who killed whom. So the moment the last round is in, Padloom can say
//! how the match went by itself. The files are only read: nothing is changed, moved or sent.
//!
//! What the files look like was learnt from r6-dissect (see NOTICE.md) and from comparing the
//! figures with finished matches.

use crate::board::{Ban, End, Line, Past};
use crate::model::Player;
use crate::fights::{Hit, Kill as Death, Report, Someone};
use std::collections::{HashMap, HashSet};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

/// The most a round may unpack to; a real one is around 35 MB.
const MOST: usize = 300 << 20;
/// How long a match's score stands after a round. In the matches looked at, the next one came a
/// little over five minutes later at the most; none by now means the player left.
const PLAYING: Duration = Duration::from_secs(7 * 60);
/// How long the final score stands.
const FINAL: Duration = Duration::from_secs(60);
/// The game writes a round in one go, in under a second; one just begun is left this long.
const WRITTEN: Duration = Duration::from_millis(1200);

/// One round, as the player Padloom looks for played it.
#[derive(Clone, PartialEq, Debug, Default)]
pub struct Round {
    /// The match it belongs to, by the same id stats.cc gives it.
    pub id: String,
    pub kind: u32,
    /// Which round it was, from 0.
    pub number: u32,
    /// How many rounds a match has, and how many more in overtime.
    pub rounds: [u32; 2],
    /// The rounds won by each team once this one was over.
    pub score: [u32; 2],
    /// The damage of the round.
    pub damage: Report,
    /// The round as the scoreboard needs it: everybody's.
    pub past: Past,
}

impl Round {
    /// Whether the match ended with it: by its score, or because the game says so, as when a
    /// team gave up.
    pub fn last(&self) -> bool {
        self.past.end.is_some() || over(self.score, self.rounds)
    }
}

// ---- the file ----

pub(crate) fn u32_at(b: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(b.get(at..at + 4)?.try_into().ok()?))
}

/// Where a run of bytes is next, from a place on.
pub(crate) fn find(b: &[u8], what: &[u8], from: usize) -> Option<usize> {
    memchr::memmem::find(b.get(from..)?, what).map(|i| i + from)
}

/// The facts at the front of the file: names and their values, in the order they stand. The
/// ones about each player come in a row, a player at a time.
fn facts(b: &[u8]) -> Vec<(String, String)> {
    // The first is "playerid", written like the rest: how long it is, nothing, the letters.
    let Some(mut at) = find(b, b"\x08\0\0\0\0\0\0\0playerid", 0) else { return Vec::new() };
    let mut word = || -> Option<String> {
        let long = u32_at(b, at)? as usize;
        if long > 300 || u32_at(b, at + 4)? != 0 {
            return None;
        }
        let text = String::from_utf8_lossy(b.get(at + 8..at + 8 + long)?).into_owned();
        at += 8 + long;
        Some(text)
    };
    let mut all = Vec::new();
    while let (Some(name), Some(value)) = (word(), word()) {
        all.push((name, value));
    }
    all
}

/// What was packed after the facts: many small packed pieces, joined again.
fn unpack(b: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity((b.len() * 5).min(MOST));
    let mut at = 0;
    while let Some(start) = find(b, &[0x28, 0xB5, 0x2F, 0xFD], at) {
        at = start + 4;
        let Ok(piece) = zstd::stream::read::Decoder::with_buffer(&b[start..]) else { continue };
        let mut piece = piece.single_frame();
        let before = out.len();
        let room = (MOST - before) as u64;
        match piece.by_ref().take(room).read_to_end(&mut out) {
            Ok(_) => at = (b.len() - piece.finish().len()).max(at),
            Err(_) => out.truncate(before),
        }
        if out.len() >= MOST {
            break;
        }
    }
    out
}

/// A player in a round.
#[derive(Default, Debug)]
pub(crate) struct Seat {
    id: String,
    name: String,
    operator: String,
    /// The number of the operator's picture.
    portrait: u64,
    pub(crate) team: usize,
    /// The name the round's events know them by: "YOU" for whoever was playing on this PC.
    shown: String,
    /// Which row of the scoreboard is theirs; none for someone who wasn't there.
    pub(crate) row: Option<u32>,
    /// Where the round has them dying last.
    pub(crate) died: Option<usize>,
    /// What the round knows them by where it says whether they have the penalty, and what it
    /// said of that first and last.
    switch: Option<[u8; 8]>,
    reversed: Option<[bool; 2]>,
    /// Kills, deaths, assists and score as the round began, and as it ended.
    before: [Option<u32>; 4],
    after: [u32; 4],
}

/// Someone killed someone, as the list at the top of the screen had it.
pub(crate) struct Kill {
    at: usize,
    pub(crate) of: Option<usize>,
    names: (Vec<u8>, Vec<u8>),
    headshot: bool,
    /// Whose kill the scoreboard counted it as.
    pub(crate) credit: Option<usize>,
}

const KILLS: [u8; 4] = [0x1C, 0xD2, 0xB1, 0x9D];
const DEATHS: [u8; 4] = [0xCD, 0x9C, 0x5D, 0x72];
const ASSISTS: [u8; 4] = [0x4D, 0x73, 0x7F, 0x9E];
const POINTS: [u8; 4] = [0xEC, 0xDA, 0x4F, 0x80];
/// A name coming into the round, and the profile it belongs to.
const NAME: [u8; 5] = [0x22, 0x07, 0x94, 0x9B, 0xDC];
const PROFILE: [u8; 5] = [0x8A, 0x50, 0x9B, 0xD0, 0x24];
/// Whoever is there as a round begins is named this early in it: within the first 0.5 MB in 224
/// rounds looked at, and nobody who came in later before 11 MB.
const NAMED_BY: usize = 2 << 20;
/// Whether what a player does to their own team comes back to them: 1 or 0. It is set up right
/// after their name, and said again whenever it changes. A round begins with how the one before
/// left it.
const PENALTY: [u8; 5] = [0x4A, 0xCD, 0x2D, 0x46, 1];
/// A line of the list of kills, and the things it says.
const LINE: [u8; 9] = [0x59, 0x34, 0xE5, 0x8B, 0x04, 0, 0, 0, 0];
const KILLER: [u8; 4] = [0xD9, 0x13, 0x3C, 0xBA];
const KILLED: [u8; 4] = [0xAC, 0x19, 0x0F, 0x70];
const HEADSHOT: [u8; 4] = [0xC3, 0x5B, 0xA4, 0x4E];

/// The things said one after another from a place on: what it is, and its value.
fn things(b: &[u8], mut at: usize, most: usize) -> Vec<([u8; 4], &[u8])> {
    let mut all = Vec::new();
    while all.len() < most {
        let (Some(what), Some(&long)) = (b.get(at..at + 4), b.get(at + 4)) else { break };
        let Some(value) = b.get(at + 5..at + 5 + long as usize) else { break };
        all.push(([what[0], what[1], what[2], what[3]], value));
        at += 5 + long as usize;
        if b.get(at) != Some(&0x22) {
            break;
        }
        at += 1;
    }
    all
}

/// Who played, and on which team, as the facts at the front have it.
fn seats_in(facts: &[(String, String)]) -> Option<Vec<Seat>> {
    let mut seats: Vec<Seat> = Vec::new();
    for (name, value) in facts {
        match (name.as_str(), seats.last_mut()) {
            ("playerid", _) => seats.push(Seat::default()),
            ("profileid", Some(s)) => s.id = value.clone(),
            ("playername", Some(s)) => s.name = value.clone(),
            ("rolename", Some(s)) => s.operator = value.clone(),
            ("roleportrait", Some(s)) => s.portrait = value.parse().unwrap_or(0),
            ("team", Some(s)) => s.team = value.parse::<usize>().ok().filter(|t| *t < 2)?,
            _ => {}
        }
    }
    Some(seats)
}

/// The score a round ended with, the side of whoever was playing on this PC first, and whether
/// it ended the match. The facts at the front of the file are enough for it.
fn score_after(facts: &[(String, String)]) -> Option<([u32; 2], bool)> {
    let fact = |name: &str| facts.iter().find(|f| f.0 == name).map(|f| f.1.as_str());
    let number = |name: &str| fact(name).and_then(|v| v.parse::<u32>().ok());
    let playing = fact("recordingprofileid")?;
    let team = seats_in(facts)?.iter().find(|s| s.id == playing)?.team;
    let score = [number("teamscore0")?, number("teamscore1")?];
    Some(([score[team], score[1 - team]], over(score, [number("roundspermatch")?, number("roundspermatchovertime").unwrap_or(0)])))
}

/// The round a file holds, for a player: the one with that profile or name, or else whoever
/// was playing on this PC. None when it isn't a finished round Padloom can read.
pub fn read(b: &[u8], who: &Player) -> Option<Round> {
    if !b.starts_with(b"dissect") {
        return None;
    }
    let facts = facts(b);
    let fact = |name: &str| facts.iter().find(|f| f.0 == name).map(|f| f.1.as_str());
    let number = |name: &str| fact(name).and_then(|v| v.parse::<u32>().ok());
    let mut seats = seats_in(&facts)?;
    let started = [number("startingteamscore0")?, number("startingteamscore1")?];
    let score = [number("teamscore0")?, number("teamscore1")?];
    let body = unpack(b);
    let back = seat_all(&body, &mut seats);
    let rises = follow_rows(&body, &mut seats);
    follow_penalties(&body, &mut seats);
    let kills = kill_list(&body, &seats, &rises);

    let playing = fact("recordingprofileid").unwrap_or("");
    let me = seats
        .iter()
        .position(|s| !who.id.is_empty() && s.id.eq_ignore_ascii_case(&who.id))
        .or_else(|| seats.iter().position(|s| !who.username.is_empty() && s.name.eq_ignore_ascii_case(&who.username)))
        .or_else(|| seats.iter().position(|s| s.id == playing))?;
    let mine = &seats[me];
    mine.row?;
    let id = fact("id")?.to_string();
    let which = number("roundnumber").unwrap_or(0);
    let damage = damage(&body, &seats, &kills, me, Report { id: id.clone(), number: which, ..Default::default() });
    let map = fact("worldid").and_then(|v| v.parse().ok()).unwrap_or(0);
    let kind = number("matchtype").unwrap_or(0);
    let rounds = [number("roundspermatch")?, number("roundspermatchovertime").unwrap_or(0)];
    let picks = picks(&body);
    // Only the round that ended the match has this, said of whoever played on this PC: 1 is a
    // match lost, 2 one won, and 5 one the others gave up. 7 is one that was called off.
    let end = number("matchresult").map(|how| match (how, seats.iter().find(|s| s.id == playing)) {
        (2 | 5, Some(s)) => End::Won(s.team),
        (1, Some(s)) => End::Won(1 - s.team),
        _ => End::Level,
    });
    let mut past = Past {
        id: id.clone(),
        number: which,
        map: map_name(map).to_string(),
        kind: match fact("playlistcategory") {
            // The kind of match doesn't tell these two apart: a flex one can be 2 or 22.
            Some("459529061869") => "Ranked Solo/Duo",
            Some("245225348570") => "Ranked Flex",
            _ => kind_name(kind),
        }
        .to_string(),
        mode: if fact("gamemodeid") == Some("327933806") { "Bomb" } else { "" }.to_string(),
        rounds,
        score: Some(score),
        won: (0..2).find(|&t| score[t] > started[t]),
        attack: attacking(&picks, &seats),
        site: site(&body),
        lines: lines(&seats, &kills, &damage, me, (0..2).find(|&t| score[t] > started[t])),
        bans: picks.into_iter().filter(|p| p.2).map(|p| Ban { attacker: p.1, operator: operator_name(p.0).to_string(), by: None }).collect(),
        live: false,
        end,
        back,
        ..Default::default()
    };
    past.tell(&damage);
    let mut damage = damage;
    damage.map = past.map.clone();
    damage.attack = past.attack.map(|t| t == mine.team);
    damage.won = past.won.map(|t| t == mine.team);
    Some(Round { id, kind, number: which, rounds, score, damage, past })
}

/// Where somebody is to come in, or what is to be defended, by its name; and what follows the
/// name of the site that was settled on, where the game goes through others before it.
const PLACE: [u8; 4] = [0xAF, 0x98, 0x99, 0xCA];
const SETTLED: [u8; 5] = [0xFC, 0xC6, 0xA8, 0x60, 1];

/// The site that was defended in a round: "2F Armory Lockers, 2F Archives". Both bombs are in the
/// one name, which tells it from where the attackers come in.
fn site(b: &[u8]) -> String {
    let b = &b[..b.len().min(PICKS_BY)];
    let mut found = (false, String::new());
    for p in memchr::memmem::find_iter(b, &PLACE) {
        let name = b.get(p + 4).and_then(|&long| b.get(p + 5..p + 5 + long as usize)).and_then(|n| std::str::from_utf8(n).ok()).unwrap_or("");
        if !name.contains("<br/>") {
            continue;
        }
        let settled = b.get(p + 5 + name.len() + 150..).is_some_and(|rest| rest.starts_with(&SETTLED));
        if settled || !found.0 {
            found = (settled, name.split("<br/>").map(str::trim).collect::<Vec<_>>().join(", "));
        }
    }
    found.1
}

/// What is said of an operator when both sides have chosen: that it is one, for which side, and
/// the number of its picture. Of one who is banned, the side is said again soon after.
const PICK: [u8; 5] = [0xB3, 0x6F, 0x6A, 0x4A, 1];
const PORTRAIT: [u8; 6] = [0x22, 0x21, 0x13, 0xA4, 0x79, 8];
const BANNED: [u8; 5] = [0x18, 0xFF, 0xCA, 0x5E, 4];
/// How near that is, and how far into the round any of it can be.
const PICK_LONG: usize = 180;
const PICKS_BY: usize = 4 << 20;

/// The operators in a round: the number of the picture, whether it is an attacker, and whether
/// it is banned. Each once, in the order the game has them.
fn picks(b: &[u8]) -> Vec<(u64, bool, bool)> {
    let b = &b[..b.len().min(PICKS_BY)];
    let mut found: Vec<(u64, bool, bool)> = Vec::new();
    let places: Vec<usize> = memchr::memmem::find_iter(b, &PICK).filter(|&p| b.get(p + 6..p + 12) == Some(&PORTRAIT)).collect();
    for (n, &p) in places.iter().enumerate() {
        let Some(portrait) = b.get(p + 12..p + 20).and_then(|v| v.try_into().ok()).map(u64::from_le_bytes) else { continue };
        let end = b.len().min(p + PICK_LONG).min(places.get(n + 1).copied().unwrap_or(usize::MAX));
        let banned = find(&b[..end], &BANNED, p + 20).and_then(|i| b.get(i + 5)).is_some_and(|side| [1, 2].contains(side));
        let one = (portrait, b[p + 5] == 1, banned);
        if !found.contains(&one) {
            found.push(one);
        }
    }
    found
}

/// The team whose operators are attackers.
fn attacking(picks: &[(u64, bool, bool)], seats: &[Seat]) -> Option<usize> {
    let mut said = [0i32; 2];
    for s in seats {
        // An operator who plays on both sides says nothing.
        let sides: Vec<bool> = picks.iter().filter(|p| p.0 == s.portrait).map(|p| p.1).collect();
        if !sides.is_empty() && sides.iter().all(|a| *a == sides[0]) {
            said[s.team] += if sides[0] { 1 } else { -1 };
        }
    }
    match (said[0] - said[1]).signum() {
        1 => Some(0),
        -1 => Some(1),
        _ => None,
    }
}

/// Everybody's part of a round.
fn lines(seats: &[Seat], kills: &[Kill], damage: &Report, me: usize, won: Option<usize>) -> Vec<Line> {
    let there = (0..seats.len()).filter(|&i| seats[i].row.is_some());
    let first = kills.iter().find(|k| matches!((k.of, k.credit), (Some(of), Some(by)) if seats[of].team != seats[by].team));
    there
        .enumerate()
        .map(|(place, i)| {
            let s = &seats[i];
            let rose = |k: usize| s.after[k].saturating_sub(s.before[k].unwrap_or(0));
            Line {
                id: s.id.to_lowercase(),
                name: if i == me { s.name.clone() } else { s.shown.clone() },
                hidden: i != me && s.shown != s.name,
                team: s.team,
                you: i == me,
                operator: s.operator.clone(),
                sums: [s.after[3], s.after[0], s.after[1], s.after[2]],
                kills: rose(0),
                assists: rose(2),
                dealt: damage.tally(place).dealt,
                died: rose(1) > 0,
                opened: first.is_some_and(|k| k.credit == Some(i)),
                fell: first.is_some_and(|k| k.of == Some(i)),
                clutch: won == Some(s.team) && left_alone(seats, kills, i) > 0,
                reversed: s.reversed,
                ..Default::default()
            }
        })
        .collect()
}

/// The round's damage, as far as the replay gives it away: how much between whom and when, not
/// where on the body or with what.
fn damage(body: &[u8], seats: &[Seat], kills: &[Kill], me: usize, mut report: Report) -> Report {
    let clock = crate::damage::Clock::read(body);
    // Only who has a row on the scoreboard took part.
    let there: Vec<usize> = (0..seats.len()).filter(|&i| seats[i].row.is_some()).collect();
    let place = |seat: usize| there.iter().position(|&i| i == seat);
    let when = |at: usize| (clock.at(at).map_or(0, |c| c.1), clock.at(at).map(|c| c.0));
    report.players = there.iter().map(|&i| Someone { id: seats[i].id.to_lowercase(), name: seats[i].shown.clone(), operator: seats[i].operator.clone(), you: i == me, mate: seats[i].team == seats[me].team, ..Default::default() }).collect();
    report.hits = crate::damage::hurts(body, &clock, seats, kills)
        .into_iter()
        .filter_map(|h| Some(Hit { by: h.by.and_then(place), of: place(h.of)?, lost: h.lost, left: h.left, when: when(h.at).0, clock: when(h.at).1, ..Default::default() }))
        .collect();
    report.kills = kills.iter().filter_map(|k| Some(Death { by: k.credit.and_then(place), of: k.of.and_then(place)?, headshot: k.headshot, when: when(k.at).0, clock: when(k.at).1, ..Default::default() })).collect();
    report
}

/// Finds each player's name in the round and their row of the scoreboard. Says who came in while
/// it was played without being one of them: the facts at the front leave out whoever had left,
/// even if they were back before its end.
fn seat_all(b: &[u8], seats: &mut [Seat]) -> Vec<String> {
    let (mut at, mut back) = (0, Vec::new());
    while let Some(i) = find(b, &NAME, at) {
        at = i + NAME.len();
        let Some(name) = b.get(at).and_then(|&long| b.get(at + 1..at + 1 + long as usize)) else { continue };
        let Some(p) = find(&b[..b.len().min(i + 6100)], &PROFILE, i) else { continue };
        let Some(id) = b.get(p + 5..p + 41) else { continue };
        // The row was set up just before the name: its number, then the kills.
        let from = i.saturating_sub(400);
        let kills = [KILLS[0], KILLS[1], KILLS[2], KILLS[3], 4];
        let row = memchr::memmem::rfind(&b[from..i], &kills).map(|k| k + from).filter(|&k| k >= 9 && b[k - 9] == 0x23);
        if !seats.iter().any(|s| s.id.as_bytes() == id) {
            // Without a row somebody only looks on, and a profile past the next name isn't theirs.
            let id = String::from_utf8_lossy(id).to_lowercase();
            if i > NAMED_BY && row.is_some() && find(&b[..p], &NAME, at).is_none() && !back.contains(&id) {
                back.push(id);
            }
            continue;
        }
        let Some(seat) = seats.iter_mut().find(|s| s.row.is_none() && s.id.as_bytes() == id) else { continue };
        if let Some(k) = row {
            seat.shown = String::from_utf8_lossy(name).into_owned();
            seat.row = u32_at(b, k - 8);
            // Only up to the next name: what comes after that is somebody else's.
            let near = &b[..b.len().min(i + 400)];
            let near = &near[..find(near, &NAME, at).unwrap_or(near.len())];
            seat.switch = memchr::memmem::find_iter(&near[i..], &PENALTY).find_map(|p| said_of(b, i + p));
        }
    }
    back
}

/// Whom something is said of that is the first thing said of them.
fn said_of(b: &[u8], at: usize) -> Option<[u8; 8]> {
    let from = at.checked_sub(9)?;
    if b[from] == 0x23 { b[from + 1..at].try_into().ok() } else { None }
}

/// Who has the penalty for hurting their own team, as the round begins and as it ends.
fn follow_penalties(b: &[u8], seats: &mut [Seat]) {
    for at in memchr::memmem::find_iter(b, &PENALTY) {
        let (Some(who), Some(&on @ (0 | 1))) = (said_of(b, at), b.get(at + PENALTY.len())) else { continue };
        if let Some(seat) = seats.iter_mut().find(|s| s.switch == Some(who)) {
            seat.reversed = Some([seat.reversed.map_or(on == 1, |r| r[0]), on == 1]);
        }
    }
}

/// Follows every row through the round. Gives each kill as it was counted: where, and whose.
fn follow_rows(b: &[u8], seats: &mut [Seat]) -> Vec<(usize, usize)> {
    let mut rises = Vec::new();
    for (n, seat) in seats.iter_mut().enumerate() {
        let Some(row) = seat.row else { continue };
        let mut sign = [0u8; 9];
        sign[0] = 0x23;
        sign[1..5].copy_from_slice(&row.to_le_bytes());
        for at in memchr::memmem::find_iter(b, &sign) {
            for (what, value) in things(b, at + 9, 12) {
                let Some(k) = [KILLS, DEATHS, ASSISTS, POINTS].iter().position(|w| *w == what) else { continue };
                let Some(value) = (value.len() == 4).then(|| u32_at(value, 0)).flatten() else { continue };
                if seat.before[k].is_none() {
                    seat.before[k] = Some(value);
                } else if k == 0 {
                    rises.extend((seat.after[0]..value.min(seat.after[0] + 10)).map(|_| (at, n)));
                } else if k == 1 && value > seat.after[1] {
                    seat.died = Some(at);
                }
                seat.after[k] = value;
            }
        }
    }
    rises.sort_unstable();
    rises
}

/// The list of kills, each once, with whose the scoreboard made it. The two can differ: when
/// one player downs somebody and another finishes them, the list has one and the board the other.
/// A player may have a blank name (the game leaves out ones it won't show) and still be named.
fn kill_list(b: &[u8], seats: &[Seat], rises: &[(usize, usize)]) -> Vec<Kill> {
    let seat = |name: &[u8]| seats.iter().position(|s| s.row.is_some() && s.shown.as_bytes() == name);
    let mut kills: Vec<Kill> = Vec::new();
    for at in memchr::memmem::find_iter(b, &LINE) {
        let near = &b[..b.len().min(at + 65)];
        let Some(k) = find(near, &[0x22, KILLER[0], KILLER[1], KILLER[2], KILLER[3]], at) else { continue };
        let said = things(b, k + 1, 14);
        let of_kind = |what: [u8; 4]| said.iter().rfind(|t| t.0 == what).map(|t| t.1);
        let (by, killed) = (of_kind(KILLER).unwrap_or(&[]), of_kind(KILLED));
        let of = killed.unwrap_or(&[]);
        // The list is written again whenever it moves on the screen.
        if (by.is_empty() && of.is_empty()) || kills.iter().any(|k| k.names.0 == by && k.names.1 == of) {
            continue;
        }
        kills.push(Kill { at, of: killed.and_then(seat), names: (by.to_vec(), of.to_vec()), headshot: of_kind(HEADSHOT).and_then(|v| v.first()) == Some(&1), credit: None });
    }
    for &(at, who) in rises {
        let nearest = kills.iter_mut().filter(|k| k.credit.is_none() && k.of.is_some_and(|of| seats[of].team != seats[who].team)).min_by_key(|k| k.at.abs_diff(at));
        if let Some(k) = nearest {
            k.credit = Some(who);
        }
    }
    kills
}

/// How many were left on the other side when the player became the last of their own; none
/// when that never happened.
fn left_alone(seats: &[Seat], kills: &[Kill], me: usize) -> u32 {
    let team = seats[me].team;
    let mut up: Vec<usize> = (0..seats.len()).filter(|&i| seats[i].row.is_some()).collect();
    let alone = |up: &[usize]| {
        let foes = up.iter().filter(|&&i| seats[i].team != team).count();
        (up.contains(&me) && up.len() == foes + 1).then_some(foes as u32).filter(|f| *f > 0)
    };
    alone(&up)
        .or_else(|| {
            kills.iter().filter_map(|k| k.of).find_map(|of| {
                up.retain(|&i| i != of);
                alone(&up)
            })
        })
        .unwrap_or(0)
}

/// Whether a match ends with this score: a side has more than half the rounds, or has won
/// overtime, or there are no rounds left.
pub fn over(score: [u32; 2], [rounds, extra]: [u32; 2]) -> bool {
    let half = rounds / 2;
    let (most, least) = (score[0].max(score[1]), score[0].min(score[1]));
    rounds > 0 && if least >= half && rounds % 2 == 0 { most > half + extra / 2 || most + least >= rounds + extra } else { most > half }
}

/// What the game calls the maps it numbers. One not listed is left unnamed.
pub fn map_name(id: u64) -> &'static str {
    match id {
        837214085 | 407193663917 => "Club House",
        1378191338 | 413845419788 => "Kafe Dostoyevsky",
        1460220617 => "Kanal",
        1767965020 => "Yacht",
        2609218856 => "Presidential Plane",
        2609221242 | 379218689149 | 418126004176 => "Consulate",
        2697268122 => "Bartlett U.",
        42090092951 | 436375283234 => "Coastline",
        53627213396 => "Tower",
        88107330328 | 409325881472 => "Villa",
        126196841359 | 398899676157 => "Fortress",
        127951053400 => "Hereford Base",
        199824623654 => "Theme Park",
        231702797556 | 434715462383 => "Oregon",
        237873412352 => "House",
        259816839773 | 407558616688 => "Chalet",
        270063334510 => "Stadium Bravo",
        276279025182 => "Skyscraper",
        305979357167 | 407987100456 => "Border",
        329867321446 => "Favela",
        355496559878 | 413779563590 => "Bank",
        362605108559 | 441825219764 => "Outback",
        365284490964 => "Emerald Plains",
        378595635123 | 418119057546 => "Nighthaven Labs",
        388073319671 | 417890697769 => "Lair",
        405306299908 => "Stadium 2020",
        419965653950 => "Calypso Casino",
        _ => "",
    }
}

/// What the game calls each kind of match.
pub fn kind_name(kind: u32) -> &'static str {
    match kind {
        1 => "Quick Match",
        2 => "Ranked",
        3 | 4 => "Custom",
        8 => "Standard",
        9 => "Unranked",
        22 => "Ranked Solo/Duo",
        _ => "",
    }
}

/// The operators, by the number of their picture, as the game writes them.
const OPERATORS: &[(u64, &str)] = &[
    (27880706723, "ASH"),
    (27880706734, "BANDIT"),
    (27880706745, "BLITZ"),
    (27880706756, "CASTLE"),
    (27880706765, "DOC"),
    (27880706776, "FUZE"),
    (27880706788, "GLAZ"),
    (27880706800, "IQ"),
    (27880706811, "JÄGER"),
    (27880706822, "KAPKAN"),
    (27880706833, "MONTAGNE"),
    (27880706844, "MUTE"),
    (27880706855, "PULSE"),
    (27880706877, "ROOK"),
    (27880706888, "SLEDGE"),
    (27880706910, "THATCHER"),
    (27880706920, "THERMITE"),
    (27880706932, "TWITCH"),
    (27880743670, "SMOKE"),
    (27880747285, "BLACKBEARD"),
    (27880747293, "VALKYRIE"),
    (27880782933, "FROST"),
    (27880839652, "BUCK"),
    (34075810140, "CAVEIRA"),
    (34075810152, "CAPITÃO"),
    (39149215361, "HIBANA"),
    (39149215397, "ECHO"),
    (39149215433, "JACKAL"),
    (39149215469, "MIRA"),
    (39149215505, "YING"),
    (39149215541, "LESION"),
    (39149215577, "ZOFIA"),
    (39149215613, "ELA"),
    (39149215649, "DOKKAEBI"),
    (39149215685, "VIGIL"),
    (104189661822, "LION"),
    (104189661978, "FINKA"),
    (104189662084, "ALIBI"),
    (104189662136, "MAESTRO"),
    (104189662241, "CLASH"),
    (104189662397, "MAVERICK"),
    (104189662868, "WARDEN"),
    (104189663037, "NØKK"),
    (104189663516, "AMARU"),
    (104189663659, "GOYO"),
    (104189663764, "WAMAI"),
    (104189663933, "KALI"),
    (104189664051, "IANA"),
    (104189664234, "MELUSI"),
    (104189664403, "ACE"),
    (104189664665, "ARUNI"),
    (161289666206, "KAID"),
    (161289666212, "NOMAD"),
    (174977498146, "GRIDLOCK"),
    (174977498152, "MOZZIE"),
    (258649622576, "ORYX"),
    (288200866808, "BRAVA"),
    (288200867326, "FENRIR"),
    (288200867431, "OSA"),
    (288200867536, "TUBARÃO"),
    (288200867539, "THORN"),
    (291191151574, "ZERO"),
    (291437347636, "TACHANKA"),
    (328397386983, "FLORES"),
    (362035202835, "THUNDERBIRD"),
    (374667786359, "DEIMOS"),
    (374667788040, "GRIM"),
    (374667788145, "SOLIS"),
    (378305072064, "AZAMI"),
    (384797789368, "SENS"),
    (386098331668, "SKOPÓS"),
    (386098331878, "RAUORA"),
    (395943091067, "RAM"),
    (409899350358, "SENTRY"),
    (409899350418, "STRIKER"),
    (424122422946, "DENARI"),
    (433090053400, "SOLID SNAKE"),
    (456757348567, "NOOR"),
];

/// An operator by the number of the picture; one not listed goes without a name.
fn operator_name(portrait: u64) -> &'static str {
    OPERATORS.binary_search_by_key(&portrait, |o| o.0).map_or("", |n| OPERATORS[n].1)
}

// ---- the folder ----

/// The folder the replays are in, beside the game.
fn replays_beside(program: &Path) -> Option<PathBuf> {
    // The first round ever is being taken down before there is a folder to save it in.
    Some(program.parent()?.join("MatchReplay")).filter(|f| f.is_dir() || f.with_file_name(TAKEN_DOWN).is_dir())
}

/// The program of the Siege that is running.
pub fn running() -> Option<String> {
    crate::platform::running_games().into_iter().find(|g| is_siege(&g.0) || is_siege(&g.1)).map(|g| g.1)
}

/// Where the running Siege keeps its replays, or the one installed when it isn't running.
pub fn folder(running_only: bool) -> Option<PathBuf> {
    match running() {
        Some(p) => replays_beside(Path::new(&p)),
        None if running_only => None,
        None => crate::livescore::steam_game_folder(359550).map(|f| f.join("MatchReplay")).filter(|f| f.is_dir()),
    }
}

/// The matches in the folder, newest first: their folders are named by when they began.
fn matches(folder: &Path) -> Vec<PathBuf> {
    let mut found: Vec<PathBuf> = std::fs::read_dir(folder).into_iter().flatten().flatten().filter(|e| e.file_name().to_string_lossy().starts_with("Match-")).map(|e| e.path()).collect();
    found.sort_unstable_by(|a, b| b.cmp(a));
    found
}

/// Beside the replays: where a round is while it is played.
const TAKEN_DOWN: &str = "DissectTmp";

/// When Siege last saved a round.
pub fn last_saved(folder: &Path) -> Option<SystemTime> {
    std::fs::metadata(rounds_in(matches(folder).first()?).last()?).ok()?.modified().ok()
}

/// When the round began that Siege is taking down right now, by the file it has for that in the
/// folder beside its replays. There is none between rounds, nor outside of a match.
pub fn recording(folder: &Path) -> Option<SystemTime> {
    let there = std::fs::read_dir(folder.with_file_name(TAKEN_DOWN)).ok()?.flatten();
    there.filter(|e| e.file_name().to_string_lossy().ends_with("_StreamInfo.tmprec")).filter_map(|e| e.metadata().ok()?.created().ok()).max()
}

/// A match's rounds, in order.
fn rounds_in(dir: &Path) -> Vec<PathBuf> {
    let mut found: Vec<PathBuf> = std::fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x == "rec")).collect();
    found.sort_unstable();
    found
}

/// How long ago a file was last written.
fn age(file: &Path) -> Option<Duration> {
    let written = std::fs::metadata(file).ok()?.modified().ok()?;
    Some(SystemTime::now().duration_since(written).unwrap_or_default())
}

/// The facts at the front of a file, without reading the round.
fn facts_of(file: &Path) -> Vec<(String, String)> {
    let mut front = Vec::new();
    let read = std::fs::File::open(file).and_then(|f| f.take(64 << 10).read_to_end(&mut front));
    if read.is_ok() { facts(&front) } else { Vec::new() }
}

/// The match a round belongs to.
fn id_of(file: &Path) -> Option<String> {
    facts_of(file).into_iter().find(|f| f.0 == "id").map(|f| f.1)
}

/// Whether a game is the one that saves these replays.
pub fn is_siege(game: &str) -> bool {
    game.to_lowercase().contains("rainbow six")
}

/// Who was in the matches whose replays are there, oldest first: read off the front of each
/// one's first round, the side of whoever played on this PC first.
pub fn line_ups(folder: &Path) -> Vec<crate::board::known::Met> {
    let one = |dir: PathBuf| {
        let rounds = rounds_in(&dir);
        let facts = facts_of(rounds.first()?);
        let fact = |name: &str| facts.iter().find(|f| f.0 == name).map(|f| f.1.as_str());
        let (playing, seats) = (fact("recordingprofileid")?, seats_in(&facts)?);
        let team = seats.iter().find(|s| s.id == playing)?.team;
        let side = |mine: bool| seats.iter().filter(|s| (s.team == team) == mine && !s.id.is_empty()).map(|s| s.id.to_lowercase()).collect();
        let last = rounds.last()?;
        let written = std::fs::metadata(last).ok().and_then(|m| m.modified().ok()).and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok());
        // The score is yours first; a match given up has nobody who won it.
        let won = score_after(&facts_of(last)).filter(|s| s.1 && s.0[0] != s.0[1]).map(|s| s.0[0] > s.0[1]);
        let map = fact("worldid").and_then(|v| v.parse().ok()).map_or("", map_name).to_string();
        Some(crate::board::known::Met { id: fact("id")?.to_string(), sides: [side(true), side(false)], map, when: written.map_or(0, |d| d.as_secs()), won, you: playing.to_lowercase(), ..Default::default() })
    };
    matches(folder).into_iter().rev().filter_map(one).collect()
}

/// Of the matches that ended lately, the last ones first: which match, and who had the penalty for
/// hurting their own team in its first round and in its last. That is read only when asked for,
/// for it takes unpacking them. Not of a match that was already going on when you came in.
pub fn penalties(folder: &Path, lately: Duration) -> impl Iterator<Item = (String, impl Fn() -> Vec<Past>)> {
    let of = |file: &PathBuf| {
        let b = std::fs::read(file).ok()?;
        let facts = facts(&b);
        let number = facts.iter().find(|f| f.0 == "roundnumber")?.1.parse().ok()?;
        let mut seats = seats_in(&facts)?;
        let body = unpack(&b);
        seat_all(&body, &mut seats);
        follow_penalties(&body, &mut seats);
        Some(Past { number, lines: seats.iter().map(|s| Line { id: s.id.to_lowercase(), reversed: s.reversed, ..Default::default() }).collect(), ..Default::default() })
    };
    let one = move |dir: PathBuf| {
        let mut rounds = rounds_in(&dir);
        age(rounds.last()?).filter(|a| *a < lately)?;
        let facts = facts_of(rounds.first()?);
        let fact = |name: &str| facts.iter().find(|f| f.0 == name).map(|f| f.1.clone());
        let id = fact("id").filter(|_| fact("roundnumber").as_deref() == Some("0"))?;
        rounds.drain(1..rounds.len().max(2) - 1);
        Some((id, move || rounds.iter().filter_map(of).collect()))
    };
    matches(folder).into_iter().filter_map(one)
}

/// How the match being played stands, yours first, going by the last round Siege saved. None
/// before the first round is over, and once the match is done with.
pub fn standing(folder: &Path) -> Option<[u32; 2]> {
    let last = rounds_in(matches(folder).first()?).pop()?;
    let ago = age(&last)?;
    if ago < WRITTEN || ago >= PLAYING {
        return None;
    }
    let (score, done) = score_after(&facts_of(&last))?;
    (!done || ago < FINAL).then_some(score)
}

/// The rounds read so far, so that when a match ends only its last one is left to read.
#[derive(Default)]
pub struct Reader {
    who: Player,
    read: HashMap<PathBuf, (u64, Option<Round>)>,
    /// The ones `earlier` has given.
    given: HashSet<PathBuf>,
}

impl Reader {
    /// The round in a file, read once for as long as the file stays the same.
    fn round(&mut self, file: &Path) -> Option<Round> {
        let size = std::fs::metadata(file).ok()?.len();
        if let Some((was, round)) = self.read.get(file) {
            if *was == size {
                return round.clone();
            }
        }
        let bytes = std::fs::read(file).ok()?;
        let round = read(&bytes, &self.who);
        self.read.insert(file.to_path_buf(), (size, round.clone()));
        round
    }

    fn looks_for(&mut self, who: &Player) {
        if self.who != *who {
            *self = Reader { who: who.clone(), ..Default::default() };
        }
    }

    /// Every round there is of the match a folder's last round belongs to, if that round ended
    /// it. Leaving a match and coming back starts a second folder for it, so the ones before are
    /// looked in too.
    fn ended(&mut self, all: &[PathBuf], n: usize) -> Option<Vec<Past>> {
        let last = rounds_in(all.get(n)?).pop().and_then(|f| self.round(&f)).filter(Round::last)?;
        let mut rounds: Vec<Round> = Vec::new();
        for (i, dir) in all.iter().enumerate().skip(n).take(4) {
            let files = rounds_in(dir);
            if i > n && files.first().and_then(|f| id_of(f)).as_ref() != Some(&last.id) {
                continue;
            }
            rounds.extend(files.iter().filter_map(|f| self.round(f)).filter(|r| r.id == last.id));
        }
        rounds.sort_by_key(|r| r.number);
        rounds.dedup_by_key(|r| r.number);
        Some(rounds.into_iter().map(|r| r.past).collect())
    }

    /// All of the match that ended last, once it has: its earlier rounds were read while it was
    /// played, so this takes no time then.
    pub fn whole(&mut self, folder: &Path) -> Option<Vec<Past>> {
        self.ended(&matches(folder), 0)
    }

    /// The last round of the match being played, and how long ago it was saved. None before its
    /// first is over, and a while after its last.
    pub fn just_played(&mut self, folder: &Path, who: &Player) -> Option<(Round, Duration)> {
        self.looks_for(who);
        let all = matches(folder);
        self.read.retain(|f, _| all.iter().take(4).any(|d| f.starts_with(d)));
        let last = rounds_in(all.first()?).pop()?;
        let ago = age(&last).filter(|a| (WRITTEN..PLAYING).contains(a))?;
        self.round(&last).map(|r| (r, ago))
    }

    /// The rounds before the last of the match being played, one at each call until all were
    /// given, so that reading them never takes long at once.
    pub fn earlier(&mut self, folder: &Path) -> Option<Round> {
        let mut files = rounds_in(matches(folder).first()?);
        files.pop();
        let next = files.into_iter().rev().find(|f| !self.given.contains(f))?;
        self.given.insert(next.clone());
        self.round(&next)
    }

    /// The rounds of the last finished match there is, and how long ago it ended.
    pub fn newest(&mut self, folder: &Path, who: &Player) -> Option<(Vec<Past>, Duration)> {
        self.looks_for(who);
        let all = matches(folder);
        (0..all.len().min(6)).find_map(|n| {
            let ended = age(rounds_in(&all[n]).last()?)?;
            Some((self.ended(&all, n)?, ended))
        })
    }
}

/// Dev aid: the damage of every round in a match's folder.
pub fn damage_in(dir: &Path) -> Vec<Report> {
    rounds_in(dir).iter().filter_map(|f| read(&std::fs::read(f).ok()?, &Player::default())).map(|r| r.damage).collect()
}

/// Dev aid: every round in a match's folder as the scoreboard has it.
pub fn rounds_of(dir: &Path) -> Vec<Past> {
    rounds_in(dir).iter().filter_map(|f| read(&std::fs::read(f).ok()?, &Player::default())).map(|r| r.past).collect()
}

/// Dev aid: what a folder of replays says, a match a line, newest first: from the `from`th on,
/// `most` of them.
pub fn report(folder: &Path, who: &Player, from: usize, most: usize) {
    let all = matches(folder);
    for n in (0..all.len()).skip(from).take(most) {
        let began = std::time::Instant::now();
        let mut reader = Reader { who: who.clone(), ..Default::default() };
        let name = all[n].file_name().unwrap_or_default().to_string_lossy().into_owned();
        match reader.ended(&all, n) {
            Some(rounds) => println!("{name} {} ms {} rounds {:?}", began.elapsed().as_millis(), rounds.len(), crate::board::of(rounds).and_then(|t| crate::siege::after::card(&t)).map(|c| c.words())),
            None => println!("{name} not finished"),
        }
    }
}

/// Dev aid: keeps a copy of what Siege writes while a round is played, to learn what it looks
/// like: every half second, whatever was added to the files in `from` goes to a copy in `to`,
/// with a line in log.txt for each change. Ends once `rounds` more replays are saved, or after
/// `hours`. The game's files are only read, and opened so that the game can still write, move
/// and delete them as it likes.
pub fn record(from: &Path, saved: &Path, to: &Path, rounds: usize, hours: u64) -> std::io::Result<()> {
    use std::io::{Seek, Write};
    /// A file being copied: its name in `to`, how much of it is there, and how it began.
    struct Copy {
        name: String,
        got: u64,
        front: Vec<u8>,
    }
    /// The most that is kept in all.
    const ROOM: u64 = 600 << 20;
    std::fs::create_dir_all(to)?;
    let mut log = std::fs::File::create(to.join("log.txt"))?;
    let began = std::time::Instant::now();
    let all_saved = || matches(saved).iter().map(|m| rounds_in(m).len()).sum::<usize>();
    let (at_first, mut last_saved) = (all_saved(), all_saved());
    let mut copies: HashMap<PathBuf, Copy> = HashMap::new();
    let (mut n, mut kept) = (0, 0);
    writeln!(log, "{at_first} rounds saved before")?;
    while began.elapsed() < Duration::from_secs(hours * 3600) {
        std::thread::sleep(Duration::from_millis(500));
        let mut say = |what: String| writeln!(log, "{:.1} {what}", began.elapsed().as_secs_f32());
        let (mut there, mut folders) = (Vec::new(), vec![from.to_path_buf()]);
        while let Some(dir) = folders.pop() {
            for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
                if e.file_type().is_ok_and(|t| t.is_dir()) { folders.push(e.path()) } else { there.push(e.path()) }
            }
        }
        for path in copies.keys().filter(|p| !there.contains(p)).cloned().collect::<Vec<_>>() {
            say(format!("gone {}", copies.remove(&path).map(|c| c.name).unwrap_or_default()))?;
        }
        for path in there {
            let copy = copies.entry(path.clone()).or_insert_with(|| {
                n += 1;
                Copy { name: format!("{n:03}-{}", path.file_name().unwrap_or_default().to_string_lossy()), got: 0, front: Vec::new() }
            });
            // Opened anew each time and shut at once. The size is asked of the open file: the
            // folder's own list is behind while a file is being written.
            let mut file = match std::fs::File::open(&path) {
                Ok(f) => f,
                Err(e) => {
                    say(format!("can't open {}: {e}", copy.name))?;
                    continue;
                }
            };
            let size = file.metadata()?.len();
            let mut front = Vec::new();
            let _ = Read::by_ref(&mut file).take(4096).read_to_end(&mut front);
            if size < copy.got || !front.starts_with(&copy.front) {
                say(format!("{} began anew or changed at the front: {size}", copy.name))?;
                n += 1;
                *copy = Copy { name: format!("{n:03}-again"), got: 0, front: Vec::new() };
            }
            copy.front = front;
            if size > copy.got && kept < ROOM {
                file.seek(std::io::SeekFrom::Start(copy.got))?;
                let mut out = std::fs::File::options().create(true).append(true).open(to.join(&copy.name))?;
                let more = std::io::copy(&mut file.take(size - copy.got), &mut out)?;
                (copy.got, kept) = (copy.got + more, kept + more);
                say(format!("{} +{more} = {}", copy.name, copy.got))?;
            }
        }
        let now = all_saved();
        if now != last_saved {
            say(format!("saved {now}"))?;
            last_saved = now;
        }
        if now >= at_first + rounds {
            break;
        }
    }
    writeln!(log, "done")
}

#[cfg(test)]
mod tests {
    use super::*;

    const ME: &str = "0000000a-0000-4000-8000-00000000000a";

    #[test]
    fn a_round_being_taken_down_is_seen_beside_the_replays() {
        let root = std::env::temp_dir().join(format!("padloom-recording-{}", std::process::id()));
        let (saved, there) = (root.join("MatchReplay"), root.join("DissectTmp"));
        std::fs::create_dir_all(&saved).unwrap();
        assert_eq!(recording(&saved), None);
        std::fs::create_dir_all(&there).unwrap();
        assert_eq!(recording(&saved), None);
        std::fs::write(there.join("P1_2_Y2026_StaticData.tmprec"), b"x").unwrap();
        assert_eq!(recording(&saved), None);
        // Nothing is in it while the round is on, and that is enough.
        std::fs::write(there.join("P1_1_Y2026_StreamInfo.tmprec"), b"").unwrap();
        assert!(recording(&saved).is_some_and(|t| t.elapsed().is_ok_and(|e| e < Duration::from_secs(60))));
        // On a PC where no round was ever saved there is no folder for them yet.
        assert_eq!(replays_beside(&root.join("RainbowSix.exe")), Some(saved.clone()));
        std::fs::remove_dir(&saved).unwrap();
        assert_eq!(replays_beside(&root.join("RainbowSix.exe")), Some(saved.clone()));
        std::fs::remove_dir_all(&there).unwrap();
        assert_eq!((replays_beside(&root.join("RainbowSix.exe")), last_saved(&saved)), (None, None));
        std::fs::create_dir_all(saved.join("Match-2026-01-01_10-00-00-1")).unwrap();
        assert_eq!(last_saved(&saved), None);
        std::fs::write(saved.join("Match-2026-01-01_10-00-00-1").join("a-R01.rec"), b"x").unwrap();
        assert!(last_saved(&saved).is_some());
        std::fs::remove_dir_all(&root).unwrap();
    }

    /// A made-up round in the game's own form: two teams of two, the first of them on this PC.
    struct Made {
        head: Vec<u8>,
        body: Vec<u8>,
    }

    impl Made {
        fn new(number: u32, started: [u32; 2], score: [u32; 2], before: [[u32; 4]; 4]) -> Self {
            let mut made = Made { head: b"dissect\0made up".to_vec(), body: vec![7; 50] };
            let mut say = |name: &str, value: &str| made.say(name, value);
            let people = Self::people();
            for (i, (name, id, team)) in people.iter().enumerate() {
                say("playerid", &(100 + i).to_string());
                say("profileid", id);
                say("playername", name);
                say("team", &team.to_string());
            }
            for (name, value) in [
                ("matchtype", "2".to_string()),
                ("worldid", "407193663917".into()),
                ("recordingprofileid", ME.into()),
                ("roundspermatch", "6".into()),
                ("roundspermatchovertime", "3".into()),
                ("roundnumber", number.to_string()),
                ("startingteamscore0", started[0].to_string()),
                ("startingteamscore1", started[1].to_string()),
                ("id", "made-up-match".into()),
                ("teamscore0", score[0].to_string()),
                ("teamscore1", score[1].to_string()),
            ] {
                say(name, &value);
            }
            for (i, (name, id, _)) in people.iter().enumerate() {
                made.row(i, &[(KILLS, before[i][0]), (DEATHS, before[i][1]), (ASSISTS, before[i][2]), (POINTS, before[i][3])]);
                made.body.extend([1, 2, 3]);
                made.body.extend(NAME);
                let shown = if i == 0 { "YOU" } else { name };
                made.body.push(shown.len() as u8);
                made.body.extend(shown.as_bytes());
                // Who came in late has another number there, and one is said to have none, with
                // the next player's not far off.
                if i != 2 {
                    made.body.extend([9; 120]);
                    made.penalty(i, 0);
                    made.body.extend([9; 160]);
                }
                made.body.extend(PROFILE);
                made.body.extend(id.as_bytes());
            }
            made
        }

        /// One of the facts at the front.
        fn say(&mut self, name: &str, value: &str) {
            for w in [name, value] {
                self.head.extend((w.len() as u32).to_le_bytes());
                self.head.extend([0; 4]);
                self.head.extend(w.as_bytes());
            }
        }

        fn people() -> [(&'static str, &'static str, usize); 4] {
            [("Nordwind", ME, 1), ("Birch", "0000000b-0000-4000-8000-00000000000b", 1), ("Rook1", "0000000c-0000-4000-8000-00000000000c", 0), ("Pawn2", "0000000d-0000-4000-8000-00000000000d", 0)]
        }

        /// The number of a player's thing, so many places from their scoreboard row, with bits
        /// turned round as the game does. The second player's health is a carry away from it.
        fn id(who: usize, by: i32) -> u32 {
            (0xF000_108Eu32 - 15 * who as u32).wrapping_add_signed(by) ^ 0x35
        }

        /// Something said about a thing of the round.
        fn says(&mut self, id: u32, what: [u8; 4], value: u32) {
            self.body.push(0x23);
            self.body.extend(id.to_le_bytes());
            self.body.extend([0; 4]);
            self.body.extend(what);
            self.body.push(4);
            self.body.extend(value.to_le_bytes());
        }

        /// The clock, at so many milliseconds to go.
        fn at(&mut self, left: u32) {
            self.says(0xF000_9000, [0x18, 0x37, 0x46, 0x6C], left);
        }

        fn health(&mut self, who: usize, now: u32) {
            self.says(Self::id(who, 1), [0x25, 0x26, 0x76, 0xC9], now);
        }

        /// The rounds left in a player's gun.
        fn gun(&mut self, who: usize, left: u32) {
            self.says(0xF000_5000 + who as u32, [0x77, 0xCA, 0x96, 0xDE], left);
        }

        fn row(&mut self, who: usize, values: &[([u8; 4], u32)]) {
            self.body.push(0x23);
            self.body.extend(Self::id(who, 0).to_le_bytes());
            self.body.extend([0; 4]);
            for (i, (what, v)) in values.iter().enumerate() {
                if i > 0 {
                    self.body.push(0x22);
                }
                self.body.extend(what);
                self.body.push(4);
                self.body.extend(v.to_le_bytes());
            }
            self.body.push(0);
        }

        /// Whether what a player does to their own team comes back to them.
        fn penalty(&mut self, who: usize, on: u8) {
            self.body.push(0x23);
            self.body.extend([Self::id(who, 4), 0xF000_7777][(who == 1) as usize].to_le_bytes());
            self.body.extend([0; 4]);
            self.body.extend(PENALTY);
            self.body.extend([on, 0x22, 0x15, 0x44, 0x67, 0x1F, 1, 1]);
        }

        /// A line in the list of kills, a moment after the scoreboard has it, and written twice
        /// as the game does.
        fn kill(&mut self, by: &str, of: &str, headshot: bool) {
            self.body.extend([5; 20]);
            for _ in 0..2 {
                self.body.extend(LINE);
                self.body.extend([0x22, 1, 2, 3, 4, 1, 0]);
                for (what, value) in [(KILLER, by.as_bytes()), (KILLED, of.as_bytes()), (HEADSHOT, &[headshot as u8][..])] {
                    self.body.push(0x22);
                    self.body.extend(what);
                    self.body.push(value.len() as u8);
                    self.body.extend(value);
                }
                self.body.push(0);
            }
            self.body.extend([5; 900]);
        }

        fn file(&self) -> Vec<u8> {
            let mut f = self.head.clone();
            for piece in self.body.chunks(400.max(self.body.len() / 100)) {
                f.extend(b"RPMC\0\0\0\0\0\0\0\0");
                f.extend(zstd::stream::encode_all(piece, 3).unwrap());
            }
            f
        }
    }

    /// The name of a place, and what follows it a while after.
    fn place(name: &str, then: [u8; 5]) -> Vec<u8> {
        let mut b = PLACE.to_vec();
        b.push(name.len() as u8);
        b.extend(name.as_bytes());
        b.extend([3; 150]);
        b.extend(then);
        b
    }

    #[test]
    fn the_site_is_the_one_that_was_settled_on() {
        let other = [0x63, 0x40, 0x06, 0x76, 0x04];
        let spawn = place("EXT Main Gate", SETTLED);
        let (gym, bar) = (place("2F Gym<br/>2F Bedroom", SETTLED), place("1F Bar<br/>1F Stock Room", other));
        // Whichever of them comes first.
        for order in [[&spawn, &gym, &bar], [&bar, &gym, &spawn], [&gym, &bar, &spawn]] {
            assert_eq!(site(&order.map(|p| p.as_slice()).concat()), "2F Gym, 2F Bedroom");
        }
        // With none marked, the last there is; and nothing where none is named.
        assert_eq!(site(&[place("2F Gym<br/>2F Bedroom", other), bar].concat()), "1F Bar, 1F Stock Room");
        assert_eq!(site(&spawn), "");
        assert_eq!(site(&[PLACE.as_slice(), &[200, b'x']].concat()), "");
        // And in a whole round.
        let mut made = Made::new(1, [0, 1], [1, 1], [[0; 4]; 4]);
        assert_eq!(read(&made.file(), &Player::default()).unwrap().past.site, "");
        made.body.extend(gym);
        assert_eq!(read(&made.file(), &Player::default()).unwrap().past.site, "2F Gym, 2F Bedroom");
    }

    /// The line of whoever the round was read for.
    fn mine(r: &Round) -> &Line {
        r.past.lines.iter().find(|l| l.you).unwrap()
    }

    fn who(name: &str, id: &str) -> Player {
        Player { username: name.into(), id: id.into(), ..Default::default() }
    }

    /// The player opens with a headshot, loses their team mate, and wins from there.
    fn a_round() -> Made {
        let mut r = Made::new(3, [1, 2], [1, 3], [[4, 2, 1, 1500], [1, 1, 0, 400], [3, 2, 0, 900], [2, 2, 2, 800]]);
        r.row(0, &[(KILLS, 5)]);
        r.row(2, &[(DEATHS, 3)]);
        r.kill("YOU", "Rook1", true);
        r.row(3, &[(KILLS, 3)]);
        r.row(1, &[(DEATHS, 2)]);
        r.kill("Pawn2", "Birch", false);
        r.row(0, &[(KILLS, 6), (POINTS, 1900)]);
        r.row(3, &[(DEATHS, 3)]);
        r.kill("YOU", "Pawn2", false);
        r
    }

    #[test]
    fn a_round_is_read_off_its_scoreboard() {
        let file = a_round().file();
        let r = read(&file, &who("nordwind", "")).unwrap();
        assert_eq!((r.id.as_str(), r.past.map.as_str(), r.past.kind.as_str(), r.number), ("made-up-match", "Club House", "Ranked", 3));
        let l = mine(&r);
        assert_eq!((l.sums, r.score, l.team, l.kills, l.headshots), ([1900, 6, 2, 1], [1, 3], 1, 2, 1));
        assert!(l.opened && !l.died && l.clutch && !r.last());
        // Another player's row, found by their name; and by their profile when the name has changed.
        let pawn = read(&file, &who("PAWN2", "")).unwrap();
        let l = mine(&pawn);
        assert_eq!((l.team, l.sums[1], l.sums[2], l.died, l.clutch), (0, 3, 3, true, false));
        assert_eq!(read(&file, &who("New name", "0000000d-0000-4000-8000-00000000000d")), Some(pawn));
        // Somebody who wasn't in the match: then it is whoever played on this PC.
        assert_eq!(read(&file, &who("Nobody", "")), Some(r));
    }

    #[test]
    fn who_has_reverse_friendly_fire_is_as_the_round_left_it() {
        let of = |r: &Made| read(&r.file(), &who("Nordwind", "")).unwrap().past.lines.iter().map(|l| l.reversed).collect::<Vec<_>>();
        // Nothing is said of one of them, which isn't the same as not having it.
        let mut r = a_round();
        let (no, yes, came) = (Some([false; 2]), Some([true; 2]), Some([false, true]));
        assert_eq!(of(&r), [no, no, None, no]);
        r.penalty(1, 1);
        r.penalty(3, 1);
        assert_eq!(of(&r), [no, came, None, came]);
        // Forgiven for it before the round is over; a value that isn't one changes nothing.
        r.penalty(3, 0);
        r.penalty(1, 7);
        assert_eq!(of(&r), [no, came, None, no]);
        // The same bytes that aren't said of anybody.
        r.body.extend([0; 9]);
        r.body.extend(PENALTY);
        r.body.push(1);
        assert_eq!(of(&r), [no, came, None, no]);
        // Who comes into the round with it has it from the first word there is of them.
        let mut r = a_round();
        let first = memchr::memmem::rfind(&r.body, &PENALTY).unwrap() + PENALTY.len();
        r.body[first] = 1;
        assert_eq!(of(&r), [no, no, None, yes]);
    }

    #[test]
    fn who_left_and_is_back_before_the_round_is_over_is_told_of() {
        let id = |n: u8| format!("000000A{n}-0000-4000-8000-00000000000A");
        let back = |r: &Made| read(&r.file(), &who("Nordwind", "")).unwrap().past.back;
        let named = |r: &mut Made, row: bool, id: &str| {
            r.body.extend([6; 500]);
            if row {
                r.row(5, &[(KILLS, 0), (DEATHS, 0)]);
            }
            r.body.extend(NAME);
            r.body.extend([&[7u8][..], b"Kestrel", &[9; 60], &PROFILE, id.as_bytes()].concat());
        };
        // They were there as it began, and aren't on the list at the front: they left.
        let mut r = a_round();
        named(&mut r, true, &id(1));
        assert_eq!(back(&r), Vec::<String>::new());
        // Somebody else looks on, and whoever is on the list is set up anew. Nobody came back.
        r.body.extend(vec![8; NAMED_BY]);
        named(&mut r, false, &id(2));
        named(&mut r, true, Made::people()[1].1);
        assert_eq!(back(&r), Vec::<String>::new());
        // A name without a profile, right before somebody else's.
        r.row(6, &[(KILLS, 0)]);
        r.body.extend(NAME);
        r.body.extend([&[4u8][..], b"Dune"].concat());
        named(&mut r, false, &id(3));
        assert_eq!(back(&r), Vec::<String>::new());
        // There they are, and said twice it is still one.
        named(&mut r, true, &id(1));
        named(&mut r, true, &id(1));
        let read = read(&r.file(), &who("Nordwind", "")).unwrap();
        assert_eq!((read.past.back, read.past.lines.len()), (vec![id(1).to_lowercase()], 4));
    }

    #[test]
    fn the_operators_say_who_attacks_and_who_is_banned() {
        let pick = |portrait: u64, attacker: u8, banned: Option<u8>| {
            let mut b = [&PICK[..], &[attacker], &PORTRAIT, &portrait.to_le_bytes()].concat();
            b.extend([0; 30]);
            b.extend(banned.iter().flat_map(|side| [&BANNED[..], &[*side]].concat()));
            b.extend([0; 200]);
            b
        };
        let file = [pick(11, 1, None), pick(12, 1, Some(1)), pick(13, 0, None), pick(13, 0, None), pick(14, 0, Some(2)), pick(15, 1, None), pick(15, 0, None)].concat();
        let found = picks(&file);
        assert_eq!(found, [(11, true, false), (12, true, true), (13, false, false), (14, false, true), (15, true, false), (15, false, false)]);
        let seat = |team: usize, portrait: u64| Seat { team, portrait, ..Default::default() };
        assert_eq!(attacking(&found, &[seat(0, 13), seat(1, 11)]), Some(1));
        // One who plays on both sides doesn't tell which this was.
        assert_eq!((attacking(&found, &[seat(0, 15), seat(1, 15)]), attacking(&found, &[seat(0, 15), seat(0, 11)])), (None, Some(0)));
        // The list is looked up by halves, so it has to be in order; one not in it has no name.
        assert!(OPERATORS.windows(2).all(|o| o[0].0 < o[1].0));
        assert_eq!((operator_name(OPERATORS[5].0), operator_name(1)), (OPERATORS[5].1, ""));
    }

    #[test]
    fn the_damage_goes_to_whoever_fired_just_before_it() {
        let mut r = Made::new(3, [1, 2], [1, 3], [[4, 2, 1, 1500], [1, 1, 0, 400], [3, 2, 0, 900], [2, 2, 2, 800]]);
        r.at(180_000);
        // Left over from the round before: hurt, then down, then whole for this one.
        for (who, was, full) in [(0, 110, 110), (1, 110, 110), (2, 38, 100), (3, 100, 125)] {
            r.health(who, was);
            if who == 2 {
                r.health(who, 0);
            }
            r.health(who, full);
            r.gun(who, 31);
            r.says(Made::id(who, -3), [0xCC, 0x18, 0x32, 0xC4], 0);
        }
        // The player hits Rook1, and is hit back by Pawn2 a second later.
        r.at(150_000);
        r.gun(0, 30);
        r.at(149_980);
        r.health(2, 60);
        r.at(149_000);
        r.gun(3, 30);
        r.at(148_984);
        r.health(0, 80);
        // Something nobody shot, health wearing off by a point, and a shot at nothing.
        r.at(120_000);
        r.health(0, 65);
        r.health(1, 109);
        r.at(119_000);
        r.gun(2, 30);
        // Both of a side fire at once: the one who goes on firing made the hits.
        for (left, loaded, now) in [(90_000, 29, 95), (89_500, 28, 65), (89_000, 27, 35)] {
            r.at(left);
            r.gun(0, loaded);
            if left == 90_000 {
                r.gun(1, 30);
            }
            r.at(left - 20);
            r.health(3, now);
        }
        // The last of it isn't written, and the scoreboard has whose kill it was.
        r.at(88_500);
        r.row(1, &[(KILLS, 2)]);
        r.row(3, &[(DEATHS, 3)]);
        r.kill("Birch", "Pawn2", true);
        let file = r.file();

        let me = read(&file, &who("nordwind", "")).unwrap();
        let foe = |r: &Round, name: &str| r.damage.fights().iter().find(|f| r.damage.players[f.b].name == name).map(|f| (f.out.lost, f.into.lost, f.out.killed, f.into.killed, f.died)).unwrap();
        // The fights in the order they began, and what became of them.
        assert_eq!(me.damage.fights().iter().map(|f| me.damage.players[f.b].name.as_str()).collect::<Vec<_>>(), ["Rook1", "Pawn2"]);
        assert_eq!(foe(&me, "Rook1"), (40, 0, false, false, false));
        assert_eq!(foe(&me, "Pawn2"), (90, 30, false, false, true));
        assert_eq!((me.damage.id.as_str(), me.damage.number, me.damage.other(), me.damage.exact), (me.id.as_str(), me.number, 15, false));
        // Every hit with what it left and what the clock showed. What they have once down counts:
        // it is left after a hit, and gone with the one that killed.
        let hits: Vec<_> = me.damage.hits.iter().map(|h| (h.by, h.of, h.lost, h.left, h.clock.unwrap())).collect();
        assert_eq!(hits[..3], [(Some(0), 2, 40, 80, 149_980), (Some(3), 0, 30, 100, 148_984), (None, 0, 15, 85, 120_000)]);
        assert_eq!(hits[3..], [(Some(0), 3, 30, 115, 89_980), (Some(0), 3, 30, 85, 89_480), (Some(0), 3, 30, 55, 88_980), (Some(1), 3, 55, 0, 88_500)]);
        assert!(me.damage.hits.is_sorted_by_key(|h| h.when) && me.damage.hits[1].when - me.damage.hits[0].when == 996);
        // Where a hit landed isn't in a replay, and isn't made up.
        assert!(me.damage.hits.iter().all(|h| h.zone.is_none() && h.with.is_empty() && h.far.is_none()));
        let lobby: Vec<_> = me.damage.players.iter().enumerate().map(|(i, p)| { let t = me.damage.tally(i); (p.you, p.mate, [t.dealt, t.taken, t.kills]) }).collect();
        assert_eq!(lobby, [(true, true, [130, 45, 0]), (false, true, [55, 0, 1]), (false, false, [0, 40, 0]), (false, false, [30, 145, 0])]);
        let birch = read(&file, &who("Birch", "")).unwrap();
        assert_eq!((foe(&birch, "Pawn2"), birch.damage.other(), birch.damage.converted()), ((55, 0, true, false, true), 0, Some(100)));
        assert!(birch.damage.fights()[0].out.headshot);
        // From the other side it is the same damage; the player goes by the name they had there.
        let pawn = read(&file, &who("Pawn2", "")).unwrap();
        assert_eq!((foe(&pawn, "YOU"), foe(&pawn, "Birch")), ((30, 90, false, false, false), (0, 55, false, true, false)));
        // A round without any of this has no fights but the kills, and is read all the same.
        let bare = read(&a_round().file(), &who("nordwind", "")).unwrap().damage;
        assert!(bare.hits.is_empty() && bare.fights().len() == 2 && bare.fights().iter().all(|f| f.out.killed));
    }

    #[test]
    fn somebody_down_still_has_a_little_to_lose() {
        let mut r = Made::new(3, [1, 2], [1, 3], [[4, 2, 1, 1500], [1, 1, 0, 400], [3, 2, 0, 900], [2, 2, 2, 800]]);
        r.at(180_000);
        for (who, full) in [(0, 110), (1, 110), (2, 100), (3, 125)] {
            r.health(who, full);
            r.gun(who, 31);
            r.says(Made::id(who, -3), [0xCC, 0x18, 0x32, 0xC4], 0);
        }
        // The player puts both down. A team mate finishes one ten seconds later; the other gets up.
        for (left, loaded, of) in [(150_000, 30, 3), (145_000, 29, 2)] {
            r.at(left);
            r.gun(0, loaded);
            r.at(left - 20);
            r.health(of, 0);
        }
        r.at(140_000);
        r.row(1, &[(KILLS, 2)]);
        r.row(3, &[(DEATHS, 3)]);
        r.kill("Birch", "Pawn2", false);
        let d = read(&r.file(), &who("nordwind", "")).unwrap().damage;
        assert_eq!(d.hits.iter().map(|h| (h.by, h.of, h.lost, h.left)).collect::<Vec<_>>(), [(Some(0), 3, 125, 20), (Some(0), 2, 100, 20), (Some(1), 3, 20, 0)]);
        assert_eq!(d.fights().iter().map(|f| (f.out.killed, f.died)).collect::<Vec<_>>(), [(false, true), (false, false)]);
    }

    #[test]
    fn a_file_that_isnt_a_whole_round_is_left_alone() {
        let file = a_round().file();
        assert_eq!(read(b"", &who("nordwind", "")), None);
        assert_eq!(read(b"dissect and nothing more", &who("nordwind", "")), None);
        assert_eq!(read(&file[7..], &who("nordwind", "")), None);
        for cut in (0..file.len()).step_by(97) {
            // Cut short anywhere, it is read or it isn't, and nothing breaks.
            let _ = read(&file[..cut], &who("nordwind", ""));
        }
    }

    #[test]
    fn the_scoreboard_says_whose_kill_it_was() {
        // The list says Birch, who finished off somebody the player had downed; the board gives
        // the kill to the player, and so does Padloom.
        let mut r = Made::new(0, [0, 0], [0, 1], [[0; 4]; 4]);
        r.row(0, &[(KILLS, 1)]);
        r.kill("Birch", "Rook1", true);
        r.row(1, &[(KILLS, 1)]);
        r.kill("Birch", "Pawn2", false);
        let r = read(&r.file(), &who("Nordwind", "")).unwrap();
        assert_eq!((mine(&r).kills, mine(&r).headshots, mine(&r).opened, mine(&r).clutch), (1, 1, true, false));
        // A team mate whose name the game left blank is still a team mate: with them gone the
        // player was alone, and won.
        let mut r = Made::new(0, [0, 0], [0, 1], [[0; 4]; 4]);
        let blank = |b: &mut Vec<u8>| {
            let at = find(b, b"\x05Birch", 0).unwrap();
            b.splice(at..at + 6, [0]);
        };
        blank(&mut r.body);
        r.row(3, &[(KILLS, 1)]);
        r.kill("Pawn2", "", false);
        let r = read(&r.file(), &who("Nordwind", "")).unwrap();
        assert_eq!((mine(&r).clutch, mine(&r).died, mine(&r).opened), (true, false, false));
    }

    #[test]
    fn a_match_is_over_when_a_side_has_won_it() {
        let ranked = [6, 3];
        for (score, done) in [([3, 2], false), ([3, 3], false), ([4, 2], true), ([4, 3], false), ([4, 4], false), ([5, 3], true), ([5, 4], true), ([0, 4], true)] {
            assert_eq!(over(score, ranked), done, "{score:?}");
        }
        assert!(over([8, 4], [15, 0]) && !over([7, 7], [15, 0]));
        // First to three with one more round when it is level, and no rounds at all.
        assert!(over([3, 1], [4, 1]) && over([2, 3], [4, 1]) && !over([2, 2], [4, 1]));
        assert!(over([3, 3], [6, 0]) && !over([1, 0], [0, 0]));
    }

    #[test]
    fn the_game_says_itself_who_won() {
        // As it is said of whoever played on this PC, who is on the second team here.
        let ended = |how: Option<u32>, score: [u32; 2]| {
            let mut m = Made::new(2, [0, 2], score, [[0; 4]; 4]);
            if let Some(how) = how {
                m.say("matchresult", &how.to_string());
            }
            // Read for one of the others it is the same.
            let r = [who("Nordwind", ""), who("Pawn2", "")].map(|w| read(&m.file(), &w).unwrap());
            assert_eq!(r[0].past.end, r[1].past.end);
            (r[0].past.end, r[0].last())
        };
        assert_eq!(ended(None, [0, 3]), (None, false));
        // The others gave up, long before the score would have said so.
        assert_eq!(ended(Some(5), [0, 2]), (Some(End::Won(1)), true));
        assert_eq!((ended(Some(2), [0, 4]), ended(Some(1), [4, 0])), ((Some(End::Won(1)), true), (Some(End::Won(0)), true)));
        assert_eq!(ended(Some(7), [0, 2]), (Some(End::Level), true));
    }

    #[test]
    fn the_playlist_says_which_ranked_it_was() {
        let kind = |playlist: Option<&str>| {
            let mut m = Made::new(2, [0, 2], [0, 3], [[0; 4]; 4]);
            if let Some(p) = playlist {
                m.say("playlistcategory", p);
            }
            read(&m.file(), &who("Nordwind", "")).unwrap().past.kind
        };
        assert_eq!([kind(Some("459529061869")), kind(Some("245225348570")), kind(None)], ["Ranked Solo/Duo", "Ranked Flex", "Ranked"]);
    }

    #[test]
    fn a_match_ends_with_its_last_round_and_is_there_as_a_whole() {
        let dir = std::env::temp_dir().join(format!("padloom-replays-{}", std::process::id()));
        let (first, second) = (dir.join("Match-2026-01-01_10-00-00-1"), dir.join("Match-2026-01-01_10-20-00-1"));
        std::fs::create_dir_all(&first).unwrap();
        std::fs::create_dir_all(&second).unwrap();
        let save = |path: PathBuf, made: &Made, old: u64| {
            std::fs::write(&path, made.file()).unwrap();
            let f = std::fs::File::options().write(true).open(&path).unwrap();
            f.set_modified(SystemTime::now() - Duration::from_secs(old)).unwrap();
        };
        let me = who("Nordwind", "");
        let mut reader = Reader::default();
        assert_eq!(reader.just_played(&dir, &me), None);
        save(first.join("a-R01.rec"), &a_round(), 400);
        assert_eq!(reader.whole(&dir), None);
        // There is no folder for the match come back to yet, so this is the one being played.
        std::fs::remove_dir(&second).unwrap();
        let (r, ago) = reader.just_played(&dir, &me).unwrap();
        assert_eq!((r.score, mine(&r).team, mine(&r).sums), ([1, 3], 1, [1900, 6, 2, 1]));
        assert!((399..410).contains(&ago.as_secs()));
        std::fs::create_dir_all(&second).unwrap();
        // The player left, came back (a second folder), and died in the round that won it.
        let mut last = Made::new(4, [1, 3], [1, 4], [[6, 2, 1, 1900], [1, 2, 0, 400], [3, 3, 0, 900], [3, 3, 2, 800]]);
        last.row(2, &[(KILLS, 4)]);
        last.row(0, &[(DEATHS, 3)]);
        last.kill("Rook1", "YOU", false);
        save(second.join("b-R01.rec"), &last, 0);
        // Written this very moment: the game may not be done with it.
        assert_eq!(reader.just_played(&dir, &me), None);
        save(second.join("b-R01.rec"), &last, 5);
        assert!(reader.just_played(&dir, &me).unwrap().0.last(), "the match is over");
        let rounds = reader.whole(&dir).unwrap();
        assert_eq!(rounds.iter().map(|r| r.number).collect::<Vec<_>>(), [3, 4]);
        // All of it is on the card, the rounds from before the player came back too.
        let t = crate::board::of(rounds.clone()).unwrap();
        let you = t.teams[0].rows.iter().find(|r| r.you).unwrap();
        assert_eq!((t.teams[0].score, t.teams[1].score, t.result, you.sums), (4, 1, Some(crate::matches::Outcome::Win), [1900, 6, 3, 1]));
        assert_eq!((you.rounds, you.lived, you.clutches, you.opened, you.headshots, you.each.iter().map(|e| e.kills).max()), (2, 1, 1, 1, 1, Some(2)));
        // A while later it is still the last one there was.
        save(second.join("b-R01.rec"), &last, 900);
        assert_eq!(reader.just_played(&dir, &me), None);
        assert!(reader.newest(&dir, &me).is_some_and(|(was, ago)| was == rounds && ago.as_secs() >= 899));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn what_is_written_during_a_round_is_kept_as_it_grows() {
        use std::io::Write;
        let dir = std::env::temp_dir().join(format!("padloom-record-{}", std::process::id()));
        let (tmp, saved, to) = (dir.join("tmp"), dir.join("saved"), dir.join("to"));
        std::fs::create_dir_all(tmp.join("inner")).unwrap();
        std::fs::create_dir_all(saved.join("Match-1")).unwrap();
        let recording = std::thread::spawn({
            let (tmp, saved, to) = (tmp.clone(), saved.clone(), to.clone());
            move || record(&tmp, &saved, &to, 1, 1).unwrap()
        });
        std::thread::sleep(Duration::from_millis(200));
        let live = tmp.join("inner").join("round.tmp");
        let mut f = std::fs::File::create(&live).unwrap();
        for piece in [b"first ", b"second", b" third"] {
            f.write_all(piece).unwrap();
            std::thread::sleep(Duration::from_millis(700));
        }
        // The game can take its file away whatever is reading it.
        drop(f);
        std::fs::remove_file(&live).unwrap();
        std::thread::sleep(Duration::from_millis(700));
        std::fs::write(saved.join("Match-1").join("a-R01.rec"), b"x").unwrap();
        recording.join().unwrap();
        assert_eq!(std::fs::read(to.join("001-round.tmp")).unwrap(), b"first second third");
        let log = std::fs::read_to_string(to.join("log.txt")).unwrap();
        assert!(log.contains("gone 001-round.tmp") && log.contains("saved 1") && log.ends_with("done\n"), "{log}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_score_stands_from_round_to_round_and_goes_with_the_match() {
        let dir = std::env::temp_dir().join(format!("padloom-standing-{}", std::process::id()));
        let (first, second) = (dir.join("Match-2026-01-01_10-00-00-1"), dir.join("Match-2026-01-01_10-40-00-1"));
        std::fs::create_dir_all(&first).unwrap();
        let save = |path: PathBuf, score: [u32; 2], old: u64| {
            std::fs::write(&path, Made::new(0, [0, 0], score, [[0; 4]; 4]).file()).unwrap();
            std::fs::File::options().write(true).open(&path).unwrap().set_modified(SystemTime::now() - Duration::from_secs(old)).unwrap();
        };
        assert_eq!(standing(&dir), None);
        // The one playing here is on the second team, so its number comes first.
        save(first.join("a-R01.rec"), [1, 0], 300);
        assert_eq!(standing(&dir), Some([0, 1]));
        save(first.join("a-R02.rec"), [1, 1], 5);
        assert_eq!(standing(&dir), Some([1, 1]));
        // Still being written, and long gone: neither says how the match stands.
        save(first.join("a-R02.rec"), [1, 1], 0);
        assert_eq!(standing(&dir), None);
        save(first.join("a-R02.rec"), [1, 1], 430);
        assert_eq!(standing(&dir), None);
        // A match that is won shows its score for a minute.
        save(first.join("a-R03.rec"), [1, 4], 20);
        assert_eq!(standing(&dir), Some([4, 1]));
        save(first.join("a-R03.rec"), [1, 4], 70);
        assert_eq!(standing(&dir), None);
        // The newest match is the one that counts, and a file that is no replay is none.
        std::fs::create_dir_all(&second).unwrap();
        assert_eq!(standing(&dir), None);
        save(second.join("b-R01.rec"), [0, 1], 10);
        assert_eq!(standing(&dir), Some([1, 0]));
        std::fs::write(second.join("b-R02.rec"), b"dissect").unwrap();
        std::fs::File::options().write(true).open(second.join("b-R02.rec")).unwrap().set_modified(SystemTime::now() - Duration::from_secs(5)).unwrap();
        assert_eq!(standing(&dir), None);
        assert!(is_siege("Tom Clancy's Rainbow Six Siege") && !is_siege("Rocket League"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
