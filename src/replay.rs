//! Siege's own match replays, read for the numbers on its scoreboard. With Match Replay on, the
//! game writes a file as each round ends, and in it is every player's row: kills, deaths,
//! assists and score, with who killed whom. So the moment the last round is in, Padloom can say
//! how the match went by itself. The files are only read: nothing is changed, moved or sent.
//!
//! What the files look like was learnt from r6-dissect (see NOTICE.md) and from comparing the
//! figures with finished matches.

use crate::model::Player;
use std::collections::HashMap;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

/// The most a round may unpack to; a real one is around 35 MB.
const MOST: usize = 300 << 20;
/// How long after its last round a match may still be shown: one that ended before Padloom
/// was started is old news.
const NEWS: Duration = Duration::from_secs(3 * 60);

/// One round, as the player Padloom looks for played it.
#[derive(Clone, PartialEq, Debug, Default)]
pub struct Round {
    /// The match it belongs to, by the same id stats.cc gives it.
    pub id: String,
    pub map: u64,
    pub kind: u32,
    /// Which round it was, from 0.
    pub number: u32,
    /// How many rounds a match has, and how many more in overtime.
    pub rounds: [u32; 2],
    /// The rounds won by each team once this one was over, and which team the player is on.
    pub score: [u32; 2],
    pub team: usize,
    /// The player's row on the scoreboard when the round ended: totals for the whole match.
    pub kills: u32,
    pub deaths: u32,
    pub assists: u32,
    pub points: u32,
    /// What happened in this round alone.
    pub round_kills: u32,
    pub headshots: u32,
    pub first_kill: bool,
    pub survived: bool,
    /// How many were left against the player alone, when the round was won from there.
    pub clutch: u32,
}

/// A match, added up from its rounds.
#[derive(Clone, PartialEq, Debug, Default)]
pub struct Match {
    pub id: String,
    pub map: u64,
    pub kind: u32,
    /// The player's team first.
    pub score: [u32; 2],
    pub kills: u32,
    pub deaths: u32,
    pub assists: u32,
    pub points: u32,
    /// How many of its rounds were there to read: fewer than were played when the player
    /// left and came back.
    pub seen: u32,
    pub seen_kills: u32,
    pub headshots: u32,
    pub first_kills: u32,
    pub survived: u32,
    pub clutches: u32,
    /// The most kills in one round.
    pub best_round: u32,
}

// ---- the file ----

fn u32_at(b: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(b.get(at..at + 4)?.try_into().ok()?))
}

/// Where a run of bytes is next, from a place on.
fn find(b: &[u8], what: &[u8], from: usize) -> Option<usize> {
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
struct Seat {
    id: String,
    name: String,
    team: usize,
    /// The name the round's events know them by: "YOU" for whoever was playing on this PC.
    shown: String,
    /// Which row of the scoreboard is theirs; none for someone who wasn't there.
    row: Option<u32>,
    /// Kills, deaths, assists and score as the round began, and as it ended.
    before: [Option<u32>; 4],
    after: [u32; 4],
}

/// Someone killed someone, as the list at the top of the screen had it.
struct Kill {
    at: usize,
    of: Option<usize>,
    names: (Vec<u8>, Vec<u8>),
    headshot: bool,
    /// Whose kill the scoreboard counted it as.
    credit: Option<usize>,
}

const KILLS: [u8; 4] = [0x1C, 0xD2, 0xB1, 0x9D];
const DEATHS: [u8; 4] = [0xCD, 0x9C, 0x5D, 0x72];
const ASSISTS: [u8; 4] = [0x4D, 0x73, 0x7F, 0x9E];
const POINTS: [u8; 4] = [0xEC, 0xDA, 0x4F, 0x80];
/// A name coming into the round, and the profile it belongs to.
const NAME: [u8; 5] = [0x22, 0x07, 0x94, 0x9B, 0xDC];
const PROFILE: [u8; 5] = [0x8A, 0x50, 0x9B, 0xD0, 0x24];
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

/// The round a file holds, for a player: the one with that profile or name, or else whoever
/// was playing on this PC. None when it isn't a finished round Padloom can read.
pub fn read(b: &[u8], who: &Player) -> Option<Round> {
    if !b.starts_with(b"dissect") {
        return None;
    }
    let facts = facts(b);
    let fact = |name: &str| facts.iter().find(|f| f.0 == name).map(|f| f.1.as_str());
    let number = |name: &str| fact(name).and_then(|v| v.parse::<u32>().ok());
    let mut seats: Vec<Seat> = Vec::new();
    for (name, value) in &facts {
        match (name.as_str(), seats.last_mut()) {
            ("playerid", _) => seats.push(Seat::default()),
            ("profileid", Some(s)) => s.id = value.clone(),
            ("playername", Some(s)) => s.name = value.clone(),
            ("team", Some(s)) => s.team = value.parse::<usize>().ok().filter(|t| *t < 2)?,
            _ => {}
        }
    }
    let started = [number("startingteamscore0")?, number("startingteamscore1")?];
    let score = [number("teamscore0")?, number("teamscore1")?];
    let body = unpack(b);
    seat_all(&body, &mut seats);
    let rises = follow_rows(&body, &mut seats);
    let kills = kill_list(&body, &seats, &rises);

    let playing = fact("recordingprofileid").unwrap_or("");
    let me = seats
        .iter()
        .position(|s| !who.id.is_empty() && s.id.eq_ignore_ascii_case(&who.id))
        .or_else(|| seats.iter().position(|s| !who.username.is_empty() && s.name.eq_ignore_ascii_case(&who.username)))
        .or_else(|| seats.iter().position(|s| s.id == playing))?;
    let mine = &seats[me];
    mine.row?;
    let rose = |k: usize| mine.after[k].saturating_sub(mine.before[k].unwrap_or(0));
    let won = score[mine.team] > started[mine.team];
    let first = kills.iter().find(|k| k.of.is_some());
    Some(Round {
        id: fact("id")?.to_string(),
        map: fact("worldid").and_then(|v| v.parse().ok()).unwrap_or(0),
        kind: number("matchtype").unwrap_or(0),
        number: number("roundnumber").unwrap_or(0),
        rounds: [number("roundspermatch")?, number("roundspermatchovertime").unwrap_or(0)],
        score,
        team: mine.team,
        kills: mine.after[0],
        deaths: mine.after[1],
        assists: mine.after[2],
        points: mine.after[3],
        round_kills: rose(0),
        headshots: kills.iter().filter(|k| k.credit == Some(me) && k.headshot).count() as u32,
        first_kill: first.is_some_and(|k| k.credit == Some(me)),
        survived: rose(1) == 0,
        clutch: if won { left_alone(&seats, &kills, me) } else { 0 },
    })
}

/// Finds each player's name in the round and their row of the scoreboard.
fn seat_all(b: &[u8], seats: &mut [Seat]) {
    let mut at = 0;
    while let Some(i) = find(b, &NAME, at) {
        at = i + NAME.len();
        let Some(name) = b.get(at).and_then(|&long| b.get(at + 1..at + 1 + long as usize)) else { continue };
        let Some(p) = find(&b[..b.len().min(i + 6100)], &PROFILE, i) else { continue };
        let Some(id) = b.get(p + 5..p + 41) else { continue };
        let Some(seat) = seats.iter_mut().find(|s| s.row.is_none() && s.id.as_bytes() == id) else { continue };
        // The row was set up just before the name: its number, then the kills.
        let from = i.saturating_sub(400);
        let kills = [KILLS[0], KILLS[1], KILLS[2], KILLS[3], 4];
        if let Some(k) = memchr::memmem::rfind(&b[from..i], &kills).map(|k| k + from).filter(|&k| k >= 9 && b[k - 9] == 0x23) {
            seat.shown = String::from_utf8_lossy(name).into_owned();
            seat.row = u32_at(b, k - 8);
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

/// Adds a match up from its rounds, in the order they were played.
pub fn sum(rounds: &[Round]) -> Option<Match> {
    let last = rounds.last()?;
    let add = |f: fn(&Round) -> u32| rounds.iter().map(f).sum::<u32>();
    Some(Match {
        id: last.id.clone(),
        map: last.map,
        kind: last.kind,
        score: [last.score[last.team], last.score[1 - last.team]],
        // The board counts on through the match, so its last row has rounds that weren't seen too.
        kills: last.kills,
        deaths: last.deaths,
        assists: last.assists,
        points: last.points,
        seen: rounds.len() as u32,
        seen_kills: add(|r| r.round_kills),
        headshots: add(|r| r.headshots),
        first_kills: add(|r| r.first_kill as u32),
        survived: add(|r| r.survived as u32),
        clutches: add(|r| (r.clutch > 0) as u32),
        best_round: rounds.iter().map(|r| r.round_kills).max().unwrap_or(0),
    })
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

// ---- the folder ----

/// The folder the replays are in, beside the game.
fn replays_beside(program: &Path) -> Option<PathBuf> {
    Some(program.parent()?.join("MatchReplay")).filter(|f| f.is_dir())
}

/// Where the running Siege keeps its replays, or the one installed when it isn't running.
pub fn folder(running_only: bool) -> Option<PathBuf> {
    let running = crate::platform::running_game_path().filter(|p| p.to_lowercase().contains("rainbow six"));
    match running {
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

/// The match a round belongs to, without reading the round.
fn id_of(file: &Path) -> Option<String> {
    let mut front = Vec::new();
    std::fs::File::open(file).ok()?.take(64 << 10).read_to_end(&mut front).ok()?;
    facts(&front).into_iter().find(|f| f.0 == "id").map(|f| f.1)
}

/// The rounds read so far, so that when a match ends only its last one is left to read.
#[derive(Default)]
pub struct Reader {
    who: Player,
    read: HashMap<PathBuf, (u64, Option<Round>)>,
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
            *self = Reader { who: who.clone(), read: HashMap::new() };
        }
    }

    /// Everything read of the match a folder's last round belongs to, if that round ended it.
    /// Leaving a match and coming back starts a second folder for it, so the ones before are
    /// looked in too.
    fn ended(&mut self, all: &[PathBuf], n: usize) -> Option<Match> {
        let last = rounds_in(all.get(n)?).pop().and_then(|f| self.round(&f)).filter(|r| over(r.score, r.rounds))?;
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
        sum(&rounds)
    }

    /// One look at the folder: reads a round that is new, and gives the match when it has just
    /// ended and hasn't been given before.
    pub fn look(&mut self, folder: &Path, who: &Player, told: impl Fn(&str) -> bool) -> Option<Match> {
        self.looks_for(who);
        let all = matches(folder);
        let files = rounds_in(all.first()?);
        self.read.retain(|f, _| all.iter().take(4).any(|d| f.starts_with(d)));
        // The game writes a round in one go, in under a second; one just begun is left a moment.
        let last = files.last().filter(|f| age(f).is_some_and(|a| a >= Duration::from_millis(1200)))?;
        let news = age(last).is_some_and(|a| a < NEWS);
        if let Some(round) = self.round(last) {
            if news && over(round.score, round.rounds) && !told(&round.id) {
                return self.ended(&all, 0);
            }
        }
        // While a round is played there is time for the ones before it, one at a look.
        let left = files.iter().rev().find(|f| !self.read.contains_key(*f)).cloned();
        if let Some(f) = left.filter(|_| news) {
            self.round(&f);
        }
        None
    }

    /// The last finished match there is, and how long ago it ended.
    pub fn newest(&mut self, folder: &Path, who: &Player) -> Option<(Match, Duration)> {
        self.looks_for(who);
        let all = matches(folder);
        (0..all.len().min(6)).find_map(|n| {
            let ended = age(rounds_in(&all[n]).last()?)?;
            Some((self.ended(&all, n)?, ended))
        })
    }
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
            Some(m) => println!("{name} {} ms {m:?}", began.elapsed().as_millis()),
            None => println!("{name} not finished"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ME: &str = "0000000a-0000-4000-8000-00000000000a";

    /// A made-up round in the game's own form: two teams of two, the first of them on this PC.
    struct Made {
        head: Vec<u8>,
        body: Vec<u8>,
    }

    impl Made {
        fn new(number: u32, started: [u32; 2], score: [u32; 2], before: [[u32; 4]; 4]) -> Self {
            let mut head = b"dissect\0made up".to_vec();
            let mut say = |name: &str, value: &str| {
                for w in [name, value] {
                    head.extend((w.len() as u32).to_le_bytes());
                    head.extend([0; 4]);
                    head.extend(w.as_bytes());
                }
            };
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
            let mut made = Made { head, body: vec![7; 50] };
            for (i, (name, id, _)) in people.iter().enumerate() {
                made.row(i, &[(KILLS, before[i][0]), (DEATHS, before[i][1]), (ASSISTS, before[i][2]), (POINTS, before[i][3])]);
                made.body.extend([1, 2, 3]);
                made.body.extend(NAME);
                let shown = if i == 0 { "YOU" } else { name };
                made.body.push(shown.len() as u8);
                made.body.extend(shown.as_bytes());
                made.body.extend([9; 300]);
                made.body.extend(PROFILE);
                made.body.extend(id.as_bytes());
            }
            made
        }

        fn people() -> [(&'static str, &'static str, usize); 4] {
            [("Nordwind", ME, 1), ("Birch", "0000000b-0000-4000-8000-00000000000b", 1), ("Rook1", "0000000c-0000-4000-8000-00000000000c", 0), ("Pawn2", "0000000d-0000-4000-8000-00000000000d", 0)]
        }

        fn row(&mut self, who: usize, values: &[([u8; 4], u32)]) {
            self.body.push(0x23);
            self.body.extend((0xF000_0001u32 + who as u32).to_le_bytes());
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
            for piece in self.body.chunks(400) {
                f.extend(b"RPMC\0\0\0\0\0\0\0\0");
                f.extend(zstd::stream::encode_all(piece, 3).unwrap());
            }
            f
        }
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
        assert_eq!((r.id.as_str(), map_name(r.map), kind_name(r.kind), r.number), ("made-up-match", "Club House", "Ranked", 3));
        assert_eq!((r.kills, r.deaths, r.assists, r.points), (6, 2, 1, 1900));
        assert_eq!((r.score, r.team, r.round_kills, r.headshots), ([1, 3], 1, 2, 1));
        assert!(r.first_kill && r.survived);
        assert_eq!(r.clutch, 1);
        // Another player's row, found by their name; and by their profile when the name has changed.
        let pawn = read(&file, &who("PAWN2", "")).unwrap();
        assert_eq!((pawn.team, pawn.kills, pawn.deaths, pawn.survived, pawn.clutch), (0, 3, 3, false, 0));
        assert_eq!(read(&file, &who("New name", "0000000d-0000-4000-8000-00000000000d")), Some(pawn));
        // Somebody who wasn't in the match: then it is whoever played on this PC.
        assert_eq!(read(&file, &who("Nobody", "")), Some(r));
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
        assert_eq!((r.round_kills, r.headshots, r.first_kill, r.clutch), (1, 1, true, 0));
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
        assert_eq!((r.clutch, r.survived, r.first_kill), (2, true, false));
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
    fn a_match_ends_with_its_last_round_and_is_told_once() {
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
        let nothing_told = |_: &str| false;
        save(first.join("a-R01.rec"), &a_round(), 400);
        assert_eq!(reader.look(&dir, &me, nothing_told), None);
        // The player left, came back (a second folder), and died in the round that won it.
        let mut last = Made::new(4, [1, 3], [1, 4], [[6, 2, 1, 1900], [1, 2, 0, 400], [3, 3, 0, 900], [3, 3, 2, 800]]);
        last.row(2, &[(KILLS, 4)]);
        last.row(0, &[(DEATHS, 3)]);
        last.kill("Rook1", "YOU", false);
        save(second.join("b-R01.rec"), &last, 0);
        // Written this very moment: the game may not be done with it.
        assert_eq!(reader.look(&dir, &me, nothing_told), None);
        save(second.join("b-R01.rec"), &last, 5);
        let m = reader.look(&dir, &me, nothing_told).unwrap();
        assert_eq!((m.score, m.kills, m.deaths, m.assists), ([4, 1], 6, 3, 1));
        assert_eq!((m.seen, m.survived, m.clutches, m.first_kills, m.best_round, m.headshots), (2, 1, 1, 1, 2, 1));
        assert_eq!(reader.look(&dir, &me, |id| id == "made-up-match"), None);
        // An old match isn't news, but it is still the last one there was.
        save(second.join("b-R01.rec"), &last, 900);
        assert_eq!(reader.look(&dir, &me, nothing_told), None);
        assert!(reader.newest(&dir, &me).is_some_and(|(was, ago)| was == m && ago.as_secs() >= 899));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
