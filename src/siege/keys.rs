//! The keys of the panels over Siege, looked at by the engine on every pass, and whether the
//! mouse can reach the panels.

use super::cfg::{Cfg, ESC, Keys, Reach, TAB};
use super::show::{self, Front, Pressed};
use crate::scripts::{HotInput, Hotkey, Inputs};
use std::sync::Mutex;
use std::sync::atomic::{AtomicIsize, Ordering};
use std::time::Instant;
use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::UI::WindowsAndMessaging::{CURSOR_SHOWING, CURSORINFO, GetCursorInfo, GetForegroundWindow, SetForegroundWindow};

/// Everything a key can do.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[repr(usize)]
pub enum Does {
    Board,
    App,
    Report,
    All,
    Away,
    Touch,
    Editor,
    Tab,
    Career,
    Play,
    View,
    Fights,
    Lobby,
    Round,
    Earlier,
    Later,
    Latest,
    Pin,
    Unpin,
    Home,
    Boards,
    Mine,
    Live,
    Search,
    Settings,
    Reset,
    Streamer,
    Escape,
}

const ALT: u16 = 0x12;
const MANY: usize = Does::Escape as usize + 1;

fn of(k: &Keys) -> [Option<&Hotkey>; MANY - 1] {
    [
        &k.board, &k.app, &k.report, &k.all, &k.away, &k.mouse, &k.editor, &k.tab, &k.career, &k.play, &k.view, &k.fights, &k.lobby, &k.round, &k.earlier, &k.later, &k.latest, &k.pin, &k.unpin, &k.home, &k.boards, &k.mine, &k.live,
        &k.search, &k.settings, &k.reset, &k.streamer,
    ]
    .map(Option::as_ref)
}

/// Whether any key is set, so that the engine watches the keyboard for them.
pub fn wanted(c: &Cfg) -> bool {
    c.general.on || c.keys.all.is_some()
}

/// How each key was at the last look; not known yet, or since it was given another job, is none.
struct Was {
    down: [Option<bool>; MANY],
    set: Keys,
}

static WAS: Mutex<Option<Was>> = Mutex::new(None);

/// Looks at the keys. `quiet` presses nothing: Padloom's own window is in front, or a key is
/// being chosen in it.
pub fn poll(c: &Cfg, inp: &Inputs, quiet: bool) {
    // One that is kept from the game is only known here.
    let key = |vk: u16| (inp.key)(vk) || crate::kbm::kept(vk);
    let inp = &Inputs { key: &key, pad: inp.pad };
    let mut was = WAS.lock().unwrap_or_else(|e| e.into_inner());
    let was = was.get_or_insert_with(|| Was { down: [None; MANY], set: c.keys.clone() });
    if was.set != c.keys {
        // A key given another job while it is down does nothing until it is pressed again.
        (was.down, was.set) = ([None; MANY], c.keys.clone());
    }
    let keys = of(&c.keys);
    let mut now = [None; MANY];
    let alone = |k: &Hotkey| {
        // N alone isn't Alt with N, and Alt with N isn't N: the one with more to it counts.
        let held = inp.modifiers();
        !keys.iter().flatten().any(|o| o.input == k.input && o.mods.len() > k.mods.len() && k.mods.iter().all(|m| o.mods.contains(m)) && o.mods.iter().all(|m| held.contains(m)))
    };
    // Alt with Tab goes to another window, and the game may still be in front for a moment.
    let leaving = |k: &Hotkey| k.input == HotInput::Key(TAB) && !k.mods.contains(&ALT) && (inp.key)(ALT);
    for (n, key) in keys.iter().enumerate() {
        now[n] = key.map(|k| k.down(inp, was.down[n].unwrap_or(false)) && alone(k) && !leaving(k));
    }
    now[Does::Escape as usize] = Some((inp.key)(ESC));
    let before = std::mem::replace(&mut was.down, now);
    // The first look at a key says nothing: it may have been down for a while.
    let of = |d: Does| {
        let (was, now) = (before[d as usize], now[d as usize].unwrap_or(false));
        Pressed { down: now && was.is_some(), now: now && was == Some(false), freed: !now && was == Some(true) }
    };
    let time = Instant::now();
    show::keys(c, time, quiet || (!c.general.on && !of(Does::All).now), pointer_shows, of);
    crate::kbm::keep(match &c.keys.mouse {
        // While it is for the mouse the game doesn't hear of it: it is likely to mean something there.
        Some(Hotkey { mods, input: HotInput::Key(vk) }) if !quiet && mods.iter().all(|m| inp.modifiers().contains(m)) && show::with(|s| s.touch_counts(c, time)) => *vk,
        _ => 0,
    });
    if of(Does::Escape).now && c.touch.esc && !quiet && reaches(c) {
        show::with(|s| s.escape(c, time));
    }
}

/// The window of the application overlay, while there is one, and of the two others while they
/// have taken the keyboard for the mouse's sake.
static OWN: AtomicIsize = AtomicIsize::new(0);

pub fn set_own(window: isize) {
    OWN.store(window, Ordering::Relaxed);
}

pub fn own() -> isize {
    OWN.load(Ordering::Relaxed)
}

/// Looks at what is in front, a few times a second.
pub fn look(c: &Cfg, siege: bool) {
    let window = unsafe { GetForegroundWindow() } as isize;
    let own = window != 0 && (window == own() || super::windows::is_ours(window) || super::hand::is(window));
    let front = match () {
        _ if own => Front::Own,
        // Dev aid: PADLOOM_NOTE_SHOW stands in for the game.
        _ if siege || std::env::var_os("PADLOOM_NOTE_SHOW").is_some() => Front::Game,
        _ => Front::Other,
    };
    if siege {
        super::spot::game_seen(window);
    }
    let minimised = front == Front::Other && super::spot::minimised();
    show::with(|s| s.set_front(c, front, minimised));
}

/// Whether the mouse can reach the report and the scoreboard now.
pub fn reaches(c: &Cfg) -> bool {
    match c.touch.reach {
        Reach::Free => show::touch_asked() || pointer_shows(),
        Reach::Held | Reach::Toggled => show::touch_asked(),
        Reach::Never => false,
    }
}

/// Whether the pointer is to be seen: a game that turns the view with the mouse mostly hides it.
pub(super) fn pointer_shows() -> bool {
    unsafe {
        let mut info: CURSORINFO = std::mem::zeroed();
        info.cbSize = std::mem::size_of::<CURSORINFO>() as u32;
        GetCursorInfo(&mut info) != 0 && info.flags & CURSOR_SHOWING != 0
    }
}

/// Gives the keyboard back to the game after a panel had it.
pub fn back_to_game() {
    if let Some(game) = super::spot::game() {
        unsafe { SetForegroundWindow(game as HWND) };
    }
}

#[cfg(test)]
mod tests {
    use super::super::cfg::{F2, Hold};
    use super::*;

    /// The keys as they are held down, one look after the other.
    fn look(c: &Cfg, down: &[u16]) {
        let key = |vk: u16| down.contains(&vk);
        poll(c, &Inputs { key: &key, pad: None }, false);
    }

    /// All in one, for there is only one of what they change.
    #[test]
    fn the_keys_open_and_close_the_panels() {
        let _one = crate::siege::ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
        let _keys = crate::kbm::ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
        let mut c = Cfg::default();
        show::with(|s| *s = Default::default());
        show::with(|s| s.set_front(&c, Front::Game, false));
        let up = |c: &Cfg| show::with(|s| s.up(c, Instant::now()));
        look(&c, &[]);
        look(&c, &[TAB]);
        assert!(up(&c).board);
        look(&c, &[]);
        assert!(!up(&c).board);
        look(&c, &[ALT, TAB]);
        assert!(!up(&c).board);
        look(&c, &[]);
        // Alt with N, let go of in either order; N alone is the game's.
        look(&c, &[0x4E]);
        assert!(!up(&c).report);
        look(&c, &[]);
        look(&c, &[0x12]);
        look(&c, &[0x12, 0x4E]);
        look(&c, &[0x4E]);
        look(&c, &[]);
        assert!(up(&c).report);
        look(&c, &[0x12, 0x4E]);
        look(&c, &[0x12]);
        look(&c, &[]);
        assert!(!up(&c).report);
        look(&c, &[F2]);
        look(&c, &[F2]);
        assert!(up(&c).app);
        look(&c, &[]);
        // Under it the scoreboard's key does nothing, nor does any while somebody writes.
        look(&c, &[TAB]);
        assert!(!up(&c).board);
        // A letter given to it is written; F2 writes nothing, and closes it still. While a key is
        // being chosen it is only that key.
        c.keys.app = Some(Hotkey { mods: vec![], input: HotInput::Key(0x4F) });
        show::set_typing(true, false);
        look(&c, &[]);
        look(&c, &[0x4F]);
        assert!(up(&c).app);
        c.keys.app = Cfg::default().keys.app;
        show::set_typing(false, true);
        look(&c, &[]);
        look(&c, &[F2]);
        assert!(up(&c).app);
        look(&c, &[]);
        show::set_typing(true, false);
        look(&c, &[F2]);
        assert!(!up(&c).app);
        look(&c, &[]);
        look(&c, &[F2]);
        assert!(up(&c).app);
        show::set_typing(false, false);
        look(&c, &[]);
        look(&c, &[F2]);
        look(&c, &[]);
        assert!(!up(&c).app);
        // A key that was down when it got its job waits to be pressed.
        look(&c, &[0x55]);
        c.keys.board = Some(Hotkey { mods: vec![], input: HotInput::Key(0x55) });
        look(&c, &[0x55]);
        assert!(!up(&c).board);
        look(&c, &[]);
        look(&c, &[0x55]);
        assert!(up(&c).board);
        look(&c, &[]);
        c.keys.board_way = Hold::Toggle;
        look(&c, &[]);
        look(&c, &[0x55]);
        look(&c, &[]);
        assert!(up(&c).board);
        // With the mouse on the scoreboard the hook doesn't hear of its key being let go of. The
        // scoreboard goes all the same, and the mouse is the game's again.
        (c.keys.board, c.keys.board_way) = (Some(Hotkey { mods: vec![], input: HotInput::Key(0xED) }), Hold::Hold);
        look(&c, &[]);
        show::with(|s| *s = Default::default());
        show::with(|s| s.set_front(&c, Front::Game, false));
        let engine = |own: bool, windows: bool| {
            crate::kbm::catch_up(own, false, |vk| windows && vk == 0xED);
            let key = |vk: u16| vk == 0xED && (crate::kbm::pressed(vk) || windows);
            poll(&c, &Inputs { key: &key, pad: None }, false);
        };
        engine(false, false);
        crate::kbm::hold_down(0xED);
        engine(false, true);
        show::with(|s| s.touch_key(&c, true, true, || false, Instant::now()));
        assert!(up(&c).board && show::hand());
        show::with(|s| s.set_front(&c, Front::Own, false));
        engine(true, true);
        assert!(up(&c).board);
        engine(true, false);
        assert!(!up(&c).board && !show::hand());
        // From the scoreboard a click on a name opened the application overlay, with the key still
        // down. That is let go of there, where the hook doesn't hear of it either: once the overlay
        // is closed the scoreboard is gone, and its key brings it up again as ever.
        show::with(|s| s.set_front(&c, Front::Game, false));
        engine(false, false);
        crate::kbm::hold_down(0xED);
        engine(false, true);
        assert!(up(&c).board);
        show::with(|s| s.set_app(&c, true, Instant::now()));
        engine(true, true);
        assert!(up(&c).app && !up(&c).board);
        engine(true, false);
        show::with(|s| s.set_app(&c, false, Instant::now()));
        engine(false, false);
        assert_eq!(up(&c), Default::default());
        crate::kbm::hold_down(0xED);
        engine(false, true);
        assert!(up(&c).board);
        engine(true, false);
        c.keys.board = Some(Hotkey { mods: vec![], input: HotInput::Key(0x55) });
        // A key for a page opens what the page is of.
        c.keys.live = Some(Hotkey { mods: vec![], input: HotInput::Key(0x70) });
        look(&c, &[]);
        look(&c, &[0x70]);
        assert!(up(&c).app);
        assert_eq!(show::asks(|a| matches!(a, show::Ask::Page(_))), [show::Ask::Page(3)]);
        show::with(|s| *s = Default::default());
        *WAS.lock().unwrap() = None;
    }
}
