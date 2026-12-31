//! What the panels over the game share: their colours after the settings, pictures of operators
//! and guns, tooltips, scrolling, and how several drawings become one window.

use super::cfg::{Cfg, Letters, Rgb, Which};
use super::ink::{At, Colour, Face, Ink, Set, set};
use crate::toast::Art;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

pub fn mix(a: Colour, b: Colour, much: f32) -> Colour {
    let m = much.clamp(0.0, 1.0);
    [0, 1, 2].map(|k| (a[k] as f32 + (b[k] as f32 - a[k] as f32) * m).round() as u8)
}

/// How well one colour can be read on another: 4.5 and more is enough for small words.
pub fn contrast(a: Colour, b: Colour) -> f32 {
    let light = |c: Colour| {
        let part = |v: u8| {
            let v = v as f32 / 255.0;
            if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
        };
        0.2126 * part(c[0]) + 0.7152 * part(c[1]) + 0.0722 * part(c[2])
    };
    let (a, b) = (light(a), light(b));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

/// A team's colour as letters and lines have it: the same hue, bright enough to read on a dark
/// ground. The two to begin with are the design's own.
fn bright(c: Rgb) -> Colour {
    let looks = super::cfg::Looks::default();
    match c {
        c if c == looks.blue => [0x60, 0xB3, 0xFF],
        c if c == looks.red => [0xFF, 0x69, 0x6D],
        _ => {
            let [h, s, _] = hsl(c);
            rgb([h, if s < 0.08 { s } else { s.max(0.75) }, 0.70])
        }
    }
}

fn hsl(c: Rgb) -> [f32; 3] {
    let [r, g, b] = c.map(|v| v as f32 / 255.0);
    let (hi, lo) = (r.max(g).max(b), r.min(g).min(b));
    let (l, d) = ((hi + lo) / 2.0, hi - lo);
    if d == 0.0 {
        return [0.0, 0.0, l];
    }
    let h = if hi == r { (g - b) / d + if g < b { 6.0 } else { 0.0 } } else if hi == g { (b - r) / d + 2.0 } else { (r - g) / d + 4.0 };
    [h / 6.0, d / (1.0 - (2.0 * l - 1.0).abs()), l]
}

fn rgb([h, s, l]: [f32; 3]) -> Colour {
    let c = (1.0 - (2.0 * l - 1.0).abs()) * s;
    let part = |n: f32| {
        let k = (n + h * 12.0) % 12.0;
        l - c / 2.0 * (k - 3.0).min(9.0 - k).clamp(-1.0, 1.0)
    };
    [part(0.0), part(8.0), part(4.0)].map(|v| (v * 255.0).round().clamp(0.0, 255.0) as u8)
}

/// The colours of a panel, and how it is drawn.
#[derive(Clone, PartialEq, Debug)]
pub struct Pal {
    pub panel: Colour,
    pub raised: Colour,
    pub lit: Colour,
    pub hair: Colour,
    pub text: Colour,
    pub soft: Colour,
    pub faint: Colour,
    pub chosen: Colour,
    /// The row under the pointer.
    pub over: Colour,
    /// A body nothing hit.
    pub whole: Colour,
    pub accent: Colour,
    pub you: Colour,
    /// The two teams, yours first: to fill with, and to write with.
    pub deep: [Colour; 2],
    pub team: [Colour; 2],
    pub party: [Colour; 4],
    pub back: f32,
    pub head: f32,
    pub tip: f32,
    pub beside: f32,
    pub border: f32,
    pub line: f32,
    pub round: f32,
    pub rows: f32,
    pub gap: f32,
    pub icons: f32,
    pub badges: f32,
    pub guns: f32,
    pub shadow: bool,
    pub letters: Letters,
    pub larger: f32,
    pub bold: bool,
}

impl Pal {
    pub fn of(c: &Cfg, which: Which) -> Pal {
        let (l, k) = (c.look(which), &c.looks);
        // White stands on these; a colour of the player's own may be too light for that.
        let deep = c.sides().map(|d| (0..20).map(|k| mix(d, [0; 3], k as f32 * 0.05)).find(|&d| contrast([0xF3, 0xF4, 0xF5], d) >= 4.6).unwrap_or(d));
        let far = |a: Colour, b: Colour, much: f32| mix(a, b, (much * k.hover).min(1.0));
        let mut p = Pal {
            panel: [0x16, 0x17, 0x1A],
            raised: [0x24, 0x26, 0x2B],
            lit: [0x31, 0x33, 0x3A],
            hair: [0x2B, 0x2D, 0x33],
            text: k.text,
            soft: k.soft,
            faint: mix(k.soft, [0x16, 0x17, 0x1A], 0.26),
            chosen: [0x3B, 0x3D, 0x42],
            over: [0; 3],
            whole: [0x77, 0x7B, 0x83],
            accent: k.accent,
            you: k.you,
            deep,
            team: deep.map(bright),
            party: k.party,
            back: l.back,
            head: l.head,
            tip: l.tip,
            beside: l.panel,
            border: l.border,
            line: l.line,
            round: l.round,
            rows: l.rows,
            gap: l.gap,
            icons: l.icons,
            badges: l.badges,
            guns: l.guns,
            shadow: l.shadow && !c.speed.low,
            letters: k.font,
            larger: l.letters,
            bold: l.bold,
        };
        if k.contrast {
            (p.panel, p.raised, p.lit, p.hair) = ([4, 4, 5], [0x20, 0x21, 0x25], [0x3A, 0x3C, 0x44], [0x5A, 0x5D, 0x66]);
            (p.text, p.soft, p.faint, p.whole) = ([255; 3], [0xE6, 0xE8, 0xEC], [0xC4, 0xC7, 0xCE], [0x9A, 0x9E, 0xA6]);
            (p.back, p.head, p.tip, p.beside, p.border) = (1.0, 1.0, 1.0, 1.0, l.border.max(0.9));
            p.team = p.team.map(|c| mix(c, [255; 3], 0.25));
        }
        p.over = far(p.panel, p.lit, 0.30);
        p
    }

    /// The colour a team is written in.
    pub fn side(&self, mate: bool) -> Colour {
        self.team[!mate as usize]
    }

    /// Something to draw on, with the letters as they are set.
    pub fn ink(&self, w: f32, h: f32, scale: f32) -> Ink {
        let mut c = Ink::new(w, h, scale);
        (c.letters, c.larger, c.bold) = (self.letters, self.larger, self.bold);
        c
    }

    /// How much clear ground there is around a panel for its shadow.
    pub fn edge(&self) -> f32 {
        if self.shadow { 14.0 } else { 1.0 }
    }

    /// A panel's ground, its shadow and its border.
    pub fn ground(&self, c: &mut Ink, at: [f32; 4], solid: f32) {
        if self.shadow {
            c.shade(at, self.round, 12.0, 0.34);
        }
        c.clear(at, self.round);
        c.tint(at, self.round, self.panel, solid);
        c.frame(at, self.round, self.line, mix(self.hair, [255; 3], 0.18), self.border);
    }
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

pub fn up(text: &str) -> String {
    text.to_uppercase()
}

// ---- pictures ----

/// Pictures at the sizes they were asked for, so that none is read or shrunk twice.
static KEPT: Mutex<Option<HashMap<(String, u32), Option<Arc<Art>>>>> = Mutex::new(None);
const MOST: usize = 600;

fn kept(name: &str, side: f32, read: impl FnOnce() -> Option<Art>) -> Option<Arc<Art>> {
    let key = (name.to_string(), side.round().max(1.0) as u32);
    let mut all = KEPT.lock().unwrap_or_else(|e| e.into_inner());
    let all = all.get_or_insert_with(HashMap::new);
    if let Some(a) = all.get(&key) {
        return a.clone();
    }
    if all.len() >= MOST {
        all.clear();
    }
    let art = read().map(|a| Arc::new(a.sized(key.1)));
    all.insert(key, art.clone());
    art
}

/// Forgets every picture, so that they are read again.
pub fn forget_pictures() {
    *KEPT.lock().unwrap_or_else(|e| e.into_inner()) = None;
}

/// How many pictures are kept.
pub fn pictures() -> usize {
    KEPT.lock().unwrap_or_else(|e| e.into_inner()).as_ref().map_or(0, HashMap::len)
}

/// How an operator is called in file names and addresses.
pub fn slug(operator: &str) -> String {
    let plain = |c: char| match c {
        'ä' | 'ã' | 'á' | 'å' => 'a',
        'ø' | 'ó' | 'ö' => 'o',
        'é' => 'e',
        ' ' => '-',
        c => c,
    };
    operator.to_lowercase().chars().map(plain).collect()
}

/// An operator's own icon, by the name the game writes, so many dots wide.
pub fn icon(operator: &str, side: f32) -> Option<Arc<Art>> {
    if operator.is_empty() {
        return None;
    }
    let slug = slug(operator);
    kept(&slug, side, || Art::of(crate::operator_art::art(&slug)?.1))
}

/// A picture out of the program itself, kept under a name.
pub fn picture(name: &str, png: &'static [u8], side: f32) -> Option<Arc<Art>> {
    kept(name, side, || Art::of(png))
}

/// A picture that is worked out, for as many dots as it is to be wide, kept under a name that
/// says everything it depends on.
pub fn made(name: &str, side: f32, paint: impl FnOnce(u32) -> Art) -> Option<Arc<Art>> {
    kept(name, side, || Some(paint(side.round().max(1.0) as u32)))
}

/// Somebody nobody knows the operator of: a head and shoulders on a square.
pub fn nobody(c: &mut Ink, pal: &Pal, x: f32, y: f32, side: f32) {
    c.rect([x, y, side, side], side * 0.12, pal.raised);
    let (m, dim) = (x + side / 2.0, mix(pal.raised, pal.soft, 0.45));
    c.dot(m, y + side * 0.38, side * 0.15, dim);
    c.shape(&[[0.24, 0.80, 0.0], [0.28, 0.62, 0.08], [0.42, 0.56, 0.06], [0.58, 0.56, 0.06], [0.72, 0.62, 0.08], [0.76, 0.80, 0.0]], x, y, side, dim);
}

pub fn operator(c: &mut Ink, pal: &Pal, name: &str, x: f32, y: f32, side: f32) {
    match icon(name, side * c.scale) {
        Some(a) => c.art(&a, x, y),
        None => nobody(c, pal, x, y, side),
    }
}

/// The room a gun's picture has at its usual size: long ones fill the width, pistols the height.
const GUN: [f32; 2] = [42.0, 14.0];

/// Draws a gun by its name, all of it in that colour, with its left end there and its middle on
/// that line, and gives how wide it came out: nothing for what isn't a gun with a picture.
pub fn draw_gun(c: &mut Ink, name: &str, x: f32, y: f32, zoom: f32, colour: Colour) -> Option<f32> {
    let (name, png) = crate::gun_art::art(name)?;
    let [wide, high] = crate::gun_art::size(png).map(|n| n.max(1) as f32);
    let by = (GUN[0] / wide).min(GUN[1] / high) * zoom;
    // Pictures are kept square: this one lies across the middle of its square.
    let side = wide.max(high) * by;
    let art = kept(&format!("gun {name}"), side * c.scale, || {
        let gun = image::load_from_memory(png).ok()?.to_rgba8();
        let side = gun.width().max(gun.height());
        let mut field = image::RgbaImage::new(side, side);
        image::imageops::replace(&mut field, &gun, ((side - gun.width()) / 2).into(), ((side - gun.height()) / 2).into());
        // The colours of what is half clear are as much less, as everywhere in `Art`.
        field.pixels_mut().for_each(|p| p.0 = [p.0[3]; 4]);
        Some(Art { side, dots: field.into_raw() })
    })?;
    c.stain(&art, x - (side - wide * by) / 2.0, y - side / 2.0, colour);
    Some(wide * by)
}

/// Padloom's own logo, as large as that.
pub fn logo(c: &mut Ink, x: f32, y: f32, side: f32) {
    if let Some(a) = picture("padloom", include_bytes!("../../assets/padloom-icon.png"), side * c.scale) {
        c.art(&a, x, y);
    }
}

/// What a name is written in once the player is dead.
pub const FALLEN: Colour = [0xF4, 0x40, 0x3A];

/// The cross over somebody who is dead: over their operator, and a little beyond.
pub fn cross_out(c: &mut Ink, x: f32, y: f32, side: f32) {
    let big = side * 1.12;
    if let Some(a) = picture("dead", include_bytes!("../../assets/siege/dead.png"), big * c.scale) {
        c.art(&a, x - (big - side) / 2.0, y - (big - side) / 2.0);
    }
}

/// The plug the game marks somebody with who has no connection to the match, around a middle.
pub fn unplugged(c: &mut Ink, x: f32, y: f32, side: f32, colour: Colour) {
    let zoom = side / 24.0;
    let mut line = |points: &[[f32; 2]]| c.stroke(&points.iter().map(|p| [x + p[0] * zoom, y + p[1] * zoom]).collect::<Vec<_>>(), 1.9 * zoom, colour);
    line(&[[-3.2, -10.0], [-3.2, -5.0]]);
    line(&[[3.2, -10.0], [3.2, -5.0]]);
    line(&[[-6.4, -5.0], [6.4, -5.0], [6.4, 0.2], [2.6, 4.6], [-2.6, 4.6], [-6.4, 0.2], [-6.4, -5.0]]);
    line(&[[0.0, 4.6], [0.0, 10.0]]);
}

/// The game's sign for reverse friendly fire: a triangle whose line turns back on itself and ends
/// in an arrow. Around the middle of it, `wide` from corner to corner.
pub fn reversed(c: &mut Ink, x: f32, y: f32, wide: f32, colour: Colour) {
    const LINE: [[f32; 3]; 9] = [[0.0, -7.8, 0.0], [12.2, 7.8, 0.0], [-9.0, 7.8, 0.0], [-2.2, 3.6, 0.0], [-2.2, 5.1, 0.0], [6.65, 5.1, 0.0], [0.0, -3.4, 0.0], [-4.85, 2.8, 0.0], [-6.98, 1.14, 0.0]];
    c.shape(&LINE, x, y, wide / 24.4, colour);
}

// ---- small signs ----

/// A pointed bracket: down, up, to the left or to the right.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Way {
    Down,
    Up,
    Left,
    Right,
}

pub fn bracket(c: &mut Ink, x: f32, y: f32, way: Way, colour: Colour) {
    let p: [[f32; 2]; 3] = match way {
        Way::Down => [[-3.6, -1.8], [0.0, 1.8], [3.6, -1.8]],
        Way::Up => [[-3.6, 1.8], [0.0, -1.8], [3.6, 1.8]],
        Way::Left => [[1.8, -3.6], [-1.8, 0.0], [1.8, 3.6]],
        Way::Right => [[-1.8, -3.6], [1.8, 0.0], [-1.8, 3.6]],
    };
    c.stroke(&p.map(|p| [x + p[0], y + p[1]]), 1.3, colour);
}

pub fn cross(c: &mut Ink, x: f32, y: f32, r: f32, colour: Colour) {
    c.stroke(&[[x - r, y - r], [x + r, y + r]], 1.3, colour);
    c.stroke(&[[x - r, y + r], [x + r, y - r]], 1.3, colour);
}

/// A ring with a cross through it, as the game marks a headshot.
pub fn aim(c: &mut Ink, x: f32, y: f32, colour: Colour) {
    for (dx, dy) in [(1.0, 0.0), (-1.0, 0.0), (0.0, 1.0), (0.0, -1.0)] {
        c.stroke(&[[x + dx * 1.6, y + dy * 1.6], [x + dx * 4.6, y + dy * 4.6]], 1.2, colour);
    }
    c.ring(x, y, 3.3, 1.0, colour, 1.0);
}

pub fn pin(c: &mut Ink, x: f32, y: f32, colour: Colour, full: bool) {
    let head: &[[f32; 3]] = &[[3.0, 0.0, 0.5], [8.0, 0.0, 0.5], [7.4, 3.6, 0.3], [9.6, 6.0, 0.6], [1.4, 6.0, 0.6], [3.6, 3.6, 0.3]];
    if full {
        c.shape(head, x - 5.5, y - 5.5, 1.0, colour);
    } else {
        let p: Vec<[f32; 2]> = head.iter().chain(&head[..1]).map(|p| [x - 5.5 + p[0], y - 5.5 + p[1]]).collect();
        c.stroke(&p, 1.1, colour);
    }
    c.stroke(&[[x, y + 0.5], [x, y + 5.0]], 1.1, colour);
}

/// A round's clock: "1:42".
pub fn clock(left: i64) -> String {
    let s = (left.max(0) + 999) / 1000;
    format!("{}:{:02}", s / 60, s % 60)
}

/// So long, as short as it can be said: "180 ms", "2.4 s", "18 s".
pub fn span(ms: i64) -> String {
    match ms.max(0) {
        ms if ms < 1000 => crate::tf!("{} ms", ms),
        ms if ms < 10_000 => crate::tf!("{} s", format!("{:.1}", ms as f32 / 1000.0)),
        ms => crate::tf!("{} s", ms / 1000),
    }
}

// ---- what is on a drawing, and several of them as one ----

pub type Area = [i32; 4];

pub fn inside(a: &Area, (x, y): (i32, i32)) -> bool {
    x >= a[0] && x < a[2] && y >= a[1] && y < a[3]
}

/// Something drawn: where the panel itself is on it, and what the pointer can be on. The last
/// one that is under the pointer counts.
pub struct Sheet<H> {
    pub w: i32,
    pub h: i32,
    pub dots: Vec<u8>,
    pub panel: Area,
    pub hots: Vec<(Area, H)>,
}

impl<H: Copy> Sheet<H> {
    /// Where on the picture something is that has a hot place.
    pub fn place(&self, find: impl Fn(&H) -> bool) -> Option<Area> {
        self.hots.iter().rev().find(|h| find(&h.1)).map(|h| h.0)
    }

    pub fn of(c: Ink, panel: [f32; 4], hots: Vec<(Area, H)>) -> Self {
        let s = c.scale;
        let [x, y, w, h] = panel;
        let at = [x, y, x + w, y + h].map(|v| (v * s).round() as i32);
        let [fx, fy] = c.from;
        Self { w: c.w, h: c.h, panel: [at[0] + fx, at[1] + fy, at[2] + fx, at[3] + fy], hots, dots: c.done() }
    }

    pub fn under(&self, at: (i32, i32)) -> Option<H> {
        self.hots.iter().rev().find(|h| inside(&h.0, at)).map(|h| h.1)
    }
}

/// One of the drawings on a window: its dots, how wide and high, where on the desk its corner
/// is, and how much of it shows.
pub struct Piece<'a> {
    pub dots: &'a [u8],
    pub w: i32,
    pub h: i32,
    pub at: [i32; 2],
    pub seen: f32,
}

impl<'a> Piece<'a> {
    pub fn of<H>(s: &'a Sheet<H>, at: [i32; 2], seen: f32) -> Self {
        Self { dots: &s.dots, w: s.w, h: s.h, at, seen }
    }
}

pub struct Merged {
    pub at: [i32; 2],
    pub size: [i32; 2],
    pub dots: Vec<u8>,
}

/// Lays drawings over each other, the first at the bottom.
pub fn merge(pieces: &[Piece]) -> Merged {
    let Some(first) = pieces.first() else { return Merged { at: [0; 2], size: [0; 2], dots: Vec::new() } };
    let mut area = [first.at[0], first.at[1], first.at[0] + first.w, first.at[1] + first.h];
    for p in pieces {
        area = [area[0].min(p.at[0]), area[1].min(p.at[1]), area[2].max(p.at[0] + p.w), area[3].max(p.at[1] + p.h)];
    }
    let (w, h) = ((area[2] - area[0]) as usize, (area[3] - area[1]) as usize);
    // The first is alone at the bottom: taken as it is, unless something reaches out beside it.
    let whole = area == [first.at[0], first.at[1], first.at[0] + first.w, first.at[1] + first.h] && first.seen >= 1.0;
    let mut dots = if whole { first.dots.to_vec() } else { vec![0u8; w * h * 4] };
    for p in &pieces[whole as usize..] {
        let (left, top, wide) = ((p.at[0] - area[0]) as usize, (p.at[1] - area[1]) as usize, p.w as usize * 4);
        let seen = (p.seen.clamp(0.0, 1.0) * 256.0) as u32;
        for (y, line) in p.dots.chunks_exact(wide.max(1)).enumerate() {
            let from = ((top + y) * w + left) * 4;
            let under = &mut dots[from..from + wide];
            for (u, d) in under.chunks_exact_mut(4).zip(line.chunks_exact(4)) {
                if d[3] == 0 {
                    continue;
                }
                if d[3] == 255 && seen == 256 {
                    u.copy_from_slice(d);
                    continue;
                }
                let clear = 255 - (d[3] as u32 * seen >> 8);
                for k in 0..4 {
                    u[k] = ((d[k] as u32 * seen >> 8) + (u[k] as u32 * clear + 127) / 255).min(255) as u8;
                }
            }
        }
    }
    Merged { at: [area[0], area[1]], size: [w as i32, h as i32], dots }
}

// ---- tooltips ----

/// A tooltip: a heading, then lines, each a word and what there is of it.
#[derive(Clone, PartialEq, Debug, Default)]
pub struct Tip {
    pub head: String,
    /// What the heading's colour stands for, if anything.
    pub tint: Option<Colour>,
    pub icon: String,
    pub lines: Vec<(String, String)>,
    /// A sentence under them.
    pub note: String,
}

impl Tip {
    pub fn new(head: impl Into<String>) -> Self {
        Tip { head: head.into(), ..Default::default() }
    }

    pub fn line(mut self, what: impl Into<String>, value: impl Into<String>) -> Self {
        let value = value.into();
        if !value.is_empty() {
            self.lines.push((what.into(), value));
        }
        self
    }

    pub fn note(mut self, note: impl Into<String>) -> Self {
        self.note = note.into();
        self
    }

    /// Drawn no wider than `room`.
    pub fn draw(&self, pal: &Pal, scale: f32, room: f32) -> Sheet<()> {
        let (head, what, value, note) = (set(Face::Strong, 12.5, self.tint.unwrap_or(pal.text)), set(Face::Plain, 11.5, pal.soft), set(Face::Strong, 11.5, pal.text), set(Face::Plain, 11.5, pal.soft));
        let ruler = pal.ink(1.0, 1.0, scale);
        let lead = if self.icon.is_empty() { 0.0 } else { 22.0 };
        let sides = self.lines.iter().map(|l| ruler.wide(what, &l.0) + 14.0 + ruler.wide(value, &l.1)).fold(0.0, f32::max);
        let wide = sides.max(ruler.wide(head, &self.head) + lead).max(ruler.wide(note, &self.note).min(210.0)).min(room - 20.0).max(40.0);
        let notes = wrap(&ruler, note, &self.note, wide);
        let grow = pal.larger.max(1.0);
        let high = 14.0 + if self.head.is_empty() { 0.0 } else { 16.0 * grow } + 16.0 * grow * self.lines.len() as f32 + if notes.is_empty() { 0.0 } else { 15.0 * grow * notes.len() as f32 + if self.lines.is_empty() && self.head.is_empty() { 0.0 } else { 3.0 } };
        let edge = 8.0;
        let at = [edge, edge, wide + 20.0, high];
        let mut c = pal.ink(at[2] + 2.0 * edge, at[3] + 2.0 * edge, scale);
        if pal.shadow {
            c.shade(at, 5.0, 7.0, 0.40);
        }
        c.clear(at, 5.0);
        c.tint(at, 5.0, mix(pal.panel, pal.raised, 0.6), pal.tip);
        c.frame(at, 5.0, 1.0, mix(pal.hair, [255; 3], 0.22), pal.border.max(0.5));
        let (l, r, mut y) = (edge + 10.0, edge + 10.0 + wide, edge + 7.0);
        if !self.head.is_empty() {
            if !self.icon.is_empty() {
                operator(&mut c, pal, &self.icon, l, y, 16.0);
            }
            c.words(head, &self.head, l + lead, y + 12.0 * grow, At::Left, wide - lead);
            y += 16.0 * grow;
        }
        for (a, b) in &self.lines {
            // As much as the figure leaves free, and never next to nothing beside a long one.
            let free = (wide - ruler.wide(value, b) - 8.0).max(wide * 0.62);
            let used = c.words(what, a, l, y + 12.0 * grow, At::Left, free);
            c.words(value, b, r, y + 12.0 * grow, At::Right, wide - used - 8.0);
            y += 16.0 * grow;
        }
        if !notes.is_empty() && (!self.lines.is_empty() || !self.head.is_empty()) {
            y += 3.0;
        }
        for n in notes {
            c.words(note, &n, l, y + 11.5 * grow, At::Left, wide + 2.0);
            y += 15.0 * grow;
        }
        Sheet::of(c, at, Vec::new())
    }
}

/// Words broken into lines no wider than that. Writing without spaces is broken anywhere.
pub fn wrap(c: &Ink, set: Set, text: &str, wide: f32) -> Vec<String> {
    let mut lines: Vec<String> = Vec::new();
    for word in text.split_whitespace() {
        let joined = lines.last().map(|l| format!("{l} {word}"));
        match joined.filter(|j| c.wide(set, j) <= wide) {
            Some(j) => *lines.last_mut().unwrap() = j,
            None => lines.push(word.to_string()),
        }
        while lines.last().is_some_and(|l| l.chars().count() > 4 && c.wide(set, l) > wide) {
            let l = lines.pop().unwrap();
            let mut cut: usize = l.chars().count() - 1;
            let part = |n: usize| l.chars().take(n).collect::<String>();
            while cut > 1 && c.wide(set, &part(cut)) > wide {
                cut -= 1;
            }
            lines.push(part(cut));
            lines.push(l.chars().skip(cut).collect());
        }
    }
    lines
}

/// Where a tooltip goes: under what it is of, or above it, always on the screen. All in dots.
pub fn tip_spot(of: Area, [w, h]: [i32; 2], screen: Area, gap: i32) -> [i32; 2] {
    let x = ((of[0] + of[2] - w) / 2).min(screen[2] - w).max(screen[0]);
    let below = of[3] + gap;
    let y = if below + h <= screen[3] { below } else { (of[1] - gap - h).max(screen[1]) };
    [x, y]
}

/// Where a page is scrolled to, and how it gets there.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct Scroll {
    pub at: f32,
}

impl Scroll {
    /// The wheel went so far over a page so high of which `seen` shows.
    pub fn wheel(&mut self, wheel: i32, speed: f32, all: f32, seen: f32) -> bool {
        let was = self.at;
        self.at -= wheel as f32 / 120.0 * 54.0 * speed;
        self.fit(all, seen);
        self.at != was
    }

    pub fn fit(&mut self, all: f32, seen: f32) {
        self.at = self.at.clamp(0.0, (all - seen).max(0.0)).round();
    }

    /// The part of the way that shows, drawn at the edge of a page.
    pub fn bar(&self, c: &mut Ink, pal: &Pal, [x, y, w, h]: [f32; 4], all: f32) {
        if all <= h + 0.5 {
            return;
        }
        let long = (h / all * h).max(24.0);
        let top = y + (h - long) * self.at / (all - h);
        c.tint([x + w - 5.0, top + 2.0, 3.0, long - 4.0], 1.5, pal.soft, 0.45);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colours_follow_the_settings_and_stay_readable() {
        let mut c = Cfg::default();
        let p = Pal::of(&c, Which::Report);
        assert_eq!((p.team, p.deep, p.panel), ([[0x60, 0xB3, 0xFF], [0xFF, 0x69, 0x6D]], [[0x24, 0x51, 0x64], [0x77, 0x19, 0x1A]], [0x16, 0x17, 0x1A]));
        let far = contrast;
        let mut all = vec![c.clone()];
        for b in super::super::cfg::Blind::ALL {
            c.looks.blind = *b;
            all.push(c.clone());
        }
        c.looks.blind = Default::default();
        c.looks.contrast = true;
        all.push(c.clone());
        (c.looks.blue, c.looks.red) = ([20, 200, 40], [90, 90, 90]);
        all.push(c);
        for c in all {
            for which in [Which::Report, Which::Board, Which::App] {
                let p = Pal::of(&c, which);
                for (what, colour) in [("text", p.text), ("soft", p.soft), ("faint", p.faint), ("yours", p.team[0]), ("theirs", p.team[1])] {
                    assert!(far(colour, p.panel) >= 4.5 && far(colour, p.over) >= 4.5, "{what} {colour:?} {}", far(colour, p.panel));
                }
                assert!(p.deep.iter().all(|d| far(p.text, *d) >= 4.5));
            }
        }
        assert_eq!((rgb(hsl([12, 200, 90])), rgb(hsl([240, 10, 10])), rgb(hsl([7, 7, 7]))), ([12, 200, 90], [240, 10, 10], [7, 7, 7]));
    }

    #[test]
    fn drawings_become_one() {
        let dot = |c: [u8; 4], n: usize| c.repeat(n);
        let (a, b) = (dot([10, 20, 30, 255], 4), dot([100, 100, 100, 200], 4));
        let piece = |dots, at, seen| Piece { dots, w: 2, h: 2, at, seen };
        let m = merge(&[piece(&a, [5, 5], 1.0), piece(&b, [6, 4], 1.0)]);
        assert_eq!((m.at, m.size), ([5, 4], [3, 3]));
        let at = |x: usize, y: usize| &m.dots[(y * 3 + x) * 4..][..4];
        // Only the lower, only the upper, one over the other, and neither.
        assert_eq!((at(0, 1), at(2, 0), at(0, 0)), (&[10, 20, 30, 255][..], &[100, 100, 100, 200][..], &[0; 4][..]));
        assert_eq!(at(1, 1), [102, 104, 106, 255]);
        assert!(merge(&[piece(&a, [0, 0], 0.0)]).dots.iter().all(|d| *d == 0));
        assert!(merge(&[]).dots.is_empty());
    }

    #[test]
    fn a_tooltip_fits_and_stays_on_the_screen() {
        let pal = Pal::of(&Cfg::default(), Which::Report);
        let tip = Tip::new("Left upper arm").line("Hits", "2").line("Damage", "67").line("Nothing", "").note("What isn't known isn't here, however long the sentence about it gets to be.");
        assert_eq!(tip.lines.len(), 2);
        for scale in [1.0, 2.0] {
            let s = tip.draw(&pal, scale, 240.0);
            assert!(s.w as f32 <= 260.0 * scale && s.h as f32 > 60.0 * scale);
        }
        let screen = [-1920, 0, 0, 1080];
        for of in [[-1920, 0, -1900, 20], [-20, 1060, 0, 1080], [-900, 500, -880, 520]] {
            let [x, y] = tip_spot(of, [200, 90], screen, 6);
            assert!(x >= -1920 && x + 200 <= 0 && y >= 0 && y + 90 <= 1080);
            assert!(y >= of[3] || y + 90 <= of[1]);
        }
        let ruler = pal.ink(1.0, 1.0, 1.0);
        let long = wrap(&ruler, set(Face::Plain, 12.0, pal.text), "Donaudampfschifffahrtsgesellschaft und mehr", 90.0);
        assert!(long.len() > 2 && long.iter().all(|l| ruler.wide(set(Face::Plain, 12.0, pal.text), l) <= 90.0));
    }

    #[test]
    fn guns_and_operators_have_their_pictures() {
        let pal = Pal::of(&Cfg::default(), Which::Report);
        for (n, (name, _)) in crate::gun_art::ART.iter().enumerate() {
            let zoom = [0.7, 1.0, 1.25][n % 3];
            let mut c = pal.ink(80.0, 40.0, 2.0);
            let wide = draw_gun(&mut c, name, 10.0, 20.0, zoom, [200, 40, 40]).unwrap();
            assert!(wide > 10.0 * zoom && wide <= GUN[0] * zoom + 0.01, "{name} is {wide} wide");
            // It is there, in that colour, from its left end to its right and nowhere else.
            let (across, dots) = (c.w as usize, c.done());
            let there: Vec<[usize; 2]> = dots.chunks_exact(4).enumerate().filter(|d| d.1[3] > 40).map(|d| [d.0 % across, d.0 / across]).collect();
            let [left, right] = [there.iter().map(|d| d[0]).min().unwrap(), there.iter().map(|d| d[0]).max().unwrap()].map(|x| x as f32 / 2.0);
            let [top, bottom] = [there.iter().map(|d| d[1]).min().unwrap(), there.iter().map(|d| d[1]).max().unwrap()].map(|y| y as f32 / 2.0);
            assert!(left >= 9.0 && left < 12.5 && right <= 11.0 + wide && right > 6.5 + wide, "{name} goes from {left} to {right}, not 10 to {}", 10.0 + wide);
            assert!(top >= 19.0 - GUN[1] * zoom / 2.0 && bottom <= 21.0 + GUN[1] * zoom / 2.0, "{name} goes from {top} down to {bottom}");
            assert!(dots.chunks_exact(4).filter(|d| d[3] > 200).all(|d| d[2] > d[1] && d[2] > d[0]), "{name} isn't in its colour");
        }
        let mut c = pal.ink(80.0, 40.0, 1.0);
        assert!(["Something New", "Melee", "", "Nitro Cell"].iter().all(|n| draw_gun(&mut c, n, 10.0, 20.0, 1.0, pal.text).is_none()));
        let a = icon("JÄGER", 24.0).unwrap();
        assert!(a.side == 24 && Arc::ptr_eq(&a, &icon("Jäger", 24.0).unwrap()) && icon("Nobody Yet", 24.0).is_none());
    }

    #[test]
    fn a_page_scrolls_no_further_than_it_goes() {
        let mut s = Scroll::default();
        assert!(!s.wheel(120, 1.0, 500.0, 300.0));
        assert!(s.wheel(-120, 1.0, 500.0, 300.0) && s.at == 54.0);
        for _ in 0..9 {
            s.wheel(-120, 2.0, 500.0, 300.0);
        }
        assert_eq!(s.at, 200.0);
        s.fit(100.0, 300.0);
        assert_eq!(s.at, 0.0);
    }
}
