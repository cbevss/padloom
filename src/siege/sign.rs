//! Padloom's sign beside a name: the two rings of its logo with nothing around them, and a fire
//! burning behind them.

use super::cfg::Presence;
use super::ink::{Colour, Ink};
use super::kit;
use crate::toast::Art;

/// How far the rings stand from the name before them, and from what comes after them.
const BEFORE: f32 = 11.0;
const AFTER: f32 = 5.0;

// The rings as they are in the logo (`assets/padloom-icon.png`), in parts of how wide the two
// are together: how far each stands from the middle, how large and thick it is, and the slit
// that is left where one goes under the other.
const APART: f32 = 54.0 / 320.0;
const ROUND: f32 = 84.5 / 320.0;
const THICK: f32 = 43.0 / 320.0;
const SLIT: f32 = 9.7 / 320.0;
const HIGH: f32 = 212.0 / 320.0;
const WHITE: Colour = [0xF5, 0xF6, 0xF9];
const VIOLET: [Colour; 2] = [[0x9B, 0x8D, 0xFF], [0x78, 0x65, 0xF7]];

/// The colours of the fire by how hot it is, from its outermost to right behind the rings.
const FLAMES: [(f32, Colour); 4] = [(0.0, [0x5A, 0x1F, 0xD8]), (0.4, [0x86, 0x35, 0xFF]), (0.75, [0xC0, 0x6A, 0xFF]), (1.0, [0xF3, 0xD2, 0xFF])];
/// How much further up it goes than to the sides.
const RISE: f32 = 2.0;

/// The size of the letters on the scoreboard. Beside smaller ones the sign is smaller too.
const LETTERS: f32 = 16.0;

fn beside(text: f32) -> f32 {
    (text / LETTERS).clamp(0.6, 1.15)
}

/// How far the sign reaches past a name in letters of that size: what stands after it starts
/// there.
pub fn wide(p: &Presence, text: f32) -> f32 {
    (BEFORE + p.size + AFTER) * beside(text)
}

/// Draws the sign after a name in letters of size `text` that ends there, its middle on that
/// line, and says where the rings are. `beat` is how high the fire burns, from 0 to 1.
pub fn draw(k: &mut Ink, p: &Presence, text: f32, [end, y]: [f32; 2], beat: f32) -> [f32; 4] {
    let by = beside(text);
    let (left, size) = (end + BEFORE * by, p.size * by);
    let around = if p.glow { p.glow_wide * by * RISE } else { 1.0 };
    let side = size + 2.0 * around;
    let much = if p.glow { p.glow_by } else { 0.0 };
    let unit = k.scale;
    let name = format!("rings {:.1} {:.1} {much:.2} {beat:.2}", size * unit, p.glow_wide);
    if let Some(a) = kit::made(&name, side * unit, |dots| paint(dots, size * unit, p.glow_wide / p.size, much, beat)) {
        k.art(&a, left - around, y - side / 2.0);
    }
    [left, y - size * HIGH / 2.0, size, size * HIGH]
}

/// The sign in the middle of a square so many dots wide, the rings `size` of them.
fn paint(side: u32, size: f32, reach: f32, much: f32, beat: f32) -> Art {
    const FINE: usize = 4;
    let half = side as f32 / 2.0;
    let mut dots = Vec::with_capacity((side * side * 4) as usize);
    for n in 0..side * side {
        let (col, row) = ((n % side) as f32, (n / side) as f32);
        let at = |x: f32, y: f32| [(col + x - half) / size, (row + y - half) / size];
        let mut sum = [0.0_f32; 4];
        for f in 0..FINE * FINE {
            let step = |v: usize| (v as f32 + 0.5) / FINE as f32;
            if let Some(c) = ring(at(step(f % FINE), step(f / FINE))) {
                (0..3).for_each(|k| sum[k] += c[k]);
                sum[3] += 1.0;
            }
        }
        let all = (FINE * FINE) as f32;
        let (hot, colour) = fire(at(0.5, 0.5), reach, beat);
        let behind = hot * much * (1.0 - sum[3] / all);
        dots.extend([0, 1, 2].map(|k| (sum[k] / all + colour[k] * behind).round().min(255.0) as u8));
        dots.push(((sum[3] / all + behind) * 255.0).round().min(255.0) as u8);
    }
    Art { side, dots }
}

/// What of the rings is at a place, if anything.
fn ring([x, y]: [f32; 2]) -> Option<[f32; 3]> {
    let off = |middle: f32| ((x - middle).hypot(y) - ROUND).abs() - THICK / 2.0;
    let (white, violet) = (off(-APART), off(APART));
    // The white one goes over the violet one at the top, and under it at the bottom.
    let (over, under) = if y < 0.0 { (white, violet) } else { (violet, white) };
    let first = over <= 0.0;
    if !first && (under > 0.0 || over < SLIT) {
        return None;
    }
    if first == (y < 0.0) {
        return Some(WHITE.map(f32::from));
    }
    let t = ((x - APART + y) / (2.0 * ROUND + THICK) + 0.5).clamp(0.0, 1.0);
    Some([0, 1, 2].map(|k| VIOLET[0][k] as f32 + (VIOLET[1][k] as f32 - VIOLET[0][k] as f32) * t))
}

/// How solid the fire is at a place, and its colour there. `reach` is how far it gets past the
/// rings at their sides.
fn fire([x, y]: [f32; 2], reach: f32, beat: f32) -> (f32, [f32; 3]) {
    let (edge, burns) = (ROUND + THICK / 2.0, reach * (0.6 + 0.4 * beat));
    // The glow: around the outside of the two rings taken together, even on every side.
    let far = (x.abs() - APART).max(0.0).hypot(y) - edge;
    let glow = (1.0 - far.max(0.0) / (burns * 1.25)).max(0.0).powf(1.7);
    // The flames: one body from the upper edge of the rings, highest a little left of the middle,
    // that parts into three tips and sways on its way up.
    let above = (-y - (edge * edge - (x.abs() - APART).powi(2)).max(0.0).sqrt()).max(0.0);
    let along = x + 0.05 * (above * 15.0 + 0.8 + (1.0 - beat) * 5.0).sin() * (above / burns).min(1.0);
    let body = (1.0 - (along / 0.52).powi(2)).max(0.0).powf(0.6);
    let tips = 0.70 + 0.30 * ((along + 0.05) * std::f32::consts::TAU / 0.34).cos();
    let flame = if y < 0.0 { (1.0 - above / (burns * RISE * body * tips).max(0.001)).clamp(0.0, 1.0).powf(0.75) } else { 0.0 };
    let hot = glow.max(flame * 0.95);
    // Through the rings it is only seen faintly, so that they stay rings.
    let solid = if far < 0.0 { hot * 0.34 } else { hot };
    let after = FLAMES.iter().position(|s| hot <= s.0).unwrap_or(FLAMES.len() - 1).max(1);
    let (a, b) = (FLAMES[after - 1], FLAMES[after]);
    let t = ((hot - a.0) / (b.0 - a.0)).clamp(0.0, 1.0);
    let colour = if far < 0.0 { FLAMES[1].1.map(f32::from) } else { [0, 1, 2].map(|k| a.1[k] as f32 + (b.1[k] as f32 - a.1[k] as f32) * t) };
    (solid, colour)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn drawn(p: &Presence, scale: f32, beat: f32) -> (Ink, [f32; 4]) {
        let mut k = Ink::new(100.0, 60.0, scale);
        let at = draw(&mut k, p, LETTERS, [20.0, 30.0], beat);
        (k, at)
    }

    #[test]
    fn the_rings_stand_alone_after_the_name() {
        let p = Presence { glow: false, ..Default::default() };
        for scale in [1.0, 1.5, 3.0] {
            let (k, [x, y, w, h]) = drawn(&p, scale, 1.0);
            assert_eq!((x, w), (20.0 + BEFORE, p.size));
            assert!((y + h / 2.0 - 30.0).abs() < 0.01 && h < w, "wider than high, in the middle of the line");
            let at = |fx: f32, fy: f32| k.at(((x + w * fx) * scale) as i32, ((y + h * fy) * scale) as i32);
            // No tile behind them: clear at the corners, and through the hole of either ring.
            assert!([(0.02, 0.03), (0.98, 0.03), (0.02, 0.97), (0.98, 0.97)].iter().all(|c| at(c.0, c.1)[3] < 0.1), "{scale}");
            assert!(at(0.27, 0.5)[3] < 0.1 && at(0.74, 0.5)[3] < 0.1, "{scale}");
            let (white, violet) = (at(0.065, 0.5), at(0.935, 0.5));
            assert!(white[3] > 0.8 && white[0] > 0.8 * white[3], "{white:?}");
            assert!(violet[3] > 0.8 && violet[2] > violet[0] * 1.5, "{violet:?}");
            // Nothing before the place they were given.
            assert!((0..(x * scale) as i32 - 1).all(|n| k.at(n, (30.0 * scale) as i32)[3] == 0.0));
        }
    }

    #[test]
    fn a_fire_burns_behind_them_and_rises() {
        let p = Presence::default();
        let (k, [x, y, w, h]) = drawn(&p, 2.0, 1.0);
        let on = |x: f32, y: f32| k.at((x * 2.0) as i32, (y * 2.0) as i32);
        let reach = |up: bool| (1..20).filter(|n| (0..w as i32).any(|c| on(x + c as f32, if up { y - *n as f32 } else { y + h + *n as f32 })[3] > 0.08)).count();
        assert!(reach(true) > reach(false) && reach(false) > 1, "{} {}", reach(true), reach(false));
        // It keeps clear of the name before it, and is violet.
        assert!((0..60).all(|l| on(20.0, l as f32)[3] < 0.02));
        let side = on(x - 1.5, 30.0);
        assert!(side[3] > 0.2 && side[2] > side[1] * 1.3, "{side:?}");
        // Through the rings it is faint, so that they can still be told from it.
        let hole = on(x + w * 0.27, 30.0);
        assert!(hole[3] > 0.05 && hole[3] < 0.5, "{hole:?}");
        // Lower when it burns lower.
        let (low, _) = drawn(&p, 2.0, 0.4);
        let all = |k: &Ink| (0..200).flat_map(|c| (0..120).map(move |l| (c, l))).map(|(c, l)| k.at(c, l)[3]).sum::<f32>();
        assert!(all(&low) < all(&k));
    }

    #[test]
    fn it_is_as_large_as_the_letters_before_it_ask_for() {
        let p = Presence::default();
        let [small, usual] = [12.5, LETTERS].map(|t| draw(&mut Ink::new(100.0, 60.0, 1.0), &p, t, [20.0, 30.0], 1.0));
        assert!(small[2] < usual[2] && small[0] < usual[0] && small[2] / small[3] == usual[2] / usual[3]);
        for (at, text) in [(small, 12.5), (usual, LETTERS)] {
            assert!(at[0] + at[2] < 20.0 + wide(&p, text), "what comes after it is clear of the rings");
        }
    }
}
