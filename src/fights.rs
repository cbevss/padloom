//! The damage report of a Siege round, over the game from when the round ends until the next one
//! begins: who you hurt on the left, who hurt you on the right, a fight to a line. It never takes
//! the keyboard; the mouse reaches it when the game lets go of the pointer (choosing an operator,
//! say), to look at another round, at everybody, or closer at one fight.
//!
//! Where the hits come from: the replay Siege saves (`replay`, `damage`) or, where there is one,
//! the list another program on this PC keeps (`hitlog`), which has guns, rooms and body parts.

mod ink;
mod page;

pub use page::calm;

use crate::toast::{put_picture, screen};
use page::Hot;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicI32, Ordering};
use std::time::{Duration, Instant};
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Controls::WM_MOUSELEAVE;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{TME_LEAVE, TRACKMOUSEEVENT, TrackMouseEvent};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

/// The parts of a body a hit can land on.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Limb {
    Head,
    Body,
    LeftArm,
    RightArm,
    LeftLeg,
    RightLeg,
}

/// Anybody in the round.
#[derive(Clone, PartialEq, Debug, Default)]
pub struct Someone {
    /// As the game showed it; empty when it kept the name to itself.
    pub name: String,
    /// The operator they were, as the game writes it: "ORYX".
    pub operator: String,
    pub you: bool,
    pub mate: bool,
    /// The guns they carried, each with what was on it.
    pub guns: Vec<(String, String)>,
}

/// One hit. Who is a place in the round's list of players.
#[derive(Clone, PartialEq, Debug, Default)]
pub struct Hit {
    pub by: Option<usize>,
    pub of: usize,
    /// The health it cost, and what was left after.
    pub lost: u32,
    pub left: u32,
    /// When, in thousandths of a second from some moment in the round.
    pub when: i64,
    /// What the round's clock had left, in the same.
    pub clock: Option<i64>,
    pub limb: Option<Limb>,
    /// The gun or gadget; may be empty.
    pub with: String,
    pub gadget: bool,
    /// How far, and how much higher the one who was hit stood, in metres.
    pub far: Option<f32>,
    pub higher: Option<f32>,
    /// The rooms: whose hit it was, and who was hit.
    pub rooms: [String; 2],
}

#[derive(Clone, PartialEq, Debug, Default)]
pub struct Kill {
    pub by: Option<usize>,
    pub of: usize,
    pub headshot: bool,
    pub when: i64,
    pub clock: Option<i64>,
}

#[derive(Clone, PartialEq, Debug, Default)]
pub struct Report {
    /// The match, by the game's own id, and which of its rounds, from 0.
    pub id: String,
    pub number: u32,
    pub players: Vec<Someone>,
    /// In the order they were made.
    pub hits: Vec<Hit>,
    pub kills: Vec<Kill>,
    /// Whether the hits were listed as they were made, rather than worked out.
    pub exact: bool,
}

/// What one of the two in a fight did to the other.
#[derive(Clone, PartialEq, Debug, Default)]
pub struct Side {
    pub lost: u32,
    pub killed: bool,
    pub headshot: bool,
    /// The hits, by their place in the round's list.
    pub hits: Vec<usize>,
    /// What did the most of it.
    pub with: String,
}

/// You and somebody else.
#[derive(Clone, PartialEq, Debug, Default)]
pub struct Fight {
    pub who: usize,
    pub out: Side,
    pub into: Side,
    /// Whether they were dead when the round was over, whoever did it.
    pub died: bool,
}

impl Report {
    pub fn me(&self) -> Option<usize> {
        self.players.iter().position(|p| p.you)
    }

    /// Everything one player did to another.
    pub fn side(&self, by: usize, of: usize) -> Side {
        let hits: Vec<usize> = (0..self.hits.len()).filter(|&n| self.hits[n].by == Some(by) && self.hits[n].of == of).collect();
        let kill = self.kills.iter().rfind(|k| k.by == Some(by) && k.of == of);
        let mut with: Vec<(&str, u32)> = Vec::new();
        for h in hits.iter().map(|&n| &self.hits[n]).filter(|h| !h.with.is_empty()) {
            match with.iter_mut().find(|w| w.0 == h.with) {
                Some(w) => w.1 += h.lost,
                None => with.push((&h.with, h.lost)),
            }
        }
        // Of two that did as much, the one used first.
        let with = with.iter().rev().max_by_key(|w| w.1).map_or(String::new(), |w| w.0.to_string());
        Side { lost: hits.iter().map(|&n| self.hits[n].lost).sum(), killed: kill.is_some(), headshot: kill.is_some_and(|k| k.headshot), with, hits }
    }

    /// Your fights, in the order they began.
    pub fn fights(&self) -> Vec<Fight> {
        let Some(me) = self.me() else { return Vec::new() };
        let mut with: Vec<(i64, usize)> = Vec::new();
        let hits = self.hits.iter().map(|h| (h.when, h.by, h.of));
        let mut met: Vec<_> = hits.chain(self.kills.iter().map(|k| (k.when, k.by, k.of))).collect();
        met.sort_by_key(|m| m.0);
        for (when, by, of) in met {
            let Some(by) = by.filter(|&by| by != of && (by == me || of == me)) else { continue };
            let who = if by == me { of } else { by };
            if !with.iter().any(|w| w.1 == who) {
                with.push((when, who));
            }
        }
        with.into_iter().map(|(_, who)| Fight { who, out: self.side(me, who), into: self.side(who, me), died: self.kills.iter().any(|k| k.of == who) }).collect()
    }

    /// How much of the damage you did went into somebody you killed, in percent.
    pub fn converted(&self) -> Option<u32> {
        let foes: Vec<Fight> = self.fights().into_iter().filter(|f| !self.players[f.who].mate).collect();
        let all: u32 = foes.iter().map(|f| f.out.lost).sum();
        let killed: u32 = foes.iter().filter(|f| f.out.killed).map(|f| f.out.lost).sum();
        (all > 0).then(|| (killed as f32 * 100.0 / all as f32).round() as u32)
    }

    /// Damage to the other side, damage taken, and kills.
    pub fn sums(&self, who: usize) -> [u32; 3] {
        let foe = |a: usize, b: usize| self.players[a].mate != self.players[b].mate;
        let dealt = self.hits.iter().filter(|h| h.by == Some(who) && foe(who, h.of)).map(|h| h.lost).sum();
        let taken = self.hits.iter().filter(|h| h.of == who).map(|h| h.lost).sum();
        [dealt, taken, self.kills.iter().filter(|k| k.by == Some(who) && foe(who, k.of)).count() as u32]
    }

    /// Health you lost that no other player's hit accounts for: gadgets, fire, falls.
    pub fn other(&self) -> u32 {
        let me = self.me();
        self.hits.iter().filter(|h| Some(h.of) == me && (h.by.is_none() || h.by == me)).map(|h| h.lost).sum()
    }
}

// ---- what is shown ----

#[derive(Default)]
struct Shown {
    rounds: Vec<Report>,
    picked: usize,
    tab: usize,
    list: bool,
    /// Since when it is up, and when it goes away by itself.
    up: Option<(Instant, Instant)>,
    /// Goes up with every change, so that the window knows to draw again.
    turn: u64,
}

static SHOWN: Mutex<Option<Shown>> = Mutex::new(None);
static ON: AtomicBool = AtomicBool::new(false);
static RUNNING: AtomicBool = AtomicBool::new(false);
/// How far down the right side of the screen the report reaches while it is there.
static BELOW: AtomicI32 = AtomicI32::new(0);

fn with<T>(f: impl FnOnce(&mut Shown) -> T) -> T {
    f(SHOWN.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_with(Shown::default))
}

/// The setting, told over and over: costs nothing while it stays the same.
pub fn set(on: bool) {
    if ON.swap(on, Ordering::Relaxed) == on {
        return;
    }
    if on {
        crate::tracker::follow_rounds();
        crate::hitlog::start();
    } else {
        hide();
    }
}

pub fn wanted() -> bool {
    ON.load(Ordering::Relaxed)
}

impl Shown {
    /// Takes a round in, one that just ended or one to look back at. One that was listed hit by
    /// hit stands over one that was worked out. Says whether it is new, or better than what there
    /// was.
    fn take(&mut self, r: Report, now: bool) -> bool {
        if self.rounds.first().is_some_and(|f| f.id != r.id) {
            // Another match's: the one being played, or an old one the replays still have.
            if !now && (!r.exact || self.up.is_some()) {
                return false;
            }
            *self = Shown { turn: self.turn, ..Default::default() };
        }
        let looked_at = self.rounds.get(self.picked).map(|r| r.number);
        match self.rounds.binary_search_by_key(&r.number, |r| r.number) {
            Ok(n) if self.rounds[n].exact || !r.exact => return false,
            Ok(n) => self.rounds[n] = r,
            Err(n) => self.rounds.insert(n, r),
        }
        self.picked = self.rounds.iter().position(|r| Some(r.number) == looked_at).unwrap_or(0);
        self.turn += 1;
        true
    }

    /// The round that just ended comes up, for so long at the most.
    fn show(&mut self, number: u32, stays: Duration) {
        let Some(n) = self.rounds.iter().position(|r| r.number == number) else { return };
        let now = Instant::now();
        (self.picked, self.tab, self.list, self.up) = (n, 0, false, Some((now, now + stays)));
        self.turn += 1;
    }

    fn press(&mut self, on: Option<Hot>) {
        let was_open = std::mem::take(&mut self.list);
        match on {
            Some(Hot::Rounds) => self.list = !was_open,
            Some(Hot::Round(n)) if n < self.rounds.len() => self.picked = n,
            Some(Hot::Tab(n)) if !was_open => self.tab = n,
            _ => {}
        }
        self.turn += 1;
    }
}

/// Keeps a round to look back at.
pub fn keep(r: Report) {
    if wanted() {
        with(|s| s.take(r, false));
    }
}

/// A round that just ended: shows its report, for so long unless the next round begins first.
pub fn put(r: Report, stays: Duration) {
    if !wanted() || stays.is_zero() {
        return;
    }
    let new = with(|s| {
        let number = r.number;
        let new = s.take(r, true);
        if new {
            s.show(number, stays);
        }
        new
    });
    if new {
        open();
    }
}

/// The window, unless it is there already.
fn open() {
    if !RUNNING.swap(true, Ordering::AcqRel) {
        let _ = std::thread::Builder::new().name("padloom-report".into()).spawn(run);
    }
}

/// The next round is on, the match is over, or something else takes its place.
pub fn hide() {
    with(|s| s.up = None);
}

/// How long the report has been up, while it is.
pub fn up_for() -> Option<Duration> {
    with(|s| s.up.filter(|u| u.1 > Instant::now()).map(|u| u.0.elapsed()))
}

/// How far down the right side of the screen is taken.
pub fn below() -> i32 {
    BELOW.load(Ordering::Relaxed)
}

/// Dev aid: draws the report of the round `picked` as it is on screen, with a tab ("t1"), the
/// list of rounds ("l") or a line looked at closer ("f0", "t1f3"), and saves the picture.
pub fn save(rounds: Vec<Report>, picked: usize, look: &str, scale: f32, to: &std::path::Path) -> String {
    let after = |c: char| look.split(c).nth(1).and_then(|t| t.chars().next()).and_then(|d| d.to_digit(10)).map(|d| d as usize);
    let view = page::View { rounds: &rounds, picked, tab: after('t').unwrap_or(0), list: look.contains('l'), over: after('f').map(Hot::Line), closer: 1.0, at_left: true, room: 1040.0 };
    let Some(mut p) = page::draw(&view, scale) else { return "nothing to draw".into() };
    p.dots.chunks_exact_mut(4).for_each(|d| {
        d.swap(0, 2);
        // On the dark brown of a wall in the game, to see the shadow and the corners.
        let clear = 255 - d[3] as u32;
        for (k, wall) in [92u32, 78, 66].into_iter().enumerate() {
            d[k] = (d[k] as u32 + wall * clear / 255).min(255) as u8;
        }
        d[3] = 255;
    });
    image::save_buffer(to, &p.dots, p.w as u32, p.h as u32, image::ColorType::Rgba8).map_or_else(|e| e.to_string(), |_| format!("{} x {}", p.w, p.h))
}

// ---- the window ----

/// What the mouse did, for the window's own loop: where it is now, and where it pressed.
static MOUSE: Mutex<(Option<(i32, i32)>, Option<(i32, i32)>)> = Mutex::new((None, None));

unsafe extern "system" fn proc(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    let at = ((l & 0xFFFF) as i16 as i32, (l >> 16 & 0xFFFF) as i16 as i32);
    let mouse = || MOUSE.lock().unwrap_or_else(|e| e.into_inner());
    unsafe {
        match msg {
            // The game stays in front, whatever is pressed here.
            WM_MOUSEACTIVATE => return MA_NOACTIVATE as LRESULT,
            WM_MOUSEMOVE => {
                mouse().0 = Some(at);
                let mut leave = TRACKMOUSEEVENT { cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: hwnd, dwHoverTime: 0 };
                TrackMouseEvent(&mut leave);
                return 0;
            }
            WM_MOUSELEAVE => {
                mouse().0 = None;
                return 0;
            }
            WM_LBUTTONDOWN => {
                mouse().1 = Some(at);
                return 0;
            }
            _ => {}
        }
        DefWindowProcW(hwnd, msg, w, l)
    }
}

fn siege_in_front() -> bool {
    // Dev aid: with PADLOOM_NOTE_SHOW it shows without the game (see `--damage-report`).
    std::env::var_os("PADLOOM_NOTE_SHOW").is_some() || crate::platform::foreground_game().is_some_and(|g| crate::replay::is_siege(&g.1))
}

/// How long it takes to come, to go, and a closer look to come up beside it.
const COMES: f32 = 0.18;
const GOES: f32 = 0.12;
const CLOSER: f32 = 0.09;

/// Fast at first, then settling.
fn settle(t: f32) -> f32 {
    1.0 - (1.0 - t.clamp(0.0, 1.0)).powi(3)
}

fn run() {
    unsafe {
        let class: Vec<u16> = "PadloomReport\0".encode_utf16().collect();
        let module = GetModuleHandleW(std::ptr::null());
        let wc = WNDCLASSW { lpfnWndProc: Some(proc), hInstance: module, lpszClassName: class.as_ptr(), hCursor: LoadCursorW(std::ptr::null_mut(), IDC_ARROW), ..std::mem::zeroed() };
        RegisterClassW(&wc);
        let hwnd = CreateWindowExW(WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW, class.as_ptr(), class.as_ptr(), WS_POPUP, 0, 0, 1, 1, std::ptr::null_mut(), std::ptr::null_mut(), module, std::ptr::null());
        let (mut front, mut asked) = (false, None::<Instant>);
        let mut picture: Option<page::Picture> = None;
        // What the picture shows, and how the window stands.
        let mut drawn = None;
        let mut placed = None;
        let (mut there, mut last) = (0.0f32, Instant::now());
        let mut over: Option<(Hot, Instant)> = None;
        let mut quiet = Instant::now();
        while !hwnd.is_null() {
            let mut msg: MSG = std::mem::zeroed();
            while PeekMessageW(&mut msg, hwnd, 0, 0, PM_REMOVE) != 0 {
                DispatchMessageW(&msg);
            }
            // Over the game and nothing else: it goes while another window is in front.
            if asked.is_none_or(|t| t.elapsed() > Duration::from_millis(250)) {
                (front, asked) = (siege_in_front(), Some(Instant::now()));
            }
            let up = up_for().is_some();
            let step = last.elapsed().as_secs_f32().min(0.05);
            last = Instant::now();
            there = if up && front { there + step / COMES } else { there - step / GOES }.clamp(0.0, 1.0);
            if up {
                quiet = Instant::now();
            }
            if there == 0.0 {
                if placed.take().is_some() {
                    ShowWindow(hwnd, SW_HIDE);
                    BELOW.store(0, Ordering::Relaxed);
                    *MOUSE.lock().unwrap_or_else(|e| e.into_inner()) = (None, None);
                    (picture, drawn, over) = (None, None, None);
                }
                if quiet.elapsed() > Duration::from_secs(20) {
                    break;
                }
                std::thread::sleep(Duration::from_millis(60));
                continue;
            }
            let find = |at: (i32, i32)| picture.as_ref().and_then(|p| p.under(at));
            let (now, pressed) = {
                let mut m = MOUSE.lock().unwrap_or_else(|e| e.into_inner());
                (m.0.and_then(find), m.1.take().map(find))
            };
            // Going from one line to the next keeps the closer look up.
            over = match (now, over) {
                (Some(n), Some((was, since))) if n == was || matches!((n, was), (Hot::Line(_), Hot::Line(_))) => Some((n, since)),
                (Some(n), _) => Some((n, Instant::now())),
                _ => None,
            };
            let closer = settle(over.map_or(0.0, |o| o.1.elapsed().as_secs_f32()) / CLOSER);
            let (area, scale) = screen();
            {
                let mut s = SHOWN.lock().unwrap_or_else(|e| e.into_inner());
                let Some(s) = s.as_mut() else { break };
                if let Some(on) = pressed {
                    s.press(on);
                }
                let look = (s.turn, over.map(|o| o.0), (closer * 16.0) as i32, crate::lang::now(), scale.to_bits());
                if drawn != Some(look) {
                    // The program that lists the hits has a report of its own in the right corner.
                    let at_left = s.rounds.get(s.picked).is_some_and(|r| r.exact);
                    let view = page::View { rounds: &s.rounds, picked: s.picked, tab: s.tab, list: s.list, over: over.map(|o| o.0), closer, at_left, room: (area.bottom - area.top) as f32 / scale - 2.0 * EDGE };
                    (picture, drawn, placed) = (page::draw(&view, scale), Some(look), None);
                }
            }
            if let Some(p) = &picture {
                let (seen, edge) = (settle(there), EDGE * scale);
                // It comes the last few dots of the way from its side of the screen.
                let slide = (1.0 - seen) * 10.0 * scale * if p.at_left { -1.0 } else { 1.0 };
                let x = if p.at_left { area.left as f32 + edge - p.panel[0] as f32 } else { area.right as f32 - edge - p.panel[2] as f32 } + slide;
                let at = (x.round() as i32, area.top + edge as i32 - p.panel[1], (seen * 255.0) as u8);
                if placed != Some(at) && put_picture(hwnd, POINT { x: at.0, y: at.1 }, p.w, p.h, &p.dots, at.2) {
                    placed = Some(at);
                    BELOW.store(if p.at_left { 0 } else { edge as i32 + p.panel[3] - p.panel[1] }, Ordering::Relaxed);
                }
            }
            let moving = there < 1.0 || !(up && front) || (over.is_some() && closer < 1.0);
            std::thread::sleep(Duration::from_millis(if moving { 12 } else { 30 }));
        }
        if !hwnd.is_null() {
            DestroyWindow(hwnd);
        }
        RUNNING.store(false, Ordering::Release);
        // One that came just as this was closing.
        if !hwnd.is_null() && up_for().is_some() {
            open();
        }
    }
}

/// How far from the edges of the screen it stands.
const EDGE: f32 = 16.0;

#[cfg(test)]
mod tests {
    use super::*;

    /// A made-up round: you, a team mate and two others.
    fn round(id: &str, number: u32, exact: bool) -> Report {
        let one = |name: &str, operator: &str, you, mate| Someone { name: name.into(), operator: operator.into(), you, mate, guns: vec![("R4-C".into(), "Red Dot A, Muzzle Brake, Vertical Grip, Laser".into())] };
        let hit = |by, of, lost, left, when: i64| Hit { by, of, lost, left, when, clock: Some(180_000 - when), limb: exact.then_some(Limb::Body), with: if exact { "R4-C".into() } else { String::new() }, far: exact.then_some(9.0), rooms: if exact { ["Hall".into(), "Study".into()] } else { Default::default() }, ..Default::default() };
        Report {
            id: id.into(),
            number,
            exact,
            players: vec![one("Nordwind", "ASH", true, true), one("Birch", "THERMITE", false, true), one("Rook1", "SMOKE", false, false), one("Pawn2", "JÄGER", false, false)],
            hits: vec![hit(Some(3), 0, 30, 80, 20_000), hit(Some(0), 3, 60, 65, 20_900), hit(Some(0), 2, 40, 70, 40_000), hit(Some(0), 2, 70, 0, 40_300), hit(Some(1), 3, 65, 0, 50_000), hit(None, 0, 10, 70, 60_000), hit(Some(0), 1, 5, 95, 61_000)],
            kills: vec![Kill { by: Some(0), of: 2, headshot: true, when: 40_300, clock: Some(139_700) }, Kill { by: Some(1), of: 3, when: 50_000, ..Default::default() }],
        }
    }

    #[test]
    fn a_rounds_fights_are_worked_out_from_its_hits() {
        let r = round("a", 0, true);
        let fights = r.fights();
        assert_eq!(fights.iter().map(|f| (f.who, f.out.lost, f.into.lost, f.out.killed, f.died)).collect::<Vec<_>>(), [(3, 60, 30, false, true), (2, 110, 0, true, true), (1, 5, 0, false, false)]);
        assert_eq!((fights[1].out.hits.as_slice(), fights[1].out.with.as_str(), fights[1].out.headshot), (&[2, 3][..], "R4-C", true));
        // Of 170 done to the others 110 went into a kill; a team mate doesn't count.
        assert_eq!((r.converted(), r.other()), (Some(65), 10));
        assert_eq!((0..4).map(|p| r.sums(p)).collect::<Vec<_>>(), [[170, 40, 1], [65, 5, 1], [0, 110, 0], [30, 125, 0]]);
        assert_eq!((Report::default().fights().len(), Report::default().converted()), (0, None));
    }

    #[test]
    fn rounds_are_kept_in_order_and_the_better_report_of_one_stands() {
        let mut s = Shown::default();
        let up = Duration::from_secs(9);
        assert!(s.take(round("a", 1, false), true));
        s.show(1, up);
        // An earlier round comes in while this one is looked at.
        assert!(s.take(round("a", 0, false), false));
        assert_eq!((s.rounds.len(), s.picked, s.rounds[s.picked].number), (2, 1, 1));
        // The same again changes nothing; one listed hit by hit does, and then stands.
        assert!(!s.take(round("a", 1, false), true));
        assert!(s.take(round("a", 1, true), true));
        assert!(!s.take(round("a", 1, false), true) && s.rounds[1].exact);
        // An old match doesn't push out the one that is up, nor what the replays still have of it.
        assert!(!s.take(round("old", 5, true), false));
        s.up = None;
        assert!(!s.take(round("old", 5, false), false) && s.rounds.len() == 2);
        // The next match begins afresh, and the page and the list of the last one are gone.
        (s.tab, s.list) = (2, true);
        assert!(s.take(round("b", 0, false), true));
        assert_eq!((s.rounds.len(), s.picked, s.tab, s.list, s.up), (1, 0, 0, false, None));
    }

    #[test]
    fn the_mouse_picks_rounds_and_pages() {
        let mut s = Shown::default();
        for n in 0..3 {
            s.take(round("a", n, true), true);
        }
        s.show(2, Duration::from_secs(9));
        s.press(Some(Hot::Tab(1)));
        s.press(Some(Hot::Rounds));
        assert_eq!((s.tab, s.list, s.picked), (1, true, 2));
        s.press(Some(Hot::Round(0)));
        assert_eq!((s.tab, s.list, s.picked), (1, false, 0));
        // A press anywhere shuts the list, and another on its button does.
        for on in [None, Some(Hot::Rounds), Some(Hot::Line(1))] {
            s.press(Some(Hot::Rounds));
            s.press(on);
            assert!(!s.list);
        }
        // The next round that ends is shown from the start.
        s.take(round("a", 3, true), true);
        s.show(3, Duration::from_secs(9));
        assert_eq!((s.picked, s.tab), (3, 0));
    }

    #[test]
    fn every_page_is_drawn_at_any_size_and_knows_what_the_mouse_is_on() {
        for exact in [true, false] {
            let mut rounds: Vec<Report> = (0..9).map(|n| round("a", n, exact)).collect();
            rounds[8].hits.clear();
            rounds[8].kills.clear();
            for (scale, at_left) in [(1.0, true), (1.25, false), (2.0, true)] {
                let draw = |picked, tab, list, over| page::draw(&page::View { rounds: &rounds, picked, tab, list, over, closer: 1.0, at_left, room: 700.0 }, scale).unwrap();
                for tab in 0..3 {
                    let p = draw(4, tab, false, None);
                    assert_eq!(p.dots.len(), (p.w * p.h * 4) as usize);
                    let [l, t, r, b] = p.panel;
                    assert!(p.hots.iter().all(|(a, _)| a[0] >= l && a[1] >= t && a[2] <= r && a[3] <= b && a[0] < a[2] && a[1] < a[3]), "{:?}", p.hots);
                    // Each is found at its middle, and nothing beside the report.
                    for (a, what) in &p.hots {
                        assert_eq!(p.under(((a[0] + a[2]) / 2, (a[1] + a[3]) / 2)), Some(*what));
                    }
                    assert_eq!((p.under((l - 1, t + 40)), p.under((r, t + 40))), (None, None));
                    let lines = p.hots.iter().filter(|h| matches!(h.1, Hot::Line(_))).count();
                    assert_eq!(lines, [3, 4, 0][tab]);
                    // A closer look is drawn beside it, and nothing else moves.
                    let q = draw(4, tab, false, Some(Hot::Line(0)));
                    assert_eq!((q.w, q.h, q.panel), (p.w, p.h, p.panel));
                    let middle = if at_left { (r + p.w) / 2 } else { l / 2 };
                    let seen = |p: &page::Picture| p.dots[(((t + (20.0 * scale) as i32) * p.w + middle) * 4 + 3) as usize];
                    assert_eq!((seen(&p), seen(&q)), (0, if lines > 0 { 255 } else { 0 }));
                }
                // With the list open, only the list and its button.
                let p = draw(4, 0, true, None);
                assert_eq!(p.hots.len(), 10);
                assert!(p.hots.iter().all(|h| matches!(h.1, Hot::Rounds | Hot::Round(_))));
                // The last round is the first on it.
                let top = |n: usize| p.hots.iter().find(|h| h.1 == Hot::Round(n)).unwrap().0[1];
                assert!(top(8) < top(7) && top(1) < top(0));
                // A round with nothing in it is drawn too.
                assert!((0..3).all(|tab| draw(8, tab, false, Some(Hot::Line(0))).h > 0));
            }
        }
        assert!(page::draw(&page::View { rounds: &[], picked: 0, tab: 0, list: false, over: None, closer: 0.0, at_left: true, room: 700.0 }, 1.0).is_none());
    }

    #[test]
    fn names_in_capitals_are_written_as_names() {
        for (was, now) in [("552 COMMANDO", "552 Commando"), ("MUZZLE BRAKE", "Muzzle Brake"), ("RED DOT A", "Red Dot A"), ("MP5", "MP5"), ("IQ", "IQ"), ("ASH", "Ash"), ("JÄGER", "Jäger"), ("AR-15.50", "AR-15.50"), ("Mk 14 EBR", "Mk 14 EBR"), ("", "")] {
            assert_eq!(calm(was), now);
        }
    }
}
