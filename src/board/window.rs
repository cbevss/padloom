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
    static START: std::sync::Once = std::sync::Once::new();
    START.call_once(|| {
        let _ = std::thread::Builder::new().name("padloom-board".into()).spawn(run);
    });
}

/// How long it takes to come and to go at the most: it is looked at in the middle of a fight.
const COMES: f32 = 90.0;
const GOES: f32 = 70.0;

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
        let up = super::wanted() && show::up().board;
        let now = Instant::now();
        let step = now.duration_since(last).as_secs_f32().min(0.05);
        last = now;
        let moves = show::moves(&cfg);
        let was = seen;
        let ms = cfg.looks.motion_ms;
        seen = toward(seen, up as u8 as f32, step, if up { ms.min(COMES) } else { (ms * 0.7).min(GOES) }, moves);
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
        }
        if !place.as_ref().is_some_and(|p| Arc::ptr_eq(&p.1, &cfg) && p.2.elapsed() < Duration::from_millis(500)) {
            let screen = spot::screen(&cfg);
            place = Some((Where { area: screen.area, unit: spot::unit(&cfg, &screen), screen: Some(screen), room: None }, cfg.clone(), now));
        }
        let Some((w, _, _)) = &place else { continue };
        let reach = up && keys::reaches(&cfg);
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
        // On its way out it is in nobody's way any more.
        spot::set_board(state.place().filter(|_| up));
        let moving = done.new || done.moving || seen < 1.0 || !up || state.dragged();
        let hz = cfg.speed.hz * if cfg.speed.low { 0.5 } else { 1.0 };
        let rests = !moving && cfg.speed.idle && !state.touched();
        std::thread::sleep(Duration::from_secs_f32(if rests { (2.0 / hz).max(0.033) } else { 1.0 / hz }));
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
