//! The warning that the defuser lies on the ground. Siege tells the attackers so with a small
//! sign that is easily missed; this one comes up when nobody has picked it up for a while. Only
//! the player's own team is told of its own defuser, as the game itself has it.

use super::cfg::{Cfg, DropAt, DropSize, Nine, Which};
use super::ink::{At, Face, Ink, Set};
use super::kit::{Pal, Sheet};
use super::show::{self, Phase};
use super::{spot, windows};
use crate::lang::tr;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

static ON: AtomicBool = AtomicBool::new(false);

pub fn wanted() -> bool {
    ON.load(Ordering::Relaxed)
}

pub fn set(on: bool) {
    if ON.swap(on, Ordering::Relaxed) == on || !on {
        return;
    }
    crate::hitlog::start();
    static START: std::sync::Once = std::sync::Once::new();
    START.call_once(|| {
        let _ = std::thread::Builder::new().name("padloom-defuser".into()).spawn(run);
    });
}

/// Siege's own yellow for the objective, a little softer.
const AMBER: [u8; 3] = [0xF2, 0xBE, 0x3C];
const HIGH: f32 = 34.0;

/// The defuser's case: a box with a handle, and the two lights of its lock.
fn case(c: &mut Ink, x: f32, y: f32, ground: [u8; 3]) {
    c.frame([x + 4.6, y - 3.4, 8.8, 7.0], 2.2, 1.7, AMBER, 1.0);
    c.rect([x, y, 18.0, 12.4], 2.2, AMBER);
    c.rect([x, y + 5.3, 18.0, 1.4], 0.0, ground);
    c.rect([x + 7.0, y + 3.6, 4.0, 4.8], 1.0, ground);
}

/// Its picture, so many dots to a measure of a screen 1080 high.
pub fn draw(c: &Cfg, scale: f32) -> Sheet<()> {
    let pal = Pal::of(c, Which::Report);
    let (edge, says) = (pal.edge(), tr("Defuser dropped"));
    let how = Set { face: Face::Strong, size: 15.5, colour: pal.text, apart: 0.2 };
    let wide = 13.0 + 18.0 + 10.0 + pal.ink(1.0, 1.0, scale).wide(how, says).min(320.0) + 15.0;
    let mut k = pal.ink(wide + 2.0 * edge, HIGH + 2.0 * edge, scale);
    k.from = [(edge * scale).round() as i32; 2];
    let at = [0.0, 0.0, wide, HIGH];
    // It is read in the middle of a fight, on whatever is behind it.
    pal.ground(&mut k, at, pal.back.max(0.88));
    case(&mut k, 13.0, 12.6, pal.panel);
    k.words(how, says, 41.0, 22.6, At::Left, 320.0);
    Sheet::of(k, at, vec![])
}

pub fn scale(c: &Cfg, unit: f32) -> f32 {
    unit * match c.defuser.size {
        DropSize::Small => 0.85,
        DropSize::Medium => 1.0,
        DropSize::Large => 1.35,
    }
}

/// Where its top left corner goes. The three places are the ones where Siege itself has nothing.
pub fn place(c: &Cfg, area: [i32; 4], size: [f32; 2], unit: f32) -> [i32; 2] {
    let d = &c.defuser;
    let (at, margin, down) = match d.place {
        DropAt::Low => (Nine::Bottom, 270.0, 0.0),
        DropAt::High => (Nine::Top, 112.0, 0.0),
        DropAt::Middle => (Nine::Centre, 0.0, 130.0),
    };
    spot::stand(&super::cfg::Spot { at, margin, x: d.right, y: down - d.up, ..Default::default() }, area, size, unit, true)
}

/// Watches for the moment, and shows it for as long as it holds.
fn run() {
    let mut panel: Option<windows::Panel> = None;
    // What is drawn: the picture, where it goes, and what it was drawn from.
    let mut drawn: Option<(std::sync::Arc<Cfg>, crate::lang::Lang, Instant, Sheet<()>, [i32; 2])> = None;
    let (mut seen, mut last) = (0.0f32, Instant::now());
    loop {
        let (c, now) = (super::now(), Instant::now());
        let up = wanted() && show::up().defuser;
        let step = now.duration_since(last).as_secs_f32().min(0.05);
        last = now;
        let to = up as u8 as f32;
        seen = if !c.moves() { to } else if up { (seen + step / 0.14).min(1.0) } else { (seen - step / 0.12).max(0.0) };
        if seen == 0.0 {
            if let Some(p) = panel.as_mut() {
                if p.is_up() {
                    p.hide();
                }
                p.look();
            }
            drawn = None;
            std::thread::sleep(Duration::from_millis(match show::phase() {
                Phase::Action if wanted() => 60,
                _ if wanted() => 250,
                _ => 1000,
            }));
            continue;
        }
        if panel.is_none() {
            panel = windows::Panel::warning();
        }
        let Some(p) = panel.as_mut() else {
            std::thread::sleep(Duration::from_secs(1));
            continue;
        };
        p.look();
        let lang = crate::lang::now();
        let fresh = drawn.as_ref().is_none_or(|d| !std::sync::Arc::ptr_eq(&d.0, &c) || d.1 != lang || d.2.elapsed() > Duration::from_millis(1000));
        if fresh {
            let screen = spot::screen(&c);
            let unit = spot::unit(&c, &screen);
            let s = draw(&c, scale(&c, unit));
            let size = [s.panel[2] - s.panel[0], s.panel[3] - s.panel[1]].map(|v| v as f32);
            let at = place(&c, screen.area, size, unit);
            let at = [at[0] - s.panel[0], at[1] - s.panel[1]];
            drawn = Some((c.clone(), lang, now, s, at));
        }
        if let Some((.., s, at)) = &drawn {
            p.put(*at, [s.w, s.h], &s.dots, seen, fresh);
        }
        std::thread::sleep(Duration::from_millis(if seen < 1.0 { 16 } else { 50 }));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_stands_clear_of_siege_and_on_the_screen() {
        let mut c = Cfg::default();
        for (wide, high) in [(1920, 1080), (2560, 1440), (3440, 1440), (1280, 720), (3840, 2160)] {
            let screen = spot::Screen { area: [-wide, 0, 0, high], main: false, ..Default::default() };
            let unit = spot::unit(&c, &screen);
            for size in DropSize::ALL {
                c.defuser.size = *size;
                let s = draw(&c, scale(&c, unit));
                let [w, h] = [s.panel[2] - s.panel[0], s.panel[3] - s.panel[1]];
                for at in DropAt::ALL {
                    c.defuser.place = *at;
                    let [x, y] = place(&c, screen.area, [w as f32, h as f32], unit);
                    assert!((x + w / 2 + wide / 2).abs() <= 1, "{x} {w}");
                    // Above the name of the room, under the score, and clear of the crosshair.
                    let (top, foot) = (y as f32 / unit, (y + h) as f32 / unit);
                    match at {
                        DropAt::Low => assert!(foot < 822.0 && top > 700.0, "{top} {foot}"),
                        DropAt::High => assert!(top > 100.0 && foot < 220.0, "{top} {foot}"),
                        DropAt::Middle => assert!(top > 620.0 && foot < 720.0, "{top} {foot}"),
                    }
                }
            }
        }
        // Moved as far as it goes, all of it is still to be seen.
        (c.defuser.place, c.defuser.right, c.defuser.up) = (DropAt::Low, 900.0, -500.0);
        assert_eq!(place(&c, [0, 0, 1920, 1080], [200.0, 34.0], 1.0), [1720, 1046]);
    }

    #[test]
    fn it_is_wide_enough_for_what_it_says_in_every_size() {
        let mut c = Cfg::default();
        let wide = |c: &Cfg| {
            let s = draw(c, scale(c, 1.0));
            s.panel[2] - s.panel[0]
        };
        let sizes: Vec<i32> = DropSize::ALL.iter().map(|s| { c.defuser.size = *s; wide(&c) }).collect();
        assert_eq!((DropSize::default(), DropSize::ALL[1]), (DropSize::Medium, DropSize::Medium));
        assert!(sizes[0] < sizes[1] && sizes[1] < sizes[2], "{sizes:?}");
    }
}
