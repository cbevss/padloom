//! How the damage report is laid out. Everything stands mirrored about the middle: what you did
//! on the left, what was done to you on the right, and who it was between them. Greys carry it;
//! red is only for a death, violet only for you and what is chosen.

use super::ink::{At, Colour, Face, Ink, Set, set};
use super::{Fight, Hit, Limb, Report, Side};
use crate::lang::{meant, tr};
use crate::toast::Art;

pub type Area = [i32; 4];

/// What the mouse can be on.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Hot {
    /// The button that opens the list of rounds, and the rounds on it.
    Rounds,
    Round(usize),
    Tab(usize),
    /// A line of the page: a fight, or a player.
    Line(usize),
}

pub struct View<'a> {
    pub rounds: &'a [Report],
    pub picked: usize,
    pub tab: usize,
    pub list: bool,
    pub over: Option<Hot>,
    /// How far the closer look at a line has come up.
    pub closer: f32,
    pub at_left: bool,
    /// How high it may get.
    pub room: f32,
}

pub struct Picture {
    pub w: i32,
    pub h: i32,
    pub dots: Vec<u8>,
    /// Where the report itself is on it; the rest is clear, but for the closer look and shadows.
    pub panel: Area,
    pub at_left: bool,
    pub hots: Vec<(Area, Hot)>,
}

impl Picture {
    pub fn under(&self, (x, y): (i32, i32)) -> Option<Hot> {
        self.hots.iter().find(|(a, _)| x >= a[0] && x < a[2] && y >= a[1] && y < a[3]).map(|h| h.1)
    }
}

const PANEL: Colour = [0x16, 0x17, 0x1A];
const RAISED: Colour = [0x24, 0x26, 0x2B];
const LIT: Colour = [0x31, 0x33, 0x3A];
const HAIR: Colour = [0x2B, 0x2D, 0x33];
const TEXT: Colour = [0xF2, 0xF3, 0xF5];
const SOFT: Colour = [0xBC, 0xBF, 0xC7];
const FAINT: Colour = [0x8A, 0x8E, 0x99];
const VIOLET: Colour = [0xB4, 0xAA, 0xFF];
const CHOSEN: Colour = [0x33, 0x2F, 0x52];
const RED: Colour = [0xE2, 0x3B, 0x41];
const HURT: Colour = [0xF0, 0x6A, 0x6A];
/// A part of a body nothing hit.
const WHOLE: Colour = [0x62, 0x65, 0x6E];

/// Clear room round everything, for the shadow.
const ROUND: f32 = 26.0;
const WIDE: f32 = 420.0;
const PAD: f32 = 18.0;
/// The closer look, and the gap before it.
const BESIDE: f32 = 356.0;
const GAP: f32 = 8.0;

const TITLE: f32 = 50.0;
const TABS: f32 = 82.0;
const HEAD: f32 = 118.0;
const ROW: f32 = 62.0;
const LINE: f32 = 27.0;
const FOOT: f32 = 34.0;

const LABEL: Set = set(Face::Plain, 10.0, FAINT).apart(0.5);

fn up(text: &str) -> String {
    text.to_uppercase()
}

/// Names the game writes in capitals, as names: "552 COMMANDO", "MUZZLE BRAKE". Letters that
/// stand for something, and anything with a figure or a dot in it, stay as they are.
pub fn calm(name: &str) -> String {
    let word = |w: &str| {
        let short = w.chars().count() <= 3 && !["RED", "DOT", "GAS", "EYE", "KEY", "MAT", "LE", "ROC", "ASH", "ACE", "DOC", "ELA", "GU", "OSA", "RAM"].contains(&w);
        if short || w.chars().any(|c| c.is_lowercase() || c.is_numeric() || c == '.') {
            return w.to_string();
        }
        let mut letters = w.chars();
        letters.next().map(|c| c.to_string() + &letters.as_str().to_lowercase()).unwrap_or_default()
    };
    name.split_whitespace().map(|w| w.split('-').map(word).collect::<Vec<_>>().join("-")).collect::<Vec<_>>().join(" ")
}

/// An operator's own icon, by the name the game writes.
fn icon(operator: &str, side: f32) -> Option<Art> {
    let plain = |c: char| match c {
        'ä' | 'ã' | 'á' | 'å' => 'a',
        'ø' | 'ó' | 'ö' => 'o',
        'é' => 'e',
        ' ' => '-',
        c => c,
    };
    let slug: String = operator.to_lowercase().chars().map(plain).collect();
    Art::of(crate::operator_art::art(&slug)?.1).map(|a| a.sized(side.round().max(1.0) as u32))
}

/// A round's clock: "1:42".
fn clock(left: i64) -> String {
    let s = (left.max(0) + 999) / 1000;
    format!("{}:{:02}", s / 60, s % 60)
}

fn limb_name(l: Limb) -> &'static str {
    match l {
        Limb::Head => "Head",
        Limb::Body => "Body",
        Limb::LeftArm => "Left arm",
        Limb::RightArm => "Right arm",
        Limb::LeftLeg => "Left leg",
        Limb::RightLeg => "Right leg",
    }
}

const LIMBS: [Limb; 6] = [Limb::Head, Limb::Body, Limb::LeftArm, Limb::RightArm, Limb::LeftLeg, Limb::RightLeg];

/// Somebody standing, 22 by 48, facing you: so their left is on your right.
const HEAD_SHAPE: [[f32; 3]; 8] = [[9.5, 0.4, 2.0], [12.5, 0.4, 2.0], [14.2, 2.4, 2.0], [14.0, 5.6, 2.0], [12.3, 8.5, 2.0], [9.7, 8.5, 2.0], [8.0, 5.6, 2.0], [7.8, 2.4, 2.0]];
const TORSO: [[f32; 3]; 12] = [[9.6, 9.3, 0.3], [12.4, 9.3, 0.3], [13.0, 10.4, 1.0], [15.9, 11.5, 1.4], [15.7, 16.0, 3.0], [14.4, 21.0, 3.0], [14.9, 25.6, 0.6], [7.1, 25.6, 0.6], [7.6, 21.0, 3.0], [6.3, 16.0, 3.0], [6.1, 11.5, 1.4], [9.0, 10.4, 1.0]];
const ARM: [[f32; 3]; 7] = [[16.7, 11.7, 0.4], [18.6, 13.0, 1.8], [19.6, 18.5, 3.0], [21.4, 26.0, 1.2], [19.6, 27.4, 1.2], [17.4, 19.5, 3.0], [16.4, 16.5, 2.0]];
const LEG: [[f32; 3]; 7] = [[11.35, 26.4, 0.3], [15.0, 26.4, 0.6], [16.0, 33.0, 4.0], [15.8, 38.0, 4.0], [16.4, 47.4, 0.7], [13.7, 47.4, 0.7], [11.4, 30.5, 2.0]];

/// The body and where it was hit: light where it was, red where the killing hit landed.
fn body(c: &mut Ink, r: &Report, side: &Side, x: f32, y: f32, zoom: f32) {
    let last = side.hits.last().filter(|_| side.killed).and_then(|&n| r.hits[n].limb);
    let colour = |l: Limb| {
        let hit = side.hits.iter().any(|&n| r.hits[n].limb == Some(l));
        if last == Some(l) { HURT } else if hit { TEXT } else { WHOLE }
    };
    let turned = |s: &[[f32; 3]]| s.iter().map(|c| [22.0 - c[0], c[1], c[2]]).collect::<Vec<_>>();
    c.shape(&HEAD_SHAPE, x, y, zoom, colour(Limb::Head));
    c.shape(&TORSO, x, y, zoom, colour(Limb::Body));
    c.shape(&ARM, x, y, zoom, colour(Limb::LeftArm));
    c.shape(&turned(&ARM), x, y, zoom, colour(Limb::RightArm));
    c.shape(&LEG, x, y, zoom, colour(Limb::LeftLeg));
    c.shape(&turned(&LEG), x, y, zoom, colour(Limb::RightLeg));
}

/// Hits and damage on some parts of the body.
fn on(r: &Report, side: &Side, limbs: &[Limb]) -> (usize, u32) {
    let there: Vec<u32> = side.hits.iter().map(|&n| &r.hits[n]).filter(|h| h.limb.is_some_and(|l| limbs.contains(&l))).map(|h| h.lost).collect();
    (there.len(), there.iter().sum())
}

fn name(r: &Report, who: usize) -> String {
    let p = &r.players[who];
    // Somebody whose name the game keeps to itself goes by their operator.
    if p.you {
        meant("You", "You, the player").to_string()
    } else if p.name.is_empty() {
        calm(&p.operator)
    } else {
        p.name.clone()
    }
}

/// A pointed bracket down.
fn chevron(c: &mut Ink, x: f32, y: f32, colour: Colour) {
    c.stroke(&[[x - 3.6, y - 1.8], [x, y + 1.8], [x + 3.6, y - 1.8]], 1.3, colour);
}

struct Page<'a> {
    v: &'a View<'a>,
    r: &'a Report,
    c: Ink,
    /// The left edge of the report, and its top.
    x: f32,
    y: f32,
    hots: Vec<(Area, Hot)>,
}

/// How the round went, a line at a time.
enum Moment {
    Kill { by: Option<usize>, of: usize, with: String, headshot: bool },
    Hits { by: Option<usize>, of: usize, with: String, gadget: bool, lost: u32 },
}

/// Hits this close together are one go at somebody.
const BURST: i64 = 2500;

/// Your hits and the ones you took, everybody's kills, and what gadgets did, as they came.
fn moments(r: &Report) -> Vec<(i64, Option<i64>, Moment)> {
    let me = r.me();
    let mut all: Vec<(i64, i64, Option<i64>, Moment)> = Vec::new();
    for h in r.hits.iter().filter(|h| h.gadget || (h.by != Some(h.of) && (h.by == me || Some(h.of) == me))) {
        let same = all.iter_mut().rev().find(|(_, last, _, m)| h.when - last <= BURST && matches!(m, Moment::Hits { by, of, with, .. } if (*by, *of) == (h.by, h.of) && *with == h.with));
        match same {
            Some((_, last, _, Moment::Hits { lost, .. })) => (*lost, *last) = (*lost + h.lost, h.when),
            _ => all.push((h.when, h.when, h.clock, Moment::Hits { by: h.by, of: h.of, with: h.with.clone(), gadget: h.gadget, lost: h.lost })),
        }
    }
    for k in &r.kills {
        // The hits that led up to a kill are told by the kill.
        all.retain(|(_, last, _, m)| !matches!(m, Moment::Hits { by, of, .. } if *by == k.by && *of == k.of && (k.when - last).abs() <= BURST));
        let with = k.by.map(|by| r.side(by, k.of)).and_then(|s| s.hits.last().map(|&n| r.hits[n].with.clone())).unwrap_or_default();
        all.push((k.when, k.when, k.clock, Moment::Kill { by: k.by, of: k.of, with, headshot: k.headshot }));
    }
    all.sort_by_key(|m| m.0);
    all.into_iter().map(|(when, _, clock, m)| (when, clock, m)).collect()
}

/// Hits as the closer look lists them. What hurts a little many times over, like fire, is one.
struct Listed<'a> {
    hit: &'a Hit,
    times: usize,
    lost: u32,
    left: u32,
}

/// What the closer look at a fight holds, and how high each part of it is.
struct Closer<'a> {
    hits: Vec<&'a Hit>,
    rows: Vec<Listed<'a>>,
    /// How many of the rows there is room for.
    shown: usize,
    /// What was on the gun that did the most, for either of the two.
    extras: [Vec<String>; 2],
    /// Where it happened, by the last hit.
    place: Option<&'a Hit>,
    /// The most parts of the body either hit.
    most: usize,
    chart: f32,
    /// From the top of the part about the bodies to the bodies, and all of that part.
    above: f32,
    landing: f32,
    high: f32,
}

const EXTRA: Set = set(Face::Plain, 11.0, FAINT);
const LISTED: f32 = 20.0;
/// How wide each of the two columns of the closer look is, with this much between them.
const HALF: f32 = (BESIDE - 2.0 * PAD - BETWEEN) / 2.0;
const BETWEEN: f32 = 14.0;

fn closer<'a>(ruler: &Ink, r: &'a Report, f: &Fight, room: f32) -> Closer<'a> {
    let me = r.me().unwrap_or(f.who);
    let mut hits: Vec<&Hit> = f.out.hits.iter().chain(&f.into.hits).map(|&n| &r.hits[n]).collect();
    hits.sort_by_key(|h| h.when);
    let mut rows: Vec<Listed> = Vec::new();
    for h in &hits {
        match rows.last_mut().filter(|l| h.gadget && l.hit.gadget && (l.hit.by, &l.hit.with) == (h.by, &h.with)) {
            Some(l) => (l.times, l.lost, l.left) = (l.times + 1, l.lost + h.lost, h.left),
            None => rows.push(Listed { hit: h, times: 1, lost: h.lost, left: h.left }),
        }
    }
    let extras = [(&f.out, me), (&f.into, f.who)].map(|(s, who)| r.players[who].guns.iter().find(|g| g.0 == s.with).map_or(Vec::new(), |g| ruler.folded(EXTRA, &g.1, HALF)));
    let most = [&f.out, &f.into].iter().map(|s| landed(r, s).len()).max().unwrap_or(0);
    let chart = if hits.iter().any(|h| h.clock.is_some()) { 98.0 } else { 0.0 };
    let above = 46.0 + 14.0 * extras.iter().map(Vec::len).max().unwrap_or(0) as f32;
    let landing = if hits.iter().any(|h| h.limb.is_some()) { above + (most as f32 * 17.0).max(64.0) + 14.0 } else { 0.0 };
    let place = hits.last().copied().filter(|h| h.rooms.iter().all(|p| !p.is_empty()));
    let rest = 84.0 + chart + landing + if place.is_some() { 34.0 } else { 6.0 };
    let fit = ((room - rest - 14.0) / LISTED).max(1.0) as usize;
    let shown = if rows.len() <= fit { rows.len() } else { fit - 1 };
    let lines = shown + (shown < rows.len()) as usize;
    let high = rest + if lines > 0 { 14.0 + LISTED * lines as f32 } else { 0.0 };
    Closer { hits, rows, shown, extras, place, most, chart, above, landing, high }
}

/// The parts of the body one of the two hit, with how often and for how much.
fn landed(r: &Report, s: &Side) -> Vec<(Limb, (usize, u32))> {
    LIMBS.iter().map(|&l| (l, on(r, s, &[l]))).filter(|(_, v)| v.0 > 0).collect()
}

/// The report as it stands.
pub fn draw(v: &View, scale: f32) -> Option<Picture> {
    let r = v.rounds.get(v.picked)?;
    let fights = r.fights();
    let mut lobby: Vec<usize> = (0..r.players.len()).collect();
    lobby.sort_by_key(|&p| (!r.players[p].mate, std::cmp::Reverse(r.sums(p)[0])));
    let mut moments = moments(r);
    let fit = ((v.room - TABS - 12.0 - 20.0) / LINE).max(6.0) as usize;
    while moments.len() > fit {
        // Too much for the screen: the smallest hits are the least missed.
        let least = moments.iter().enumerate().min_by_key(|(_, m)| if let Moment::Hits { lost, .. } = m.2 { lost } else { u32::MAX })?.0;
        moments.remove(least);
    }
    let high = match v.tab {
        0 if fights.is_empty() => TABS + 84.0,
        0 => HEAD + ROW * fights.len() as f32 + FOOT,
        1 => TABS + 12.0 + LINE * (lobby.len() + 2) as f32 + 22.0,
        _ => TABS + 12.0 + LINE * moments.len().max(2) as f32 + 12.0,
    };
    // There is always room for the closer look, so that nothing moves when it comes up.
    let list = TITLE + 26.0 * v.rounds.len() as f32 + 12.0;
    let ruler = Ink::new(1.0, 1.0, scale);
    let beside = match v.tab {
        0 => fights.iter().map(|f| closer(&ruler, r, f, v.room).high).fold(0.0, f32::max),
        1 => 106.0 + LINE * lobby.len() as f32,
        _ => 0.0,
    };
    let x = if v.at_left { ROUND } else { ROUND + BESIDE + GAP };
    let c = Ink::new(2.0 * ROUND + WIDE + GAP + BESIDE, 2.0 * ROUND + high.max(list).max(beside), scale);
    let mut p = Page { v, r, c, x, y: ROUND, hots: Vec::new() };
    p.c.shadow([x, ROUND, WIDE, high], 10.0);
    p.c.rect([x, ROUND, WIDE, high], 10.0, PANEL);
    p.top();
    match v.tab {
        0 => p.fights(&fights),
        1 => p.lobby(&lobby),
        _ => p.round(&moments),
    }
    if let Some(Hot::Line(n)) = v.over.filter(|_| v.closer > 0.0 && !v.list) {
        p.c.shows = v.closer;
        let x = if v.at_left { x + WIDE + GAP } else { ROUND };
        match v.tab {
            0 => fights.get(n).map(|f| p.fight(f, x)),
            1 => lobby.get(n).map(|&who| p.player(who, x)),
            _ => None,
        };
        p.c.shows = 1.0;
    }
    if v.list {
        p.list();
    }
    let dot = |v: f32| (v * scale).round() as i32;
    Some(Picture { w: p.c.w, h: p.c.h, panel: [dot(x), dot(ROUND), dot(x + WIDE), dot(ROUND + high)], at_left: v.at_left, hots: p.hots, dots: p.c.done() })
}

impl Page<'_> {
    fn hot(&mut self, [x, y, w, h]: [f32; 4], what: Hot) {
        let s = self.c.scale;
        self.hots.push(([x * s, y * s, (x + w) * s, (y + h) * s].map(|v| v.round() as i32), what));
    }

    /// The title, the round it is about, and the three pages.
    fn top(&mut self) {
        let (x, y, right) = (self.x + PAD, self.y, self.x + WIDE - PAD);
        self.c.words(set(Face::Title, 19.0, TEXT), tr("Damage report"), x, y + 34.0, At::Left, 260.0);
        let named = crate::tf!("Round {}", self.r.number + 1);
        let word = set(Face::Plain, 13.0, SOFT);
        let wide = self.c.wide(word, &named) + 38.0;
        let open = self.v.list || self.v.over == Some(Hot::Rounds);
        let button = [right - wide, y + 14.0, wide, 27.0];
        self.c.rect(button, 5.0, if open { LIT } else { RAISED });
        self.c.words(Set { colour: if open { TEXT } else { SOFT }, ..word }, &named, button[0] + 11.0, y + 32.0, At::Left, wide);
        chevron(&mut self.c, right - 14.0, y + 28.0, if open { TEXT } else { FAINT });
        self.hot(button, Hot::Rounds);

        let each = (right - x - 8.0) / 3.0;
        for (n, what) in [tr("Your fights"), tr("Whole lobby"), meant("Round", "Round, how it went")].into_iter().enumerate() {
            let at = [x + (each + 4.0) * n as f32, y + TITLE, each, 25.0];
            let (chosen, over) = (self.v.tab == n, self.v.over == Some(Hot::Tab(n)));
            self.c.rect(at, 4.0, if chosen { CHOSEN } else if over { LIT } else { RAISED });
            let set = set(Face::Strong, 11.0, if chosen { VIOLET } else if over { TEXT } else { SOFT }).apart(0.3);
            self.c.words(set, &up(what), at[0] + each / 2.0, y + TITLE + 16.5, At::Middle, each - 10.0);
            self.hot(at, Hot::Tab(n));
        }
        self.c.hair(self.x, y + TABS + 2.0, WIDE, HAIR);
    }

    fn fights(&mut self, fights: &[Fight]) {
        let (r, x, mut y) = (self.r, self.x, self.y);
        let (left, right, middle) = (x + PAD, x + WIDE - PAD, x + WIDE / 2.0);
        if fights.is_empty() {
            self.c.words(set(Face::Plain, 13.0, FAINT), tr("You had no fights this round."), middle, y + TABS + 48.0, At::Middle, WIDE - 2.0 * PAD);
            return;
        }
        let side = set(Face::Plain, 12.5, SOFT).apart(0.3);
        self.c.words(side, &up(tr("Outgoing")), left, y + 106.0, At::Left, 120.0);
        self.c.words(side, &up(tr("Incoming")), right, y + 106.0, At::Right, 120.0);
        if let Some(share) = r.converted() {
            let (a, b) = (format!("{share}%"), up(tr("dmg converted")));
            let bold = set(Face::Strong, 12.5, TEXT);
            let (aw, bw) = (self.c.wide(bold, &a), self.c.wide(LABEL, &b));
            let from = middle - (aw + bw + 5.0) / 2.0;
            self.c.words(bold, &a, from, y + 106.0, At::Left, 60.0);
            self.c.words(LABEL, &b, from + aw + 5.0, y + 106.0, At::Left, 170.0);
        }
        y += HEAD;
        let limbs = fights.iter().any(|f| f.out.hits.iter().chain(&f.into.hits).any(|&n| r.hits[n].limb.is_some()));
        for (n, f) in fights.iter().enumerate() {
            let row = [x, y, WIDE, ROW];
            if self.v.over == Some(Hot::Line(n)) {
                self.c.rect(row, 0.0, [0x1E, 0x1F, 0x23]);
            }
            self.c.hair(x, y, WIDE, HAIR);
            for (side, yours) in [(&f.out, true), (&f.into, false)] {
                if side.killed {
                    self.c.glow([if yours { x } else { x + WIDE - 46.0 }, y + 1.0, 46.0, ROW - 1.0], yours, RED, 0.62);
                }
                // Out from the middle on both sides alike.
                let out = |far: f32| if yours { middle - far } else { middle + far };
                let said = match () {
                    _ if side.killed && yours => tr("Killed"),
                    _ if side.killed => tr("Killed you"),
                    _ if side.lost > 0 && r.players[f.who].mate => tr("Teammate"),
                    _ if side.lost > 0 && yours && f.died => tr("Assist"),
                    _ => "",
                };
                let number = set(Face::Figures, 25.0, if side.lost > 0 { TEXT } else { FAINT });
                self.c.words(number, &side.lost.to_string(), out(163.0), y + if said.is_empty() { 39.5 } else { 33.0 }, At::Middle, 70.0);
                self.c.words(LABEL, &up(said), out(163.0), y + 48.0, At::Middle, 88.0);
                if limbs {
                    body(&mut self.c, r, side, out(98.0) - 10.6, y + 8.0, 0.96);
                    // How often each part was hit, beside that part.
                    use Limb::*;
                    for (part, down) in [(&[Head][..], 17.0), (&[Body, LeftArm, RightArm], 30.0), (&[LeftLeg, RightLeg], 47.0)] {
                        let (hits, _) = on(r, side, part);
                        if hits > 0 {
                            self.c.words(set(Face::Figures, 14.0, TEXT), &hits.to_string(), out(117.0), y + down, At::Middle, 22.0);
                        }
                    }
                }
            }
            // Who it was, with what: from the operator's icon on.
            let from = middle - if limbs { 76.0 } else { 104.0 };
            let art = icon(&r.players[f.who].operator, 34.0 * self.c.scale);
            if let Some(a) = &art {
                self.c.art(a, from, y + (ROW - 34.0) / 2.0);
            }
            let from = from + if art.is_some() { 44.0 } else { 0.0 };
            let room = middle + if limbs { 80.0 } else { 118.0 } - from;
            let main = if f.out.lost > 0 { &f.out } else { &f.into };
            let with = if main.with.is_empty() && main.headshot { tr("Headshot") } else { &main.with };
            self.c.words(set(Face::Strong, 13.5, TEXT), &name(r, f.who), from, y + if with.is_empty() { 35.5 } else { 28.5 }, At::Left, room);
            self.c.words(set(Face::Plain, 11.5, FAINT), with, from, y + 44.5, At::Left, room);
            self.hot(row, Hot::Line(n));
            y += ROW;
        }
        self.c.hair(x, y, WIDE, HAIR);
        let small = set(Face::Plain, 11.5, FAINT);
        let mut room = WIDE - 2.0 * PAD;
        if r.other() > 0 {
            room -= 14.0 + self.c.words(small, &crate::tf!("Other damage to you: {}", r.other()), right, y + 21.5, At::Right, room / 2.0);
        }
        self.c.words(small, tr("Hover a fight for the breakdown"), left, y + 21.5, At::Left, room);
    }

    fn lobby(&mut self, lobby: &[usize]) {
        let (r, x) = (self.r, self.x);
        let (left, right) = (x + PAD, x + WIDE - PAD);
        let ends = [right - 174.0, right - 122.0, right - 74.0, right];
        let mut y = self.y + TABS + 12.0;
        let small = set(Face::Plain, 11.5, FAINT);
        for (what, at) in [tr("Damage"), tr("Taken"), tr("Kills"), tr("Per round")].into_iter().zip(ends) {
            self.c.words(small, what, at, y + 18.0, At::Right, if at == right { 66.0 } else { 46.0 });
        }
        for mate in [true, false] {
            self.c.words(set(Face::Strong, 12.5, SOFT), tr(if mate { "Your team" } else { "Enemy team" }), left, y + 18.0, At::Left, 150.0);
            y += LINE;
            for (n, &who) in lobby.iter().enumerate().filter(|(_, p)| r.players[**p].mate == mate) {
                let (row, you) = ([x + 8.0, y, WIDE - 16.0, LINE], r.players[who].you);
                if self.v.over == Some(Hot::Line(n)) || you {
                    self.c.rect(row, 5.0, if self.v.over == Some(Hot::Line(n)) { RAISED } else { [0x1F, 0x20, 0x25] });
                }
                if let Some(a) = icon(&r.players[who].operator, 21.0 * self.c.scale) {
                    self.c.art(&a, left, y + 3.0);
                }
                self.c.words(set(if you { Face::Strong } else { Face::Plain }, 13.0, if you { VIOLET } else { TEXT }), &name(r, who), left + 30.0, y + 18.0, At::Left, 150.0);
                let sums = r.sums(who);
                // The same player in the match's other rounds.
                let same = |o: &Report| o.players.iter().position(|p| if you { p.you } else { !p.name.is_empty() && p.name == r.players[who].name }).map(|p| o.sums(p)[0]);
                let seen: Vec<u32> = self.v.rounds.iter().filter_map(same).collect();
                let average = if seen.is_empty() { sums[0] } else { (seen.iter().sum::<u32>() as f32 / seen.len() as f32).round() as u32 };
                for (k, (v, at)) in sums.into_iter().chain([average]).zip(ends).enumerate() {
                    let colour = if v == 0 { FAINT } else if k == 0 || k == 2 { TEXT } else { SOFT };
                    self.c.words(set(Face::Figures, 14.5, colour), &v.to_string(), at, y + 18.5, At::Right, 50.0);
                }
                self.hot(row, Hot::Line(n));
                y += LINE;
            }
            if mate {
                y += 10.0;
            }
        }
    }

    /// The round as it went, like the game's own list of kills.
    fn round(&mut self, moments: &[(i64, Option<i64>, Moment)]) {
        let (r, x) = (self.r, self.x);
        let mut y = self.y + TABS + 12.0;
        if moments.is_empty() {
            self.c.words(set(Face::Plain, 13.0, FAINT), tr("Nobody was hit this round."), x + WIDE / 2.0, y + LINE + 5.0, At::Middle, WIDE - 2.0 * PAD);
        }
        let middle = x + WIDE / 2.0 + 17.0;
        for (_, left, m) in moments {
            if let Some(t) = left {
                self.c.words(set(Face::Figures, 13.0, FAINT), &clock(*t), x + PAD, y + 18.0, At::Left, 40.0);
            }
            let (by, of, kill) = match m {
                Moment::Kill { by, of, .. } => (*by, *of, true),
                Moment::Hits { by, of, .. } => (*by, *of, false),
            };
            for (who, yours) in [(by, true), (Some(of), false)] {
                let Some(who) = who else { continue };
                let p = &r.players[who];
                let out = |far: f32| if yours { middle - far } else { middle + far };
                if let Some(a) = icon(&p.operator, 19.0 * self.c.scale) {
                    self.c.art(&a, out(67.0) - 9.5, y + 4.0);
                }
                let colour = if p.you { VIOLET } else if !kill { FAINT } else if p.mate { TEXT } else { SOFT };
                let words = set(if kill || p.you { Face::Strong } else { Face::Plain }, 12.5, colour);
                self.c.words(words, &name(r, who), out(81.0), y + 18.0, if yours { At::Right } else { At::Left }, if yours { 88.0 } else { 94.0 });
            }
            match m {
                Moment::Kill { with, headshot, .. } => {
                    // A ring with a cross through it, as the game marks a headshot.
                    let aim = if *headshot { 15.0 } else { 0.0 };
                    let words = set(Face::Plain, 11.0, SOFT);
                    let with = if with.is_empty() { tr("Killed") } else { with };
                    let wide = self.c.wide(words, with).min(114.0 - aim);
                    let from = middle - (wide + aim) / 2.0;
                    self.c.words(words, with, from, y + 18.0, At::Left, 114.0 - aim);
                    if *headshot {
                        let (cx, cy) = (from + wide + 10.0, y + 14.0);
                        for (dx, dy) in [(1.0, 0.0), (-1.0, 0.0), (0.0, 1.0), (0.0, -1.0)] {
                            self.c.stroke(&[[cx + dx * 1.6, cy + dy * 1.6], [cx + dx * 4.6, cy + dy * 4.6]], 1.2, HURT);
                        }
                        let ring: Vec<[f32; 2]> = (0..=20).map(|k| (k as f32 * std::f32::consts::TAU / 20.0).sin_cos()).map(|(s, k)| [cx + k * 3.3, cy + s * 3.3]).collect();
                        self.c.stroke(&ring, 1.0, HURT);
                    }
                }
                Moment::Hits { with, lost, gadget, .. } => {
                    let what = if *gadget && !with.is_empty() { with } else { tr("damage") };
                    let (number, words) = (set(Face::Figures, 13.0, SOFT), set(Face::Plain, 11.0, FAINT));
                    let lost = lost.to_string();
                    let first = self.c.wide(number, &lost);
                    let rest = self.c.wide(words, what).min(108.0 - first);
                    let from = middle - (first + 5.0 + rest) / 2.0;
                    self.c.words(number, &lost, from, y + 18.0, At::Left, 40.0);
                    self.c.words(words, what, from + first + 5.0, y + 18.0, At::Left, 108.0 - first);
                }
            }
            y += LINE;
        }
    }

    /// The rounds to choose from, the last one first.
    fn list(&mut self) {
        let right = self.x + WIDE - PAD;
        let n = self.v.rounds.len();
        let at = [right - 124.0, self.y + 45.0, 124.0, 26.0 * n as f32 + 8.0];
        self.c.shadow(at, 6.0);
        self.c.rect(at, 6.0, RAISED);
        // Whatever lies under it can't be reached.
        self.hots.clear();
        self.hot([right - 90.0, self.y + 14.0, 90.0, 27.0], Hot::Rounds);
        for k in 0..n {
            let row = [at[0] + 4.0, at[1] + 4.0 + 26.0 * (n - 1 - k) as f32, at[2] - 8.0, 26.0];
            let (chosen, over) = (k == self.v.picked, self.v.over == Some(Hot::Round(k)));
            if over {
                self.c.rect(row, 4.0, LIT);
            }
            let words = set(if chosen { Face::Strong } else { Face::Plain }, 13.0, if chosen { VIOLET } else if over { TEXT } else { SOFT });
            self.c.words(words, &crate::tf!("Round {}", self.v.rounds[k].number + 1), row[0] + 10.0, row[1] + 17.5, At::Left, 90.0);
            self.hot(row, Hot::Round(k));
        }
    }

    fn beside(&mut self, x: f32, high: f32) {
        self.c.shadow([x, self.y, BESIDE, high], 10.0);
        self.c.rect([x, self.y, BESIDE, high], 10.0, PANEL);
    }

    /// One fight, hit by hit: who won it, who hit first, both healths over it, where the hits
    /// landed, and every one of them.
    fn fight(&mut self, f: &Fight, x: f32) {
        let r = self.r;
        let Some(me) = r.me() else { return };
        let (left, right) = (x + PAD, x + BESIDE - PAD);
        let Closer { hits, rows, shown, extras, place, most, chart, above, landing, high } = closer(&self.c, r, f, self.v.room);
        self.beside(x, high);

        let mut y = self.y;
        let art = icon(&r.players[f.who].operator, 38.0 * self.c.scale);
        if let Some(a) = &art {
            self.c.art(a, left, y + 18.0);
        }
        let from = left + if art.is_some() { 50.0 } else { 0.0 };
        self.c.words(set(Face::Title, 17.0, TEXT), &name(r, f.who), from, y + 33.0, At::Left, right - from);
        let verdict = match (f.out.killed, f.into.killed) {
            (true, false) => tr("You won the duel"),
            (false, true) => tr("They won the duel"),
            (true, true) => tr("You killed each other"),
            _ => tr("Nobody won the duel"),
        };
        self.c.words(set(Face::Plain, 13.0, SOFT), verdict, from, y + 52.0, At::Left, right - from);
        // Who hit first, and how long the other took to hit back.
        if let Some(first) = hits.first() {
            let mine = first.by == Some(me);
            let back = hits.iter().find(|h| h.by != first.by).map(|h| (h.when - first.when) as f32 / 1000.0).map(|s| if s < 10.0 { format!("{s:.2}") } else { format!("{s:.0}") });
            let said = match (mine, back) {
                (true, Some(s)) => crate::tf!("You hit first, they hit back after {} s", s),
                (false, Some(s)) => crate::tf!("They hit first, you hit back after {} s", s),
                (true, None) => tr("You hit first, they never hit back").to_string(),
                (false, None) => tr("They hit first, you never hit back").to_string(),
            };
            self.c.words(set(Face::Plain, 12.0, FAINT), &said, left, y + 74.0, At::Left, right - left);
        }
        y += 84.0;
        if chart > 0.0 {
            self.health(&hits, me, f.who, [left, y + 6.0, right - left, 64.0]);
            y += chart;
        }
        if landing > 0.0 {
            self.c.hair(x, y, BESIDE, HAIR);
            for (n, side) in [&f.out, &f.into].into_iter().enumerate() {
                let (l, e, half) = (left + (HALF + BETWEEN) * n as f32, left + (HALF + BETWEEN) * n as f32 + HALF, HALF);
                self.c.words(LABEL, &up(tr(if n == 0 { "Outgoing" } else { "Incoming" })), l, y + 20.0, At::Left, half);
                self.c.words(set(Face::Strong, 13.0, TEXT), &side.with, l, y + 36.5, At::Left, half);
                for (k, line) in extras[n].iter().enumerate() {
                    self.c.words(EXTRA, line, l, y + 51.0 + 14.0 * k as f32, At::Left, half);
                }
                let top = y + above;
                body(&mut self.c, r, side, l, top, 1.32);
                let there = landed(r, side);
                if there.is_empty() {
                    self.c.words(set(Face::Plain, 12.0, FAINT), tr("No hits"), l + 37.0, top + 34.0, At::Left, half - 37.0);
                }
                let last = side.hits.last().filter(|_| side.killed).and_then(|&n| r.hits[n].limb);
                let mut ly = top + ((most as f32 * 17.0).max(64.0) - there.len() as f32 * 17.0) / 2.0;
                let number = there.iter().map(|l| self.c.wide(set(Face::Figures, 15.0, TEXT), &l.1.1.to_string())).fold(0.0, f32::max);
                for (limb, (hits, lost)) in there {
                    self.c.words(set(Face::Figures, 15.0, if last == Some(limb) { HURT } else { TEXT }), &lost.to_string(), e, ly + 13.0, At::Right, 40.0);
                    let often = self.c.words(set(Face::Plain, 11.0, FAINT), &format!("{hits}\u{d7}"), e - number - 5.0, ly + 12.5, At::Right, 24.0);
                    self.c.words(set(Face::Plain, 12.0, SOFT), tr(limb_name(limb)), l + 37.0, ly + 12.5, At::Left, half - 37.0 - number - often - 9.0);
                    ly += 17.0;
                }
            }
            y += landing;
        }
        if shown > 0 {
            self.c.hair(x, y, BESIDE, HAIR);
            y += 8.0;
            let small = set(Face::Plain, 11.5, FAINT);
            for Listed { hit: h, times, lost, left: now } in &rows[..shown] {
                let mine = h.by == Some(me);
                let number = set(Face::Figures, 15.0, if *now == 0 { HURT } else { TEXT });
                // What you did on the left of the clock, what they did on its right.
                let middle = x + BESIDE / 2.0;
                if let Some(t) = h.clock {
                    self.c.words(set(Face::Figures, 13.0, FAINT), &clock(t), middle, y + 14.0, At::Middle, 34.0);
                }
                self.c.words(number, &lost.to_string(), if mine { left + 26.0 } else { right }, y + 14.5, At::Right, 40.0);
                // With what, where that isn't the gun named above.
                let side = if mine { &f.out } else { &f.into };
                let other = Some(&h.with).filter(|w| !w.is_empty() && **w != side.with);
                let far = h.far.filter(|_| !h.gadget && other.is_none()).map(|m| crate::tf!("{} m", format!("{m:.0}")));
                let limb = h.limb.map(|l| tr(limb_name(l)));
                let what = match () {
                    _ if *times > 1 => format!("{} {times}\u{d7}", h.with),
                    _ if h.gadget && !h.with.is_empty() => h.with.clone(),
                    _ if limb.is_some() => limb.into_iter().chain(other.map(|w| w.as_str())).collect::<Vec<_>>().join(", "),
                    // Not where it landed, then at least what it left.
                    _ if *now == 0 => tr("Killed").to_string(),
                    _ => crate::tf!("{} health left", now),
                };
                let (from, end) = if mine { (left + 38.0, middle - 26.0) } else { (middle + 26.0, right - 38.0) };
                let used = far.map_or(0.0, |m| 8.0 + if mine { self.c.words(small, &m, end, y + 14.0, At::Right, 34.0) } else { self.c.words(small, &m, from, y + 14.0, At::Left, 34.0) });
                let (at, side) = if mine { (from, At::Left) } else { (end, At::Right) };
                self.c.words(set(Face::Plain, 12.0, SOFT), &what, at, y + 14.0, side, end - from - used);
                y += 20.0;
            }
            if rows.len() > shown {
                self.c.words(set(Face::Plain, 11.5, FAINT), &crate::tf!("and {} more", rows.len() - shown), x + BESIDE / 2.0, y + 14.0, At::Middle, 200.0);
                y += 20.0;
            }
            y += 6.0;
        }
        if let Some(h) = place {
            self.c.hair(x, y, BESIDE, HAIR);
            // Both where they stood, you first, whoever made the hit.
            let (yours, theirs) = if h.by == Some(me) { (&h.rooms[0], &h.rooms[1]) } else { (&h.rooms[1], &h.rooms[0]) };
            let mut said = if yours == theirs { crate::tf!("Both in {}", yours) } else { crate::tf!("You in {}, them in {}", yours, theirs) };
            let above = h.higher.map(|m| if h.by == Some(me) { m } else { -m }).filter(|m| m.abs() >= 1.5);
            if let Some(m) = above {
                let far = format!("{:.0}", m.abs());
                said += ". ";
                said += &if m > 0.0 { crate::tf!("They were {} m higher", far) } else { crate::tf!("You were {} m higher", far) };
            }
            self.c.words(set(Face::Plain, 11.5, FAINT), &said, left, y + 21.5, At::Left, right - left);
        }
    }

    /// Both players' health from the first hit to the last, against the round's clock.
    fn health(&mut self, hits: &[&Hit], me: usize, them: usize, [x, y, w, h]: [f32; 4]) {
        let r = self.r;
        let (Some(first), Some(last)) = (hits.first(), hits.last()) else { return };
        let long = (last.when - first.when) as f32;
        let edge = (long * 0.08).max(120.0);
        let (from, to) = (first.when as f32 - edge, last.when as f32 + edge);
        // Others may have hit either of them meanwhile.
        let of = |who: usize| r.hits.iter().filter(move |h| h.of == who && h.when >= first.when && h.when <= last.when).collect::<Vec<_>>();
        let start = |who: usize| of(who).first().map_or_else(|| r.hits.iter().rfind(|h| h.of == who && h.when < first.when).map(|h| h.left), |h| Some(h.left + h.lost));
        let whole = [me, them].iter().flat_map(|&p| r.hits.iter().filter(move |h| h.of == p)).map(|h| h.left + h.lost).max().unwrap_or(100).max(100) as f32;
        let plot = w - 78.0;
        let place = |when: f32, health: f32| [x + (when - from) / (to - from) * plot, y + h - health / whole * (h - 4.0)];
        self.c.hair(x, y + h, plot, HAIR);
        let mut ends = Vec::new();
        for (who, colour) in [(them, SOFT), (me, VIOLET)] {
            // Somebody nothing ever hit was whole all along.
            let mut health = start(who).map_or(whole, |v| v as f32);
            let mut line = vec![place(from, health)];
            let mut marks = Vec::new();
            for h in of(who) {
                let before = (h.left + h.lost) as f32;
                line.extend([place(h.when as f32, health), place(h.when as f32, before), place(h.when as f32, h.left as f32)]);
                health = h.left as f32;
                marks.push((place(h.when as f32, health), h.left == 0));
            }
            // A life's line ends with it.
            if health > 0.0 {
                line.push(place(to, health));
            }
            line.dedup();
            self.c.stroke(&line, 1.8, colour);
            for ([mx, my], dead) in marks {
                self.c.dot(mx, my, 4.2, PANEL);
                self.c.dot(mx, my, 2.8, if dead { HURT } else { colour });
            }
            ends.push((line.last().map_or(y, |p| p[1]), who, colour, health));
        }
        // Their names at the ends of the lines, kept from running into each other.
        let close = (ends[0].0 - ends[1].0).abs();
        if close < 15.0 {
            let (a, b) = if ends[0].0 < ends[1].0 { (0, 1) } else { (1, 0) };
            ends[a].0 -= (15.0 - close) / 2.0;
            ends[b].0 += (15.0 - close) / 2.0;
        }
        for (at, who, colour, health) in ends {
            let at = at.clamp(y + 2.0, y + h) + 4.0;
            let number = self.c.words(set(Face::Figures, 14.0, colour), &format!("{health:.0}"), x + plot + 8.0, at, At::Left, 28.0);
            let word = if who == me { meant("You", "You, the player") } else { tr("Them") };
            self.c.words(set(Face::Plain, 11.0, FAINT), word, x + plot + 8.0 + number + 5.0, at - 0.5, At::Left, 65.0 - number);
        }
        let ticks = set(Face::Figures, 12.0, FAINT);
        if let Some(t) = first.clock {
            self.c.words(ticks, &clock(t), place(first.when as f32, 0.0)[0].max(x), y + h + 15.0, At::Left, 40.0);
        }
        if let Some(t) = last.clock.filter(|t| first.clock.is_some_and(|f| clock(f) != clock(*t))) {
            self.c.words(ticks, &clock(t), place(last.when as f32, 0.0)[0], y + h + 15.0, At::Right, 40.0);
        }
    }

    /// One player's round: whom they hurt, and who hurt them.
    fn player(&mut self, who: usize, x: f32) {
        let r = self.r;
        let (left, right) = (x + PAD, x + BESIDE - PAD);
        let met: Vec<(usize, Side, Side)> = (0..r.players.len())
            .filter(|&o| o != who)
            .map(|o| (o, r.side(who, o), r.side(o, who)))
            .filter(|(_, a, b)| a.lost + b.lost > 0 || a.killed || b.killed)
            .collect();
        self.beside(x, 96.0 + LINE * met.len().max(1) as f32 + 10.0);
        let mut y = self.y;
        let art = icon(&r.players[who].operator, 38.0 * self.c.scale);
        if let Some(a) = &art {
            self.c.art(a, left, y + 16.0);
        }
        let from = left + if art.is_some() { 50.0 } else { 0.0 };
        self.c.words(set(Face::Title, 17.0, TEXT), &name(r, who), from, y + 32.0, At::Left, right - from);
        self.c.words(set(Face::Plain, 12.0, FAINT), &calm(&r.players[who].operator), from, y + 50.0, At::Left, right - from);
        self.c.hair(x, y + 66.0, BESIDE, HAIR);
        let side = set(Face::Plain, 11.5, SOFT).apart(0.3);
        self.c.words(side, &up(tr("Outgoing")), left, y + 86.0, At::Left, 110.0);
        self.c.words(side, &up(tr("Incoming")), right, y + 86.0, At::Right, 110.0);
        y += 96.0;
        if met.is_empty() {
            self.c.words(set(Face::Plain, 12.5, FAINT), tr("No fights this round."), x + BESIDE / 2.0, y + 17.0, At::Middle, right - left);
        }
        for (o, out, into) in &met {
            for (s, at, end) in [(out, left + 32.0, At::Right), (into, right, At::Right)] {
                let colour = if s.killed { HURT } else if s.lost > 0 { TEXT } else { FAINT };
                self.c.words(set(Face::Figures, 15.0, colour), &s.lost.to_string(), at, y + 18.5, end, 40.0);
            }
            if let Some(a) = icon(&r.players[*o].operator, 19.0 * self.c.scale) {
                self.c.art(&a, left + 62.0, y + 4.0);
            }
            let you = r.players[*o].you;
            self.c.words(set(if you { Face::Strong } else { Face::Plain }, 12.5, if you { VIOLET } else { TEXT }), &name(r, *o), left + 90.0, y + 18.0, At::Left, 170.0);
            y += LINE;
        }
    }
}
