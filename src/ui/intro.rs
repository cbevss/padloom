//! Start-up intro: two threads, white and violet, weave across the window like a shuttle on a
//! loom, curl into the two rings of the Padloom icon and lock together, the name settles in under
//! them, and the rings fly into the sidebar logo as the intro fades away. Click or any key skips.

use super::theme::*;
use eframe::egui::{self, Color32, Pos2, Stroke, pos2, vec2};
use std::f32::consts::{PI, TAU};

/// Total length in seconds.
pub const LENGTH: f32 = 2.4;

const WEAVE_END: f32 = 0.65;
const CURL_END: f32 = 1.35;
const NAME_IN: f32 = 1.15;
const LEAVE: f32 = 1.85;

const WHITE: Color32 = Color32::from_rgb(0xF4, 0xF5, 0xF7);

fn ease_out(t: f32) -> f32 {
    1.0 - (1.0 - t.clamp(0.0, 1.0)).powi(3)
}

fn ease_in_out(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    if t < 0.5 { 4.0 * t * t * t } else { 1.0 - (-2.0 * t + 2.0).powi(3) / 2.0 }
}

fn phase(t: f32, a: f32, b: f32) -> f32 {
    ((t - a) / (b - a)).clamp(0.0, 1.0)
}

/// Draws the intro at `t` seconds. `logo` is where the sidebar logo sits (the rings fly there).
/// Returns false once it has finished.
pub fn paint(ctx: &egui::Context, t: f32, logo: Pos2, logo_size: f32) -> bool {
    if t >= LENGTH {
        return false;
    }
    let screen = ctx.screen_rect();
    let p = ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, egui::Id::new("intro")));
    let leave = ease_in_out(phase(t, LEAVE, LENGTH));
    let bg = pal().bg;
    p.rect_filled(screen, 0.0, bg.gamma_multiply(1.0 - leave));

    // Ring geometry, matching the icon: radius 0.165 and centres 0.21 apart on a tile of size S.
    let tile = 300.0_f32.min(screen.height() * 0.42);
    let home = screen.center() - vec2(0.0, tile * 0.06);
    // While leaving, everything shrinks into the sidebar logo.
    let scale = egui::lerp(1.0..=logo_size / tile, leave);
    let centre = home + (logo - home) * leave;
    let r = tile * 0.165 * scale;
    let half_gap = tile * 0.105 * scale;
    let width = tile * 0.084 * scale;
    let (cl, cr) = (centre - vec2(half_gap, 0.0), centre + vec2(half_gap, 0.0));
    let violet = pal().accent;

    let weave = ease_out(phase(t, 0.0, WEAVE_END));
    let curl = ease_in_out(phase(t, WEAVE_END - 0.1, CURL_END));
    let thread_w = egui::lerp(2.0..=width, curl);
    let alpha = 1.0 - phase(t, LENGTH - 0.15, LENGTH);

    // Each thread is a set of points that starts on a woven line across the window and ends on its ring.
    const N: usize = 160;
    let span = screen.width() * 0.62;
    let thread = |which: usize| -> Vec<Pos2> {
        let (c, start, flip) = if which == 0 { (cl, PI, 1.0) } else { (cr, 0.0, -1.0) };
        let shown = (weave * N as f32) as usize;
        (0..=shown.min(N))
            .map(|i| {
                let s = i as f32 / N as f32;
                // Woven line: the two threads cross back and forth over the centre line.
                let x = home.x - span / 2.0 + s * span;
                let y = home.y + flip * (s * TAU * 2.5).sin() * tile * 0.07;
                let line = pos2(x, y);
                // Ring: one full turn, starting from the outer side so the curl reads as a loop.
                let a = start + flip * s * TAU;
                let ring = c + vec2(a.cos(), a.sin()) * r;
                line + (ring - line) * curl
            })
            .collect()
    };
    let white_pts = thread(0);
    let violet_pts = thread(1);
    let stroke = |c: Color32| Stroke::new(thread_w, c.gamma_multiply(alpha));
    let draw = |pts: &[Pos2], c: Color32| {
        if pts.len() > 1 {
            p.add(egui::Shape::line(pts.to_vec(), stroke(c)));
        }
    };

    // Over/under: before the rings close, the violet thread is drawn first and woven sections of it
    // are redrawn on top; once closed, the icon's interlock (white over at the top, violet at the bottom).
    draw(&violet_pts, violet);
    draw(&white_pts, WHITE);
    if curl < 0.85 {
        // While weaving, violet passes over white on every other crossing.
        for seg in violet_pts.windows(2).enumerate().filter(|(i, _)| (i / (N / 10)) % 2 == 1).map(|(_, w)| w) {
            p.line_segment([seg[0], seg[1]], stroke(violet));
        }
    } else {
        // Lower crossing: a bit of violet ring with a bg-coloured gap, drawn over the white.
        let k = phase(curl, 0.85, 1.0);
        let h = (r * r - half_gap * half_gap).max(0.0).sqrt();
        let a0 = (h).atan2(-half_gap);
        let arc: Vec<Pos2> = (0..=24).map(|i| a0 - 0.5 + i as f32 / 24.0).map(|a| cr + vec2(a.cos(), a.sin()) * r).collect();
        let gap = Stroke::new(thread_w + width * 0.45, bg.gamma_multiply(k * alpha * (1.0 - leave)));
        p.add(egui::Shape::line(arc.clone(), gap));
        p.add(egui::Shape::line(arc, Stroke::new(thread_w, violet.gamma_multiply(alpha * k))));
    }
    // Round thread ends while they're still lines.
    if curl < 0.98 {
        for (pts, c) in [(&white_pts, WHITE), (&violet_pts, violet)] {
            if let Some(end) = pts.last() {
                p.circle_filled(*end, thread_w / 2.0, c.gamma_multiply(alpha));
            }
        }
    }

    // Name: letters settle in one after another under the rings.
    let name = crate::APP_NAME;
    let n_in = phase(t, NAME_IN, NAME_IN + 0.5);
    let name_alpha = n_in * (1.0 - leave * 3.5).max(0.0);
    if name_alpha > 0.0 {
        let font = egui::FontId::new(tile * 0.1, semibold());
        let letters: Vec<(char, f32)> = name.chars().map(|ch| (ch, p.layout_no_wrap(ch.to_string(), font.clone(), WHITE).size().x)).collect();
        let tracking = tile * 0.012;
        let total: f32 = letters.iter().map(|(_, w)| w + tracking).sum::<f32>() - tracking;
        let mut x = home.x - total / 2.0;
        let y = home.y + tile * 0.33;
        for (i, (ch, w)) in letters.iter().enumerate() {
            let k = ease_out(phase(t, NAME_IN + i as f32 * 0.045, NAME_IN + i as f32 * 0.045 + 0.35));
            let lift = (1.0 - k) * tile * 0.03;
            p.text(pos2(x, y + lift), egui::Align2::LEFT_CENTER, ch.to_string(), font.clone(), pal().text.gamma_multiply(k * name_alpha));
            x += w + tracking;
        }
    }
    ctx.request_repaint();
    true
}

/// Returns true if the person asked to skip (click or key).
pub fn skipped(ctx: &egui::Context) -> bool {
    ctx.input(|i| i.pointer.any_pressed() || i.events.iter().any(|e| matches!(e, egui::Event::Key { pressed: true, .. })))
}
