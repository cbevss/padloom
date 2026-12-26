//! The damage report of a Siege round: who hurt whom, and by how much, from the replay the game
//! saves as the round ends (see `replay`).
//!
//! The replay has every player's health each time it changes, but not who did it. It also has
//! the rounds left in every gun, and the clock to the thousandth of a second: a hit comes some
//! 20 ms after the shot that made it. So a hit belongs to the player whose gun went off just
//! then, and the one that killed to whoever the scoreboard gave the kill. Damage no gun of the
//! other side accounts for (gadgets, fire, falls) is kept as nobody's.
//!
//! Learnt by comparing replays with the damage noted down hit by hit for the same matches (see
//! `hitlog`), which stands over this where it is to be had.

use crate::replay::{Kill, Seat, find, u32_at};
use std::collections::{HashMap, HashSet};

/// Something written about a thing in the round: what it is, and that four bytes follow.
const HEALTH: [u8; 5] = [0x25, 0x26, 0x76, 0xC9, 4];
const LOADED: [u8; 5] = [0x77, 0xCA, 0x96, 0xDE, 4];
/// The clock of the round in milliseconds, running down.
const CLOCK: [u8; 5] = [0x18, 0x37, 0x46, 0x6C, 4];
/// Two things only written about a player's body, which stands three before their scoreboard row.
const BODY: [[u8; 4]; 2] = [[0x66, 0xAC, 0x77, 0x24], [0xCC, 0x18, 0x32, 0xC4]];

/// A player is whole again with at least this much: the least any operator starts with.
const WHOLE: u32 = 100;
/// How far from a hit its shot is looked for, before and after, by the clock.
const BEFORE: i64 = 400;
const AFTER: i64 = 120;
/// How long after the shot a hit usually is.
const USUAL: i64 = 20;
/// What a player still has once they are down, which their health in the replay leaves out.
const DOWN: u32 = 20;
/// Hits on one player this close together are likely one player's.
const BURST: i64 = 1500;

/// Health a player lost at once, what was left, and which player took it, if a gun or the
/// scoreboard says so.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Hurt {
    pub by: Option<usize>,
    pub of: usize,
    pub lost: u32,
    pub left: u32,
    /// Where in the replay it is written.
    pub at: usize,
}

/// The round's clock as it is written through the replay.
pub(crate) struct Clock(Vec<(usize, i64, i64)>);

impl Clock {
    pub(crate) fn read(b: &[u8]) -> Self {
        // It runs down, and is set anew at times; the time that went by only grows.
        let (mut last, mut gone) = (None, 0);
        Clock(
            written(b, &CLOCK)
                .into_iter()
                .map(|(at, _, left)| {
                    let left = left as i64;
                    gone += last.map_or(0, |l: i64| l - left).clamp(0, 5000);
                    last = Some(left);
                    (at, left, gone)
                })
                .collect(),
        )
    }

    /// What the clock had left at a place in the replay, and how much time had gone by.
    pub(crate) fn at(&self, at: usize) -> Option<(i64, i64)> {
        self.0[..self.0.partition_point(|c| c.0 <= at)].last().map(|c| (c.1, c.2))
    }
}

/// Every time a value is written: where, about which thing, and the value.
fn written(b: &[u8], what: &[u8; 5]) -> Vec<(usize, u32, u32)> {
    let about = |at: usize| (at >= 9 && b[at - 9] == 0x23 && b[at - 4..at] == [0; 4]).then(|| u32_at(b, at - 8)).flatten();
    memchr::memmem::find_iter(b, what).filter_map(|at| Some((at, about(at)?, u32_at(b, at + 5)?))).collect()
}

/// Things of one player are numbered next to each other, but the numbers are written with some
/// bits turned round, the same ones all through a round. Finds which, so that every row of the
/// scoreboard has a health just after it and a body three before.
fn turned(rows: &[u32], healths: &HashSet<u32>, bodies: &HashSet<u32>) -> Option<u32> {
    let fits = |k: u32| rows.iter().map(|&r| healths.contains(&beside(r, 1, k)) as usize + bodies.contains(&beside(r, -3, k)) as usize).sum::<usize>();
    // The first of the best; the higher bits only matter when the count carries into them.
    let best = (0..4096).rev().max_by_key(|&k| fits(k))?;
    (fits(best) > rows.len()).then_some(best)
}

/// The thing so many places from another.
fn beside(id: u32, by: i32, turned: u32) -> u32 {
    (id ^ turned).wrapping_add_signed(by) ^ turned
}

/// All the damage of a round, in the order it was done.
pub(crate) fn hurts(b: &[u8], clock: &Clock, seats: &[Seat], kills: &[Kill]) -> Vec<Hurt> {
    let healths = written(b, &HEALTH);
    let rows: Vec<(usize, u32)> = seats.iter().enumerate().filter_map(|(n, s)| Some((n, s.row?))).collect();
    let bodies = BODY.iter().flat_map(|w| memchr::memmem::find_iter(b, w)).filter(|&at| at >= 9 && b[at - 9] == 0x23).filter_map(|at| u32_at(b, at - 8)).collect();
    let Some(k) = turned(&rows.iter().map(|r| r.1).collect::<Vec<_>>(), &healths.iter().map(|h| h.1).collect(), &bodies) else { return Vec::new() };

    let time = |at: usize| clock.at(at).map(|c| c.0);
    let shots = shots(b, &rows, k);

    // What each player lost, and when.
    let mut hits: Vec<(usize, usize, u32, u32)> = Vec::new();
    for &(who, row) in &rows {
        let mine = beside(row, 1, k);
        let died = seats[who].died;
        // Dead at once, or down first and finished later.
        let at_once = |at: usize| died.is_some_and(|d| time(d).zip(time(at)).is_none_or(|(a, b)| (a - b).abs() <= BURST));
        let mut last: Option<(usize, u32)> = None;
        let from = hits.len();
        for &(at, _, now) in healths.iter().filter(|h| h.1 == mine) {
            match last {
                // Up again and whole: what came before was the round before.
                Some((_, 0)) if now >= WHOLE => hits.truncate(from),
                // Health above the usual wears off a point at a time, which nobody did.
                Some((_, was)) if was > now + 1 => match now {
                    0 if at_once(at) => hits.push((at, who, was + DOWN, 0)),
                    _ => hits.push((at, who, was - now, now + DOWN)),
                },
                _ => {}
            }
            last = Some((at, now));
        }
        // The last of it isn't always written when somebody dies.
        if let (Some((at, was)), Some(died)) = (last.filter(|l| l.1 > 0 || !at_once(l.0)), died) {
            hits.push((died.max(at + 1), who, was + DOWN, 0));
        }
    }
    hits.sort_unstable();

    // Who could have made each hit, and how badly the moment fits.
    let fits: Vec<HashMap<usize, i64>> = hits
        .iter()
        .map(|&(at, of, ..)| {
            let mut could: HashMap<usize, i64> = HashMap::new();
            let Some(then) = time(at) else { return could };
            let next = shots.partition_point(|s| s.0 < at);
            for &(shot, by) in &shots[next.saturating_sub(80)..shots.len().min(next + 30)] {
                let Some(ago) = time(shot).map(|t| t - then).filter(|t| (-AFTER..=BEFORE).contains(t)) else { continue };
                if seats[by].team != seats[of].team {
                    let off = (ago - USUAL).abs() + if ago < 0 { 30 } else { 0 };
                    could.entry(by).and_modify(|o| *o = off.min(*o)).or_insert(off);
                }
            }
            could
        })
        .collect();

    hits.iter()
        .enumerate()
        .map(|(n, &(at, of, lost, left))| {
            let credit = kills.iter().find(|k| k.of == Some(of)).and_then(|k| k.credit);
            // Whoever fits more of the hits around this one is the likelier when two shot at once.
            let near = |m: usize| hits[m].1 == of && time(hits[m].0).zip(time(at)).is_some_and(|(a, b)| (a - b).abs() <= BURST);
            let around: Vec<usize> = (n.saturating_sub(12)..hits.len().min(n + 13)).filter(|&m| near(m)).collect();
            let doubt = |by: usize, off: i64| {
                let others = around.iter().filter(|&&m| fits[m].get(&by).is_some_and(|o| *o < 60)).count() as i64;
                let killed = credit == Some(by) && around.iter().any(|&m| hits[m].3 == 0);
                off - 15 * others.min(5) - if killed { 20 } else { 0 }
            };
            let shot = fits[n].iter().map(|(&by, &off)| (doubt(by, off), by)).min().map(|b| b.1);
            Hurt { by: if left == 0 && credit.is_some() { credit } else { shot }, of, lost, left, at }
        })
        .collect()
}

/// Every shot: where it is written, and whose it was. A gun is somebody's when it was set up
/// just before their body.
fn shots(b: &[u8], rows: &[(usize, u32)], turned: u32) -> Vec<(usize, usize)> {
    let mut guns: HashMap<u32, (Option<usize>, u32)> = HashMap::new();
    let mut shots = Vec::new();
    for (at, gun, left) in written(b, &LOADED) {
        let (owner, last) = guns.entry(gun).or_insert_with(|| {
            let after = &b[at..b.len().min(at + 2500)];
            let body = |row: u32| {
                let mut sign = [0u8; 9];
                sign[0] = 0x23;
                sign[1..5].copy_from_slice(&beside(row, -3, turned).to_le_bytes());
                find(after, &sign, 0)
            };
            (rows.iter().filter_map(|&(who, row)| Some((body(row)?, who))).min().map(|o| o.1), left)
        });
        if left < *last {
            shots.extend(owner.map(|o| (at, o)));
        }
        *last = left;
    }
    shots
}
