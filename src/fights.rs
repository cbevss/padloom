//! The damage report of a Siege round, over the game from when the round ends until the next one
//! begins: who you hurt on the left, who hurt you on the right, a fight to a line, and beside it
//! whichever fight is looked at closer. It never takes the keyboard; the mouse reaches it when the
//! game lets go of the pointer (choosing an operator, say), or as it is set.
//!
//! Where the hits come from: the replay Siege saves (`replay`, `damage`) or, where there is one,
//! the list another program on this PC keeps (`hitlog`), which has guns, rooms and body parts.
//! Whether it is up at all is decided in `siege::show`; there is one report for every round.

pub(crate) mod closer;
mod facts;
pub(crate) mod page;
mod window;

pub use crate::siege::kit::calm;
pub use facts::*;
pub use window::{Inside, beside, matches, save};

use crate::siege::cfg::{self, View as Page};
use crate::siege::show;
use page::{Hot, Open};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

// ---- what is shown ----

#[derive(Default)]
struct Shown {
    rounds: Vec<Report>,
    picked: usize,
    /// Matches that made way for a later one. The replays still have their rounds for a while.
    passed: Vec<String>,
    /// The player chose an earlier round to look at.
    looking_back: bool,
    tab: usize,
    /// Whether the page is the one they turned to rather than the one it opens on.
    turned: bool,
    list: bool,
    /// How far each page is scrolled down.
    scroll: [f32; 3],
    /// What is to be opened beside it when the window gets to it.
    open: Option<Open>,
    /// Goes up with every change, so that the window knows to draw again.
    turn: u64,
}

static SHOWN: Mutex<Option<Shown>> = Mutex::new(None);
static ON: AtomicBool = AtomicBool::new(false);

fn with<T>(f: impl FnOnce(&mut Shown) -> T) -> T {
    f(SHOWN.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_with(Shown::default))
}

/// The setting, told over and over: costs nothing while it stays the same.
pub fn set(on: bool) {
    if ON.swap(on, Ordering::Relaxed) == on || !on {
        return;
    }
    crate::tracker::follow_rounds();
    crate::hitlog::start();
    crate::siege::beside::start();
    window::start();
}

pub fn wanted() -> bool {
    ON.load(Ordering::Relaxed)
}

impl Shown {
    /// Takes a round in, one that just ended or one to look back at. One that was listed hit by
    /// hit stands over one that was worked out, and of two listings the later one. Says whether
    /// anything changed.
    fn take(&mut self, r: Report, now: bool, latest: bool) -> bool {
        if self.passed.contains(&r.id) {
            return false;
        }
        if self.rounds.first().is_some_and(|f| f.id != r.id) {
            // Another match's: the one being played, or an old one the replays still have.
            if !now && !r.exact {
                return false;
            }
            self.clear();
        }
        let looked_at = self.rounds.get(self.picked).map(|r| r.number);
        let number = r.number;
        let new = match self.rounds.binary_search_by_key(&number, |r| r.number) {
            Ok(n) if self.rounds[n].exact && !r.exact || self.rounds[n] == r => return false,
            Ok(n) => {
                self.rounds[n] = r;
                false
            }
            Err(n) => {
                self.rounds.insert(n, r);
                true
            }
        };
        let last = self.rounds.len() - 1;
        let stays = self.rounds.iter().position(|r| Some(r.number) == looked_at);
        // The latest round, unless the player looks back at another and wants it kept.
        self.picked = match stays {
            Some(n) if !new || self.rounds[last].number != number || self.looking_back && !latest => n,
            _ => last,
        };
        if stays != Some(self.picked) {
            self.afresh();
        }
        self.turn += 1;
        true
    }

    /// Makes way for another match.
    fn clear(&mut self) {
        let mut passed = std::mem::take(&mut self.passed);
        passed.extend(self.rounds.first().map(|r| r.id.clone()));
        let over = passed.len().saturating_sub(20);
        passed.drain(..over);
        *self = Shown { turn: self.turn + 1, tab: self.tab, turned: self.turned, passed, ..Default::default() };
    }

    /// Another round is looked at: nothing of the one before is open or scrolled.
    fn afresh(&mut self) {
        (self.list, self.scroll, self.open) = (false, [0.0; 3], None);
        self.looking_back = self.picked + 1 < self.rounds.len();
    }

    fn pick(&mut self, n: usize) {
        if n < self.rounds.len() && n != self.picked {
            self.picked = n;
            self.afresh();
        }
        self.list = false;
        self.turn += 1;
    }

    fn turn_to(&mut self, tab: usize) {
        (self.tab, self.turned, self.list) = (tab.min(2), true, false);
        self.turn += 1;
    }

    /// A round that just ended comes up: on the page it is set to open on.
    fn come_up(&mut self, c: &cfg::Report) {
        if !(c.remember_view && self.turned) {
            self.tab = page_of(c.view);
        }
        self.list = false;
        self.turn += 1;
    }

    fn press(&mut self, on: Option<Hot>) {
        let was_open = std::mem::take(&mut self.list);
        match on {
            Some(Hot::Rounds) => self.list = !was_open,
            Some(Hot::Round(n)) => self.pick(n),
            Some(Hot::Tab(n)) if !was_open => self.turn_to(n),
            Some(Hot::Earlier) if !was_open && self.picked > 0 => self.pick(self.picked - 1),
            Some(Hot::Later) if !was_open => self.pick(self.picked + 1),
            _ => {}
        }
        self.turn += 1;
    }
}

fn page_of(v: Page) -> usize {
    match v {
        Page::Fights => 0,
        Page::Lobby => 1,
        Page::Round => 2,
    }
}

/// Another match has begun: the rounds of the one before aren't this one's.
pub fn new_match(id: &str) {
    with(|s| {
        if s.rounds.first().is_some_and(|r| r.id != id) {
            s.clear();
        }
    });
}

/// Keeps a round to look back at.
pub fn keep(r: Report) {
    if wanted() {
        with(|s| s.take(r, false, true));
    }
}

/// A round that just ended. Its report comes up once; told again of the same round, by another
/// source or with corrections, only what it says changes.
pub fn put(r: Report) {
    if !wanted() {
        return;
    }
    let c = crate::siege::now();
    let (id, number) = (r.id.clone(), r.number);
    with(|s| s.take(r, true, c.report.latest));
    if show::round_over(&id, number) {
        with(|s| s.come_up(&c.report));
    }
}

/// Brings up a round that is over, for the player: from the scoreboard, say. Says whether there
/// is one.
pub fn look_at(id: &str, number: u32) -> bool {
    let there = with(|s| {
        let n = s.rounds.iter().position(|r| r.id == id && r.number == number);
        if let Some(n) = n {
            s.pick(n);
        }
        n.is_some()
    });
    if there {
        show::open_report();
    }
    there
}

pub fn has_round(id: &str, number: u32) -> bool {
    with(|s| s.rounds.iter().any(|r| r.id == id && r.number == number))
}

/// Whether there is anything of a player in the rounds of a match, and of them against you.
pub fn has(id: &str, player: &str) -> (bool, bool) {
    with(|s| {
        let mut has = (false, false);
        for r in s.rounds.iter().filter(|r| r.id == id) {
            if let Some(who) = r.players.iter().position(|p| !player.is_empty() && p.id.eq_ignore_ascii_case(player)) {
                has.0 = true;
                has.1 |= r.me().is_some_and(|me| me != who && r.between(me, who).is_some());
            }
        }
        has
    })
}

/// Brings up the last round there is of a match with everything a player did in it opened, or
/// what went on between them and you.
pub fn look_at_player(id: &str, player: &str, with_you: bool) -> bool {
    let there = with(|s| {
        let Some((n, tab, open)) = found(&s.rounds, player, with_you).filter(|f| s.rounds[f.0].id == id) else { return false };
        s.pick(n);
        s.turn_to(tab);
        s.open = Some(open);
        true
    });
    if there {
        show::open_report();
    }
    there
}

/// The last round with a player in it, or with something between them and you: its place, the
/// page of the report it is on, and what to open there.
fn found(rounds: &[Report], player: &str, with_you: bool) -> Option<(usize, usize, Open)> {
    rounds.iter().enumerate().rev().find_map(|(n, r)| {
        let who = r.players.iter().position(|p| p.id.eq_ignore_ascii_case(player))?;
        let fight = r.me().and_then(|me| r.between(me, who).map(|f| Open::Fight(f.key())));
        if with_you { Some((n, 0, fight?)) } else { Some((n, 1, Open::Player(who))) }
    })
}

/// The rounds there are of the match, for the other panels and pages.
pub fn rounds() -> Vec<Report> {
    with(|s| s.rounds.clone())
}

/// Goes up with every change to the rounds, so that nobody copies them for nothing.
pub fn turn() -> u64 {
    with(|s| s.turn)
}

pub(crate) fn siege_in_front() -> bool {
    // Dev aid: with PADLOOM_NOTE_SHOW it shows without the game (see `--damage-report`).
    std::env::var_os("PADLOOM_NOTE_SHOW").is_some() || crate::platform::foreground_game().is_some_and(|g| crate::replay::is_siege(&g.1))
}

#[cfg(test)]
mod tests;
