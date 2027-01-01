//! Padloom's own scoreboard for Siege, over the game for as long as its key is held: everybody's
//! score, kills and rounds so far, how each round went, and above all which operators are banned.
//!
//! What it knows comes from the same two places as the damage report. The replay Siege saves as
//! each round ends (`replay`) has every row of the scoreboard and the bans, up to that round.
//! Where another program on this PC keeps a log of the match (`hitlog`), it goes on during the
//! round too. Best ranks and averages are looked up once a match, when it is first opened.
//!
//! Nothing here says more about the other side than the game does itself: whose operator hasn't
//! been seen stays unknown for the round.

mod columns;
mod details;
pub mod known;
pub mod live;
pub(crate) mod page;
pub(crate) mod rules;
pub(crate) mod sample;
pub(crate) mod state;
mod tips;
mod window;

use crate::fights::Why;
use crate::matches::{Outcome, by_score};
use crate::siege::notes::About;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, Instant};

/// One player's part of a round that is over.
#[derive(Clone, PartialEq, Debug, Default)]
pub struct Line {
    /// Their profile, by which they are the same player from round to round.
    pub id: String,
    /// As the game showed it; empty when it kept the name to itself.
    pub name: String,
    /// They play under a name that isn't theirs.
    pub hidden: bool,
    /// In your party, and who they came with, as for a `Seat`. A replay says neither.
    pub party: Option<bool>,
    pub came: Option<usize>,
    pub team: usize,
    pub you: bool,
    pub operator: String,
    /// Score, kills, deaths and assists over the match, as the round left them.
    pub sums: [u32; 4],
    /// Kills, assists, and damage done to the other side, in this round.
    pub kills: u32,
    pub assists: u32,
    pub dealt: u32,
    /// Health they lost, and how many hits they landed on the other side, on the head among them.
    pub taken: u32,
    pub hits: u32,
    pub heads: u32,
    /// Kills by a shot to the head, and deaths of a team mate they paid back at once.
    pub headshots: u32,
    pub trades: u32,
    /// Between them and you: your kills of them, theirs of you, and the damage each way.
    pub duel: [u32; 4],
    pub died: bool,
    /// The first kill of the round was theirs, or the first death.
    pub opened: bool,
    pub fell: bool,
    /// Won the round from being the last one of their team.
    pub clutch: bool,
    /// Reverse friendly fire: what they do to their own team comes back to them. How it stood as
    /// the round began and as it ended, by its replay; nothing else says.
    pub reversed: Option<[bool; 2]>,
}

/// Whether somebody has reverse friendly fire, as far as anything says.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub enum Reversed {
    /// There was no word of it in this match yet.
    #[default]
    Unsaid,
    Off,
    /// By the last round there is word of it from.
    On,
    /// They came into their last match with it, before there is word of it in this one: it is a
    /// punishment that goes on from match to match.
    GoesOn,
}

impl Reversed {
    pub fn shows(self) -> bool {
        matches!(self, Reversed::On | Reversed::GoesOn)
    }
}

impl Past {
    /// Takes over what the damage report has of the same round, so that the two never say
    /// different things of it.
    pub fn tell(&mut self, r: &crate::fights::Report) {
        if (&self.id, self.number) != (&r.id, r.number) {
            return;
        }
        (self.why, self.long) = (r.why, r.long);
        let trades = r.trades();
        let me = r.me();
        for l in &mut self.lines {
            let same = |p: &crate::fights::Someone| if l.id.is_empty() { p.id.is_empty() && p.name == l.name } else { p.id == l.id };
            let Some(who) = r.players.iter().position(same) else { continue };
            let t = r.tally(who);
            (l.dealt, l.taken, l.hits, l.heads) = (t.dealt, t.taken, t.hits, t.heads);
            l.headshots = r.kills.iter().filter(|k| k.by == Some(who) && k.headshot && r.foes(who, k.of)).count() as u32;
            l.trades = trades.iter().filter(|t| t.by == who).count() as u32;
            if let Some(me) = me.filter(|m| *m != who) {
                let (out, into) = (r.side(me, who), r.side(who, me));
                l.duel = [out.killed as u32, into.killed as u32, out.lost, into.lost];
            }
        }
    }
}

/// An operator who can't be played.
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct Ban {
    pub attacker: bool,
    pub operator: String,
    /// The team that made it, where that is said.
    pub by: Option<usize>,
}

/// How a match ended, in the game's own word.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum End {
    /// That team won it, whether by its rounds or because the others gave up.
    Won(usize),
    /// Neither did: it was called off, say.
    Level,
}

/// A round that is over.
#[derive(Clone, PartialEq, Debug, Default)]
pub struct Past {
    /// The match, by the game's own id, and which of its rounds, from 0.
    pub id: String,
    pub number: u32,
    pub map: String,
    /// "Ranked", and "Bomb".
    pub kind: String,
    pub mode: String,
    /// How many rounds a match has, and how many more in overtime.
    pub rounds: [u32; 2],
    /// The rounds won by each team once this one was over, when that is known.
    pub score: Option<[u32; 2]>,
    pub won: Option<usize>,
    /// How it was won, and how long it took in milliseconds.
    pub why: Option<Why>,
    pub long: Option<i64>,
    /// The team that attacked.
    pub attack: Option<usize>,
    /// What the other defended, by the game's own names for it. Only the replay has that.
    pub site: String,
    pub lines: Vec<Line>,
    /// The bans that held in this round, in the order they were made.
    pub bans: Vec<Ban>,
    /// Whether it was followed as it was played, rather than read off the replay.
    pub live: bool,
    /// What became of the match, where this round ended it. Only its replay has that.
    pub end: Option<End>,
    /// Who came in while it was played and has no line in it: they had left, and are back. By
    /// their profiles, and only from its replay.
    pub back: Vec<String>,
}

/// Somebody in the match being played.
#[derive(Clone, PartialEq, Debug, Default)]
pub struct Seat {
    pub id: String,
    pub name: String,
    pub hidden: bool,
    /// Whether they are in your party, as the game itself says: in one you are too, and alone
    /// nobody is. None where it says nothing of that.
    pub party: Option<bool>,
    /// Who came to the match together, of both teams: they have the same number, and who came
    /// alone has 0. None as long as nothing says so.
    pub came: Option<usize>,
    pub team: usize,
    pub you: bool,
    /// Empty until the game says who they are.
    pub operator: String,
    /// The operators they had so far, where there are no rounds to tell.
    pub had: Vec<String>,
    pub sums: [u32; 4],
    pub ping: Option<u32>,
    /// The number on their ping marker, from 1; 0 for none.
    pub mark: u32,
    pub dead: bool,
    /// They left, or lost their connection and aren't back.
    pub gone: bool,
    /// They were gone with rounds still to be played, and not only at the match's end.
    pub quit: bool,
    /// The round they were playing as they went.
    pub part: Option<u32>,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Stage {
    /// Between two rounds.
    #[default]
    Between,
    /// Operators are banned and chosen.
    Planning,
    Playing,
    Over,
}

/// What a match is played by.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Game {
    /// Rounds, won by one team or the other.
    #[default]
    Rounds,
    /// Two teams and no rounds: whoever dies comes back, and the kills count.
    Teams,
    /// The same with everybody for themselves.
    Alone,
}

/// A place for a ban: whose it is, which of the three, and what became of it.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Place {
    pub attacker: bool,
    pub place: u32,
    pub by: Option<usize>,
    /// None while it is being voted on.
    pub operator: Option<String>,
}

/// The match as it stands this moment, where that is known.
#[derive(Clone, PartialEq, Debug, Default)]
pub struct Now {
    pub id: String,
    pub map: String,
    pub kind: String,
    pub mode: String,
    pub game: Game,
    pub rounds: [u32; 2],
    /// Who attacks in each round, and who won it, as far as it is known.
    pub plan: Vec<(Option<usize>, Option<usize>)>,
    /// The round being played, or about to be, from 0.
    pub round: u32,
    pub stage: Stage,
    pub seats: Vec<Seat>,
    pub bans: Vec<Place>,
}

// ---- what is put on the board ----

/// An operator somebody played in this match: on which side, and in how many rounds.
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct Played {
    pub operator: String,
    pub attack: Option<bool>,
    pub rounds: u32,
    /// They are playing it right now, and everybody can see that.
    pub now: bool,
}

/// What somebody did in one round.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Each {
    pub number: u32,
    pub kills: u32,
    pub dealt: u32,
    pub died: bool,
    /// Between them and you, as in a `Line`.
    pub duel: [u32; 4],
}

/// A row of the board: a player, with everything that is known of them.
#[derive(Clone, PartialEq, Debug, Default)]
pub struct Row {
    pub id: String,
    pub name: String,
    pub hidden: bool,
    pub party: Option<bool>,
    pub came: Option<usize>,
    pub you: bool,
    pub operator: String,
    pub dead: bool,
    pub gone: bool,
    pub mark: u32,
    pub ping: Option<u32>,
    pub sums: [u32; 4],
    /// The place they are in where everybody plays for themselves, from 1; 0 for none.
    pub place: u32,
    /// The rounds there are to go by, and what they did in them.
    pub rounds: u32,
    pub kills: u32,
    pub assists: u32,
    pub dealt: u32,
    pub taken: u32,
    pub hits: u32,
    pub heads: u32,
    pub headshots: u32,
    pub trades: u32,
    pub duel: [u32; 4],
    pub lived: u32,
    pub opened: u32,
    pub fell: u32,
    pub clutches: u32,
    pub reversed: Reversed,
    /// Those who came together have the same number: by the word of the game and of the log, and
    /// where neither says by who keeps playing together.
    pub squad: Option<usize>,
    /// The operators they played in this match, in the order they first did.
    pub played: Vec<Played>,
    pub each: Vec<Each>,
    /// The earlier matches they were in with you.
    pub met: known::Before,
    pub note: String,
    pub career: Option<known::Career>,
}

impl Row {
    /// Who this is, whatever place they have: by their profile, or else by their name.
    pub fn key(&self) -> u64 {
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        if self.id.is_empty() { self.name.hash(&mut h) } else { self.id.to_lowercase().hash(&mut h) }
        h.finish()
    }

    pub fn per_round(&self, what: u32) -> Option<f32> {
        (self.rounds > 0).then(|| what as f32 / self.rounds as f32)
    }
}

/// One of the rounds: whether your team attacks and whether it won, where that is known.
#[derive(Clone, PartialEq, Debug, Default)]
pub struct Slot {
    pub attack: Option<bool>,
    pub won: Option<bool>,
    pub why: Option<Why>,
    pub long: Option<i64>,
    /// The site that was defended.
    pub site: String,
    pub now: bool,
}

/// A place on the board for a ban.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Out {
    /// Who, and whether your team made the ban, where that is said.
    Banned(String, Option<bool>),
    /// The vote is on.
    Voting,
    /// Made for the round being played, and known once it is over.
    Unknown,
}

#[derive(Clone, PartialEq, Debug, Default)]
pub struct Team {
    pub rows: Vec<Row>,
    pub score: u32,
    /// Matches, K/D, kills a match and win rate, of an average player of the team.
    pub average: Option<[f64; 4]>,
    /// How many players that is of.
    pub counted: usize,
}

/// Everything on the board, your team first. Where everybody plays for themselves all of them
/// are in the second, you too: nobody is on your side.
#[derive(Clone, PartialEq, Debug, Default)]
pub struct Sheet {
    pub id: String,
    pub map: String,
    pub kind: String,
    pub mode: String,
    pub game: Game,
    pub teams: [Team; 2],
    pub slots: Vec<Slot>,
    /// How many of the rounds aren't overtime, and how many are played between changes of side.
    pub regular: usize,
    pub half: usize,
    /// The rounds of the match and of its overtime, as the match has it.
    pub rounds: [u32; 2],
    /// Whether your team attacks: in the round being played, or else in the next.
    pub attack: Option<bool>,
    /// Attackers, then defenders. None where there are no bans at all.
    pub bans: Option<[Vec<Out>; 2]>,
    /// Overtime has begun and its sides, and so its bans, aren't known yet.
    pub same_side: bool,
    pub live: bool,
    pub over: bool,
    /// How the match went for you, from the moment that is settled: the round that decides it is
    /// won a good while before the match is `over`.
    pub result: Option<Outcome>,
    /// How far the round is, where the match is followed live.
    pub stage: Option<Stage>,
    /// The round being played when it is followed live, or else the last one played, from 1.
    pub round: u32,
}

/// How many play in a free for all.
pub const LOBBY: usize = 10;

impl Sheet {
    /// What the match is called, as the game's own scoreboard has it: by the playlist it is of,
    /// or by the mode where that has a name of its own.
    pub fn called(&self) -> &str {
        let (kind, mode) = (self.kind.to_lowercase(), self.mode.to_lowercase());
        match self.game {
            Game::Alone => "Free For All",
            Game::Teams if mode.contains("deathmatch") || kind.contains("deathmatch") => "Team Deathmatch",
            _ if kind.contains("unranked") => "Unranked",
            _ if kind.contains("ranked") => "Ranked",
            _ if kind.contains("quick") => "Quick Match",
            _ if kind.contains("custom") => "Custom Game",
            _ => &self.kind,
        }
    }
}

/// The rounds seen of one match, and how it stands now.
#[derive(Default)]
struct Store {
    rounds: Vec<Past>,
    now: Option<Now>,
    /// When that was last heard, and the matches there were before this one.
    heard: Option<Instant>,
    /// When anything at all was last heard of it, its replays too.
    fresh: Option<Instant>,
    /// With when they made way, and the last round there was of each.
    passed: Vec<(String, Instant, Option<u32>)>,
    /// Goes up with every change, so that the window knows to draw again.
    turn: u64,
    /// The match there was news of last, and whether that was that it is over.
    told: Option<(String, bool)>,
    /// When the last match that ended was over, and who played in it.
    ended: Option<(Instant, Vec<String>)>,
    /// Dev aid: a made-up match in place of all that.
    posed: Option<Sheet>,
}

static STORE: Mutex<Option<Store>> = Mutex::new(None);
static ON: AtomicBool = AtomicBool::new(false);

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

fn with<T>(f: impl FnOnce(&mut Store) -> T) -> T {
    f(lock(&STORE).get_or_insert_with(Store::default))
}

/// Dev aid: has a made-up match shown as if it was being played, for a picture of the app.
pub fn pose(stand: sample::Stand) {
    with(|s| {
        s.posed = Some(sample::sheet(stand));
        s.turn += 1;
    });
}

/// The setting, told over and over: costs nothing while it stays the same.
pub fn set(on: bool) {
    if ON.swap(on, Ordering::Relaxed) != on && on {
        crate::tracker::follow_rounds();
        crate::hitlog::start();
        crate::siege::beside::start();
        window::start();
    }
}

pub fn wanted() -> bool {
    ON.load(Ordering::Relaxed)
}

/// Whether matches are followed at all: for the board, or for the card that comes after them.
pub fn followed() -> bool {
    wanted() || crate::tracker::card_wanted()
}

/// A round that is over: the last there is, with how long ago it ended, or an earlier one of the
/// match being played.
pub fn round(p: Past, ended: Option<Duration>) {
    if followed() {
        let seen = with(|s| s.take(p, ended).then(|| s.rounds.clone()));
        if let Some(rounds) = seen {
            if wanted() {
                known::remember(&rounds, ended);
            }
            say(with(Store::news));
        }
    }
}

/// The match that was just played, once it is settled how it went. None of one that ended before
/// Padloom was there to see it.
pub fn settled() -> Option<Sheet> {
    const NEWS: Duration = Duration::from_secs(3 * 60);
    with(|s| s.sheet().filter(|t| t.result.is_some() && s.posed.is_none() && s.fresh.is_some_and(|f| f.elapsed() < NEWS)))
}

/// A match by its rounds alone, whatever else is being played.
pub fn of(rounds: Vec<Past>) -> Option<Sheet> {
    let mut s = Store::default();
    for r in rounds {
        s.take(r, Some(Duration::ZERO));
    }
    s.sheet()
}

/// Another match has begun, and there is nothing of it yet.
pub fn another() {
    with(|s| {
        if s.id().is_some() {
            s.pass();
            s.turn += 1;
        }
    });
}

/// How the match stood so long ago.
pub fn stands(now: Now, ago: Duration) {
    if followed() {
        say(with(|s| {
            s.live(now, ago);
            s.news()
        }));
    }
}

fn say(news: Option<(About, String, String)>) {
    if let Some((about, title, says)) = news.filter(|_| wanted()) {
        crate::siege::notes::tell(about, title, says);
    }
}

/// The match being played as far as it is known: its id, your own profile's, and everybody's.
pub fn lobby() -> Option<(String, Option<String>, Vec<String>)> {
    // What was last heard of a match nobody follows any more isn't being played.
    const LONG: Duration = Duration::from_secs(20 * 60);
    with(|s| {
        let sheet = s.sheet().filter(|t| s.posed.is_none() && !t.over && s.fresh.is_some_and(|h| h.elapsed() < LONG))?;
        let all: Vec<&Row> = sheet.teams.iter().flat_map(|t| &t.rows).filter(|r| !r.id.is_empty() && !r.gone).collect();
        Some((sheet.id.clone(), all.iter().find(|r| r.you).map(|r| r.id.clone()), all.iter().map(|r| r.id.clone()).collect()))
    })
}

/// When the last match ended, if somebody played in it.
pub fn ended(id: &str) -> Option<Instant> {
    with(|s| s.ended.as_ref().filter(|e| e.1.iter().any(|p| p == id)).map(|e| e.0))
}

impl Store {
    fn id(&self) -> Option<&str> {
        self.now.as_ref().map(|n| n.id.as_str()).or_else(|| self.rounds.first().map(|r| r.id.as_str()))
    }

    /// Makes way for another match.
    fn pass(&mut self) {
        self.passed.extend(self.id().map(|id| (id.to_string(), Instant::now(), self.rounds.last().map(|r| r.number))));
        (self.rounds, self.now, self.heard) = (Vec::new(), None, None);
    }

    fn live(&mut self, now: Now, ago: Duration) {
        if now.id.is_empty() || self.passed.iter().any(|p| p.0 == now.id) {
            return;
        }
        self.heard = Instant::now().checked_sub(ago);
        self.fresh = self.fresh.max(self.heard);
        if self.now.as_ref() == Some(&now) {
            return;
        }
        if self.id().is_some_and(|id| id != now.id) {
            let heard = self.heard;
            self.pass();
            self.heard = heard;
        }
        self.now = Some(now);
        self.turn += 1;
    }

    /// What there is to say that wasn't said yet: that a match is followed, or that it is over.
    /// Nothing of matches that were played a while ago.
    fn news(&mut self) -> Option<(About, String, String)> {
        const LATELY: Duration = Duration::from_secs(5 * 60);
        let t = self.sheet().filter(|t| !t.id.is_empty() && self.fresh.is_some_and(|f| f.elapsed() < LATELY))?;
        let first = self.told.as_ref().is_none_or(|w| w.0 != t.id);
        if !first && self.told.as_ref().is_some_and(|w| w.1 || w.1 == t.over) {
            return None;
        }
        self.told = Some((t.id.clone(), t.over));
        let what = if t.game == Game::Rounds { &t.kind } else { t.called() };
        let place = [t.map.as_str(), crate::lang::tr(what)].iter().filter(|w| !w.is_empty()).copied().collect::<Vec<_>>().join(", ");
        if t.over {
            self.ended = Some((self.fresh.unwrap_or_else(Instant::now), t.teams.iter().flat_map(|t| &t.rows).map(|r| r.id.clone()).filter(|id| !id.is_empty()).collect()));
            // The card has said so already, and a good deal more.
            if t.result.is_some() && crate::tracker::card_wanted() {
                return None;
            }
            let [a, b] = [t.teams[0].score, t.teams[1].score];
            let title = if a > b { crate::tf!("Victory, {} to {}", a, b) } else if a < b { crate::tf!("Defeat, {} to {}", a, b) } else { crate::lang::tr("The match is over").to_string() };
            return Some((About::Done, title, place));
        }
        Some((About::Found, crate::lang::tr("Padloom follows your match").to_string(), place))
    }

    /// Takes a round in. Says whether it changed anything.
    fn take(&mut self, p: Past, ended: Option<Duration>) -> bool {
        // Where the match had begun before it was followed, only the replays can say which it is.
        if p.id.is_empty() {
            return false;
        }
        if let Some(n) = self.passed.iter().position(|m| m.0 == p.id) {
            // Its last round is still offered for some minutes. One more that ended after it had
            // made way is another thing: the player came back to it.
            let (_, passed, last) = &self.passed[n];
            let later = ended.and_then(|e| Instant::now().checked_sub(e)).is_some_and(|t| t > *passed);
            if !later || last.is_some_and(|l| p.number <= l) {
                return false;
            }
            self.passed.remove(n);
        }
        if self.id().is_some_and(|id| id != p.id) {
            // Another match's: a new one, or an old one the replays still have. It is new when it
            // ended after the last there was to hear of this one.
            let newer = ended.is_some_and(|e| self.now.is_none() || self.heard.is_none_or(|h| e < h.elapsed()));
            if !newer {
                return false;
            }
            self.pass();
        }
        self.fresh = self.fresh.max(ended.and_then(|e| Instant::now().checked_sub(e)));
        match self.rounds.binary_search_by_key(&p.number, |r| r.number) {
            Ok(n) => {
                let was = &self.rounds[n];
                if was == &p || !was.live && !p.live {
                    return false;
                }
                let both = if was.live == p.live { p } else if was.live { joined(p, was) } else { joined(was.clone(), &p) };
                if both == self.rounds[n] {
                    return false;
                }
                self.rounds[n] = both;
            }
            Err(n) => self.rounds.insert(n, p),
        }
        self.turn += 1;
        true
    }
}

/// A round known from both places. The replay has all of it, whenever Padloom began to look; the
/// other lists every hit, where the replay's have to be worked out.
fn joined(mut replay: Past, live: &Past) -> Past {
    for l in &mut replay.lines {
        if let Some(same) = live.lines.iter().find(|o| o.id == l.id) {
            (l.party, l.came) = (same.party.or(l.party), same.came.or(l.came));
            (l.dealt, l.taken, l.hits, l.heads, l.headshots, l.trades, l.duel) = (same.dealt, same.taken, same.hits, same.heads, same.headshots, same.trades, same.duel);
        }
    }
    // Who left in the middle of it isn't in the replay at all.
    let left = live.lines.iter().filter(|l| !l.id.is_empty() && !l.operator.is_empty() && !replay.lines.iter().any(|o| o.id == l.id));
    let left: Vec<Line> = left.cloned().collect();
    replay.lines.extend(left);
    // How it was won and how long it took is only in the log; who made a ban too.
    (replay.why, replay.long) = (live.why.or(replay.why), live.long.or(replay.long));
    for b in &mut replay.bans {
        b.by = b.by.or(live.bans.iter().find(|o| (o.attacker, &o.operator) == (b.attacker, &b.operator)).and_then(|o| o.by));
    }
    // A round cut short, as when a team gives up, is over before the replay has its winner.
    if let (None, Some(team)) = (replay.won, live.won) {
        replay.won = Some(team);
        if let Some(points) = replay.score.as_mut().and_then(|s| s.get_mut(team)) {
            *points += 1;
        }
    }
    replay
}

/// Who attacks in a round that has no word of it: sides change halfway, and in overtime with
/// every round. None when the rounds there were don't go that way.
fn sides(rounds: &[Past], [regular, _]: [u32; 2], number: u32) -> Option<usize> {
    let half = regular / 2;
    if regular % 2 != 0 || half < 2 {
        return None;
    }
    let first = rounds.iter().find_map(|r| (r.number < regular).then_some((r.attack? + (r.number / half) as usize) % 2))?;
    if rounds.iter().any(|r| r.number < regular && r.attack.is_some_and(|a| a != (first + (r.number / half) as usize) % 2)) {
        return None;
    }
    if number < regular {
        return Some((first + (number / half) as usize) % 2);
    }
    let before = rounds.iter().rfind(|r| r.number >= regular && r.number < number && r.attack.is_some())?;
    Some((before.attack? + (number - before.number) as usize) % 2)
}

/// The bans that hold in overtime: those of the half in which the same team attacked.
fn again(rounds: &[Past], regular: u32, attack: usize) -> Option<Vec<Ban>> {
    rounds.iter().rfind(|r| r.number < regular && r.attack == Some(attack) && !r.bans.is_empty()).map(|r| r.bans.clone())
}

impl Store {
    /// Puts together what the board shows, but for what is looked up elsewhere.
    fn sheet(&self) -> Option<Sheet> {
        let (now, last) = (self.now.as_ref(), self.rounds.last());
        let id = self.id()?.to_string();
        // Once the replay has a round the live side never told of, the live side has stopped.
        let now = now.filter(|n| n.stage == Stage::Over || last.is_none_or(|l| l.number <= n.round));
        let pick = |live: fn(&Now) -> &String, past: fn(&Past) -> &String| now.map(live).filter(|t| !t.is_empty()).or(last.map(past)).cloned().unwrap_or_default();
        let limits = last.map(|l| l.rounds).filter(|r| r[0] > 0).or(now.map(|n| n.rounds)).unwrap_or_default();
        let regular = limits[0];
        let game = now.map(|n| n.game).unwrap_or_default();
        let team = now
            .and_then(|n| n.seats.iter().find(|s| s.you).map(|s| s.team))
            .or_else(|| self.rounds.iter().rev().find_map(|r| r.lines.iter().find(|l| l.you).map(|l| l.team)))?;

        // The rounds: who attacked and who won, from wherever it is known.
        let done = last.is_some_and(|l| l.end.is_some() || l.score.is_some_and(|s| crate::replay::over(s, limits)));
        let over = now.map_or(done, |n| n.stage == Stage::Over || done);
        let next = last.map_or(0, |l| l.number + 1);
        let current = now.map_or(if over { next.saturating_sub(1) } else { next }, |n| n.round);
        // Overtime is always there to be seen, whether or not it comes to it.
        let many = if game == Game::Rounds { (limits[0] + limits[1]).max(current + 1) } else { 0 };
        let of = |n: u32| self.rounds.iter().find(|r| r.number == n);
        let plan = |n: u32| now.and_then(|w| w.plan.get(n as usize));
        let attack_in = |n: u32| of(n).and_then(|r| r.attack).or(plan(n).and_then(|p| p.0)).or_else(|| sides(&self.rounds, limits, n));
        let won_in = |n: u32| of(n).and_then(|r| r.won).or(plan(n).and_then(|p| p.1));
        let slots: Vec<Slot> = (0..many)
            .map(|n| Slot { attack: attack_in(n).map(|t| t == team), won: won_in(n).map(|t| t == team), why: of(n).and_then(|r| r.why), long: of(n).and_then(|r| r.long), site: of(n).map(|r| r.site.clone()).unwrap_or_default(), now: !over && n == current })
            .collect();
        // The score as the last replay had it, with the rounds won since.
        let known = self.rounds.iter().rfind(|r| r.score.is_some());
        let mut points = known.and_then(|r| r.score).unwrap_or_default();
        for n in known.map_or(0, |r| r.number + 1)..many {
            if let Some(t) = won_in(n).filter(|t| *t < 2) {
                points[t] += 1;
            }
        }

        // Without rounds it is the kills of a team that count, also of those who are gone again.
        if let Some(n) = now.filter(|_| game == Game::Teams) {
            points = [0, 1].map(|t| n.seats.iter().filter(|s| s.team == t).map(|s| s.sums[1]).sum());
        }

        let by_rounds = [points[team.min(1)], points[1 - team.min(1)]];
        let result = match last.and_then(|l| l.end) {
            Some(End::Won(t)) => Some(if t == team { Outcome::Win } else { Outcome::Loss }),
            _ if crate::replay::over(points, limits) => Some(by_score(by_rounds)),
            Some(End::Level) => Some(Outcome::Over),
            None => None,
        };

        // The bans: said outright, or those of the last round and what follows from it.
        let attacking = attack_in(current);
        let split = |bans: &[Ban]| [true, false].map(|side| bans.iter().filter(|b| b.attacker == side).map(|b| Out::Banned(b.operator.clone(), b.by.map(|t| t == team))).collect::<Vec<_>>());
        let mut same_side = false;
        let extra = regular > 0 && current >= regular;
        let any = self.rounds.iter().any(|r| !r.bans.is_empty()) || now.is_some_and(|n| !n.bans.is_empty());
        let bans = any.then(|| match (of(current), now) {
            // The round is over, and has them all. In overtime only its replay does.
            (Some(r), _) if !(r.live && extra) && !r.bans.is_empty() => split(&r.bans),
            _ if extra => match attacking.and_then(|a| again(&self.rounds, regular, a)) {
                Some(b) => split(&b),
                None => {
                    same_side = true;
                    Default::default()
                }
            },
            (_, Some(n)) => [true, false].map(|side| {
                let mut places: Vec<&Place> = n.bans.iter().filter(|b| b.attacker == side).collect();
                places.sort_by_key(|b| b.place);
                places.into_iter().map(|b| b.operator.clone().map_or(Out::Voting, |o| Out::Banned(o, b.by.map(|t| t == team)))).collect()
            }),
            _ => {
                let half = (regular / 2).max(1);
                let kept = last.filter(|l| l.number / half == current / half).map(|l| split(&l.bans)).unwrap_or_default();
                kept.map(|mut side| {
                    if side.len() < half as usize {
                        side.push(Out::Unknown);
                    }
                    side
                })
            }
        });

        let mut teams = [team, 1 - team.min(1)].map(|t| Team { score: points[t.min(1)], ..Default::default() });
        for (side, t) in teams.iter_mut().zip([team, 1 - team.min(1)]) {
            side.rows = match game {
                Game::Alone if t == team => Vec::new(),
                Game::Alone => self.rows(now, None, current),
                _ => self.rows(now, Some(t), current),
            };
            // With the match everybody goes: only who missed its last round had left it, or who went
            // in the middle of that.
            if over {
                let quit = |r: &Row| now.is_some_and(|n| n.seats.iter().any(|s| s.quit && s.is(r)));
                side.rows.iter_mut().for_each(|r| (r.dead, r.gone) = (false, r.gone && (quit(r) || last.is_some_and(|l| l.lines.iter().all(|o| o.id != r.id)))));
            }
            if game == Game::Alone {
                side.rows.sort_by_key(standing);
                // The numbers of the pings are for a team, which nobody is in.
                side.rows.iter_mut().zip(1..).for_each(|(r, n)| (r.place, r.mark) = (if r.gone { 0 } else { n }, 0));
            }
        }
        Some(Sheet {
            id,
            map: pick(|n| &n.map, |p| &p.map),
            kind: pick(|n| &n.kind, |p| &p.kind),
            mode: pick(|n| &n.mode, |p| &p.mode),
            game,
            teams,
            slots,
            regular: regular as usize,
            rounds: limits,
            half: if sides(&self.rounds, limits, 0).is_some() || now.is_some_and(|n| even(n, regular)) { (regular / 2) as usize } else { 0 },
            attack: attacking.map(|t| t == team).filter(|_| !over),
            bans,
            same_side,
            live: now.is_some() && !over,
            over,
            result,
            stage: now.map(|n| n.stage).filter(|_| !over),
            round: match now {
                _ if game != Game::Rounds => 0,
                Some(_) if !over => current + 1,
                _ => next.max(1),
            },
        })
    }

    /// A team's rows, the highest score first, or those of everybody.
    fn rows(&self, now: Option<&Now>, team: Option<usize>, current: u32) -> Vec<Row> {
        let on = |t: usize| team.is_none_or(|team| t == team);
        let mut rows: Vec<Row> = match now {
            Some(n) => seated(n.seats.iter().filter(|s| on(s.team)).collect(), if team.is_some() { 5 } else { LOBBY })
                .into_iter()
                .map(|s| Row { id: s.id.clone(), name: s.name.clone(), hidden: s.hidden, party: s.party, came: s.came, you: s.you, operator: s.operator.clone(), dead: s.dead, gone: s.gone, mark: s.mark, ping: s.ping, sums: s.sums, ..Default::default() })
                .collect(),
            None => {
                let row = |l: &Line| Row { id: l.id.clone(), name: l.name.clone(), hidden: l.hidden, party: l.party, came: l.came, you: l.you, operator: l.operator.clone(), sums: l.sums, ..Default::default() };
                let last = self.rounds.last().map_or(&[][..], |r| &r.lines);
                let mut rows: Vec<Row> = last.iter().filter(|l| on(l.team)).map(row).collect();
                // Who isn't in the last round any more has left, unless somebody took their place, or
                // they were back before it was over: then they have only to pick somebody.
                let back = |l: &Line| self.rounds.last().is_some_and(|r| r.back.contains(&l.id));
                for l in self.rounds.iter().rev().skip(1).flat_map(|r| &r.lines).filter(|l| on(l.team)) {
                    if rows.len() < 5 && !last.iter().any(|o| same(l, o)) && !rows.iter().any(|r| (&r.id, &r.name) == (&l.id, &l.name) || !l.id.is_empty() && r.id == l.id) {
                        rows.push(if back(l) { Row { operator: String::new(), ..row(l) } } else { Row { gone: true, ..row(l) } });
                    }
                }
                rows
            }
        };
        for row in &mut rows {
            // Somebody without a profile to go by is told by their name.
            let same = |l: &&Line| if row.id.is_empty() { l.id.is_empty() && !row.name.is_empty() && l.name == row.name } else { l.id == row.id };
            for (r, l) in self.rounds.iter().filter_map(|r| Some((r, r.lines.iter().find(same)?))) {
                row.rounds += 1;
                row.each.push(Each { number: r.number, kills: l.kills, dealt: l.dealt, died: l.died, duel: l.duel });
                play(&mut row.played, &l.operator, r.attack.map(|a| a == l.team), false);
                row.taken += l.taken;
                row.hits += l.hits;
                row.heads += l.heads;
                row.headshots += l.headshots;
                row.trades += l.trades;
                (0..4).for_each(|k| row.duel[k] += l.duel[k]);
                row.kills += l.kills;
                row.assists += l.assists;
                row.dealt += l.dealt;
                row.lived += !l.died as u32;
                row.opened += l.opened as u32;
                row.fell += l.fell as u32;
                row.clutches += l.clutch as u32;
                row.reversed = l.reversed.map_or(row.reversed, |r| if r[1] { Reversed::On } else { Reversed::Off });
            }
        }
        // Without rounds there is only which operators they had.
        for s in now.iter().filter(|n| n.game != Game::Rounds).flat_map(|n| &n.seats) {
            if let Some(row) = rows.iter_mut().find(|r| s.is(r)) {
                row.played = s.had.iter().map(|o| Played { operator: o.clone(), attack: None, rounds: 0, now: *o == s.operator && !s.gone }).collect();
            }
        }
        // The round being played counts for whoever's operator the game has shown.
        if let Some(n) = now.filter(|n| n.game == Game::Rounds && n.stage == Stage::Playing && self.rounds.iter().all(|r| r.number != current)) {
            let attack = n.plan.get(current as usize).and_then(|p| p.0);
            for s in n.seats.iter().filter(|s| !s.gone || s.part == Some(current)) {
                if let Some(row) = rows.iter_mut().find(|r| s.is(r)) {
                    play(&mut row.played, &s.operator, attack.map(|a| a == s.team), !s.gone);
                }
            }
        }
        rows.sort_by_key(|r| (r.gone, std::cmp::Reverse(r.sums[0])));
        rows
    }
}

impl Seat {
    /// Whether a row is theirs.
    fn is(&self, r: &Row) -> bool {
        (&self.id, &self.name) == (&r.id, &r.name)
    }
}

/// Those there is room for: someone who left for good has made way for someone else. As the match
/// ends everybody goes, so those who went while it was played are the first to make way.
fn seated(mut seats: Vec<&Seat>, room: usize) -> Vec<&Seat> {
    while seats.len() > room {
        let Some(n) = seats.iter().position(|s| s.gone && s.quit).or_else(|| seats.iter().position(|s| s.gone)) else { break };
        seats.remove(n);
    }
    seats
}

/// What the players of a free for all are put in order by: the most kills first, and where those
/// are the same who died less, then who helped more, then the score. Who has left comes last.
fn standing(r: &Row) -> (bool, std::cmp::Reverse<u32>, u32, std::cmp::Reverse<[u32; 2]>) {
    let [score, kills, deaths, assists] = r.sums;
    (r.gone, std::cmp::Reverse(kills), deaths, std::cmp::Reverse([assists, score]))
}

/// Whether two rounds' lines are of the same person: somebody without a profile to go by is told
/// by their name.
fn same(a: &Line, b: &Line) -> bool {
    if a.id.is_empty() { b.id.is_empty() && !a.name.is_empty() && a.name == b.name } else { a.id == b.id }
}

/// Counts a round with an operator. One nobody saw counts for nothing.
fn play(all: &mut Vec<Played>, operator: &str, attack: Option<bool>, now: bool) {
    if operator.is_empty() {
        return;
    }
    let n = all.iter().position(|p| p.operator.eq_ignore_ascii_case(operator) && p.attack == attack).unwrap_or_else(|| {
        all.push(Played { operator: operator.to_string(), attack, ..Default::default() });
        all.len() - 1
    });
    if now { all[n].now = true } else { all[n].rounds += 1 }
}

/// Dev aid: see `--siege-rounds`.
pub fn list(folder: &std::path::Path) {
    let mut all = crate::hitlog::rounds(folder);
    if all.is_empty() {
        all = crate::replay::rounds_of(folder);
    }
    if all.is_empty() {
        all = std::fs::read_dir(folder).into_iter().flatten().flatten().flat_map(|d| crate::replay::rounds_of(&d.path())).collect();
    }
    for p in all {
        let bans = |side: bool| p.bans.iter().filter(|b| b.attacker == side).map(|b| b.operator.replace(' ', "_")).collect::<Vec<_>>().join("+");
        println!("round {} {} won {:?} attack {:?} bans {}|{} rounds {:?} back {}", p.id, p.number, p.won, p.attack, bans(true), bans(false), p.rounds, p.back.join("+"));
        for l in &p.lines {
            println!("line {} {} {} {} {:?} {} {} {} {} {} {} {:?}", p.id, p.number, l.id, l.operator.replace(' ', "_"), l.sums, l.kills, l.dealt, l.died, l.opened, l.fell, l.clutch, l.reversed);
        }
    }
}

/// Dev aid: the board as it stood after a round, drawn to a picture. The folder is one of replays
/// (a match's own) or of the logs `hitlog` reads. The round is one of the match, from 1, or for a
/// log "MATCH:ROUND" with the start of the match's id; "MATCH:ROUND+" is the round after it, being
/// played. With PADLOOM_BOARD_BARE nothing is read of the player's own notes and matches, and with
/// "w" among the words of `look` everybody is looked up first, which counts as a look-up. PADLOOM_NOTE_SHOW shows it for real as well.
pub fn try_out(folder: &std::path::Path, round: &str, look: &str, high: f32, to: &std::path::Path) -> String {
    ON.store(true, Ordering::Relaxed);
    let (id, number) = round.split_once(':').unwrap_or(("", round));
    let (number, playing) = (number.trim_end_matches('+').parse::<u32>().unwrap_or(1), number.ends_with('+'));
    if id.is_empty() {
        for p in crate::replay::rounds_of(folder).into_iter().filter(|p| p.number < number) {
            with(|s| s.take(p, None));
        }
    } else {
        for (now, ended) in crate::hitlog::stages(folder, id, number, playing) {
            with(|s| {
                s.live(now, Duration::ZERO);
                ended.into_iter().for_each(|p| {
                    s.take(p, None);
                });
            });
        }
    }
    if look.split([',', ' ']).any(|word| word == "w") {
        if let Some(s) = with(|s| s.sheet()) {
            known::look_up(&s, None);
        }
        std::thread::sleep(Duration::from_secs(6));
    }
    if std::env::var_os("PADLOOM_BOARD_PRINT").is_some() {
        if let Some(s) = with(|s| s.sheet()) {
            println!("{} {} {} {:?} round {} live {} over {} attack {:?}\nbans {:?}", s.map, s.kind, s.mode, s.teams.each_ref().map(|t| t.score), s.round, s.live, s.over, s.attack, s.bans);
            println!("{}", s.slots.iter().map(|s| format!("{}{}", s.attack.map_or('?', |a| if a { 'A' } else { 'D' }), s.won.map_or('.', |w| if w { 'W' } else { 'L' }))).collect::<Vec<_>>().join(" "));
            for r in s.teams.iter().flat_map(|t| &t.rows) {
                let each = |v: u32| r.per_round(v).unwrap_or(0.0);
                println!("{:?} {}/{} {:.2} {:.0} {:.0}% {} ping {:?} mark {} dead {} {}", r.sums, r.opened, r.fell, each(r.kills), each(r.dealt), each(r.lived) * 100.0, r.clutches, r.ping, r.mark, r.dead, r.operator);
            }
        }
    }
    let said = state::save(look, high, to);
    if std::env::var_os("PADLOOM_NOTE_SHOW").is_some() {
        window::hold(Duration::from_secs(4));
    }
    said
}

/// Whether the sides change once, halfway through a match being followed.
fn even(n: &Now, regular: u32) -> bool {
    let half = (regular / 2) as usize;
    regular % 2 == 0 && half > 1 && n.plan.len() >= 2 * half && (0..2 * half).all(|k| n.plan[k].0.is_some() && (n.plan[k].0 == n.plan[0].0) == (k < half))
}

#[cfg(test)]
mod tests;
