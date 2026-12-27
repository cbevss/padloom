//! What is known of a round's damage, and what follows from it. Nothing here is guessed: what
//! the game didn't tell is `None`, which is not the same as nothing.

pub use crate::siege::body::Zone;
use crate::siege::body::{Landed, Marks};
use crate::siege::cfg;

/// Anybody in the round.
#[derive(Clone, PartialEq, Debug, Default)]
pub struct Someone {
    /// Their profile, by which they are the same player elsewhere.
    pub id: String,
    /// As the game showed it; empty when it kept the name to itself.
    pub name: String,
    /// The operator they were, as the game writes it: "ORYX".
    pub operator: String,
    pub you: bool,
    pub mate: bool,
    /// The guns they carried, each with what was on it.
    pub guns: Vec<(String, String)>,
    /// The health they had when the round was over; nothing for the dead.
    pub left: Option<u32>,
}

/// What kind of thing did the damage.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum How {
    /// The replay doesn't tell.
    #[default]
    Unknown,
    Shot,
    Melee,
    Blast,
    Fire,
    Gas,
    Trap,
    Fall,
    Gadget,
}

/// One hit. Who is a place in the round's list of players.
#[derive(Clone, PartialEq, Debug, Default)]
pub struct Hit {
    pub by: Option<usize>,
    pub of: usize,
    /// The health it cost, and what was left after.
    pub lost: u32,
    pub left: u32,
    /// When, in thousandths of a second from some moment in the round.
    pub when: i64,
    /// What the round's clock had left, in the same.
    pub clock: Option<i64>,
    pub zone: Option<Zone>,
    /// The gun or gadget; may be empty.
    pub with: String,
    pub how: How,
    /// Whoever was hit lay on the ground already.
    pub lying: bool,
    /// The health of the one whose hit it was, at that moment.
    pub theirs: Option<u32>,
    /// How far, and how much higher the one who was hit stood, in metres.
    pub far: Option<f32>,
    pub higher: Option<f32>,
    /// The rooms and their floors: whose hit it was, and who was hit.
    pub rooms: [String; 2],
    pub floors: [String; 2],
}

impl Hit {
    /// The health there was before it.
    pub fn before(&self) -> u32 {
        self.lost + self.left
    }

    /// Something other than a gun or a knife.
    pub fn gadget(&self) -> bool {
        !matches!(self.how, How::Unknown | How::Shot | How::Melee)
    }

    /// Nobody's doing: a fall, or fire nobody set.
    pub fn nobodys(&self) -> bool {
        self.by.is_none() || self.how == How::Fall
    }
}

#[derive(Clone, PartialEq, Debug, Default)]
pub struct Kill {
    pub by: Option<usize>,
    pub of: usize,
    pub headshot: bool,
    pub when: i64,
    pub clock: Option<i64>,
    /// Who was given an assist for it, where that is known.
    pub assists: Vec<usize>,
}

/// Something that happened at a moment, and who did it.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct Did {
    pub by: Option<usize>,
    /// Whom it happened to, where it did to somebody.
    pub of: Option<usize>,
    pub when: i64,
    pub clock: Option<i64>,
}

/// What a round was won by.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Why {
    Kills,
    /// The defuser went off, or was disabled.
    Goal,
    Time,
}

#[derive(Clone, PartialEq, Debug, Default)]
pub struct Report {
    /// The match, by the game's own id, and which of its rounds, from 0.
    pub id: String,
    pub number: u32,
    pub players: Vec<Someone>,
    /// In the order they were made.
    pub hits: Vec<Hit>,
    pub kills: Vec<Kill>,
    /// Whether the hits were listed as they were made, rather than worked out.
    pub exact: bool,
    pub map: String,
    /// How long the action lasted.
    pub long: Option<i64>,
    /// Whether your team attacked, whether it won, and by what the round was won.
    pub attack: Option<bool>,
    pub won: Option<bool>,
    pub why: Option<Why>,
    pub planted: Option<Did>,
    pub disabled: Option<Did>,
    /// Who was knocked down, and who got up again.
    pub downs: Vec<Did>,
    pub ups: Vec<Did>,
}

/// What one of the two in a fight did to the other.
#[derive(Clone, PartialEq, Debug, Default)]
pub struct Side {
    pub lost: u32,
    pub killed: bool,
    pub headshot: bool,
    /// They were knocked down by it.
    pub downed: bool,
    /// Given an assist for the other's death.
    pub assist: bool,
    /// The hits, by their place in the round's list.
    pub hits: Vec<usize>,
    /// What did the most of it.
    pub with: String,
}

/// Which fight: whose view it is, the other one, and which of the two's fights.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Key {
    pub a: usize,
    pub b: usize,
    pub n: usize,
}

/// Two players going at each other, as one of them saw it.
#[derive(Clone, PartialEq, Debug, Default)]
pub struct Fight {
    pub a: usize,
    pub b: usize,
    pub n: usize,
    /// How many fights the two had this round.
    pub of: usize,
    pub out: Side,
    pub into: Side,
    /// Whether the other one was dead when the round was over, whoever did it.
    pub died: bool,
    pub from: i64,
    pub to: i64,
    pub clock: Option<i64>,
}

impl Fight {
    pub fn key(&self) -> Key {
        Key { a: self.a, b: self.b, n: self.n }
    }

    /// Every hit of it, whoever made it, in order.
    pub fn hits<'a>(&self, r: &'a Report) -> Vec<&'a Hit> {
        let mut all: Vec<&Hit> = self.out.hits.iter().chain(&self.into.hits).map(|&n| &r.hits[n]).collect();
        all.sort_by_key(|h| h.when);
        all
    }

    /// How long until the one hit first hit back.
    pub fn reply(&self, r: &Report) -> Option<i64> {
        let hits = self.hits(r);
        let first = hits.first()?;
        hits.iter().find(|h| h.by != first.by).map(|h| h.when - first.when)
    }
}

/// One player's round in figures.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Tally {
    /// Damage to the other side, and taken from anybody and anything.
    pub dealt: u32,
    pub taken: u32,
    pub hits: u32,
    pub hits_taken: u32,
    /// Hits to the head, of those whose place on the body is known.
    pub heads: u32,
    pub kills: u32,
    pub died: bool,
    pub assists: u32,
    pub friendly: u32,
}

/// A death that was paid back: whose, by whom, on whom, and how soon.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Trade {
    pub fell: usize,
    pub by: usize,
    pub on: usize,
    pub after: i64,
}

/// One change of somebody's health. Between two hits it can have gone up; when isn't known,
/// only that it was before the later one.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Step {
    pub when: i64,
    pub from: u32,
    pub to: u32,
    /// The hit, or nothing for health that came back.
    pub hit: Option<usize>,
}

/// Contact that broke off for so long is another fight.
const APART: i64 = 20_000;
/// A death paid back within this counts as traded.
const TRADED: i64 = 10_000;

fn between(r: &Report, a: usize, b: usize) -> Vec<Fight> {
    let pair = |by: Option<usize>, of: usize| (by == Some(a) && of == b) || (by == Some(b) && of == a);
    let hits = r.hits.iter().enumerate().filter(|(_, h)| pair(h.by, h.of)).map(|(n, h)| (h.when, Some(n), None));
    let kills = r.kills.iter().enumerate().filter(|(_, k)| pair(k.by, k.of)).map(|(n, k)| (k.when, None, Some(n)));
    let mut met: Vec<(i64, Option<usize>, Option<usize>)> = hits.chain(kills).collect();
    // Of a hit and the death it caused, the hit is first.
    met.sort_by_key(|m| (m.0, m.2.is_some()));
    let mut parts: Vec<Vec<(i64, Option<usize>, Option<usize>)>> = Vec::new();
    for m in met {
        match parts.last_mut() {
            // Somebody dead is in no other fight: what comes late still belongs to the last.
            Some(p) if m.0 - p.last().map_or(0, |l| l.0) <= APART || p.iter().any(|l| l.2.is_some()) => p.push(m),
            _ => parts.push(vec![m]),
        }
    }
    let all = parts.len();
    parts
        .into_iter()
        .enumerate()
        .map(|(n, p)| {
            let side = |by: usize, of: usize| {
                let hits: Vec<usize> = p.iter().filter_map(|m| m.1).filter(|&h| r.hits[h].by == Some(by) && r.hits[h].of == of).collect();
                let kill = p.iter().filter_map(|m| m.2).map(|k| &r.kills[k]).rfind(|k| k.by == Some(by) && k.of == of);
                r.side_of(by, of, hits, kill)
            };
            let (from, to) = (p.first().map_or(0, |m| m.0), p.last().map_or(0, |m| m.0));
            let clock = p.first().and_then(|m| m.1.map(|h| r.hits[h].clock).or(m.2.map(|k| r.kills[k].clock))).flatten();
            Fight { a, b, n, of: all, out: side(a, b), into: side(b, a), died: r.dead(b), from, to, clock }
        })
        .collect()
}

impl Report {
    pub fn me(&self) -> Option<usize> {
        self.players.iter().position(|p| p.you)
    }

    fn dead(&self, who: usize) -> bool {
        self.kills.iter().any(|k| k.of == who)
    }

    pub fn foes(&self, a: usize, b: usize) -> bool {
        self.players[a].mate != self.players[b].mate
    }

    fn side_of(&self, by: usize, of: usize, hits: Vec<usize>, kill: Option<&Kill>) -> Side {
        let mut with: Vec<(&str, u32)> = Vec::new();
        for h in hits.iter().map(|&n| &self.hits[n]).filter(|h| !h.with.is_empty()) {
            match with.iter_mut().find(|w| w.0 == h.with) {
                Some(w) => w.1 += h.lost,
                None => with.push((&h.with, h.lost)),
            }
        }
        // Of two that did as much, the one used first.
        let with = with.iter().rev().max_by_key(|w| w.1).map_or(String::new(), |w| w.0.to_string());
        let lost: u32 = hits.iter().map(|&n| self.hits[n].lost).sum();
        let last = hits.last().map(|&n| self.hits[n].when);
        let first = hits.first().map(|&n| self.hits[n].when);
        let downed = self.downs.iter().any(|d| d.of == Some(of) && d.by == Some(by) && first.is_some_and(|f| d.when >= f - 200) && last.is_some_and(|l| d.when <= l + 1000));
        // By the game's own count where there is one; else whoever hurt somebody others killed.
        let other = self.kills.iter().find(|k| k.of == of && k.by != Some(by) && k.by != Some(of));
        let assist = other.is_some_and(|k| if k.assists.is_empty() { lost > 0 && self.foes(by, of) && !self.exact } else { k.assists.contains(&by) });
        Side { lost, killed: kill.is_some(), headshot: kill.is_some_and(|k| k.headshot), downed, assist, with, hits }
    }

    /// Everything one player did to another over the round.
    pub fn side(&self, by: usize, of: usize) -> Side {
        let hits: Vec<usize> = (0..self.hits.len()).filter(|&n| self.hits[n].by == Some(by) && self.hits[n].of == of).collect();
        self.side_of(by, of, hits, self.kills.iter().rfind(|k| k.by == Some(by) && k.of == of))
    }

    /// The fights two players had, as the first of them saw them.
    pub fn between(&self, a: usize, b: usize) -> Vec<Fight> {
        if a == b || a.max(b) >= self.players.len() { Vec::new() } else { between(self, a, b) }
    }

    pub fn fight(&self, k: Key) -> Option<Fight> {
        self.between(k.a, k.b).into_iter().nth(k.n)
    }

    /// Everybody's fights of a player, in the order they began.
    pub fn fights_of(&self, who: usize) -> Vec<Fight> {
        let mut all: Vec<Fight> = (0..self.players.len()).flat_map(|o| self.between(who, o)).collect();
        all.sort_by_key(|f| f.from);
        all
    }

    /// Your fights, in the order they began.
    pub fn fights(&self) -> Vec<Fight> {
        self.me().map_or_else(Vec::new, |me| self.fights_of(me))
    }

    /// Those who died with your help but without a scratch from you: an assist and nothing else.
    pub fn helped(&self) -> Vec<Fight> {
        let Some(me) = self.me() else { return Vec::new() };
        let help = self.kills.iter().filter(|k| k.assists.contains(&me) && k.of != me && self.between(me, k.of).is_empty());
        help.map(|k| Fight { a: me, b: k.of, of: 0, out: Side { assist: true, ..Default::default() }, died: true, from: k.when, to: k.when, clock: k.clock, ..Default::default() }).collect()
    }

    /// Every fight of the round once: yours as you saw them, the others from your team's side,
    /// and among one team from the side of whoever began it.
    pub fn everybodys(&self) -> Vec<Fight> {
        let me = self.me();
        let mut all = Vec::new();
        for a in 0..self.players.len() {
            for b in a + 1..self.players.len() {
                let turned = Some(b) == me || (Some(a) != me && self.players[b].mate && !self.players[a].mate);
                let (x, y) = if turned { (b, a) } else { (a, b) };
                let same = !self.foes(a, b) && Some(x) != me;
                let first = self.hits.iter().find(|h| (h.by, h.of) == (Some(a), b) || (h.by, h.of) == (Some(b), a));
                let (x, y) = if same && first.is_some_and(|h| h.by == Some(y)) { (y, x) } else { (x, y) };
                all.extend(self.between(x, y));
            }
        }
        all.sort_by_key(|f: &Fight| f.from);
        all
    }

    /// How much of the damage you did went into somebody you killed, in percent.
    pub fn converted(&self) -> Option<u32> {
        let me = self.me()?;
        let foes: Vec<Side> = (0..self.players.len()).filter(|&o| o != me && self.foes(me, o)).map(|o| self.side(me, o)).collect();
        let all: u32 = foes.iter().map(|s| s.lost).sum();
        let killed: u32 = foes.iter().filter(|s| s.killed).map(|s| s.lost).sum();
        (all > 0).then(|| (killed as f32 * 100.0 / all as f32).round() as u32)
    }

    pub fn tally(&self, who: usize) -> Tally {
        let mine = |h: &&Hit| h.by == Some(who) && h.of != who;
        let foe = |h: &&Hit| self.foes(who, h.of);
        let dealt = || self.hits.iter().filter(mine).filter(foe);
        let taken = || self.hits.iter().filter(|h| h.of == who);
        Tally {
            dealt: dealt().map(|h| h.lost).sum(),
            taken: taken().map(|h| h.lost).sum(),
            hits: dealt().count() as u32,
            hits_taken: taken().filter(|h| h.by.is_some_and(|by| by != who)).count() as u32,
            heads: dealt().filter(|h| h.zone == Some(Zone::Head)).count() as u32,
            kills: self.kills.iter().filter(|k| k.by == Some(who) && self.foes(who, k.of)).count() as u32,
            died: self.dead(who),
            assists: self.kills.iter().filter(|k| if k.assists.is_empty() { !self.exact && k.by != Some(who) && self.foes(who, k.of) && self.hits.iter().any(|h| h.by == Some(who) && h.of == k.of) } else { k.assists.contains(&who) }).count() as u32,
            friendly: self.hits.iter().filter(mine).filter(|h| !self.foes(who, h.of)).map(|h| h.lost).sum(),
        }
    }

    /// Health you lost that no other player's hit accounts for: gadgets, fire, falls.
    pub fn other(&self) -> u32 {
        let me = self.me();
        self.hits.iter().filter(|h| Some(h.of) == me && (h.by.is_none() || h.by == me)).map(|h| h.lost).sum()
    }

    /// Where hits landed, and where the last one did, if it was the end.
    pub fn marks(&self, side: &Side) -> Marks {
        let mut m = Marks::default();
        for h in side.hits.iter().map(|&n| &self.hits[n]) {
            if let Some(z) = h.zone {
                let p = &mut m.parts[z as usize];
                *p = Landed { hits: p.hits + 1, lost: p.lost + h.lost };
            }
        }
        m.fatal = side.killed.then(|| side.hits.iter().rev().map(|&n| &self.hits[n]).find(|h| h.left == 0).and_then(|h| h.zone)).flatten();
        m
    }

    /// Whether anybody's hits come with their place on the body.
    pub fn zones(&self) -> bool {
        self.hits.iter().any(|h| h.zone.is_some())
    }

    /// Somebody's health through the round. Of somebody nothing hit, only what the game said
    /// they had at the end is known.
    pub fn life(&self, who: usize) -> (Option<u32>, Vec<Step>) {
        let mut steps: Vec<Step> = Vec::new();
        let mut start = None;
        for (n, h) in self.hits.iter().enumerate().filter(|(_, h)| h.of == who) {
            match steps.last() {
                None => start = Some(h.before()),
                Some(last) if h.before() > last.to => steps.push(Step { when: h.when, from: last.to, to: h.before(), hit: None }),
                _ => {}
            }
            steps.push(Step { when: h.when, from: h.before(), to: h.left, hit: Some(n) });
        }
        if steps.is_empty() {
            start = self.players[who].left.filter(|_| !self.dead(who));
        }
        (start, steps)
    }

    /// The health somebody had at the end of a fight.
    pub fn left(&self, who: usize, when: i64) -> Option<u32> {
        if self.kills.iter().any(|k| k.of == who && k.when <= when) {
            return Some(0);
        }
        let (start, steps) = self.life(who);
        steps.iter().rev().find(|s| s.when <= when).map(|s| s.to).or(start)
    }

    /// The deaths that were paid back, in the order they were.
    pub fn trades(&self) -> Vec<Trade> {
        let mut all = Vec::new();
        for (n, k) in self.kills.iter().enumerate() {
            let Some(killer) = k.by.filter(|&by| self.foes(by, k.of)) else { continue };
            let back = self.kills[n + 1..].iter().find(|b| b.of == killer && b.when - k.when <= TRADED);
            if let Some((by, b)) = back.and_then(|b| Some((b.by?, b))).filter(|(by, _)| !self.foes(*by, k.of)) {
                all.push(Trade { fell: k.of, by, on: killer, after: b.when - k.when });
            }
        }
        all
    }

    /// Who won the round from being the last one of their team, and against how many.
    pub fn clutch(&self) -> Option<(usize, usize)> {
        let won = self.won?;
        let mut up: Vec<usize> = (0..self.players.len()).collect();
        let mut alone = None;
        for k in std::iter::once(None).chain(self.kills.iter().map(Some)) {
            up.retain(|&p| Some(p) != k.map(|k| k.of));
            let [ours, theirs] = [won, !won].map(|side| up.iter().copied().filter(|&p| self.players[p].mate == side).collect::<Vec<_>>());
            if alone.is_none() && ours.len() == 1 && !theirs.is_empty() {
                alone = Some((ours[0], theirs.len()));
            }
        }
        // They needn't have lived: a plant can win it for them.
        alone
    }

    /// The round without the kinds of damage that aren't to be shown.
    pub fn seen(&self, c: &cfg::Report) -> Report {
        let mut r = self.clone();
        r.hits.retain(|h| {
            let own = h.by == Some(h.of);
            let mates = h.by.is_some_and(|by| !own && !self.foes(by, h.of));
            let gadget = matches!(h.how, How::Fire | How::Gas | How::Trap | How::Gadget) && !h.nobodys();
            (c.friendly || !mates) && (c.own || !own) && (c.gadgets || !gadget) && (c.blasts || h.how != How::Blast) && (c.surroundings || !h.nobodys())
        });
        if !c.downs {
            (r.downs, r.ups) = Default::default();
        }
        r
    }
}

/// How the round went, one thing at a time.
#[derive(Clone, PartialEq, Debug)]
pub enum What {
    Kill { by: Option<usize>, of: usize, with: String, headshot: bool, how: How },
    Hits { by: Option<usize>, of: usize, with: String, how: How, lost: u32, times: usize },
    Down { by: Option<usize>, of: usize },
    Up { by: Option<usize>, of: usize },
    Plant { by: Option<usize> },
    Disable { by: Option<usize> },
}

#[derive(Clone, PartialEq, Debug)]
pub struct Moment {
    pub when: i64,
    pub clock: Option<i64>,
    pub what: What,
}

/// Hits this close together are one go at somebody.
const BURST: i64 = 2500;

/// Everybody's hits, kills and the rest, as they came.
pub fn moments(r: &Report) -> Vec<Moment> {
    let mut all: Vec<(i64, Moment)> = Vec::new();
    for h in &r.hits {
        let same = all.iter_mut().rev().find(|(last, m)| h.when - *last <= BURST && matches!(&m.what, What::Hits { by, of, with, .. } if (*by, *of) == (h.by, h.of) && *with == h.with));
        match same {
            Some((last, Moment { what: What::Hits { lost, times, .. }, .. })) => (*lost, *times, *last) = (*lost + h.lost, *times + 1, h.when),
            _ => all.push((h.when, Moment { when: h.when, clock: h.clock, what: What::Hits { by: h.by, of: h.of, with: h.with.clone(), how: h.how, lost: h.lost, times: 1 } })),
        }
    }
    for k in &r.kills {
        // The hits that led up to a kill are told by the kill.
        all.retain(|(last, m)| !matches!(&m.what, What::Hits { by, of, .. } if *by == k.by && *of == k.of && (k.when - last).abs() <= BURST));
        let last = r.hits.iter().rev().find(|h| h.of == k.of && h.by == k.by && h.left == 0).or_else(|| r.hits.iter().rev().find(|h| h.of == k.of && h.by == k.by));
        let (with, how) = last.map_or((String::new(), How::Unknown), |h| (h.with.clone(), h.how));
        all.push((k.when, Moment { when: k.when, clock: k.clock, what: What::Kill { by: k.by, of: k.of, with, headshot: k.headshot, how } }));
    }
    let mut add = |d: &Did, what: What| all.push((d.when, Moment { when: d.when, clock: d.clock, what }));
    for d in &r.downs {
        if let Some(of) = d.of {
            add(d, What::Down { by: d.by, of });
        }
    }
    for d in &r.ups {
        if let Some(of) = d.of {
            add(d, What::Up { by: d.by, of });
        }
    }
    if let Some(d) = &r.planted {
        add(d, What::Plant { by: d.by });
    }
    if let Some(d) = &r.disabled {
        add(d, What::Disable { by: d.by });
    }
    all.sort_by_key(|m| m.1.when);
    all.into_iter().map(|m| m.1).collect()
}
