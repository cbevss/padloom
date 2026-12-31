//! What the panels over the game are drawn with: smooth shapes and letters on a clear ground, in
//! the panels' own measure, whatever the screen's scale.

use super::cfg::Letters;
use crate::lang::Lang;
use crate::toast::Art;
use ab_glyph::{Font, FontVec, PxScale, ScaleFont};
use ab_glyph_rasterizer::{Point, Rasterizer, point};
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::OnceLock;

pub type Colour = [u8; 3];

/// The faces: Padloom's own lettering for figures and the title, Windows' plain one for the rest.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub enum Face {
    Figures,
    Title,
    Plain,
    Strong,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub enum At {
    Left,
    Middle,
    Right,
}

/// How words are set: the face, its size, its colour, and how far apart the letters stand.
#[derive(Clone, Copy)]
pub struct Set {
    pub face: Face,
    pub size: f32,
    pub colour: Colour,
    pub apart: f32,
}

pub const fn set(face: Face, size: f32, colour: Colour) -> Set {
    Set { face, size, colour, apart: 0.0 }
}

impl Set {
    /// Small capitals are easier to read a little apart.
    pub const fn apart(mut self, by: f32) -> Set {
        self.apart = by;
        self
    }
}

/// The fonts, each read when first needed. Names can be in any writing.
fn font(n: usize) -> Option<&'static FontVec> {
    const FILES: [&str; 11] = ["bahnschrift.ttf", "bahnschrift.ttf", "segoeui.ttf", "seguisb.ttf", "msyh.ttc", "YuGothM.ttc", "malgun.ttf", "seguisym.ttf", "segoeuib.ttf", "bahnschrift.ttf", "bahnschrift.ttf"];
    static READ: [OnceLock<Option<FontVec>>; FILES.len()] = [const { OnceLock::new() }; FILES.len()];
    READ[n]
        .get_or_init(|| {
            let dir = std::env::var_os("WINDIR").map(std::path::PathBuf::from).unwrap_or_else(|| "C:\\Windows".into()).join("Fonts");
            let file = std::fs::read(dir.join(FILES[n])).ok()?;
            match n {
                0 => FontVec::try_from_vec(crate::ui::lettering::cut(&file, 600.0, 94.0, true)?).ok(),
                1 => FontVec::try_from_vec(crate::ui::lettering::cut(&file, 620.0, 94.0, false)?).ok(),
                9 => FontVec::try_from_vec(crate::ui::lettering::cut(&file, 400.0, 100.0, false)?).ok(),
                10 => FontVec::try_from_vec(crate::ui::lettering::cut(&file, 600.0, 100.0, false)?).ok(),
                _ => FontVec::try_from_vec_and_index(file, 0).ok(),
            }
        })
        .as_ref()
}

fn font_for(face: Face, letters: Letters, bold: bool, c: char) -> Option<&'static FontVec> {
    let own: &[usize] = match (letters, face) {
        (Letters::Padloom, Face::Figures) => &[0, 3],
        (Letters::Padloom, Face::Title) => &[1, 3],
        (Letters::Bahn, Face::Plain) if !bold => &[9, 2],
        (Letters::Bahn, Face::Figures) => &[0, 3],
        (Letters::Bahn, _) => &[10, 3],
        (_, Face::Plain) if !bold => &[2],
        (_, Face::Plain) => &[3, 2],
        (_, Face::Strong | Face::Figures) if !bold => &[3, 2],
        _ => &[8, 3, 2],
    };
    // The same sign is written a little differently in each of the three.
    let east: [usize; 3] = match crate::lang::now() {
        Lang::Japanese => [5, 4, 6],
        Lang::Korean => [6, 4, 5],
        _ => [4, 5, 6],
    };
    own.iter().chain(&east).chain(&[7]).find_map(|&n| font(n).filter(|f| f.glyph_id(c).0 != 0)).or_else(|| font(2))
}

/// Everything the shapes of letters depend on, but for their colour.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct Style {
    face: Face,
    letters: Letters,
    bold: bool,
    lang: Lang,
    /// The size, how far apart, how much larger and the scale.
    of: [u32; 4],
}

/// A letter as it was drawn: where its first dot is, along the line and from the line down, how
/// many dots wide it is, and how much of each it covers.
struct Letter {
    at: [i32; 2],
    wide: usize,
    cover: Vec<f32>,
}

/// Words as they were drawn, and how wide they came out.
struct Words {
    wide: f32,
    letters: Vec<Letter>,
}

/// Where words were asked for: from, about or up to there, and with how much room.
type Stand = (At, [u32; 2]);

/// The words drawn last. Most of a panel says the same from one picture to the next, and making
/// letters out of a font takes longer than everything else on it.
#[derive(Default)]
struct Said {
    wide: HashMap<(Style, String), f32>,
    words: HashMap<(Style, String, Stand), Rc<Words>>,
}

/// How many are kept: a few pages' worth.
const SAID: usize = 3000;

thread_local! {
    static LAST: RefCell<Said> = RefCell::default();
}

/// Something to draw on. Places and sizes are in the report's own measure; the dots are kept
/// as colour times how much they cover, and that cover.
pub struct Ink {
    pub w: i32,
    pub h: i32,
    pub scale: f32,
    /// How much of what is drawn next shows: a part of the picture coming in.
    pub shows: f32,
    /// Which letters, how much larger than set, and whether heavier.
    pub letters: Letters,
    pub larger: f32,
    pub bold: bool,
    /// Nothing is drawn outside of this, in dots: a page that scrolls under its heading.
    clip: [i32; 4],
    /// Where the picture's own corner is, in dots: a panel has room around it for its shadow.
    pub from: [i32; 2],
    dots: Vec<[f32; 4]>,
}

/// The corners of a panel as they were before it was drawn, to round it off afterwards.
pub struct Corners {
    at: [i32; 4],
    r: i32,
    dots: Vec<[f32; 4]>,
}

/// Lays a colour over a dot, that much of it.
#[inline(always)]
fn over(dot: &mut [f32; 4], colour: [f32; 3], a: f32) {
    let under = 1.0 - a;
    *dot = [colour[0] * a + dot[0] * under, colour[1] * a + dot[1] * under, colour[2] * a + dot[2] * under, a + dot[3] * under];
}

/// A colour in the measure of the dots.
fn bright(colour: Colour) -> [f32; 3] {
    colour.map(|v| v as f32 / 255.0)
}

impl Ink {
    pub fn new(w: f32, h: f32, scale: f32) -> Self {
        let (w, h) = ((w * scale).ceil() as i32, (h * scale).ceil() as i32);
        Self { w, h, scale, shows: 1.0, letters: Letters::Padloom, larger: 1.0, bold: false, clip: [0, 0, w, h], from: [0; 2], dots: vec![[0.0; 4]; (w * h) as usize] }
    }

    /// Keeps what is drawn next to a part of the picture; `None` is all of it again.
    pub fn within(&mut self, part: Option<[f32; 4]>) {
        self.clip = part.map_or([0, 0, self.w, self.h], |[x, y, w, h]| {
            let [l, t, r, b] = [x, y, x + w, y + h].map(|v| self.on(v) as i32);
            let [l, t, r, b] = [l + self.from[0], t + self.from[1], r + self.from[0], b + self.from[1]];
            [l.max(0), t.max(0), r.min(self.w), b.min(self.h)]
        });
    }

    fn put(&mut self, x: i32, y: i32, colour: Colour, cover: f32) {
        let (x, y) = (x + self.from[0], y + self.from[1]);
        if x < self.clip[0] || y < self.clip[1] || x >= self.clip[2] || y >= self.clip[3] || cover <= 0.0 {
            return;
        }
        over(&mut self.dots[(y * self.w + x) as usize], bright(colour), cover.min(1.0) * self.shows);
    }

    /// The dots of one line from `l` up to `r`, as far as anything may be drawn there, and which
    /// the first of them is.
    fn line(&mut self, y: i32, l: i32, r: i32) -> (i32, &mut [[f32; 4]]) {
        let (c, [fx, fy]) = (self.clip, self.from);
        let (from, to) = (l.max(c[0] - fx), r.min(c[2] - fx));
        if y < c[1] - fy || y >= c[3] - fy || to <= from {
            return (l, &mut []);
        }
        let start = (y + fy) as usize * self.w as usize;
        (from, &mut self.dots[start + (from + fx) as usize..start + (to + fx) as usize])
    }

    /// The same of a colour all along one line: most of a panel is that.
    fn run(&mut self, y: i32, l: i32, r: i32, colour: Colour, cover: f32) {
        let (colour, a) = (bright(colour), cover.min(1.0) * self.shows);
        if a <= 0.0 {
            return;
        }
        let (_, dots) = self.line(y, l, r);
        if a == 1.0 {
            dots.fill([colour[0], colour[1], colour[2], 1.0]);
        } else {
            dots.iter_mut().for_each(|d| over(d, colour, a));
        }
    }

    /// Lays a colour over an area of dots, as much of it at each as `cover` says.
    fn lay(&mut self, [l, t, r, b]: [f32; 4], colour: Colour, cover: impl Fn(f32, f32) -> f32) {
        for y in (t.floor() as i32).max(self.clip[1] - self.from[1])..(b.ceil() as i32).min(self.clip[3] - self.from[1]) {
            self.part(y, l.floor() as i32, r.ceil() as i32, colour, &cover);
        }
    }

    /// The same on a part of one line.
    fn part(&mut self, y: i32, l: i32, r: i32, colour: Colour, cover: &impl Fn(f32, f32) -> f32) {
        let (colour, shows) = (bright(colour), self.shows);
        let (from, dots) = self.line(y, l, r);
        for (n, dot) in dots.iter_mut().enumerate() {
            let much = cover((from + n as i32) as f32 + 0.5, y as f32 + 0.5);
            if much > 0.0 {
                over(dot, colour, much.min(1.0) * shows);
            }
        }
    }

    /// A panel of dots: worked out one by one where `cover` changes, and all along the line in
    /// between, from `l` up to `r`, where it is `middle`. `flat` is which lines are like that.
    fn slab(&mut self, at: [i32; 4], [l, r]: [i32; 2], flat: impl Fn(i32) -> bool, colour: Colour, middle: f32, cover: impl Fn(f32, f32) -> f32) {
        if at[2] <= at[0] {
            return;
        }
        let (l, r) = (l.clamp(at[0], at[2]), r.clamp(at[0], at[2]));
        for y in at[1].max(self.clip[1] - self.from[1])..at[3].min(self.clip[3] - self.from[1]) {
            if l >= r || !flat(y) {
                self.part(y, at[0], at[2], colour, &cover);
                continue;
            }
            self.part(y, at[0], l, colour, &cover);
            self.run(y, l, r, colour, middle);
            self.part(y, r, at[2], colour, &cover);
        }
    }

    /// Where an edge falls on whole dots, so that it is sharp.
    fn on(&self, v: f32) -> f32 {
        (v * self.scale).round()
    }

    pub fn rect(&mut self, [x, y, w, h]: [f32; 4], round: f32, colour: Colour) {
        self.tint([x, y, w, h], round, colour, 1.0);
    }

    pub fn tint(&mut self, [x, y, w, h]: [f32; 4], round: f32, colour: Colour, much: f32) {
        let at = [self.on(x), self.on(y), self.on(x + w), self.on(y + h)];
        let r = round * self.scale;
        // Its edges are on whole dots, so only the corners have any that are partly covered.
        let deep = r.max(0.0).ceil();
        self.slab(at.map(|v| v as i32), [(at[0] + deep) as i32, (at[2] - deep) as i32], |_| true, colour, much, |x, y| {
            let (dx, dy) = ((at[0] + r - x).max(x - (at[2] - r)), (at[1] + r - y).max(y - (at[3] - r)));
            let far = if dx > 0.0 && dy > 0.0 { (dx * dx + dy * dy).sqrt() } else { dx.max(dy) };
            much * (r - far + 0.5).clamp(0.0, 1.0)
        });
    }

    /// A line across, one dot high at the usual scale.
    pub fn hair(&mut self, x: f32, y: f32, w: f32, colour: Colour) {
        let (t, high) = (self.on(y), self.scale.floor().max(1.0));
        self.lay([self.on(x), t, self.on(x + w), t + high], colour, |_, _| 1.0);
    }

    /// The line around a panel, inside its edge.
    pub fn frame(&mut self, [x, y, w, h]: [f32; 4], round: f32, thick: f32, colour: Colour, much: f32) {
        let at = [self.on(x), self.on(y), self.on(x + w), self.on(y + h)];
        let (r, thick) = (round * self.scale, (thick * self.scale).max(1.0));
        let cover = |x: f32, y: f32| {
            let (dx, dy) = ((at[0] + r - x).max(x - (at[2] - r)), (at[1] + r - y).max(y - (at[3] - r)));
            let far = if dx > 0.0 && dy > 0.0 { (dx * dx + dy * dy).sqrt() } else { dx.max(dy) };
            much * ((r - far + 0.5).clamp(0.0, 1.0) - (r - far - thick + 0.5).clamp(0.0, 1.0))
        };
        // Only the edges: the middle of a large panel has nothing of it.
        let deep = (r.max(thick) + 1.0).min((at[3] - at[1]) / 2.0);
        self.lay([at[0], at[1], at[2], at[1] + deep], colour, cover);
        self.lay([at[0], at[3] - deep, at[2], at[3]], colour, cover);
        self.lay([at[0], at[1] + deep, at[0] + thick + 1.0, at[3] - deep], colour, cover);
        self.lay([at[2] - thick - 1.0, at[1] + deep, at[2], at[3] - deep], colour, cover);
    }

    /// A ring with nothing in its middle.
    pub fn ring(&mut self, x: f32, y: f32, r: f32, thick: f32, colour: Colour, much: f32) {
        let s = self.scale;
        let (cx, cy, r, half) = (x * s, y * s, r * s, thick * s / 2.0);
        self.lay([cx - r - half - 1.0, cy - r - half - 1.0, cx + r + half + 1.0, cy + r + half + 1.0], colour, |x, y| much * (half - ((x - cx).hypot(y - cy) - r).abs() + 0.5).clamp(0.0, 1.0));
    }

    /// The soft shadow around something small, so deep and so dark.
    pub fn shade(&mut self, [x, y, w, h]: [f32; 4], round: f32, soft: f32, dark: f32) {
        let (s, soft) = (self.scale, soft * self.scale);
        let at = [x * s, (y + 2.0) * s, (x + w) * s, (y + h + 2.0) * s];
        let r = round * s + soft * 0.5;
        let all = [(at[0] - soft).floor(), (at[1] - soft).floor(), (at[2] + soft).ceil(), (at[3] + soft).ceil()].map(|v| v as i32);
        let flat = |y: i32| y as f32 + 0.5 >= at[1] + r && y as f32 + 0.5 <= at[3] - r;
        self.slab(all, [(at[0] + r).ceil() as i32, (at[2] - r).floor() as i32], flat, [0, 0, 0], dark, |x, y| {
            let (dx, dy) = ((at[0] + r - x).max(x - (at[2] - r)).max(0.0), (at[1] + r - y).max(y - (at[3] - r)).max(0.0));
            // Its middle is under the panel: nothing to work out there.
            if dx == 0.0 && dy == 0.0 {
                return dark;
            }
            let t = (0.5 - ((dx * dx + dy * dy).sqrt() - r) / (2.0 * soft)).clamp(0.0, 1.0);
            dark * t * t * (3.0 - 2.0 * t)
        });
    }

    /// The dots in the corners of a panel about to be drawn, that much rounded.
    pub fn corners(&self, [x, y, w, h]: [f32; 4], round: f32) -> Corners {
        let [fx, fy] = self.from;
        let at = [self.on(x) as i32 + fx, self.on(y) as i32 + fy, self.on(x + w) as i32 + fx, self.on(y + h) as i32 + fy];
        let r = (round * self.scale).round() as i32;
        let mut dots = Vec::new();
        Self::each_corner(at, r, |x, y, _| dots.push(self.dots.get((y * self.w + x) as usize).copied().unwrap_or_default()));
        Corners { at, r, dots }
    }

    /// Brings back what was around the round corners.
    pub fn round_off(&mut self, c: Corners) {
        let (mut n, w) = (0, self.w);
        Self::each_corner(c.at, c.r, |x, y, cover| {
            if let (Some(d), Some(was)) = (self.dots.get_mut((y * w + x) as usize), c.dots.get(n)) {
                for k in 0..4 {
                    d[k] = d[k] * cover + was[k] * (1.0 - cover);
                }
            }
            n += 1;
        });
    }

    /// Goes through the corners: where each dot is, and how much of it is inside.
    fn each_corner([l, t, r, b]: [i32; 4], round: i32, mut each: impl FnMut(i32, i32, f32)) {
        for (right, below) in [(false, false), (true, false), (false, true), (true, true)] {
            for j in 0..round {
                for i in 0..round {
                    let (dx, dy) = (round as f32 - i as f32 - 0.5, round as f32 - j as f32 - 0.5);
                    let cover = (round as f32 - dx.hypot(dy) + 0.5).clamp(0.0, 1.0);
                    each(if right { r - 1 - i } else { l + i }, if below { b - 1 - j } else { t + j }, cover);
                }
            }
        }
    }

    /// Takes away what is under a panel that is to be seen through.
    pub fn clear(&mut self, [x, y, w, h]: [f32; 4], round: f32) {
        let at = [self.on(x), self.on(y), self.on(x + w), self.on(y + h)];
        let r = round * self.scale;
        let deep = r.max(0.0).ceil();
        let [left, top, right, bottom] = at.map(|v| v as i32);
        // Only in the corners is anything left of what was there.
        let (from, to) = Some(((at[0] + deep) as i32, (at[2] - deep) as i32)).filter(|m| m.0 < m.1).unwrap_or((right, right));
        for y in top.max(self.clip[1] - self.from[1])..bottom.min(self.clip[3] - self.from[1]) {
            self.line(y, from, to).1.fill([0.0; 4]);
            for (l, end) in [(left, from), (to, right)] {
                let (first, dots) = self.line(y, l, end);
                for (n, dot) in dots.iter_mut().enumerate() {
                    let (px, py) = ((first + n as i32) as f32 + 0.5, y as f32 + 0.5);
                    let (dx, dy) = ((at[0] + r - px).max(px - (at[2] - r)), (at[1] + r - py).max(py - (at[3] - r)));
                    let far = if dx > 0.0 && dy > 0.0 { (dx * dx + dy * dy).sqrt() } else { dx.max(dy) };
                    let keep = 1.0 - (r - far + 0.5).clamp(0.0, 1.0);
                    *dot = dot.map(|v| v * keep);
                }
            }
        }
    }

    /// Lines from point to point with round ends and corners.
    pub fn stroke(&mut self, points: &[[f32; 2]], thick: f32, colour: Colour) {
        let s = self.scale;
        let half = thick * s / 2.0;
        let p: Vec<[f32; 2]> = points.iter().map(|p| [p[0] * s, p[1] * s]).collect();
        let edge = |k: usize, f: fn(f32, f32) -> f32| p.iter().map(|p| p[k]).fold(p[0][k], f);
        let area = [edge(0, f32::min) - half - 1.0, edge(1, f32::min) - half - 1.0, edge(0, f32::max) + half + 1.0, edge(1, f32::max) + half + 1.0];
        self.lay(area, colour, |x, y| {
            let far = p.windows(2).map(|w| {
                let ([ax, ay], [bx, by]) = (w[0], w[1]);
                let (dx, dy) = (bx - ax, by - ay);
                let along = (((x - ax) * dx + (y - ay) * dy) / (dx * dx + dy * dy).max(1e-6)).clamp(0.0, 1.0);
                ((x - ax - dx * along).powi(2) + (y - ay - dy * along).powi(2)).sqrt()
            });
            half - far.fold(f32::MAX, f32::min) + 0.5
        });
    }

    pub fn dot(&mut self, x: f32, y: f32, r: f32, colour: Colour) {
        self.stroke(&[[x, y], [x, y]], r * 2.0, colour);
    }

    /// A shape with straight sides and rounded corners, each `[x, y, how round]`, its measure
    /// `zoom` times the report's, set down at a place.
    pub fn shape(&mut self, corners: &[[f32; 3]], x: f32, y: f32, zoom: f32, colour: Colour) {
        let (s, n) = (self.scale * zoom, corners.len());
        // Dots are counted from a corner of the shape's own field, left of and above all of it.
        let near = |k: usize| corners.iter().map(|c| c[k]).fold(0.0, f32::min) * s;
        let (left, top) = ((x * self.scale + near(0)).floor(), (y * self.scale + near(1)).floor());
        let (dx, dy) = (x * self.scale - left, y * self.scale - top);
        let far = |k: usize| corners.iter().map(|c| c[k]).fold(0.0, f32::max) * s;
        let (w, h) = ((far(0) + dx).ceil() as usize + 3, (far(1) + dy).ceil() as usize + 3);
        let mut r = Rasterizer::new(w, h);
        let to = |p: [f32; 2]| -> Point { point(p[0] * s + dx, p[1] * s + dy) };
        // Where the side towards another corner is met, `round` along it.
        let met = |a: [f32; 3], b: [f32; 3]| {
            let (vx, vy) = (b[0] - a[0], b[1] - a[1]);
            let long = (vx * vx + vy * vy).sqrt();
            let t = (a[2] / long).min(0.5);
            [a[0] + vx * t, a[1] + vy * t]
        };
        let mut last = met(corners[n - 1], corners[0]);
        for i in 0..n {
            let (before, here, after) = (corners[(i + n - 1) % n], corners[i], corners[(i + 1) % n]);
            let (into, out) = (met(here, before), met(here, after));
            r.draw_line(to(last), to(into));
            r.draw_quad(to(into), to([here[0], here[1]]), to(out));
            last = out;
        }
        r.for_each_pixel_2d(|px, py, cover| self.put(left as i32 + px as i32, top as i32 + py as i32, colour, cover));
    }

    fn style(&self, set: Set) -> Style {
        Style { face: set.face, letters: self.letters, bold: self.bold, lang: crate::lang::now(), of: [set.size, set.apart, self.larger, self.scale].map(f32::to_bits) }
    }

    /// How wide words come out.
    pub fn wide(&self, set: Set, text: &str) -> f32 {
        let key = (self.style(set), text.to_string());
        if let Some(wide) = LAST.with_borrow(|l| l.wide.get(&key).copied()) {
            return wide;
        }
        let wide = self.letters(set, text, |_, _, _| {}) / self.scale;
        LAST.with_borrow_mut(|l| {
            if l.wide.len() >= SAID {
                l.wide.clear();
            }
            l.wide.insert(key, wide);
        });
        wide
    }

    /// The same letters made smaller, down to three quarters, so that words fit `room`: a label
    /// that is short in English is longer in most other languages.
    pub fn snug(&self, set: Set, text: &str, room: f32) -> Set {
        let wide = self.wide(set, text);
        if wide <= room { set } else { Set { size: set.size * (room / wide).max(0.75), apart: set.apart.min(0.0), ..set } }
    }

    /// Goes through the letters: which, from what font at what size, and how far along in dots.
    fn letters(&self, set: Set, text: &str, mut each: impl FnMut(&'static FontVec, ab_glyph::GlyphId, (f32, f32))) -> f32 {
        let (mut x, mut last) = (0.0, None::<(ab_glyph::GlyphId, &'static FontVec)>);
        for c in text.chars() {
            let Some(f) = font_for(set.face, self.letters, self.bold, c) else { continue };
            let size = set.size * self.larger * self.scale * f.height_unscaled() / f.units_per_em().unwrap_or(2048.0);
            let at = f.as_scaled(PxScale::from(size));
            let id = f.glyph_id(c);
            if let Some((before, _)) = last.filter(|l| std::ptr::eq(l.1, f)) {
                x += at.kern(before, id);
            }
            each(f, id, (size, x));
            x += at.h_advance(id) + set.apart * self.scale;
            last = Some((id, f));
        }
        (x - set.apart * self.scale).max(0.0)
    }

    /// Writes words standing on a line at `y`, from, about or up to `x`. Too long for `room`,
    /// they end in dots. Says how wide they came out.
    pub fn words(&mut self, set: Set, text: &str, x: f32, y: f32, at: At, room: f32) -> f32 {
        let key = (self.style(set), text.to_string(), (at, [x, room].map(f32::to_bits)));
        let words = LAST.with_borrow(|l| l.words.get(&key).cloned()).unwrap_or_else(|| {
            let new = Rc::new(self.spell(set, text, x, at, room));
            LAST.with_borrow_mut(|l| {
                if l.words.len() >= SAID {
                    l.words.clear();
                }
                l.words.insert(key, new.clone());
            });
            new
        });
        let (base, colour, shows) = (self.on(y) as i32, bright(set.colour), self.shows);
        for l in &words.letters {
            for (n, cover) in l.cover.chunks_exact(l.wide).enumerate() {
                let (from, dots) = self.line(base + l.at[1] + n as i32, l.at[0], l.at[0] + l.wide as i32);
                for (dot, much) in dots.iter_mut().zip(&cover[(from - l.at[0]) as usize..]) {
                    if *much > 0.0 {
                        over(dot, colour, much.min(1.0) * shows);
                    }
                }
            }
        }
        words.wide
    }

    /// Makes the letters of words out of their font.
    fn spell(&self, set: Set, text: &str, x: f32, at: At, room: f32) -> Words {
        let mut wide = self.wide(set, text);
        let mut cut;
        let mut text = text;
        if wide > room {
            cut = text.to_string();
            while !cut.is_empty() && self.wide(set, &format!("{}\u{2026}", cut.trim_end())) > room {
                cut.pop();
            }
            cut = format!("{}\u{2026}", cut.trim_end());
            wide = self.wide(set, &cut);
            text = &cut;
        }
        let left = self.scale
            * match at {
                At::Left => x,
                At::Middle => x - wide / 2.0,
                At::Right => x - wide,
            };
        let mut letters = Vec::new();
        self.letters(set, text, |f, id, (size, along)| {
            let Some(g) = f.outline_glyph(id.with_scale_and_position(size, ab_glyph::point(left + along, 0.0))) else { return };
            let b = g.px_bounds();
            let (w, h) = (b.width() as usize, b.height() as usize);
            if w == 0 || h == 0 {
                return;
            }
            let mut cover = vec![0.0; w * h];
            g.draw(|px, py, much| {
                if let Some(c) = cover.get_mut(py as usize * w + px as usize).filter(|_| (px as usize) < w) {
                    *c = much;
                }
            });
            letters.push(Letter { at: [b.min.x as i32, b.min.y as i32], wide: w, cover });
        });
        Words { wide, letters }
    }

    /// The dot at a place, red, green, blue and how solid, for a look at what was drawn.
    #[cfg(test)]
    pub fn at(&self, x: i32, y: i32) -> [f32; 4] {
        self.dots[(y * self.w + x) as usize]
    }

    pub fn art(&mut self, art: &Art, x: f32, y: f32) {
        let (left, top, side) = (self.on(x) as i32, self.on(y) as i32, art.side as i32);
        for (n, d) in art.dots.chunks_exact(4).enumerate() {
            let (dx, dy) = (n as i32 % side, n as i32 / side);
            let a = d[3] as f32;
            if a > 0.0 {
                self.put(left + dx, top + dy, [0, 1, 2].map(|k| (d[k] as f32 * 255.0 / a).min(255.0) as u8), a / 255.0);
            }
        }
    }

    /// The shape of a picture, all of it in one colour.
    pub fn stain(&mut self, art: &Art, x: f32, y: f32, colour: Colour) {
        let (left, top, side) = (self.on(x) as i32, self.on(y) as i32, art.side as i32);
        for (n, d) in art.dots.chunks_exact(4).enumerate() {
            self.put(left + n as i32 % side, top + n as i32 / side, colour, d[3] as f32 / 255.0);
        }
    }

    /// The picture as Windows wants it: blue, green, red, each times the cover, and the cover.
    pub fn done(self) -> Vec<u8> {
        let mut out = vec![0u8; self.dots.len() * 4];
        for (o, d) in out.chunks_exact_mut(4).zip(&self.dots) {
            // Never below nothing, so the whole part of half more is the nearest.
            o.copy_from_slice(&[d[2], d[1], d[0], d[3]].map(|v| (v * 255.0 + 0.5) as u8));
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A picture with a pattern on it, so that what is laid over it shows everywhere.
    fn sheet(scale: f32) -> Ink {
        let mut c = Ink::new(60.0, 44.0, scale);
        c.from = [7, 5];
        for (n, d) in c.dots.iter_mut().enumerate() {
            let v = (n % 23) as f32 / 23.0;
            *d = [v * 0.5, v * 0.25, v * 0.125, v];
        }
        c
    }

    /// Lines are filled as a whole where nothing changes along them: every dot comes out as when
    /// each is worked out by itself.
    #[test]
    fn a_panel_is_the_same_filled_line_by_line_as_dot_by_dot() {
        for scale in [0.5, 1.0, 1.37, 2.0] {
            for round in [0.0, 1.0, 4.5, 8.0, 40.0] {
                for (at, shows, part) in [([2.0, 3.0, 40.0, 25.0], 1.0, None), ([-9.0, -8.0, 90.0, 70.0], 0.6, None), ([10.3, 4.7, 12.2, 30.0], 1.0, Some([5.0, 6.0, 14.0, 9.0])), ([20.0, 20.0, 0.2, 9.0], 1.0, None), ([20.0, 20.0, -6.0, 9.0], 1.0, None), ([20.0, 20.0, 9.0, -6.0], 1.0, None)] {
                    for much in [1.0, 0.4, 0.0] {
                        let ready = || {
                            let mut c = sheet(scale);
                            c.shows = shows;
                            c.within(part);
                            c
                        };
                        let near = |a: &Ink, b: &Ink, what: &str| {
                            let far = a.dots.iter().flatten().zip(b.dots.iter().flatten()).map(|(a, b)| (a - b).abs()).fold(0.0, f32::max);
                            assert!(far < 1e-6, "{what} {far} {scale} {round} {at:?} {much}");
                        };
                        let (mut a, mut b) = (ready(), ready());
                        a.tint(at, round, [200, 90, 10], much);
                        let e = [a.on(at[0]), a.on(at[1]), a.on(at[0] + at[2]), a.on(at[1] + at[3])];
                        let r = round * scale;
                        b.lay(e, [200, 90, 10], |x, y| {
                            let (dx, dy) = ((e[0] + r - x).max(x - (e[2] - r)), (e[1] + r - y).max(y - (e[3] - r)));
                            let far = if dx > 0.0 && dy > 0.0 { (dx * dx + dy * dy).sqrt() } else { dx.max(dy) };
                            much * (r - far + 0.5).clamp(0.0, 1.0)
                        });
                        near(&a, &b, "panel");
                        let (mut a, mut b) = (ready(), ready());
                        a.shade(at, round, 6.0, much);
                        let (soft, s) = (6.0 * scale, scale);
                        let e = [at[0] * s, (at[1] + 2.0) * s, (at[0] + at[2]) * s, (at[1] + at[3] + 2.0) * s];
                        let r = round * s + soft * 0.5;
                        b.lay([e[0] - soft, e[1] - soft, e[2] + soft, e[3] + soft], [0, 0, 0], |x, y| {
                            let (dx, dy) = ((e[0] + r - x).max(x - (e[2] - r)).max(0.0), (e[1] + r - y).max(y - (e[3] - r)).max(0.0));
                            if dx == 0.0 && dy == 0.0 {
                                return much;
                            }
                            let t = (0.5 - ((dx * dx + dy * dy).sqrt() - r) / (2.0 * soft)).clamp(0.0, 1.0);
                            much * t * t * (3.0 - 2.0 * t)
                        });
                        near(&a, &b, "shadow");
                        let (mut a, mut b) = (ready(), ready());
                        a.clear(at, round);
                        let r = round * scale;
                        let e = [b.on(at[0]), b.on(at[1]), b.on(at[0] + at[2]), b.on(at[1] + at[3])];
                        for y in b.clip[1]..b.clip[3] {
                            for x in b.clip[0]..b.clip[2] {
                                let (px, py) = ((x - b.from[0]) as f32 + 0.5, (y - b.from[1]) as f32 + 0.5);
                                if px < e[0] || px > e[2] || py < e[1] || py > e[3] {
                                    continue;
                                }
                                let (dx, dy) = ((e[0] + r - px).max(px - (e[2] - r)), (e[1] + r - py).max(py - (e[3] - r)));
                                let far = if dx > 0.0 && dy > 0.0 { (dx * dx + dy * dy).sqrt() } else { dx.max(dy) };
                                let keep = 1.0 - (r - far + 0.5).clamp(0.0, 1.0);
                                let n = (y * b.w + x) as usize;
                                b.dots[n] = b.dots[n].map(|v| v * keep);
                            }
                        }
                        near(&a, &b, "cleared");
                    }
                }
            }
        }
    }

    /// Words that were written before are not made out of their font again, and look no different.
    #[test]
    fn words_written_again_come_out_the_same() {
        let write = |c: &mut Ink, text: &str, y: f32, room: f32| c.words(set(Face::Strong, 13.0, [240, 200, 90]), text, 30.0, y, At::Middle, room);
        for scale in [1.0, 1.37] {
            LAST.with_borrow_mut(|l| *l = Said::default());
            for (text, room) in [("Nordwind", 90.0), ("11 / 5 / 1", 90.0), ("Kestrel of the North", 40.0), ("", 90.0)] {
                let (mut a, mut b, mut c) = (sheet(scale), sheet(scale), sheet(scale));
                let wide = write(&mut a, text, 20.0, room);
                assert!(wide <= room && (wide > 5.0) != text.is_empty());
                assert_eq!((write(&mut b, text, 20.0, room), &a.dots == &b.dots), (wide, true), "{text}");
                // Without what is kept, and with less room, which is something else.
                LAST.with_borrow_mut(|l| *l = Said::default());
                assert_eq!((write(&mut c, text, 20.0, room), &a.dots == &c.dots), (wide, true), "{text}");
                assert!(text.is_empty() || write(&mut c, text, 20.0, 12.0) < wide);
                assert!(text.is_empty() || a.dots != sheet(scale).dots);
            }
        }
        // What is kept doesn't grow without end.
        let mut c = sheet(1.0);
        (0..SAID + 5).for_each(|n| _ = write(&mut c, &n.to_string(), 20.0, 90.0));
        assert!(LAST.with_borrow(|l| l.words.len() <= SAID && l.wide.len() <= SAID));
    }

    #[test]
    fn the_picture_is_told_dot_for_dot() {
        let mut c = Ink::new(3.0, 1.0, 1.0);
        c.dots = vec![[1.0, 0.5, 0.0, 1.0], [0.0; 4], [0.1, 0.2, 0.3, 0.999]];
        assert_eq!(c.done(), [0, 128, 255, 255, 0, 0, 0, 0, 77, 51, 26, 255]);
    }
}
