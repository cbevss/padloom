//! The scoreboard as it is drawn: the bar on top with its two pages, the two teams with their
//! score at the side and a row for each player, between them the rounds and the averages, the
//! operators that are out in a panel at its side, and a line at the bottom. What opens over it
//! is in `details`, the words of its tooltips in `tips`.
//!
//! The measures are those of the design, 1218 by 764 with everything on it.

use super::columns::{self, Figure, Place};
use super::rules::{self, Standing};
use super::{Game, LOBBY, Out, Row, Sheet, known};
use crate::fights::Why;
use crate::lang::{meant, tr};
use crate::siege::cfg::{Cfg, Col, Hold, Native, Playlist, Reach, Rgb};
use crate::siege::ink::{At, Colour, Face, Ink, Set, set};
use crate::siege::kit::{self, Area, Pal, Sheet as Drawn, Way, mix, up};
use crate::siege::sign;
use crate::siege::names::{self, Kin};

/// Something to do about a player, on their details.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Act {
    Copy,
    Damage,
    Fights,
}

/// What the mouse can be on. Players go by who they are, not by the row they are in.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Hot {
    /// Nothing but the panel itself; by its top it can be dragged.
    Panel,
    Move,
    Tab(bool),
    Menu,
    Choice(usize),
    Head(Col),
    Row(u64),
    /// Their operator or picture, which has the operators they played.
    Face(u64),
    Name(u64),
    Met(u64),
    Party(u64),
    Slot(u64),
    Sign(u64),
    /// That what they do to their own team comes back to them.
    Reversed(u64),
    /// A figure, and which of the two where there are two in one column.
    Cell(u64, Col, u8),
    Side(usize),
    Round(usize),
    Standing,
    Gold,
    Average(usize),
    /// What the places go by where everybody plays for themselves.
    Places,
    /// Which side is out, and the place.
    Ban(usize, usize),
    Credit,
    Id,
    // On a player's details.
    Card,
    Pin,
    Shut,
    Act(Act),
    /// A season's rank, an operator they like, one they played here, a round of the match.
    Season(usize),
    Liked(usize, usize),
    Played(usize),
    Each(usize),
}

/// Everything the board is drawn from. The rows are in order already.
pub struct View<'a> {
    pub cfg: &'a Cfg,
    pub pal: &'a Pal,
    pub sheet: Option<&'a Sheet>,
    pub career: bool,
    pub list: bool,
    pub playlist: Playlist,
    pub sort: Option<(Col, bool)>,
    pub over: Option<Hot>,
    /// Whose details are open.
    pub open: Option<u64>,
    /// The mouse can reach it.
    pub reach: bool,
    /// The mouse was taken from the game for it.
    pub taken: bool,
    /// The keys that bring it up and that let the mouse to it.
    pub key: &'a str,
    pub touch: &'a str,
    pub problem: Option<&'a str>,
    pub waiting: bool,
    /// The profiles of those who are using Padloom right now.
    pub here: &'a [String],
    /// It is a part of the application's page and not a panel of its own.
    pub within: bool,
    /// Whether a match is on, which there may be nothing of yet.
    pub playing: bool,
    /// Siege is running and keeps nothing a match could be seen by.
    pub without: bool,
    /// How much of a page it is to fill, in its own measure.
    pub room: Option<[f32; 2]>,
    /// How round the page's lower corners are.
    pub round: f32,
    /// The round whose damage report is being looked at.
    pub looked: Option<u32>,
}

/// Whether a click on a player leads to their profile: it does where there is a page for it, this
/// one or the application overlay. Without that a card with their details opens beside them.
pub fn leads(cfg: &Cfg, within: bool) -> bool {
    within || cfg.app.on
}

impl View<'_> {
    pub fn row(&self, key: u64) -> Option<(usize, &Row)> {
        let s = self.sheet?;
        s.teams.iter().enumerate().find_map(|(t, team)| Some((t, team.rows.iter().find(|r| r.key() == key)?)))
    }

    pub fn name(&self, r: &Row, team: usize) -> String {
        if r.you && r.name.is_empty() {
            return meant("You", "You, the player").to_string();
        }
        names::said(self.cfg, &r.name, &r.operator, Kin::of(r.you, team == 0))
    }

    /// Whether a click on a player leads to their profile, see `leads`.
    pub fn leads(&self) -> bool {
        leads(self.cfg, self.within)
    }

    /// Whether a player is using Padloom right now.
    pub fn signed(&self, r: &Row) -> bool {
        !r.id.is_empty() && self.here.iter().any(|h| h.eq_ignore_ascii_case(&r.id))
    }

    /// Whether something that is kept from those watching is.
    pub fn kept(&self, what: impl Fn(&crate::siege::cfg::Hide) -> bool) -> bool {
        self.cfg.hide.streamer && what(&self.cfg.hide)
    }
}

/// How a player was met before, as short as it can be said.
pub fn met(b: &known::Before) -> String {
    match (b.with, b.against, b.all) {
        (0, 0, 0) => String::new(),
        (0, 0, n) => crate::tf!("Played {}x before", n),
        (w, 0, _) => crate::tf!("Played {}x with", w),
        (0, a, _) => crate::tf!("Played {}x against", a),
        (w, a, _) => crate::tf!("Played {}x with, {}x against", w, a),
    }
}

/// Which playlist is meant where it is the match's own, if careers have it.
fn meant_by(p: Playlist, kind: &str) -> Playlist {
    match known::playlist_of(kind) {
        Some(n) if p == Playlist::Match => [Playlist::Flex, Playlist::Solo, Playlist::Legend, Playlist::Unranked, Playlist::Quick][n],
        _ => p,
    }
}

/// The playlists to choose from; the match's own only where it is none of the others.
fn choices(kind: &str) -> Vec<Playlist> {
    Playlist::ALL.iter().copied().filter(|p| *p != Playlist::Match || meant_by(*p, kind) == Playlist::Match).collect()
}

/// A playlist's name. The match's own is called what that is, where careers have it.
pub fn playlist(p: Playlist, kind: &str) -> &'static str {
    match meant_by(p, kind) {
        Playlist::Match => tr("Any playlist"),
        p => tr(Playlist::NAMES[p.place()]),
    }
}

/// A place as it is said: "1st", "2nd", and so on. Who has left has none.
pub fn place(n: u32) -> String {
    const PLACES: [&str; LOBBY] = ["1st", "2nd", "3rd", "4th", "5th", "6th", "7th", "8th", "9th", "10th"];
    match n.checked_sub(1) {
        None => "\u{2013}".into(),
        Some(k) => PLACES.get(k as usize).map_or_else(|| n.to_string(), |w| tr(w).to_string()),
    }
}

/// The colours of the board's own grounds: charcoal, a little apart from one another.
pub struct Tone {
    pub ground: Colour,
    pub bar: Colour,
    pub row: Colour,
    pub over: Colour,
    pub head: Colour,
    pub strip: Colour,
    pub hair: Colour,
    pub button: Colour,
    pub button_over: Colour,
    pub text: Colour,
    pub muted: Colour,
    pub quiet: Colour,
}

impl Tone {
    pub fn of(cfg: &Cfg, pal: &Pal) -> Tone {
        if cfg.looks.contrast {
            return Tone { ground: pal.panel, bar: [0; 3], row: [8, 8, 10], over: pal.lit, head: pal.raised, strip: [0; 3], hair: pal.hair, button: pal.raised, button_over: pal.lit, text: pal.text, muted: pal.soft, quiet: pal.faint };
        }
        Tone {
            ground: [0x16, 0x16, 0x18],
            bar: [0x14, 0x14, 0x16],
            row: [0x19, 0x19, 0x1A],
            over: mix([0x19, 0x19, 0x1A], [0x30, 0x31, 0x36], cfg.looks.hover.min(1.0)),
            head: [0x20, 0x20, 0x21],
            strip: [0x12, 0x12, 0x13],
            hair: [0x2B, 0x2C, 0x2F],
            button: [0x24, 0x24, 0x27],
            button_over: [0x34, 0x34, 0x38],
            text: pal.text,
            muted: mix(pal.soft, pal.text, 0.18),
            quiet: pal.soft,
        }
    }
}

pub const RAIL: f32 = 98.0;
pub const WIDE: f32 = 1174.0;
/// The panel of the bans sticks out so far at the side.
pub const OUT: f32 = 44.0;
const TOP: f32 = 51.0;
const HEAD: f32 = 40.0;
const STRIP: f32 = 94.0;
const FOOT: f32 = 39.0;
const PLAYERS: usize = 5;
/// The room the sign for reverse friendly fire takes after a name, by the size of its letters.
pub const REVERSED: f32 = 1.75;
/// On a page: how far the rows move together, how small the words get before they do, and how
/// large they get.
const TIGHT: f32 = 0.7;
const SMALL: f32 = 0.92;
const LARGE: f32 = 1.6;

/// The gold of a sorted column, and of a round that can win the match, are the settings' own.
const VICTORY: Colour = [0x71, 0xC7, 0xF2];
const DEFEAT: Colour = [0xFF, 0x85, 0x85];

/// Where everything stands on a board of these settings.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Plan {
    pub row: f32,
    /// The top of each team's panel, and how high they are. A free for all has the one.
    pub teams: [f32; 2],
    pub team: f32,
    pub strip: f32,
    pub foot: Option<f32>,
    pub high: f32,
    /// How wide all of it is, and how wide without the bans at the side.
    pub wide: f32,
    pub body: f32,
}

/// Where everything goes. Where it has a room to fill, the columns take up its width and the
/// rows its height.
pub fn plan(v: &View) -> Plan {
    let p = planned(v);
    let Some([wide, high]) = v.room else { return p };
    let row = ((high - p.high) / (2 * PLAYERS) as f32 + p.row).max(p.row * TIGHT);
    let more = (row - p.row) * PLAYERS as f32;
    if alone(v) {
        return Plan { row, team: p.team + 2.0 * more, strip: p.strip + 2.0 * more, foot: p.foot.map(|y| y + 2.0 * more), high: p.high + 2.0 * more, wide, body: wide, ..p };
    }
    Plan { row, teams: [p.teams[0], p.teams[1] + more], team: HEAD + row * PLAYERS as f32, strip: p.strip + more, foot: p.foot.map(|y| y + 2.0 * more), high: p.high + 2.0 * more, wide, body: wide - (p.wide - p.body) }
}

/// How large the board is drawn to fill so many dots, where one of its own measure is `unit`:
/// as large as all of it fits, up to where it would only be blown up. In a small window the
/// rows move together before the words get smaller.
pub fn zoom(v: &View, [wide, high]: [f32; 2], unit: f32) -> f32 {
    let p = planned(v);
    let [wide, high] = [wide, high].map(|v| v / unit);
    let fits = (wide / p.wide).min(high / p.high);
    if fits >= SMALL {
        return fits.min(LARGE);
    }
    let tight = (wide / (p.wide * 0.88)).min(high / (p.high - p.row * (1.0 - TIGHT) * (2 * PLAYERS) as f32));
    tight.min(SMALL).max(fits).max(0.6)
}

fn planned(v: &View) -> Plan {
    let c = v.cfg;
    let row = 50.0 * if c.board.compact { 0.84 } else { 1.0 } * v.pal.rows.clamp(0.7, 1.4);
    // Where the bottom line is turned off, the one that says whose the ranks are still stands.
    let foot = if c.board.footer { FOOT } else if owes(v) { 24.0 } else { 0.0 };
    if alone(v) {
        let team = HEAD + row * LOBBY as f32;
        let end = TOP + team;
        return Plan { row, teams: [TOP; 2], team, strip: end, foot: (foot > 0.0).then_some(end), high: end + foot, wide: WIDE, body: WIDE };
    }
    let rounds = v.sheet.is_none_or(|s| s.game == Game::Rounds);
    let team = HEAD + row * PLAYERS as f32;
    let strip = TOP + team;
    let below = strip + if rounds && (c.rounds.on || c.board.averages || c.board.number) { STRIP } else { 6.0 };
    let end = below + team;
    let bans = v.sheet.is_some_and(|s| s.bans.is_some()) && c.board.bans;
    Plan { row, teams: [TOP, below], team, strip, foot: (foot > 0.0).then_some(end), high: end + foot, wide: WIDE + if bans { OUT } else { 0.0 }, body: WIDE }
}

/// Whether it is a list of everybody, and not of two teams.
fn alone(v: &View) -> bool {
    v.sheet.is_some_and(|s| s.game == Game::Alone)
}

/// Whether anything on the board is stats.cc's, which is then said.
pub fn owes(v: &View) -> bool {
    v.sheet.is_some_and(|s| s.teams.iter().flat_map(|t| &t.rows).any(|r| r.career.is_some()))
}

/// The line words stand on for their middle to be there.
pub fn line(middle: f32, size: f32) -> f32 {
    middle + size * 0.355
}

/// A ground of so much, whatever was under it.
pub fn lay(c: &mut Ink, at: [f32; 4], colour: Colour, much: f32) {
    c.clear(at, 0.0);
    c.tint(at, 0.0, colour, much);
}

/// The dots an area takes up on the picture.
pub fn spot(c: &Ink, [x, y, w, h]: [f32; 4]) -> Area {
    let k = |v: f32, n: usize| (v * c.scale).round() as i32 + c.from[n];
    [k(x, 0), k(y, 1), k(x + w, 0), k(y + h, 1)]
}

/// Something to draw a panel with that has so much room around it.
pub fn paper(pal: &Pal, wide: f32, high: f32, edge: f32, scale: f32) -> Ink {
    let mut c = pal.ink(wide + 2.0 * edge, high + 2.0 * edge, scale);
    c.from = [(edge * scale).round() as i32; 2];
    c
}

pub(super) struct Hand<'a, 'v> {
    pub v: &'a View<'v>,
    pub c: Ink,
    pub t: Tone,
    pub hots: Vec<(Area, Hot)>,
    /// How wide the board is without the bans.
    pub wide: f32,
}

impl<'a, 'v> Hand<'a, 'v> {
    pub fn new(v: &'a View<'v>, c: Ink) -> Self {
        Hand { v, c, t: Tone::of(v.cfg, v.pal), hots: Vec::new(), wide: WIDE }
    }

    pub fn hot(&mut self, at: [f32; 4], what: Hot) {
        let a = spot(&self.c, at);
        self.hots.push((a, what));
    }

    pub fn over(&self, what: Hot) -> bool {
        self.v.over == Some(what)
    }

    /// Words with their middle on a line.
    pub fn say(&mut self, how: Set, text: &str, x: f32, y: f32, at: At, room: f32) -> f32 {
        self.c.words(how, text, x, line(y, how.size), at, room)
    }

    pub fn rank(&mut self, icon: Option<&'static str>, x: f32, y: f32, side: f32) -> bool {
        let side = side * self.v.pal.badges;
        let Some((name, png)) = icon.and_then(|n| Some((n, crate::ranks::art(n)?))) else { return false };
        let Some(a) = kit::picture(name, png, side * self.c.scale) else { return false };
        self.c.art(&a, x - side / 2.0, y - side / 2.0);
        true
    }

    /// A player's operator, or their picture where that isn't known, or nobody's. Who has left has
    /// the game's own sign for that instead.
    pub fn face(&mut self, r: &Row, x: f32, y: f32, side: f32) {
        let b = &self.v.cfg.board;
        let side = side * self.v.pal.icons;
        if r.gone {
            let was = std::mem::replace(&mut self.c.shows, 1.0);
            kit::unplugged(&mut self.c, x, y, side, self.t.muted);
            self.c.shows = was;
            return;
        }
        let at = [x - side / 2.0, y - side / 2.0];
        let was = self.c.shows;
        let dead = r.dead && b.fallen;
        if dead {
            self.c.shows = was * 0.6;
        }
        if b.ops && !r.operator.is_empty() && kit::icon(&r.operator, side * self.c.scale).is_some() {
            kit::operator(&mut self.c, self.v.pal, &r.operator, at[0], at[1], side);
        } else {
            self.picture(r, x, y, side);
        }
        self.c.shows = was;
        if dead {
            kit::cross_out(&mut self.c, at[0], at[1], side);
        }
    }

    pub fn picture(&mut self, r: &Row, x: f32, y: f32, side: f32) {
        let own = r.career.as_ref().filter(|_| self.v.cfg.board.avatars && !names::hidden(self.v.cfg, Kin::of(r.you, self.v.sheet.is_some_and(|s| s.teams[0].rows.iter().any(|o| o.key() == r.key())))));
        let [x, y] = [x - side / 2.0, y - side / 2.0];
        match own.and_then(|c| crate::avatars::art(&c.user, (side * self.c.scale).round() as u32, known::came)) {
            Some(a) => self.c.art(&a, x, y),
            None => kit::nobody(&mut self.c, self.v.pal, x, y, side),
        }
    }
}

/// Draws the board. With no match there is only a word about that.
pub fn draw(v: &View, scale: f32) -> Drawn<Hot> {
    let Some(sheet) = v.sheet else { return empty(v, scale) };
    let (cfg, pal, p) = (v.cfg, v.pal, plan(v));
    let edge = if v.within { 0.0 } else { pal.edge() };
    let mut c = paper(pal, p.wide, p.high, edge, scale);
    // Placed over Siege's own scoreboard it is solid, so that the two aren't read as one.
    let solid = if cfg.board.native == Native::Over && !v.within { 1.0 } else { pal.back };
    let main = [0.0, 0.0, p.body, p.high];
    if pal.shadow && !v.within {
        c.shade(main, pal.round, 12.0, 0.34);
    }
    let mut k = Hand::new(v, c);
    k.wide = p.body;
    // On a page it goes to the page's own edges, the bans with it.
    let saved = if v.within { k.c.corners([0.0, -v.round, p.wide, p.high + v.round], v.round) } else { k.c.corners(main, pal.round) };
    if p.wide > p.body {
        k.bans(sheet, &p, solid);
    }
    lay(&mut k.c, main, k.t.ground, solid);
    k.hot(main, Hot::Panel);
    k.bar(sheet, solid);
    if alone(v) {
        k.list(sheet, &p, solid);
    } else {
        for team in 0..2 {
            k.team(sheet, team, &p, solid);
        }
        k.strip(sheet, &p, solid);
    }
    if let Some(y) = p.foot {
        k.foot(sheet, y, p.high - y, solid);
    }
    k.c.round_off(saved);
    if !v.within {
        k.c.frame(main, pal.round, pal.line, mix(k.t.hair, [255; 3], 0.10), pal.border * 0.8);
    }
    if v.list {
        k.menu();
    }
    let Hand { c, hots, .. } = k;
    Drawn::of(c, [0.0, 0.0, p.wide, p.high], hots)
}

/// The most room there is for what is said in place of a match.
const SAYS: f32 = 560.0;

fn empty(v: &View, scale: f32) -> Drawn<Hot> {
    let edge = v.pal.edge();
    let (t, says) = (Tone::of(v.cfg, v.pal), match (v.playing, v.without) {
        (true, _) => tr("Waiting for the first round"),
        (_, true) => tr("Turn on Match Replay in Siege's options"),
        _ => tr("Game not detected"),
    });
    let how = set(Face::Strong, 16.0, t.text);
    let wide = v.pal.ink(1.0, 1.0, scale).wide(how, says).min(SAYS);
    let at = [0.0, 0.0, wide + 82.0, 64.0];
    let mut c = paper(v.pal, at[2], at[3], edge, scale);
    v.pal.ground(&mut c, at, v.pal.back.max(0.9));
    kit::logo(&mut c, 18.0, 16.0, 32.0);
    c.words(how, says, 62.0, 37.5, At::Left, SAYS);
    Drawn::of(c, at, vec![])
}

impl Hand<'_, '_> {
    fn bar(&mut self, s: &Sheet, solid: f32) {
        let (cfg, pal, v) = (self.v.cfg, self.v.pal, self.v);
        let (text, quiet, muted) = (self.t.text, self.t.quiet, self.t.muted);
        lay(&mut self.c, [0.0, 0.0, self.wide, TOP], self.t.bar, solid.max(pal.head));
        self.hot([0.0, 0.0, self.wide, TOP], Hot::Move);
        let mut x = 18.0;
        if !v.within {
            kit::logo(&mut self.c, 11.0, 8.0, 34.0);
            let wide = self.say(set(Face::Title, 18.5, text), "PADLOOM", 51.0, 26.0, At::Left, 120.0);
            x = (51.0 + wide + 22.0).max(159.0);
        }
        for career in [true, false] {
            let what = Hot::Tab(career);
            let on = v.career == career;
            let how = set(Face::Strong, 15.5, if on || self.over(what) { text } else { quiet });
            let word = up(if career { tr("Career") } else { tr("Scoreboard") });
            let wide = self.c.wide(how, &word);
            self.say(how, &word, x, 26.0, At::Left, 200.0);
            if on {
                self.c.rect([x, 48.0, wide, 2.0], 0.0, pal.accent);
            }
            self.hot([x - 9.0, 0.0, wide + 18.0, TOP], what);
            x += wide + 24.0;
        }
        let at = [x.max(if v.within { 0.0 } else { 385.0 }), 9.0, 176.0, 33.0];
        self.c.rect(at, 5.0, if v.list || self.over(Hot::Menu) { self.t.button_over } else { self.t.button });
        self.say(set(Face::Strong, 14.0, text), playlist(v.playlist, &s.kind), at[0] + 13.0, 25.5, At::Left, 138.0);
        kit::bracket(&mut self.c, at[0] + 160.0, 26.0, if v.list { Way::Up } else { Way::Down }, muted);
        self.hot(at, Hot::Menu);
        // The match in the corner at the right: what is played, as the game's own scoreboard has
        // it, and where. All of it is on one line and of one size, smaller only where the line
        // would be too long otherwise.
        let what = if s.game == Game::Rounds { s.mode.as_str() } else { "" };
        let mode = [(cfg.board.kind, s.called()), (cfg.board.mode, what)].into_iter().filter(|(on, w)| *on && !w.is_empty()).map(|(_, w)| up(tr(w))).collect::<Vec<_>>().join("   /   ");
        let map = if cfg.board.map { up(&s.map) } else { String::new() };
        let (mut r, room) = (self.wide - 16.0, self.wide - at[0] - at[2] - 36.0);
        let gap = if map.is_empty() || mode.is_empty() { 0.0 } else { 18.0 };
        let long = [&map, &mode].map(|w| self.c.wide(set(Face::Strong, 16.0, text), w)).iter().sum::<f32>();
        let size = 16.0 * ((room - gap) / long.max(1.0)).min(1.0);
        for (word, colour) in [(map, text), (mode, muted)].into_iter().filter(|w| !w.0.is_empty()) {
            r -= self.say(set(Face::Strong, size, colour), &word, r, 26.0, At::Right, room) + gap;
        }
    }

    fn menu(&mut self) {
        let from = self.hots.iter().find(|h| h.1 == Hot::Menu).map(|h| h.0).unwrap_or_default();
        let x = (from[0] - self.c.from[0]) as f32 / self.c.scale;
        let kind = self.v.sheet.map(|s| s.kind.clone()).unwrap_or_default();
        let (all, now) = (choices(&kind), meant_by(self.v.playlist, &kind));
        let high = all.len() as f32 * 33.0 + 8.0;
        let at = [x, 45.0, 196.0, high];
        // Nothing under the open list can be reached.
        self.hots.clear();
        self.hot([-OUT, -OUT, self.wide + 3.0 * OUT, 2000.0], Hot::Panel);
        if self.v.pal.shadow {
            self.c.shade(at, 6.0, 8.0, 0.45);
        }
        self.c.rect(at, 6.0, [0x1E, 0x1F, 0x22]);
        self.c.frame(at, 6.0, 1.0, [0x41, 0x42, 0x48], 1.0);
        for (row, p) in all.into_iter().enumerate() {
            let (n, on) = (p.place(), p == now);
            let r = [at[0] + 4.0, at[1] + 4.0 + 33.0 * row as f32, at[2] - 8.0, 33.0];
            if on || self.over(Hot::Choice(n)) {
                self.c.rect(r, 4.0, [0x30, 0x31, 0x35]);
            }
            self.say(set(Face::Strong, 14.0, if on { self.v.pal.accent } else { self.t.text }), playlist(p, &kind), r[0] + 9.0, r[1] + 16.0, At::Left, r[2] - 16.0);
            self.hot(r, Hot::Choice(n));
        }
    }

    /// A team: the score at the side, and the players.
    fn team(&mut self, s: &Sheet, team: usize, p: &Plan, solid: f32) {
        let (v, cfg) = (self.v, self.v.cfg);
        let (top, t) = (p.teams[team], &s.teams[team]);
        let attacks = s.attack.map(|a| a == (team == 0));
        let deep = v.pal.deep[team];
        lay(&mut self.c, [0.0, top, RAIL, p.team], deep, solid);
        self.hot([0.0, top, RAIL, p.team], Hot::Side(team));
        if cfg.board.sides
            && let Some(attacks) = attacks
        {
            self.c.within(Some([0.0, top, RAIL, p.team]));
            emblem(&mut self.c, attacks, if attacks { RAIL / 2.0 } else { 34.0 }, top + p.team - 58.0);
            self.c.within(None);
            let word = if attacks { tr("ATK") } else { tr("DEF") };
            self.say(set(Face::Strong, 13.0, mix(deep, [255; 3], 0.82)), word, RAIL / 2.0, top + 28.0, At::Middle, 84.0);
        }
        if cfg.board.scores {
            // As large as there is room for: kills get into two and three figures.
            let (word, full) = (t.score.to_string(), set(Face::Strong, 88.0, [0xF3, 0xF4, 0xF7]));
            let size = 88.0 * (76.0 / self.c.wide(full, &word).max(1.0)).min(1.0);
            self.c.words(set(Face::Strong, size, [0xF3, 0xF4, 0xF7]), &word, RAIL / 2.0, line(top + p.team / 2.0 - 2.0, size) + 1.0, At::Middle, 96.0);
        }
        if cfg.board.away {
            let w = rules::way([t.score, s.teams[1 - team].score], s.rounds);
            let word = match (w.standing, w.need[0]) {
                (Standing::Won, _) => tr("Won").to_string(),
                (Standing::Lost, _) => tr("Lost").to_string(),
                (Standing::Drawn, _) => meant("Draw", "A match that ended level").to_string(),
                _ if s.over => String::new(),
                (_, Some(1)) => tr("1 win away").to_string(),
                (_, Some(n)) => crate::tf!("{} wins away", n),
                _ => String::new(),
            };
            self.say(set(Face::Strong, 13.0, mix(deep, [255; 3], 0.91)), &word, RAIL / 2.0, top + p.team - 27.0, At::Middle, 90.0);
        }
        let ahead = s.teams[team].score > s.teams[1 - team].score;
        if cfg.board.leading && ahead {
            self.c.rect([RAIL - 3.0, top, 3.0, p.team], 0.0, v.pal.accent);
        }
        let (places, best) = self.headings(s, top, solid);
        for n in 0..PLAYERS {
            let y = top + HEAD + p.row * n as f32;
            self.line(s, t.rows.get(n), team, [RAIL, y, self.wide - RAIL, p.row], &places, &best, solid);
        }
    }

    /// A free for all: everybody in one list, and beside each the place they are in.
    fn list(&mut self, s: &Sheet, p: &Plan, solid: f32) {
        let (v, top) = (self.v, p.teams[0]);
        lay(&mut self.c, [0.0, top, RAIL, HEAD], self.t.head, solid.max(v.pal.head));
        self.say(set(Face::Plain, 13.0, self.t.muted), &up(meant("Place", "Place in a free for all")), RAIL / 2.0, top + HEAD / 2.0, At::Middle, RAIL - 8.0);
        self.hot([0.0, top, RAIL, HEAD], Hot::Places);
        let (places, best) = self.headings(s, top, solid);
        let rows = &s.teams[1].rows;
        for n in 0..LOBBY {
            let (r, y) = (rows.get(n), top + HEAD + p.row * n as f32);
            self.line(s, r, 1, [RAIL, y, self.wide - RAIL, p.row], &places, &best, solid);
            let yours = r.is_some_and(|r| r.you) && v.cfg.board.you_lit;
            let ground = if yours { v.pal.deep[0] } else if r.is_some_and(|r| self.lit(r.key())) { self.t.over } else { self.t.bar };
            lay(&mut self.c, [0.0, y, RAIL, p.row], ground, solid);
            self.c.rect([0.0, y + p.row - 1.0, RAIL, 1.0], 0.0, self.t.hair);
            let Some(r) = r else { continue };
            let colour = match r.place {
                0 => self.t.quiet,
                1 => v.pal.accent,
                _ if yours || r.place <= 3 => self.t.text,
                _ => self.t.muted,
            };
            self.say(set(Face::Title, 23.0 * (p.row / 50.0).min(1.0), colour), &place(r.place), RAIL / 2.0, y + (p.row - 1.0) / 2.0, At::Middle, RAIL - 12.0);
            self.hot([0.0, y, RAIL, p.row], Hot::Row(r.key()));
        }
    }

    /// The headings of a table, with where its columns are and what is the best in each.
    fn headings(&mut self, s: &Sheet, top: f32, solid: f32) -> (Vec<Place>, Vec<(Col, f64)>) {
        let (v, cfg) = (self.v, self.v.cfg);
        let wide = self.wide - RAIL;
        let places = if v.career || s.game == Game::Rounds { columns::places(cfg, v.career, wide, v.room.is_some()) } else { columns::without_rounds(cfg, wide) };
        lay(&mut self.c, [RAIL, top, self.wide - RAIL, HEAD], self.t.head, solid.max(v.pal.head));
        let sorted = v.sort.unwrap_or((if s.game == Game::Alone { Col::Kills } else { Col::Score }, true));
        for at in &places {
            let (l, r) = (RAIL + at.l, RAIL + at.r);
            let what = Hot::Head(at.what);
            if self.over(what) {
                self.c.rect([l + 1.0, top + 3.0, r - l - 2.0, HEAD - 6.0], 4.0, [0x2E, 0x2F, 0x33]);
            }
            let on = sorted.0 == at.what && (v.sort.is_some() || !v.career);
            let how = set(Face::Plain, 13.0, if on { self.t.text } else { self.t.muted });
            let (x, side) = if at.what == Col::Name { (RAIL + 68.0, At::Left) } else { ((l + r) / 2.0, At::Middle) };
            let word = up(columns::heading(at.what));
            // A long word is written smaller before it is cut short.
            let room = r - l - 4.0;
            let wide = self.c.wide(how, &word);
            let how = if wide > room { Set { size: (13.0 * room / wide).max(9.0), ..how } } else { how };
            self.say(how, &word, x, top + HEAD / 2.0, side, room);
            if on {
                let x = if at.what == Col::Name { x + 5.0 } else { x };
                let y = top + 32.0;
                let tip: [[f32; 3]; 3] = if sorted.1 { [[-4.0, -2.0, 0.0], [4.0, -2.0, 0.0], [0.0, 2.0, 0.0]] } else { [[-4.0, 2.0, 0.0], [4.0, 2.0, 0.0], [0.0, -2.0, 0.0]] };
                self.c.shape(&tip, x, y, 1.0, v.pal.accent);
            }
            self.hot([l, top, r - l, HEAD], what);
        }
        let best = if cfg.board.best { bests(s, &places) } else { Vec::new() };
        (places, best)
    }

    /// The row of a player, or an empty one.
    #[allow(clippy::too_many_arguments)]
    fn line(&mut self, s: &Sheet, r: Option<&Row>, team: usize, at: [f32; 4], places: &[Place], best: &[(Col, f64)], solid: f32) {
        match r {
            Some(r) => self.player(s, r, team, at, places, best, solid),
            None => lay(&mut self.c, at, self.t.row, solid),
        }
        self.c.rect([at[0], at[1] + at[3] - 1.0, at[2], 1.0], 0.0, self.t.hair);
    }

    /// Whether the pointer is on a player's row, or what opens for it is open.
    fn lit(&self, key: u64) -> bool {
        let on = matches!(self.v.over, Some(Hot::Row(k) | Hot::Face(k) | Hot::Name(k) | Hot::Met(k) | Hot::Party(k) | Hot::Slot(k) | Hot::Sign(k) | Hot::Reversed(k) | Hot::Cell(k, ..)) if k == key);
        on || self.v.open == Some(key)
    }

    #[allow(clippy::too_many_arguments)]
    fn player(&mut self, s: &Sheet, r: &Row, team: usize, at: [f32; 4], places: &[Place], best: &[(Col, f64)], solid: f32) {
        let (v, cfg) = (self.v, self.v.cfg);
        let (key, y, high) = (r.key(), at[1], at[3]);
        let middle = y + (high - 1.0) / 2.0;
        let party = r.squad.filter(|_| cfg.board.party && !v.kept(|h| h.party)).map(|n| v.pal.party[n % 4]);
        let lit = self.lit(key);
        let mut ground = if r.you && cfg.board.you_lit { v.pal.you } else { self.t.row };
        let yours = s.teams[team].rows.iter().any(|o| o.you && o.squad == r.squad);
        if let Some(p) = party.filter(|_| cfg.board.party_lit && yours) {
            ground = mix(ground, p, 0.09);
        }
        if lit {
            ground = if r.you { mix(self.t.over, [255; 3], 0.03) } else { self.t.over };
        }
        lay(&mut self.c, at, ground, solid);
        self.hot(at, Hot::Row(key));
        if let Some(p) = party {
            self.c.rect([RAIL + 6.0, y + 5.0, 5.0, high - 11.0], 2.0, p);
            self.hot([RAIL, y, 18.0, high], Hot::Party(key));
        }
        if r.gone {
            self.c.shows = 0.5;
        }
        let icon = (34.0 * (high / 50.0).min(1.0)).round();
        self.face(r, RAIL + 40.0, middle, icon);
        self.hot([RAIL + 40.0 - icon / 2.0 - 3.0, y + 3.0, icon + 6.0, high - 6.0], Hot::Face(key));
        for p in places {
            let (l, right) = (RAIL + p.l, RAIL + p.r);
            if p.what == Col::Name {
                self.name(s, r, team, key, y, high, right);
                continue;
            }
            let x = (l + right) / 2.0;
            let what = |n: u8| Hot::Cell(key, p.what, n);
            match columns::figure(cfg, p.what, r) {
                Figure::Unknown => {
                    self.say(set(Face::Plain, 15.5, self.t.quiet), "–", x, middle, At::Middle, right - l);
                    self.hot([l, y, right - l, high], what(0));
                }
                Figure::Rank(h) => {
                    let side = if h.icon().is_some_and(|i| i.starts_with("legacy")) { 37.0 } else { 34.0 } * (high / 50.0).min(1.0);
                    if !self.rank(h.icon(), x, middle, side) {
                        self.say(set(Face::Plain, 13.0, self.t.text), &h.name, x, middle, At::Middle, right - l - 4.0);
                    }
                    self.hot([x - side / 2.0 - 2.0, y, side + 4.0, high], what(0));
                }
                Figure::Unranked(slug) => {
                    let side = 32.0 * (high / 50.0).min(1.0);
                    let was = self.c.shows;
                    self.c.shows = was * 0.45;
                    let drawn = self.rank(crate::ranks::icon_for_slug(slug), x, middle, side);
                    self.c.shows = was;
                    if !drawn {
                        self.say(set(Face::Plain, 15.0, self.t.quiet), "–", x, middle, At::Middle, right - l - 4.0);
                    }
                    self.hot([x - side / 2.0 - 2.0, y, side + 4.0, high], what(0));
                }
                Figure::Operators(all) => {
                    let side = (32.0 * (high / 50.0).min(1.0) * v.pal.icons).min((right - l) / 2.0 - 3.0);
                    let apart = side / 2.0 + 3.0;
                    for (n, o) in all.iter().enumerate() {
                        let x = if all.len() == 1 { x } else { x + if n == 0 { -apart } else { apart } };
                        kit::operator(&mut self.c, v.pal, &o.slug, x - side / 2.0, middle - side / 2.0, side);
                        self.hot([x - side / 2.0 - 1.0, y, side + 2.0, high], what(n as u8));
                    }
                }
                Figure::Words(words) => {
                    let top = columns::value(p.what, r).is_some_and(|v| best.iter().any(|b| b.0 == p.what && b.1 == v));
                    let colour = match (p.what, r.ping) {
                        (Col::Ping, Some(ping)) if cfg.board.ping_colours => ping_colour(ping as f32, cfg.board.ping_high, self.t.text),
                        _ if top => v.pal.accent,
                        _ => mix(self.t.text, self.t.quiet, 0.10),
                    };
                    let heavy = r.you || p.what == Col::Score || top;
                    self.say(set(if heavy { Face::Strong } else { Face::Plain }, 15.5, colour), &words, x, middle, At::Middle, right - l - 3.0);
                    self.hot([l, y, right - l, high], what(0));
                }
            }
        }
        self.c.shows = 1.0;
    }

    /// The game's sign for reverse friendly fire, after a name in letters of size `text`.
    pub fn reversed(&mut self, key: u64, text: f32, [end, y]: [f32; 2]) {
        let (left, wide) = (end + 0.45 * text, 1.15 * text);
        kit::reversed(&mut self.c, left + wide / 2.0, y - 0.03 * text, wide, kit::FALLEN);
        self.hot([left - 3.0, y - 0.6 * text, wide + 6.0, 1.2 * text], Hot::Reversed(key));
    }

    /// The name with what stands beside and under it, up to where the next column begins.
    #[allow(clippy::too_many_arguments)]
    fn name(&mut self, s: &Sheet, r: &Row, team: usize, key: u64, y: f32, high: f32, right: f32) {
        let (v, cfg) = (self.v, self.v.cfg);
        let x = RAIL + 68.0;
        let mut room = right - x - 6.0;
        if r.mark > 0 && cfg.board.slots && !v.career {
            let at = right - 19.0;
            slot(&mut self.c, at, y + high / 2.0, r.mark);
            self.hot([at - 12.0, y + 8.0, 24.0, high - 16.0], Hot::Slot(key));
            room -= 36.0;
        }
        // Under the name: that they left, that you met before, or what you noted about them.
        let shown = if v.within { cfg.live.met } else { cfg.board.met } && !v.kept(|h| h.met) && !r.you;
        let mut under = if r.gone { tr("Left the match").to_string() } else if shown { met(&r.met) } else { String::new() };
        if !r.note.is_empty() && !r.gone && !r.you {
            under = if under.is_empty() { r.note.clone() } else { format!("{under}, {}", r.note) };
        }
        let signed = v.signed(r);
        let how = if r.you { set(Face::Strong, 16.0, self.t.text) } else { set(Face::Plain, 16.0, mix(self.t.text, self.t.quiet, 0.22)) };
        let how = if r.dead && !r.gone && cfg.board.fallen { Set { colour: kit::FALLEN, ..how } } else { how };
        let middle = y + (high - 1.0) / 2.0 - if under.is_empty() { 0.0 } else { 8.0 * (high / 50.0).min(1.0) };
        let name = v.name(r, team);
        let rings = if signed { sign::wide(&cfg.presence, how.size) } else { 0.0 };
        let extra = rings + if r.reversed.shows() { REVERSED * how.size } else { 0.0 };
        let wide = self.say(how, &name, x, middle, At::Left, room - extra);
        self.hot([x - 2.0, y + 2.0, wide + 4.0, if under.is_empty() { high - 4.0 } else { high * 0.52 }], Hot::Name(key));
        if signed {
            let [l, t, w, h] = sign::draw(&mut self.c, &cfg.presence, how.size, [x + wide, middle]);
            self.hot([l - 2.0, t - 3.0, w + 4.0, h + 6.0], Hot::Sign(key));
        }
        if r.reversed.shows() {
            self.reversed(key, how.size, [x + wide + rings, middle]);
        }
        if !under.is_empty() {
            let y = middle + 17.0 * (high / 50.0).min(1.0);
            let people = shown && r.met.matches() > 0 && !r.gone;
            let over = people && self.over(Hot::Met(key));
            let colour = if over { self.t.text } else { self.t.quiet };
            if people {
                two(&mut self.c, x + 5.0, y, colour);
            }
            let from = x + if people { 14.0 } else { 0.0 };
            let wide = self.say(set(Face::Plain, 12.0, colour), &under, from, y, At::Left, room - 14.0);
            if people {
                self.hot([x - 2.0, y - 8.0, wide + 18.0, 16.0], Hot::Met(key));
            }
        }
        let _ = s;
    }

    /// The rounds and the averages, between the teams.
    fn strip(&mut self, s: &Sheet, p: &Plan, solid: f32) {
        let (v, cfg) = (self.v, self.v.cfg);
        let high = p.teams[1] - p.strip;
        lay(&mut self.c, [0.0, p.strip, self.wide, high], self.t.strip, solid);
        if high < STRIP {
            return;
        }
        // The design has it from 341 on.
        let y = p.strip - 341.0;
        for at in [341.0, 434.0] {
            self.c.rect([0.0, y + at, self.wide, 1.0], 0.0, self.t.hair);
        }
        let (r, gold) = (&cfg.rounds, cfg.rounds.gold_colour);
        let w = rules::way([s.teams[0].score, s.teams[1].score], s.rounds);
        let round = s.round.max(1) + (!s.live && !s.over && s.round > 0) as u32;
        if cfg.board.number {
            let regular = s.regular as u32;
            let word = match () {
                _ if s.over => tr("Final").to_string(),
                _ if regular > 0 && round > regular && r.overtime => crate::tf!("Overtime {}", round - regular),
                _ => crate::tf!("Round {}", round),
            };
            self.say(set(Face::Strong, 16.0, self.t.text), &up(&word), 75.0, y + 376.0, At::Middle, 140.0);
        }
        let (word, colour) = match w.standing {
            _ if s.over && !w.over => (tr("Match over"), self.t.muted),
            Standing::Won => (tr("Victory"), VICTORY),
            Standing::Lost => (tr("Defeat"), DEFEAT),
            Standing::Drawn => (meant("Draw", "A match that ended level"), self.t.muted),
            Standing::Point | Standing::Last if !r.point => ("", self.t.muted),
            Standing::Point => (tr("Match point"), gold),
            Standing::Last => (tr("Last round"), gold),
            Standing::Overtime if r.overtime => (tr("Overtime"), self.t.muted),
            _ if s.rounds[0] == 0 => ("", self.t.muted),
            _ => (tr("Regulation"), self.t.muted),
        };
        self.say(set(Face::Strong, 11.5, colour), &up(word), 75.0, y + 399.0, At::Middle, 140.0);
        self.hot([0.0, y + 342.0, 148.0, 92.0], Hot::Standing);
        self.c.rect([148.5, y + 350.0, 1.0, 76.0], 0.0, [0x32, 0x32, 0x35]);
        let averages = if v.within { cfg.live.averages } else { cfg.board.averages };
        if r.on {
            self.rounds(s, y, self.wide - if averages { WIDE - 877.0 } else { 12.0 }, &w);
        }
        if averages {
            self.averages(s, y);
        }
    }

    fn rounds(&mut self, s: &Sheet, y: f32, end: f32, w: &rules::Way) {
        let (v, cfg) = (self.v, self.v.cfg);
        let (r, count) = (&cfg.rounds, s.slots.len());
        // On a wider board they stand further apart, by as much as there is more room.
        let spots = spread(count, s.regular, s.half, [150.0, end], r.gap * ((end - 230.0) / 647.0).max(1.0));
        let size = r.size;
        // With many rounds there is less room for each.
        let apart = spots.windows(2).map(|w| w[1] - w[0]).fold(72.0, f32::min);
        let (tile, half) = ((apart - 5.0).min(40.0 * size), (apart * 0.5 + 1.0).min(26.0));
        let score = [s.teams[0].score, s.teams[1].score];
        let played = (score[0] + score[1]) as usize;
        let clinch = [0, 1].map(|t| w.clinch(t, played).filter(|_| r.gold && !s.over));
        if r.switch {
            for n in 1..count {
                let x = (spots[n - 1] + spots[n]) / 2.0;
                let change = n < s.regular && s.half > 0 && n % s.half == 0 || n == s.regular;
                if !change && n < s.regular {
                    continue;
                }
                for part in [351.0, 398.0] {
                    self.c.rect([x - 0.5, y + part, 1.0, 27.0], 0.0, [0x38, 0x38, 0x3A]);
                }
                if change {
                    turn(&mut self.c, x, y + 388.0, [0x81, 0x81, 0x86]);
                } else {
                    self.c.dot(x, y + 388.0, 1.4, [0x77, 0x77, 0x7C]);
                }
            }
        }
        for (n, slot) in s.slots.iter().enumerate() {
            let x = spots[n];
            let over = self.over(Hot::Round(n)) || r.lit && v.looked == Some(n as u32);
            let done = slot.won.is_some();
            // One nobody told of was played all the same.
            let past = done || n < played;
            let frame = [x - half, y + 345.0, 2.0 * half, 86.0];
            if slot.now && r.current || over {
                let line: Rgb = if over { [0x77, 0x77, 0x7A] } else { r.current_colour };
                self.c.rect(frame, 6.0, line);
                self.c.rect([frame[0] + 1.0, frame[1] + 1.0, frame[2] - 2.0, 84.0], 5.0, if over { [0x33, 0x33, 0x35] } else { [0x26, 0x26, 0x29] });
            }
            let ot = s.regular > 0 && n >= s.regular;
            for t in 0..2 {
                let at = y + if t == 0 { 375.0 } else { 401.0 };
                let label = match slot.attack {
                    Some(a) if r.sides && (past || !s.over) => if a == (t == 0) { tr("ATK") } else { tr("DEF") }.to_string(),
                    _ if ot && t == 0 && r.overtime => crate::tf!("OT {}", n - s.regular + 1),
                    _ => String::new(),
                };
                let colour = if slot.now { self.t.text } else if past { self.t.muted } else { self.t.quiet };
                self.say(set(if slot.now { Face::Strong } else { Face::Plain }, 10.5, colour), &label, x, y + if t == 0 { 352.0 } else { 424.0 }, At::Middle, 50.0);
                match slot.won {
                    Some(won) if won == (t == 0) => {
                        self.c.rect([x - tile / 2.0, at - 12.0 * size, tile, 24.0 * size], 4.0, mix(v.pal.deep[t], [255; 3], 0.07));
                        sign(&mut self.c, slot.why.filter(|_| r.wins).filter(|w| match w {
                            Why::Kills => r.kills,
                            Why::Time => r.time,
                            Why::Goal => r.goal,
                        }), x, at, size, self.t.text);
                    }
                    Some(_) => diamond(&mut self.c, x, at, 4.5 * size, [0x69, 0x69, 0x6F], true),
                    None if past => self.c.rect([x - 4.0, at - 0.75, 8.0, 1.5], 0.7, [0x69, 0x69, 0x6F]),
                    None if !r.future => {}
                    None if clinch[t] == Some(n) => diamond(&mut self.c, x, at, 8.0 * size, r.gold_colour, false),
                    None => diamond(&mut self.c, x, at, if slot.now { 6.5 } else { 5.8 } * size, if slot.now { self.t.text } else if s.over { [0x36, 0x36, 0x3B] } else { [0x62, 0x62, 0x67] }, false),
                }
            }
            let reach = [n.checked_sub(1).map(|b| x - spots[b]), spots.get(n + 1).map(|a| a - x)].into_iter().flatten().fold(62.0, f32::min).max(20.0) / 2.0;
            self.hot([x - reach, y + 344.0, 2.0 * reach, 88.0], Hot::Round(n));
        }
    }

    fn averages(&mut self, s: &Sheet, y: f32) {
        let more = self.wide - WIDE;
        self.c.rect([876.5 + more, y + 348.0, 1.0, 81.0], 0.0, [0x33, 0x34, 0x37]);
        let words = [tr("AVG M"), tr("AVG KD"), tr("AVG KPM"), tr("AVG WR")];
        for (n, word) in words.into_iter().enumerate() {
            let x = 894.0 + more + 68.0 * n as f32;
            self.say(set(Face::Plain, 11.5, self.t.muted), word, x + 30.0, y + 388.0, At::Middle, 66.0);
            for t in 0..2 {
                let at = [x, y + if t == 0 { 348.0 } else { 400.0 }, 60.0, 28.0];
                self.c.rect(at, 2.0, mix(self.v.pal.deep[t], self.t.strip, 0.16));
                let v = s.teams[t].average.filter(|_| !self.v.kept(|h| h.stats)).map(|a| a[n]);
                let text = v.map_or("–".to_string(), |v| match n {
                    0 => format!("{v:.0}"),
                    3 => format!("{v:.2}%"),
                    _ => format!("{v:.2}"),
                });
                self.say(set(Face::Strong, 13.5, self.t.text), &text, x + 30.0, at[1] + 14.0, At::Middle, 58.0);
            }
            self.hot([x - 4.0, y + 346.0, 68.0, 85.0], Hot::Average(n));
        }
    }

    fn foot(&mut self, s: &Sheet, y: f32, high: f32, solid: f32) {
        let (v, cfg) = (self.v, self.v.cfg);
        lay(&mut self.c, [0.0, y, self.wide, high], self.t.bar, solid);
        self.c.rect([0.0, y, self.wide, 1.0], 0.0, self.t.hair);
        let middle = y + high / 2.0 + 0.5;
        let (plain, muted) = (|size: f32, colour| set(Face::Plain, size, colour), self.t.muted);
        let mut x = 14.0;
        if cfg.board.footer && cfg.board.hints {
            // What the mouse does here, or how it gets here.
            let word = match () {
                _ if v.taken && !v.touch.is_empty() => crate::tf!("{} to go back to the game", v.touch),
                _ if (v.reach || v.within) && cfg.board.details => if v.leads() { tr("Select a player to open their profile") } else { tr("Select a player for details") }.to_string(),
                _ if v.reach || v.within || cfg.touch.reach == Reach::Never => String::new(),
                _ if !v.touch.is_empty() => crate::tf!("{} for the mouse", v.touch),
                _ if cfg.touch.reach == Reach::Free => tr("The mouse works here while the game shows its pointer").to_string(),
                _ => String::new(),
            };
            if !word.is_empty() {
                x += self.say(plain(13.0, muted), &word, x, middle, At::Left, 330.0) + 26.0;
            }
            if cfg.rounds.on && cfg.rounds.gold && cfg.rounds.future && s.game == Game::Rounds {
                diamond(&mut self.c, x + 6.0, middle, 6.5, cfg.rounds.gold_colour, false);
                let wide = self.say(plain(12.5, muted), tr("Match-winning round"), x + 21.0, middle, At::Left, 200.0);
                self.hot([x - 4.0, y + 1.0, wide + 30.0, high - 2.0], Hot::Gold);
                x += wide + 42.0;
            }
        }
        // Where the ranks and careers come from, or why there are none.
        let from = if owes(v) { Some((tr("Powered by stats.cc").to_string(), muted)) } else if let Some(p) = v.problem { Some((crate::tf!("Ranks are missing: {}", tr(p)), self.t.quiet)) } else if v.waiting { Some((tr("Looking up ranks").to_string(), self.t.quiet)) } else { None };
        if let Some((word, colour)) = from {
            let over = self.over(Hot::Credit);
            let wide = self.say(plain(12.5, if over { self.t.text } else { colour }), &word, x, middle, At::Left, 340.0);
            if owes(v) {
                self.hot([x - 4.0, y + 1.0, wide + 8.0, high - 2.0], Hot::Credit);
            }
        }
        if !cfg.board.footer {
            return;
        }
        let mut r = self.wide - 14.0;
        let id = if v.within { cfg.live.id } else { cfg.board.match_id };
        if id && !s.id.is_empty() && !v.kept(|h| h.match_id) {
            let text = crate::tf!("Match ID: {}", s.id);
            let over = self.over(Hot::Id);
            let wide = self.say(plain(13.0, if over { self.t.text } else { muted }), &text, r, middle, At::Right, 380.0);
            self.hot([r - wide - 4.0, y + 1.0, wide + 8.0, high - 2.0], Hot::Id);
            r -= wide + 22.0;
        }
        if cfg.board.hints && !v.key.is_empty() && !v.within {
            let how = set(Face::Strong, 12.0, self.t.text);
            let wide = self.c.wide(how, v.key).max(8.0) + 12.0;
            self.c.rect([r - wide, middle - 10.0, wide, 20.0], 3.0, [0x2D, 0x2E, 0x31]);
            self.say(how, v.key, r - wide / 2.0, middle, At::Middle, wide);
            let word = if cfg.keys.board_way == Hold::Hold { tr("Hold to show") } else { tr("Show / Hide") };
            self.say(plain(13.0, muted), word, r - wide - 8.0, middle, At::Right, 160.0);
        }
    }

    /// The operators who are out, in a panel of their own behind the board's side: above those
    /// your side can't play, below those of the other side.
    fn bans(&mut self, s: &Sheet, p: &Plan, solid: f32) {
        let Some(bans) = &s.bans else { return };
        // Yours on top. Before the sides are known, attackers are.
        let order = if s.attack == Some(false) { [1, 0] } else { [0, 1] };
        let many = |n: usize| bans[n].len().max(1) as f32;
        let (step, word) = (36.0, 36.0);
        let high = 14.0 + step * (many(0) + many(1)) + word;
        let top = p.strip + STRIP / 2.0 - (7.0 + step * many(order[0]) + word / 2.0);
        let top = top.clamp(8.0, (p.high - high - 8.0).max(8.0));
        let at = [self.wide - 6.0, top, OUT + 6.0, high];
        if self.v.within {
            // A column of the board, down all of it.
            lay(&mut self.c, [self.wide, 0.0, OUT, p.high], self.t.bar, solid);
        } else {
            if self.v.pal.shadow {
                self.c.shade(at, 5.0, 12.0, 0.30);
            }
            self.c.clear(at, 5.0);
            self.c.tint(at, 5.0, self.t.bar, solid);
        }
        let known = s.attack.is_some();
        for (n, y) in [(0, top), (1, top + high - 2.0)] {
            self.c.rect([self.wide, y, OUT - 4.0, 2.0], 0.0, if known { mix(self.v.pal.deep[n], self.v.pal.team[n], 0.35) } else { self.t.hair });
        }
        let x = self.wide + 21.0;
        let mut y = top + 7.0 + step / 2.0;
        for (turn, side) in order.into_iter().enumerate() {
            let list = &bans[side];
            for n in 0..list.len().max(1) {
                match list.get(n) {
                    Some(Out::Banned(name, _)) => {
                        kit::operator(&mut self.c, self.v.pal, name, x - 15.5, y - 15.5, 31.0);
                        // Out: a line through, so that it is never taken for one being played.
                        self.c.stroke(&[[x - 11.0, y + 11.0], [x + 11.0, y - 11.0]], 3.4, self.t.bar);
                        self.c.stroke(&[[x - 11.0, y + 11.0], [x + 11.0, y - 11.0]], 1.5, [0xE8, 0x5A, 0x5E]);
                    }
                    other => {
                        self.c.frame([x - 13.0, y - 13.0, 26.0, 26.0], 4.0, 1.0, self.t.hair, 1.0);
                        let word = match other {
                            Some(Out::Voting) => "…",
                            Some(_) => "?",
                            None => "–",
                        };
                        self.say(set(Face::Strong, 13.0, self.t.quiet), word, x, y, At::Middle, 24.0);
                    }
                }
                self.hot([self.wide, y - step / 2.0, OUT, step], Hot::Ban(side, n));
                y += step;
            }
            if turn == 0 {
                self.say(set(Face::Strong, 11.5, self.t.muted), meant("OP", "Short for operator, above the word BANS"), x, y - step / 2.0 + 11.0, At::Middle, 42.0);
                self.say(set(Face::Strong, 11.5, self.t.muted), &up(tr("Bans")), x, y - step / 2.0 + 25.0, At::Middle, 42.0);
                y += word;
            }
        }
    }
}

/// Which figure is the best of each column, over both teams. Nobody is best at nothing.
fn bests(s: &Sheet, places: &[Place]) -> Vec<(Col, f64)> {
    let rows = || s.teams.iter().flat_map(|t| &t.rows).filter(|r| !r.gone);
    let of = |what: Col| {
        let all: Vec<f64> = rows().filter_map(|r| columns::value(what, r)).collect();
        let (lo, hi) = all.iter().fold((f64::MAX, f64::MIN), |(l, h), v| (l.min(*v), h.max(*v)));
        (all.len() > 1 && hi > lo).then_some(if columns::less(what) { lo } else { hi })
    };
    places.iter().map(|p| p.what).filter(|w| !matches!(w, Col::Name | Col::Level | Col::Matches | Col::Atk | Col::Def)).filter_map(|w| Some((w, of(w)?))).collect()
}

fn ping_colour(ping: f32, high: f32, plain: Colour) -> Colour {
    match ping {
        p if p >= high => [0xFF, 0x7E, 0x7E],
        p if p >= high * 0.65 => [0xF0, 0xC8, 0x5C],
        _ => mix(plain, [0x8B, 0xD8, 0x9A], 0.35),
    }
}

/// Where the middle of each round is: closer together within a half than between the halves, as
/// far apart as the design has them if there is the room.
pub fn spread(count: usize, regular: usize, half: usize, [from, to]: [f32; 2], gap: f32) -> Vec<f32> {
    let step = |n: usize| match n {
        n if regular > 0 && n >= regular => 88.0,
        n if half > 0 && n % half == 0 => 87.0,
        _ => 72.0,
    };
    let mut at: Vec<f32> = Vec::new();
    for n in 0..count {
        let x = at.last().map_or(0.0, |l| l + step(n));
        at.push(x);
    }
    let long = at.last().copied().unwrap_or(0.0);
    let room = to - from - 80.0;
    let by = if long > 0.0 { (room / long).min(gap) } else { 1.0 };
    at.iter().map(|x| from + 40.0 + x * by).collect()
}

pub fn diamond(c: &mut Ink, x: f32, y: f32, r: f32, colour: Colour, full: bool) {
    let w = r * 0.77;
    if full {
        c.shape(&[[0.0, -r, 0.0], [w, 0.0, 0.0], [0.0, r, 0.0], [-w, 0.0, 0.0]], x, y, 1.0, colour);
    } else {
        c.stroke(&[[x, y - r], [x + w, y], [x, y + r], [x - w, y], [x, y - r]], if r > 7.0 { 2.0 } else { 1.4 }, colour);
    }
}

/// How a round was won: everybody down, time up, or the objective. Without a reason, a dot.
pub fn sign(c: &mut Ink, why: Option<Why>, x: f32, y: f32, zoom: f32, colour: Colour) {
    let at = |a: f32, b: f32| [x + a * zoom, y + b * zoom];
    match why {
        None => c.dot(x, y, 2.6 * zoom, colour),
        Some(Why::Kills) => {
            c.ring(x, y, 5.6 * zoom, 1.7 * zoom, colour, 1.0);
            for (a, b) in [(1.0, 0.0), (-1.0, 0.0), (0.0, 1.0), (0.0, -1.0)] {
                c.stroke(&[at(a * 4.0, b * 4.0), at(a * 8.8, b * 8.8)], 1.7 * zoom, colour);
            }
        }
        Some(Why::Time) => {
            for k in [-1.0, 1.0] {
                c.stroke(&[at(-5.6, 8.0 * k), at(5.6, 8.0 * k)], 1.7 * zoom, colour);
            }
            c.stroke(&[at(-4.4, -7.0), at(4.4, 7.0), at(-4.4, 7.0), at(4.4, -7.0)], 1.4 * zoom, colour);
            c.shape(&[[0.0, 0.6, 0.0], [4.2, 6.8, 0.0], [-4.2, 6.8, 0.0]], x, y, zoom, colour);
        }
        Some(Why::Goal) => {
            c.stroke(&[at(0.0, -8.6), at(3.2, -4.8), at(0.0, -1.0), at(-3.2, -4.8), at(0.0, -8.6)], 1.5 * zoom, colour);
            for down in [0.0, 4.6] {
                c.stroke(&[at(-6.6, -1.2 + down), at(0.0, 4.0 + down), at(6.6, -1.2 + down)], 1.7 * zoom, colour);
            }
        }
    }
}

/// An arrow going round, where the sides change.
fn turn(c: &mut Ink, x: f32, y: f32, colour: Colour) {
    const R: f32 = 4.8;
    let end = -0.55_f32;
    let round: Vec<[f32; 2]> = (0..=20).map(|k| end - 4.75 + k as f32 * 4.75 / 20.0).map(|a| [x + R * a.cos(), y + R * a.sin()]).collect();
    c.stroke(&round, 1.3, colour);
    // The head sits on the end of the line and points further round.
    let at = |out: f32, along: f32| [end.cos() * out - end.sin() * along, end.sin() * out + end.cos() * along, 0.0];
    c.shape(&[at(R + 2.8, 0.0), at(R, 3.5), at(R - 2.8, 0.0)], x, y, 1.0, colour);
}

/// The number of a player's place in the team, on a pin.
fn slot(c: &mut Ink, x: f32, y: f32, number: u32) {
    let gold = [0xE4, 0xC0, 0x55];
    c.dot(x, y - 3.0, 9.0, gold);
    c.shape(&[[-8.3, 0.6, 0.0], [8.3, 0.6, 0.0], [0.0, 12.0, 1.0]], x, y, 1.0, gold);
    c.words(set(Face::Strong, 12.0, [0x17, 0x18, 0x1A]), &number.to_string(), x, line(y - 2.6, 12.0), At::Middle, 16.0);
}

/// Two people, before how often somebody was met.
fn two(c: &mut Ink, x: f32, y: f32, colour: Colour) {
    for (dx, r) in [(-1.8, 1.7), (2.6, 1.5)] {
        c.ring(x + dx, y - 2.4, r, 1.0, colour, 1.0);
    }
    c.stroke(&[[x - 5.0, y + 3.6], [x - 4.2, y + 1.4], [x - 1.8, y + 0.8], [x + 0.6, y + 1.4], [x + 1.4, y + 3.6]], 1.0, colour);
    c.stroke(&[[x + 2.8, y + 0.8], [x + 4.8, y + 1.4], [x + 5.6, y + 3.4]], 1.0, colour);
}

/// The large sign behind the score: crossed blades for attack, a tower for defence.
fn emblem(c: &mut Ink, attack: bool, x: f32, y: f32) {
    let was = c.shows;
    c.shows = was * 0.11;
    if attack {
        const BLADE: [[f32; 2]; 13] = [[-86.0, 63.0], [-61.0, 39.0], [-69.0, 31.0], [-62.0, 24.0], [-53.0, 31.0], [42.0, -64.0], [70.0, -76.0], [58.0, -48.0], [-38.0, 46.0], [-31.0, 55.0], [-38.0, 62.0], [-46.0, 54.0], [-70.0, 78.0]];
        for way in [1.0, -1.0] {
            let one: Vec<[f32; 3]> = BLADE.iter().map(|p| [p[0] * way, p[1], 0.0]).collect();
            c.shape(&one, x, y, 0.92, [255; 3]);
        }
    } else {
        const TOWER: [[f32; 2]; 20] = [[-32.0, -85.0], [-13.0, -85.0], [-13.0, -68.0], [5.0, -68.0], [5.0, -85.0], [25.0, -85.0], [25.0, -68.0], [43.0, -68.0], [43.0, -85.0], [62.0, -85.0], [62.0, -48.0], [51.0, -37.0], [63.0, 41.0], [76.0, 51.0], [76.0, 66.0], [-48.0, 66.0], [-48.0, 51.0], [-35.0, 41.0], [-23.0, -37.0], [-32.0, -48.0]];
        c.shape(&TOWER.map(|p| [p[0], p[1], 0.0]), x, y, 0.92, [255; 3]);
    }
    c.shows = was;
}
