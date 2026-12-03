//! Start-up intro: a white string writes "pad" and a violet string writes "loom" in one joined-up
//! line each, the word holds for a moment, then each string pulls out of its letters into one of
//! the icon's rings, the rings lock together, and they fly into the sidebar logo as the intro fades
//! away. Click or any key skips.

use super::theme::*;
use eframe::egui::{self, Color32, Pos2, Stroke, pos2, vec2};
use std::f32::consts::{PI, TAU};

/// Total length in seconds.
pub const LENGTH: f32 = 3.3;

const WHITE_WRITE: (f32, f32) = (0.05, 0.95);
const VIOLET_WRITE: (f32, f32) = (0.75, 1.6);
const FORM: (f32, f32) = (1.85, 2.6);
const LEAVE: (f32, f32) = (2.75, 3.3);

const WHITE: Color32 = Color32::from_rgb(0xF4, 0xF5, 0xF7);
/// Points per string once resampled.
const N: usize = 240;

fn ease_out(t: f32) -> f32 {
    1.0 - (1.0 - t.clamp(0.0, 1.0)).powi(3)
}

fn ease_in_out(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    if t < 0.5 { 4.0 * t * t * t } else { 1.0 - (-2.0 * t + 2.0).powi(3) / 2.0 }
}

fn phase(t: f32, (a, b): (f32, f32)) -> f32 {
    ((t - a) / (b - a)).clamp(0.0, 1.0)
}

/// A pen that draws joined-up lowercase letters in units where the baseline is y = 0, x-height 1,
/// ascenders 2 and descenders -1 (y up).
struct Pen {
    pts: Vec<[f32; 2]>,
    x: f32,
}

impl Pen {
    fn new() -> Self {
        Self { pts: Vec::new(), x: 0.0 }
    }
    fn to(&mut self, x: f32, y: f32) {
        self.pts.push([self.x + x, y]);
    }
    /// Arc from angle a0 to a1 (radians, y up), sampled finely.
    fn arc(&mut self, cx: f32, cy: f32, r: f32, a0: f32, a1: f32) {
        let steps = ((a1 - a0).abs() * 14.0).ceil().max(2.0) as usize;
        for i in 0..=steps {
            let a = a0 + (a1 - a0) * i as f32 / steps as f32;
            self.to(cx + r * a.cos(), cy + r * a.sin());
        }
    }
    fn next(&mut self, width: f32) {
        self.x += width + 0.38;
    }
    fn letter(&mut self, ch: char) {
        match ch {
            'p' => {
                self.to(0.0, -1.0);
                self.to(0.0, 1.0);
                self.to(0.0, 0.5);
                self.arc(0.5, 0.5, 0.5, PI, -PI / 2.0);
                self.next(1.0);
            }
            'a' => {
                self.arc(0.5, 0.5, 0.5, -PI / 2.0, TAU);
                self.to(1.0, 1.0);
                self.to(1.0, 0.0);
                self.next(1.0);
            }
            'd' => {
                self.arc(0.5, 0.5, 0.5, -PI / 2.0, TAU);
                self.to(1.0, 2.0);
                self.to(1.0, 0.0);
                self.next(1.0);
            }
            'l' => {
                self.to(0.0, 0.0);
                self.to(0.0, 2.0);
                self.to(0.0, 0.0);
                self.next(0.0);
            }
            'o' => {
                self.arc(0.5, 0.5, 0.5, -PI / 2.0, 1.5 * PI);
                self.next(1.0);
            }
            'm' => {
                self.to(0.0, 0.0);
                self.to(0.0, 1.0);
                self.to(0.0, 0.62);
                self.arc(0.36, 0.62, 0.36, PI, 0.0);
                self.to(0.72, 0.0);
                self.to(0.72, 0.62);
                self.arc(1.08, 0.62, 0.36, PI, 0.0);
                self.to(1.44, 0.0);
                self.next(1.44);
            }
            _ => {}
        }
    }
}

/// The two strings in letter units: "pad" and "loom", the second starting where the first ends.
fn strings() -> (Vec<[f32; 2]>, Vec<[f32; 2]>, f32) {
    let mut pen = Pen::new();
    for ch in "pad".chars() {
        pen.letter(ch);
    }
    let first = std::mem::take(&mut pen.pts);
    for ch in "loom".chars() {
        pen.letter(ch);
    }
    let second = pen.pts;
    let width = second.iter().map(|p| p[0]).fold(0.0, f32::max);
    (first, second, width)
}

/// Resamples a polyline to `n` points evenly spaced along its length.
fn resample(pts: &[Pos2], n: usize) -> Vec<Pos2> {
    if pts.len() < 2 {
        return vec![pts.first().copied().unwrap_or(Pos2::ZERO); n];
    }
    let mut cum = vec![0.0f32];
    for w in pts.windows(2) {
        cum.push(cum.last().unwrap() + w[0].distance(w[1]));
    }
    let total = *cum.last().unwrap();
    let mut out = Vec::with_capacity(n);
    let mut j = 0;
    for i in 0..n {
        let d = total * i as f32 / (n - 1) as f32;
        while j + 2 < cum.len() && cum[j + 1] < d {
            j += 1;
        }
        let seg = (cum[j + 1] - cum[j]).max(1e-6);
        let k = ((d - cum[j]) / seg).clamp(0.0, 1.0);
        out.push(pts[j] + (pts[j + 1] - pts[j]) * k);
    }
    out
}

/// Draws the intro at `t` seconds. `logo` is where the sidebar logo sits (the rings fly there).
/// Returns false once it has finished.
pub fn paint(ctx: &egui::Context, t: f32, logo: Pos2, logo_size: f32) -> bool {
    if t >= LENGTH {
        return false;
    }
    let screen = ctx.screen_rect();
    let p = ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, egui::Id::new("intro")));
    let leave = ease_in_out(phase(t, LEAVE));
    let bg = pal().bg;
    p.rect_filled(screen, 0.0, bg.gamma_multiply(1.0 - leave));
    let violet = pal().accent;
    let alpha = 1.0 - phase(t, (LENGTH - 0.15, LENGTH));

    // Word layout: centred, about half the window wide.
    let (pad_u, loom_u, width_u) = strings();
    let u = (screen.width() * 0.5 / width_u).min(screen.height() * 0.09);
    let home = screen.center() - vec2(0.0, screen.height() * 0.03);
    let origin = pos2(home.x - width_u * u / 2.0, home.y + u * 0.5);
    let place = |v: &[[f32; 2]]| -> Vec<Pos2> { v.iter().map(|q| pos2(origin.x + q[0] * u, origin.y - q[1] * u)).collect() };
    let pad = resample(&place(&pad_u), N);
    let loom = resample(&place(&loom_u), N);

    // Rings, matching the icon: radius 0.165 and centres 0.21 apart on a tile of size `tile`.
    let tile = 300.0_f32.min(screen.height() * 0.42);
    let scale = egui::lerp(1.0..=logo_size / tile, leave);
    let centre = home + (logo - home) * leave;
    let r = tile * 0.165 * scale;
    let half_gap = tile * 0.105 * scale;
    let ring_w = tile * 0.084 * scale;
    let (cl, cr) = (centre - vec2(half_gap, 0.0), centre + vec2(half_gap, 0.0));

    let form = ease_in_out(phase(t, FORM));
    let line_w = (u * 0.13).clamp(2.0, 5.0);
    let w = egui::lerp(line_w..=ring_w, ease_in_out(phase(form, (0.45, 1.0))));

    // A string: written up to `written` (0..1), then pulled onto its ring as `form` goes 0..1.
    let shape = |word: &[Pos2], written: f32, c: Pos2, start: f32, dir: f32| -> Vec<Pos2> {
        let shown = ((written * N as f32) as usize).min(N);
        (0..shown)
            .map(|i| {
                let s = i as f32 / (N - 1) as f32;
                let a = start + dir * s * TAU;
                let ring = c + vec2(a.cos(), -a.sin()) * r;
                word[i] + (ring - word[i]) * form
            })
            .collect()
    };
    let white_pts = shape(&pad, ease_out(phase(t, WHITE_WRITE)).max(form), cl, 0.0, 1.0);
    let violet_pts = shape(&loom, ease_out(phase(t, VIOLET_WRITE)).max(form), cr, PI, -1.0);

    let stroke = |c: Color32| Stroke::new(w, c.gamma_multiply(alpha));
    let draw = |pts: &[Pos2], c: Color32| {
        if pts.len() > 1 {
            p.add(egui::Shape::line(pts.to_vec(), stroke(c)));
        }
        // Round pen tip and tail while it's still lettering.
        if form < 0.97 {
            for e in [pts.first(), pts.last()].into_iter().flatten() {
                p.circle_filled(*e, w / 2.0, c.gamma_multiply(alpha));
            }
        }
    };
    draw(&violet_pts, violet);
    draw(&white_pts, WHITE);

    // Interlock once the rings have formed: violet passes over white at the lower crossing.
    let k = phase(form, (0.8, 1.0));
    if k > 0.0 {
        let h = (r * r - half_gap * half_gap).max(0.0).sqrt();
        let a0 = h.atan2(-half_gap);
        let arc: Vec<Pos2> = (0..=24).map(|i| a0 - 0.5 + i as f32 / 24.0).map(|a| cr + vec2(a.cos(), a.sin()) * r).collect();
        p.add(egui::Shape::line(arc.clone(), Stroke::new(w + ring_w * 0.45, bg.gamma_multiply(k * alpha * (1.0 - leave)))));
        p.add(egui::Shape::line(arc, Stroke::new(w, violet.gamma_multiply(alpha * k))));
    }
    ctx.request_repaint();
    true
}

/// Returns true if the person asked to skip (click or key).
pub fn skipped(ctx: &egui::Context) -> bool {
    ctx.input(|i| i.pointer.any_pressed() || i.events.iter().any(|e| matches!(e, egui::Event::Key { pressed: true, .. })))
}
