//! What opens beside the report: one fight hit by hit, whoever's it was, or one player's whole
//! round. And the tooltips of both panels.

use super::facts::{Did, Fight, Hit, How, Key, Report, Side};
use super::page::{HEADS, Hot, LABEL, Open, PAD, View, facts};
use crate::lang::{meant, tr};
use crate::siege::body::{self, Marks, Zone};
use crate::siege::cfg::Detail;
use crate::siege::ink::{At, Colour, Face, Ink, Set, set};
use crate::siege::kit::{self, Area, Pal, Scroll, Sheet, Tip, Way, up};

pub struct Near {
    pub sheet: Sheet<Hot>,
    /// How high what scrolls is, and how much of it shows.
    pub all: f32,
    pub seen: f32,
    /// Hits too close together on the chart to tell apart, by the first of them.
    pub groups: Vec<Vec<usize>>,
}

/// What the pointer is on, on this panel, and how far the ring around a dot has come up.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct Over {
    pub hot: Option<Hot>,
    pub ring: f32,
}

const LINE: f32 = 20.0;
const HEADER: f32 = 56.0;
const TILES: f32 = 48.5;
const CHART: f32 = 44.0;
const TALL: f32 = 90.0;
const BESIDE: f32 = 52.0;
/// Two who let go of one another for so long: the chart only hints at the time between.
const APART: i64 = 20_000;

const fn small(colour: Colour) -> Set {
    set(Face::Strong, LABEL, colour).apart(0.3)
}

/// The two colours of a fight. Of two team mates the second one's is paler, to tell the lines of
/// the chart apart.
fn tints(pal: &Pal, r: &Report, a: usize, b: usize) -> [Colour; 2] {
    let of = |p: usize| pal.side(r.players[p].mate);
    if r.foes(a, b) { [of(a), of(b)] } else { [of(a), kit::mix(of(b), pal.text, 0.55)] }
}

/// The health somebody had at a moment, as the last hit before it left them or, for want of one,
/// as the next hit found them. Whoever makes a hit has their health told with it.
fn health_at(r: &Report, who: usize, when: i64) -> Option<u32> {
    let told = r.hits.iter().filter_map(|h| match () {
        _ if h.of == who => Some((h.when, h.left)),
        _ if h.by == Some(who) => h.theirs.map(|t| (h.when, t)),
        _ => None,
    });
    let before = told.clone().filter(|t| t.0 <= when).max_by_key(|t| t.0).map(|t| t.1);
    let next = || {
        r.hits.iter().filter(|h| h.when > when).find_map(|h| match () {
            _ if h.of == who => Some(h.before()),
            _ if h.by == Some(who) => h.theirs,
            _ => None,
        })
    };
    before.or_else(next).or_else(|| r.life(who).0)
}

/// A line of the list of hits: one of them, or a gadget's many small ones together.
struct Listed {
    first: usize,
    times: usize,
    lost: u32,
    left: u32,
}

fn listed(r: &Report, f: &Fight) -> Vec<Listed> {
    let mut all: Vec<usize> = f.out.hits.iter().chain(&f.into.hits).copied().collect();
    all.sort_by_key(|&n| (r.hits[n].when, n));
    let mut rows: Vec<Listed> = Vec::new();
    for n in all {
        let h = &r.hits[n];
        let same = |l: &&mut Listed| {
            let one = &r.hits[l.first];
            h.gadget() && one.gadget() && (one.by, &one.with, one.how) == (h.by, &h.with, h.how)
        };
        match rows.last_mut().filter(same) {
            Some(l) => (l.times, l.lost, l.left) = (l.times + 1, l.lost + h.lost, h.left),
            None => rows.push(Listed { first: n, times: 1, lost: h.lost, left: h.left }),
        }
    }
    rows
}

/// What did the damage, where nothing says more.
/// What is said beside a body with no mark on it.
pub(super) fn nowhere(r: &Report, hits: &[usize]) -> &'static str {
    match hits.first() {
        None => tr("No hits"),
        Some(&n) if hits.iter().all(|&n| r.hits[n].gadget()) => kind(r.hits[n].how),
        Some(_) => tr("Place unknown"),
    }
}

fn kind(how: How) -> &'static str {
    match how {
        How::Unknown => "",
        How::Shot => tr("Gunshot"),
        How::Melee => tr("Melee"),
        How::Blast => tr("Explosion"),
        How::Fire => tr("Fire"),
        How::Gas => tr("Gas"),
        How::Trap => tr("Trap"),
        How::Fall => tr("Fall"),
        How::Gadget => meant("Gadget", "Gadget, what did the damage"),
    }
}

struct Panel<'a> {
    v: &'a View<'a>,
    p: &'a Pal,
    r: &'a Report,
    d: &'a Detail,
    c: Ink,
    x: f32,
    wide: f32,
    grow: f32,
    over: Over,
    hots: Vec<(Area, Hot)>,
    part: Option<[f32; 4]>,
    groups: Vec<Vec<usize>>,
}

/// Draws what is open. `back` is there where it was come to from a player's round.
pub fn draw(v: &View, what: Open, over: Over, scroll: f32, back: bool, room: f32, scale: f32) -> Option<Near> {
    let r = v.report()?;
    let d = &v.cfg.detail;
    let pal = v.pal;
    let (edge, wide) = (pal.edge(), d.wide);
    let ink = |h: f32| pal.ink(wide + 2.0 * edge, h + 2.0 * edge, scale);
    let mut p = Panel { v, p: pal, r, d, c: ink(1.0), x: edge, wide, grow: pal.larger.max(1.0), over, hots: Vec::new(), part: None, groups: Vec::new() };
    let fight = match what {
        Open::Fight(k) => Some(r.fight(k)?),
        Open::Player(who) => {
            r.players.get(who)?;
            None
        }
    };
    let [top, all] = match (&fight, what) {
        (Some(f), _) => p.fight_high(f),
        (_, Open::Player(who)) => p.player_high(who),
        _ => return None,
    };
    let seen = all.min((room - 2.0 * edge - top).max(60.0));
    p.c = ink(top + seen);
    let panel = [edge, edge, wide, top + seen];
    pal.ground(&mut p.c, panel, pal.beside);
    p.hot(panel, Hot::Panel);
    let page = [edge, edge + top, wide, seen];
    let mut near = Scroll { at: scroll };
    near.fit(all, seen);
    match (&fight, what) {
        (Some(f), _) => p.fight_top(f, edge, back),
        (_, Open::Player(who)) => p.player_top(who, edge),
        _ => {}
    }
    p.part = Some(page);
    p.c.within(p.part);
    match (&fight, what) {
        (Some(f), _) => p.fight_rest(f, edge + top - near.at),
        (_, Open::Player(who)) => p.player_rest(who, edge + top - near.at),
        _ => {}
    }
    near.bar(&mut p.c, pal, page, all);
    p.part = None;
    p.c.within(None);
    if v.pinned {
        p.pinned(edge);
    }
    Some(Near { sheet: Sheet::of(p.c, panel, p.hots), all, seen, groups: p.groups })
}

impl Panel<'_> {
    fn hot(&mut self, at: [f32; 4], what: Hot) {
        let [mut l, mut t, mut r, mut b] = [at[0], at[1], at[0] + at[2], at[1] + at[3]];
        if let Some([x, y, w, h]) = self.part {
            (l, t, r, b) = (l.max(x), t.max(y), r.min(x + w), b.min(y + h));
        }
        if l < r && t < b {
            self.hots.push(([l, t, r, b].map(|v| (v * self.c.scale).round() as i32), what));
        }
    }

    fn is(&self, h: Hot) -> bool {
        self.over.hot == Some(h)
    }

    fn mine(&self, f: &Fight) -> bool {
        self.r.players[f.a].you || self.r.players[f.b].you
    }

    /// Two small buttons on the corner of a panel that stays.
    fn pinned(&mut self, y: f32) {
        let p = self.p;
        let right = self.x + self.wide;
        for (n, what) in [Hot::Shut, Hot::Pin].into_iter().enumerate() {
            let at = [right - 20.0 - 18.0 * n as f32, y + 3.0, 17.0, 17.0];
            let on = self.is(what);
            if on {
                self.c.tint(at, 4.0, p.lit, 1.0);
            }
            let (cx, cy) = (at[0] + 8.5, at[1] + 8.5);
            if what == Hot::Shut {
                kit::cross(&mut self.c, cx, cy, 3.0, if on { p.text } else { p.faint });
            } else {
                kit::pin(&mut self.c, cx, cy, p.accent, true);
            }
            self.hot(at, what);
        }
    }

    /// An operator with the name beside it and a line under that, from the left or the right.
    /// Says how much of the width it took.
    fn who(&mut self, who: usize, under: &str, y: f32, left: bool, room: f32, side: f32) -> f32 {
        let (p, x) = (self.p, self.x);
        let icons = if self.d.op_icons { side * p.icons.min(1.15) } else { 0.0 };
        let from = if left { x + PAD } else { x + self.wide - PAD };
        if icons > 0.0 {
            kit::operator(&mut self.c, p, &self.r.players[who].operator, if left { from } else { from - icons }, y + (HEADER - icons) / 2.0 - 1.0, icons);
        }
        let lead = if icons > 0.0 { icons + 8.0 } else { 0.0 };
        let (at, start) = if left { (At::Left, from + lead) } else { (At::Right, from - lead) };
        let alone = side >= 34.0;
        let big = set(Face::Title, if alone { 16.0 } else { 14.0 }, if alone { p.text } else { self.p.side(self.r.players[who].mate) });
        let base = y + if under.is_empty() { 32.0 } else { 26.0 };
        let (wide, sign) = self.v.named(&mut self.c, self.r, who, big, start, base, at, room - lead);
        let below = self.c.words(set(Face::Plain, 12.0, p.soft), under, start, y + 42.0, at, room - lead);
        if let Some(s) = sign {
            self.hot(s, Hot::Sign(who));
        }
        lead + wide.max(below)
    }

    fn tiles(&mut self, y: f32, tiles: &[(String, Colour, String)]) {
        let p = self.p;
        let (left, gap) = (self.x + PAD - 2.0, 4.0);
        let each = (self.wide - 2.0 * PAD + 4.0 - gap * (tiles.len() as f32 - 1.0)) / tiles.len() as f32;
        for (n, (value, colour, what)) in tiles.iter().enumerate() {
            let at = [left + (each + gap) * n as f32, y, each, 42.0];
            self.c.rect(at, 4.0, kit::mix(p.panel, p.raised, 0.85));
            self.c.words(set(Face::Strong, 13.0, *colour), value, at[0] + each / 2.0, y + 17.0, At::Middle, each - 8.0);
            self.c.words(set(Face::Plain, 9.5, p.soft), &up(what), at[0] + each / 2.0, y + 33.5, At::Middle, each - 6.0);
        }
    }

    // ---- a fight ----

    fn tile_list(&self, f: &Fight) -> Vec<(String, Colour, String)> {
        let (r, p, d) = (self.r, self.p, self.d);
        let hits = f.hits(r);
        let Some(first) = hits.first() else { return Vec::new() };
        let tints = tints(p, r, f.a, f.b);
        let (opener, other) = if first.by == Some(f.a) { (f.a, f.b) } else { (f.b, f.a) };
        let mut all = Vec::new();
        if d.first {
            all.push((self.v.name(r, opener), tints[(opener == f.b) as usize], tr("First hit").to_string()));
        }
        // Worked out from the replay, a hit's moment is only near enough for whole seconds.
        let said = |ms: i64| if r.exact { kit::span(ms) } else { crate::tf!("about {}", crate::tf!("{} s", (ms as f32 / 1000.0).round())) };
        if d.reply {
            let what = match () {
                _ if r.players[other].you => tr("You hit back").to_string(),
                _ if self.mine(f) => tr("They hit back").to_string(),
                _ => crate::tf!("{} hit back", self.v.name(r, other)),
            };
            let back = f.reply(r);
            all.push((back.map_or(meant("Never", "They never hit back").to_string(), said), if back.is_some() { p.text } else { p.faint }, what));
        }
        if d.length {
            let long = hits.last().map_or(0, |h| h.when) - first.when;
            all.push(match hits.len() {
                1 => (tr("One hit").to_string(), p.text, tr("Fight length").to_string()),
                _ => (said(long), p.text, tr("Fight length").to_string()),
            });
        }
        all
    }

    fn charted(&self, f: &Fight) -> bool {
        self.d.graph && (self.mine(f) || self.d.lobby_graphs) && !f.hits(self.r).is_empty()
    }

    fn chart_high(&self, f: &Fight) -> f32 {
        if !self.charted(f) {
            return 0.0;
        }
        let under = self.d.graph_times || self.d.graph_tips;
        37.0 + CHART * self.d.graph_high + if under { 24.0 } else { 14.0 }
    }

    /// Both sides of a fight, as far as they are to be shown.
    fn sides<'a>(&self, f: &'a Fight) -> Vec<(&'a Side, usize, usize, usize)> {
        [(&f.out, f.a, f.b, 0), (&f.into, f.b, f.a, 1)].into_iter().filter(|s| if s.3 == 0 { self.d.out } else { self.d.into }).collect()
    }

    fn with_bodies(&self, f: &Fight) -> bool {
        self.d.bodies && self.r.zones() && (self.mine(f) || self.d.lobby_bodies)
    }

    fn landing_high(&self, f: &Fight) -> f32 {
        let sides = self.sides(f);
        if sides.is_empty() || f.hits(self.r).is_empty() {
            return 0.0;
        }
        let most = sides.iter().map(|s| self.r.marks(s.0).there().len()).max().unwrap_or(0) as f32;
        let bodies = if self.with_bodies(f) { TALL * self.d.body_size } else { 0.0 };
        42.0 + if self.mine(f) { 0.0 } else { 14.0 } + if self.r.zones() { bodies.max(most * 18.0 * self.grow) + 10.0 } else { 4.0 }
    }

    /// The hit that tells best where the two stood: the last of them.
    fn place(&self, f: &Fight) -> Option<Hit> {
        let all: Vec<&Hit> = f.hits(self.r);
        let d = self.d;
        all.into_iter().rev().find(|h| d.rooms && h.rooms.iter().any(|r| !r.is_empty()) || d.far && h.far.is_some() && !h.gadget()).cloned()
    }

    fn traded(&self, f: &Fight) -> Vec<String> {
        if !self.d.trades {
            return Vec::new();
        }
        let r = self.r;
        let killed = [(f.out.killed, f.b), (f.into.killed, f.a)];
        let mut all = Vec::new();
        for t in r.trades() {
            // Somebody avenged the one who fell here, or the kill here avenged somebody.
            if killed.iter().any(|k| k.0 && k.1 == t.fell) {
                all.push(match (r.players[t.by].you, r.players[t.fell].you) {
                    (true, _) => crate::tf!("You avenged {} after {}", self.v.name(r, t.fell), kit::span(t.after)),
                    (_, true) => crate::tf!("{} avenged you after {}", self.v.name(r, t.by), kit::span(t.after)),
                    _ => crate::tf!("{} avenged {} after {}", self.v.name(r, t.by), self.v.name(r, t.fell), kit::span(t.after)),
                });
            } else if killed.iter().any(|k| k.0 && k.1 == t.on) && (t.by == f.a || t.by == f.b) {
                all.push(match (r.players[t.by].you, r.players[t.fell].you) {
                    (true, _) => crate::tf!("You avenged {} here, {} after", self.v.name(r, t.fell), kit::span(t.after)),
                    (_, true) => crate::tf!("{} avenged you here, {} after", self.v.name(r, t.by), kit::span(t.after)),
                    _ => crate::tf!("{} avenged {} here, {} after", self.v.name(r, t.by), self.v.name(r, t.fell), kit::span(t.after)),
                });
            }
        }
        all
    }

    fn fight_high(&self, f: &Fight) -> [f32; 2] {
        let tiles = self.tile_list(f);
        let top = HEADER + if tiles.is_empty() { 0.0 } else { TILES };
        let rows = if self.d.timeline { listed(self.r, f).len() } else { 0 };
        let table = if rows > 0 { 26.0 + LINE * self.grow * rows as f32 + 7.0 } else { 0.0 };
        let place = if self.place(f).is_some() { if self.d.rooms { 38.0 } else { 26.0 } } else { 0.0 };
        let trades = 22.0 * self.traded(f).len() as f32;
        let rest = self.chart_high(f) + self.landing_high(f) + place + trades + table;
        [top, if rest == 0.0 { 40.0 } else { rest }]
    }

    fn fight_top(&mut self, f: &Fight, y: f32, back: bool) {
        let (r, p, x) = (self.r, self.p, self.x);
        let tints = tints(p, r, f.a, f.b);
        let said = |who: usize, side: &Side, d: &Detail| {
            let op = Some(kit::calm(&r.players[who].operator)).filter(|o| d.op_names && !o.is_empty());
            let gun = Some(side.with.clone()).filter(|g| d.gun_names && !g.is_empty());
            op.into_iter().chain(gun).collect::<Vec<_>>().join("  \u{b7}  ")
        };
        let mine = self.mine(f);
        let verdict = match (f.out.killed, f.into.killed) {
            (true, true) => (tr("Both died").to_string(), p.text),
            (false, false) => (tr("Both walked away").to_string(), p.soft),
            (a, _) => {
                let who = if a { f.a } else { f.b };
                let tint = tints[!a as usize];
                let said = match () {
                    _ if !r.foes(f.a, f.b) => crate::tf!("{} killed a teammate", self.v.name(r, who)),
                    _ if r.players[who].you => tr("You won the duel").to_string(),
                    _ if mine => tr("They won the duel").to_string(),
                    _ => crate::tf!("{} won the duel", self.v.name(r, who)),
                };
                (said, tint)
            }
        };
        // Somebody else may have ended it for one of them.
        let verdict = if verdict.1 == p.soft && f.died && f.out.lost > 0 { (tr("Finished by a teammate").to_string(), p.soft) } else { verdict };
        let lead = if back {
            let at = [x + 4.0, y + 15.0, 18.0, 26.0];
            let on = self.is(Hot::Back);
            if on {
                self.c.tint(at, 4.0, p.lit, 1.0);
            }
            kit::bracket(&mut self.c, at[0] + 9.0, at[1] + 13.0, Way::Left, if on { p.text } else { p.soft });
            self.hot(at, Hot::Back);
            12.0
        } else {
            0.0
        };
        if mine {
            let them = if r.players[f.a].you { f.b } else { f.a };
            let side = if them == f.b { &f.into } else { &f.out };
            self.x += lead;
            let used = self.who(them, &said(them, side, self.d), y, true, self.wide - 2.0 * PAD - 104.0, 34.0);
            self.x -= lead;
            let right = x + self.wide - PAD;
            let room = self.wide - 2.0 * PAD - lead - used - 10.0;
            self.c.words(set(Face::Strong, 13.0, verdict.1), &verdict.0, right, y + 33.0, At::Right, room);
        } else {
            let half = (self.wide - 2.0 * PAD - 26.0) / 2.0;
            for (who, side, left) in [(f.a, &f.out, true), (f.b, &f.into, false)] {
                if left {
                    self.x += lead;
                }
                let shut = if !left && self.v.pinned { 26.0 } else { 0.0 };
                self.x -= shut;
                self.who(who, &said(who, side, self.d), y, left, half - lead - shut, 28.0);
                self.x += shut;
                if left {
                    self.x -= lead;
                }
            }
            let middle = x + self.wide / 2.0;
            let shift = if self.v.pinned { 13.0 } else { 0.0 };
            self.c.words(set(Face::Plain, 11.0, p.faint), meant("vs", "Two players against each other"), middle - shift, y + 32.0, At::Middle, 24.0);
        }
        let tiles = self.tile_list(f);
        if !tiles.is_empty() {
            self.tiles(y + HEADER, &tiles);
        }
    }

    fn fight_rest(&mut self, f: &Fight, mut y: f32) {
        let (r, p, x) = (self.r, self.p, self.x);
        let (left, right) = (x + PAD, x + self.wide - PAD);
        if f.hits(r).is_empty() {
            let said = if f.out.assist { tr("An assist without a hit of your own.") } else { tr("Nothing is known of the hits.") };
            self.c.words(set(Face::Plain, 12.0, p.faint), said, x + self.wide / 2.0, y + 22.0, At::Middle, right - left);
            return;
        }
        let chart = self.chart_high(f);
        if chart > 0.0 {
            self.c.hair(x, y, self.wide, p.hair);
            self.health(f, y);
            y += chart;
        }
        let landing = self.landing_high(f);
        if landing > 0.0 {
            self.c.hair(x, y, self.wide, p.hair);
            self.landed(f, y);
            y += landing;
        }
        if let Some(h) = self.place(f) {
            self.c.hair(x, y, self.wide, p.hair);
            let tints = tints(p, r, f.a, f.b);
            let turned = h.by != Some(f.a);
            let (first, second) = if turned { (1, 0) } else { (0, 1) };
            let middle = x + self.wide / 2.0;
            let far = h.far.filter(|_| self.d.far && !h.gadget()).map(|m| crate::tf!("{} m", format!("{:.0}", m.max(1.0))));
            let higher = h.higher.filter(|m| self.d.far && m.abs() >= 1.5).map(|m| if turned { -m } else { m });
            let base = y + 17.0;
            let used = far.as_ref().map_or(0.0, |f| self.c.words(set(Face::Strong, 12.0, p.text), f, middle, base, At::Middle, 60.0));
            if let Some(m) = higher {
                // How much higher the second one stood, or lower.
                let said = if m > 0.0 { crate::tf!("{} m up", format!("{m:.0}")) } else { crate::tf!("{} m down", format!("{:.0}", -m)) };
                self.c.words(set(Face::Plain, 10.0, p.faint), &said, middle, y + 30.5, At::Middle, 70.0);
            }
            if self.d.rooms {
                let room = (self.wide - 2.0 * PAD) / 2.0 - used / 2.0 - 14.0;
                for (n, tint, from, at) in [(first, tints[0], left, At::Left), (second, tints[1], right, At::Right)] {
                    let floor = if self.d.floors { h.floors[n].as_str() } else { "" };
                    let who = if n == first { f.a } else { f.b };
                    let name = self.v.name(r, who);
                    self.c.words(set(Face::Strong, 10.0, tint), &name, from, y + 15.0, at, room);
                    let said = [floor, h.rooms[n].as_str()].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" ");
                    let said = if said.is_empty() { tr("Place unknown").to_string() } else { said };
                    self.c.words(set(Face::Plain, 11.5, p.soft), &said, from, y + 29.5, at, room);
                }
            }
            y += if self.d.rooms { 38.0 } else { 26.0 };
        }
        for t in self.traded(f) {
            self.c.hair(x, y, self.wide, p.hair);
            self.c.words(set(Face::Plain, 11.5, p.soft), &t, x + self.wide / 2.0, y + 15.5, At::Middle, right - left);
            y += 22.0;
        }
        if self.d.timeline {
            self.table(f, y);
        }
    }

    /// Both healths from just before the first hit until just after the last, step by step.
    fn health(&mut self, f: &Fight, y: f32) {
        let (r, p, d) = (self.r, self.p, self.d);
        let hits = f.hits(r);
        let (Some(first), Some(last)) = (hits.first().copied(), hits.last().copied()) else { return };
        let (left, right) = (self.x + PAD, self.x + self.wide - PAD);
        let tints = tints(p, r, f.a, f.b);
        let both = [(f.a, tints[0]), (f.b, tints[1])];
        let over = |who: usize| {
            let dead = r.kills.iter().any(|k| k.of == who && k.when <= last.when + 200);
            if dead { Some(0) } else { health_at(r, who, last.when) }
        };
        // Who is which line, and what they had when it was over.
        for ((who, tint), at) in both.into_iter().zip([At::Left, At::Right]) {
            let said = over(who).map_or(tr("Health unknown").to_string(), |h| crate::tf!("{} HP", h));
            // A long name is cut, never the health.
            let room = (right - left) / 2.0 - 34.0;
            let said = format!("  \u{b7}  {said}");
            let used = self.c.wide(small(tint), &said);
            let name = up(&self.v.name(r, who));
            if at == At::Left {
                let wide = self.c.words(small(tint), &name, left, y + 21.0, at, room - used);
                self.c.words(small(tint), &said, left + wide, y + 21.0, at, used + 2.0);
            } else {
                self.c.words(small(tint), &said, right, y + 21.0, at, used + 2.0);
                self.c.words(small(tint), &name, right - used, y + 21.0, at, room - used);
            }
        }
        self.c.words(small(p.soft), &up(tr("Health")), (left + right) / 2.0, y + 21.0, At::Middle, 64.0);

        let (top, high) = (y + 37.0, CHART * d.graph_high);
        // Drawn at its full length, a long time apart would leave a speck of what came before it
        // and one of what came after.
        let apart: Vec<[f32; 2]> = hits.windows(2).filter(|w| w[1].when - w[0].when > APART).map(|w| [w[0].when as f32, w[1].when as f32]).collect();
        let span = (last.when - first.when) as f32;
        let busy = span - apart.iter().map(|a| a[1] - a[0]).sum::<f32>();
        let short = (busy * 0.3 / apart.len().max(1) as f32).max(1000.0);
        let cut = |when: f32| when - apart.iter().map(|[a, b]| (b - a - short).max(0.0) * ((when - a) / (b - a)).clamp(0.0, 1.0)).sum::<f32>();
        let lead = ((cut(last.when as f32) - cut(first.when as f32)) * 0.16).max(60.0);
        let (from, to) = (first.when as f32 - lead, last.when as f32 + lead);
        // As high as anybody of the two ever stood, and no lower than a whole one's hundred.
        let whole = r.hits.iter().filter(|h| h.of == f.a || h.of == f.b).map(Hit::before).chain(both.iter().filter_map(|b| health_at(r, b.0, first.when - 1))).max().unwrap_or(100).max(100) as f32;
        let plot = right - left - 20.0;
        let place = |when: f32, health: f32| [left + (cut(when) - cut(from)) / (cut(to) - cut(from)) * plot, top + high - health / whole * high];
        for mark in [100.0f32, 50.0, 0.0] {
            let at = place(from, mark)[1];
            self.c.hair(left, at - 0.5, plot, p.hair);
            self.c.words(set(Face::Plain, 9.0, p.faint), &format!("{mark:.0}"), right, at + 3.2, At::Right, 20.0);
        }
        // A stroke across the ground line, twice, says that time was left out there.
        let left_out: Vec<(f32, i64)> = apart.iter().map(|[a, b]| (place((a + b) / 2.0, 0.0)[0], (b - a) as i64)).collect();
        for (at, _) in &left_out {
            let floor = place(from, 0.0)[1];
            self.c.rect([at - 3.5, floor - 1.5, 7.0, 3.0], 0.0, p.panel);
            for dx in [-3.0, 3.0] {
                self.c.stroke(&[[at + dx - 1.8, floor + 4.0], [at + dx + 1.8, floor - 4.0]], 1.2, p.faint);
            }
        }
        // The dots, as they are drawn over the lines at the end.
        struct Mark {
            at: [f32; 2],
            colour: Colour,
            hits: Vec<usize>,
            who: usize,
            state: u8,
        }
        let mut marks: Vec<Mark> = Vec::new();
        for (who, colour) in both.into_iter().rev() {
            let Some(start) = health_at(r, who, first.when - 1) else { continue };
            // Two lines on one another: one is moved by its own width, so that both show.
            let same = health_at(r, f.a, first.when - 1) == health_at(r, f.b, first.when - 1) && who == f.a;
            let shift = |p: [f32; 2], h: f32| if same && h == start as f32 { [p[0], p[1] - 2.0] } else { p };
            let mut health = start as f32;
            let mut line = vec![shift(place(from, health), health)];
            for s in r.life(who).1.into_iter().filter(|s| s.when >= first.when && s.when <= last.when) {
                let at = s.when as f32;
                line.extend([shift(place(at, health), health), place(at, s.from as f32), place(at, s.to as f32)]);
                health = s.to as f32;
                let Some(n) = s.hit else { continue };
                // What others did to them meanwhile is no part of this: only their health tells.
                if apart.iter().any(|[a, b]| at > *a && at < *b) {
                    continue;
                }
                let down = r.downs.iter().any(|w| w.of == Some(who) && (w.when - s.when).abs() <= 400) && s.to > 0;
                let state = if s.to == 0 { 2 } else { down as u8 };
                let spot = place(at, health);
                match marks.last_mut().filter(|m| m.who == who && (m.at[0] - spot[0]).abs() < 3.0) {
                    Some(m) => {
                        m.hits.push(n);
                        (m.at, m.state) = (spot, m.state.max(state));
                    }
                    None => marks.push(Mark { at: spot, colour, hits: vec![n], who, state }),
                }
            }
            // A life's line ends with it.
            if health > 0.0 {
                line.push(shift(place(to, health), health));
            }
            line.dedup();
            self.c.stroke(&line, 1.8, colour);
            for u in r.ups.iter().filter(|u| u.of == Some(who) && u.when >= first.when && u.when <= last.when) {
                // Somebody was helped up: a small cross as on a first aid box.
                let [ux, uy] = place(u.when as f32, health);
                self.c.stroke(&[[ux - 3.0, uy - 6.0], [ux + 3.0, uy - 6.0]], 1.6, colour);
                self.c.stroke(&[[ux, uy - 9.0], [ux, uy - 3.0]], 1.6, colour);
            }
        }
        if !d.marks {
            marks.clear();
        }
        let pointed = match self.over.hot {
            Some(Hot::Dot(n) | Hot::Row(n)) => Some(n),
            _ => None,
        };
        let mut ring = None;
        for m in &marks {
            self.c.dot(m.at[0], m.at[1], 3.8, p.panel);
            self.c.dot(m.at[0], m.at[1], 2.8, m.colour);
            match m.state {
                2 => self.c.dot(m.at[0], m.at[1], 1.3, p.text),
                1 => self.c.dot(m.at[0], m.at[1], 1.3, p.panel),
                _ => {}
            }
            if pointed.is_some_and(|n| m.hits.contains(&n)) {
                ring = Some((m.at, m.colour, m.state));
            }
        }
        // Last of all, so that no line runs through the clear ground between dot and ring.
        if let Some(([mx, my], colour, state)) = ring.filter(|_| d.rings && self.over.ring > 0.0) {
            let k = self.over.ring;
            self.c.tint([mx - 6.6, my - 6.6, 13.2, 13.2], 6.6, p.panel, k);
            self.c.ring(mx, my, 5.5 + 2.0 * k, 1.5, colour, k);
            self.c.dot(mx, my, 3.0, colour);
            if state > 0 {
                self.c.dot(mx, my, 1.4, if state == 2 { p.text } else { p.panel });
            }
        }
        // What the pointer can catch is larger than a dot, and ends halfway to the next one.
        let mut order: Vec<usize> = (0..marks.len()).collect();
        order.sort_by(|&a, &b| marks[a].at[0].total_cmp(&marks[b].at[0]));
        for (k, &n) in order.iter().enumerate() {
            let [mx, my] = marks[n].at;
            let near = |o: Option<&usize>| o.map(|&o| marks[o].at).filter(|o| (o[1] - my).abs() < 18.0).map_or(9.0, |o| ((o[0] - mx).abs() / 2.0).min(9.0));
            let (before, after) = (near(k.checked_sub(1).and_then(|k| order.get(k))), near(order.get(k + 1)));
            self.hot([mx - before, my - 9.0, before + after, 18.0], Hot::Dot(marks[n].hits[0]));
        }
        self.groups = marks.into_iter().map(|m| m.hits).collect();

        let base = top + high + 15.0;
        let ticks = set(Face::Plain, 11.0, p.soft);
        let shown = pointed.map(|n| &r.hits[n]);
        if d.graph_times {
            if let Some(t) = first.clock {
                self.c.words(ticks, &kit::clock(t), left, base, At::Left, 40.0);
            }
            if last.when > first.when {
                let said = if r.exact { format!("+{}", kit::span(last.when - first.when)) } else { last.clock.map(kit::clock).unwrap_or_default() };
                self.c.words(ticks, &said, right, base, At::Right, 60.0);
            }
            // How long they were apart, where nothing else stands.
            for (at, long) in left_out.iter().filter(|l| shown.is_none() && l.0 - left > 56.0 && right - l.0 > 72.0) {
                self.c.words(Set { colour: p.faint, ..ticks }, &kit::span(*long), *at, base, At::Middle, 40.0);
            }
        }
        if let Some(h) = shown {
            let after = if h.when > first.when && r.exact { format!("+{}", kit::span(h.when - first.when)) } else { h.clock.map(kit::clock).unwrap_or_default() };
            let by = h.by.map(|b| self.v.name(r, b));
            let part = h.zone.map(|z| tr(z.name()).to_string());
            let said = Some(after).filter(|a| !a.is_empty()).into_iter().chain(by).chain(part).chain(Some(crate::tf!("{} dmg", h.lost))).collect::<Vec<_>>().join("  \u{b7}  ");
            self.c.words(ticks, &said, (left + right) / 2.0, base, At::Middle, right - left - 104.0);
        }
    }

    /// Where the hits of both landed: a body each, and its parts by name.
    fn landed(&mut self, f: &Fight, y: f32) {
        let (r, p, d) = (self.r, self.p, self.d);
        let sides = self.sides(f);
        let tints = tints(p, r, f.a, f.b);
        let (gap, n) = (13.0, sides.len() as f32);
        let half = (self.wide - 2.0 * PAD - gap * (n - 1.0)) / n;
        let mine = self.mine(f);
        for (k, (side, by, of, which)) in sides.into_iter().enumerate() {
            let l = self.x + PAD + (half + gap) * k as f32;
            let e = l + half;
            let tint = tints[which];
            let hits = side.hits.len();
            let label = match () {
                _ if r.players[by].you => tr("Outgoing").to_string(),
                _ if mine => tr("Incoming").to_string(),
                _ => crate::tf!("{} dealt", self.v.name(r, by)),
            };
            let used = if d.values { self.c.words(small(tint), &up(&crate::tf!("{} dmg", side.lost)), e, y + 20.0, At::Right, half / 2.0) } else { 0.0 };
            self.c.words(small(tint), &up(&label), l, y + 20.0, At::Left, half - used - 8.0);
            let count = if d.counts && hits > 0 { self.c.words(set(Face::Plain, 11.0, p.faint), &if hits == 1 { tr("1 hit").to_string() } else { crate::tf!("{} hits", hits) }, e, y + 35.5, At::Right, 60.0) } else { 0.0 };
            let gun = if side.with.is_empty() { side.hits.first().map_or("", |&n| kind(r.hits[n].how)) } else { &side.with };
            let gun = if hits == 0 { tr("No hits") } else { gun };
            let room = half - count - 6.0;
            let wide = self.c.words(set(Face::Strong, 12.0, if hits > 0 { p.text } else { p.faint }), gun, l, y + 35.5, At::Left, room);
            if hits > 0 {
                self.hot([l, y + 24.0, wide, 15.0], Hot::Gun(which == 0));
            }
            let mut top = y + 42.0;
            if !mine {
                // Whose body this is: the one who was hit, not the one whose hits they are.
                self.c.words(set(Face::Plain, 10.5, p.faint), &crate::tf!("where {} was hit", self.v.name(r, of)), l, y + 49.0, At::Left, half);
                top += 14.0;
            }
            if !r.zones() {
                continue;
            }
            let marks = self.marks(side);
            let tall = TALL * d.body_size;
            let bodies = self.with_bodies(f);
            if bodies {
                self.body(&marks, l, top, tall, tint, which == 0);
            }
            let from = l + if bodies { BESIDE.max(tall * body::FIELD[0] / body::FIELD[1] + 8.0) } else { 0.0 };
            self.parts(&marks, from, e, top, if bodies { tall } else { 0.0 }, tint, which == 0);
            // Shots nobody can say the place of.
            let unknown = side.hits.iter().filter(|&&n| r.hits[n].zone.is_none()).count();
            if hits > 0 && marks.there().is_empty() {
                self.c.words(set(Face::Plain, 11.5, p.faint), nowhere(r, &side.hits), from, top + if bodies { tall / 2.0 + 4.0 } else { 12.0 }, At::Left, e - from);
            } else if unknown > 0 && bodies {
                self.c.words(set(Face::Plain, 10.5, p.faint), &crate::tf!("{} elsewhere", unknown), from, top + tall - 1.0, At::Left, e - from);
            }
        }
    }

    fn marks(&self, side: &Side) -> Marks {
        let mut m = self.r.marks(side);
        if !self.d.fatal {
            m.fatal = None;
        }
        m
    }

    fn body(&mut self, marks: &Marks, l: f32, top: f32, tall: f32, tint: Colour, first: bool) {
        let over = match self.over.hot {
            Some(Hot::Zone(f, z)) if f == first => Some(z),
            Some(Hot::Dot(n) | Hot::Row(n)) => self.r.hits[n].zone.filter(|&z| marks.of(z).hits > 0 && self.first_of(n) == first),
            _ => None,
        };
        body::draw(&mut self.c, self.p, marks, [l, top], tall, tint, self.d.shade, over);
        // The parts that were hit can be pointed at; each where it is.
        let zoom = tall / body::FIELD[1];
        for (z, _) in marks.there() {
            let [mx, my] = body::middle(z);
            let (w, h) = match z {
                Zone::Chest | Zone::Belly => (30.0, 24.0),
                Zone::Pelvis | Zone::Head => (26.0, 17.0),
                Zone::Neck => (16.0, 9.0),
                Zone::LeftThigh | Zone::RightThigh | Zone::LeftCalf | Zone::RightCalf => (17.0, 38.0),
                Zone::LeftUpperArm | Zone::RightUpperArm | Zone::LeftForearm | Zone::RightForearm => (16.0, 26.0),
                _ => (18.0, 15.0),
            };
            self.hot([l + (mx - w / 2.0) * zoom, top + (my - h / 2.0) * zoom, w * zoom, h * zoom], Hot::Zone(first, z));
        }
    }

    /// Whether a hit is one of the first of the two's.
    fn first_of(&self, n: usize) -> bool {
        match self.v.open {
            Some(Open::Fight(k)) => self.r.hits[n].by == Some(k.a),
            Some(Open::Player(who)) => self.r.hits[n].by == Some(who),
            None => true,
        }
    }

    /// The parts that were hit, one to a line, in the middle of so much height.
    fn parts(&mut self, marks: &Marks, l: f32, e: f32, top: f32, tall: f32, tint: Colour, first: bool) {
        let (p, d) = (self.p, self.d);
        let there = marks.there();
        let line = 18.0 * self.grow;
        let mut y = top + ((tall - there.len() as f32 * line) / 2.0).max(0.0);
        let number = set(Face::Strong, 12.5, tint);
        let wide = there.iter().map(|t| self.c.wide(number, &t.1.lost.to_string())).fold(0.0, f32::max);
        for (z, hit) in there {
            let on = self.is(Hot::Zone(first, z));
            let mut end = e;
            if d.limb_damage && d.values {
                self.c.words(number, &hit.lost.to_string(), end, y + 13.0, At::Right, 40.0);
                end -= wide + 6.0;
            }
            if d.limb_counts && d.counts {
                self.c.words(set(Face::Plain, 11.0, p.soft), &crate::tf!("{}×", hit.hits), end, y + 13.0, At::Right, 26.0);
                end -= 21.0;
            }
            let fatal = marks.fatal == Some(z);
            let name = set(if fatal { Face::Strong } else { Face::Plain }, 12.0, if on || fatal { p.text } else { p.soft });
            // Its short name, where the long one would be cut.
            let long = tr(z.name());
            let said = if self.c.wide(name, long) > end - l { tr(z.short()) } else { long };
            self.c.words(name, said, l, y + 13.0, At::Left, end - l);
            self.hot([l, y, e - l, line], Hot::Zone(first, z));
            y += line;
        }
    }

    /// Every hit, as it came.
    fn table(&mut self, f: &Fight, mut y: f32) {
        let (r, p, d, x) = (self.r, self.p, self.d, self.x);
        let rows = listed(r, f);
        if rows.is_empty() {
            return;
        }
        let tints = tints(p, r, f.a, f.b);
        let (left, right) = (x + PAD, x + self.wide - PAD);
        // Time, player, part, damage, health: as wide as each needs.
        let (who, part, lost) = (left + 46.0, left + 46.0 + (self.wide - 212.0) * 0.56 + 6.0, right - 46.0);
        self.c.hair(x, y, self.wide, p.hair);
        let head = set(Face::Plain, 10.0, p.faint);
        self.c.words(head, &up(tr("Time")), left, y + 18.5, At::Left, 44.0);
        self.c.words(head, &up(meant("Player", "Player name")), who, y + 18.5, At::Left, part - who - 6.0);
        self.c.words(head, &up(if r.zones() { tr("Region") } else { tr("With") }), part, y + 18.5, At::Left, lost - part - 40.0);
        self.c.words(head, &up(tr("Dmg")), lost, y + 18.5, At::Right, 44.0);
        self.c.words(head, &up(tr("HP")), right, y + 18.5, At::Right, 40.0);
        y += 26.0;
        let line = LINE * self.grow;
        for l in rows {
            let h = &r.hits[l.first];
            let hot = Hot::Row(l.first);
            let same = self.over.hot.is_some_and(|o| matches!(o, Hot::Dot(n) | Hot::Row(n) if n == l.first || self.groups.iter().any(|g| g.contains(&n) && g.contains(&l.first))));
            if same {
                self.c.rect([x + 9.0, y, self.wide - 18.0, line], 3.0, p.lit);
            }
            let base = y + line / 2.0 + 4.3;
            let plain = set(Face::Plain, 12.0, p.text);
            if let Some(t) = h.clock {
                self.c.words(plain, &kit::clock(t), left, base, At::Left, 40.0);
            }
            let by = h.by.unwrap_or(f.a);
            self.c.words(Set { colour: tints[(by == f.b) as usize], ..plain }, &self.v.name(r, by), who, base, At::Left, part - who - 8.0);
            let side = if by == f.a { &f.out } else { &f.into };
            let with = if h.with.is_empty() { kind(h.how) } else { &h.with };
            let said = match h.zone {
                // With what, where that isn't the gun named above.
                Some(z) if h.with != side.with && !h.with.is_empty() => format!("{}, {}", tr(z.short()), h.with),
                Some(z) => tr(z.name()).to_string(),
                None if l.times > 1 => format!("{with}  {}", crate::tf!("{}×", l.times)),
                None => with.to_string(),
            };
            self.c.words(Set { colour: if h.zone.is_some() { p.text } else { p.soft }, ..plain }, &said, part, base, At::Left, lost - part - 34.0);
            if d.values {
                self.c.words(set(Face::Strong, 12.0, p.text), &l.lost.to_string(), lost, base, At::Right, 34.0);
            }
            self.c.words(Set { colour: if l.left == 0 { p.faint } else { p.text }, ..plain }, &l.left.to_string(), right, base, At::Right, 34.0);
            self.hot([x + 6.0, y, self.wide - 12.0, line], hot);
            y += line;
        }
    }

    // ---- a player's round ----

    fn met(&self, who: usize) -> Vec<Fight> {
        let mut all = self.r.fights_of(who);
        if !self.v.cfg.report.friendly {
            all.retain(|f| self.r.foes(f.a, f.b));
        }
        all
    }

    fn line(&self) -> f32 {
        (25.0 * self.p.rows * self.grow).round()
    }

    fn sum(&self, who: usize) -> [Side; 2] {
        let mut all = [Side::default(), Side::default()];
        for (n, h) in self.r.hits.iter().enumerate() {
            let k = if h.by == Some(who) && h.of != who && self.r.foes(who, h.of) { 0 } else if h.of == who { 1 } else { continue };
            all[k].lost += h.lost;
            all[k].hits.push(n);
        }
        // What the last hit was that killed them, to be marked on their own body.
        all[1].killed = self.r.kills.iter().any(|k| k.of == who);
        all
    }

    fn player_high(&self, who: usize) -> [f32; 2] {
        let sums = self.sum(who);
        let zones = self.r.zones() && self.d.bodies && self.d.lobby_bodies;
        let most = sums.iter().map(|s| self.r.marks(s).there().len()).max().unwrap_or(0) as f32;
        let bodies = if zones && most > 0.0 { 40.0 + (TALL * self.d.body_size).max(most * 18.0 * self.grow) } else { 0.0 };
        let met = self.met(who).len().max(1) as f32;
        [HEADER + TILES, bodies + 27.0 + self.line() * met + 6.0]
    }

    fn player_top(&mut self, who: usize, y: f32) {
        let (r, p, d) = (self.r, self.p, self.d);
        let t = r.tally(who);
        let guns = r.players[who].guns.iter().map(|g| g.0.as_str()).filter(|_| d.gun_names).take(2).collect::<Vec<_>>().join(", ");
        let op = Some(kit::calm(&r.players[who].operator)).filter(|o| d.op_names && !o.is_empty());
        let under = op.into_iter().chain(Some(guns).filter(|g| !g.is_empty())).collect::<Vec<_>>().join("  \u{b7}  ");
        let used = self.who(who, &under, y, true, self.wide - 2.0 * PAD - 84.0, 34.0);
        let right = self.x + self.wide - PAD;
        let (said, tint) = match r.players[who].left {
            _ if t.died => (tr("Died").to_string(), p.faint),
            Some(l) => (crate::tf!("{} HP left", l), p.side(r.players[who].mate)),
            None => (tr("Survived").to_string(), p.side(r.players[who].mate)),
        };
        self.c.words(set(Face::Strong, 13.0, tint), &said, right, y + 33.0, At::Right, self.wide - 2.0 * PAD - used - 10.0);
        let tiles = [
            (t.dealt.to_string(), p.text, tr("Damage dealt").to_string()),
            (t.taken.to_string(), p.text, tr("Damage taken").to_string()),
            (format!("{} / {} / {}", t.kills, t.died as u32, t.assists), p.text, tr("K / D / A").to_string()),
        ];
        self.tiles(y + HEADER, &tiles);
    }

    fn player_rest(&mut self, who: usize, mut y: f32) {
        let (r, p, x) = (self.r, self.p, self.x);
        let (left, right) = (x + PAD, x + self.wide - PAD);
        let sums = self.sum(who);
        let mate = r.players[who].mate;
        let zones = r.zones() && self.d.bodies && self.d.lobby_bodies && sums.iter().any(|s| !r.marks(s).there().is_empty());
        if zones {
            self.c.hair(x, y, self.wide, p.hair);
            let half = (self.wide - 2.0 * PAD - 13.0) / 2.0;
            let tall = TALL * self.d.body_size;
            let most = sums.iter().map(|s| r.marks(s).there().len()).max().unwrap_or(0) as f32;
            for (k, side) in sums.iter().enumerate() {
                let (l, tint) = (left + (half + 13.0) * k as f32, p.side(mate == (k == 0)));
                self.c.words(small(tint), &up(if k == 0 { tr("Where they hit others") } else { tr("Where they were hit") }), l, y + 19.0, At::Left, half);
                let marks = self.marks(side);
                self.body(&marks, l, y + 28.0, tall, tint, k == 0);
                let from = l + BESIDE.max(tall * body::FIELD[0] / body::FIELD[1] + 8.0);
                if marks.there().is_empty() {
                    self.c.words(set(Face::Plain, 11.5, p.faint), nowhere(r, &side.hits), from, y + 28.0 + tall / 2.0 + 4.0, At::Left, l + half - from);
                }
                self.parts(&marks, from, l + half, y + 28.0, tall, tint, k == 0);
            }
            y += 40.0 + tall.max(most * 18.0 * self.grow);
        }
        self.c.hair(x, y, self.wide, p.hair);
        let head = small(p.side(mate));
        self.c.words(head, &up(tr("Dealt")), left, y + 18.5, At::Left, 90.0);
        self.c.words(small(p.side(!mate)), &up(meant("Taken", "Damage taken")), right, y + 18.5, At::Right, 90.0);
        y += 27.0;
        let line = self.line();
        let met = self.met(who);
        if met.is_empty() {
            self.c.words(set(Face::Plain, 12.0, p.faint), tr("No fights this round."), x + self.wide / 2.0, y + 17.0, At::Middle, right - left);
        }
        let may = r.players[who].you || self.d.lobby_fights;
        for f in met {
            let hot = Hot::Fight(f.key());
            let row = [x + 6.0, y, self.wide - 12.0, line];
            let open = may || r.players[f.b].you;
            if open && self.is(hot) {
                self.c.rect(row, 4.0, p.over);
            }
            let base = y + line / 2.0 + 4.5;
            let tints = tints(p, r, f.a, f.b);
            for (s, tint, at, from) in [(&f.out, tints[0], At::Left, left), (&f.into, tints[1], At::Right, right)] {
                let colour = if s.lost > 0 { tint } else { p.faint };
                let wide = self.c.words(set(if s.killed { Face::Strong } else { Face::Plain }, 13.0, colour), &s.lost.to_string(), from, base, at, 34.0);
                let said = match () {
                    _ if s.killed => tr("Killed"),
                    _ if s.assist => tr("Assist"),
                    _ if s.downed => tr("Knocked down"),
                    _ => "",
                };
                let from = if at == At::Left { from + wide.max(24.0) + 6.0 } else { from - wide.max(24.0) - 6.0 };
                self.c.words(small(colour), &up(said), from, base - 0.5, at, 62.0);
            }
            let icon = 17.0 * p.icons;
            let from = x + self.wide / 2.0 - 62.0;
            kit::operator(&mut self.c, p, &r.players[f.b].operator, from, y + (line - icon) / 2.0, icon);
            let you = r.players[f.b].you;
            let (_, sign) = self.v.named(&mut self.c, r, f.b, set(if you { Face::Strong } else { Face::Plain }, 12.0, p.text), from + icon + 7.0, base, At::Left, 104.0);
            if open {
                self.hot(row, hot);
            }
            if let Some(s) = sign {
                self.hot(s, Hot::Sign(f.b));
            }
            y += line;
        }
    }
}

// ---- tooltips ----

/// What a tooltip says of whatever the pointer is on, if there is more to say than is seen.
/// `groups` are the hits that share a dot.
pub fn tip(v: &View, hot: Hot, groups: &[Vec<usize>]) -> Option<Tip> {
    let r = v.report()?;
    let d = &v.cfg.detail;
    let p = v.pal;
    Some(match hot {
        Hot::Earlier => Tip::new(tr("The round before")),
        Hot::Later => Tip::new(tr("The round after")),
        Hot::Hide => Tip::new(tr("Close")).note(tr("It stays closed for this round.")),
        Hot::Shut => Tip::new(tr("Close")),
        Hot::Pin => Tip::new(tr("Let go of it")),
        Hot::Back => Tip::new(tr("Back to the player")),
        Hot::Head(n) => {
            let (_, name, about) = HEADS[n];
            let about = match n {
                2 => tr("How often they hit the other team, and how often they were hit."),
                4 => tr("Of this round."),
                5 => tr("A dash where the game didn't tell."),
                _ => tr(about),
            };
            Tip::new(tr(name)).note(about)
        }
        Hot::Sign(who) => Tip::new(v.name(r, who)).note(tr("Currently using Padloom")),
        Hot::Fact(n) => {
            let all = facts(v, r);
            let f = all.get(n)?;
            let who = f.by.map(|b| v.name(r, b));
            let what = match (&who, f.of) {
                (Some(a), Some(b)) => format!("{a}, {}", v.name(r, b)),
                (Some(a), None) => a.clone(),
                _ => String::new(),
            };
            Tip::new(&f.what).line(if f.of.is_some() { tr("Players") } else { meant("Player", "Player name") }, what).line(tr("Result"), &f.said).line(tr("Clock"), f.clock.map(kit::clock).unwrap_or_default())
        }
        Hot::Other => {
            let me = r.me()?;
            let mut all: Vec<(String, u32)> = Vec::new();
            for h in r.hits.iter().filter(|h| h.of == me && (h.by.is_none() || h.by == Some(me))) {
                let name = if h.with.is_empty() { kind(h.how).to_string() } else { h.with.clone() };
                let name = if name.is_empty() { tr("Unknown").to_string() } else { name };
                match all.iter_mut().find(|a| a.0 == name) {
                    Some(a) => a.1 += h.lost,
                    None => all.push((name, h.lost)),
                }
            }
            all.into_iter().fold(Tip::new(tr("Everything else that hurt you")), |t, (n, l)| t.line(n, l.to_string()))
        }
        Hot::Gun(first) => {
            let Open::Fight(k) = v.open? else { return None };
            let f = r.fight(k)?;
            let (side, who) = if first { (&f.out, f.a) } else { (&f.into, f.b) };
            let parts = r.players[who].guns.iter().find(|g| g.0 == side.with).map(|g| g.1.clone())?;
            if parts.is_empty() {
                return None;
            }
            Tip::new(&side.with).note(parts)
        }
        Hot::Zone(first, z) if d.body_tips => {
            // Of a fight only its own hits; of a player the whole round's.
            let hits: Vec<usize> = match v.open? {
                Open::Fight(k) => {
                    let f = r.fight(k)?;
                    if first { f.out.hits } else { f.into.hits }
                }
                Open::Player(who) => (0..r.hits.len()).filter(|&n| if first { r.hits[n].by == Some(who) && r.hits[n].of != who && r.foes(who, r.hits[n].of) } else { r.hits[n].of == who }).collect(),
            };
            let hits: Vec<&Hit> = hits.into_iter().map(|n| &r.hits[n]).filter(|h| h.zone == Some(z)).collect();
            let one = hits.first()?;
            let mut with: Vec<&str> = hits.iter().map(|h| h.with.as_str()).filter(|w| !w.is_empty()).collect();
            with.dedup();
            let mut how: Vec<&str> = hits.iter().map(|h| kind(h.how)).collect();
            how.dedup();
            let mut times: Vec<String> = hits.iter().filter_map(|h| h.clock).map(kit::clock).collect();
            times.dedup();
            let more = times.len().saturating_sub(4);
            times.truncate(4);
            let times = times.join(", ") + &if more > 0 { format!(" +{more}") } else { String::new() };
            let mates = one.by.is_some_and(|b| r.players[b].mate);
            let end = hits.iter().find_map(|h| ended(r, h));
            Tip { tint: Some(p.side(mates)), ..Tip::new(tr(z.name())) }
                .line(tr("Hits"), hits.len().to_string())
                .line(tr("Damage"), hits.iter().map(|h| h.lost).sum::<u32>().to_string())
                .line(tr("Weapon"), with.join(", "))
                .line(tr("Source"), how.join(", "))
                .line(tr("Clock"), times)
                .note(end.unwrap_or_default())
        }
        Hot::Dot(n) | Hot::Row(n) if d.graph_tips => {
            let group = groups.iter().find(|g| matches!(hot, Hot::Dot(_)) && g.contains(&n)).cloned().unwrap_or_else(|| vec![n]);
            let h = r.hits.get(n)?;
            let last = &r.hits[*group.last()?];
            let who = |p: Option<usize>| p.map(|p| v.name(r, p)).unwrap_or_default();
            let part = {
                let mut parts: Vec<&str> = group.iter().filter_map(|&n| r.hits[n].zone).map(|z| tr(z.name())).collect();
                parts.dedup();
                parts.join(", ")
            };
            let lost: u32 = group.iter().map(|&n| r.hits[n].lost).sum();
            let end = group.iter().find_map(|&n| ended(r, &r.hits[n]));
            let first = &r.hits[group[0]];
            Tip { tint: h.by.map(|b| p.side(r.players[b].mate)), ..Tip::new(if group.len() > 1 { crate::tf!("{} hits at once", group.len()) } else { crate::tf!("{} damage", lost) }) }
                .line(tr("By"), who(h.by))
                .line(tr("On"), who(Some(h.of)))
                .line(tr("Damage"), if group.len() > 1 { lost.to_string() } else { String::new() })
                .line(tr("Weapon"), &h.with)
                .line(tr("Source"), kind(h.how))
                .line(tr("Region"), part)
                .line(tr("Distance"), h.far.map(|m| crate::tf!("{} m", format!("{m:.0}"))).unwrap_or_default())
                .line(tr("Health"), format!("{} \u{203a} {}", first.before(), last.left))
                .line(tr("Clock"), h.clock.map(kit::clock).unwrap_or_default())
                .note(end.unwrap_or_default())
        }
        _ => return None,
    })
}

/// What a hit put an end to.
fn ended(r: &Report, h: &Hit) -> Option<String> {
    let near = |d: &Did| d.of == Some(h.of) && (d.when - h.when).abs() <= 400;
    let you = r.players[h.of].you;
    let said = match () {
        _ if h.left == 0 && r.kills.iter().any(|k| k.of == h.of) => Some(if you { tr("This hit killed you.") } else { tr("This hit killed them.") }),
        _ if r.downs.iter().any(near) => Some(if you { tr("This hit knocked you down.") } else { tr("This hit knocked them down.") }),
        _ if h.lying => Some(if you { tr("You were already down.") } else { tr("They were already down.") }),
        _ => None,
    };
    said.map(str::to_string)
}

/// The key of a fight as it is listed, whichever of the two it is told of.
pub fn same(a: Key, b: Key) -> bool {
    a == b || (a.a, a.b) == (b.b, b.a)
}
