//! What the panels over the game are drawn with: smooth shapes and letters on a clear ground, in
//! the panels' own measure, whatever the screen's scale.

use super::cfg::Letters;
use crate::lang::Lang;
use crate::toast::Art;
use ab_glyph::{Font, FontVec, PxScale, ScaleFont};
use ab_glyph_rasterizer::{Point, Rasterizer, point};
use std::sync::OnceLock;

pub type Colour = [u8; 3];

/// The faces: Padloom's own lettering for figures and the title, Windows' plain one for the rest.
#[derive(Clone, Copy, PartialEq)]
pub enum Face {
    Figures,
    Title,
    Plain,
    Strong,
}

#[derive(Clone, Copy, PartialEq, Eq)]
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
        let a = cover.min(1.0) * self.shows;
        let dot = &mut self.dots[(y * self.w + x) as usize];
        for k in 0..3 {
            dot[k] = colour[k] as f32 / 255.0 * a + dot[k] * (1.0 - a);
        }
        dot[3] = a + dot[3] * (1.0 - a);
    }

    /// Lays a colour over an area of dots, as much of it at each as `cover` says.
    fn lay(&mut self, [l, t, r, b]: [f32; 4], colour: Colour, cover: impl Fn(f32, f32) -> f32) {
        let (c, [fx, fy]) = (self.clip, self.from);
        for y in (t.floor() as i32).max(c[1] - fy)..(b.ceil() as i32).min(c[3] - fy) {
            for x in (l.floor() as i32).max(c[0] - fx)..(r.ceil() as i32).min(c[2] - fx) {
                self.put(x, y, colour, cover(x as f32 + 0.5, y as f32 + 0.5));
            }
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
        self.lay(at, colour, |x, y| {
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
        self.lay([at[0] - soft, at[1] - soft, at[2] + soft, at[3] + soft], [0, 0, 0], |x, y| {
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
        let [fx, fy] = self.from.map(|v| v as f32);
        let at = [self.on(x) + fx, self.on(y) + fy, self.on(x + w) + fx, self.on(y + h) + fy];
        let r = round * self.scale;
        let c = self.clip;
        for y in (at[1] as i32).max(c[1])..(at[3] as i32).min(c[3]) {
            for x in (at[0] as i32).max(c[0])..(at[2] as i32).min(c[2]) {
                let (px, py) = (x as f32 + 0.5, y as f32 + 0.5);
                let (dx, dy) = ((at[0] + r - px).max(px - (at[2] - r)), (at[1] + r - py).max(py - (at[3] - r)));
                let far = if dx > 0.0 && dy > 0.0 { (dx * dx + dy * dy).sqrt() } else { dx.max(dy) };
                let keep = 1.0 - (r - far + 0.5).clamp(0.0, 1.0);
                let dot = &mut self.dots[(y * self.w + x) as usize];
                *dot = dot.map(|v| v * keep);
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

    /// How wide words come out.
    pub fn wide(&self, set: Set, text: &str) -> f32 {
        self.letters(set, text, |_, _, _| {}) / self.scale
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
        let base = self.on(y);
        let mut shapes = Vec::new();
        self.letters(set, text, |f, id, (size, along)| shapes.extend(f.outline_glyph(id.with_scale_and_position(size, ab_glyph::point(left + along, base)))));
        for g in shapes {
            let b = g.px_bounds();
            g.draw(|px, py, cover| self.put(b.min.x as i32 + px as i32, b.min.y as i32 + py as i32, set.colour, cover));
        }
        wide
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

    /// The picture as Windows wants it: blue, green, red, each times the cover, and the cover.
    pub fn done(self) -> Vec<u8> {
        self.dots.iter().flat_map(|d| [d[2], d[1], d[0], d[3]].map(|v| (v * 255.0).round() as u8)).collect()
    }
}
