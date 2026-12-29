//! Padloom's sign beside a name: the two rings of its logo, with nothing around or behind them.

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
/// line, and says where the rings are.
pub fn draw(k: &mut Ink, p: &Presence, text: f32, [end, y]: [f32; 2]) -> [f32; 4] {
    let by = beside(text);
    let (left, size) = (end + BEFORE * by, p.size * by);
    // Room for their soft edges.
    let side = size + 2.0;
    let unit = k.scale;
    if let Some(a) = kit::made(&format!("rings {:.1}", size * unit), side * unit, |dots| paint(dots, size * unit)) {
        k.art(&a, left - 1.0, y - side / 2.0);
    }
    [left, y - size * HIGH / 2.0, size, size * HIGH]
}

/// The sign in the middle of a square so many dots wide, the rings `size` of them.
fn paint(side: u32, size: f32) -> Art {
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
        dots.extend([0, 1, 2].map(|k| (sum[k] / all).round() as u8));
        dots.push((sum[3] / all * 255.0).round() as u8);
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_rings_stand_alone_after_the_name() {
        let p = Presence::default();
        for scale in [1.0, 1.5, 3.0] {
            let mut k = Ink::new(100.0, 60.0, scale);
            let [x, y, w, h] = draw(&mut k, &p, LETTERS, [20.0, 30.0]);
            assert_eq!((x, w), (20.0 + BEFORE, p.size));
            assert!((y + h / 2.0 - 30.0).abs() < 0.01 && h < w, "wider than high, in the middle of the line");
            let at = |fx: f32, fy: f32| k.at(((x + w * fx) * scale) as i32, ((y + h * fy) * scale) as i32);
            // No tile behind them: clear at the corners, and through the hole of either ring.
            assert!([(0.02, 0.03), (0.98, 0.03), (0.02, 0.97), (0.98, 0.97)].iter().all(|c| at(c.0, c.1)[3] < 0.1), "{scale}");
            assert!(at(0.27, 0.5)[3] < 0.1 && at(0.74, 0.5)[3] < 0.1, "{scale}");
            let (white, violet) = (at(0.065, 0.5), at(0.935, 0.5));
            assert!(white[3] > 0.8 && white[0] > 0.8 * white[3], "{white:?}");
            assert!(violet[3] > 0.8 && violet[2] > violet[0] * 1.5, "{violet:?}");
            // Nothing is behind them: all around the place they were given it is clear.
            let within = |v: i32, from: f32, long: f32| ((from - 1.0) * scale - 1.0..=(from + long + 1.0) * scale + 1.0).contains(&(v as f32));
            for (c, l) in (0..(100.0 * scale) as i32).flat_map(|c| (0..(60.0 * scale) as i32).map(move |l| (c, l))) {
                assert!(k.at(c, l)[3] == 0.0 || within(c, x, w) && within(l, y, h), "{scale}: {c} {l}");
            }
        }
    }

    #[test]
    fn it_is_as_large_as_the_letters_before_it_ask_for() {
        let p = Presence::default();
        let [small, usual] = [12.5, LETTERS].map(|t| draw(&mut Ink::new(100.0, 60.0, 1.0), &p, t, [20.0, 30.0]));
        assert!(small[2] < usual[2] && small[0] < usual[0] && small[2] / small[3] == usual[2] / usual[3]);
        for (at, text) in [(small, 12.5), (usual, LETTERS)] {
            assert!(at[0] + at[2] < 20.0 + wide(&p, text), "what comes after it is clear of the rings");
        }
    }
}
