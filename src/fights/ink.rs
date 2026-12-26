//! What the damage report is drawn with: smooth shapes and letters on a clear ground, in the
//! report's own measure, whatever the screen's scale.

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

#[derive(Clone, Copy)]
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
    const FILES: [&str; 8] = ["bahnschrift.ttf", "bahnschrift.ttf", "segoeui.ttf", "seguisb.ttf", "msyh.ttc", "YuGothM.ttc", "malgun.ttf", "seguisym.ttf"];
    static READ: [OnceLock<Option<FontVec>>; FILES.len()] = [const { OnceLock::new() }; FILES.len()];
    READ[n]
        .get_or_init(|| {
            let dir = std::env::var_os("WINDIR").map(std::path::PathBuf::from).unwrap_or_else(|| "C:\\Windows".into()).join("Fonts");
            let file = std::fs::read(dir.join(FILES[n])).ok()?;
            match n {
                0 => FontVec::try_from_vec(crate::ui::lettering::cut(&file, 600.0, 94.0, true)?).ok(),
                1 => FontVec::try_from_vec(crate::ui::lettering::cut(&file, 620.0, 94.0, false)?).ok(),
                _ => FontVec::try_from_vec_and_index(file, 0).ok(),
            }
        })
        .as_ref()
}

fn font_for(face: Face, c: char) -> Option<&'static FontVec> {
    let own: &[usize] = match face {
        Face::Figures => &[0, 3],
        Face::Title => &[1, 3],
        Face::Plain => &[2],
        Face::Strong => &[3, 2],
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
    dots: Vec<[f32; 4]>,
}

impl Ink {
    pub fn new(w: f32, h: f32, scale: f32) -> Self {
        let (w, h) = ((w * scale).ceil() as i32, (h * scale).ceil() as i32);
        Self { w, h, scale, shows: 1.0, dots: vec![[0.0; 4]; (w * h) as usize] }
    }

    fn put(&mut self, x: i32, y: i32, colour: Colour, cover: f32) {
        if x < 0 || y < 0 || x >= self.w || y >= self.h || cover <= 0.0 {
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
        for y in (t.floor() as i32).max(0)..(b.ceil() as i32).min(self.h) {
            for x in (l.floor() as i32).max(0)..(r.ceil() as i32).min(self.w) {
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

    /// Colour coming in from one side and running out.
    pub fn glow(&mut self, [x, y, w, h]: [f32; 4], from_left: bool, colour: Colour, much: f32) {
        let at = [self.on(x), self.on(y), self.on(x + w), self.on(y + h)];
        self.lay(at, colour, |x, _| {
            let far = if from_left { x - at[0] } else { at[2] - x } / (at[2] - at[0]);
            much * (1.0 - far).clamp(0.0, 1.0).powi(3)
        });
    }

    /// The soft shadow a panel throws on the game behind it, a little downwards.
    pub fn shadow(&mut self, [x, y, w, h]: [f32; 4], round: f32) {
        let (s, soft) = (self.scale, 18.0 * self.scale);
        let at = [x * s, (y + 5.0) * s, (x + w) * s, (y + h + 5.0) * s];
        let r = round * s + soft * 0.5;
        self.lay([at[0] - soft, at[1] - soft, at[2] + soft, at[3] + soft], [0, 0, 0], |x, y| {
            let (dx, dy) = ((at[0] + r - x).max(x - (at[2] - r)).max(0.0), (at[1] + r - y).max(y - (at[3] - r)).max(0.0));
            let out = (dx * dx + dy * dy).sqrt() - r;
            let t = (0.5 - out / (2.0 * soft)).clamp(0.0, 1.0);
            0.42 * t * t * (3.0 - 2.0 * t)
        });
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
        // Dots are counted from a corner of the shape's own field.
        let (left, top) = ((x * self.scale).floor(), (y * self.scale).floor());
        let (dx, dy) = (x * self.scale - left, y * self.scale - top);
        let far = |k: usize| corners.iter().map(|c| c[k]).fold(0.0, f32::max) * s;
        let (w, h) = (far(0).ceil() as usize + 3, far(1).ceil() as usize + 3);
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

    /// A list with commas between, broken into lines no wider than `room`, two at the most.
    pub fn folded(&self, set: Set, text: &str, room: f32) -> Vec<String> {
        let mut lines: Vec<String> = Vec::new();
        for one in text.split(", ").filter(|t| !t.is_empty()) {
            match lines.last_mut() {
                Some(l) if self.wide(set, &format!("{l}, {one},")) > room => {
                    l.push(',');
                    lines.push(one.to_string());
                }
                Some(l) => *l = format!("{l}, {one}"),
                None => lines.push(one.to_string()),
            }
        }
        if lines.len() > 2 {
            let rest = lines.split_off(1).join(" ");
            lines.push(rest);
        }
        lines
    }

    /// Goes through the letters: which, from what font at what size, and how far along in dots.
    fn letters(&self, set: Set, text: &str, mut each: impl FnMut(&'static FontVec, ab_glyph::GlyphId, (f32, f32))) -> f32 {
        let (mut x, mut last) = (0.0, None::<(ab_glyph::GlyphId, &'static FontVec)>);
        for c in text.chars() {
            let Some(f) = font_for(set.face, c) else { continue };
            let size = set.size * self.scale * f.height_unscaled() / f.units_per_em().unwrap_or(2048.0);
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
