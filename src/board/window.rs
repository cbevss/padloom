//! The scoreboard's window: up while its key is held, or for as long as it was asked for, over
//! the game's own screen. It never takes the keyboard, and the mouse only reaches it when the
//! game lets go of the pointer or the player asks for it.

use super::state::{State, Where};
use crate::siege::cfg::{Cfg, Which};
use crate::siege::keys;
use crate::siege::show::{self, Ask};
use crate::siege::spot;
use crate::siege::windows::{BOARD, Panel, pointer};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// The window, once and for as long as Padloom runs; with nothing to show it only waits.
pub fn start() {
    crate::siege::hand::start();
    static START: std::sync::Once = std::sync::Once::new();
    START.call_once(|| {
        let _ = std::thread::Builder::new().name("padloom-board".into()).spawn(run);
    });
}

/// How often it is looked at whether it should still be there, whatever else it waits for: the
/// keys say it themselves the moment they change.
const LOOKS: Duration = Duration::from_millis(5);
/// How far apart two looks at the mouse are at the least: some mice tell of a thousand movements a
/// second.
const APART: Duration = Duration::from_millis(4);
/// How often a match that goes on is drawn while nobody looks, if anything about it changed.
const READY: Duration = Duration::from_secs(1);

fn is_asked_for() -> bool {
    super::wanted() && show::up().board
}

/// Waits for so long, or until the mouse or a key does something, or it isn't asked for any more.
fn rest(long: Duration, wait: impl Fn(Duration) -> bool, asked_for: impl Fn() -> bool) {
    let until = Instant::now() + long;
    while asked_for() {
        let left = until.saturating_duration_since(Instant::now());
        if left.is_zero() || wait(left.min(LOOKS)) {
            return;
        }
    }
}

/// Where it goes on the screen the game is on.
fn place_on(cfg: &Cfg) -> Where {
    let screen = spot::screen(cfg);
    Where { area: screen.area, unit: spot::unit(cfg, &screen), screen: Some(screen), room: None }
}

fn asked(a: &Ask) -> bool {
    matches!(a, Ask::BoardOther | Ask::BoardCareer | Ask::BoardPlay | Ask::Pin | Ask::Unpin)
}

fn run() {
    let Some(mut panel) = Panel::new(Which::Board) else { return };
    let mut state = State::new(false);
    let mut last = Instant::now();
    let mut place: Option<(Where, Arc<Cfg>, Instant)> = None;
    // When it was last seen to that a picture of the match is there before anybody asks for it.
    let mut ready: Option<Instant> = None;
    loop {
        let cfg = crate::siege::now();
        let up = is_asked_for();
        let now = Instant::now();
        let step = now.duration_since(last).as_secs_f32().min(0.05);
        last = now;
        let moves = show::moves(&cfg);
        // It goes at once, as the game's own does when its key is let go of, and comes at once too:
        // it is looked at in the middle of a fight.
        if !up {
            if panel.is_up() {
                panel.hide();
                spot::set_board(None);
                (place, ready) = (None, None);
                show::board_held(false, false);
                state.begin(&cfg);
            }
            panel.look();
            // Which page it opens on can be asked for beforehand; the rest is over.
            for a in show::asks(|a| matches!(a, Ask::BoardOther | Ask::BoardCareer | Ask::BoardPlay)) {
                if super::wanted() {
                    state.ask(a);
                }
            }
            if super::wanted() && show::playing() && ready.is_none_or(|t| t.elapsed() >= READY) {
                state.match_is(true);
                state.ready(&cfg, &place_on(&cfg), keys::reaches(&cfg), now);
                ready = Some(Instant::now());
            }
            // Its key is waited for: it has to be there at once.
            BOARD.wait(Duration::from_millis(if super::wanted() { 12 } else { 250 }));
            continue;
        }
        if !place.as_ref().is_some_and(|p| Arc::ptr_eq(&p.1, &cfg) && p.2.elapsed() < Duration::from_millis(500)) {
            place = Some((place_on(&cfg), cfg.clone(), now));
        }
        let Some((w, _, _)) = &place else { continue };
        if !panel.is_up() {
            state.begin(&cfg);
            state.match_is(show::playing());
            // What was drawn beforehand is there before anything else is done. If the match went on
            // since, the next picture has it a moment later.
            if state.is_ready(&cfg, w)
                && let Some(p) = state.picture()
            {
                panel.put(p.at, p.size, &p.dots, 1.0, true);
            }
        } else if state.match_is(show::playing()) {
            show::board_over();
        }
        let reach = keys::reaches(&cfg);
        panel.let_through(!reach && !state.dragged());
        let mut mouse = panel.look();
        mouse.held |= reach && crate::siege::windows::primary_down();
        for a in show::asks(asked) {
            state.ask(a);
        }
        state.gather(&cfg, now);
        state.point(&cfg, w, &mouse, pointer(), reach, now);
        state.gather(&cfg, now);
        let done = state.draw(&cfg, w, reach, step, now, moves);
        show::board_held(state.pinned(), state.touched() && reach);
        if (done.new || !panel.is_up() || state.dragged())
            && let Some(p) = state.picture()
        {
            panel.put(p.at, p.size, &p.dots, 1.0, done.new || !panel.is_up());
        }
        spot::set_board(state.place());
        let moving = done.moving || state.dragged();
        let hz = cfg.speed.hz * if cfg.speed.low { 0.5 } else { 1.0 };
        let rests = !moving && cfg.speed.idle && !state.touched();
        rest(Duration::from_secs_f32(if rests { (2.0 / hz).max(0.033) } else { 1.0 / hz }), |long| BOARD.wait(long), is_asked_for);
        std::thread::sleep(APART.saturating_sub(now.elapsed()));
    }
}

/// Dev aid: the board up for so long, as if its key were held.
pub fn hold(long: Duration) {
    start();
    let c = crate::siege::now();
    show::with(|s| {
        s.set_front(&c, show::Front::Game, false);
        s.board_key(&c, true, Instant::now());
    });
    std::thread::sleep(long);
    show::with(|s| s.board_key(&c, false, Instant::now()));
    std::thread::sleep(Duration::from_millis(500));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_waits_no_longer_than_its_key_is_held() {
        let sleep = |long| {
            std::thread::sleep(long);
            false
        };
        let began = Instant::now();
        rest(Duration::from_secs(5), sleep, || began.elapsed() < Duration::from_millis(30));
        assert!(began.elapsed() < Duration::from_secs(1));
        let began = Instant::now();
        rest(Duration::from_millis(30), sleep, || true);
        assert!(began.elapsed() >= Duration::from_millis(30));
        // The mouse or a key ends it too.
        let began = Instant::now();
        rest(Duration::from_secs(5), |_| true, || true);
        assert!(began.elapsed() < Duration::from_secs(1));
    }

    #[test]
    fn a_key_wakes_it_at_once() {
        let _one = crate::siege::ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
        // Rung before anybody waited it is still heard, once.
        while BOARD.wait(Duration::from_millis(1)) {}
        BOARD.ring();
        assert!(BOARD.wait(Duration::from_secs(5)) && !BOARD.wait(Duration::from_millis(1)));
        let waits = std::thread::spawn(|| {
            let began = Instant::now();
            (BOARD.wait(Duration::from_secs(5)), began.elapsed())
        });
        std::thread::sleep(Duration::from_millis(60));
        BOARD.ring();
        let (woken, took) = waits.join().unwrap();
        assert!(woken && took < Duration::from_secs(2));
    }
}
