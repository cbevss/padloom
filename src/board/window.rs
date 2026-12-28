//! The scoreboard's window: up while its key is held, or for as long as it was asked for, over
//! the game's own screen. It never takes the keyboard, and the mouse only reaches it when the
//! game lets go of the pointer or the player asks for it.

use super::state::{State, Where, settle, toward};
use crate::siege::cfg::{Cfg, Which};
use crate::siege::keys;
use crate::siege::show::{self, Ask};
use crate::siege::spot;
use crate::siege::windows::{Panel, pointer};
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

/// How long it takes to come at the most: it is looked at in the middle of a fight. It goes at
/// once, as the game's own does when its key is let go of.
const COMES: f32 = 90.0;
/// How often it is looked at whether it should still be there, whatever else it waits for.
const LOOKS: Duration = Duration::from_millis(5);

fn is_asked_for() -> bool {
    super::wanted() && show::up().board
}

/// Waits for so long, or until it isn't asked for any more.
fn rest(long: Duration, asked_for: impl Fn() -> bool) {
    let until = Instant::now() + long;
    while asked_for() {
        let left = until.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return;
        }
        std::thread::sleep(left.min(LOOKS));
    }
}

fn asked(a: &Ask) -> bool {
    matches!(a, Ask::BoardOther | Ask::BoardCareer | Ask::BoardPlay | Ask::Pin | Ask::Unpin)
}

fn run() {
    let Some(mut panel) = Panel::new(Which::Board) else { return };
    let mut state = State::new(false);
    let mut last = Instant::now();
    let mut seen = 0.0f32;
    let mut place: Option<(Where, Arc<Cfg>, Instant)> = None;
    loop {
        let cfg = crate::siege::now();
        let up = is_asked_for();
        let now = Instant::now();
        let step = now.duration_since(last).as_secs_f32().min(0.05);
        last = now;
        let moves = show::moves(&cfg);
        let was = seen;
        seen = if up { toward(seen, 1.0, step, cfg.looks.motion_ms.min(COMES), moves) } else { 0.0 };
        if seen == 0.0 {
            if panel.is_up() {
                panel.hide();
                spot::set_board(None);
                place = None;
                show::board_held(false, false);
            }
            panel.look();
            // Which page it opens on can be asked for beforehand; the rest is over.
            for a in show::asks(|a| matches!(a, Ask::BoardOther | Ask::BoardCareer | Ask::BoardPlay)) {
                if super::wanted() {
                    state.ask(a);
                }
            }
            // Its key is waited for: it has to be there at once.
            std::thread::sleep(Duration::from_millis(if super::wanted() { 12 } else { 250 }));
            continue;
        }
        if was == 0.0 {
            state.begin(&cfg);
            state.match_is(show::playing());
        } else if state.match_is(show::playing()) {
            show::board_over();
        }
        if !place.as_ref().is_some_and(|p| Arc::ptr_eq(&p.1, &cfg) && p.2.elapsed() < Duration::from_millis(500)) {
            let screen = spot::screen(&cfg);
            place = Some((Where { area: screen.area, unit: spot::unit(&cfg, &screen), screen: Some(screen), room: None }, cfg.clone(), now));
        }
        let Some((w, _, _)) = &place else { continue };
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
        if (done.new || seen != was || !panel.is_up() || state.dragged())
            && let Some(p) = state.picture()
        {
            panel.put(p.at, p.size, &p.dots, settle(seen), done.new || !panel.is_up());
        }
        spot::set_board(state.place());
        let moving = done.new || done.moving || seen < 1.0 || state.dragged();
        let hz = cfg.speed.hz * if cfg.speed.low { 0.5 } else { 1.0 };
        let rests = !moving && cfg.speed.idle && !state.touched();
        rest(Duration::from_secs_f32(if rests { (2.0 / hz).max(0.033) } else { 1.0 / hz }), is_asked_for);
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
        let began = Instant::now();
        rest(Duration::from_secs(5), || began.elapsed() < Duration::from_millis(30));
        assert!(began.elapsed() < Duration::from_secs(1));
        let began = Instant::now();
        rest(Duration::from_millis(30), || true);
        assert!(began.elapsed() >= Duration::from_millis(30));
    }
}
