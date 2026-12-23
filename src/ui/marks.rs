//! Small filled pictures drawn from outlines, such as Discord's mark on the top bar: worked out
//! once for the size and screen they are shown on, so they stay sharp, and tinted when drawn.

use eframe::egui::{self, pos2, Color32, Rect, TextureHandle};

/// Discord's mark, in a square 24 across: its body, then its two eyes.
const DISCORD: [&[(f32, f32)]; 3] = [&DISCORD_BODY, &DISCORD_LEFT, &DISCORD_RIGHT];
#[rustfmt::skip]
const DISCORD_BODY: [(f32, f32); 84] = [
    (20.32, 4.37), (19.14, 3.87), (17.92, 3.45), (16.69, 3.11), (15.43, 2.85), (15.35, 2.89), (15.22, 3.13), (15.10, 3.38), (14.97, 3.64), (14.85, 3.90),
    (14.75, 4.14), (13.64, 4.01), (12.54, 3.94), (11.44, 3.94), (10.35, 4.01), (9.26, 4.14), (9.15, 3.90), (9.03, 3.64), (8.90, 3.38), (8.77, 3.13),
    (8.64, 2.89), (8.56, 2.85), (7.31, 3.11), (6.07, 3.45), (4.86, 3.87), (3.68, 4.37), (2.04, 7.17), (0.93, 9.92), (0.27, 12.65), (0.01, 15.36),
    (0.10, 18.06), (1.35, 18.95), (2.56, 19.66), (3.76, 20.25), (4.95, 20.74), (6.12, 21.14), (6.48, 20.73), (6.74, 20.34), (6.98, 19.94), (7.21, 19.54),
    (7.43, 19.12), (7.39, 19.02), (7.00, 18.86), (6.62, 18.69), (6.25, 18.51), (5.88, 18.32), (5.52, 18.12), (5.51, 18.00), (5.59, 17.94), (5.66, 17.88),
    (5.74, 17.82), (5.81, 17.76), (5.88, 17.70), (8.35, 18.55), (10.79, 18.99), (13.23, 18.99), (15.66, 18.55), (18.02, 17.69), (18.17, 17.76), (18.25, 17.82),
    (18.32, 17.88), (18.40, 17.94), (18.47, 18.00), (18.47, 18.12), (18.01, 18.38), (17.55, 18.61), (17.08, 18.82), (16.59, 19.01), (16.55, 19.12), (16.78, 19.54),
    (17.01, 19.94), (17.26, 20.34), (17.51, 20.73), (17.78, 21.11), (19.04, 20.74), (20.23, 20.25), (21.43, 19.66), (22.64, 18.95), (23.87, 18.11), (23.98, 15.03),
    (23.64, 12.16), (22.91, 9.44), (21.81, 6.85), (20.35, 4.40),
];
#[rustfmt::skip]
const DISCORD_LEFT: [(f32, f32); 21] = [
    (8.02, 15.33), (7.34, 15.21), (6.75, 14.86), (6.28, 14.34), (5.97, 13.68), (5.86, 12.91), (5.97, 12.15), (6.28, 11.48), (6.74, 10.96), (7.33, 10.62),
    (8.02, 10.49), (8.71, 10.62), (9.31, 10.96), (9.77, 11.49), (10.08, 12.15), (10.18, 12.91), (10.07, 13.68), (9.76, 14.34), (9.30, 14.86), (8.71, 15.21),
    (8.02, 15.33),
];
#[rustfmt::skip]
const DISCORD_RIGHT: [(f32, f32); 21] = [
    (15.99, 15.33), (15.32, 15.21), (14.72, 14.86), (14.26, 14.34), (13.95, 13.68), (13.84, 12.91), (13.95, 12.15), (14.25, 11.48), (14.72, 10.96), (15.31, 10.62),
    (15.99, 10.49), (16.69, 10.62), (17.28, 10.96), (17.75, 11.49), (18.05, 12.15), (18.15, 12.91), (18.04, 13.68), (17.74, 14.34), (17.28, 14.86), (16.68, 15.21),
    (15.99, 15.33),
];

/// Whether a point is inside outlines that cut holes in one another.
fn inside(loops: &[&[(f32, f32)]], x: f32, y: f32) -> bool {
    let mut odd = false;
    for l in loops {
        for i in 0..l.len() {
            let (a, b) = (l[i], l[(i + 1) % l.len()]);
            if (a.1 > y) != (b.1 > y) && x < (b.0 - a.0) * (y - a.1) / (b.1 - a.1) + a.0 {
                odd = !odd;
            }
        }
    }
    odd
}

/// How much of each dot of a square picture the outlines cover, 0 to 255.
fn cover(loops: &[&[(f32, f32)]], side: usize) -> Vec<u8> {
    const FINE: usize = 5;
    let step = 24.0 / (side * FINE) as f32;
    (0..side * side)
        .map(|n| {
            let (px, py) = (n % side, n / side);
            let hits = (0..FINE * FINE).filter(|k| inside(loops, ((px * FINE + k % FINE) as f32 + 0.5) * step, ((py * FINE + k / FINE) as f32 + 0.5) * step)).count();
            (hits * 255 / (FINE * FINE)) as u8
        })
        .collect()
}

/// Draws Discord's mark in a square, in one colour.
pub fn discord(p: &egui::Painter, r: Rect, colour: Color32) {
    let ctx = p.ctx();
    let side = ((r.width() * ctx.pixels_per_point()).round() as usize).clamp(8, 256);
    let id = egui::Id::new(("mark", "discord", side));
    let texture = ctx.data(|d| d.get_temp::<TextureHandle>(id)).unwrap_or_else(|| {
        let dots = cover(&DISCORD, side).into_iter().map(Color32::from_white_alpha).collect();
        let made = ctx.load_texture(format!("mark-discord-{side}"), egui::ColorImage { size: [side, side], pixels: dots }, egui::TextureOptions::LINEAR);
        ctx.data_mut(|d| d.insert_temp(id, made.clone()));
        made
    });
    p.image(texture.id(), r, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), colour);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_mark_is_solid_with_holes_for_eyes() {
        assert!(inside(&DISCORD, 12.0, 8.0), "its brow");
        assert!(!inside(&DISCORD, 8.0, 12.9) && !inside(&DISCORD, 16.0, 12.9), "its eyes");
        assert!(!inside(&DISCORD, 0.5, 0.5) && !inside(&DISCORD, 12.0, 23.0), "outside it");
        let dots = cover(&DISCORD, 24);
        let share = dots.iter().filter(|a| **a > 127).count() as f32 / dots.len() as f32;
        assert!((0.4..0.7).contains(&share), "{share}");
    }
}
