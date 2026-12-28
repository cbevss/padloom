//! The damage report as it is drawn: its title and pages, your fights a row each, everybody's
//! round, and how the round went. What opens beside it is in `closer`.

use super::facts::{Fight, How, Key, Moment, Report, Side, What, Why, moments};
use crate::lang::{meant, tr};
use crate::siege::body::{self, Zone};
use crate::siege::cfg::{By, Cfg, Sort};
use crate::siege::ink::{At, Face, Ink, Set, set};
use crate::siege::kit::{self, Area, Pal, Scroll, Sheet, Way, up};
use crate::siege::sign;
use crate::siege::names::{self, Kin};

/// What the mouse can be on, on the report and on what is open beside it.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Hot {
    /// Nothing but the panel itself; by its title it can be dragged.
    Panel,
    Move,
    Rounds,
    Round(usize),
    Earlier,
    Later,
    Hide,
    Tab(usize),
    Fight(Key),
    Player(usize),
    /// A heading of the players' figures.
    Head(usize),
    Other,
    /// Padloom's sign beside a player's name.
    Sign(usize),
    /// A fact of the round, by its place among them.
    Fact(usize),
    // On what is open beside the report.
    Back,
    Pin,
    Shut,
    /// A part of a body: the first one's or the other's.
    Zone(bool, Zone),
    /// A hit, by its place in the round's list: a dot of the chart, or a line under it.
    Dot(usize),
    Row(usize),
    Gun(bool),
}

/// Which of the round's things is open beside the report.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Open {
    Fight(Key),
    Player(usize),
}

impl Hot {
    pub fn opens(self) -> Option<Open> {
        match self {
            Hot::Fight(k) => Some(Open::Fight(k)),
            Hot::Player(p) => Some(Open::Player(p)),
            _ => None,
        }
    }
}

/// Everything both panels are drawn from.
pub struct View<'a> {
    pub cfg: &'a Cfg,
    pub pal: &'a Pal,
    /// The rounds there are, without what isn't to be shown.
    pub rounds: &'a [Report],
    pub picked: usize,
    pub tab: usize,
    pub list: bool,
    pub scroll: f32,
    pub over: Option<Hot>,
    pub open: Option<Open>,
    pub pinned: bool,
    /// How high it may get, in its own measure.
    pub room: f32,
    /// The mouse can reach it.
    pub reach: bool,
    /// The mouse was taken from the game for it.
    pub taken: bool,
    /// The key that brings it up.
    pub key: &'a str,
    /// The profiles of those who are using Padloom right now, and how bright their sign is.
    pub here: &'a [String],
    pub beat: f32,
    /// On a page, where there is nothing to hide it from.
    pub within: bool,
}

impl<'a> View<'a> {
    pub fn report(&self) -> Option<&'a Report> {
        self.rounds.get(self.picked)
    }

    /// What a player is called here.
    pub fn name(&self, r: &Report, who: usize) -> String {
        let p = &r.players[who];
        match () {
            _ if p.you => meant("You", "You, the player").to_string(),
            _ if !self.cfg.detail.names && !p.operator.is_empty() => kit::calm(&p.operator),
            _ => names::said(self.cfg, &p.name, &p.operator, Kin::of(p.you, p.mate)),
        }
    }

    pub fn signed(&self, r: &Report, who: usize) -> bool {
        let (p, c) = (&r.players[who], &self.cfg.presence);
        let whose = if p.you { c.own } else if p.mate { c.mates } else { c.foes };
        c.on && c.report && whose && !(self.cfg.hide.streamer && c.streamer_hide) && !p.id.is_empty() && self.here.iter().any(|h| *h == p.id)
    }

    /// Writes a name, with Padloom's sign after it if they are using it. Says how wide it came
    /// out, and where the sign is.
    pub fn named(&self, c: &mut Ink, r: &Report, who: usize, how: Set, x: f32, y: f32, at: At, room: f32) -> (f32, Option<[f32; 4]>) {
        let name = self.name(r, who);
        if !self.signed(r, who) {
            return (c.words(how, &name, x, y, at, room), None);
        }
        let extra = sign::wide(&self.cfg.presence, how.size);
        let (wide, from) = match at {
            At::Right => {
                let wide = c.words(how, &name, x - extra, y, At::Right, room - extra);
                (wide, x - extra)
            }
            _ => {
                let wide = c.words(how, &name, x, y, At::Left, room - extra);
                (wide, x + wide)
            }
        };
        let place = sign::draw(c, &self.cfg.presence, how.size, [from, y - how.size * 0.34], self.beat);
        (wide + extra, Some(place))
    }
}

pub struct Drawn {
    pub sheet: Sheet<Hot>,
    /// How high the page is, and how much of it shows.
    pub all: f32,
    pub seen: f32,
}

pub const PAD: f32 = 12.0;
const TITLE: f32 = 40.0;
const TABS: f32 = 66.0;
const LABELS: f32 = 28.0;
const FOOT: f32 = 30.0;
const LINE: f32 = 26.0;

pub const LABEL: f32 = 10.0;

/// A heading of the players' figures: what stands over it, in full, and what it means.
pub const HEADS: [(&str, &str, &str); 6] = [
    ("Dmg", "Damage dealt", "To the other team."),
    ("Taken", "Damage taken", "From anybody and anything."),
    ("Hits", "Hits dealt and taken", ""),
    ("HS", "Headshots", "Hits to the head."),
    ("K/D/A", "Kills, deaths and assists", ""),
    ("HP", "Health at the end of the round", ""),
];

/// The fights as your page lists them.
pub fn listed(v: &View, r: &Report) -> Vec<Fight> {
    let c = &v.cfg.report;
    let mut all = r.fights();
    all.retain(|f| f.out.lost + f.into.lost > 0 || f.out.killed || f.into.killed);
    if c.empty && c.assists {
        all.extend(r.helped());
        all.sort_by_key(|f| f.from);
    }
    order(c.sort, &mut all);
    all
}

fn order(by: Sort, all: &mut [Fight]) {
    match by {
        Sort::Order => {}
        Sort::Newest => all.reverse(),
        Sort::Most => all.sort_by_key(|f| std::cmp::Reverse(f.out.lost + f.into.lost)),
    }
}

/// The other players' fights are only there where they are asked for.
fn others(v: &View, r: &Report) -> Vec<Fight> {
    let mut all = r.everybodys();
    if !v.cfg.detail.lobby {
        all.retain(|f| r.players[f.a].you || r.players[f.b].you);
    }
    if !v.cfg.report.friendly {
        all.retain(|f| r.foes(f.a, f.b));
    }
    order(v.cfg.report.sort, &mut all);
    all
}

/// The players of a team, the one who did the most first.
fn team(r: &Report, mate: bool) -> Vec<usize> {
    let mut all: Vec<usize> = (0..r.players.len()).filter(|&p| r.players[p].mate == mate).collect();
    all.sort_by_key(|&p| std::cmp::Reverse(r.tally(p).dealt));
    all
}

/// Which fight opens by itself when a round comes up.
pub fn first_open(cfg: &Cfg, r: &Report) -> Option<Open> {
    use crate::siege::cfg::Opens;
    let all = r.fights();
    let f = match cfg.report.opens {
        Opens::Nothing => None,
        Opens::Newest => all.last(),
        Opens::Fatal => all.iter().find(|f| f.into.killed),
    };
    f.filter(|_| cfg.detail.expand).map(|f| Open::Fight(f.key()))
}

struct Page<'a> {
    v: &'a View<'a>,
    p: &'a Pal,
    r: &'a Report,
    c: Ink,
    x: f32,
    wide: f32,
    hots: Vec<(Area, Hot)>,
    /// What scrolls is only there inside of this.
    part: Option<[f32; 4]>,
}

pub fn draw(v: &View, scale: f32) -> Option<Drawn> {
    let r = v.report()?;
    let (cfg, pal) = (v.cfg, v.pal);
    let wide = cfg.looks.report_wide;
    let grow = pal.larger.max(1.0);
    let edge = pal.edge();
    let line = (LINE * pal.rows * grow).round() + pal.gap;
    let row = row_high(v, r);
    let top = TABS + if v.tab == 0 { LABELS } else { 0.0 };

    let fights = if v.tab == 0 { listed(v, r) } else { Vec::new() };
    let lobby = if v.tab == 1 { others(v, r) } else { Vec::new() };
    let round = if v.tab == 2 { Some(Went::of(v, r)) } else { None };
    let all = match v.tab {
        0 if fights.is_empty() => 60.0 + if r.other() > 0 { LINE } else { 0.0 },
        0 => row * fights.len() as f32 + if r.other() > 0 { LINE } else { 0.0 },
        1 => lobby_high(v, r, &lobby, line),
        _ => round.as_ref().map_or(0.0, |w| w.high(line)),
    };
    let most = (v.room - 2.0 * edge - top - FOOT).max(80.0);
    let most = if v.tab == 0 { most.min(row * cfg.detail.most + 1.0) } else { most };
    let seen = all.min(most);
    let high = top + seen + FOOT;
    let list = TITLE + 26.0 * v.rounds.len() as f32 + 14.0;
    let c = pal.ink(wide + 2.0 * edge, high.max(if v.list { list } else { 0.0 }) + 2.0 * edge, scale);
    let mut p = Page { v, p: pal, r, c, x: edge, wide, hots: Vec::new(), part: None };
    let panel = [edge, edge, wide, high];
    pal.ground(&mut p.c, panel, pal.back);
    p.hot(panel, Hot::Panel);
    if v.reach && cfg.touch.marker {
        p.c.frame(panel, pal.round, 1.0, pal.accent, 0.55);
    }
    p.top(edge);
    let page = [edge, edge + top, wide, seen];
    p.part = Some(page);
    p.c.within(Some(page));
    let y = edge + top - v.scroll;
    match v.tab {
        0 => p.fights(&fights, y, row),
        1 => p.lobby(&lobby, y, line),
        _ => {
            if let Some(w) = &round {
                p.round(w, y, line);
            }
        }
    }
    Scroll { at: v.scroll }.bar(&mut p.c, pal, page, all);
    p.part = None;
    p.c.within(None);
    p.foot(edge + top + seen);
    if v.list {
        p.list(edge);
    }
    Some(Drawn { sheet: Sheet::of(p.c, panel, p.hots), all, seen })
}

fn row_high(v: &View, r: &Report) -> f32 {
    let bodies = v.cfg.detail.bodies && r.zones();
    let high = match () {
        _ if v.cfg.detail.compact => 34.0,
        _ if bodies => 54.0f32.max(12.0 + 42.0 * v.cfg.detail.body_size),
        _ => 46.0,
    };
    (high * v.pal.rows * v.pal.larger.max(1.0)).round() + v.pal.gap
}

fn lobby_high(v: &View, r: &Report, fights: &[Fight], line: f32) -> f32 {
    let teams = [true, false].iter().filter(|m| r.players.iter().any(|p| p.mate == **m)).count() as f32;
    let players = teams * (line + 4.0) + line * r.players.len() as f32;
    if v.cfg.detail.lobby_by == By::Player {
        let under: usize = (0..r.players.len()).map(|p| fights.iter().filter(|f| f.a == p || f.b == p).count()).sum();
        return players + line * under as f32 + 8.0;
    }
    players + if fights.is_empty() { 8.0 } else { line + 8.0 + line * fights.len() as f32 + 6.0 }
}

const fn small(colour: [u8; 3]) -> Set {
    set(Face::Strong, LABEL, colour).apart(0.3)
}

impl Page<'_> {
    fn hot(&mut self, at: [f32; 4], what: Hot) {
        let [mut l, mut t, mut r, mut b] = [at[0], at[1], at[0] + at[2], at[1] + at[3]];
        if let Some([x, y, w, h]) = self.part {
            (l, t, r, b) = (l.max(x), t.max(y), r.min(x + w), b.min(y + h));
        }
        if l < r && t < b {
            self.hots.push(([l, t, r, b].map(|v| (v * self.c.scale).round() as i32), what));
        }
    }

    fn over(&self, h: Hot) -> bool {
        self.v.over == Some(h)
    }

    /// Whether a line is the one pointed at, or the one that is open.
    fn lit(&self, h: Hot) -> bool {
        self.over(h) || h.opens().is_some_and(|o| self.v.open == Some(o))
    }

    /// The title, the round it is about, and the three pages.
    fn top(&mut self, y: f32) {
        let (x, p) = (self.x, self.p);
        let (left, right) = (x + PAD, x + self.wide - PAD);
        self.hot([x, y, self.wide, TITLE], Hot::Move);
        // From the right: away with it, a round later, the round, and one earlier.
        let shut = [right - 20.0, y + 9.0, 22.0, 22.0];
        if !self.v.within {
            let over = self.over(Hot::Hide);
            if over {
                self.c.tint(shut, 5.0, p.lit, p.head);
            }
            kit::cross(&mut self.c, shut[0] + 11.0, shut[1] + 11.0, 3.6, if over { p.text } else { p.faint });
            self.hot(shut, Hot::Hide);
        }
        let word = set(Face::Plain, 13.0, p.soft);
        let named = crate::tf!("Round {}", self.r.number + 1);
        let wide = (self.c.wide(word, &named) + 34.0).max(78.0);
        let mut end = if self.v.within { right } else { shut[0] - 4.0 };
        if self.v.rounds.len() > 1 {
            for (what, way, there) in [(Hot::Later, Way::Right, self.v.picked + 1 < self.v.rounds.len()), (Hot::Earlier, Way::Left, self.v.picked > 0)] {
                let at = if what == Hot::Later { [end - 18.0, y + 8.0, 18.0, 24.0] } else { [end - wide - 2.0 - 18.0, y + 8.0, 18.0, 24.0] };
                let over = there && self.over(what);
                if over {
                    self.c.tint(at, 5.0, p.lit, p.head);
                }
                kit::bracket(&mut self.c, at[0] + 9.0, at[1] + 12.0, way, if over { p.text } else if there { p.soft } else { p.lit });
                if there {
                    self.hot(at, what);
                }
                if what == Hot::Later {
                    end = at[0] - 2.0;
                }
            }
        }
        let button = [end - wide, y + 8.0, wide, 24.0];
        let open = self.v.list || self.over(Hot::Rounds);
        self.c.tint(button, 5.0, if open { p.lit } else { p.raised }, p.head);
        self.c.words(Set { colour: if open { p.text } else { p.soft }, ..word }, &named, button[0] + 10.0, y + 24.5, At::Left, wide - 28.0);
        kit::bracket(&mut self.c, button[0] + wide - 13.0, y + 20.0, Way::Down, if open { p.text } else { p.faint });
        self.hot(button, Hot::Rounds);
        let taken = if self.v.rounds.len() > 1 { button[0] - 20.0 } else { button[0] };
        self.c.words(set(Face::Title, 18.0, p.text), tr("Damage report"), left, y + 26.0, At::Left, taken - left - 6.0);

        let each = (right - left - 6.0) / 3.0;
        for (n, what) in [tr("Your fights"), tr("Whole lobby"), meant("Round", "Round, how it went")].into_iter().enumerate() {
            let at = [left - 1.0 + (each + 4.0) * n as f32, y + TITLE, each, 24.0];
            let (chosen, over) = (self.v.tab == n, self.over(Hot::Tab(n)));
            self.c.tint(at, 5.0, if chosen { p.chosen } else if over { p.lit } else { p.raised }, p.head);
            let how = set(Face::Strong, 10.5, if chosen || over { p.text } else { p.soft }).apart(0.3);
            self.c.words(how, &up(what), at[0] + each / 2.0, y + TITLE + 16.0, At::Middle, each - 8.0);
            self.hot(at, Hot::Tab(n));
        }
    }

    fn foot(&mut self, y: f32) {
        let (x, p) = (self.x, self.p);
        self.c.hair(x, y, self.wide, p.hair);
        self.hot([x, y, self.wide, FOOT], Hot::Move);
        let mut end = x + self.wide - PAD;
        end -= self.c.words(small(p.soft), "PADLOOM", end, y + 19.0, At::Right, 80.0) + 8.0;
        if !self.v.key.is_empty() {
            let key = set(Face::Plain, 10.5, p.soft);
            let wide = self.c.wide(key, self.v.key).min(90.0) + 12.0;
            self.c.tint([end - wide, y + 7.0, wide, 16.0], 4.0, p.raised, p.head);
            self.c.words(key, self.v.key, end - wide / 2.0, y + 18.8, At::Middle, wide - 8.0);
            end -= wide + 8.0;
        }
        let expand = self.v.cfg.detail.expand;
        let mouse = self.v.cfg.keys.mouse.as_ref().map(|k| k.label());
        let (takes, back) = (mouse.as_ref().map(|k| crate::tf!("{} for the mouse", k)), mouse.as_ref().map(|k| crate::tf!("{} to go back to the game", k)));
        let hint = match () {
            _ if self.v.taken && back.is_some() => back.as_deref().unwrap_or_default(),
            _ if !expand => "",
            _ if self.v.pinned => tr("Pinned. Click it again to let go"),
            _ if !self.v.reach => match self.v.cfg.touch.reach {
                crate::siege::cfg::Reach::Never => "",
                _ => takes.as_deref().unwrap_or(tr("Use the pointer for more")),
            },
            _ if self.v.tab == 0 => tr("Hover a fight for the breakdown"),
            _ if self.v.tab == 1 => tr("Hover a player or a fight"),
            _ => "",
        };
        self.c.words(set(Face::Plain, 11.5, p.faint), hint, x + PAD, y + 19.0, At::Left, end - x - PAD);
    }

    /// The rounds to choose from, the last one first.
    fn list(&mut self, y: f32) {
        let p = self.p;
        let Some(button) = self.hots.iter().find(|h| h.1 == Hot::Rounds).map(|h| h.0.map(|v| v as f32 / self.c.scale)) else { return };
        let n = self.v.rounds.len();
        let (right, wide) = (button[2], 170.0f32);
        let at = [right - wide, y + 34.0, wide, 26.0 * n as f32 + 8.0];
        // Whatever lies under it can't be reached.
        let keep = |h: &Hot| matches!(h, Hot::Rounds | Hot::Hide | Hot::Panel);
        self.hots.retain(|h| keep(&h.1));
        self.c.shade(at, 6.0, 10.0, 0.45);
        self.c.rect(at, 6.0, p.raised);
        self.c.frame(at, 6.0, 1.0, kit::mix(p.hair, [255; 3], 0.2), p.border);
        self.hot(at, Hot::Panel);
        for k in 0..n {
            let row = [at[0] + 4.0, at[1] + 4.0 + 26.0 * (n - 1 - k) as f32, at[2] - 8.0, 26.0];
            let r = &self.v.rounds[k];
            let (chosen, over) = (k == self.v.picked, self.over(Hot::Round(k)));
            if over {
                self.c.rect(row, 4.0, p.lit);
            }
            let words = set(if chosen { Face::Strong } else { Face::Plain }, 13.0, if chosen || over { p.text } else { p.soft });
            self.c.words(words, &crate::tf!("Round {}", r.number + 1), row[0] + 10.0, row[1] + 17.5, At::Left, 84.0);
            if let Some(won) = r.won {
                self.c.words(set(Face::Plain, 11.5, p.side(won)), if won { tr("Won") } else { tr("Lost") }, row[0] + row[2] - 10.0, row[1] + 17.0, At::Right, 60.0);
            }
            self.hot(row, Hot::Round(k));
        }
    }

    // ---- your fights ----

    fn fights(&mut self, fights: &[Fight], mut y: f32, row: f32) {
        let (r, p, x, c) = (self.r, self.p, self.x, self.v.cfg);
        let (left, right, middle) = (x + PAD, x + self.wide - PAD, x + self.wide / 2.0);
        let top = self.part.map_or(y, |a| a[1]);
        // The headings stay where they are while the rows go by under them.
        let part = self.part.take();
        self.c.within(None);
        let side = set(Face::Strong, 10.0, p.soft).apart(0.2);
        let a = self.c.words(Set { colour: p.team[0], ..side }, &up(tr("Outgoing")), left, top - 11.0, At::Left, 100.0);
        let b = self.c.words(Set { colour: p.team[1], ..side }, &up(tr("Incoming")), right, top - 11.0, At::Right, 100.0);
        if let Some(share) = r.converted() {
            let said = format!("{share}%  {}", up(tr("dmg converted")));
            self.c.words(side, &said, middle, top - 11.0, At::Middle, self.wide - 2.0 * PAD - 2.0 * a.max(b) - 12.0);
        }
        self.c.hair(x, top - 1.0, self.wide, p.hair);
        self.part = part;
        self.c.within(part);
        if fights.is_empty() {
            self.c.words(set(Face::Plain, 13.0, p.faint), tr("You had no fights this round."), middle, y + 34.0, At::Middle, self.wide - 2.0 * PAD);
            y += 60.0;
        }
        for (n, f) in fights.iter().enumerate() {
            if n > 0 {
                self.c.hair(x, y, self.wide, p.hair);
            }
            self.fight(f, y + if n > 0 { 1.0 } else { 0.0 }, row - if n > 0 { 1.0 } else { 0.0 }, c);
            y += row;
        }
        if r.other() > 0 {
            self.c.hair(x, y, self.wide, p.hair);
            let at = [x, y, self.wide, LINE];
            if self.over(Hot::Other) {
                self.c.rect(at, 0.0, p.over);
            }
            self.c.words(set(Face::Plain, 11.5, p.soft), tr("Everything else that hurt you"), left, y + 17.0, At::Left, self.wide - 80.0);
            self.c.words(set(Face::Figures, 14.0, p.team[1]), &r.other().to_string(), right, y + 17.5, At::Right, 50.0);
            self.hot(at, Hot::Other);
        }
    }

    /// One fight: what you did on the left, what they did on the right, and who they were.
    fn fight(&mut self, f: &Fight, y: f32, high: f32, c: &Cfg) {
        let (r, p, x) = (self.r, self.p, self.x);
        let (middle, more) = (x + self.wide / 2.0, (self.wide - 368.0) / 2.0);
        let hot = Hot::Fight(f.key());
        let (d, mate) = (&c.detail, !r.foes(f.a, f.b));
        let bodies = d.bodies && !d.compact && r.zones();
        let lit = self.lit(hot) && f.of > 0;
        if lit {
            self.c.tint([x, y, self.wide, high], 0.0, kit::mix(p.panel, p.lit, 0.62 * c.looks.hover.min(1.6)), 1.0);
        }
        let mid = y + high / 2.0;
        for (side, yours) in [(&f.out, true), (&f.into, false)] {
            let who = if yours { f.b } else { f.a };
            let tint = p.side(yours || mate);
            // Out from the middle on both sides alike.
            let out = |far: f32| if yours { middle - far - more } else { middle + far + more };
            let said = self.outcome(f, side, yours, mate, who);
            let size = if d.compact { 18.0 } else { 23.0 };
            let number = set(Face::Strong, size, if side.lost > 0 { tint } else { p.faint });
            let two = !said.is_empty() && !d.compact;
            if d.values {
                self.c.words(number, &side.lost.to_string(), out(151.0), mid + size * 0.36 - if two { 6.5 } else { 0.0 }, At::Middle, 66.0);
            } else if d.counts {
                self.c.words(set(Face::Strong, 13.0, if side.hits.is_empty() { p.faint } else { tint }), &crate::tf!("{}×", side.hits.len()), out(151.0), mid + 4.0 - if two { 6.5 } else { 0.0 }, At::Middle, 66.0);
            }
            if two {
                let said = up(&said);
                let how = self.c.snug(small(if side.killed || side.assist || side.downed { tint } else { p.faint }), &said, 58.0);
                self.c.words(how, &said, out(151.0), mid + 15.5, At::Middle, 62.0);
            }
            if bodies {
                let tall = 42.0 * d.body_size;
                let marks = r.marks(side);
                let from = [out(90.0) - tall * body::FIELD[0] / body::FIELD[1] / 2.0, mid - tall / 2.0];
                body::draw(&mut self.c, p, &marks, from, tall, tint, d.shade, None);
                // How often each part was hit, beside that part.
                if d.limb_counts && d.counts {
                    let mut thirds = [0u32; 3];
                    marks.there().iter().for_each(|(z, l)| thirds[z.third()] += l.hits);
                    for (k, n) in thirds.into_iter().enumerate().filter(|t| t.1 > 0) {
                        self.c.words(set(Face::Strong, 11.0, tint), &n.to_string(), out(109.0), mid + ([-0.36, -0.06, 0.30][k] * tall) + 4.0, At::Middle, 22.0);
                    }
                }
            } else if d.counts && d.values && !side.hits.is_empty() {
                self.c.words(set(Face::Plain, 11.0, p.soft), &crate::tf!("{}×", side.hits.len()), out(108.0), mid + 4.0, At::Middle, 30.0);
            }
        }
        // Who it was, with what: from the operator's icon on.
        let mut from = middle - if bodies { 73.0 } else { 88.0 } - more;
        let end = middle + if bodies { 74.0 } else { 88.0 } + more;
        let time = f.clock.filter(|_| c.report.times).map(kit::clock);
        if d.op_icons {
            let side = (if d.compact { 22.0 } else { 28.0 }) * p.icons;
            let up = if time.is_some() && !d.compact { 6.0 } else { 0.0 };
            kit::operator(&mut self.c, p, &r.players[f.b].operator, from, mid - side / 2.0 - up, side);
            if let Some(t) = time.as_ref().filter(|_| !d.compact) {
                self.c.words(set(Face::Plain, 10.0, p.faint), t, from + side / 2.0, mid + side / 2.0 + 5.5, At::Middle, 34.0);
            }
            from += side + 7.0;
        }
        let room = end - from;
        let main = if f.out.lost > 0 || f.into.lost == 0 { &f.out } else { &f.into };
        let whose = if f.out.lost > 0 || f.into.lost == 0 { f.a } else { f.b };
        let with = if main.with.is_empty() && main.headshot { tr("Headshot").to_string() } else { main.with.clone() };
        let with = if with.is_empty() && f.of == 0 { tr("Without a hit").to_string() } else { with };
        let one = d.compact || with.is_empty() || !(d.gun_names || d.gun_icons);
        let (_, sign) = self.v.named(&mut self.c, r, f.b, set(Face::Strong, 13.0, p.text), from, mid + if one { 4.5 } else { -3.0 }, At::Left, room);
        if !one {
            let mut at = from;
            if d.gun_icons
                && let Some(kind) = kit::gun(&with)
            {
                at += kit::draw_gun(&mut self.c, kind, at, mid + 9.5, 0.82 * p.guns, p.text) + 5.0;
            }
            if d.gun_names {
                self.c.words(set(Face::Plain, 10.5, p.soft), &with, at, mid + 13.0, At::Left, end - at);
            }
        }
        let _ = whose;
        if f.of > 0 && d.expand {
            self.hot([x, y, self.wide, high], hot);
        }
        if let Some(at) = sign {
            self.hot(at, Hot::Sign(f.b));
        }
    }

    /// What stands under the damage: what came of it, or else the health that was left.
    fn outcome(&self, f: &Fight, side: &Side, yours: bool, mate: bool, who: usize) -> String {
        let (r, c) = (self.r, &self.v.cfg.report);
        let traded = |k: usize| c.trades && r.trades().iter().any(|t| t.fell == k);
        match () {
            _ if side.killed && yours && c.kills => if side.headshot && c.headshots { tr("Headshot").into() } else { tr("Killed").into() },
            _ if side.killed && !yours && c.deaths => if traded(who) { tr("Traded").into() } else { tr("Killed you").into() },
            _ if side.killed => String::new(),
            _ if side.lost > 0 && mate => tr("Teammate").into(),
            _ if side.assist && c.assists => tr("Assist").into(),
            _ if side.downed && c.downs => tr("Knocked down").into(),
            _ if c.left && side.lost > 0 => r.left(who, f.to).filter(|l| *l > 0).map_or(String::new(), |l| crate::tf!("{} HP left", l)),
            _ => String::new(),
        }
    }

    // ---- everybody ----

    fn lobby(&mut self, fights: &[Fight], mut y: f32, line: f32) {
        let (r, p, x) = (self.r, self.p, self.x);
        let (left, right) = (x + PAD, x + self.wide - PAD);
        // Where each figure stands, from the right.
        let ends = [right - 172.0, right - 136.0, right - 88.0, right - 68.0, right - 27.0, right];
        for mate in [true, false] {
            let team = team(r, mate);
            if team.is_empty() {
                continue;
            }
            let base = y + line / 2.0 + 6.0;
            let sum: u32 = team.iter().map(|&w| r.tally(w).dealt).sum();
            let head = tr(if mate { "Your team" } else { "Enemy team" });
            let used = self.c.words(set(Face::Strong, 12.0, p.side(mate)), head, left, base, At::Left, 110.0);
            self.c.words(set(Face::Plain, 11.0, p.faint), &sum.to_string(), left + used + 7.0, base, At::Left, 40.0);
            for (n, at) in ends.into_iter().enumerate() {
                let hot = Hot::Head(n);
                let how = set(Face::Plain, 10.5, if self.over(hot) { p.text } else { p.faint });
                let wide = self.c.words(how, tr(HEADS[n].0), at, base, At::Right, 44.0);
                self.hot([at - wide - 3.0, base - 12.0, wide + 6.0, 17.0], hot);
            }
            y += line + 4.0;
            for who in team {
                self.player(who, y, line, &ends);
                y += line;
                if self.v.cfg.detail.lobby_by == By::Player {
                    // Their own fights, as they saw them.
                    for f in fights.iter().filter(|f| f.a == who || f.b == who) {
                        let own = if f.a == who { f.clone() } else { Fight { a: f.b, b: f.a, out: f.into.clone(), into: f.out.clone(), ..f.clone() } };
                        self.line(&own, y, line, true);
                        y += line;
                    }
                }
            }
        }
        if self.v.cfg.detail.lobby_by == By::Player || fights.is_empty() {
            return;
        }
        y += 8.0;
        self.c.hair(x, y - 2.0, self.wide, p.hair);
        let base = y + line / 2.0 + 5.0;
        self.c.words(set(Face::Strong, 12.0, p.soft), tr("Every fight"), left, base, At::Left, 150.0);
        self.c.words(set(Face::Plain, 11.0, p.faint), &fights.len().to_string(), right, base, At::Right, 40.0);
        y += line;
        for f in fights {
            self.line(f, y, line, false);
            y += line;
        }
    }

    fn player(&mut self, who: usize, y: f32, line: f32, ends: &[f32; 6]) {
        let (r, p, x) = (self.r, self.p, self.x);
        let (left, hot) = (x + PAD, Hot::Player(who));
        let (you, d) = (r.players[who].you, &self.v.cfg.detail);
        let row = [x + 6.0, y, self.wide - 12.0, line - p.gap.min(4.0)];
        let opens = d.expand && (you || d.lobby && d.lobby_sums);
        if opens && self.lit(hot) {
            self.c.rect(row, 4.0, kit::mix(p.panel, p.lit, 0.62 * self.v.cfg.looks.hover.min(1.6)));
        } else if you {
            self.c.rect(row, 4.0, p.you);
        }
        let base = y + line / 2.0 + 4.5;
        let mut from = left;
        if d.op_icons {
            let side = 19.0 * p.icons;
            kit::operator(&mut self.c, p, &r.players[who].operator, from, y + (line - side) / 2.0, side);
            from += side + 7.0;
        }
        let t = r.tally(who);
        let colour = if t.died { p.faint } else { p.text };
        let (_, sign) = self.v.named(&mut self.c, r, who, set(if you { Face::Strong } else { Face::Plain }, 12.5, colour), from, base, At::Left, ends[0] - 28.0 - from);
        let left_over = if t.died { Some(0) } else { r.players[who].left };
        let said = [
            (t.dealt.to_string(), t.dealt > 0, true),
            (t.taken.to_string(), t.taken > 0, false),
            (format!("{}/{}", t.hits, t.hits_taken), t.hits + t.hits_taken > 0, false),
            (if r.zones() { t.heads.to_string() } else { "\u{2013}".into() }, t.heads > 0, false),
            (format!("{}/{}/{}", t.kills, t.died as u32, t.assists), t.kills > 0, t.kills > 0),
            (left_over.map_or("\u{2013}".into(), |l| l.to_string()), left_over.is_some_and(|l| l > 0), false),
        ];
        for ((said, some, main), at) in said.into_iter().zip(ends) {
            let colour = if !some { p.faint } else if main { p.text } else { p.soft };
            self.c.words(set(if main { Face::Strong } else { Face::Plain }, 12.0, colour), &said, *at, base, At::Right, 44.0);
        }
        if opens {
            self.hot(row, hot);
        }
        if let Some(at) = sign {
            self.hot(at, Hot::Sign(who));
        }
    }

    /// A fight on one line: who on the left, whom on the right, what each did to the other.
    fn line(&mut self, f: &Fight, y: f32, line: f32, under: bool) {
        let (r, p, x, d) = (self.r, self.p, self.x, &self.v.cfg.detail);
        let hot = Hot::Fight(f.key());
        let row = [x + 6.0, y, self.wide - 12.0, line - p.gap.min(4.0)];
        let yours = r.players[f.a].you || r.players[f.b].you;
        let opens = d.expand && (yours || d.lobby && d.lobby_fights);
        if opens && self.lit(hot) {
            self.c.rect(row, 4.0, kit::mix(p.panel, p.lit, 0.62 * self.v.cfg.looks.hover.min(1.6)));
        }
        let (base, icon) = (y + line / 2.0 + 4.5, 16.0 * p.icons);
        let middle = x + self.wide / 2.0 + 14.0;
        if let Some(t) = f.clock.filter(|_| self.v.cfg.report.times) {
            self.c.words(set(Face::Plain, 11.0, p.faint), &kit::clock(t), x + PAD + if under { 26.0 } else { 0.0 }, base, At::Left, 32.0);
        }
        self.c.stroke(&[[middle - 3.0, y + line / 2.0], [middle + 3.0, y + line / 2.0]], 1.1, p.faint);
        for (who, side, against, first) in [(f.a, &f.out, &f.into, true), (f.b, &f.into, &f.out, false)] {
            let out = |far: f32| if first { middle - far } else { middle + far };
            let at = if first { At::Right } else { At::Left };
            let tint = if side.lost == 0 { p.faint } else { p.side(r.players[who].mate) };
            let said = if d.values { side.lost.to_string() } else { crate::tf!("{}×", side.hits.len()) };
            self.c.words(set(if side.killed { Face::Strong } else { Face::Plain }, 13.0, tint), &said, out(9.0), base, at, 30.0);
            let from = if first { out(38.0) - icon } else { out(38.0) };
            if d.op_icons {
                kit::operator(&mut self.c, p, &r.players[who].operator, from, y + (line - icon) / 2.0, icon);
            }
            // Whoever fell is dim, with a cross.
            let fell = against.killed;
            let how = set(if r.players[who].you { Face::Strong } else { Face::Plain }, 12.0, if fell { p.faint } else { p.text });
            let at_x = out(38.0 + icon + 6.0);
            let edge = if first { at_x - x - PAD - 34.0 - if under { 26.0 } else { 0.0 } } else { x + self.wide - PAD - at_x };
            let room = edge - if fell { 12.0 } else { 0.0 };
            let (wide, sign) = if under && first { (0.0, None) } else { self.v.named(&mut self.c, r, who, how, at_x, base, at, room) };
            if fell && !(under && first) {
                let k = if first { at_x - wide - 8.0 } else { at_x + wide + 8.0 };
                kit::cross(&mut self.c, k, y + line / 2.0 + 0.5, 2.6, p.team[1]);
            }
            if let Some(s) = sign {
                self.hot(s, Hot::Sign(who));
            }
        }
        if opens {
            // Under the signs, which are smaller.
            let k = self.hots.iter().rposition(|h| !matches!(h.1, Hot::Sign(_))).map_or(0, |k| k + 1);
            let before = self.hots.len();
            self.hot(row, hot);
            if self.hots.len() > before {
                let new = self.hots.pop().unwrap();
                self.hots.insert(k, new);
            }
        }
    }

    // ---- the round ----

    fn round(&mut self, w: &Went, mut y: f32, line: f32) {
        let (r, p, x) = (self.r, self.p, self.x);
        let (left, right, middle) = (x + PAD, x + self.wide - PAD, x + self.wide / 2.0);
        // Who won it, and how.
        y += 10.0;
        let head = match r.won {
            Some(true) => tr("Your team won"),
            Some(false) => tr("The other team won"),
            None => tr("Round over"),
        };
        let tint = r.won.map_or(p.text, |w| p.side(w));
        let used = self.c.words(set(Face::Title, 16.0, tint), head, left, y + 15.0, At::Left, 220.0);
        if let Some(why) = &w.why {
            self.c.words(set(Face::Plain, 12.0, p.soft), why, left + used + 8.0, y + 14.5, At::Left, right - left - used - 8.0);
        }
        self.c.words(set(Face::Plain, 11.5, p.faint), &w.sub, left, y + 32.0, At::Left, right - left);
        y += WON;
        // What each team did, and whose part of it was how large.
        for (n, side) in w.teams.iter().enumerate() {
            let tint = p.team[n];
            let base = y + 12.0;
            self.c.words(set(Face::Strong, 11.5, tint), tr(if n == 0 { "Your team" } else { "Enemy team" }), left, base, At::Left, 90.0);
            self.c.words(set(Face::Strong, 13.0, p.text), &side.dealt.to_string(), right, base, At::Right, 60.0);
            let say = [crate::tf!("{} hits", side.hits), crate::tf!("{} kills", side.kills), crate::tf!("{} alive", side.alive)].join("   ");
            self.c.words(set(Face::Plain, 11.0, p.faint), &say, right - 46.0, base, At::Right, right - left - 150.0);
            let most = w.teams.iter().map(|t| t.dealt).max().unwrap_or(0).max(1) as f32;
            let long = (right - left) * side.dealt as f32 / most;
            let mut from = left;
            self.c.rect([left, y + 19.0, right - left, 7.0], 2.0, p.raised);
            for (k, &(who, dealt)) in side.each.iter().enumerate() {
                let wide = long * dealt as f32 / side.dealt.max(1) as f32;
                let hot = Hot::Player(who);
                let shade = kit::mix(p.deep[n], tint, 0.75 - 0.15 * k as f32);
                self.c.rect([from, y + 19.0, (wide - 1.5).max(0.5), 7.0], 1.5, if self.lit(hot) { p.text } else { shade });
                self.hot([from, y + 15.0, wide, 14.0], hot);
                from += wide;
            }
            y += TEAM;
        }
        // What stands out, two to a line.
        let half = (right - left - 6.0) / 2.0;
        for (n, f) in w.facts.iter().enumerate() {
            let at = [left + (half + 6.0) * (n % 2) as f32, y + (FACT + 5.0) * (n / 2) as f32, half, FACT];
            let hot = Hot::Fact(n);
            self.c.rect(at, 4.0, if self.over(hot) { p.lit } else { kit::mix(p.panel, p.raised, 0.8) });
            self.c.words(set(Face::Plain, 10.0, p.faint), &f.what, at[0] + 8.0, at[1] + 13.0, At::Left, half - 50.0);
            if let Some(t) = f.clock.filter(|_| self.v.cfg.report.times) {
                self.c.words(set(Face::Plain, 10.0, p.faint), &kit::clock(t), at[0] + half - 8.0, at[1] + 13.0, At::Right, 36.0);
            }
            let from = at[0] + 8.0;
            let mut used = 0.0;
            if let Some(who) = f.by {
                used = self.v.named(&mut self.c, r, who, set(Face::Strong, 12.0, p.side(r.players[who].mate)), from, at[1] + 28.5, At::Left, if f.of.is_some() { half / 2.0 - 16.0 } else { half - 16.0 - if f.said.is_empty() { 0.0 } else { 50.0 } }).0;
            }
            if let Some(of) = f.of {
                kit::bracket(&mut self.c, from + used + 8.0, at[1] + 24.5, Way::Right, p.faint);
                self.v.named(&mut self.c, r, of, set(Face::Plain, 12.0, p.side(r.players[of].mate)), from + used + 16.0, at[1] + 28.5, At::Left, half - used - 32.0);
            } else {
                self.c.words(set(if f.by.is_some() { Face::Plain } else { Face::Strong }, 12.0, if f.by.is_some() { p.soft } else { p.text }), &f.said, from + used + if used > 0.0 { 6.0 } else { 0.0 }, at[1] + 28.5, At::Left, half - used - 22.0);
            }
            self.hot(at, hot);
        }
        y += (FACT + 5.0) * w.facts.len().div_ceil(2) as f32 + 6.0;
        self.c.hair(x, y - 2.0, self.wide, p.hair);
        if w.moments.is_empty() {
            self.c.words(set(Face::Plain, 13.0, p.faint), tr("Nobody was hit this round."), middle, y + 28.0, At::Middle, self.wide - 2.0 * PAD);
        }
        for m in &w.moments {
            self.moment(m, y, line);
            y += line;
        }
    }

    fn moment(&mut self, m: &Moment, y: f32, line: f32) {
        let (r, p, x) = (self.r, self.p, self.x);
        let (middle, base) = (x + self.wide / 2.0 + 16.0, y + line / 2.0 + 4.5);
        let (by, of, main) = match &m.what {
            What::Kill { by, of, .. } => (*by, Some(*of), true),
            What::Hits { by, of, .. } => (*by, Some(*of), false),
            What::Down { by, of } | What::Up { by, of } => (*by, Some(*of), false),
            What::Plant { by } | What::Disable { by } => (*by, None, true),
        };
        let hot = by.zip(of).and_then(|(by, of)| {
            let yours = r.players[by].you || r.players[of].you;
            let d = &self.v.cfg.detail;
            // The fight this was part of.
            let k = r.between(by, of).into_iter().find(|f| m.when >= f.from - 200 && m.when <= f.to + 1000)?;
            (d.expand && (yours || d.lobby && d.lobby_fights)).then_some(Hot::Fight(k.key()))
        });
        let row = [x + 6.0, y, self.wide - 12.0, line - p.gap.min(4.0)];
        if hot.is_some_and(|h| self.lit(h)) {
            self.c.rect(row, 4.0, p.over);
        }
        if let Some(t) = m.clock.filter(|_| self.v.cfg.report.times) {
            self.c.words(set(Face::Plain, 11.5, p.faint), &kit::clock(t), x + PAD, base, At::Left, 36.0);
        }
        for (who, first) in [(by, true), (of, false)] {
            let Some(who) = who else { continue };
            let out = |far: f32| if first { middle - far } else { middle + far };
            let side = 17.0 * p.icons;
            kit::operator(&mut self.c, p, &r.players[who].operator, if first { out(54.0) - side } else { out(54.0) }, y + (line - side) / 2.0, side);
            let colour = if main || r.players[who].you { p.side(r.players[who].mate) } else { p.soft };
            let at = out(54.0 + side + 6.0);
            let room = if first { at - x - PAD - 34.0 } else { x + self.wide - PAD - at };
            self.v.named(&mut self.c, r, who, set(if main { Face::Strong } else { Face::Plain }, 12.0, colour), at, base, if first { At::Right } else { At::Left }, room);
        }
        let plain = set(Face::Plain, 10.5, p.soft);
        match &m.what {
            What::Kill { with, headshot, .. } => {
                let aim = if *headshot && self.v.cfg.report.headshots { 13.0 } else { 0.0 };
                let with = if with.is_empty() { tr("Killed") } else { with };
                let wide = self.c.wide(plain, with).min(98.0 - aim);
                let from = middle - (wide + aim) / 2.0;
                self.c.words(plain, with, from, base - 0.5, At::Left, 98.0 - aim);
                if aim > 0.0 {
                    kit::aim(&mut self.c, from + wide + 9.0, y + line / 2.0, p.text);
                }
            }
            What::Hits { lost, with, how, .. } => {
                let number = set(Face::Strong, 12.0, p.soft);
                let what = if matches!(how, How::Shot | How::Melee | How::Unknown) || with.is_empty() { tr("damage") } else { with };
                let lost = lost.to_string();
                let first = self.c.wide(number, &lost);
                let rest = self.c.wide(plain, what).min(92.0 - first);
                let from = middle - (first + 4.0 + rest) / 2.0;
                self.c.words(number, &lost, from, base, At::Left, 40.0);
                self.c.words(Set { colour: p.faint, ..plain }, what, from + first + 4.0, base - 0.5, At::Left, 94.0 - first);
            }
            other => {
                let said = match other {
                    What::Down { .. } => tr("Knocked down"),
                    What::Up { .. } => tr("Back up"),
                    What::Plant { .. } => tr("Planted the defuser"),
                    _ => tr("Disabled the defuser"),
                };
                let long = matches!(other, What::Plant { .. } | What::Disable { .. });
                self.c.words(Set { colour: if long { p.text } else { p.soft }, ..plain }, said, if long { middle - 46.0 } else { middle }, base - 0.5, if long { At::Left } else { At::Middle }, if long { 190.0 } else { 100.0 });
            }
        }
        if let Some(h) = hot {
            self.hot(row, h);
        }
    }
}

const WON: f32 = 44.0;
const TEAM: f32 = 36.0;
const FACT: f32 = 36.0;

/// What a team did in a round.
struct Part {
    dealt: u32,
    hits: usize,
    kills: u32,
    alive: usize,
    each: Vec<(usize, u32)>,
}

/// Something that stands out: what, by whom, on whom or in words, and when.
pub struct Fact {
    pub what: String,
    pub by: Option<usize>,
    pub of: Option<usize>,
    pub said: String,
    pub clock: Option<i64>,
}

/// The round as its page tells it.
struct Went {
    why: Option<String>,
    sub: String,
    teams: [Part; 2],
    facts: Vec<Fact>,
    moments: Vec<Moment>,
}

/// What stands out in a round, as far as it is known.
pub fn facts(v: &View, r: &Report) -> Vec<Fact> {
    let c = &v.cfg.report;
    let fact = |what: &str, by: Option<usize>, of: Option<usize>, clock: Option<i64>| Fact { what: tr(what).to_string(), by, of, said: String::new(), clock };
    let mut all = Vec::new();
    let foes = |by: Option<usize>, of: usize| by.is_some_and(|by| r.foes(by, of));
    if let Some(k) = r.kills.iter().find(|k| foes(k.by, k.of)) {
        all.push(fact("Opening kill", k.by, Some(k.of), k.clock));
    }
    if let Some(h) = r.hits.iter().find(|h| foes(h.by, h.of)) {
        all.push(fact("First damage", h.by, Some(h.of), h.clock));
    }
    if let Some(k) = r.kills.last().filter(|k| r.kills.len() > 1 && k.by.is_some()) {
        all.push(fact("Last kill", k.by, Some(k.of), k.clock));
    }
    if let Some((who, against)) = r.clutch() {
        all.push(Fact { said: format!("1v{against}"), ..fact("Clutch", Some(who), None, None) });
    }
    if let Some(d) = &r.planted {
        all.push(fact("Defuser planted", d.by, None, d.clock));
    }
    if let Some(d) = &r.disabled {
        all.push(fact("Defuser disabled", d.by, None, d.clock));
    }
    if c.trades {
        let mut trades = r.trades();
        trades.sort_by_key(|t| t.after);
        if let Some(t) = trades.first() {
            all.push(Fact { said: String::new(), what: if trades.len() == 1 { tr("Trade").into() } else { crate::tf!("Fastest of {} trades", trades.len()) }, by: Some(t.by), of: Some(t.on), clock: r.kills.iter().find(|k| k.of == t.on).and_then(|k| k.clock) });
        }
    }
    let heads: u32 = (0..r.players.len()).map(|p| r.tally(p).heads).sum();
    if c.headshots && r.zones() {
        let hits: u32 = (0..r.players.len()).map(|p| r.tally(p).hits).sum();
        all.push(Fact { said: crate::tf!("{} of {} hits", heads, hits), ..fact("Headshots", None, None, None) });
    }
    all
}

impl Went {
    fn of(v: &View, r: &Report) -> Went {
        let part = |mate: bool| {
            let each: Vec<(usize, u32)> = team(r, mate).into_iter().map(|p| (p, r.tally(p).dealt)).filter(|p| p.1 > 0).collect();
            let all: Vec<_> = (0..r.players.len()).filter(|&p| r.players[p].mate == mate).map(|p| r.tally(p)).collect();
            Part { dealt: each.iter().map(|e| e.1).sum(), hits: all.iter().map(|t| t.hits as usize).sum(), kills: all.iter().map(|t| t.kills).sum(), alive: all.iter().filter(|t| !t.died).count(), each }
        };
        // The defuser is planted by the attackers and disabled by the defenders.
        let attackers_won = r.won.zip(r.attack).map(|(w, a)| w == a);
        let why = r.why.map(|w| {
            match w {
                Why::Kills => tr("by elimination"),
                Why::Goal if attackers_won == Some(true) => tr("by the defuser"),
                Why::Goal => tr("by disabling the defuser"),
                Why::Time => tr("as time ran out"),
            }
            .to_string()
        });
        let side = r.attack.map(|a| if a { tr("You attacked") } else { tr("You defended") }.to_string());
        let long = r.long.map(|l| crate::tf!("{} played", format!("{}:{:02}", l / 60_000, l / 1000 % 60)));
        let sub = side.into_iter().chain(Some(r.map.clone()).filter(|m| !m.is_empty())).chain(long).collect::<Vec<_>>().join("   ");
        let mut moments = moments(r);
        // Small hits of others don't tell how the round went.
        if moments.len() > 40 {
            moments.retain(|m| !matches!(m.what, What::Hits { by, of, lost, .. } if lost < 10 && !r.players[of].you && by.is_none_or(|b| !r.players[b].you)));
        }
        Went { why, sub, teams: [part(true), part(false)], facts: facts(v, r), moments }
    }

    fn high(&self, line: f32) -> f32 {
        10.0 + WON + 2.0 * TEAM + (FACT + 5.0) * self.facts.len().div_ceil(2) as f32 + 6.0 + (line * self.moments.len() as f32).max(44.0) + 6.0
    }
}
