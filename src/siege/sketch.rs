//! The application overlay as a drawing of it, with made-up players: for arranging the panels and
//! for the settings. The real one is a window of its own kind that can't be drawn from here; this
//! one has its size, its colours and its parts in their places.

use super::cfg::{Cfg, Which};
use super::ink::{At, Colour, Face, Ink, Set, set};
use super::kit::{self, Pal, Piece, Sheet, merge};
use super::preview::Pose;
use crate::lang::{meant, tr};

/// How high the two bars are, as in the overlay itself.
const FIRST: f32 = 44.0;
const SECOND: f32 = 50.0;
const PAD: f32 = 20.0;
const WON: Colour = [0x3E, 0xC4, 0x8A];
const LOST: Colour = [0xE5, 0x5B, 0x62];
const NAMES: [&str; 12] = ["Talon", "Vesper", "Nordwind", "Kestrel", "Birch", "Rowan", "Juniper", "Marlow", "Sorrel", "Quill", "Harrow", "Linnet"];

fn plain(size: f32, colour: Colour) -> Set {
    set(Face::Plain, size, colour)
}

fn strong(size: f32, colour: Colour) -> Set {
    set(Face::Strong, size, colour)
}

/// The window so many dots large, `scale` dots to a measure of its pages.
pub fn draw(pose: Pose, cfg: &Cfg, size: [i32; 2], scale: f32) -> Sheet<()> {
    let p = Pal::of(cfg, Which::App);
    let (w, h) = (size[0] as f32 / scale, size[1] as f32 / scale);
    let mut c = p.ink(w, h, scale);
    let all = [0.0, 0.0, w, h];
    c.clear(all, p.round);
    c.tint(all, p.round, p.panel, p.back.max(0.6));
    let corners = c.corners(all, p.round);
    bars(&mut c, &p, pose, w);
    let page = [PAD, FIRST + SECOND + 16.0, w - 2.0 * PAD, h - FIRST - SECOND - 32.0];
    c.within(Some([0.0, FIRST + SECOND, w, h - FIRST - SECOND - 1.0]));
    match pose {
        Pose::Profile => profile(&mut c, &p, page),
        Pose::Boards => boards(&mut c, &p, page),
        Pose::Live => live(&mut c, &p, page),
        _ => home(&mut c, &p, page),
    }
    c.within(None);
    c.round_off(corners);
    c.frame(all, p.round, p.line, kit::mix(p.hair, [255; 3], 0.18), p.border);
    let window: Sheet<()> = Sheet::of(c, all, Vec::new());
    if pose != Pose::Live {
        return window;
    }
    // The scoreboard on the page is the scoreboard, and fills all there is under the line above it.
    let top = ((FIRST + SECOND + 44.0) * scale).round() as i32;
    let state = crate::board::state::State::sample_page(&std::sync::Arc::new(cfg.clone()), [size[0], size[1] - top], p.round * scale, scale);
    let Some(board) = state.picture() else { return window };
    let own = Piece { dots: &board.dots, w: board.size[0], h: board.size[1], at: [board.at[0], board.at[1] + top], seen: 1.0 };
    let both = merge(&[Piece::of(&window, [0, 0], 1.0), own]);
    if both.size != size {
        return window;
    }
    Sheet { dots: both.dots, ..window }
}

fn bars(c: &mut Ink, p: &Pal, pose: Pose, w: f32) {
    c.tint([0.0, 0.0, w, FIRST + SECOND], 0.0, kit::mix(p.panel, [0; 3], 0.35), p.head);
    c.hair(0.0, FIRST, w, p.hair);
    c.hair(0.0, FIRST + SECOND, w, p.hair);
    kit::logo(c, 16.0, 13.0, 18.0);
    c.words(set(Face::Title, 17.0, p.text), "Padloom", 42.0, 28.0, At::Left, 90.0);
    let wide = 360.0_f32.min(w * 0.34);
    c.rect([(w - wide) / 2.0, 8.0, wide, 28.0], 7.0, p.raised);
    c.words(plain(13.0, p.soft), tr("Search a profile"), (w - wide) / 2.0 + 14.0, 27.0, At::Left, wide - 28.0);
    kit::cross(c, w - 26.0, 22.0, 4.5, p.soft);
    let mut x = 14.0;
    for (name, page) in [("Home", Pose::Home), ("Leaderboards", Pose::Boards), ("My Profile", Pose::Profile), ("Live Match", Pose::Live)] {
        let on = page == pose;
        let ink = strong(13.5, if on { p.text } else { p.soft });
        let long = c.wide(ink, tr(name)) + 28.0;
        if on {
            c.rect([x, FIRST + 8.0, long, 34.0], 7.0, p.lit);
        }
        c.words(ink, tr(name), x + 14.0, FIRST + 30.0, At::Left, long);
        x += long + 6.0;
    }
}

fn card(c: &mut Ink, p: &Pal, at: [f32; 4], head: &str) {
    c.rect(at, 9.0, p.raised);
    c.frame(at, 9.0, 1.0, p.hair, 1.0);
    if !head.is_empty() {
        c.words(strong(13.5, p.text), head, at[0] + 14.0, at[1] + 25.0, At::Left, at[2] - 28.0);
    }
}

fn figure(c: &mut Ink, p: &Pal, x: f32, y: f32, name: &str, value: &str, colour: Colour, room: f32) {
    c.words(plain(11.5, p.soft), tr(name), x, y, At::Left, room);
    c.words(set(Face::Figures, 19.0, colour), value, x, y + 23.0, At::Left, room);
}

/// How the points went: a line over a few matches.
fn went(c: &mut Ink, p: &Pal, [x, y, w, h]: [f32; 4]) {
    let steps = [0.08, 0.2, 0.15, 0.3, 0.42, 0.36, 0.5, 0.62, 0.56, 0.7, 0.82, 0.78, 0.9];
    for n in 0..4 {
        c.hair(x, y + h * n as f32 / 3.0, w, p.hair);
    }
    let at = |n: usize| [x + w * n as f32 / (steps.len() - 1) as f32, y + h * (1.0 - steps[n])];
    c.stroke(&(0..steps.len()).map(at).collect::<Vec<_>>(), 1.8, p.accent);
    for n in 1..steps.len() {
        let [x, y] = at(n);
        c.dot(x, y, 2.6, if steps[n] > steps[n - 1] { WON } else { LOST });
    }
}

fn home(c: &mut Ink, p: &Pal, [x, y, w, h]: [f32; 4]) {
    let left = (w * 0.30).max(260.0);
    card(c, p, [x, y, left, 176.0], "");
    c.rect([x + 14.0, y + 14.0, 60.0, 60.0], 8.0, p.whole);
    c.words(set(Face::Title, 22.0, p.text), "Nordwind", x + 88.0, y + 40.0, At::Left, left - 100.0);
    c.words(plain(12.0, p.soft), &crate::tf!("Level {}", 184), x + 88.0, y + 60.0, At::Left, left - 100.0);
    for (n, (name, value, colour)) in [("K/D", "1.24", WON), ("Won", "56%", WON), ("Matches", "214", p.text)].into_iter().enumerate() {
        figure(c, p, x + 14.0 + n as f32 * (left - 28.0) / 3.0, y + 108.0, name, value, colour, left / 3.0 - 12.0);
    }
    let right = [x + left + 14.0, y, w - left - 14.0, 176.0];
    card(c, p, right, tr("Rank distribution"));
    let many = 24;
    let each = (right[2] - 28.0) / many as f32;
    for n in 0..many {
        let t = (n as f32 - 9.5) / 6.0;
        let tall = 104.0 * (-t * t).exp() + 3.0;
        c.rect([right[0] + 14.0 + n as f32 * each, y + 162.0 - tall, each - 3.0, tall], 2.0, if n == 12 { p.accent } else { p.lit });
    }
    matches(c, p, [x, y + 190.0, w, h - 190.0]);
}

fn matches(c: &mut Ink, p: &Pal, [x, y, w, h]: [f32; 4]) {
    c.words(strong(13.5, p.text), tr("Latest matches"), x, y + 16.0, At::Left, w);
    let rows = [("Clubhouse", "4 : 2", "9 / 4", true), ("Chalet", "2 : 4", "3 / 5", false), ("Border", "4 : 1", "7 / 2", true), ("Oregon", "5 : 4", "8 / 6", true), ("Bank", "1 : 4", "2 / 4", false), ("Kafe Dostoyevsky", "4 : 3", "6 / 5", true), ("Consulate", "4 : 0", "5 / 1", true), ("Villa", "3 : 5", "7 / 7", false)];
    for (n, (map, score, did, won)) in rows.into_iter().enumerate() {
        let at = y + 30.0 + n as f32 * 54.0;
        if at + 48.0 > y + h {
            break;
        }
        let colour = if won { WON } else { LOST };
        c.rect([x, at, w, 48.0], 8.0, p.raised);
        c.rect([x, at + 8.0, 3.0, 32.0], 1.5, colour);
        c.words(strong(13.5, p.text), map, x + 18.0, at + 29.0, At::Left, w * 0.3);
        c.words(set(Face::Figures, 17.0, colour), score, x + w * 0.45, at + 30.0, At::Middle, 80.0);
        c.words(strong(13.0, p.text), did, x + w * 0.68, at + 29.0, At::Middle, 80.0);
        c.words(plain(12.5, p.soft), tr("Ranked"), x + w - 18.0, at + 29.0, At::Right, 120.0);
    }
}

fn profile(c: &mut Ink, p: &Pal, [x, y, w, h]: [f32; 4]) {
    card(c, p, [x, y, w, 150.0], "");
    c.rect([x + 18.0, y + 22.0, 92.0, 92.0], 10.0, p.whole);
    c.words(set(Face::Title, 28.0, p.text), "Nordwind", x + 128.0, y + 66.0, At::Left, w - 160.0);
    c.words(plain(12.5, p.soft), &crate::tf!("Level {}", 184), x + 128.0, y + 90.0, At::Left, 200.0);
    let mut at = x + 128.0;
    for (n, name) in ["Overview", "Matches", "Seasons", "Encounters", "Operators", "Maps"].into_iter().enumerate() {
        let ink = strong(13.0, if n == 0 { p.accent } else { p.soft });
        let long = c.words(ink, tr(name), at, y + 134.0, At::Left, 140.0);
        if n == 0 {
            c.rect([at, y + 147.0, long, 2.0], 0.0, p.accent);
        }
        at += long + 28.0;
    }
    let (top, left) = (y + 164.0, (w * 0.28).max(240.0));
    card(c, p, [x, top, left, h - 164.0], tr("Ranked"));
    for (n, (name, value, colour)) in [("K/D", "1.24", WON), ("Won", "56%", WON), ("Headshots", "48%", p.text), ("Matches", "214", p.text), ("Kills", "1,038", p.text), ("Deaths", "837", p.text)].into_iter().enumerate() {
        let (col, row) = (n % 2, n / 2);
        figure(c, p, x + 14.0 + col as f32 * (left - 28.0) / 2.0, top + 58.0 + row as f32 * 54.0, name, value, colour, left / 2.0 - 18.0);
    }
    let right = [x + left + 14.0, top, w - left - 14.0, 210.0_f32.min(h - 164.0)];
    card(c, p, right, tr("Rank points this season"));
    went(c, p, [right[0] + 18.0, top + 46.0, right[2] - 36.0, right[3] - 66.0]);
    if h > 460.0 {
        matches(c, p, [right[0], top + 224.0, right[2], h - 388.0]);
    }
}

fn boards(c: &mut Ink, p: &Pal, [x, y, w, h]: [f32; 4]) {
    c.words(set(Face::Title, 24.0, p.text), tr("Leaderboards"), x, y + 24.0, At::Left, w);
    let top = y + 44.0;
    card(c, p, [x, top, w, h - 44.0], "");
    let cols = [(0.03, "#", At::Left), (0.09, "Player name", At::Left), (0.56, "Points", At::Right), (0.70, "K/D", At::Right), (0.84, "Won", At::Right), (0.97, "Matches", At::Right)];
    for (at, name, side) in cols {
        c.words(plain(12.0, p.soft), if name == "Player name" { meant("Player", "Player name") } else { tr(name) }, x + w * at, top + 23.0, side, w * 0.2);
    }
    for (n, name) in NAMES.iter().enumerate() {
        let line = top + 34.0 + n as f32 * 44.0;
        if line + 44.0 > y + h {
            break;
        }
        c.hair(x, line, w, p.hair);
        if *name == "Nordwind" {
            c.tint([x + 1.0, line, w - 2.0, 44.0], 0.0, p.accent, 0.12);
        }
        let k = n as f32;
        let says = [format!("{}", n + 1), name.to_string(), format!("{}", 5_412 - n * 37), format!("{:.2}", 1.71 - k * 0.04), format!("{}%", 68 - n), format!("{}", 402 - n * 13)];
        for ((at, _, side), value) in cols.into_iter().zip(says) {
            c.words(strong(13.5, if at < 0.05 { p.soft } else { p.text }), &value, x + w * at, line + 27.0, side, w * 0.3);
        }
    }
}

/// What stands above the scoreboard on the page.
fn live(c: &mut Ink, p: &Pal, [_, _, w, _]: [f32; 4]) {
    let y = FIRST + SECOND + 22.0;
    c.dot(22.0, y, 4.0, LOST);
    c.words(strong(14.0, p.text), &crate::tf!("Round {} is being played", 4), 35.0, y + 5.0, At::Left, w * 0.5);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_page_is_as_large_as_the_window_and_none_is_empty() {
        let c = Cfg::default();
        let all = [Pose::Home, Pose::Profile, Pose::Boards, Pose::Live].map(|p| draw(p, &c, [710, 438], 0.5));
        for s in &all {
            assert_eq!(([s.w, s.h], s.panel, s.dots.len()), ([710, 438], [0, 0, 710, 438], 710 * 438 * 4));
        }
        assert!((1..4).all(|n| all[..n].iter().all(|o| o.dots != all[n].dots)));
    }
}
