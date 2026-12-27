//! Drawing one finished picture: the clip's framed and coloured as the edit says, with the
//! words over it. What the editor shows and what is saved are both drawn here, so they match.

use super::edit::{Dress, Fill, Look, View, Words};
use super::inputs::{Held, Overlay};
use super::read::Dots;
use crate::ui::burn;
use ab_glyph::{Font, FontVec, ScaleFont};
use std::sync::OnceLock;

/// Everything about one picture but the clip's own dots.
#[derive(Clone, PartialEq, Debug)]
pub struct Scene {
    pub view: View,
    pub look: Look,
    /// 1 as it is, 0 black.
    pub light: f32,
    pub words: Vec<Words>,
    /// What was held just then, and how it is shown.
    pub held: Option<(Held, Overlay)>,
    /// The caption, and the word in it that stands out.
    pub said: Option<(Words, Option<Lit>)>,
}

/// Which word is in another colour, by how many letters come before it, and the colour.
pub type Lit = (usize, [u8; 3]);

/// Which colour comes first in the picture made.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Order {
    Rgba,
    Bgra,
}

/// Which part of the clip's picture goes where in the finished one: left, top, width, height.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Place {
    pub from: [f32; 4],
    pub to: [usize; 4],
}

/// Works out the framing for a picture of `src` in a frame of `out`.
pub fn place(view: &View, src: (usize, usize), out: (usize, usize)) -> Place {
    let ((sw, sh), (ow, oh)) = ((src.0 as f32, src.1 as f32), (out.0 as f32, out.1 as f32));
    let zoom = view.zoom.clamp(1.0, 8.0);
    let cover = (ow / sw).max(oh / sh);
    let scale = zoom * match view.fill {
        Fill::Crop => cover,
        Fill::Blur => (ow / sw).min(oh / sh),
    };
    // A sliver left at an edge by rounding is filled, not shown as a line.
    let near = |have: f32, all: f32| if have > all - 1.5 { all } else { have };
    let (w, h) = (near(sw * scale, ow).min(ow).round().max(1.0), near(sh * scale, oh).min(oh).round().max(1.0));
    let (fw, fh) = ((w / scale).min(sw), (h / scale).min(sh));
    let left = (view.x * sw - fw / 2.0).clamp(0.0, sw - fw);
    let top = (view.y * sh - fh / 2.0).clamp(0.0, sh - fh);
    Place { from: [left, top, fw, fh], to: [((ow - w) / 2.0) as usize, ((oh - h) / 2.0) as usize, w as usize, h as usize] }
}

/// How dots are picked from the clip's picture along one side of the finished one.
enum Along {
    /// As they are, from this one on.
    Same(usize),
    /// Between two neighbours: the first, the second, and how much of the second out of 256.
    Between(Vec<(u32, u32, u32)>),
    /// The middle of this many, for a picture made much smaller.
    Many(usize, Vec<u32>),
}

fn along(from: f32, size: f32, out: usize, all: usize) -> Along {
    let step = size / out as f32;
    let last = all as u32 - 1;
    if (step - 1.0).abs() < 1e-4 && (from - from.round()).abs() < 1e-3 {
        return Along::Same(from.round() as usize);
    }
    if step >= 1.6 {
        let k = (step.round() as usize).clamp(2, 4);
        return Along::Many(k, (0..out * k).map(|i| ((from + (i as f32 + 0.5) / k as f32 * step) as u32).min(last)).collect());
    }
    Along::Between((0..out).map(|i| {
        let at = (from + (i as f32 + 0.5) * step - 0.5).max(0.0);
        let first = (at as u32).min(last);
        (first, (first + 1).min(last), (at.fract() * 256.0) as u32)
    }).collect())
}

/// The change of colours, worked out once for every value there is.
struct Tint {
    each: [[u8; 256]; 3],
    /// How strong the colours are, out of 256; 256 leaves them.
    colour: i32,
    plain: bool,
}

impl Tint {
    fn new(look: &Look) -> Self {
        // Blue, green, red.
        let warm = [1.0 - 0.22 * look.warm, 1.0 + 0.02 * look.warm, 1.0 + 0.18 * look.warm];
        let steep = if look.contrast >= 0.0 { 1.0 + look.contrast * 0.9 } else { 1.0 + look.contrast * 0.6 };
        // Brightening bends the middle up and leaves black and white where they are.
        let bend = 2f32.powf(-look.bright * 1.2);
        let each = warm.map(|w| {
            let mut to = [0; 256];
            for (v, to) in to.iter_mut().enumerate() {
                let x = (v as f32 / 255.0).powf(bend) * w;
                *to = (((x - 0.5) * steep + 0.5).clamp(0.0, 1.0) * 255.0).round() as u8;
            }
            to
        });
        Self { each, colour: ((1.0 + look.colour) * 256.0) as i32, plain: *look == Look::default() }
    }

    fn put(&self, line: &mut [u8]) {
        if self.plain {
            return;
        }
        for p in line.chunks_exact_mut(4) {
            if self.colour != 256 {
                let grey = (p[0] as i32 * 19 + p[1] as i32 * 183 + p[2] as i32 * 54) >> 8;
                for c in &mut p[..3] {
                    *c = (grey + ((*c as i32 - grey) * self.colour >> 8)).clamp(0, 255) as u8;
                }
            }
            for (c, each) in p.iter_mut().zip(&self.each) {
                *c = each[*c as usize];
            }
        }
    }
}

/// Words made into a picture: red, green, blue already scaled by how solid each dot is.
struct Sprite {
    of: (Words, Option<Lit>, u32, u32),
    w: usize,
    h: usize,
    rgba: Vec<u8>,
}

#[derive(Default)]
pub struct Painter {
    sprites: Vec<Sprite>,
    /// The picture's first dots under the blurred backdrop, very small.
    haze: Vec<[f32; 3]>,
    /// What draws the overlay, once there has been one.
    burner: Option<burn::Burner>,
}

/// Lays a picture that is partly see-through over another, its left and top at a place.
fn lay_over(out: &mut [u8], (w, h): (usize, usize), rgba: &[u8], wide: usize, (left, top): (i64, i64), solid: f32) {
    let solid = (solid.clamp(0.0, 1.0) * 256.0) as u32;
    for (y, row) in rgba.chunks_exact(wide.max(1) * 4).enumerate() {
        let to_y = top + y as i64;
        if !(0..h as i64).contains(&to_y) {
            continue;
        }
        for (x, p) in row.chunks_exact(4).enumerate() {
            let to_x = left + x as i64;
            if p[3] == 0 || !(0..w as i64).contains(&to_x) {
                continue;
            }
            let d = &mut out[(to_y as usize * w + to_x as usize) * 4..][..4];
            let rest = 255 - (p[3] as u32 * solid >> 8);
            for (c, from) in [(0, 2), (1, 1), (2, 0)] {
                d[c] = ((p[from] as u32 * solid >> 8) + (d[c] as u32 * rest + 127) / 255).min(255) as u8;
            }
        }
    }
}

/// Works through a picture's rows on several threads at once.
fn rows(out: &mut [u8], bytes: usize, each: impl Fn(usize, &mut [u8]) + Sync) {
    let high = out.len() / bytes;
    let hands = std::thread::available_parallelism().map_or(2, |n| n.get() / 2).clamp(1, 6);
    // A small picture is done before a thread would have started.
    if hands == 1 || out.len() < 600_000 {
        for (y, row) in out.chunks_exact_mut(bytes).enumerate() {
            each(y, row);
        }
        return;
    }
    let share = high.div_ceil(hands);
    std::thread::scope(|s| {
        for (n, part) in out.chunks_mut(share * bytes).enumerate() {
            let each = &each;
            s.spawn(move || {
                for (y, row) in part.chunks_exact_mut(bytes).enumerate() {
                    each(n * share + y, row);
                }
            });
        }
    });
}

impl Painter {
    /// Draws a finished picture of `w` by `h` into `out`.
    pub fn draw(&mut self, src: &Dots, scene: &Scene, w: usize, h: usize, order: Order, out: &mut Vec<u8>) {
        out.resize(w * h * 4, 255);
        let place = place(&scene.view, (src.w, src.h), (w, h));
        let [left, top, wide, high] = place.to;
        let bare = wide < w || high < h;
        let tint = Tint::new(&scene.look);
        if bare {
            self.haze(src);
        }
        let haze = &self.haze;
        let ax = along(place.from[0], place.from[2], wide, src.w);
        let ay = along(place.from[1], place.from[3], high, src.h);
        let light = (scene.light.clamp(0.0, 1.0) * 256.0) as u32;
        rows(out, w * 4, |y, row| {
            if bare {
                backdrop(haze, y, w, h, row);
            }
            if (top..top + high).contains(&y) {
                pick(src, &ax, &ay, y - top, &mut row[left * 4..(left + wide) * 4]);
            }
            tint.put(row);
        });
        if let Some((held, o)) = &scene.held {
            let [left, top, wide, high] = burn::place(o, held.kbm, w as f32, h as f32);
            let s = self.burner.get_or_insert_default().draw(held, o.keys, (wide.round() as usize).max(1), (high.round() as usize).max(1));
            lay_over(out, (w, h), &s.rgba, s.w, (left.round() as i64, top.round() as i64), o.solid);
        }
        for words in &scene.words {
            self.write(words, None, w, h, out);
        }
        if let Some((words, lit)) = &scene.said {
            self.write(words, *lit, w, h, out);
        }
        if light < 256 || order == Order::Rgba {
            rows(out, w * 4, |_, row| {
                for p in row.chunks_exact_mut(4) {
                    if order == Order::Rgba {
                        p.swap(0, 2);
                    }
                    if light < 256 {
                        for c in &mut p[..3] {
                            *c = (*c as u32 * light >> 8) as u8;
                        }
                    }
                }
            });
        }
    }

    /// The whole picture made small, red first.
    pub fn small(&mut self, src: &Dots, w: usize, h: usize) -> Vec<u8> {
        let mut out = Vec::new();
        self.draw(src, &Scene { view: View::default(), look: Look::default(), light: 1.0, words: Vec::new(), held: None, said: None }, w, h, Order::Rgba, &mut out);
        out
    }

    /// Makes the few soft dots the backdrop is drawn from.
    fn haze(&mut self, src: &Dots) {
        let mut dots = vec![[0f32; 3]; HAZE * HAZE];
        for (i, dot) in dots.iter_mut().enumerate() {
            let (x, y) = (i % HAZE, i / HAZE);
            // The middle of each little box, from sixteen of its dots.
            for n in 0..16 {
                let sx = ((x as f32 + (n % 4) as f32 / 4.0 + 0.125) / HAZE as f32 * src.w as f32) as usize;
                let sy = ((y as f32 + (n / 4) as f32 / 4.0 + 0.125) / HAZE as f32 * src.h as f32) as usize;
                let p = &src.line(sy)[sx.min(src.w - 1) * 4..];
                for c in 0..3 {
                    dot[c] += p[c] as f32 / 16.0;
                }
            }
        }
        for _ in 0..2 {
            for down in [false, true] {
                let was = dots.clone();
                for (i, dot) in dots.iter_mut().enumerate() {
                    let (x, y) = (i % HAZE, i / HAZE);
                    let near = |by: i32| {
                        let (x, y) = if down { (x as i32, y as i32 + by) } else { (x as i32 + by, y as i32) };
                        was[y.clamp(0, HAZE as i32 - 1) as usize * HAZE + x.clamp(0, HAZE as i32 - 1) as usize]
                    };
                    let (a, b, c) = (near(-1), near(0), near(1));
                    for n in 0..3 {
                        dot[n] = (a[n] + b[n] + c[n]) / 3.0;
                    }
                }
            }
        }
        self.haze = dots;
    }

    fn write(&mut self, words: &Words, lit: Option<Lit>, w: usize, h: usize, out: &mut [u8]) {
        if words.text.trim().is_empty() {
            return;
        }
        let of = (Words { x: 0.0, y: 0.0, from: 0, to: 0, clip: 0, ..words.clone() }, lit, w as u32, h as u32);
        let i = self.sprites.iter().position(|s| s.of == of).unwrap_or_else(|| {
            if self.sprites.len() >= 24 {
                self.sprites.remove(0);
            }
            let (sw, sh, rgba) = letter(words, lit, w as f32, h as f32);
            self.sprites.push(Sprite { of, w: sw, h: sh, rgba });
            self.sprites.len() - 1
        });
        let s = &self.sprites[i];
        let left = (words.x * w as f32 - s.w as f32 / 2.0).round() as i64;
        let top = (words.y * h as f32 - s.h as f32 / 2.0).round() as i64;
        lay_over(out, (w, h), &s.rgba, s.w, (left, top), 1.0);
    }
}

const HAZE: usize = 24;

/// One row of the backdrop: the soft dots drawn large, filling the frame, and darkened.
fn backdrop(haze: &[[f32; 3]], y: usize, w: usize, h: usize, row: &mut [u8]) {
    // The dots cover the picture as it is, so a tall frame shows its middle.
    let (across, down) = if w < h { (w as f32 / h as f32, 1.0) } else { (1.0, h as f32 / w as f32) };
    let find = |i: usize, n: usize, share: f32| {
        let at = ((0.5 + (((i as f32 + 0.5) / n as f32) - 0.5) * share) * HAZE as f32 - 0.5).clamp(0.0, HAZE as f32 - 1.001);
        (at as usize, at.fract())
    };
    let (y0, fy) = find(y, h, down);
    for (x, p) in row.chunks_exact_mut(4).enumerate() {
        let (x0, fx) = find(x, w, across);
        let i = y0 * HAZE + x0;
        for c in 0..3 {
            let top = haze[i][c] + (haze[i + 1][c] - haze[i][c]) * fx;
            let foot = haze[i + HAZE][c] + (haze[i + HAZE + 1][c] - haze[i + HAZE][c]) * fx;
            p[c] = ((top + (foot - top) * fy) * 0.5) as u8;
        }
        p[3] = 255;
    }
}

/// One row of the clip's picture as it is to be.
fn pick(src: &Dots, ax: &Along, ay: &Along, y: usize, out: &mut [u8]) {
    let many = |k: usize, xs: &[u32], lines: &[&[u8]], out: &mut [u8]| {
        let all = (k * lines.len()) as u32;
        for (p, xs) in out.chunks_exact_mut(4).zip(xs.chunks_exact(k)) {
            let mut sum = [0u32; 3];
            for line in lines {
                for x in xs {
                    let q = &line[*x as usize * 4..][..3];
                    sum[0] += q[0] as u32;
                    sum[1] += q[1] as u32;
                    sum[2] += q[2] as u32;
                }
            }
            p.copy_from_slice(&[((sum[0] + all / 2) / all) as u8, ((sum[1] + all / 2) / all) as u8, ((sum[2] + all / 2) / all) as u8, 255]);
        }
    };
    let (a, b, fy, lines): (&[u8], &[u8], u32, Vec<&[u8]>) = match ay {
        Along::Same(from) => (src.line(from + y), src.line(from + y), 0, vec![src.line(from + y)]),
        Along::Between(ys) => (src.line(ys[y].0 as usize), src.line(ys[y].1 as usize), ys[y].2, vec![src.line(ys[y].0 as usize)]),
        Along::Many(k, ys) => {
            let lines: Vec<&[u8]> = ys[y * k..][..*k].iter().map(|y| src.line(*y as usize)).collect();
            (lines[0], lines[0], 0, lines)
        }
    };
    match ax {
        Along::Many(k, xs) => many(*k, xs, &lines, out),
        Along::Same(from) if fy == 0 => {
            out.copy_from_slice(&a[from * 4..][..out.len()]);
            out.chunks_exact_mut(4).for_each(|p| p[3] = 255);
        }
        Along::Same(from) => {
            for (i, p) in out.chunks_exact_mut(4).enumerate() {
                let x = (from + i) * 4;
                for c in 0..3 {
                    p[c] = ((a[x + c] as u32 * (256 - fy) + b[x + c] as u32 * fy) >> 8) as u8;
                }
                p[3] = 255;
            }
        }
        Along::Between(xs) => {
            for (p, (x0, x1, fx)) in out.chunks_exact_mut(4).zip(xs) {
                let (x0, x1) = (*x0 as usize * 4, *x1 as usize * 4);
                for c in 0..3 {
                    let top = a[x0 + c] as u32 * (256 - fx) + a[x1 + c] as u32 * fx;
                    let foot = b[x0 + c] as u32 * (256 - fx) + b[x1 + c] as u32 * fx;
                    p[c] = ((top * (256 - fy) + foot * fy + 32768) >> 16) as u8;
                }
                p[3] = 255;
            }
        }
    }
}

/// The lettering for words, and after it the fonts that have the letters it lacks. Each is
/// only read when it is first needed.
fn font(n: usize) -> Option<&'static FontVec> {
    const FILES: [&str; 6] = ["seguibl.ttf", "segoeuib.ttf", "msyhbd.ttc", "YuGothB.ttc", "malgunbd.ttf", "seguisym.ttf"];
    static READ: [OnceLock<Option<FontVec>>; 6] = [const { OnceLock::new() }; 6];
    READ.get(n)?.get_or_init(|| {
        let dir = std::env::var_os("WINDIR").map(std::path::PathBuf::from).unwrap_or_else(|| "C:\\Windows".into()).join("Fonts");
        FontVec::try_from_vec_and_index(std::fs::read(dir.join(FILES[n])).ok()?, 0).ok()
    }).as_ref()
}

fn font_for(c: char) -> Option<&'static FontVec> {
    (0..6).filter_map(font).find(|f| f.glyph_id(c).0 != 0).or_else(|| (0..6).find_map(font))
}

/// How words are set for a frame of a certain size.
struct Laid {
    size: f32,
    /// The lines and how wide each is.
    lines: Vec<(String, f32)>,
    /// From one line to the next.
    step: f32,
    /// How far what is behind the letters reaches past them, and the room left for it.
    edge: f32,
    pad: f32,
    w: usize,
    h: usize,
}

fn lay(words: &Words, frame_w: f32, frame_h: f32) -> Laid {
    let size = (words.size.clamp(0.02, 0.5) * frame_h).max(4.0);
    let wide = |c: char| font_for(c).map_or(0.0, |f| f.as_scaled(size).h_advance(f.glyph_id(c)));
    // Lines as typed, and broken again where they would leave the frame.
    let most = frame_w * 0.94;
    let mut lines: Vec<String> = Vec::new();
    for typed in words.text.trim_end().lines() {
        let mut line = String::new();
        let mut long = 0.0;
        for word in typed.split_inclusive(' ') {
            let w: f32 = word.trim_end().chars().map(wide).sum();
            if long + w > most && !line.is_empty() {
                lines.push(std::mem::take(&mut line));
                long = 0.0;
            }
            // A word too long for a line by itself is broken anywhere.
            for c in word.chars() {
                let w = wide(c);
                if long + w > most && c != ' ' && !line.is_empty() {
                    lines.push(std::mem::take(&mut line));
                    long = 0.0;
                }
                line.push(c);
                long += w;
            }
        }
        lines.push(line);
    }
    let lines: Vec<(String, f32)> = lines.into_iter().map(|l| (l.trim_end().chars().map(wide).sum(), l)).map(|(w, l)| (l, w)).collect();
    let step = size * 1.08;
    let edge = match words.dress {
        Dress::Outline => (size * 0.075).max(1.0),
        Dress::Box => size * 0.28,
        Dress::Plain => (size * 0.06).max(1.0),
    };
    let pad = edge.ceil() + 2.0;
    let w = (lines.iter().map(|l| l.1).fold(0.0, f32::max) + 2.0 * pad).ceil() as usize;
    let h = (step * lines.len() as f32 + 2.0 * pad).ceil() as usize;
    Laid { size, lines, step, edge, pad, w, h }
}

/// Makes words into a picture for a frame of this size: its width, height and dots.
fn letter(words: &Words, lit: Option<Lit>, frame_w: f32, frame_h: f32) -> (usize, usize, Vec<u8>) {
    let Laid { size, lines, step, edge, pad, w, h } = lay(words, frame_w, frame_h);
    let mut ink = vec![0f32; w * h];
    // How much of each dot is the word that stands out: from its first letter to a space.
    let mut out = vec![0f32; if lit.is_some() { w * h } else { 0 }];
    let (mut letters, mut on) = (0, false);
    for (n, (line, wide)) in lines.iter().enumerate() {
        let mut x = (w as f32 - wide) / 2.0;
        for c in line.trim_end().chars() {
            if c.is_whitespace() {
                on = false;
            } else {
                on |= lit.is_some_and(|l| l.0 == letters);
                letters += 1;
            }
            let Some(f) = font_for(c) else { continue };
            let s = f.as_scaled(size);
            // Fonts stand at different heights in their lines; each is stood on the same one.
            let base = pad + step * n as f32 + size * 0.80;
            let glyph = f.glyph_id(c).with_scale_and_position(size, ab_glyph::point(x, base));
            if let Some(o) = f.outline_glyph(glyph) {
                let b = o.px_bounds();
                o.draw(|gx, gy, v| {
                    let (px, py) = (b.min.x as i32 + gx as i32, b.min.y as i32 + gy as i32);
                    if px >= 0 && py >= 0 && (px as usize) < w && (py as usize) < h {
                        let i = py as usize * w + px as usize;
                        ink[i] = (ink[i] + v).min(1.0);
                        if on {
                            out[i] = 1.0;
                        }
                    }
                });
            }
            x += s.h_advance(f.glyph_id(c));
        }
        on = false;
    }
    // What is behind the letters: how solid the black is at each dot.
    let mut back = vec![0f32; w * h];
    match words.dress {
        Dress::Box => {
            let round = size * 0.18;
            for (i, b) in back.iter_mut().enumerate() {
                let (x, y) = ((i % w) as f32 + 0.5, (i / w) as f32 + 0.5);
                let dx = (round - x.min(w as f32 - x)).max(0.0);
                let dy = (round - y.min(h as f32 - y)).max(0.0);
                *b = (round + 0.5 - (dx * dx + dy * dy).sqrt()).clamp(0.0, 1.0) * 0.72;
            }
        }
        Dress::Outline | Dress::Plain => {
            let reach = edge.ceil() as i32;
            let (down, strong) = if words.dress == Dress::Plain { (edge as i32, 0.55) } else { (0, 1.0) };
            let mut near = Vec::new();
            for dy in -reach..=reach {
                for dx in -reach..=reach {
                    let far = ((dx * dx + dy * dy) as f32).sqrt();
                    let v = (edge + 0.5 - far).clamp(0.0, 1.0);
                    if v > 0.0 {
                        near.push((dx, dy + down, v * strong));
                    }
                }
            }
            for (i, v) in ink.iter().enumerate().filter(|(_, v)| **v > 0.0) {
                let (x, y) = ((i % w) as i32, (i / w) as i32);
                for (dx, dy, s) in &near {
                    let (px, py) = (x + dx, y + dy);
                    if px >= 0 && py >= 0 && px < w as i32 && py < h as i32 {
                        let b = &mut back[py as usize * w + px as usize];
                        *b = b.max(v * s);
                    }
                }
            }
        }
    }
    let mut rgba = Vec::with_capacity(w * h * 4);
    for (i, (v, b)) in ink.iter().zip(&back).enumerate() {
        let solid = v + b * (1.0 - v);
        let colour = lit.filter(|_| out[i] > 0.0).map_or(words.colour, |l| l.1);
        rgba.extend(colour.map(|c| (c as f32 * v).round() as u8));
        rgba.push((solid * 255.0).round() as u8);
    }
    (w, h, rgba)
}

/// How big words come out in a frame of this size, for marking them in the editor.
pub fn words_size(words: &Words, frame_w: f32, frame_h: f32) -> (f32, f32) {
    let laid = lay(words, frame_w, frame_h);
    (laid.w as f32, laid.h as f32)
}

/// A blue-first picture as video wants it: how bright each dot is, then the colour of every
/// four, by the rule for high-definition video.
pub fn to_nv12(bgra: &[u8], w: usize, h: usize, out: &mut Vec<u8>) {
    out.resize(w * h * 3 / 2, 0);
    let (bright, colour) = out.split_at_mut(w * h);
    rows(bright, w, |y, row| {
        for (v, p) in row.iter_mut().zip(bgra[y * w * 4..].chunks_exact(4)) {
            *v = (((p[2] as i32 * 11966 + p[1] as i32 * 40254 + p[0] as i32 * 4064 + 32768) >> 16) + 16) as u8;
        }
    });
    rows(colour, w, |y, row| {
        let (a, b) = (&bgra[y * 2 * w * 4..][..w * 4], &bgra[(y * 2 + 1) * w * 4..][..w * 4]);
        for (x, uv) in row.chunks_exact_mut(2).enumerate() {
            let i = x * 8;
            let sum = |c: usize| a[i + c] as i32 + a[i + 4 + c] as i32 + b[i + c] as i32 + b[i + 4 + c] as i32;
            let (b, g, r) = (sum(0), sum(1), sum(2));
            uv[0] = (((-6596 * r - 22189 * g + 28784 * b + 131072) >> 18) + 128).clamp(0, 255) as u8;
            uv[1] = (((28784 * r - 26145 * g - 2639 * b + 131072) >> 18) + 128).clamp(0, 255) as u8;
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::clips::edit::Shape;

    /// A picture whose dots say where they are: blue across, green down.
    fn chart(w: usize, h: usize) -> Vec<u8> {
        (0..w * h).flat_map(|i| [((i % w) * 255 / w) as u8, ((i / w) * 255 / h) as u8, 40, 255]).collect()
    }

    fn scene() -> Scene {
        Scene { view: View::default(), look: Look::default(), light: 1.0, words: Vec::new(), held: None, said: None }
    }

    fn draw(src: &[u8], (sw, sh): (usize, usize), scene: &Scene, (w, h): (usize, usize)) -> Vec<u8> {
        let mut out = Vec::new();
        Painter::default().draw(&Dots::new(src, sw, sh), scene, w, h, Order::Bgra, &mut out);
        out
    }

    #[test]
    fn left_alone_a_picture_comes_out_as_it_went_in() {
        let src = chart(64, 36);
        assert_eq!(draw(&src, (64, 36), &scene(), (64, 36)), src);
        let mut red_first = Vec::new();
        Painter::default().draw(&Dots::new(&src, 64, 36), &scene(), 64, 36, Order::Rgba, &mut red_first);
        assert_eq!(red_first[..4], [40, src[1], src[0], 255]);
        // Big enough for several threads.
        let big = chart(640, 360);
        assert_eq!(draw(&big, (640, 360), &scene(), (640, 360)), big);
    }

    #[test]
    fn a_tall_frame_shows_the_part_asked_for() {
        let view = |x| View { shape: Shape::Tall, x, ..Default::default() };
        let p = place(&view(0.5), (1920, 1080), (1080, 1920));
        assert_eq!(p.to, [0, 0, 1080, 1920]);
        assert!((p.from[2] - 607.5).abs() < 0.1 && (p.from[0] - 656.2).abs() < 0.1 && p.from[3] == 1080.0, "{p:?}");
        // It stops at the picture's edges.
        assert_eq!(place(&view(0.0), (1920, 1080), (1080, 1920)).from[0], 0.0);
        assert!((place(&view(1.0), (1920, 1080), (1080, 1920)).from[0] - 1312.5).abs() < 0.1);
        let src = chart(192, 108);
        let out = draw(&src, (192, 108), &Scene { view: view(1.0), ..scene() }, (54, 96));
        // The right-hand end of the picture: blue near its most.
        assert!(out[0] > 165 && out[53 * 4] > 245, "{} {}", out[0], out[53 * 4]);
    }

    #[test]
    fn a_whole_picture_sits_over_its_own_blur() {
        let v = View { shape: Shape::Tall, fill: Fill::Blur, ..Default::default() };
        let p = place(&v, (1920, 1080), (1080, 1920));
        assert_eq!(p.to, [0, 656, 1080, 608]);
        assert_eq!(p.from, [0.0, 0.0, 1920.0, 1080.0]);
        let src = [200u8, 100, 50, 255].repeat(192 * 108);
        let out = draw(&src, (192, 108), &Scene { view: v, ..scene() }, (108, 192));
        // Darker above and below, itself in the middle.
        assert_eq!(out[..3], [100, 50, 25]);
        assert_eq!(out[(96 * 108 + 54) * 4..][..3], [200, 100, 50]);
        // Brought closer until it fills the frame, there is no backdrop left.
        assert_eq!(place(&View { zoom: 4.0, ..v }, (1920, 1080), (1080, 1920)).to, [0, 0, 1080, 1920]);
    }

    #[test]
    fn a_smaller_picture_keeps_its_brightness() {
        // Black and white dots in turn come out grey, not striped.
        let src: Vec<u8> = (0..400 * 200).flat_map(|i| [if i % 2 == 0 { 0 } else { 255 }; 4]).collect();
        let out = draw(&src, (400, 200), &scene(), (100, 50));
        assert!(out.chunks_exact(4).all(|p| (120..=135).contains(&p[0])), "{:?}", &out[..8]);
    }

    #[test]
    fn colours_change_as_asked() {
        let src = [60u8, 90, 150, 255].repeat(16);
        let with = |look: Look, light: f32| draw(&src, (4, 4), &Scene { look, light, ..scene() }, (4, 4))[..3].to_vec();
        let grey = with(Look { colour: -1.0, ..Default::default() }, 1.0);
        assert!(grey[0] == grey[1] && grey[1] == grey[2], "{grey:?}");
        let vivid = with(Look { colour: 0.6, ..Default::default() }, 1.0);
        assert!(vivid[2] > 150 && vivid[0] < 60);
        let bright = with(Look { bright: 0.5, ..Default::default() }, 1.0);
        assert!(bright.iter().zip([60, 90, 150]).all(|(a, b)| *a > b));
        let warm = with(Look { warm: 1.0, ..Default::default() }, 1.0);
        assert!(warm[2] > 150 && warm[0] < 60);
        assert_eq!(with(Look::default(), 0.0), [0, 0, 0]);
        assert_eq!(with(Look::default(), 0.5), [30, 45, 75]);
    }

    fn words(text: &str, dress: Dress) -> Words {
        Words { text: text.into(), clip: 0, from: 0, to: 1, x: 0.5, y: 0.5, size: 0.2, colour: [255, 255, 0], dress }
    }

    #[test]
    fn words_are_drawn_where_they_are_put() {
        let src = [90u8, 90, 90, 255].repeat(320 * 180);
        for dress in [Dress::Outline, Dress::Box, Dress::Plain] {
            let out = draw(&src, (320, 180), &Scene { words: vec![words("GOAL", dress)], ..scene() }, (320, 180));
            let yellow = |p: &[u8]| p[2] > 240 && p[1] > 240 && p[0] < 20;
            let found: Vec<usize> = out.chunks_exact(4).enumerate().filter(|(_, p)| yellow(p)).map(|(i, _)| i).collect();
            assert!(found.len() > 200, "{dress:?} {}", found.len());
            let (l, r) = (found.iter().map(|i| i % 320).min().unwrap(), found.iter().map(|i| i % 320).max().unwrap());
            let (t, b) = (found.iter().map(|i| i / 320).min().unwrap(), found.iter().map(|i| i / 320).max().unwrap());
            assert!(((l + r) as i32 / 2 - 160).abs() < 6 && ((t + b) as i32 / 2 - 90).abs() < 9, "{dress:?} {l} {r} {t} {b}");
            assert!(out.chunks_exact(4).any(|p| p[0] < 60 && p[1] < 60 && p[2] < 60), "{dress:?} has nothing dark behind it");
            // The corners are left alone.
            assert_eq!(out[..3], [90, 90, 90]);
        }
    }

    #[test]
    fn the_word_being_said_stands_out() {
        let src = [90u8, 90, 90, 255].repeat(320 * 180);
        let at = |lit: Option<Lit>| {
            let out = draw(&src, (320, 180), &Scene { said: Some((words("one two six", Dress::Outline), lit)), ..scene() }, (320, 180));
            let found = |is: &dyn Fn(&[u8]) -> bool| -> Vec<usize> { out.chunks_exact(4).enumerate().filter(|(_, p)| is(p)).map(|(i, _)| i % 320).collect() };
            (found(&|p| p[2] > 240 && p[1] > 240 && p[0] < 20), found(&|p| p[2] < 20 && p[1] > 240 && p[0] < 20))
        };
        let (rest, lit) = at(Some((3, [0, 255, 0])));
        // The second word is green, with yellow on both sides of it and none in it.
        let (l, r) = (*lit.iter().min().unwrap(), *lit.iter().max().unwrap());
        assert!(lit.len() > 60 && (l + r).abs_diff(320) < 60, "{l} {r}");
        assert!(rest.iter().any(|x| *x < l) && rest.iter().any(|x| *x > r) && !rest.iter().any(|x| (l..=r).contains(x)));
        assert!(at(None).1.is_empty());
    }

    #[test]
    fn long_words_stay_in_the_frame() {
        for text in ["what a save what a save what a save what a save", "ooooooooooooooooooooooooooooooooooooooooooooo", "골 ゴール 进球 ГОЛ", "a\nb"] {
            let (w, h) = words_size(&words(text, Dress::Outline), 400.0, 700.0);
            assert!(w <= 400.0 && h > 100.0, "{text}: {w} by {h}");
        }
        assert!(words_size(&words("a\nb", Dress::Plain), 400.0, 700.0).1 > 1.8 * words_size(&words("a", Dress::Plain), 400.0, 700.0).1 - 40.0);
    }

    #[test]
    fn video_colours_follow_the_rule() {
        let one = |b: u8, g: u8, r: u8| {
            let mut out = Vec::new();
            to_nv12(&[b, g, r, 255].repeat(4), 2, 2, &mut out);
            (out[0], out[4], out[5])
        };
        assert_eq!(one(0, 0, 0), (16, 128, 128));
        assert_eq!(one(255, 255, 255), (235, 128, 128));
        let red = one(0, 0, 255);
        assert!((61..=65).contains(&red.0) && (100..=104).contains(&red.1) && (238..=241).contains(&red.2), "{red:?}");
    }
}
